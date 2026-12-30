//! Payment boundary policy, signing, and network orchestration.

use std::{collections::HashSet, path::Path, time::Duration};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    billing::{BillingError, drain},
    config::PaymentsConfig,
    db::{Database, domains::billing_payments as repository},
    providers::{ProviderHttpClient, ProviderHttpConfig},
};

/// The terms version the member surface renders and the server requires.
///
/// A bump requires fresh consent before the next on-behalf-of charge, which is
/// why the version is stored with every acceptance rather than assumed.
pub const TERMS_VERSION: &str = "2026-12";

/// The audit actor for an inbound credit grant. Like the registration actor,
/// this is not a user id and never becomes one.
pub const PAYMENT_ACTOR: &str = "operator-billing";

/// One inbound grant body is bounded; a payment confirmation is a few hundred
/// bytes, never a document.
pub const GRANT_PAYLOAD_MAX: usize = 4 * 1024;

pub(crate) const CHECKOUT_LIFETIME_SECONDS: i64 = 15 * 60;
const TOPUP_TIMEOUT: Duration = Duration::from_secs(10);
pub const TOPUP_BATCH_SIZE: u32 = 16;
pub const TOPUP_PASS_DEADLINE: Duration = Duration::from_secs(60);
/// Code-owned cap on concurrent top-up sends in one duty page.
pub const TOPUP_MAX_IN_FLIGHT: usize = 4;
/// Code-owned cap on due pages one top-up duty may drain per tick.
pub const TOPUP_MAX_BATCHES_PER_PASS: usize = 8;
pub(crate) const MICRODOLLARS_PER_DOLLAR: i64 = 1_000_000;

/// HMAC-SHA256 over the canonical form. Implemented over the sha2 crate so no
/// new dependency carries the money path; RFC 4231 vectors lock it in tests.
#[must_use]
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut key_block = [0_u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    for byte in key_block {
        inner.update([byte ^ 0x36]);
    }
    inner.update(message);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    for byte in key_block {
        outer.update([byte ^ 0x5c]);
    }
    outer.update(inner_digest);
    outer.finalize().into()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    for index in 0..left.len().max(right.len()) {
        difference |= usize::from(
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

/// Whether an inbound bearer credential matches the configured one.
///
/// Comparison is constant-time and a missing configuration never admits.
#[must_use]
pub fn credential_matches(config: &PaymentsConfig, presented: Option<&str>) -> bool {
    credential_matches_near(config, presented, None)
}

/// Whether an inbound bearer credential matches the configured one, resolving
/// an environment-backed grant token from the process environment and the
/// config-adjacent env file.
#[must_use]
pub fn credential_matches_near(
    config: &PaymentsConfig,
    presented: Option<&str>,
    config_path: Option<&Path>,
) -> bool {
    let Some(expected) = config.resolved_grant_token_near(config_path) else {
        return false;
    };
    let Some(presented) = presented.map(str::trim).filter(|value| !value.is_empty()) else {
        return false;
    };
    constant_time_equal(expected.as_bytes(), presented.as_bytes())
}

/// Checkout purposes. A plan purchase opens a period; a top-up credits the
/// prepaid bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutPurpose {
    Plan,
    Topup,
}

impl CheckoutPurpose {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Topup => "topup",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plan" => Some(Self::Plan),
            "topup" => Some(Self::Topup),
            _ => None,
        }
    }
}

