//! Bounded push delivery for durable settlement records.

use std::time::{Duration, Instant};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use serde::Deserialize;
use tokio_rusqlite::rusqlite::params;

use crate::{
    billing::{
        BillingError, contract::SettlementContract, settlement::SettlementTokens,
        tariff::TariffPrice,
    },
    config::BillingConfig,
    db::Database,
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
struct StoredSettlement {
    settlement_id: String,
    request_id: String,
    user_id: String,
    plan_id: Option<String>,
    plan_assignment_version: Option<i64>,
    tariff_revision: i64,
    tokens: SettlementTokens,
    price: TariffPrice,
    amount_microdollars: i64,
    created_at: String,
    attempts: i64,
    cycle_expired: bool,
}

#[derive(Deserialize)]
struct ReceiverBody {
    reference: Option<String>,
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

fn read_due(
    database: &Database,
    limit: i64,
) -> impl std::future::Future<Output = Result<Vec<StoredSettlement>, crate::db::DatabaseError>> + Send + '_
{
    database.call(move |connection| {
        let mut statement = connection.prepare(
            "SELECT s.settlement_id, s.request_id, s.user_id, s.plan_id,
                    s.plan_assignment_version, s.tariff_revision, s.input_tokens,
                    s.output_tokens, s.cache_read_tokens, s.cache_write_tokens,
                    s.reasoning_tokens, s.input_price, s.output_price,
                    s.cache_read_price, s.cache_write_price, s.amount_microdollars,
                    s.free, s.created_at, d.attempts,
                    CASE WHEN julianday('now') >= julianday(d.cycle_started_at, '+7 days') THEN 1 ELSE 0 END
             FROM billing_settlements AS s
             JOIN billing_settlement_delivery AS d USING (settlement_id)
             WHERE d.state = 'pending' AND d.next_attempt_at <= CURRENT_TIMESTAMP
             ORDER BY d.next_attempt_at, d.settlement_id LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            let free = row.get::<_, i64>(16)? != 0;
            Ok(StoredSettlement {
                settlement_id: row.get(0)?, request_id: row.get(1)?, user_id: row.get(2)?,
                plan_id: row.get(3)?, plan_assignment_version: row.get(4)?,
                tariff_revision: row.get(5)?,
                tokens: SettlementTokens { input: row.get(6)?, output: row.get(7)?,
                    cache_read: row.get(8)?, cache_write: row.get(9)?, reasoning: row.get(10)? },
                price: TariffPrice { provider_id: String::new(), model_id: String::new(),
                    input_price: row.get(11)?, output_price: row.get(12)?,
                    cache_read_price: row.get(13)?, cache_write_price: row.get(14)?, free },
                amount_microdollars: row.get(15)?, created_at: row.get(17)?,
                attempts: row.get(18)?, cycle_expired: row.get::<_, i64>(19)? != 0,
            })
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })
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

async fn record_result(
    database: &Database,
    row: &StoredSettlement,
    result: DeliveryClass,
) -> Result<(), crate::db::DatabaseError> {
    let next_attempt = row.attempts.saturating_add(1);
    let terminal_by_attempts = next_attempt >= DELIVERY_MAX_ATTEMPTS;
    let cycle_expired = row.cycle_expired;
    let settlement_id = row.settlement_id.clone();
    database.with_transaction(move |connection| {
        match result {
            DeliveryClass::Delivered(reference) => {
                connection.execute(
                    "UPDATE billing_settlement_delivery SET state = 'delivered', attempts = attempts + 1,
                     last_outcome = 'delivered', reference = COALESCE(?2, reference),
                     delivered_at = CURRENT_TIMESTAMP, next_attempt_at = NULL
                     WHERE settlement_id = ?1 AND state = 'pending'",
                    params![settlement_id, reference],
                )?;
            }
            DeliveryClass::Terminal(reason) => {
                connection.execute(
                    "UPDATE billing_settlement_delivery SET state = 'failed', attempts = attempts + 1,
                     last_outcome = ?2, next_attempt_at = NULL
                     WHERE settlement_id = ?1 AND state = 'pending'",
                    params![settlement_id, reason],
                )?;
            }
            DeliveryClass::Retryable(reason) if terminal_by_attempts || cycle_expired => {
                connection.execute(
                    "UPDATE billing_settlement_delivery SET state = 'failed', attempts = attempts + 1,
                     last_outcome = ?2, next_attempt_at = NULL
                     WHERE settlement_id = ?1 AND state = 'pending'",
                    params![settlement_id, reason],
                )?;
            }
            DeliveryClass::Retryable(reason) => {
                let delay = backoff(u32::try_from(next_attempt).unwrap_or(u32::MAX)).as_secs() as i64;
                connection.execute(
                    "UPDATE billing_settlement_delivery SET attempts = attempts + 1,
                     last_outcome = ?2, next_attempt_at = datetime('now', '+' || ?3 || ' seconds')
                     WHERE settlement_id = ?1 AND state = 'pending'",
                    params![settlement_id, reason, delay],
                )?;
            }
        }
        Ok(())
    }).await
}

/// Deliver one bounded due batch. No SQLite transaction is held across network
/// I/O; transport and response bodies are independently bounded.
pub async fn run_pass(
    database: &Database,
    delivery: &BillingDeliveryClient,
) -> Result<(), BillingError> {
    let rows = read_due(database, i64::from(delivery.batch_size)).await?;
    let deadline = Instant::now() + DELIVERY_PASS_DEADLINE;
    for row in rows {
        if Instant::now() >= deadline {
            break;
        }
        let result = send_one(&delivery.client, &delivery.target, &delivery.token, &row).await;
        record_result(database, &row, result).await?;
    }
    Ok(())
}

/// What a manual retry did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryOutcome {
    /// The record was `failed` and now has a fresh delivery cycle.
    Reopened,
    /// No settlement carries that id.
    NotFound,
    /// The record exists but is not waiting on a retry, so nothing was re-sent.
    NotFailed,
}

/// Reopen a terminal row in a fresh bounded delivery cycle and record the
/// operator action. The settlement id, the body, and the key are unchanged.
///
/// A retry of a record that is not `failed` changes nothing: the attempt is
/// still audited, because it is an operator action, but the answer says so
/// rather than implying a redelivery.
pub async fn retry(
    database: &Database,
    settlement_id: &str,
    actor_id: &str,
) -> Result<RetryOutcome, BillingError> {
    let settlement_id = settlement_id.to_owned();
    let actor_id = actor_id.to_owned();
    Ok(database
        .with_transaction(move |connection| {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM billing_settlements WHERE settlement_id = ?1)",
                [&settlement_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Ok(RetryOutcome::NotFound);
            }
            let changed = connection.execute(
                "UPDATE billing_settlement_delivery SET state = 'pending', attempts = 0,
             cycle_started_at = CURRENT_TIMESTAMP, next_attempt_at = CURRENT_TIMESTAMP,
             last_outcome = NULL, reference = NULL, delivered_at = NULL,
             manual_retries = manual_retries + 1 WHERE settlement_id = ?1 AND state = 'failed'",
                [&settlement_id],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
             VALUES (?1, 'billing_settlement_retry', 'billing_settlement', ?2, CURRENT_TIMESTAMP)",
                params![actor_id, settlement_id],
            )?;
            Ok(if changed == 1 {
                RetryOutcome::Reopened
            } else {
                RetryOutcome::NotFailed
            })
        })
        .await?)
}

pub async fn delivery_counts(database: &Database) -> Result<(i64, i64, i64), BillingError> {
    Ok(database
        .call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(state = 'pending'), 0), COALESCE(SUM(state = 'delivered'), 0),
                    COALESCE(SUM(state = 'failed'), 0) FROM billing_settlement_delivery",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await?)
}

#[derive(Debug, Clone)]
pub struct SettlementAdminRow {
    pub settlement_id: String,
    pub request_id: String,
    pub user_id: String,
    pub amount_microdollars: i64,
    pub free: bool,
    pub created_at: String,
    pub state: String,
    pub attempts: i64,
    pub last_outcome: Option<String>,
    pub reference: Option<String>,
    pub delivered_at: Option<String>,
}

/// Return a bounded newest-first operator view of settlement and delivery facts.
pub async fn list_settlements(
    database: &Database,
    limit: u32,
) -> Result<Vec<SettlementAdminRow>, BillingError> {
    let limit = i64::from(limit.clamp(1, 200));
    Ok(database.call(move |connection| {
        let mut statement = connection.prepare(
            "SELECT s.settlement_id, s.request_id, s.user_id, s.amount_microdollars,
                    s.free, s.created_at, d.state, d.attempts, d.last_outcome, d.reference, d.delivered_at
             FROM billing_settlements AS s JOIN billing_settlement_delivery AS d USING (settlement_id)
             ORDER BY s.created_at DESC, s.settlement_id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| Ok(SettlementAdminRow {
            settlement_id: row.get(0)?, request_id: row.get(1)?, user_id: row.get(2)?,
            amount_microdollars: row.get(3)?, free: row.get::<_, i64>(4)? != 0,
            created_at: row.get(5)?, state: row.get(6)?, attempts: row.get(7)?,
            last_outcome: row.get(8)?, reference: row.get(9)?, delivered_at: row.get(10)?,
        }))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }).await?)
}

/// Count completed logical requests without a settlement in the fixed seven-day window.
pub async fn unbillable_request_count(database: &Database) -> Result<i64, BillingError> {
    Ok(database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM requests AS r
         LEFT JOIN billing_settlements AS s ON s.request_id = r.proxy_request_id
         WHERE r.status = 'completed' AND r.request_kind = 'logical'
           AND r.tariff_revision IS NOT NULL
           AND r.started_at >= datetime('now', '-7 days') AND s.settlement_id IS NULL",
                [],
                |row| row.get(0),
            )
        })
        .await?)
}

