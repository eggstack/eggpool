//! Bounded crash reconciliation reads and atomic conditional repairs.

use crate::coordinator::ReconciliationClassification;
use crate::{
    db::contract::{ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec},
    db::{Database, DatabaseError},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinatorReconciliationOperation {
    ClassifyBounded,
    FixBounded,
}
impl CoordinatorReconciliationOperation {
    pub const ALL: &'static [Self] = &[Self::ClassifyBounded, Self::FixBounded];
}
pub const fn coordinator_reconciliation_operation_spec(
    operation: CoordinatorReconciliationOperation,
) -> OperationSpec {
    match operation {
        CoordinatorReconciliationOperation::ClassifyBounded => OperationSpec {
            name: "coordinator_reconciliation.classify_bounded",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CoordinatorReconciliationOperation::FixBounded => OperationSpec {
            name: "coordinator_reconciliation.fix_bounded",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "each bounded update rechecks pending/active/nonterminal state in its WHERE predicate",
                    "requests, attempts, reservations, billing reservation splits, and active user/instance holds change in one transaction",
                    "row locks on selected request/attempt/reservation/hold rows serialize racing passes; a loser fixes zero rows",
                    "repair inserts no rows and does not mutate usage or settlement evidence",
                ],
            },
        },
    }
}

pub(crate) async fn classify_bounded(
    database: &Database,
    batch: i64,
) -> Result<crate::coordinator::ReconciliationClassification, DatabaseError> {
    database
        .sql_snapshot_by_name(
            "coordinator_reconciliation.classify_bounded",
            move |connection| {
                let pending_without_attempt: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status = 'pending'
                        AND NOT EXISTS (SELECT 1 FROM request_attempts a WHERE a.request_id = r.id)
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let pending_with_open: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status = 'pending'
                        AND EXISTS (SELECT 1 FROM request_attempts a
                                    WHERE a.request_id = r.id AND a.completed_at IS NULL)
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let open_with_reservation: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT a.id FROM request_attempts a
                      JOIN reservations res ON res.request_id = a.request_id
                        AND res.account_id = a.account_id AND res.model_id = a.model_id
                      WHERE a.completed_at IS NULL AND res.status = 'active'
                      ORDER BY a.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let open_with_terminal_parent: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT a.id FROM request_attempts a
                      JOIN requests r ON r.id = a.request_id
                      WHERE a.completed_at IS NULL AND r.status != 'pending'
                      ORDER BY a.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let terminal_with_reservation: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT a.id FROM request_attempts a
                      JOIN reservations res ON res.request_id = a.request_id
                        AND res.account_id = a.account_id AND res.model_id = a.model_id
                      WHERE a.completed_at IS NOT NULL AND res.status = 'active'
                      ORDER BY a.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let converged_terminal: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status != 'pending'
                        AND NOT EXISTS (SELECT 1 FROM request_attempts a
                                        WHERE a.request_id = r.id AND a.completed_at IS NULL)
                        AND NOT EXISTS (SELECT 1 FROM reservations res
                                        WHERE res.request_id = r.id AND res.status = 'active')
                        AND NOT EXISTS (SELECT 1 FROM billing_reservation_splits split
                                        WHERE split.request_id = r.id AND split.state = 'active')
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let pending_with_user_hold: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status = 'pending'
                        AND EXISTS (SELECT 1 FROM user_budget_reservations h
                                    WHERE h.request_id = r.id AND h.status = 'active')
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let pending_with_instance_hold: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status = 'pending'
                        AND EXISTS (SELECT 1 FROM instance_budget_reservations h
                                    WHERE h.request_id = r.id AND h.status = 'active')
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let pending_with_billing_split: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status = 'pending'
                        AND EXISTS (SELECT 1 FROM billing_reservation_splits s
                                    WHERE s.request_id = r.id AND s.state = 'active')
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                let interrupted_with_billing_split: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM (SELECT r.id FROM requests r
                      WHERE r.status = 'interrupted'
                        AND EXISTS (SELECT 1 FROM billing_reservation_splits s
                                    WHERE s.request_id = r.id AND s.state = 'active')
                      ORDER BY r.id LIMIT ?1)",
                    [batch],
                    |row| row.get(0),
                )?;
                Ok(ReconciliationClassification {
                    pending_requests_without_attempt: pending_without_attempt.max(0) as usize,
                    pending_requests_with_open_attempt: pending_with_open.max(0) as usize,
                    open_attempts_with_active_reservation: open_with_reservation.max(0) as usize,
                    open_attempts_with_terminal_parent: open_with_terminal_parent.max(0) as usize,
                    terminal_attempts_with_active_reservation: terminal_with_reservation.max(0)
                        as usize,
                    pending_requests_with_active_user_hold: pending_with_user_hold.max(0) as usize,
                    pending_requests_with_active_instance_hold: pending_with_instance_hold.max(0)
                        as usize,
                    pending_requests_with_active_billing_split: pending_with_billing_split.max(0)
                        as usize,
                    interrupted_requests_with_active_billing_split: interrupted_with_billing_split
                        .max(0)
                        as usize,
                    converged_terminal_requests: converged_terminal.max(0) as usize,
                })
            },
        )
        .await
}

