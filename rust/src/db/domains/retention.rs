//! Typed retention cleanup selection and execution.
//!
//! Retention policy and bounds stay explicit at this persistence boundary;
//! SQLite owns the date expression and indexed, ordered delete statements.
use crate::db::sql;

use std::time::{Duration, Instant};

use crate::db::sql::Error as SqliteError;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec, UtcTimestamp,
    UtcWindow,
};
use crate::db::{Database, DatabaseError, RetentionCleanupPolicy, RetentionCleanupReport};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionOperation {
    Cleanup,
}

impl RetentionOperation {
    pub const ALL: &'static [Self] = &[Self::Cleanup];
}

pub const fn retention_operation_spec(operation: RetentionOperation) -> OperationSpec {
    match operation {
        RetentionOperation::Cleanup => OperationSpec {
            name: "retention.cleanup",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "bounded ordered deletion batches",
                    "pending requests and active reservations are retained",
                ],
            },
        },
    }
}

/// A retention window keeps the operator-configured unit explicit at the
/// SQLite deletion boundary. Historical tables use days; model-info
/// observations use seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetentionWindow {
    Days(u64),
    Seconds(u64),
}

impl RetentionWindow {
    fn cutoff(self, now: UtcTimestamp) -> UtcTimestamp {
        let span_seconds = match self {
            Self::Days(days) => days.saturating_mul(24 * 60 * 60),
            Self::Seconds(seconds) => seconds,
        };
        let span_seconds = i64::try_from(span_seconds.max(1)).unwrap_or(i64::MAX);
        let end = UtcTimestamp::from_unix_seconds(now.unix_seconds());
        let start =
            UtcTimestamp::from_unix_seconds(end.unix_seconds().saturating_sub(span_seconds));
        UtcWindow::new(start, end)
            .expect("a positive retention span creates a non-empty UTC window")
            .start()
    }
}

fn database_utc_now(connection: &sql::Connection<'_>) -> Result<UtcTimestamp, SqliteError> {
    connection
        .query_row("SELECT unixepoch('now')", sql::params![], |row| {
            row.get::<_, i64>(0)
        })
        .map(UtcTimestamp::from_unix_seconds)
}