/// The canonical signed form of one checkout redirect.
///
/// Version-prefixed so a future field order cannot be confused with this one.
/// Every field is a bounded identifier or an integer; nothing the member types
/// reaches the signature unvalidated.
#[must_use]
pub fn checkout_payload(
    account_id: &str,
    purpose: CheckoutPurpose,
    plan_id: &str,
    amount_microdollars: i64,
    issued_at: i64,
    expires_at: i64,
) -> String {
    format!(
        "v1|{account_id}|{}|{plan_id}|{amount_microdollars}|{issued_at}|{expires_at}",
        purpose.as_str()
    )
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Build the signed checkout URL a browser is sent to.
///
/// Nothing is stored server-side: a replayed link can only re-open a checkout
/// page, and money moves solely through the authenticated grant.
pub fn checkout_url(
    config: &PaymentsConfig,
    account_id: &str,
    purpose: CheckoutPurpose,
    plan_id: &str,
    amount_microdollars: i64,
    issued_at: i64,
) -> Result<String, BillingError> {
    checkout_url_near(
        config,
        account_id,
        purpose,
        plan_id,
        amount_microdollars,
        issued_at,
        None,
    )
}

/// Build the signed checkout URL, resolving an environment-backed signing key
/// from the process environment and the config-adjacent env file.
pub fn checkout_url_near(
    config: &PaymentsConfig,
    account_id: &str,
    purpose: CheckoutPurpose,
    plan_id: &str,
    amount_microdollars: i64,
    issued_at: i64,
    config_path: Option<&Path>,
) -> Result<String, BillingError> {
    let key = config
        .resolved_signing_key_near(config_path)
        .ok_or(BillingError::PaymentsUnavailable)?;
    if account_id.trim().is_empty()
        || account_id.len() > 128
        || plan_id.len() > 128
        || amount_microdollars < 0
        || amount_microdollars > config.max_amount_microdollars
    {
        return Err(BillingError::InvalidPayment);
    }
    let expires_at = issued_at
        .checked_add(CHECKOUT_LIFETIME_SECONDS)
        .ok_or(BillingError::InvalidPayment)?;
    let payload = checkout_payload(
        account_id,
        purpose,
        plan_id,
        amount_microdollars,
        issued_at,
        expires_at,
    );
    let signature = hex(&hmac_sha256(key.as_bytes(), payload.as_bytes()));
    let base = config.checkout_base_url.trim();
    let separator = if base.contains('?') { '&' } else { '?' };
    Ok(format!(
        "{base}{separator}account={}&purpose={}&plan={}&amount={}&issued={}&expires={}&sig={}",
        percent_encode(account_id),
        purpose.as_str(),
        percent_encode(plan_id),
        amount_microdollars,
        issued_at,
        expires_at,
        signature,
    ))
}

/// The parameters a signed checkout carries, as the operator service reads
/// them from the query string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutParameters {
    pub account_id: String,
    pub purpose: CheckoutPurpose,
    pub plan_id: String,
    pub amount_microdollars: i64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub signature: String,
}

/// Verify one signed checkout link at an instant.
///
/// This is the rule the operator's service implements; it is public so the
/// contract can be exercised without guessing at it. EggPool itself never
/// receives the return leg, and a redirect is never evidence of payment.
pub fn verify_checkout(config: &PaymentsConfig, parameters: &CheckoutParameters, now: i64) -> bool {
    verify_checkout_near(config, parameters, now, None)
}

/// Verify one signed checkout link, resolving an environment-backed signing
/// key from the process environment and the config-adjacent env file.
pub fn verify_checkout_near(
    config: &PaymentsConfig,
    parameters: &CheckoutParameters,
    now: i64,
    config_path: Option<&Path>,
) -> bool {
    let Some(key) = config.resolved_signing_key_near(config_path) else {
        return false;
    };
    let Some(lifetime) = parameters.expires_at.checked_sub(parameters.issued_at) else {
        return false;
    };
    if parameters.expires_at <= parameters.issued_at
        || now < parameters.issued_at
        || now > parameters.expires_at
        || lifetime > CHECKOUT_LIFETIME_SECONDS
        || parameters.amount_microdollars < 0
    {
        return false;
    }
    let payload = checkout_payload(
        &parameters.account_id,
        parameters.purpose,
        &parameters.plan_id,
        parameters.amount_microdollars,
        parameters.issued_at,
        parameters.expires_at,
    );
    let expected = hex(&hmac_sha256(key.as_bytes(), payload.as_bytes()));
    constant_time_equal(expected.as_bytes(), parameters.signature.as_bytes())
}

/// One inbound credit confirmation from the operator's billing service.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CreditGrantPayload {
    /// The operator's own payment reference. Idempotency is defined on it.
    pub reference: String,
    /// The account the payment was made for.
    pub account_id: String,
    /// What the rail charged, in whole-dollar microdollars.
    pub amount_microdollars: i64,
    /// A topup credits the prepaid bucket; a plan opens a plan period.
    pub purpose: String,
    /// Required for a plan purpose.
    #[serde(default)]
    pub plan_id: Option<String>,
    /// The period the rail reports. Authoritative; never a local calendar.
    #[serde(default)]
    pub period_start: Option<String>,
    #[serde(default)]
    pub period_end: Option<String>,
}

/// What one accepted confirmation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrantOutcome {
    Applied {
        period_id: Option<String>,
        credited_microdollars: i64,
    },
    Replayed,
}

/// One transport and signing-key snapshot for top-up delivery.
pub struct TopupDeliveryClient {
    client: ProviderHttpClient,
    target: String,
    signing_key: String,
    batch_size: u32,
}

