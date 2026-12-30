//! Bounded, resumable diagnostic billing summary persistence.
//!
//! The diagnostic tables are derived and disposable. They never decide a
//! balance, settlement, admission, or authorization outcome, and the refresh
//! writes only the four billing diagnostic tables. Each scan advances a
//! bounded keyset page in one transaction; a complete snapshot is published
//! only after all three scans of the same pass finish.

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::sql;
use crate::db::sql::{OptionalExtension, params};
use crate::db::{Database, DatabaseError};

const REFRESH_SINGLETON_LOCK_SQL: &str = "SELECT pass_id, started_at, updated_at,
        CASE WHEN (julianday('now') - julianday(updated_at)) * 86400.0 <= ?1
             THEN 1 ELSE 0 END AS live
 FROM billing_diagnostic_refresh WHERE singleton = 1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticScan {
    Delivery,
    Unbillable,
    Reconciliation,
}

impl DiagnosticScan {
    pub const ALL: [Self; 3] = [Self::Delivery, Self::Unbillable, Self::Reconciliation];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Delivery => "delivery",
            Self::Unbillable => "unbillable",
            Self::Reconciliation => "reconciliation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingDiagnosticOperation {
    ReadSummary,
    StartOrResumePass,
    AdvanceDeliveryPage,
    AdvanceUnbillablePage,
    AdvanceReconciliationPage,
    PublishSnapshotIfComplete,
}

impl BillingDiagnosticOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadSummary,
        Self::StartOrResumePass,
        Self::AdvanceDeliveryPage,
        Self::AdvanceUnbillablePage,
        Self::AdvanceReconciliationPage,
        Self::PublishSnapshotIfComplete,
    ];
}

