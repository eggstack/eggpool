//! The operator payment boundary: signed checkout, credit grants, consent, and
//! auto top-up.
//!
//! EggPool never holds a payment instrument, a cardholder datum, or a processor
//! credential. A browser is sent to the operator's service with a short-lived
//! signed link; money becomes balance only when that service presents an
//! authenticated grant naming its own payment reference (ADR-0015 decision 4).
//!
//! Nothing here runs on the request path. A top-up that cannot be requested
//! leaves the balance unchanged and never fails a request.

use std::time::{Duration, Instant};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio_rusqlite::rusqlite::{Connection, OptionalExtension, params};

use super::BillingError;
use super::ledger::{self, Bucket, PostingKind};
use crate::{
    config::PaymentsConfig,
    db::Database,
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

const CHECKOUT_LIFETIME_SECONDS: i64 = 15 * 60;
const TOPUP_TIMEOUT: Duration = Duration::from_secs(10);
const TOPUP_BATCH_SIZE: u32 = 16;
const TOPUP_PASS_DEADLINE: Duration = Duration::from_secs(60);
const MICRODOLLARS_PER_DOLLAR: i64 = 1_000_000;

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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    let mut difference = (left.len() ^ right.len()) as u8;
    for index in 0..left.len().max(right.len()) {
        difference |=
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0);
    }
    difference == 0
}

/// Whether an inbound bearer credential matches the configured one.
///
/// Comparison is constant-time and a missing configuration never admits.
#[must_use]
pub fn credential_matches(config: &PaymentsConfig, presented: Option<&str>) -> bool {
    let Some(expected) = config.resolved_grant_token() else {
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
    let key = config
        .resolved_signing_key()
        .ok_or(BillingError::PaymentsUnavailable)?;
    if account_id.trim().is_empty()
        || account_id.len() > 128
        || plan_id.len() > 128
        || amount_microdollars < 0
        || amount_microdollars > config.max_amount_microdollars
    {
        return Err(BillingError::InvalidPayment);
    }
    let expires_at = issued_at + CHECKOUT_LIFETIME_SECONDS;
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
    let Some(key) = config.resolved_signing_key() else {
        return false;
    };
    if parameters.expires_at <= parameters.issued_at
        || now > parameters.expires_at
        || parameters.expires_at - parameters.issued_at > CHECKOUT_LIFETIME_SECONDS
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

fn account_exists(
    connection: &Connection,
    account_id: &str,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1)",
        [account_id],
        |row| row.get(0),
    )
}