impl std::fmt::Debug for TopupDeliveryClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TopupDeliveryClient")
            .field("configured", &true)
            .field("batch_size", &self.batch_size)
            .finish_non_exhaustive()
    }
}

impl TopupDeliveryClient {
    pub fn new(config: &PaymentsConfig) -> Result<Self, BillingError> {
        Self::new_near(config, None)
    }

    /// Build the top-up delivery client, resolving an environment-backed
    /// signing key from the process environment and the config-adjacent env
    /// file.
    pub fn new_near(
        config: &PaymentsConfig,
        config_path: Option<&Path>,
    ) -> Result<Self, BillingError> {
        let base = config.topup_url.trim();
        let (scheme, authority, path) = split_url(base).ok_or(BillingError::PaymentsUnavailable)?;
        let origin = format!("{scheme}://{authority}");
        let target = if path.is_empty() {
            "/".to_owned()
        } else {
            path.to_owned()
        };
        let signing_key = config
            .resolved_signing_key_near(config_path)
            .ok_or(BillingError::PaymentsUnavailable)?;
        let mut transport =
            ProviderHttpConfig::new(&origin).map_err(|_| BillingError::PaymentsUnavailable)?;
        transport.connect_timeout = TOPUP_TIMEOUT;
        transport.read_timeout = TOPUP_TIMEOUT;
        transport.write_timeout = TOPUP_TIMEOUT;
        transport.pool_timeout = TOPUP_TIMEOUT;
        transport.max_request_body_bytes = 16 * 1024;
        let client =
            ProviderHttpClient::new(transport).map_err(|_| BillingError::PaymentsUnavailable)?;
        Ok(Self {
            client,
            target,
            signing_key,
            batch_size: TOPUP_BATCH_SIZE,
        })
    }
}

fn split_url(value: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = value.split_once("://")?;
    if !matches!(scheme, "https" | "http") || value.contains(['?', '#']) {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }
    Some((scheme, authority, path))
}

