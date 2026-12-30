//! Bounded push delivery for durable settlement records.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

pub use crate::billing::delivery::{
    BillingDeliveryClient, DELIVERY_BASE_BACKOFF, DELIVERY_MAX_AGE, DELIVERY_MAX_ATTEMPTS,
    DELIVERY_MAX_BACKOFF, DELIVERY_PASS_DEADLINE, DeliveryClass, RESPONSE_BODY_LIMIT, backoff,
    classify,
};
use crate::billing::delivery::{ExportDelivery, ExportRow, StoredSettlement};

use crate::{
    billing::{
        BillingError, contract::SettlementContract, settlement::SettlementTokens,
        tariff::TariffPrice,
    },
    db::{
        Database,
        contract::{ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingDeliveryOperation {
    ReadDue,
    RecordResult,
    Retry,
    DeliveryCounts,
    ListSettlements,
    UnbillableRequestCount,
    ExportJsonl,
    ExportJsonlRange,
}
impl BillingDeliveryOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadDue,
        Self::RecordResult,
        Self::Retry,
        Self::DeliveryCounts,
        Self::ListSettlements,
        Self::UnbillableRequestCount,
        Self::ExportJsonl,
        Self::ExportJsonlRange,
    ];
}
pub const fn billing_delivery_operation_spec(operation: BillingDeliveryOperation) -> OperationSpec {
    use BillingDeliveryOperation::*;
    match operation {
        ReadDue
        | DeliveryCounts
        | ListSettlements
        | UnbillableRequestCount
        | ExportJsonl
        | ExportJsonlRange => OperationSpec {
            name: match operation {
                ReadDue => "billing_delivery.read_due",
                DeliveryCounts => "billing_delivery.delivery_counts",
                ListSettlements => "billing_delivery.list_settlements",
                UnbillableRequestCount => "billing_delivery.unbillable_request_count",
                ExportJsonl => "billing_delivery.export_jsonl",
                ExportJsonlRange => "billing_delivery.export_jsonl_range",
                _ => "billing_delivery.read",
            },
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RecordResult => OperationSpec {
            name: "billing_delivery.record_result",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "settlement_id primary key; serialize state/attempt update for one delivery record",
                ],
            },
        },
        Retry => OperationSpec {
            name: "billing_delivery.retry",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional failed-to-pending transition and operator audit are atomic",
                ],
            },
        },
    }
}