pub const fn billing_diagnostic_operation_spec(
    operation: BillingDiagnosticOperation,
) -> OperationSpec {
    use BillingDiagnosticOperation::*;
    match operation {
        ReadSummary => OperationSpec {
            name: "billing_diagnostic.read_summary",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        StartOrResumePass => OperationSpec {
            name: "billing_diagnostic.start_or_resume_pass",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the refresh singleton; pass start, stale-pass cleanup, and progress reset are atomic",
                    "pass_id is monotonic across snapshot, refresh, progress, and draft findings",
                ],
            },
        },
        AdvanceDeliveryPage => OperationSpec {
            name: "billing_diagnostic.advance_delivery_page",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the refresh singleton and verify the pass before advancing one keyset page",
                    "cursor, partial counts, and refresh liveness update in one transaction",
                ],
            },
        },
        AdvanceUnbillablePage => OperationSpec {
            name: "billing_diagnostic.advance_unbillable_page",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the refresh singleton and verify the pass before advancing one keyset page",
                    "the fixed seven-day window is anchored to the pass start timestamp",
                ],
            },
        },
        AdvanceReconciliationPage => OperationSpec {
            name: "billing_diagnostic.advance_reconciliation_page",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the refresh singleton and verify the pass before advancing one account page",
                    "bounded findings and progress commit atomically with the cursor",
                ],
            },
        },
        PublishSnapshotIfComplete => OperationSpec {
            name: "billing_diagnostic.publish_snapshot_if_complete",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the refresh singleton; publish only when every scan of the same pass is complete",
                    "snapshot upsert, stale finding cleanup, and refresh/progress cleanup are one transaction",
                ],
            },
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticSnapshot {
    pub pass_id: i64,
    pub pending_count: i64,
    pub delivered_count: i64,
    pub failed_count: i64,
    pub unbillable_count: i64,
    pub reconciled_bucket_count: i64,
    pub mismatch_count: i64,
    pub mismatch_delta_microdollars: i64,
    pub findings_truncated: bool,
    pub started_at: String,
    pub completed_at: String,
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticRefreshState {
    pub pass_id: i64,
    pub started_at: String,
    pub updated_at: String,
    pub stale: bool,
    pub completed_scans: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BillingSummaryRead {
    pub snapshot: Option<DiagnosticSnapshot>,
    pub refresh: Option<DiagnosticRefreshState>,
    pub findings: Vec<crate::db::domains::billing_ledger::ReconciliationRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshPassState {
    pub pass_id: i64,
    pub started_at: String,
    pub resumed: bool,
    pub completed: [bool; 3],
}

impl RefreshPassState {
    pub fn completed(&self, scan: DiagnosticScan) -> bool {
        self.completed[scan as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAdvance {
    Advanced { complete: bool, rows: i64 },
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishOutcome {
    Published,
    Incomplete,
    Stale,
}

#[derive(Debug, Clone)]
struct ProgressRow {
    pass_id: i64,
    cursor_text: Option<String>,
    cursor_integer: Option<i64>,
    complete: bool,
    partial_pending: i64,
    partial_delivered: i64,
    partial_failed: i64,
    partial_unbillable: i64,
    partial_buckets: i64,
    partial_mismatches: i64,
    partial_delta_microdollars: i64,
    partial_truncated: bool,
}

fn read_progress_row(
    connection: &sql::Connection<'_>,
    scan_kind: &str,
) -> Result<Option<ProgressRow>, sql::Error> {
    connection
        .query_row(
            "SELECT pass_id, cursor_text, cursor_integer, complete,
                    partial_pending, partial_delivered, partial_failed, partial_unbillable,
                    partial_buckets, partial_mismatches, partial_delta_microdollars,
                    partial_truncated
             FROM billing_diagnostic_progress WHERE scan_kind = ?1",
            params![scan_kind],
            |row| {
                Ok(ProgressRow {
                    pass_id: row.get(0)?,
                    cursor_text: row.get(1)?,
                    cursor_integer: row.get(2)?,
                    complete: row.get::<_, i64>(3)? != 0,
                    partial_pending: row.get(4)?,
                    partial_delivered: row.get(5)?,
                    partial_failed: row.get(6)?,
                    partial_unbillable: row.get(7)?,
                    partial_buckets: row.get(8)?,
                    partial_mismatches: row.get(9)?,
                    partial_delta_microdollars: row.get(10)?,
                    partial_truncated: row.get::<_, i64>(11)? != 0,
                })
            },
        )
        .optional()
}

#[allow(clippy::too_many_arguments)]
fn write_progress_row(
    connection: &sql::Connection<'_>,
    scan_kind: &str,
    pass_id: i64,
    cursor_text: Option<&str>,
    cursor_integer: Option<i64>,
    complete: bool,
    progress: &ProgressRow,
) -> Result<usize, sql::Error> {
    connection.execute(
        "UPDATE billing_diagnostic_progress SET
            cursor_text = ?3, cursor_integer = ?4, complete = ?5,
            partial_pending = ?6, partial_delivered = ?7, partial_failed = ?8,
            partial_unbillable = ?9, partial_buckets = ?10, partial_mismatches = ?11,
            partial_delta_microdollars = ?12, partial_truncated = ?13,
            updated_at = datetime('now')
         WHERE scan_kind = ?1 AND pass_id = ?2",
        params![
            scan_kind,
            pass_id,
            cursor_text,
            cursor_integer,
            complete,
            progress.partial_pending,
            progress.partial_delivered,
            progress.partial_failed,
            progress.partial_unbillable,
            progress.partial_buckets,
            progress.partial_mismatches,
            progress.partial_delta_microdollars,
            progress.partial_truncated,
        ],
    )
}

fn lock_refresh_row(
    connection: &sql::Connection<'_>,
    abandon_seconds: f64,
) -> Result<Option<(i64, String, bool)>, sql::Error> {
    let lock = connection.row_lock_clause();
    let query = format!("{REFRESH_SINGLETON_LOCK_SQL}{lock}");
    connection
        .query_row(&query, params![abandon_seconds], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(3)? != 0,
            ))
        })
        .optional()
}

fn lock_current_pass(
    connection: &sql::Connection<'_>,
    pass_id: i64,
    abandon_seconds: f64,
) -> Result<Option<String>, sql::Error> {
    let Some((current_pass, started_at, _live)) = lock_refresh_row(connection, abandon_seconds)?
    else {
        return Ok(None);
    };
    if current_pass != pass_id {
        return Ok(None);
    }
    Ok(Some(started_at))
}

pub async fn read_summary(
    database: &Database,
    max_findings: i64,
    freshness_seconds: f64,
    abandon_seconds: f64,
) -> Result<BillingSummaryRead, DatabaseError> {
    database
        .sql_snapshot_by_name("billing_diagnostic.read_summary", move |connection| {
            let snapshot = connection
                .query_row(
                    "SELECT pass_id, pending_count, delivered_count, failed_count,
                            unbillable_count, reconciled_bucket_count, mismatch_count,
                            mismatch_delta_microdollars, findings_truncated,
                            started_at, completed_at,
                            CASE WHEN (julianday('now') - julianday(completed_at)) * 86400.0 <= ?1
                                 THEN 1 ELSE 0 END
                     FROM billing_diagnostic_snapshot WHERE singleton = 1",
                    params![freshness_seconds],
                    |row| {
                        Ok(DiagnosticSnapshot {
                            pass_id: row.get(0)?,
                            pending_count: row.get(1)?,
                            delivered_count: row.get(2)?,
                            failed_count: row.get(3)?,
                            unbillable_count: row.get(4)?,
                            reconciled_bucket_count: row.get(5)?,
                            mismatch_count: row.get(6)?,
                            mismatch_delta_microdollars: row.get(7)?,
                            findings_truncated: row.get::<_, i64>(8)? != 0,
                            started_at: row.get(9)?,
                            completed_at: row.get(10)?,
                            fresh: row.get::<_, i64>(11)? != 0,
                        })
                    },
                )
                .optional()?;
            let refresh_row = connection
                .query_row(
                    "SELECT pass_id, started_at, updated_at,
                            CASE WHEN (julianday('now') - julianday(updated_at)) * 86400.0 <= ?1
                                 THEN 0 ELSE 1 END
                     FROM billing_diagnostic_refresh WHERE singleton = 1",
                    params![abandon_seconds],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, i64>(3)? != 0,
                        ))
                    },
                )
                .optional()?;
            let refresh = match refresh_row {
                Some((pass_id, started_at, updated_at, stale)) => {
                    let completed_scans: i64 = connection.query_row(
                        "SELECT COUNT(*) FROM billing_diagnostic_progress
                         WHERE pass_id = ?1 AND complete = TRUE",
                        params![pass_id],
                        |row| row.get(0),
                    )?;
                    Some(DiagnosticRefreshState {
                        pass_id,
                        started_at,
                        updated_at,
                        stale,
                        completed_scans,
                    })
                }
                None => None,
            };
            let findings = match snapshot.as_ref() {
                Some(snapshot) => {
                    let mut statement = connection.prepare(
                        "SELECT account_id, bucket, cached_microdollars,
                                posted_microdollars, delta_microdollars
                         FROM billing_diagnostic_findings
                         WHERE pass_id = ?1
                         ORDER BY account_id, bucket
                         LIMIT ?2",
                    )?;
                    statement
                        .query_map(params![snapshot.pass_id, max_findings], |row| {
                            Ok(crate::db::domains::billing_ledger::ReconciliationRow {
                                account_id: row.get(0)?,
                                bucket: row.get(1)?,
                                cached_microdollars: row.get(2)?,
                                posted_microdollars: row.get(3)?,
                                delta_microdollars: row.get(4)?,
                            })
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                }
                None => Vec::new(),
            };
            Ok(BillingSummaryRead {
                snapshot,
                refresh,
                findings,
            })
        })
        .await
}

pub async fn start_or_resume_pass(
    database: &Database,
    abandon_seconds: f64,
) -> Result<RefreshPassState, DatabaseError> {
    database
        .sql_transaction_by_name(
            "billing_diagnostic.start_or_resume_pass",
            move |connection| {
                let existing = lock_refresh_row(connection, abandon_seconds)?;
                if let Some((pass_id, started_at, true)) = existing {
                    connection.execute(
                        "DELETE FROM billing_diagnostic_progress WHERE pass_id <> ?1",
                        params![pass_id],
                    )?;
                    for scan in DiagnosticScan::ALL {
                        connection.execute(
                            "INSERT INTO billing_diagnostic_progress
                                (scan_kind, pass_id, started_at, updated_at)
                             VALUES (?1, ?2, datetime('now'), datetime('now'))
                             ON CONFLICT(scan_kind) DO NOTHING",
                            params![scan.as_str(), pass_id],
                        )?;
                    }
                    let mut completed = [false; 3];
                    for scan in DiagnosticScan::ALL {
                        let row = read_progress_row(connection, scan.as_str())?;
                        completed[scan as usize] =
                            row.is_some_and(|row| row.pass_id == pass_id && row.complete);
                    }
                    return Ok(RefreshPassState {
                        pass_id,
                        started_at,
                        resumed: true,
                        completed,
                    });
                }

                let snapshot_pass: Option<i64> = connection
                    .query_row(
                        "SELECT pass_id FROM billing_diagnostic_snapshot WHERE singleton = 1",
                        sql::params![],
                        |row| row.get(0),
                    )
                    .optional()?;
                let pass_id: i64 = connection.query_row(
                    "SELECT COALESCE(MAX(pass_id), 0) + 1 FROM (
                        SELECT pass_id FROM billing_diagnostic_snapshot
                        UNION ALL SELECT pass_id FROM billing_diagnostic_refresh
                        UNION ALL SELECT pass_id FROM billing_diagnostic_progress
                        UNION ALL SELECT pass_id FROM billing_diagnostic_findings
                     ) AS passes",
                    sql::params![],
                    |row| row.get(0),
                )?;
                connection.execute("DELETE FROM billing_diagnostic_progress", sql::params![])?;
                connection.execute(
                    "DELETE FROM billing_diagnostic_findings WHERE pass_id <> COALESCE(?1, 0)",
                    params![snapshot_pass],
                )?;
                connection.execute(
                    "INSERT INTO billing_diagnostic_refresh
                        (singleton, pass_id, started_at, updated_at)
                     VALUES (1, ?1, datetime('now'), datetime('now'))
                     ON CONFLICT(singleton) DO UPDATE SET
                        pass_id = excluded.pass_id,
                        started_at = excluded.started_at,
                        updated_at = excluded.updated_at",
                    params![pass_id],
                )?;
                for scan in DiagnosticScan::ALL {
                    connection.execute(
                        "INSERT INTO billing_diagnostic_progress
                            (scan_kind, pass_id, started_at, updated_at)
                         VALUES (?1, ?2, datetime('now'), datetime('now'))",
                        params![scan.as_str(), pass_id],
                    )?;
                }
                let started_at: String = connection.query_row(
                    "SELECT started_at FROM billing_diagnostic_refresh WHERE singleton = 1",
                    sql::params![],
                    |row| row.get(0),
                )?;
                Ok(RefreshPassState {
                    pass_id,
                    started_at,
                    resumed: false,
                    completed: [false; 3],
                })
            },
        )
        .await
}

pub async fn advance_delivery_page(
    database: &Database,
    pass_id: i64,
    abandon_seconds: f64,
    page_size: i64,
) -> Result<PageAdvance, DatabaseError> {
    database
        .sql_transaction_by_name(
            "billing_diagnostic.advance_delivery_page",
            move |connection| {
                if lock_current_pass(connection, pass_id, abandon_seconds)?.is_none() {
                    return Ok(PageAdvance::Stale);
                }
                let Some(mut progress) = read_progress_row(connection, "delivery")? else {
                    return Ok(PageAdvance::Stale);
                };
                if progress.pass_id != pass_id {
                    return Ok(PageAdvance::Stale);
                }
                if progress.complete {
                    return Ok(PageAdvance::Advanced {
                        complete: true,
                        rows: 0,
                    });
                }
                let mut statement = connection.prepare(
                    "SELECT settlement_id, state FROM billing_settlement_delivery
                     WHERE CAST(?1 AS TEXT) IS NULL OR settlement_id > CAST(?1 AS TEXT)
                     ORDER BY settlement_id LIMIT ?2",
                )?;
                let rows = statement
                    .query_map(params![progress.cursor_text.as_deref(), page_size], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let scanned = rows.len() as i64;
                let mut next_cursor = progress.cursor_text.clone();
                for (settlement_id, state) in &rows {
                    next_cursor = Some(settlement_id.clone());
                    match state.as_str() {
                        "pending" => progress.partial_pending += 1,
                        "delivered" => progress.partial_delivered += 1,
                        "failed" => progress.partial_failed += 1,
                        _ => {}
                    }
                }
                let complete = scanned < page_size;
                let changed = write_progress_row(
                    connection,
                    "delivery",
                    pass_id,
                    next_cursor.as_deref(),
                    progress.cursor_integer,
                    complete,
                    &progress,
                )?;
                if changed != 1 {
                    return Ok(PageAdvance::Stale);
                }
                connection.execute(
                    "UPDATE billing_diagnostic_refresh SET updated_at = datetime('now')
                     WHERE singleton = 1 AND pass_id = ?1",
                    params![pass_id],
                )?;
                Ok(PageAdvance::Advanced {
                    complete,
                    rows: scanned,
                })
            },
        )
        .await
}

pub async fn advance_unbillable_page(
    database: &Database,
    pass_id: i64,
    abandon_seconds: f64,
    page_size: i64,
) -> Result<PageAdvance, DatabaseError> {
    database
        .sql_transaction_by_name(
            "billing_diagnostic.advance_unbillable_page",
            move |connection| {
                let Some(pass_started_at) =
                    lock_current_pass(connection, pass_id, abandon_seconds)?
                else {
                    return Ok(PageAdvance::Stale);
                };
                let Some(mut progress) = read_progress_row(connection, "unbillable")? else {
                    return Ok(PageAdvance::Stale);
                };
                if progress.pass_id != pass_id {
                    return Ok(PageAdvance::Stale);
                }
                if progress.complete {
                    return Ok(PageAdvance::Advanced {
                        complete: true,
                        rows: 0,
                    });
                }
                let cursor_id = progress.cursor_integer.unwrap_or(0);
                let mut statement = connection.prepare(
                    "SELECT r.started_at, r.id FROM requests AS r
                     LEFT JOIN billing_settlements AS s
                        ON s.request_id = r.proxy_request_id
                     WHERE r.status = 'completed' AND r.request_kind = 'logical'
                       AND r.tariff_revision IS NOT NULL
                       AND r.started_at >= datetime(CAST(?1 AS TEXT), '-7 days')
                       AND r.started_at < CAST(?1 AS TEXT)
                       AND (CAST(?2 AS TEXT) IS NULL
                            OR r.started_at > CAST(?2 AS TEXT)
                            OR (r.started_at = CAST(?2 AS TEXT) AND r.id > ?3))
                       AND s.settlement_id IS NULL
                     ORDER BY r.started_at, r.id
                     LIMIT ?4",
                )?;
                let rows = statement
                    .query_map(
                        params![
                            pass_started_at,
                            progress.cursor_text.as_deref(),
                            cursor_id,
                            page_size
                        ],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                    )?
                    .collect::<Result<Vec<_>, _>>()?;
                let scanned = rows.len() as i64;
                progress.partial_unbillable += scanned;
                let mut next_text = progress.cursor_text.clone();
                let mut next_integer = progress.cursor_integer;
                if let Some((started_at, id)) = rows.last() {
                    next_text = Some(started_at.clone());
                    next_integer = Some(*id);
                }
                let complete = scanned < page_size;
                let changed = write_progress_row(
                    connection,
                    "unbillable",
                    pass_id,
                    next_text.as_deref(),
                    next_integer,
                    complete,
                    &progress,
                )?;
                if changed != 1 {
                    return Ok(PageAdvance::Stale);
                }
                connection.execute(
                    "UPDATE billing_diagnostic_refresh SET updated_at = datetime('now')
                     WHERE singleton = 1 AND pass_id = ?1",
                    params![pass_id],
                )?;
                Ok(PageAdvance::Advanced {
                    complete,
                    rows: scanned,
                })
            },
        )
        .await
}

pub async fn advance_reconciliation_page(
    database: &Database,
    pass_id: i64,
    abandon_seconds: f64,
    page_size: i64,
    max_findings: i64,
) -> Result<PageAdvance, DatabaseError> {
    database
        .sql_transaction_by_name(
            "billing_diagnostic.advance_reconciliation_page",
            move |connection| {
                if lock_current_pass(connection, pass_id, abandon_seconds)?.is_none() {
                    return Ok(PageAdvance::Stale);
                }
                let Some(mut progress) = read_progress_row(connection, "reconciliation")? else {
                    return Ok(PageAdvance::Stale);
                };
                if progress.pass_id != pass_id {
                    return Ok(PageAdvance::Stale);
                }
                if progress.complete {
                    return Ok(PageAdvance::Advanced {
                        complete: true,
                        rows: 0,
                    });
                }
                let mut statement = connection.prepare(
                    "SELECT account_id, bucket, SUM(cached_microdollars), SUM(posted_microdollars)
                     FROM (
                         SELECT account_id, bucket, balance_microdollars AS cached_microdollars,
                                0 AS posted_microdollars
                           FROM billing_balance_cache
                         UNION ALL
                         SELECT account_id, bucket, 0 AS cached_microdollars,
                                amount_microdollars AS posted_microdollars
                           FROM billing_ledger_postings
                     ) AS entries
                     WHERE account_id IN (
                         SELECT account_id FROM (
                             SELECT account_id FROM billing_balance_cache
                             UNION
                             SELECT account_id FROM billing_ledger_postings
                         ) AS page_accounts
                         WHERE CAST(?1 AS TEXT) IS NULL OR account_id > CAST(?1 AS TEXT)
                         ORDER BY account_id
                         LIMIT ?2
                     )
                     GROUP BY account_id, bucket
                     ORDER BY account_id, bucket",
                )?;
                let rows = statement
                    .query_map(params![progress.cursor_text.as_deref(), page_size], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i64>(2)?,
                            row.get::<_, i64>(3)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let scanned_buckets = rows.len() as i64;
                let mut distinct_accounts = 0_i64;
                let mut last_account: Option<String> = None;
                for (account_id, bucket, cached, posted) in &rows {
                    if last_account.as_deref() != Some(account_id.as_str()) {
                        distinct_accounts += 1;
                        last_account = Some(account_id.clone());
                    }
                    progress.partial_buckets += 1;
                    let delta = cached - posted;
                    if delta != 0 {
                        progress.partial_mismatches += 1;
                        progress.partial_delta_microdollars += delta;
                        if progress.partial_mismatches <= max_findings {
                            connection.execute(
                                "INSERT INTO billing_diagnostic_findings
                                    (pass_id, account_id, bucket, cached_microdollars,
                                     posted_microdollars, delta_microdollars)
                                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                                params![pass_id, account_id, bucket, cached, posted, delta],
                            )?;
                        } else {
                            progress.partial_truncated = true;
                        }
                    }
                }
                let next_cursor = last_account.or(progress.cursor_text.clone());
                let complete = distinct_accounts < page_size;
                let changed = write_progress_row(
                    connection,
                    "reconciliation",
                    pass_id,
                    next_cursor.as_deref(),
                    progress.cursor_integer,
                    complete,
                    &progress,
                )?;
                if changed != 1 {
                    return Ok(PageAdvance::Stale);
                }
                connection.execute(
                    "UPDATE billing_diagnostic_refresh SET updated_at = datetime('now')
                     WHERE singleton = 1 AND pass_id = ?1",
                    params![pass_id],
                )?;
                Ok(PageAdvance::Advanced {
                    complete,
                    rows: scanned_buckets,
                })
            },
        )
        .await
}

pub async fn publish_snapshot_if_complete(
    database: &Database,
    pass_id: i64,
    abandon_seconds: f64,
) -> Result<PublishOutcome, DatabaseError> {
    database
        .sql_transaction_by_name(
            "billing_diagnostic.publish_snapshot_if_complete",
            move |connection| {
                let Some(pass_started_at) =
                    lock_current_pass(connection, pass_id, abandon_seconds)?
                else {
                    return Ok(PublishOutcome::Stale);
                };
                let mut progress = std::collections::BTreeMap::new();
                {
                    let mut statement = connection.prepare(
                        "SELECT scan_kind, pass_id, complete, partial_pending,
                                partial_delivered, partial_failed, partial_unbillable,
                                partial_buckets, partial_mismatches,
                                partial_delta_microdollars, partial_truncated
                         FROM billing_diagnostic_progress",
                    )?;
                    let rows = statement
                        .query_map(sql::params![], |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, i64>(1)?,
                                row.get::<_, i64>(2)? != 0,
                                (
                                    row.get::<_, i64>(3)?,
                                    row.get::<_, i64>(4)?,
                                    row.get::<_, i64>(5)?,
                                    row.get::<_, i64>(6)?,
                                    row.get::<_, i64>(7)?,
                                    row.get::<_, i64>(8)?,
                                    row.get::<_, i64>(9)?,
                                    row.get::<_, i64>(10)? != 0,
                                ),
                            ))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    for (scan_kind, row_pass, complete, partial) in rows {
                        if row_pass != pass_id || !complete {
                            return Ok(PublishOutcome::Incomplete);
                        }
                        progress.insert(scan_kind, partial);
                    }
                }
                let (Some(delivery), Some(unbillable), Some(reconciliation)) = (
                    progress.get("delivery"),
                    progress.get("unbillable"),
                    progress.get("reconciliation"),
                ) else {
                    return Ok(PublishOutcome::Incomplete);
                };
                connection.execute(
                    "INSERT INTO billing_diagnostic_snapshot
                        (singleton, pass_id, pending_count, delivered_count, failed_count,
                         unbillable_count, reconciled_bucket_count, mismatch_count,
                         mismatch_delta_microdollars, findings_truncated, started_at,
                         completed_at)
                     VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, datetime('now'))
                     ON CONFLICT(singleton) DO UPDATE SET
                        pass_id = excluded.pass_id,
                        pending_count = excluded.pending_count,
                        delivered_count = excluded.delivered_count,
                        failed_count = excluded.failed_count,
                        unbillable_count = excluded.unbillable_count,
                        reconciled_bucket_count = excluded.reconciled_bucket_count,
                        mismatch_count = excluded.mismatch_count,
                        mismatch_delta_microdollars = excluded.mismatch_delta_microdollars,
                        findings_truncated = excluded.findings_truncated,
                        started_at = excluded.started_at,
                        completed_at = excluded.completed_at",
                    params![
                        pass_id,
                        delivery.0,
                        delivery.1,
                        delivery.2,
                        unbillable.3,
                        reconciliation.4,
                        reconciliation.5,
                        reconciliation.6,
                        reconciliation.7,
                        pass_started_at,
                    ],
                )?;
                connection.execute(
                    "DELETE FROM billing_diagnostic_findings WHERE pass_id <> ?1",
                    params![pass_id],
                )?;
                connection.execute("DELETE FROM billing_diagnostic_progress", sql::params![])?;
                connection.execute(
                    "DELETE FROM billing_diagnostic_refresh WHERE singleton = 1 AND pass_id = ?1",
                    params![pass_id],
                )?;
                Ok(PublishOutcome::Published)
            },
        )
        .await
}
