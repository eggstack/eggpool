//! Delivery policy, transport orchestration, and public persistence operation facade.

use std::{collections::HashSet, path::Path, time::Duration};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use serde::Deserialize;

use crate::{
    billing::{
        BillingError, contract::SettlementContract, drain, settlement::SettlementTokens,
        tariff::TariffPrice,
    },
    config::BillingConfig,
    db::{Database, domains::billing_delivery as repository},
    providers::{ProviderHttpClient, ProviderHttpConfig},
};

pub const RESPONSE_BODY_LIMIT: usize = 16 * 1024;
pub const DELIVERY_PASS_DEADLINE: Duration = Duration::from_secs(60);
/// Code-owned cap on concurrent settlement sends in one duty page.
pub const DELIVERY_MAX_IN_FLIGHT: usize = 8;
/// Code-owned cap on due pages one settlement duty may drain per tick.
pub const DELIVERY_MAX_BATCHES_PER_PASS: usize = 8;
pub const DELIVERY_BASE_BACKOFF: Duration = Duration::from_secs(30);
pub const DELIVERY_MAX_BACKOFF: Duration = Duration::from_secs(24 * 60 * 60);
pub const DELIVERY_MAX_ATTEMPTS: i64 = 10;
pub const DELIVERY_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryClass {
    Delivered(Option<String>),
    Retryable(&'static str),
    Terminal(String),
}

/// Total classification over status and bounded optional receiver reference.
pub fn classify(status: u16, reference: Option<&str>) -> DeliveryClass {
    if status == StatusCode::CONFLICT.as_u16() {
        return DeliveryClass::Delivered(reference.map(str::to_owned));
    }
    if (200..300).contains(&status) {
        return match reference.filter(|value| !value.trim().is_empty() && value.len() <= 128) {
            Some(value) => DeliveryClass::Delivered(Some(value.to_owned())),
            // The status is kept: the operator must be able to tell a rejected
            // credential from a rejected payload without reading a log line.
            None => DeliveryClass::Terminal(format!("missing_reference_{status}")),
        };
    }
    if matches!(status, 408 | 425 | 429) || status >= 500 {
        return DeliveryClass::Retryable("http_retryable");
    }
    if (400..500).contains(&status) {
        return DeliveryClass::Terminal(format!("http_status_{status}"));
    }
    DeliveryClass::Terminal(format!("http_unexpected_{status}"))
}

pub fn backoff(attempt: u32) -> Duration {
    let shift = attempt.saturating_sub(1).min(31);
    let multiplier = 1_u32.checked_shl(shift).unwrap_or(u32::MAX);
    DELIVERY_BASE_BACKOFF
        .saturating_mul(multiplier)
        .min(DELIVERY_MAX_BACKOFF)
}

#[derive(Debug, Clone)]
pub(crate) struct StoredSettlement {
    pub(crate) settlement_id: String,
    pub(crate) request_id: String,
    pub(crate) user_id: String,
    pub(crate) plan_id: Option<String>,
    pub(crate) plan_assignment_version: Option<i64>,
    pub(crate) tariff_revision: i64,
    pub(crate) tokens: SettlementTokens,
    pub(crate) price: TariffPrice,
    pub(crate) amount_microdollars: i64,
    pub(crate) created_at: String,
    pub(crate) attempts: i64,
    pub(crate) cycle_expired: bool,
}

#[derive(Deserialize)]
struct ReceiverBody {
    pub(crate) reference: Option<String>,
}

/// One transport and credential snapshot owned by the active runtime generation.
pub struct BillingDeliveryClient {
    client: ProviderHttpClient,
    target: String,
    token: String,
    batch_size: u32,
}

impl std::fmt::Debug for BillingDeliveryClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BillingDeliveryClient")
            .field("configured", &true)
            .field("batch_size", &self.batch_size)
            .finish_non_exhaustive()
    }
}

impl BillingDeliveryClient {
    pub fn new(config: &BillingConfig) -> Result<Self, BillingError> {
        Self::new_near(config, None)
    }

    /// Build the delivery client, resolving an environment-backed token from
    /// the process environment and the config-adjacent env file.
    pub fn new_near(
        config: &BillingConfig,
        config_path: Option<&Path>,
    ) -> Result<Self, BillingError> {
        let (origin, target) = config
            .endpoint_parts()
            .ok_or(BillingError::DeliveryClientConfiguration)?;
        let token = config
            .resolved_token_near(config_path)
            .ok_or(BillingError::DeliveryClientConfiguration)?;
        let timeout = Duration::from_secs(config.timeout_s.clamp(1, 60));
        let mut transport = ProviderHttpConfig::new(&origin)
            .map_err(|_| BillingError::DeliveryClientConfiguration)?;
        transport.connect_timeout = timeout;
        transport.read_timeout = timeout;
        transport.write_timeout = timeout;
        transport.pool_timeout = timeout;
        transport.max_request_body_bytes = 16 * 1024;
        let client = ProviderHttpClient::new(transport)
            .map_err(|_| BillingError::DeliveryClientConfiguration)?;
        Ok(Self {
            client,
            target,
            token,
            batch_size: config.batch_size.clamp(1, 128),
        })
    }
}

