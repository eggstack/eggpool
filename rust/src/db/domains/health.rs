//! Typed durable health operations; parsing and hydration remain in health.
use crate::db::sql;

use crate::db::sql::params;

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

fn raw_backoff_from_row(row: &sql::Row<'_>) -> sql::Result<RawBackoff> {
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
}

pub(crate) async fn read_backoffs(
    database: &Database,
    query_limit: i64,
) -> Result<Vec<RawBackoff>, DatabaseError> {
    database.sql_call(move |connection| {
        let mut statement = connection.prepare(
            "SELECT id,account_id,model_id,reason,status_code,error_class,consecutive_failures,backoff_until,last_failure_at,updated_at FROM account_backoffs ORDER BY account_id,model_id NULLS FIRST,reason,id LIMIT ?1",
        )?;
        statement
            .query_map([query_limit], raw_backoff_from_row)?
            .collect()
    })
    .await
}

/// Read every durable backoff row, in a deterministic order, with no limit.
///
/// Visibility hydration and sync must see the complete table: a bounded
/// inspection limit cannot be allowed to drop active durable effects.
pub(crate) async fn read_all_backoffs(
    database: &Database,
) -> Result<Vec<RawBackoff>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT id,account_id,model_id,reason,status_code,error_class,consecutive_failures,backoff_until,last_failure_at,updated_at FROM account_backoffs ORDER BY account_id,model_id NULLS FIRST,reason,id",
            )?;
            statement.query_map(params![], raw_backoff_from_row)?.collect()
        })
        .await
}

pub async fn upsert_backoff(
    database: &Database,
    record: AccountBackoffRecord,
    last_failure_at: String,
    backoff_until: Option<String>,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("health.upsert_backoff",move |connection| {
            let reason = record.reason.as_str();
            let upsert_sql = if record.model_id.is_some() {
                "INSERT INTO account_backoffs (account_id,model_id,reason,status_code,error_class,consecutive_failures,backoff_until,last_failure_at,updated_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8) \
                 ON CONFLICT(account_id,model_id,reason) DO UPDATE SET \
                     status_code=excluded.status_code,error_class=excluded.error_class, \
                     consecutive_failures=excluded.consecutive_failures, \
                     backoff_until=excluded.backoff_until,last_failure_at=excluded.last_failure_at, \
                     updated_at=excluded.updated_at"
            } else {
                "INSERT INTO account_backoffs (account_id,model_id,reason,status_code,error_class,consecutive_failures,backoff_until,last_failure_at,updated_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8) \
                 ON CONFLICT(account_id,reason) WHERE model_id IS NULL DO UPDATE SET \
                     status_code=excluded.status_code,error_class=excluded.error_class, \
                     consecutive_failures=excluded.consecutive_failures, \
                     backoff_until=excluded.backoff_until,last_failure_at=excluded.last_failure_at, \
                     updated_at=excluded.updated_at"
            };
            connection.execute(
                upsert_sql,
                params![
                    record.account_id,
                    record.model_id,
                    reason,
                    record.status_code.map(i64::from),
                    record.error_class,
                    i64::from(record.consecutive_failures),
                    backoff_until,
                    last_failure_at,
                ],
            )?;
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
        .sql_transaction_by_name("health.clear_backoffs", move |connection| {
            let mut sql = String::from("DELETE FROM account_backoffs WHERE account_id = ?1");
            let mut values: Vec<Box<dyn sql::ToSql>> = vec![Box::new(account_id)];
            let reason_start = if let Some(model_id) = model_id.as_deref() {
                sql.push_str(" AND (model_id IS NULL OR model_id = ?2)");
                values.push(Box::new(model_id.to_owned()));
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
                for reason in &reason_names {
                    values.push(Box::new(reason.clone()));
                }
            }
            let refs: Vec<&dyn sql::ToSql> = values.iter().map(|value| value.as_ref()).collect();
            connection.execute(&sql, refs.as_slice())
        })
        .await
}

/// Delete the model-scoped backoff rows one model success clears.
///
/// A success resets only the model's own disable and escalation rung; an
/// account-wide cooldown is not cleared here, matching the in-memory
/// success transition that leaves an active rate-limit backoff in place.
pub async fn clear_model_backoffs(
    database: &Database,
    account_id: i64,
    model_id: String,
) -> Result<usize, DatabaseError> {
    database
        .sql_transaction_by_name("health.clear_backoffs", move |connection| {
            connection.execute(
                "DELETE FROM account_backoffs WHERE account_id = ?1 AND model_id = ?2",
                params![account_id, model_id],
            )
        })
        .await
}

pub async fn expire_backoffs(database: &Database, now: String) -> Result<usize, DatabaseError> {
    database.sql_transaction_by_name("health.expire_backoffs",move |connection| {
            connection.execute(
                "DELETE FROM account_backoffs WHERE backoff_until IS NOT NULL AND backoff_until <= ?1",
                [&now],
            )
        })
        .await
}

pub(crate) async fn read_quarantines(
    database: &Database,
    query_limit: i64,
) -> Result<Vec<RawQuarantine>, DatabaseError> {
    database.sql_call(move |connection| {
        let mut statement = connection.prepare(
            "SELECT id,provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol,state,evidence_provenance,reason,first_observed,last_observed,observation_count,expiry,cleared_at,clear_reason,last_status_code,last_error_class FROM model_quarantine ORDER BY last_observed DESC,id DESC LIMIT ?1",
        )?;
        statement
            .query_map([query_limit], raw_quarantine_from_row)?
            .collect()
    })
    .await
}

/// Read every durable quarantine row, in a deterministic order, with no limit.
///
/// Visibility hydration and sync must see the complete table: a bounded
/// inspection limit cannot be allowed to drop active durable effects.
pub(crate) async fn read_all_quarantines(
    database: &Database,
) -> Result<Vec<RawQuarantine>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT id,provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol,state,evidence_provenance,reason,first_observed,last_observed,observation_count,expiry,cleared_at,clear_reason,last_status_code,last_error_class FROM model_quarantine ORDER BY last_observed DESC,id DESC",
            )?;
            statement.query_map(params![], raw_quarantine_from_row)?.collect()
        })
        .await
}