#[derive(Debug, Clone)]
pub(crate) struct DueTopup {
    pub(crate) topup_request_id: String,
    pub(crate) account_id: String,
    pub(crate) amount_microdollars: i64,
    pub(crate) idempotency_key: String,
    pub(crate) attempts: i64,
    pub(crate) created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TopupClass {
    Delivered,
    Retryable(&'static str),
    Terminal(String),
}

fn classify_topup(status: u16) -> TopupClass {
    if (200..300).contains(&status) || status == StatusCode::CONFLICT.as_u16() {
        return TopupClass::Delivered;
    }
    if matches!(status, 408 | 425 | 429) || status >= 500 {
        return TopupClass::Retryable("http_retryable");
    }
    if (400..500).contains(&status) {
        return TopupClass::Terminal(format!("http_status_{status}"));
    }
    TopupClass::Terminal(format!("http_unexpected_{status}"))
}

async fn send_topup(
    client: &ProviderHttpClient,
    target: &str,
    signing_key: &str,
    row: &DueTopup,
) -> TopupClass {
    let body = serde_json::json!({
        "contract": 1,
        "topup_request_id": row.topup_request_id,
        "account_id": row.account_id,
        "amount_microdollars": row.amount_microdollars,
        "idempotency_key": row.idempotency_key,
        "created_at": row.created_at,
    });
    let Ok(body) = serde_json::to_vec(&body) else {
        return TopupClass::Terminal("request_serialization".to_owned());
    };
    let signature = hex(&hmac_sha256(signing_key.as_bytes(), &body));
    let mut headers = HeaderMap::new();
    let Ok(value) = HeaderValue::from_str(&signature) else {
        return TopupClass::Terminal("signature_header_invalid".to_owned());
    };
    headers.insert("x-eggpool-signature", value);
    headers.insert(
        http::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let Ok(key) = HeaderValue::from_str(&row.idempotency_key) else {
        return TopupClass::Terminal("idempotency_key_invalid".to_owned());
    };
    headers.insert("idempotency-key", key);
    headers.insert("eggpool-contract", HeaderValue::from_static("1"));
    match client
        .send(Method::POST, target, headers, Bytes::from(body))
        .await
    {
        Ok(response) => classify_topup(response.status.as_u16()),
        Err(_) => TopupClass::Retryable("transport_failure"),
    }
}

/// Drain due top-up batches within the default code-owned pass bound.
pub async fn run_topup_pass(
    database: &Database,
    delivery: &TopupDeliveryClient,
) -> Result<(), BillingError> {
    run_topup_pass_within(database, delivery, TOPUP_PASS_DEADLINE).await
}

/// Drain due top-up batches within a bounded duty turn.
///
/// This mirrors the settlement runner: one snapshot page at a time, at most
/// [`TOPUP_MAX_IN_FLIGHT`] concurrent sends, at most
/// [`TOPUP_MAX_BATCHES_PER_PASS`] pages, a pass-local duplicate guard, and
/// each completed result recorded once through the existing compare-and-set
/// repository operation. The top-up request timeout, idempotency key, response
/// classification, and terminal auto-top-up disablement are unchanged.
pub async fn run_topup_pass_within(
    database: &Database,
    delivery: &TopupDeliveryClient,
    budget: Duration,
) -> Result<(), BillingError> {
    let deadline = tokio::time::Instant::now() + budget.min(TOPUP_PASS_DEADLINE);
    let page_size = i64::from(delivery.batch_size);
    let mut seen = HashSet::new();
    for _ in 0..TOPUP_MAX_BATCHES_PER_PASS {
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        let rows = repository::read_due_topups(database, page_size).await?;
        if rows.is_empty() {
            break;
        }
        let full_page = rows.len() as i64 == page_size;
        let page: Vec<DueTopup> = rows
            .into_iter()
            .filter(|row| seen.insert(row.topup_request_id.clone()))
            .collect();
        if page.is_empty() {
            break;
        }
        let client = delivery.client.clone();
        let target = delivery.target.clone();
        let signing_key = delivery.signing_key.clone();
        drain::drain_page(
            page,
            TOPUP_MAX_IN_FLIGHT,
            deadline,
            move |row: DueTopup| {
                let client = client.clone();
                let target = target.clone();
                let signing_key = signing_key.clone();
                async move {
                    let result = send_topup(&client, &target, &signing_key, &row).await;
                    (row, result)
                }
            },
            |row, result| async move {
                repository::record_topup_result(database, &row, result).await
            },
        )
        .await?;
        if !full_page {
            break;
        }
    }
    Ok(())
}

pub use crate::db::domains::billing_payments::{
    BillingPaymentsOperation, TopupAdminRow, apply_credit_grant, billing_payments_operation_spec,
    member_consent, record_consent, reenable_auto_topup, set_auto_topup, topup_admin_rows,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PaymentsConfig;

    #[test]
    fn near_payment_helpers_read_keys_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let suffix = std::process::id();
        let signing_env = format!("EGGPOOL_CYCLE17_PAY_SIGNING_{suffix}");
        let grant_env = format!("EGGPOOL_CYCLE17_PAY_GRANT_{suffix}");
        std::fs::write(
            root.join(".env"),
            format!(
                "{signing_env}=payment-signing-secret\n\
                 {grant_env}=payment-grant-secret\n"
            ),
        )
        .expect("env file writes");
        let config = PaymentsConfig {
            checkout_base_url: "https://checkout.example.test/pay".to_owned(),
            signing_key_env: signing_env,
            grant_token_env: grant_env,
            topup_url: "https://payments.example.test/topup".to_owned(),
            ..PaymentsConfig::default()
        };

        assert!(credential_matches_near(
            &config,
            Some("payment-grant-secret"),
            Some(&config_path)
        ));
        assert!(!credential_matches(&config, Some("payment-grant-secret")));

        let url = checkout_url_near(
            &config,
            "member-1",
            CheckoutPurpose::Topup,
            "",
            1_000_000,
            1_700_000_000,
            Some(&config_path),
        )
        .expect("checkout url");
        assert!(url.starts_with("https://checkout.example.test/pay?"));
        let signature = url
            .split("sig=")
            .nth(1)
            .expect("signature query value")
            .to_owned();
        let parameters = CheckoutParameters {
            account_id: "member-1".to_owned(),
            purpose: CheckoutPurpose::Topup,
            plan_id: String::new(),
            amount_microdollars: 1_000_000,
            issued_at: 1_700_000_000,
            expires_at: 1_700_000_000 + CHECKOUT_LIFETIME_SECONDS,
            signature,
        };
        assert!(verify_checkout_near(
            &config,
            &parameters,
            1_700_000_100,
            Some(&config_path)
        ));
        assert!(!verify_checkout(&config, &parameters, 1_700_000_100));
        assert!(TopupDeliveryClient::new_near(&config, Some(&config_path)).is_ok());
        assert!(TopupDeliveryClient::new(&config).is_err());
    }
}