/// Apply one authenticated credit confirmation.
///
/// Same reference and same amount is a successful no-op; the same reference
/// with a different amount is a conflict and posts nothing. A plan credits the
/// plan's frozen quota, never the amount the rail charged, because the quota is
/// what the plan promises.
pub async fn apply_credit_grant(
    database: &Database,
    payload: CreditGrantPayload,
    max_amount_microdollars: i64,
) -> Result<GrantOutcome, BillingError> {
    let CreditGrantPayload {
        reference,
        account_id,
        amount_microdollars,
        purpose,
        plan_id,
        period_start,
        period_end,
    } = payload;
    let purpose = CheckoutPurpose::parse(purpose.trim()).ok_or(BillingError::InvalidPayment)?;
    if reference.trim().is_empty()
        || reference.len() > ledger::RAIL_REFERENCE_MAX
        || account_id.trim().is_empty()
        || amount_microdollars <= 0
        || amount_microdollars > max_amount_microdollars
        || amount_microdollars % MICRODOLLARS_PER_DOLLAR != 0
    {
        return Err(BillingError::InvalidPayment);
    }
    match purpose {
        CheckoutPurpose::Topup => {
            let account_id = account_id.clone();
            let reference = reference.clone();
            database
                .with_transaction(move |connection| {
                    if !account_exists(connection, &account_id)? {
                        return Ok(Err(BillingError::UnknownAccountOrPlan));
                    }
                    let existing: Option<i64> = connection
                        .query_row(
                            "SELECT amount_microdollars FROM billing_ledger_postings
                             WHERE source_kind = 'payment' AND source_id = ?1
                               AND bucket = 'prepaid' AND kind = 'topup'",
                            [&reference],
                            |row| row.get(0),
                        )
                        .optional()?;
                    if let Some(credited) = existing {
                        if credited == amount_microdollars {
                            return Ok(Ok(GrantOutcome::Replayed));
                        }
                        return Ok(Err(BillingError::GrantConflict));
                    }
                    ledger::insert_posting(
                        connection,
                        &account_id,
                        Bucket::Prepaid,
                        PostingKind::Topup,
                        amount_microdollars,
                        "payment",
                        &reference,
                        None,
                        None,
                        Some(PAYMENT_ACTOR),
                    )?;
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                         VALUES (?1, 'billing_credit_grant', 'billing_payment', ?2, CURRENT_TIMESTAMP)",
                        params![PAYMENT_ACTOR, reference],
                    )?;
                    Ok(Ok(GrantOutcome::Applied {
                        period_id: None,
                        credited_microdollars: amount_microdollars,
                    }))
                })
                .await?
        }
        CheckoutPurpose::Plan => {
            let plan_id = plan_id.clone().ok_or(BillingError::InvalidPayment)?;
            let period_start = period_start.ok_or(BillingError::InvalidPayment)?;
            let period_end = period_end.ok_or(BillingError::InvalidPayment)?;
            if !account_exists_pooled(database, &account_id).await? {
                return Err(BillingError::UnknownAccountOrPlan);
            }
            let outcome = ledger::open_plan_period(
                database,
                ledger::PlanGrantRequest {
                    account_id: &account_id,
                    plan_id: &plan_id,
                    actor: PAYMENT_ACTOR,
                    period_start: &period_start,
                    period_end: &period_end,
                    rail_reference: Some(&reference),
                },
            )
            .await?;
            if outcome.replayed {
                let reference = reference.clone();
                let credited_amount: Option<i64> = database
                    .call(move |connection| {
                        connection
                            .query_row(
                                "SELECT price_microdollars FROM billing_plan_periods
                                 WHERE rail_reference = ?1",
                                [&reference],
                                |row| row.get(0),
                            )
                            .optional()
                    })
                    .await?;
                if credited_amount != Some(amount_microdollars) {
                    return Err(BillingError::GrantConflict);
                }
                Ok(GrantOutcome::Replayed)
            } else {
                Ok(GrantOutcome::Applied {
                    period_id: Some(outcome.period_id),
                    credited_microdollars: outcome.grant_microdollars,
                })
            }
        }
    }
}

async fn account_exists_pooled(
    database: &Database,
    account_id: &str,
) -> Result<bool, BillingError> {
    let account_id = account_id.to_owned();
    Ok(database
        .call(move |connection| account_exists(connection, &account_id))
        .await?)
}

/// Record that the member accepted the terms version they were shown.
pub async fn record_consent(
    database: &Database,
    account_id: &str,
    actor: &str,
    note: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty() || actor.trim().is_empty() || note.len() > 512 {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    let note = note.trim().to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO billing_payment_consent(account_id, terms_version, actor, note)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account_id, terms_version) DO NOTHING",
                params![account_id, TERMS_VERSION, actor, note],
            )?;
            Ok(())
        })
        .await?;
    Ok(())
}

fn consent_is_current(
    connection: &Connection,
    account_id: &str,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM billing_payment_consent
                       WHERE account_id = ?1 AND terms_version = ?2)",
        params![account_id, TERMS_VERSION],
        |row| row.get(0),
    )
}

