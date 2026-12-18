//! Delivery policy, transport orchestration, and public persistence operation facade.

use std::time::{Duration, Instant};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use serde::Deserialize;

use crate::{
    billing::{
        BillingError, contract::SettlementContract, settlement::SettlementTokens,
        tariff::TariffPrice,
    },
    config::BillingConfig,
    db::{Database, domains::billing_delivery as repository},
    providers::{ProviderHttpClient, ProviderHttpConfig},
};

pub const RESPONSE_BODY_LIMIT: usize = 16 * 1024;
pub const DELIVERY_PASS_DEADLINE: Duration = Duration::from_secs(60);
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
        let (origin, target) = config
            .endpoint_parts()
            .ok_or(BillingError::DeliveryClientConfiguration)?;
        let token = config
            .resolved_token()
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

pub async fn run_pass(
    database: &Database,
    delivery: &BillingDeliveryClient,
) -> Result<(), BillingError> {
    let rows = repository::read_due(database, i64::from(delivery.batch_size)).await?;
    let deadline = Instant::now() + DELIVERY_PASS_DEADLINE;
    for row in rows {
        if Instant::now() >= deadline {
            break;
        }
        let result = send_one(&delivery.client, &delivery.target, &delivery.token, &row).await;
        repository::record_result(database, &row, result).await?;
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
