//! Bounded diagnostic billing summary reads and refresh orchestration.
//!
//! The summary is derived, disposable, and non-authoritative: it reports
//! delivery counts, the fixed seven-day unbillable count, and cache-vs-posting
//! reconciliation findings. It never decides a balance, settlement, admission,
//! or authorization outcome and never repairs a discrepancy. All bounds here
//! are code-owned constants; there is no configuration leaf.

use std::time::Duration;

use crate::db::Database;
use crate::db::domains::billing_diagnostic as repository;

pub use crate::db::domains::billing_diagnostic::{
    BillingDiagnosticOperation, BillingSummaryRead, DiagnosticRefreshState, DiagnosticScan,
    DiagnosticSnapshot, PageAdvance, PublishOutcome, RefreshPassState,
    billing_diagnostic_operation_spec,
};

/// Rows one scan processes in one bounded page.
pub const DIAGNOSTIC_PAGE_SIZE: i64 = 256;
/// Largest number of reconciliation findings stored and returned.
pub const DIAGNOSTIC_MAX_FINDINGS: i64 = 16;
/// A completed snapshot is fresh for this many seconds of database time.
pub const DIAGNOSTIC_FRESHNESS_SECONDS: f64 = 300.0;
/// A refresh pass whose liveness timestamp is older than this is abandoned.
pub const DIAGNOSTIC_REFRESH_ABANDON_SECONDS: f64 = 300.0;
/// Number of scans a complete diagnostic pass requires.
pub const DIAGNOSTIC_SCAN_COUNT: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshOutcome {
    Progress { pass_id: i64, pages_advanced: i64 },
    Published { pass_id: i64 },
    Stale,
}

/// Read the bounded diagnostic summary, its latest findings, and refresh state.
pub async fn load_summary(
    database: &Database,
) -> Result<BillingSummaryRead, crate::billing::BillingError> {
    repository::read_summary(
        database,
        DIAGNOSTIC_MAX_FINDINGS,
        DIAGNOSTIC_FRESHNESS_SECONDS,
        DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
    )
    .await
    .map_err(Into::into)
}

/// The counts `/api/status` may publish: a fresh complete snapshot with no
/// refresh pass in progress, and `None` for every incomplete or stale state.
#[must_use]
pub fn fresh_complete_counts(summary: &BillingSummaryRead) -> Option<(i64, i64)> {
    if summary.refresh.is_some() {
        return None;
    }
    let snapshot = summary.snapshot.as_ref()?;
    if !snapshot.fresh {
        return None;
    }
    Some((snapshot.pending_count, snapshot.failed_count))
}

/// Read the bounded summary and return only fresh complete counts for status.
pub async fn status_billing_counts(database: &Database) -> Option<(i64, i64)> {
    load_summary(database)
        .await
        .ok()
        .as_ref()
        .and_then(fresh_complete_counts)
}

/// Advance one bounded page of each incomplete scan, then publish only if all
/// three scans of the same pass are complete.
///
/// A single tick starts a new pass, resumes an active pass, or abandons a
/// stale pass, then advances at most one page per scan. The page transactions
/// atomically update the cursor, partial aggregate, and bounded findings; a
/// stale pass id never advances or publishes.
pub async fn refresh_bounded(
    database: &Database,
    budget: Duration,
) -> Result<RefreshOutcome, crate::billing::BillingError> {
    let deadline = tokio::time::Instant::now() + budget;
    let pass =
        repository::start_or_resume_pass(database, DIAGNOSTIC_REFRESH_ABANDON_SECONDS).await?;
    let pass_id = pass.pass_id;
    let mut completed = pass.completed;
    let mut pages_advanced = 0_i64;
    for (index, scan) in DiagnosticScan::ALL.into_iter().enumerate() {
        if completed[index] {
            continue;
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(RefreshOutcome::Progress {
                pass_id,
                pages_advanced,
            });
        }
        let outcome = match scan {
            DiagnosticScan::Delivery => {
                repository::advance_delivery_page(
                    database,
                    pass_id,
                    DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
                    DIAGNOSTIC_PAGE_SIZE,
                )
                .await?
            }
            DiagnosticScan::Unbillable => {
                repository::advance_unbillable_page(
                    database,
                    pass_id,
                    DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
                    DIAGNOSTIC_PAGE_SIZE,
                )
                .await?
            }
            DiagnosticScan::Reconciliation => {
                repository::advance_reconciliation_page(
                    database,
                    pass_id,
                    DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
                    DIAGNOSTIC_PAGE_SIZE,
                    DIAGNOSTIC_MAX_FINDINGS,
                )
                .await?
            }
        };
        match outcome {
            PageAdvance::Stale => return Ok(RefreshOutcome::Stale),
            PageAdvance::Advanced { complete, .. } => {
                completed[index] = complete;
                pages_advanced += 1;
            }
        }
    }
    if !completed.iter().all(|complete| *complete) {
        return Ok(RefreshOutcome::Progress {
            pass_id,
            pages_advanced,
        });
    }
    let outcome = repository::publish_snapshot_if_complete(
        database,
        pass_id,
        DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
    )
    .await?;
    Ok(match outcome {
        PublishOutcome::Published => RefreshOutcome::Published { pass_id },
        PublishOutcome::Incomplete => RefreshOutcome::Progress {
            pass_id,
            pages_advanced,
        },
        PublishOutcome::Stale => RefreshOutcome::Stale,
    })
}
