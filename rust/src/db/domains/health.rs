//! Typed durable health operations; parsing and hydration remain in health.

use tokio_rusqlite::rusqlite::{self, OptionalExtension, params};

use crate::{
    db::contract::{ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec},
    db::{Database, DatabaseError},
    health::{AccountBackoffRecord, EvidenceProvenance, QuarantineKey, QuarantineState},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthOperation {
    ReadBackoffs,
    UpsertBackoff,
    ClearBackoffs,
    ExpireBackoffs,
    ReadQuarantines,
    UpsertQuarantine,
    ClearQuarantine,
    ExpireQuarantines,
}

impl HealthOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadBackoffs,
        Self::UpsertBackoff,
        Self::ClearBackoffs,
        Self::ExpireBackoffs,
        Self::ReadQuarantines,
        Self::UpsertQuarantine,
        Self::ClearQuarantine,
        Self::ExpireQuarantines,
    ];
}

pub const fn health_operation_spec(operation: HealthOperation) -> OperationSpec {
    use HealthOperation::*;
    match operation {
        ReadBackoffs | ReadQuarantines => OperationSpec {
            name: match operation {
                ReadBackoffs => "health.read_backoffs",
                ReadQuarantines => "health.read_quarantines",
                _ => unreachable!(),
            },
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        UpsertBackoff | ClearBackoffs | ExpireBackoffs | UpsertQuarantine | ClearQuarantine
        | ExpireQuarantines => OperationSpec {
            name: match operation {
                UpsertBackoff => "health.upsert_backoff",
                ClearBackoffs => "health.clear_backoffs",
                ExpireBackoffs => "health.expire_backoffs",
                UpsertQuarantine => "health.upsert_quarantine",
                ClearQuarantine => "health.clear_quarantine",
                ExpireQuarantines => "health.expire_quarantines",
                _ => unreachable!(),
            },
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["each health state mutation is one atomic SQLite command"],
            },
        },
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RawBackoff {
    pub id: i64,
    pub account_id: i64,
    pub model_id: Option<String>,
    pub reason: String,
    pub status_code: Option<i64>,
    pub error_class: Option<String>,
    pub consecutive_failures: i64,
    pub backoff_until: Option<String>,
    pub last_failure_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(crate) struct RawQuarantine {
    pub id: i64,
    pub provider_id: String,
    pub account_id: String,
    pub canonical_model_id: String,
    pub upstream_model_id: Option<String>,
    pub upstream_protocol: String,
    pub state: String,
    pub evidence_provenance: String,
    pub reason: String,
    pub first_observed: String,
    pub last_observed: String,
    pub observation_count: i64,
    pub expiry: Option<String>,
    pub cleared_at: Option<String>,
    pub clear_reason: Option<String>,
    pub last_status_code: Option<i64>,
    pub last_error_class: Option<String>,
}

pub struct QuarantineWrite {
    pub key: QuarantineKey,
    pub state: QuarantineState,
    pub evidence_provenance: EvidenceProvenance,
    pub reason: String,
    pub first_observed: String,
    pub last_observed: String,
    pub observation_count: u32,
    pub expiry: Option<String>,
    pub cleared_at: Option<String>,
    pub clear_reason: Option<String>,
    pub last_status_code: Option<u16>,
    pub last_error_class: Option<String>,
}

pub(crate) async fn read_backoffs(
    database: &Database,
    query_limit: i64,
) -> Result<Vec<RawBackoff>, DatabaseError> {
    database
        .call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT id,account_id,model_id,reason,status_code,error_class,consecutive_failures,backoff_until,last_failure_at,updated_at FROM account_backoffs ORDER BY account_id,model_id,reason LIMIT ?1",
            )?;
            statement
                .query_map([query_limit], |row| {
                    Ok(RawBackoff {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        model_id: row.get(2)?,
                        reason: row.get(3)?,
                        status_code: row.get(4)?,
                        error_class: row.get(5)?,
                        consecutive_failures: row.get(6)?,
                        backoff_until: row.get(7)?,
                        last_failure_at: row.get(8)?,
                        updated_at: row.get(9)?,
                    })
                })?
                .collect()
        })
        .await
}

pub async fn upsert_backoff(
    database: &Database,
    record: AccountBackoffRecord,
    last_failure_at: String,
    backoff_until: Option<String>,
) -> Result<(), DatabaseError> {
    database
        .with_transaction(move |connection| {
            let reason = record.reason.as_str();
            let existing: Option<i64> = connection
                .query_row(
                    "SELECT id FROM account_backoffs WHERE account_id=?1 AND model_id IS ?2 AND reason=?3",
                    params![record.account_id, record.model_id, reason],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                connection.execute(
                    "UPDATE account_backoffs SET status_code=?1,error_class=?2,consecutive_failures=?3,backoff_until=?4,last_failure_at=?5,updated_at=?5 WHERE id=?6",
                    params![record.status_code.map(i64::from), record.error_class, i64::from(record.consecutive_failures), backoff_until, last_failure_at, id],
                )?;
            } else {
                connection.execute(
                    "INSERT INTO account_backoffs (account_id,model_id,reason,status_code,error_class,consecutive_failures,backoff_until,last_failure_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8)",
                    params![record.account_id, record.model_id, reason, record.status_code.map(i64::from), record.error_class, i64::from(record.consecutive_failures), backoff_until, last_failure_at],
                )?;
            }
            Ok(())
        })
        .await
}