/// Run one bounded retention tick using the configured policy.
pub async fn cleanup_retention(
    database: &Database,
    policy: RetentionCleanupPolicy,
) -> Result<RetentionCleanupReport, DatabaseError> {
    let row_limit = i64::from(policy.max_rows_per_batch.max(1));
    let batch_limit = retention_batch_limit(&policy);
    let target = policy.target_rows_per_tick;
    let tick_budget = policy.max_tick_duration.max(Duration::from_millis(1));
    let started = Instant::now();
    let mut report = RetentionCleanupReport::default();

    if target == 0 {
        // A zero target asks for no retirement. The tick retires nothing
        // and reports neither a reached target nor an exhausted set.
        return Ok(report);
    }

    let mut exhausted = false;
    loop {
        if report.batches_completed >= batch_limit
            || started.elapsed() >= tick_budget
            || report.rows_changed >= target
        {
            break;
        }
        let changed = database.sql_transaction(move |connection| {
                    let mut changed = 0_u64;
                    changed += delete_old(
                        connection,
                        "reservations",
                        "id",
                        "request_id IN (SELECT id FROM requests WHERE status != 'pending' AND started_at < datetime(?1, 'unixepoch'))",
                        RetentionWindow::Days(policy.request_days),
                        row_limit,
                    )?;
                    changed += delete_old_ordered(
                        connection,
                        REQUEST_RETIREMENT_TABLE,
                        REQUEST_RETIREMENT_ID_COLUMN,
                        REQUEST_RETIREMENT_ORDER,
                        // `reservations.request_id` is a foreign key into
                        // `requests(id)`, so a request may only be deleted once
                        // it has no remaining reservation rows. Deleting the
                        // oldest request ids by age alone can select rows whose
                        // reservations are not in the same `row_limit` batch,
                        // which fails the whole tick with an FK error and
                        // wedges every later retention run. Excluding requests
                        // that still hold a reservation makes this order
                        // independent: a request becomes eligible in the same
                        // or the next batch, once its reservations are gone.
                        REQUEST_RETIREMENT_PREDICATE,
                        RetentionWindow::Days(policy.request_days),
                        row_limit,
                    )?;
                    changed += delete_old(
                        connection,
                        "account_events",
                        "id",
                        "created_at < datetime(?1, 'unixepoch')",
                        RetentionWindow::Days(policy.event_days),
                        row_limit,
                    )?;
                    changed += delete_old(
                        connection,
                        "provider_pings",
                        "id",
                        "probed_at < datetime(?1, 'unixepoch')",
                        RetentionWindow::Days(policy.ping_days),
                        row_limit,
                    )?;
                    changed += delete_old(
                        connection,
                        "operational_events",
                        "id",
                        "occurred_at < datetime(?1, 'unixepoch')",
                        RetentionWindow::Days(policy.operational_event_days),
                        row_limit,
                    )?;
                    changed += delete_old(
                        connection,
                        "routing_decisions",
                        "id",
                        "decision_made_at < datetime(?1, 'unixepoch')",
                        RetentionWindow::Days(policy.routing_decision_days),
                        row_limit,
                    )?;
                    changed += delete_old_usage_rollups(
                        connection,
                        RetentionWindow::Days(policy.rollup_days),
                        row_limit,
                    )?;
                    changed += delete_old(
                        connection,
                        "model_price_snapshots",
                        "id",
                        "captured_at < datetime(?1, 'unixepoch')",
                        RetentionWindow::Days(policy.price_snapshot_days),
                        row_limit,
                    )?;
                    // The observation window is configured in seconds.
                    // Ordering by `observed_at` lets the statement seek
                    // the age index instead of scanning the table when no
                    // observation is old enough to retire.
                    changed += delete_old_ordered(
                        connection,
                        "model_info_observations",
                        "id",
                        "observed_at",
                        "observed_at < datetime(?1, 'unixepoch')",
                        RetentionWindow::Seconds(policy.model_info_observation_seconds),
                        row_limit,
                    )?;
                    // Registration rows expire on their own schedule, which is
                    // the whole policy: a token or pending registration past
                    // `expires_at` can no longer be redeemed, so no operator
                    // knob is invented for it. Tokens go first so the delete
                    // never depends on the cascade alone.
                    changed += delete_expired(
                        connection,
                        "email_tokens",
                        "id",
                        "expires_at",
                        "",
                        row_limit,
                    )?;
                    // A consumed pending row is no longer pending: it is the
                    // only durable address-to-member link password recovery can
                    // follow, so it outlives its own expiry. Deleting it would
                    // silently end self-service recovery one day after signup
                    // and would free the address for a second registration.
                    changed += delete_expired(
                        connection,
                        "pending_registrations",
                        "id",
                        "expires_at",
                        "AND consumed_at IS NULL",
                        row_limit,
                    )?;
                    // A browser session row is retired only once it can
                    // no longer authenticate. `web_session::authenticate`
                    // accepts a row only while it is not revoked, not
                    // expired, and was used inside the idle window; the
                    // session deletion matches those failures one
                    // statement at a time so each selection rides the
                    // index the schema carries for its column.
                    changed += delete_unusable_web_sessions(connection, row_limit)?;
                    Ok(changed)
                })
                .await?;
        report.rows_changed = report.rows_changed.saturating_add(changed);
        report.batches_completed = report.batches_completed.saturating_add(1);
        if changed == 0 {
            // No table held an eligible row any more: the eligible set is
            // empty and the tick has nothing left to retire.
            exhausted = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    report.target_reached = report.rows_changed >= target;
    report.exhausted = exhausted;
    report.budget_exhausted =
        !exhausted && (report.batches_completed >= batch_limit || started.elapsed() >= tick_budget);
    Ok(report)
}

/// The number of batches one tick may run.
///
/// The configured batch count is the floor: a tick always gets the passes the
/// operator asked for. The row target raises it, because a target larger than
/// one pass can retire needs more passes to reach it, and the time budget is
/// what actually bounds the tick.
fn retention_batch_limit(policy: &RetentionCleanupPolicy) -> u32 {
    let per_batch = u64::from(policy.max_rows_per_batch.max(1));
    let needed = policy.target_rows_per_tick.div_ceil(per_batch);
    policy
        .max_batches
        .max(1)
        .max(u32::try_from(needed).unwrap_or(u32::MAX))
}

fn delete_old(
    connection: &mut sql::Connection<'_>,
    table: &str,
    id_column: &str,
    predicate: &str,
    window: RetentionWindow,
    limit: i64,
) -> Result<u64, SqliteError> {
    delete_old_ordered(
        connection, table, id_column, id_column, predicate, window, limit,
    )
}

/// The table the retention tick retires request history from.
pub(crate) const REQUEST_RETIREMENT_TABLE: &str = "requests";

/// The identifier column of the request table.
pub(crate) const REQUEST_RETIREMENT_ID_COLUMN: &str = "id";

/// The order the request retirement uses.
///
/// The age index carries `started_at`, so the selection is an indexed range
/// and the row identifier keeps the order stable inside one instant.
pub(crate) const REQUEST_RETIREMENT_ORDER: &str = "started_at, id";

/// The predicate that makes a request row eligible for retirement.
///
/// A pending request is never eligible, a request older than the window is,
/// and a request that still holds a reservation is not: the reservation's
/// foreign key would fail the whole tick. The text is the shipped
/// statement's predicate, byte for byte, so the guard below proves the plan
/// of the statement the tick actually runs.
pub(crate) const REQUEST_RETIREMENT_PREDICATE: &str = "status != 'pending' AND started_at < datetime(?1, 'unixepoch')\n                         AND id NOT IN (SELECT request_id FROM reservations)";

/// Delete rows under a retention window, oldest first by the stated order.
///
/// The order column is the one the table's index provides, so the selection
/// is an indexed range and a bounded number of rows rather than a scan of the
/// whole table. The request table orders by `started_at, id`, which is the
/// order `idx_requests_started` already carries: the oldest history goes
/// first, and the row identifier keeps the order stable within one instant.
fn delete_old_ordered(
    connection: &mut sql::Connection<'_>,
    table: &str,
    id_column: &str,
    order_column: &str,
    predicate: &str,
    window: RetentionWindow,
    limit: i64,
) -> Result<u64, SqliteError> {
    let cutoff = window.cutoff(database_utc_now(connection)?);
    let sql = delete_old_ordered_sql(table, id_column, order_column, predicate);
    let changed = connection.execute(&sql, sql::params![cutoff.unix_seconds(), limit])?;
    Ok(changed as u64)
}

/// The aggregate rollup table's composite primary key.
const USAGE_ROLLUP_KEY: &str =
    "bucket_start, bucket_size_s, provider_id, model_id, account_id, protocol, streamed, status";

/// Delete aged aggregate rows by their primary key.
///
/// The rollup table has no hidden row identifier on PostgreSQL, so the
/// selection and the delete both use the composite key tuple. Every key
/// column is part of the primary key, which keeps the selection bounded and
/// deterministic on both backends.
fn delete_old_usage_rollups(
    connection: &mut sql::Connection<'_>,
    window: RetentionWindow,
    limit: i64,
) -> Result<u64, SqliteError> {
    let cutoff = window.cutoff(database_utc_now(connection)?);
    let sql = format!(
        "DELETE FROM usage_rollups WHERE ({USAGE_ROLLUP_KEY}) IN (SELECT {USAGE_ROLLUP_KEY} FROM usage_rollups WHERE bucket_start < datetime(?1, 'unixepoch') ORDER BY {USAGE_ROLLUP_KEY} LIMIT ?2)"
    );
    let changed = connection.execute(&sql, sql::params![cutoff.unix_seconds(), limit])?;
    Ok(changed as u64)
}

/// The statement that retires rows under a retention window, oldest first.
///
/// The order column is the one the table's index provides, so the selection
/// is an indexed range and a bounded number of rows rather than a scan of the
/// whole table. The request table orders by `started_at, id`, which is the
/// order `idx_requests_started` already carries: the oldest history goes
/// first, and the row identifier keeps the order stable within one instant.
pub(crate) fn delete_old_ordered_sql(
    table: &str,
    id_column: &str,
    order_column: &str,
    predicate: &str,
) -> String {
    format!(
        "DELETE FROM {table} WHERE {id_column} IN (SELECT {id_column} FROM {table} WHERE {predicate} ORDER BY {order_column} LIMIT ?2)"
    )
}

/// Delete rows that are already past the expiry they recorded themselves.
///
/// This is the retention rule for short-lived credential rows: the row's own
/// `expires_at` is the policy, and each delete binds the database UTC instant
/// it compares against; there is no retain-days knob to misconfigure.
/// `extra_predicate` narrows the rule for a table whose expired rows are not
/// all disposable — a consumed pending registration keeps the address-to-member
/// link that recovery depends on.
fn delete_expired(
    connection: &mut sql::Connection<'_>,
    table: &str,
    id_column: &str,
    expiry_column: &str,
    extra_predicate: &str,
    limit: i64,
) -> Result<u64, SqliteError> {
    let now = database_utc_now(connection)?;
    let sql = format!(
        "DELETE FROM {table} WHERE {id_column} IN (SELECT {id_column} FROM {table} WHERE {expiry_column} < datetime(?1, 'unixepoch') {extra_predicate} ORDER BY {expiry_column} LIMIT ?2)"
    );
    let changed = connection.execute(&sql, sql::params![now.unix_seconds(), limit])?;
    Ok(changed as u64)
}

/// The statement that retires a revoked browser session.
///
/// A revoked row is one of the failures `web_session::authenticate`
/// rejects on, and `revoked_at` is the index the schema carries for it,
/// so the oldest revoked rows are a bounded indexed range.
pub(crate) const WEB_SESSION_REVOKED_RETIREMENT: &str = "DELETE FROM web_sessions WHERE id IN (SELECT id FROM web_sessions WHERE revoked_at IS NOT NULL ORDER BY revoked_at LIMIT ?1)";

/// The statement that retires an expired browser session.
///
/// An expired row is one of the failures `web_session::authenticate`
/// rejects on, and `expires_at` is the index the schema carries for it,
/// so the oldest expired rows are a bounded indexed range.
pub(crate) const WEB_SESSION_EXPIRED_RETIREMENT: &str = "DELETE FROM web_sessions WHERE id IN (SELECT id FROM web_sessions WHERE expires_at <= datetime(?1, 'unixepoch') ORDER BY expires_at LIMIT ?2)";

/// The statement that retires a browser session idle past its window.
///
/// The modifier is bound from the same constant authentication uses, and
/// `last_used_at` is the index the schema carries for it, so an idle row
/// is retired without scanning the table.
pub(crate) const WEB_SESSION_IDLE_RETIREMENT: &str = "DELETE FROM web_sessions WHERE id IN (SELECT id FROM web_sessions WHERE last_used_at <= datetime(?1, 'unixepoch') ORDER BY last_used_at LIMIT ?2)";

/// Delete browser sessions that can no longer authenticate.
///
/// Authentication accepts a row only while it is not revoked, not expired,
/// and used inside the idle window, so each statement retires one of those
/// failures. A row that still authenticates matches none of them, and each
/// selection is bounded by the batch row limit.
fn delete_unusable_web_sessions(
    connection: &mut sql::Connection<'_>,
    limit: i64,
) -> Result<u64, SqliteError> {
    let now = database_utc_now(connection)?;
    let idle_cutoff = connection.query_row(
        "SELECT unixepoch(datetime(?1, 'unixepoch', ?2))",
        sql::params![now.unix_seconds(), crate::web_session::SESSION_IDLE_WINDOW,],
        |row| row.get::<_, i64>(0),
    )?;
    let mut changed = 0_u64;
    changed += connection.execute(WEB_SESSION_REVOKED_RETIREMENT, sql::params![limit])? as u64;
    changed += connection.execute(
        WEB_SESSION_EXPIRED_RETIREMENT,
        sql::params![now.unix_seconds(), limit],
    )? as u64;
    changed += connection.execute(
        WEB_SESSION_IDLE_RETIREMENT,
        sql::params![idle_cutoff, limit],
    )? as u64;
    Ok(changed)
}

#[cfg(test)]
mod time_window_tests {
    use super::{RetentionWindow, delete_old_ordered_sql};
    use crate::db::UtcTimestamp;
    use tokio_rusqlite::rusqlite::{Connection, params};

    #[test]
    fn retention_cutoff_is_exclusive_and_preserves_the_boundary_row() {
        let now = UtcTimestamp::from_unix_seconds(100_000);
        let cutoff = RetentionWindow::Seconds(10).cutoff(now);
        let connection = Connection::open_in_memory().expect("in-memory database");
        connection
            .execute_batch(
                "CREATE TABLE events (id INTEGER PRIMARY KEY, created_at TEXT NOT NULL);",
            )
            .expect("fixture table created");
        for (id, timestamp) in [
            (1_i64, cutoff.unix_seconds() - 1),
            (2, cutoff.unix_seconds()),
            (3, cutoff.unix_seconds() + 1),
        ] {
            connection
                .execute(
                    "INSERT INTO events (id, created_at) VALUES (?1, datetime(?2, 'unixepoch'))",
                    params![id, timestamp],
                )
                .expect("fixture row inserted");
        }
        let sql = delete_old_ordered_sql(
            "events",
            "id",
            "created_at",
            "created_at < datetime(?1, 'unixepoch')",
        );
        connection
            .execute(&sql, params![cutoff.unix_seconds(), 10_i64])
            .expect("bounded cleanup runs");
        let survivors = connection
            .prepare("SELECT id FROM events ORDER BY id")
            .expect("survivor query prepares")
            .query_map([], |row| row.get::<_, i64>(0))
            .expect("survivors read")
            .collect::<Result<Vec<_>, _>>()
            .expect("survivor rows map");
        assert_eq!(survivors, vec![2, 3]);
    }
}