pub async fn upsert_quarantine(
    database: &Database,
    entry: QuarantineWrite,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("health.upsert_quarantine",move |connection| {
            let key = &entry.key;
            let upsert_sql = if key.upstream_model_id.is_some() {
                "INSERT INTO model_quarantine (provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol,state,evidence_provenance,reason,first_observed,last_observed,observation_count,expiry,cleared_at,clear_reason,last_status_code,last_error_class) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16) \
                 ON CONFLICT(provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol) DO UPDATE SET \
                     state=excluded.state,evidence_provenance=excluded.evidence_provenance, \
                     reason=excluded.reason,last_observed=excluded.last_observed, \
                     observation_count=excluded.observation_count,expiry=excluded.expiry, \
                     cleared_at=excluded.cleared_at,clear_reason=excluded.clear_reason, \
                     last_status_code=excluded.last_status_code,last_error_class=excluded.last_error_class, \
                     updated_at=datetime('now')"
            } else {
                "INSERT INTO model_quarantine (provider_id,account_id,canonical_model_id,upstream_model_id,upstream_protocol,state,evidence_provenance,reason,first_observed,last_observed,observation_count,expiry,cleared_at,clear_reason,last_status_code,last_error_class) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16) \
                 ON CONFLICT(provider_id,account_id,canonical_model_id,upstream_protocol) \
                 WHERE upstream_model_id IS NULL DO UPDATE SET \
                     state=excluded.state,evidence_provenance=excluded.evidence_provenance, \
                     reason=excluded.reason,last_observed=excluded.last_observed, \
                     observation_count=excluded.observation_count,expiry=excluded.expiry, \
                     cleared_at=excluded.cleared_at,clear_reason=excluded.clear_reason, \
                     last_status_code=excluded.last_status_code,last_error_class=excluded.last_error_class, \
                     updated_at=datetime('now')"
            };
            connection.execute(
                upsert_sql,
                params![
                    key.provider_id,
                    key.account_id,
                    key.canonical_model_id,
                    key.upstream_model_id,
                    key.upstream_protocol,
                    entry.state.as_str(),
                    entry.evidence_provenance.as_str(),
                    entry.reason,
                    entry.first_observed,
                    entry.last_observed,
                    i64::from(entry.observation_count),
                    entry.expiry,
                    entry.cleared_at,
                    entry.clear_reason,
                    entry.last_status_code.map(i64::from),
                    entry.last_error_class,
                ],
            )?;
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
    database.sql_transaction_by_name("health.clear_quarantine",move |connection| {
            connection.execute(
                "UPDATE model_quarantine SET state='healthy',expiry=NULL,cleared_at=?1,clear_reason=?2,updated_at=datetime('now') WHERE provider_id=?3 AND account_id=?4 AND canonical_model_id=?5 AND upstream_model_id IS NOT DISTINCT FROM ?6 AND upstream_protocol=?7",
                params![now, reason, key.provider_id, key.account_id, key.canonical_model_id, key.upstream_model_id, key.upstream_protocol],
            )
        })
        .await
}

/// Lift terminal withdrawals for one account/model after a success.
///
/// This mirrors the in-memory authoritative-reappearance lift exactly: only
/// terminal-withdrawn rows move back to healthy, and an active
/// suspected/quarantined row keeps gating until its own expiry or clear.
pub async fn clear_terminal_quarantine_for(
    database: &Database,
    account_id: String,
    canonical_model_id: String,
    now: String,
) -> Result<usize, DatabaseError> {
    database
        .sql_transaction_by_name("health.clear_quarantine",move |connection| {
            connection.execute(
                "UPDATE model_quarantine SET state='healthy',expiry=NULL,cleared_at=?1,clear_reason='authoritative_reappearance',updated_at=datetime('now') WHERE account_id=?2 AND canonical_model_id=?3 AND state='terminal_withdrawn'",
                params![now, account_id, canonical_model_id],
            )
        })
        .await
}

pub async fn expire_quarantines(database: &Database, now: String) -> Result<usize, DatabaseError> {
    database.sql_transaction_by_name("health.expire_quarantines",move |connection| {
            connection.execute(
                "DELETE FROM model_quarantine WHERE expiry IS NOT NULL AND expiry <= ?1 AND state IN ('suspected','quarantined')",
                [&now],
            )
        })
        .await
}

fn raw_quarantine_from_row(row: &sql::Row<'_>) -> sql::Result<RawQuarantine> {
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
