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
                    "requests, attempts, reservations, and active user/instance holds change in one transaction",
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
        .call(move |connection| {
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
                converged_terminal_requests: converged_terminal.max(0) as usize,
            })
        })
        .await
}

pub(crate) async fn fix_bounded(
    database: &Database,
    batch: i64,
) -> Result<(usize, usize, usize, usize, usize), DatabaseError> {
    database
        .with_transaction(move |connection| {
            // Frozen Python `_crash_recovery` policy: every pending
            // request is definitively dead after process death. No
            // time gate, no cost/token mutation.
            let requests = connection.execute(
                "UPDATE requests SET status = 'interrupted', completed_at = CURRENT_TIMESTAMP
                      WHERE id IN (SELECT id FROM requests WHERE status = 'pending'
                                    ORDER BY id LIMIT ?1)",
                [batch],
            )?;
            // Every active reservation is released with the explicit
            // crash-recovery reason. Monetary and token estimates stay
            // exactly as persisted: no double-charge path exists here.
            let reservations = connection.execute(
                "UPDATE reservations SET status = 'released', released_at = CURRENT_TIMESTAMP,
                      release_reason = 'crash_recovery'
                      WHERE id IN (SELECT id FROM reservations WHERE status = 'active'
                                    ORDER BY id LIMIT ?1)",
                [batch],
            )?;
            // Every open attempt is terminalized with the explicit
            // interruption class. The request row is never resurrected
            // and no provider replay is scheduled: callers must issue a
            // brand-new proxy request id for new work.
            let attempts = connection.execute(
                "UPDATE request_attempts SET completed_at = CURRENT_TIMESTAMP,
                      error_class = 'process_interrupted'
                      WHERE id IN (SELECT id FROM request_attempts WHERE completed_at IS NULL
                                    ORDER BY id LIMIT ?1)",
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
                "UPDATE user_budget_reservations SET status = 'released'
                      WHERE status = 'active' AND request_id IN
                        (SELECT id FROM requests WHERE status = 'interrupted'
                          ORDER BY id LIMIT ?1)",
                [batch],
            )?;
            let instance_holds = connection.execute(
                "UPDATE instance_budget_reservations SET status = 'released'
                      WHERE status = 'active' AND request_id IN
                        (SELECT id FROM requests WHERE status = 'interrupted'
                          ORDER BY id LIMIT ?1)",
                [batch],
            )?;
            Ok((requests, reservations, attempts, user_holds, instance_holds))
        })
        .await
}