pub async fn clear_backoffs(
    database: &Database,
    account_id: i64,
    model_id: Option<String>,
    reason_names: Vec<String>,
) -> Result<usize, DatabaseError> {
    database
        .with_transaction(move |connection| {
            let mut sql = String::from("DELETE FROM account_backoffs WHERE account_id = ?1");
            let mut values: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(account_id)];
            let reason_start = if let Some(model_id) = model_id {
                sql.push_str(" AND (model_id IS NULL OR model_id = ?2)");
                values.push(Box::new(model_id));
                3
            } else {
                sql.push_str(" AND model_id IS NULL");
                2
            };
            if !reason_names.is_empty() {
                sql.push_str(" AND reason IN (");
                sql.push_str(
                    &(0..reason_names.len())
                        .map(|index| format!("?{}", index + reason_start))
                        .collect::<Vec<_>>()
                        .join(","),
                );
                sql.push(')');
                for reason in reason_names {
                    values.push(Box::new(reason));
                }
            }
            let refs: Vec<&dyn rusqlite::ToSql> =
                values.iter().map(|value| value.as_ref()).collect();
            connection.execute(&sql, refs.as_slice())
        })
        .await
}

pub async fn expire_backoffs(database: &Database, now: String) -> Result<usize, DatabaseError> {
    database
        .with_transaction(move |connection| {
            connection.execute(
                "DELETE FROM account_backoffs WHERE backoff_until IS NOT NULL AND backoff_until <= ?1",
                [now],
            )
        })
        .await
}

pub(crate) async fn read_quarantines(
    database: &Database,
    query_limit: i64,
) -> Result<Vec<RawQuarantine>, DatabaseError> {
    database
        .call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT id,provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol,state,evidence_provenance,reason,first_observed,last_observed,observation_count,expiry,cleared_at,clear_reason,last_status_code,last_error_class FROM model_quarantine ORDER BY last_observed DESC LIMIT ?1",
            )?;
            statement
                .query_map([query_limit], raw_quarantine_from_row)?
                .collect()
        })
        .await
}

pub async fn upsert_quarantine(
    database: &Database,
    entry: QuarantineWrite,
) -> Result<(), DatabaseError> {
    database
        .with_transaction(move |connection| {
            let key = &entry.key;
            let existing: Option<i64> = connection
                .query_row(
                    "SELECT id FROM model_quarantine WHERE provider_id=?1 AND account_id=?2 AND canonical_model_id=?3 AND upstream_model_id IS ?4 AND upstream_protocol=?5",
                    params![key.provider_id, key.account_id, key.canonical_model_id, key.upstream_model_id, key.upstream_protocol],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = existing {
                connection.execute(
                    "UPDATE model_quarantine SET state=?1,evidence_provenance=?2,reason=?3,last_observed=?4,observation_count=?5,expiry=?6,cleared_at=?7,clear_reason=?8,last_status_code=?9,last_error_class=?10,updated_at=CURRENT_TIMESTAMP WHERE id=?11",
                    params![entry.state.as_str(), entry.evidence_provenance.as_str(), entry.reason, entry.last_observed, i64::from(entry.observation_count), entry.expiry, entry.cleared_at, entry.clear_reason, entry.last_status_code.map(i64::from), entry.last_error_class, id],
                )?;
            } else {
                connection.execute(
                    "INSERT INTO model_quarantine (provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol,state,evidence_provenance,reason,first_observed,last_observed,observation_count,expiry,cleared_at,clear_reason,last_status_code,last_error_class) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
                    params![key.provider_id, key.account_id, key.canonical_model_id, key.upstream_model_id, key.upstream_protocol, entry.state.as_str(), entry.evidence_provenance.as_str(), entry.reason, entry.first_observed, entry.last_observed, i64::from(entry.observation_count), entry.expiry, entry.cleared_at, entry.clear_reason, entry.last_status_code.map(i64::from), entry.last_error_class],
                )?;
            }
            Ok(())
        })
        .await
}

pub async fn clear_quarantine(
    database: &Database,
    key: QuarantineKey,
    reason: String,
    now: String,
) -> Result<usize, DatabaseError> {
    database
        .with_transaction(move |connection| {
            connection.execute(
                "UPDATE model_quarantine SET state='healthy',expiry=NULL,cleared_at=?1,clear_reason=?2,updated_at=CURRENT_TIMESTAMP WHERE provider_id=?3 AND account_id=?4 AND canonical_model_id=?5 AND upstream_model_id IS ?6 AND upstream_protocol=?7",
                params![now, reason, key.provider_id, key.account_id, key.canonical_model_id, key.upstream_model_id, key.upstream_protocol],
            )
        })
        .await
}

pub async fn expire_quarantines(database: &Database, now: String) -> Result<usize, DatabaseError> {
    database
        .with_transaction(move |connection| {
            connection.execute(
                "DELETE FROM model_quarantine WHERE expiry IS NOT NULL AND expiry <= ?1 AND state IN ('suspected','quarantined')",
                [now],
            )
        })
        .await
}

fn raw_quarantine_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawQuarantine> {
    Ok(RawQuarantine {
        id: row.get(0)?,
        provider_id: row.get(1)?,
        account_id: row.get(2)?,
        canonical_model_id: row.get(3)?,
        upstream_model_id: row.get(4)?,
        upstream_protocol: row.get(5)?,
        state: row.get(6)?,
        evidence_provenance: row.get(7)?,
        reason: row.get(8)?,
        first_observed: row.get(9)?,
        last_observed: row.get(10)?,
        observation_count: row.get(11)?,
        expiry: row.get(12)?,
        cleared_at: row.get(13)?,
        clear_reason: row.get(14)?,
        last_status_code: row.get(15)?,
        last_error_class: row.get(16)?,
    })
}