pub(crate) async fn fix_bounded(
    database: &Database,
    batch: i64,
) -> Result<(usize, usize, usize, usize, usize, usize), DatabaseError> {
    database
        .sql_transaction_by_name("coordinator_reconciliation.fix_bounded",move |connection| {
            let lock = connection.row_lock_clause();
            // Frozen Python `_crash_recovery` policy: every pending
            // request is definitively dead after process death. No
            // time gate, no cost/token mutation.
            let requests = connection.execute(
                &format!("UPDATE requests SET status = 'interrupted', completed_at = datetime('now') WHERE status = 'pending' AND id IN (SELECT id FROM requests WHERE status = 'pending' ORDER BY id LIMIT ?1{lock})"),
                [batch],
            )?;
            // Every active reservation is released with the explicit
            // crash-recovery reason. Monetary and token estimates stay
            // exactly as persisted: no double-charge path exists here.
            let reservations = connection.execute(
                &format!("UPDATE reservations SET status = 'released', released_at = datetime('now'), release_reason = 'crash_recovery' WHERE status = 'active' AND id IN (SELECT id FROM reservations WHERE status = 'active' ORDER BY id LIMIT ?1{lock})"),
                [batch],
            )?;
            // Every open attempt is terminalized with the explicit
            // interruption class. The request row is never resurrected
            // and no provider replay is scheduled: callers must issue a
            // brand-new proxy request id for new work.
            let attempts = connection.execute(
                &format!("UPDATE request_attempts SET completed_at = datetime('now'), error_class = 'process_interrupted' WHERE completed_at IS NULL AND id IN (SELECT id FROM request_attempts WHERE completed_at IS NULL ORDER BY id LIMIT ?1{lock})"),
                [batch],
            )?;
            // Active budget holds on interrupted requests are
            // compensation, not credit: the logical request can never
            // settle (finalization conflicts on terminal rows and
            // retries fail closed without an active hold), so the
            // reservation must not keep occupying quota. Usage buckets
            // and attempt-usage facts are untouched — unknown usage
            // stays unknown. `settled_at` stays NULL: the hold never
            // settled. Only interrupted requests are eligible, so a
            // live pending request's hold is never touched here.
            let user_holds = connection.execute(
                &format!("UPDATE user_budget_reservations SET status = 'released' WHERE status = 'active' AND request_id IN (SELECT id FROM requests WHERE status = 'interrupted' ORDER BY id LIMIT ?1{lock})"),
                [batch],
            )?;
            let instance_holds = connection.execute(
                &format!("UPDATE instance_budget_reservations SET status = 'released' WHERE status = 'active' AND request_id IN (SELECT id FROM requests WHERE status = 'interrupted' ORDER BY id LIMIT ?1{lock})"),
                [batch],
            )?;
            // Active billing reservation splits hold account funds for a
            // request that can never settle after interruption. Release them
            // in the same transaction without posting anything, preserving
            // settlement evidence and cached balances. Bounding the subquery
            // by active split rows prevents a request with no split from
            // starving later splits; only interrupted requests are eligible.
            let billing_splits = connection.execute(
                &format!("UPDATE billing_reservation_splits SET state = 'released', released_at = datetime('now') WHERE state = 'active' AND request_id IN (SELECT s.request_id FROM billing_reservation_splits s WHERE s.state = 'active' AND s.request_id IN (SELECT r.id FROM requests r WHERE r.status = 'interrupted') ORDER BY s.request_id LIMIT ?1{lock})"),
                [batch],
            )?;
            Ok((
                requests,
                reservations,
                attempts,
                user_holds,
                instance_holds,
                billing_splits,
            ))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::classify_bounded;
    use crate::coordinator::ReconciliationClassification;
    use crate::db::{Database, DatabaseConfig, MigrationRunner};

    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("reconciliation-snapshot.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        (directory, database)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn classify_bounded_executes_one_snapshot_transaction() {
        let (_directory, database) = migrated_database().await;
        let before = database.stats();
        let classification = classify_bounded(&database, 16)
            .await
            .expect("classification read succeeds");
        let after = database.stats();
        assert_eq!(classification, ReconciliationClassification::default());
        assert_eq!(
            after.calls - before.calls,
            1,
            "classification is one declared database call"
        );
        assert_eq!(
            after.transactions - before.transactions,
            1,
            "classification executes as one snapshot-read transaction"
        );
        database.close().await.expect("database closes");
    }
}
