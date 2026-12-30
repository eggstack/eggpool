//! Runtime lifecycle startup/recovery persistence.
use crate::db::sql;

use crate::db::sql::params;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleOperation {
    AffectedAccounts,
    RecordCrashRecovery,
}

impl LifecycleOperation {
    pub const ALL: &'static [Self] = &[Self::AffectedAccounts, Self::RecordCrashRecovery];
}

pub const fn lifecycle_operation_spec(operation: LifecycleOperation) -> OperationSpec {
    match operation {
        LifecycleOperation::AffectedAccounts => OperationSpec {
            name: "lifecycle.affected_accounts",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        LifecycleOperation::RecordCrashRecovery => OperationSpec {
            name: "lifecycle.record_crash_recovery",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &["operational_events insert atomic"],
            },
        },
    }
}

pub(crate) async fn affected_accounts(database: &Database) -> Result<i64, DatabaseError> {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(DISTINCT account_id) FROM (\
                SELECT account_id FROM requests WHERE status = 'pending'\
                UNION SELECT account_id FROM reservations WHERE status = 'active'\
             )",
                sql::params![],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
}

pub(crate) async fn record_crash_recovery(
    database: &Database,
    details: String,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("lifecycle.record_crash_recovery",move |connection| {
            connection.execute(
                "INSERT INTO operational_events (event_type, details_json) VALUES ('crash_recovery', ?1)",
                params![details],
            )?;
            Ok(())
        })
        .await
}