#[derive(serde::Serialize)]
struct ExportDelivery {
    state: String,
    attempts: i64,
    last_outcome: Option<String>,
    reference: Option<String>,
    delivered_at: Option<String>,
    next_attempt_at: Option<String>,
    manual_retries: i64,
}

#[derive(serde::Serialize)]
struct ExportRow {
    #[serde(flatten)]
    settlement: SettlementContract,
    delivery: ExportDelivery,
}

/// Export bounded contract-1 records and their delivery facts as deterministic JSON Lines.
pub async fn export_jsonl(database: &Database, limit: u32) -> Result<String, BillingError> {
    export_jsonl_range(database, limit, None, None).await
}

/// Export a stable, bounded date range. Bounds accept SQLite-supported ISO date/time forms.
pub async fn export_jsonl_range(
    database: &Database,
    limit: u32,
    since: Option<&str>,
    until: Option<&str>,
) -> Result<String, BillingError> {
    let limit = i64::from(limit.clamp(1, 2000));
    let since = since.map(str::to_owned);
    let until = until.map(str::to_owned);
    let since_check = since.clone();
    let until_check = until.clone();
    let valid_range = database
        .call(move |connection| {
            connection.query_row(
                "SELECT CASE WHEN (?1 IS NULL OR julianday(?1) IS NOT NULL)
                     AND (?2 IS NULL OR julianday(?2) IS NOT NULL)
                     AND (?1 IS NULL OR ?2 IS NULL OR julianday(?1) <= julianday(?2))
                     THEN 1 ELSE 0 END",
                params![since_check, until_check],
                |row| row.get::<_, i64>(0),
            )
        })
        .await?
        != 0;
    if !valid_range {
        return Err(BillingError::InvalidExportRange);
    }
    let rows = database.call(move |connection| {
        let mut statement = connection.prepare(
            "SELECT s.settlement_id, s.request_id, s.user_id, s.plan_id, s.plan_assignment_version,
                    s.tariff_revision, s.input_tokens, s.output_tokens, s.cache_read_tokens,
                    s.cache_write_tokens, s.reasoning_tokens, s.input_price, s.output_price,
                    s.cache_read_price, s.cache_write_price, s.amount_microdollars, s.free, s.created_at,
                    d.state, d.attempts, d.last_outcome, d.reference, d.delivered_at,
                    d.next_attempt_at, d.manual_retries
             FROM billing_settlements AS s JOIN billing_settlement_delivery AS d USING (settlement_id)
             WHERE (?2 IS NULL OR julianday(s.created_at) >= julianday(?2))
               AND (?3 IS NULL OR julianday(s.created_at) <= julianday(?3))
             ORDER BY s.created_at ASC, s.settlement_id ASC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit, since, until], |row| {
            let free = row.get::<_, i64>(16)? != 0;
            let price = TariffPrice {
                provider_id: String::new(), model_id: String::new(), input_price: row.get(11)?,
                output_price: row.get(12)?, cache_read_price: row.get(13)?,
                cache_write_price: row.get(14)?, free,
            };
            let contract = SettlementContract::new(
                row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?,
                SettlementTokens { input: row.get(6)?, output: row.get(7)?, cache_read: row.get(8)?,
                    cache_write: row.get(9)?, reasoning: row.get(10)? },
                &price, row.get(15)?, row.get(17)?,
            );
            Ok(ExportRow {
                settlement: contract,
                delivery: ExportDelivery { state: row.get(18)?, attempts: row.get(19)?,
                    last_outcome: row.get(20)?, reference: row.get(21)?, delivered_at: row.get(22)?,
                    next_attempt_at: row.get(23)?, manual_retries: row.get(24)?, },
            })
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }).await?;
    let mut output = String::new();
    for row in rows {
        output
            .push_str(&serde_json::to_string(&row).map_err(|_| BillingError::ExportSerialization)?);
        output.push('\n');
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_covers_receiver_contract_and_http_classes() {
        assert_eq!(
            classify(200, Some("accepted-1")),
            DeliveryClass::Delivered(Some("accepted-1".to_owned()))
        );
        assert_eq!(
            classify(204, None),
            DeliveryClass::Terminal("missing_reference_204".to_owned())
        );
        assert_eq!(
            classify(200, Some("  ")),
            DeliveryClass::Terminal("missing_reference_200".to_owned())
        );
        assert_eq!(
            classify(200, Some(&"r".repeat(129))),
            DeliveryClass::Terminal("missing_reference_200".to_owned())
        );
        assert_eq!(classify(409, None), DeliveryClass::Delivered(None));

        for status in [400, 401, 422] {
            assert_eq!(
                classify(status, None),
                DeliveryClass::Terminal(format!("http_status_{status}")),
                "status {status} is terminal"
            );
        }
        for status in [408, 425, 429, 500, 503] {
            assert_eq!(
                classify(status, None),
                DeliveryClass::Retryable("http_retryable"),
                "status {status} is retryable"
            );
        }
        assert_eq!(
            classify(302, None),
            DeliveryClass::Terminal("http_unexpected_302".to_owned())
        );
    }

    #[test]
    fn retry_backoff_is_exponential_and_capped() {
        assert_eq!(backoff(0), Duration::from_secs(30));
        assert_eq!(backoff(1), Duration::from_secs(30));
        assert_eq!(backoff(2), Duration::from_secs(60));
        assert_eq!(backoff(3), Duration::from_secs(120));
        assert_eq!(backoff(12), Duration::from_secs(61_440));
        assert_eq!(backoff(13), DELIVERY_MAX_BACKOFF);
        assert_eq!(backoff(u32::MAX), DELIVERY_MAX_BACKOFF);
        assert_eq!(DELIVERY_MAX_ATTEMPTS, 10);
        assert_eq!(DELIVERY_MAX_AGE, Duration::from_secs(7 * 24 * 60 * 60));
    }
}
