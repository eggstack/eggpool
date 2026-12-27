//! Security-event aggregate, retention, and read persistence.
//!
//! Event collection and retention scheduling stay in `crate::security_events`; this module owns SQL,
//! aggregate row mapping, and the atomic flush boundary.
use crate::db::sql;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};
use crate::security_events::{
    MAX_RETAINED_ROWS, SecurityEventCode, SecurityEventOutcome, SecurityPrincipalKind,
};

const SQLITE_MAX: i64 = i64::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityEventOperation {
    Flush,
}

impl SecurityEventOperation {
    pub const ALL: &'static [Self] = &[Self::Flush];
}

/// The declared atomic contract for each security-event persistence operation.
pub const fn security_event_operation_spec(operation: SecurityEventOperation) -> OperationSpec {
    match operation {
        SecurityEventOperation::Flush => OperationSpec {
            name: "security_events.flush",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "security_events_window_unique (window_start, event_code, outcome, principal_kind, COALESCE(user_id, '')) upsert target",
                    "upserts, expiry pruning, row count, and oldest-first row-cap deletion share one transaction",
                    "PostgreSQL flushes take a table lock so the global cap is safe even when empty",
                    "flush transactions serialize while enforcing the global retained-row cap",
                ],
            },
        },
    }
}

/// One coalesced event key and its count, passed across the persistence boundary.
pub(crate) struct SecurityEventAggregate {
    pub(crate) window_start: i64,
    pub(crate) code: SecurityEventCode,
    pub(crate) outcome: SecurityEventOutcome,
    pub(crate) principal_kind: SecurityPrincipalKind,
    pub(crate) user_id: Option<String>,
    pub(crate) event_count: i64,
}

/// Atomically upsert a drained batch, optionally prune expired rows, and enforce
/// the existing oldest-first retention cap.
pub(crate) async fn flush(
    database: &Database,
    aggregates: Vec<SecurityEventAggregate>,
    prune_expired: bool,
    retention_cutoff: i64,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("security_events.flush",move |connection| {
            // The global row cap needs a serialization point even when the
            // event table is empty; SQLite already serializes this transaction.
            if !connection.row_lock_clause().is_empty() {
                connection.execute_batch(
                    "LOCK TABLE security_events IN SHARE ROW EXCLUSIVE MODE",
                )?;
            }
            for aggregate in &aggregates {
                connection.execute(
                    "INSERT INTO security_events \
                     (window_start, event_code, outcome, principal_kind, user_id, event_count) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT(window_start, event_code, outcome, principal_kind, COALESCE(user_id, '')) \
                     DO UPDATE SET event_count = CASE \
                         WHEN security_events.event_count > ?7 - excluded.event_count THEN ?7 \
                         ELSE security_events.event_count + excluded.event_count END",
                    (
                        aggregate.window_start,
                        aggregate.code.as_str(),
                        aggregate.outcome.as_str(),
                        aggregate.principal_kind.as_str(),
                        aggregate.user_id.as_deref(),
                        aggregate.event_count,
                        SQLITE_MAX,
                    ),
                )?;
            }
            if prune_expired {
                connection.execute(
                    "DELETE FROM security_events WHERE window_start < ?1",
                    [retention_cutoff],
                )?;
            }
            let row_count: i64 = connection.query_row(
                "SELECT COUNT(*) FROM security_events",
                sql::params![],
                |row| row.get(0),
            )?;
            let excess = row_count.saturating_sub(MAX_RETAINED_ROWS as i64);
            if excess > 0 {
                connection.execute(
                    "DELETE FROM security_events WHERE id IN (\
                       SELECT id FROM security_events \
                       ORDER BY window_start ASC, id ASC LIMIT ?1\
                     )",
                    [excess],
                )?;
            }
            Ok(())
        })
        .await
}

#[cfg(test)]
pub(crate) async fn test_read_rows(
    database: &Database,
) -> Result<Vec<(i64, String, String, String, Option<String>, i64)>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT window_start, event_code, outcome, principal_kind, user_id, event_count \
                 FROM security_events",
            )?;
            statement
                .query_map(sql::params![], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()
        })
        .await
}

#[cfg(test)]
pub(crate) async fn test_seed_expired_event(
    database: &Database,
    expired: i64,
) -> Result<(), DatabaseError> {
    database.sql_call(move |connection| {
            connection.execute(
                "INSERT INTO security_events(window_start, event_code, outcome, principal_kind, user_id, event_count) VALUES (?1, 'sign_in_failed', 'refused', 'anonymous', NULL, 1)",
                [expired],
            )?;
            Ok(())
        })
        .await
}

#[cfg(test)]
pub(crate) async fn test_seed_expiry_and_capacity(
    database: &Database,
    expired: i64,
    now: i64,
) -> Result<(), DatabaseError> {
    database.sql_call(move |connection| {
            connection.execute(
                "INSERT INTO security_events(window_start, event_code, outcome, principal_kind, user_id, event_count) \
                 VALUES (?1, 'sign_in_failed', 'refused', 'anonymous', NULL, 1)",
                [expired],
            )?;
            for index in 0..MAX_RETAINED_ROWS as i64 {
                connection.execute(
                    "INSERT INTO security_events(window_start, event_code, outcome, principal_kind, user_id, event_count) \
                     VALUES (?1, 'agent_token_rejected', 'refused', 'agent_token', ?2, 1)",
                    (now, format!("user-{index}")),
                )?;
            }
            Ok(())
        })
        .await
}

#[cfg(test)]
pub(crate) async fn test_count_events(database: &Database) -> Result<i64, DatabaseError> {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM security_events",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
}

#[cfg(test)]
pub(crate) async fn test_retention_counts(
    database: &Database,
    expired: i64,
) -> Result<(i64, i64, i64), DatabaseError> {
    database
        .sql_call(move |connection| {
            Ok((
                connection.query_row(
                    "SELECT COUNT(*) FROM security_events",
                    sql::params![],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM security_events WHERE window_start = ?1",
                    [expired],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT event_count FROM security_events WHERE user_id = 'newest-user'",
                    sql::params![],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
}