/// Whether the member's recorded consent covers the terms this build renders.
///
/// The member surface needs the answer, not the row: it shows the acceptance
/// control only while consent is missing, and it never renders the stored
/// note, actor, or timestamp, which could carry free text.
pub async fn member_consent(database: &Database, account_id: &str) -> Result<bool, BillingError> {
    if account_id.trim().is_empty() {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    Ok(database
        .call(move |connection| consent_is_current(connection, &account_id))
        .await?)
}

/// Set the member's auto top-up preference. Enabling requires consent to the
/// terms version the surface rendered.
pub async fn set_auto_topup(
    database: &Database,
    account_id: &str,
    enabled: bool,
    amount_microdollars: Option<i64>,
    threshold_microdollars: Option<i64>,
    max_amount_microdollars: i64,
    actor: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty() || actor.trim().is_empty() || actor.len() > 256 {
        return Err(BillingError::InvalidPayment);
    }
    if let Some(amount) = amount_microdollars
        && (amount <= 0
            || amount > max_amount_microdollars
            || amount % MICRODOLLARS_PER_DOLLAR != 0)
    {
        return Err(BillingError::InvalidPayment);
    }
    if let Some(threshold) = threshold_microdollars
        && (threshold < 0 || threshold > max_amount_microdollars)
    {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    database
        .with_transaction(move |connection| {
            if enabled && !consent_is_current(connection, &account_id)? {
                return Ok(Err(BillingError::ConsentRequired));
            }
            connection.execute(
                "INSERT INTO billing_account_settings
                 (account_id, auto_topup_enabled, auto_topup_amount_microdollars,
                  auto_topup_threshold_microdollars, updated_at)
                 VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP)
                 ON CONFLICT(account_id) DO UPDATE SET
                     auto_topup_enabled = ?2,
                     auto_topup_amount_microdollars = ?3,
                     auto_topup_threshold_microdollars = ?4,
                     updated_at = CURRENT_TIMESTAMP",
                params![
                    account_id,
                    i64::from(enabled),
                    amount_microdollars,
                    threshold_microdollars
                ],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_auto_topup_update', 'billing_account', ?2, CURRENT_TIMESTAMP)",
                params![actor, account_id],
            )?;
            Ok(Ok(()))
        })
        .await?
}

/// Enqueue one top-up when a prepaid debit leaves the bucket under the
/// account's threshold.
///
/// Runs inside the finalization transaction. The crossing is the posting, so a
/// repeated settlement cannot enqueue twice.
pub(crate) fn maybe_enqueue_topup(
    connection: &Connection,
    account_id: &str,
    prepaid_posting_id: Option<i64>,
    default_amount_microdollars: i64,
    default_threshold_microdollars: i64,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
    let Some(posting_id) = prepaid_posting_id else {
        return Ok(false);
    };
    let settings: Option<(i64, Option<i64>, Option<i64>)> = connection
        .query_row(
            "SELECT auto_topup_enabled, auto_topup_amount_microdollars,
                    auto_topup_threshold_microdollars
             FROM billing_account_settings WHERE account_id = ?1",
            [account_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((enabled, amount, threshold)) = settings else {
        return Ok(false);
    };
    let crossing_enabled = enabled != 0 && consent_is_current(connection, account_id)?;
    let amount = amount.unwrap_or(default_amount_microdollars);
    let threshold = threshold.unwrap_or(default_threshold_microdollars);
    let balance = ledger::bucket_balance(connection, account_id, Bucket::Prepaid)?;
    if !crossing_enabled || amount <= 0 || balance >= threshold {
        return Ok(false);
    }
    let inserted = connection.execute(
        "INSERT INTO billing_topup_requests
         (topup_request_id, account_id, posting_id, amount_microdollars, idempotency_key,
          state, attempts, cycle_started_at, next_attempt_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
         ON CONFLICT(account_id, posting_id) DO NOTHING",
        params![
            format!("topup-{posting_id}"),
            account_id,
            posting_id,
            amount,
            format!("topup-{posting_id}"),
        ],
    )?;
    Ok(inserted == 1)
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
        let base = config.topup_url.trim();
        let (scheme, authority, path) = split_url(base).ok_or(BillingError::PaymentsUnavailable)?;
        let origin = format!("{scheme}://{authority}");
        let target = if path.is_empty() {
            "/".to_owned()
        } else {
            path.to_owned()
        };
        let signing_key = config
            .resolved_signing_key()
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
struct DueTopup {
    topup_request_id: String,
    account_id: String,
    amount_microdollars: i64,
    idempotency_key: String,
    attempts: i64,
    created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TopupClass {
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

async fn read_due_topups(database: &Database, limit: i64) -> Result<Vec<DueTopup>, BillingError> {
    Ok(database
        .call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT topup_request_id, account_id, amount_microdollars, idempotency_key,
                        attempts, created_at
                 FROM billing_topup_requests
                 WHERE state = 'pending' AND next_attempt_at <= CURRENT_TIMESTAMP
                 ORDER BY next_attempt_at, topup_request_id LIMIT ?1",
            )?;
            let rows = statement
                .query_map([limit], |row| {
                    Ok(DueTopup {
                        topup_request_id: row.get(0)?,
                        account_id: row.get(1)?,
                        amount_microdollars: row.get(2)?,
                        idempotency_key: row.get(3)?,
                        attempts: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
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

fn disable_auto_topup(
    connection: &Connection,
    account_id: &str,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    connection.execute(
        "UPDATE billing_account_settings SET auto_topup_enabled = 0,
             updated_at = CURRENT_TIMESTAMP
         WHERE account_id = ?1",
        [account_id],
    )?;
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
         VALUES ('system', 'billing_auto_topup_disabled', 'billing_account', ?1, CURRENT_TIMESTAMP)",
        [account_id],
    )?;
    Ok(())
}

async fn record_topup_result(
    database: &Database,
    row: &DueTopup,
    result: TopupClass,
) -> Result<(), BillingError> {
    let next_attempt = row.attempts.saturating_add(1);
    let terminal_by_attempts = next_attempt >= super::delivery::DELIVERY_MAX_ATTEMPTS;
    let row = row.clone();
    database
        .with_transaction(move |connection| {
            match result {
                TopupClass::Delivered => {
                    connection.execute(
                        "UPDATE billing_topup_requests
                         SET state = 'delivered', attempts = attempts + 1,
                             last_outcome = 'delivered', delivered_at = CURRENT_TIMESTAMP,
                             next_attempt_at = NULL, updated_at = CURRENT_TIMESTAMP
                         WHERE topup_request_id = ?1 AND state = 'pending'",
                        [&row.topup_request_id],
                    )?;
                }
                TopupClass::Terminal(reason) => {
                    connection.execute(
                        "UPDATE billing_topup_requests
                         SET state = 'failed', attempts = attempts + 1,
                             last_outcome = ?2, failed_at = CURRENT_TIMESTAMP,
                             next_attempt_at = NULL, updated_at = CURRENT_TIMESTAMP
                         WHERE topup_request_id = ?1 AND state = 'pending'",
                        params![row.topup_request_id, reason],
                    )?;
                    disable_auto_topup(connection, &row.account_id)?;
                }
                TopupClass::Retryable(reason) if terminal_by_attempts => {
                    connection.execute(
                        "UPDATE billing_topup_requests
                         SET state = 'failed', attempts = attempts + 1,
                             last_outcome = ?2, failed_at = CURRENT_TIMESTAMP,
                             next_attempt_at = NULL, updated_at = CURRENT_TIMESTAMP
                         WHERE topup_request_id = ?1 AND state = 'pending'",
                        params![row.topup_request_id, reason],
                    )?;
                    disable_auto_topup(connection, &row.account_id)?;
                }
                TopupClass::Retryable(reason) => {
                    let delay =
                        super::delivery::backoff(u32::try_from(next_attempt).unwrap_or(u32::MAX))
                            .as_secs() as i64;
                    connection.execute(
                        "UPDATE billing_topup_requests
                         SET attempts = attempts + 1, last_outcome = ?2,
                             next_attempt_at = datetime('now', '+' || ?3 || ' seconds'),
                             updated_at = CURRENT_TIMESTAMP
                         WHERE topup_request_id = ?1 AND state = 'pending'",
                        params![row.topup_request_id, reason, delay],
                    )?;
                }
            }
            Ok(())
        })
        .await?;
    Ok(())
}

/// Deliver one bounded batch of due top-up requests.
///
/// A successful delivery is not a credit: the operator confirms separately
/// through the credit-grant path. No SQLite transaction is held across network
/// I/O.
pub async fn run_topup_pass(
    database: &Database,
    delivery: &TopupDeliveryClient,
) -> Result<(), BillingError> {
    let rows = read_due_topups(database, i64::from(delivery.batch_size)).await?;
    let deadline = Instant::now() + TOPUP_PASS_DEADLINE;
    for row in rows {
        if Instant::now() >= deadline {
            break;
        }
        let result = send_topup(
            &delivery.client,
            &delivery.target,
            &delivery.signing_key,
            &row,
        )
        .await;
        record_topup_result(database, &row, result).await?;
    }
    Ok(())
}

/// One operator-visible pending or failed top-up row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopupAdminRow {
    pub topup_request_id: String,
    pub account_id: String,
    pub amount_microdollars: i64,
    pub state: String,
    pub attempts: i64,
    pub last_outcome: Option<String>,
}

pub async fn topup_admin_rows(
    database: &Database,
    limit: u32,
) -> Result<Vec<TopupAdminRow>, BillingError> {
    let limit = i64::from(limit.clamp(1, 200));
    Ok(database
        .call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT topup_request_id, account_id, amount_microdollars, state, attempts,
                        last_outcome
                 FROM billing_topup_requests
                 WHERE state <> 'delivered'
                 ORDER BY created_at DESC LIMIT ?1",
            )?;
            let rows = statement
                .query_map([limit], |row| {
                    Ok(TopupAdminRow {
                        topup_request_id: row.get(0)?,
                        account_id: row.get(1)?,
                        amount_microdollars: row.get(2)?,
                        state: row.get(3)?,
                        attempts: row.get(4)?,
                        last_outcome: row.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

/// Re-enable auto top-up after an operator has addressed the failure. The
/// member's consent must still be current.
pub async fn reenable_auto_topup(
    database: &Database,
    account_id: &str,
    actor: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty() || actor.trim().is_empty() {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    database
        .with_transaction(move |connection| {
            if !consent_is_current(connection, &account_id)? {
                return Ok(Err(BillingError::ConsentRequired));
            }
            connection.execute(
                "UPDATE billing_account_settings SET auto_topup_enabled = 1,
                     updated_at = CURRENT_TIMESTAMP
                 WHERE account_id = ?1",
                [&account_id],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_auto_topup_reenable', 'billing_account', ?2, CURRENT_TIMESTAMP)",
                params![actor, account_id],
            )?;
            Ok(Ok(()))
        })
        .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> PaymentsConfig {
        PaymentsConfig {
            checkout_base_url: "https://billing.example.test/checkout".to_owned(),
            signing_key: Some("test-signing-key".into()),
            topup_url: "https://billing.example.test/topup".to_owned(),
            grant_token: Some("test-grant-token".into()),
            ..PaymentsConfig::default()
        }
    }

    fn parameters(now: i64) -> CheckoutParameters {
        CheckoutParameters {
            account_id: "account-1".to_owned(),
            purpose: CheckoutPurpose::Topup,
            plan_id: String::new(),
            amount_microdollars: 20_000_000,
            issued_at: now,
            expires_at: now + CHECKOUT_LIFETIME_SECONDS,
            signature: String::new(),
        }
    }

    fn signed(mut parameters: CheckoutParameters, key: &str) -> CheckoutParameters {
        let payload = checkout_payload(
            &parameters.account_id,
            parameters.purpose,
            &parameters.plan_id,
            parameters.amount_microdollars,
            parameters.issued_at,
            parameters.expires_at,
        );
        parameters.signature = hex(&hmac_sha256(key.as_bytes(), payload.as_bytes()));
        parameters
    }

    #[test]
    fn rfc4231_vectors_lock_the_hmac() {
        assert_eq!(
            hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac_sha256(&[0xaa; 20], &[0xdd; 50])),
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
        );
        let long_key = [0xaa; 131];
        assert_eq!(
            hex(&hmac_sha256(
                &long_key,
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn a_signed_checkout_verifies_until_it_expires() {
        let config = config();
        let now = 1_800_000_000;
        let parameters = signed(parameters(now), "test-signing-key");
        assert!(verify_checkout(&config, &parameters, now));
        assert!(verify_checkout(&config, &parameters, now + 60));
        assert!(!verify_checkout(
            &config,
            &parameters,
            parameters.expires_at + 1
        ));
    }

    #[test]
    fn a_tampered_amount_or_account_fails_verification() {
        let config = config();
        let now = 1_800_000_000;
        let mut tampered = signed(parameters(now), "test-signing-key");
        tampered.amount_microdollars += 1_000_000;
        assert!(!verify_checkout(&config, &tampered, now));
        let mut moved = signed(parameters(now), "test-signing-key");
        moved.account_id = "account-2".to_owned();
        assert!(!verify_checkout(&config, &moved, now));
    }

    #[test]
    fn a_checkout_link_lasts_fifteen_minutes_at_most() {
        let config = config();
        let now = 1_800_000_000;
        let mut parameters = signed(parameters(now), "test-signing-key");
        parameters.expires_at = parameters.issued_at + CHECKOUT_LIFETIME_SECONDS + 1;
        assert!(!verify_checkout(&config, &parameters, now));
    }

    #[test]
    fn the_canonical_form_is_version_prefixed_and_stable() {
        assert_eq!(
            checkout_payload(
                "account-1",
                CheckoutPurpose::Plan,
                "plan-1",
                20_000_000,
                100,
                1_000
            ),
            "v1|account-1|plan|plan-1|20000000|100|1000"
        );
    }

    #[test]
    fn the_checkout_url_carries_the_signature_and_no_secret() {
        let config = config();
        let url = checkout_url(
            &config,
            "account-1",
            CheckoutPurpose::Topup,
            "",
            20_000_000,
            1_800_000_000,
        )
        .expect("signed url");
        assert!(url.starts_with("https://billing.example.test/checkout?account=account-1"));
        assert!(url.contains("purpose=topup"));
        assert!(url.contains("sig="));
        assert!(!url.contains("test-signing-key"));
        assert!(!url.contains("test-grant-token"));
    }

    #[test]
    fn an_amount_above_the_ceiling_never_reaches_a_signature() {
        let config = config();
        assert!(matches!(
            checkout_url(
                &config,
                "account-1",
                CheckoutPurpose::Topup,
                "",
                config.max_amount_microdollars + 1,
                1_800_000_000
            ),
            Err(BillingError::InvalidPayment)
        ));
    }

    #[test]
    fn a_missing_signing_key_builds_no_link() {
        let mut config = config();
        config.signing_key = None;
        assert!(matches!(
            checkout_url(
                &config,
                "account-1",
                CheckoutPurpose::Topup,
                "",
                1_000_000,
                1
            ),
            Err(BillingError::PaymentsUnavailable)
        ));
    }

    #[test]
    fn the_grant_credential_is_compared_exactly_and_never_admits_an_empty_value() {
        let config = config();
        assert!(credential_matches(&config, Some("test-grant-token")));
        // HTTP allows optional whitespace around a field value, and the shared
        // header parser already strips it, so the comparison normalizes it
        // too. Every other difference is a refusal.
        assert!(credential_matches(&config, Some("  test-grant-token ")));
        assert!(!credential_matches(&config, Some("test-grant-token2")));
        assert!(!credential_matches(&config, Some("test-grant-toke")));
        assert!(!credential_matches(&config, Some("")));
        assert!(!credential_matches(&config, Some("   ")));
        assert!(!credential_matches(&config, None));
        let mut missing = config;
        missing.grant_token = None;
        assert!(!credential_matches(&missing, Some("test-grant-token")));
    }

    #[test]
    fn purposes_round_trip_and_reject_anything_else() {
        assert_eq!(CheckoutPurpose::parse("plan"), Some(CheckoutPurpose::Plan));
        assert_eq!(
            CheckoutPurpose::parse("topup"),
            Some(CheckoutPurpose::Topup)
        );
        assert_eq!(CheckoutPurpose::parse("refund"), None);
    }
}