pub(crate) fn read_due(
    database: &Database,
    limit: i64,
) -> impl std::future::Future<Output = Result<Vec<StoredSettlement>, crate::db::DatabaseError>> + Send + '_
{
    database.sql_call(move |connection| {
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
             WHERE d.state = 'pending' AND d.next_attempt_at <= datetime('now')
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

pub(crate) async fn record_result(
    database: &Database,
    row: &StoredSettlement,
    result: DeliveryClass,
) -> Result<(), crate::db::DatabaseError> {
    let expected_attempts = row.attempts;
    let settlement_id = row.settlement_id.clone();
    database
        .sql_transaction_by_name("billing_delivery.record_result", move |connection| {
            let lock = connection.row_lock_clause();
            let query = format!(
                "SELECT state, attempts,
                    CASE WHEN julianday('now') >= julianday(cycle_started_at, '+7 days')
                         THEN 1 ELSE 0 END
             FROM billing_settlement_delivery WHERE settlement_id = ?1{lock}"
            );
            let current: Option<(String, i64, i64)> = connection
                .query_row(&query, [&settlement_id], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .optional()?;
            let Some((state, attempts, cycle_expired)) = current else {
                return Ok(());
            };
            // A due-row snapshot can be consumed by more than one worker. Only
            // the result for the attempt count it observed may advance the row.
            if state != "pending" || attempts != expected_attempts {
                return Ok(());
            }
            let next_attempt = attempts.saturating_add(1);
            let terminal_by_attempts = next_attempt >= DELIVERY_MAX_ATTEMPTS;
            let cycle_expired = cycle_expired != 0;
            match result.clone() {
                DeliveryClass::Delivered(reference) => {
                    connection.execute(
                        "UPDATE billing_settlement_delivery SET state = 'delivered', attempts = ?2,
                     last_outcome = 'delivered', reference = COALESCE(?4, reference),
                     delivered_at = datetime('now'), next_attempt_at = NULL
                     WHERE settlement_id = ?1 AND state = 'pending' AND attempts = ?3",
                        params![settlement_id, next_attempt, attempts, reference],
                    )?;
                }
                DeliveryClass::Terminal(reason) => {
                    connection.execute(
                        "UPDATE billing_settlement_delivery SET state = 'failed', attempts = ?2,
                     last_outcome = ?4, next_attempt_at = NULL
                     WHERE settlement_id = ?1 AND state = 'pending' AND attempts = ?3",
                        params![settlement_id, next_attempt, attempts, reason],
                    )?;
                }
                DeliveryClass::Retryable(reason) if terminal_by_attempts || cycle_expired => {
                    connection.execute(
                        "UPDATE billing_settlement_delivery SET state = 'failed', attempts = ?2,
                     last_outcome = ?4, next_attempt_at = NULL
                     WHERE settlement_id = ?1 AND state = 'pending' AND attempts = ?3",
                        params![settlement_id, next_attempt, attempts, reason],
                    )?;
                }
                DeliveryClass::Retryable(reason) => {
                    let delay =
                        backoff(u32::try_from(next_attempt).unwrap_or(u32::MAX)).as_secs() as i64;
                    connection.execute(
                        "UPDATE billing_settlement_delivery SET attempts = ?2,
                     last_outcome = ?5, next_attempt_at = datetime('now', '+' || ?4 || ' seconds')
                     WHERE settlement_id = ?1 AND state = 'pending' AND attempts = ?3",
                        params![settlement_id, next_attempt, attempts, delay, reason],
                    )?;
                }
            }
            Ok(())
        })
        .await
}

/// Deliver one bounded due batch. No SQLite transaction is held across network
/// I/O; transport and response bodies are independently bounded.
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
        .sql_transaction_by_name("billing_delivery.retry", move |connection| {
            let lock = connection.row_lock_clause();
            let settlement_query = format!(
                "SELECT settlement_id FROM billing_settlements WHERE settlement_id = ?1{lock}"
            );
            let exists = connection
                .query_row(&settlement_query, [&settlement_id], |row| {
                    row.get::<_, String>(0)
                })
                .optional()?
                .is_some();
            if !exists {
                return Ok(RetryOutcome::NotFound);
            }
            let delivery_query = format!(
                "SELECT state FROM billing_settlement_delivery WHERE settlement_id = ?1{lock}"
            );
            let state: Option<String> = connection
                .query_row(&delivery_query, [&settlement_id], |row| row.get(0))
                .optional()?;
            let changed = if state.as_deref() == Some("failed") {
                connection.execute(
                    "UPDATE billing_settlement_delivery SET state = 'pending', attempts = 0,
                 cycle_started_at = datetime('now'), next_attempt_at = datetime('now'),
                 last_outcome = NULL, reference = NULL, delivered_at = NULL,
                 manual_retries = manual_retries + 1 WHERE settlement_id = ?1 AND state = 'failed'",
                    [&settlement_id],
                )?
            } else {
                0
            };
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
             VALUES (?1, 'billing_settlement_retry', 'billing_settlement', ?2, datetime('now'))",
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
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(CASE WHEN state = 'pending' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN state = 'delivered' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN state = 'failed' THEN 1 ELSE 0 END), 0)
                    FROM billing_settlement_delivery",
                sql::params![],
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
    Ok(database.sql_call(move |connection| {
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
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM requests AS r
         LEFT JOIN billing_settlements AS s ON s.request_id = r.proxy_request_id
         WHERE r.status = 'completed' AND r.request_kind = 'logical'
           AND r.tariff_revision IS NOT NULL
           AND r.started_at >= datetime('now', '-7 days') AND s.settlement_id IS NULL",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await?)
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
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT CASE WHEN (CAST(?1 AS TEXT) IS NULL OR julianday(CAST(?1 AS TEXT)) IS NOT NULL)
                     AND (CAST(?2 AS TEXT) IS NULL OR julianday(CAST(?2 AS TEXT)) IS NOT NULL)
                     AND (CAST(?1 AS TEXT) IS NULL OR CAST(?2 AS TEXT) IS NULL
                          OR julianday(CAST(?1 AS TEXT)) <= julianday(CAST(?2 AS TEXT)))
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
    let rows = database.sql_call(move |connection| {
        let mut statement = connection.prepare(
            "SELECT s.settlement_id, s.request_id, s.user_id, s.plan_id, s.plan_assignment_version,
                    s.tariff_revision, s.input_tokens, s.output_tokens, s.cache_read_tokens,
                    s.cache_write_tokens, s.reasoning_tokens, s.input_price, s.output_price,
                    s.cache_read_price, s.cache_write_price, s.amount_microdollars, s.free, s.created_at,
                    d.state, d.attempts, d.last_outcome, d.reference, d.delivered_at,
                    d.next_attempt_at, d.manual_retries
             FROM billing_settlements AS s JOIN billing_settlement_delivery AS d USING (settlement_id)
             WHERE (CAST(?2 AS TEXT) IS NULL
                    OR julianday(s.created_at) >= julianday(CAST(?2 AS TEXT)))
               AND (CAST(?3 AS TEXT) IS NULL
                    OR julianday(s.created_at) <= julianday(CAST(?3 AS TEXT)))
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
    use crate::billing::delivery::*;
    use std::time::Duration;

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