async fn send_one(
    client: &ProviderHttpClient,
    target: &str,
    token: &str,
    row: &StoredSettlement,
) -> DeliveryClass {
    if row.cycle_expired {
        return DeliveryClass::Terminal("cycle_expired".to_owned());
    }
    let body = SettlementContract::new(
        row.settlement_id.clone(),
        row.request_id.clone(),
        row.user_id.clone(),
        row.plan_id.clone(),
        row.plan_assignment_version,
        row.tariff_revision,
        row.tokens,
        &row.price,
        row.amount_microdollars,
        row.created_at.clone(),
    );
    let Ok(body) = serde_json::to_vec(&body) else {
        return DeliveryClass::Terminal("contract_serialization".to_owned());
    };
    let mut headers = HeaderMap::new();
    let Ok(auth) = HeaderValue::from_str(&format!("Bearer {token}")) else {
        return DeliveryClass::Terminal("credential_header_invalid".to_owned());
    };
    headers.insert(http::header::AUTHORIZATION, auth);
    headers.insert(
        http::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let Ok(key) = HeaderValue::from_str(&row.settlement_id) else {
        return DeliveryClass::Terminal("settlement_id_invalid".to_owned());
    };
    headers.insert("idempotency-key", key);
    headers.insert("eggpool-contract", HeaderValue::from_static("1"));
    let response = match client
        .send(Method::POST, target, headers, Bytes::from(body))
        .await
    {
        Ok(response) => response,
        Err(_) => return DeliveryClass::Retryable("transport_failure"),
    };
    let status = response.status.as_u16();
    let mut response = response;
    let bytes = match response.body.read_to_bytes(RESPONSE_BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) if status == StatusCode::CONFLICT.as_u16() => Bytes::new(),
        Err(_) if (200..300).contains(&status) => {
            return DeliveryClass::Terminal("response_invalid".to_owned());
        }
        Err(_) => Bytes::new(),
    };
    let reference = serde_json::from_slice::<ReceiverBody>(&bytes)
        .ok()
        .and_then(|value| value.reference)
        .filter(|value| !value.trim().is_empty() && value.len() <= 128);
    classify(status, reference.as_deref())
}

/// Drain due settlement batches within the default code-owned pass bound.
pub async fn run_pass(
    database: &Database,
    delivery: &BillingDeliveryClient,
) -> Result<(), BillingError> {
    run_pass_within(database, delivery, DELIVERY_PASS_DEADLINE).await
}

/// Drain due settlement batches within a bounded duty turn.
///
/// Each page is read from a snapshot, sent with at most
/// [`DELIVERY_MAX_IN_FLIGHT`] concurrent requests, and recorded through the
/// existing compare-and-set repository operation before the next page is
/// read. At most [`DELIVERY_MAX_BATCHES_PER_PASS`] pages and `budget` (capped
/// at [`DELIVERY_PASS_DEADLINE`]) bound one pass. A pass-local set defends
/// against a duplicate identifier across snapshots. No SQL transaction spans a
/// network send, and a deadline or cancellation leaves ambiguous rows pending
/// for an idempotent retry.
pub async fn run_pass_within(
    database: &Database,
    delivery: &BillingDeliveryClient,
    budget: Duration,
) -> Result<(), BillingError> {
    let deadline = tokio::time::Instant::now() + budget.min(DELIVERY_PASS_DEADLINE);
    let page_size = i64::from(delivery.batch_size);
    let mut seen = HashSet::new();
    for _ in 0..DELIVERY_MAX_BATCHES_PER_PASS {
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        let rows = repository::read_due(database, page_size).await?;
        if rows.is_empty() {
            break;
        }
        let full_page = rows.len() as i64 == page_size;
        let page: Vec<StoredSettlement> = rows
            .into_iter()
            .filter(|row| seen.insert(row.settlement_id.clone()))
            .collect();
        if page.is_empty() {
            break;
        }
        let client = delivery.client.clone();
        let target = delivery.target.clone();
        let token = delivery.token.clone();
        drain::drain_page(
            page,
            DELIVERY_MAX_IN_FLIGHT,
            deadline,
            move |row: StoredSettlement| {
                let client = client.clone();
                let target = target.clone();
                let token = token.clone();
                async move {
                    let result = send_one(&client, &target, &token, &row).await;
                    (row, result)
                }
            },
            |row, result| async move {
                repository::record_result(database, &row, result)
                    .await
                    .map_err(BillingError::Database)
            },
        )
        .await?;
        if !full_page {
            break;
        }
    }
    Ok(())
}

#[derive(serde::Serialize)]
pub(crate) struct ExportDelivery {
    pub(crate) state: String,
    pub(crate) attempts: i64,
    pub(crate) last_outcome: Option<String>,
    pub(crate) reference: Option<String>,
    pub(crate) delivered_at: Option<String>,
    pub(crate) next_attempt_at: Option<String>,
    pub(crate) manual_retries: i64,
}

#[derive(serde::Serialize)]
pub(crate) struct ExportRow {
    #[serde(flatten)]
    pub(crate) settlement: SettlementContract,
    pub(crate) delivery: ExportDelivery,
}

/// Export settlement and delivery facts through the typed persistence operation.
pub async fn export_jsonl(database: &Database, limit: u32) -> Result<String, BillingError> {
    repository::export_jsonl(database, limit).await
}

/// Export a stable, bounded settlement date range.
pub async fn export_jsonl_range(
    database: &Database,
    limit: u32,
    since: Option<&str>,
    until: Option<&str>,
) -> Result<String, BillingError> {
    repository::export_jsonl_range(database, limit, since, until).await
}

pub use crate::db::domains::billing_delivery::{
    BillingDeliveryOperation, RetryOutcome, SettlementAdminRow, billing_delivery_operation_spec,
    delivery_counts, list_settlements, retry, unbillable_request_count,
};
