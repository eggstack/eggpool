//! Typed operator routing-policy operations.
//!
//! Validation, snapshot immutability, and cache freshness stay in
//! `crate::routing_policy`; this module owns the durable statements and
//! keeps each policy mutation and its audit row in one transaction.
use crate::db::sql;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::routing_policy::{
    self as repository, CapacityKey, ExposureMode, MetadataOverride, RoutingPolicyAuditRow,
    RoutingPolicyRows,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingPolicyOperation {
    ReadRevision,
    LoadRows,
    SetExposureMode,
    SetModelPolicy,
    RemoveModelPolicy,
    SetMetadata,
    RemoveMetadata,
    SetCapacityPolicy,
    RemoveCapacityPolicy,
    RecentAudit,
}

impl RoutingPolicyOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadRevision,
        Self::LoadRows,
        Self::SetExposureMode,
        Self::SetModelPolicy,
        Self::RemoveModelPolicy,
        Self::SetMetadata,
        Self::RemoveMetadata,
        Self::SetCapacityPolicy,
        Self::RemoveCapacityPolicy,
        Self::RecentAudit,
    ];
}

/// The declared atomic contract for every routing policy operation.
pub const fn routing_policy_operation_spec(operation: RoutingPolicyOperation) -> OperationSpec {
    match operation {
        RoutingPolicyOperation::ReadRevision => OperationSpec {
            name: "routing_policy.read_revision",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RoutingPolicyOperation::LoadRows => OperationSpec {
            name: "routing_policy.load_rows",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RoutingPolicyOperation::SetExposureMode => OperationSpec {
            name: "routing_policy.set_exposure_mode",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "lock routing_policy_state singleton before revision mutation",
                    "routing_policy_state revision increments atomically",
                    "routing_policy_audit insert same transaction",
                ],
            },
        },
        RoutingPolicyOperation::SetModelPolicy => OperationSpec {
            name: "routing_policy.set_model_policy",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "routing_policy_state singleton lock serializes policy upserts",
                    "provider_model_policy primary key upsert",
                    "routing_policy_audit insert same transaction",
                ],
            },
        },
        RoutingPolicyOperation::RemoveModelPolicy => OperationSpec {
            name: "routing_policy.remove_model_policy",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "routing_policy_state singleton lock serializes policy deletion",
                    "provider_model_policy delete condition",
                    "routing_policy_audit insert same transaction when removed",
                ],
            },
        },
        RoutingPolicyOperation::SetMetadata => OperationSpec {
            name: "routing_policy.set_metadata",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "routing_policy_state singleton lock serializes metadata upsert",
                    "model_metadata_override scope upsert",
                    "routing_policy_audit insert same transaction",
                ],
            },
        },
        RoutingPolicyOperation::RemoveMetadata => OperationSpec {
            name: "routing_policy.remove_metadata",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "routing_policy_state singleton lock serializes metadata deletion",
                    "model_metadata_override delete condition",
                    "routing_policy_audit insert same transaction when removed",
                ],
            },
        },
        RoutingPolicyOperation::SetCapacityPolicy => OperationSpec {
            name: "routing_policy.set_capacity_policy",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "routing_policy_state singleton lock serializes capacity upsert",
                    "capacity_policy canonical key upsert",
                    "routing_policy_audit insert same transaction",
                ],
            },
        },
        RoutingPolicyOperation::RemoveCapacityPolicy => OperationSpec {
            name: "routing_policy.remove_capacity_policy",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "routing_policy_state singleton lock serializes capacity deletion",
                    "capacity_policy canonical key delete condition",
                    "routing_policy_audit insert same transaction when removed",
                ],
            },
        },
        RoutingPolicyOperation::RecentAudit => OperationSpec {
            name: "routing_policy.recent_audit",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

fn lock_policy_state(connection: &sql::Connection<'_>) -> Result<(), sql::Error> {
    let query = format!(
        "SELECT singleton FROM routing_policy_state WHERE singleton = 1{}",
        connection.row_lock_clause()
    );
    connection.query_row(&query, sql::params![], |row| row.get::<_, i64>(0))?;
    Ok(())
}

/// Connection-level revision probe for a fused admission snapshot.
pub(crate) fn read_revision_with(connection: &sql::Connection<'_>) -> Result<i64, sql::Error> {
    repository::read_revision(connection)
}

pub(crate) async fn read_revision(database: &Database) -> Result<i64, DatabaseError> {
    database
        .sql_call(|connection| repository::read_revision(connection))
        .await
}

pub(crate) async fn load_rows(database: &Database) -> Result<RoutingPolicyRows, DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.load_rows", |connection| {
            repository::load_rows(connection)
        })
        .await
}

pub(crate) async fn set_exposure_mode(
    database: &Database,
    mode: ExposureMode,
    actor_id: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.set_exposure_mode", move |connection| {
            lock_policy_state(connection)?;
            repository::write_mode(connection, mode, &actor_id)?;
            repository::insert_audit(
                connection,
                &actor_id,
                "set_exposure_mode",
                "mode",
                "singleton",
                Some(mode.as_str()),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn set_model_policy(
    database: &Database,
    provider_id: String,
    model_id: String,
    enabled: bool,
    actor_id: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.set_model_policy", move |connection| {
            lock_policy_state(connection)?;
            repository::upsert_model_policy(
                connection,
                &provider_id,
                &model_id,
                enabled,
                &actor_id,
            )?;
            repository::insert_audit(
                connection,
                &actor_id,
                if enabled {
                    "enable_provider_model"
                } else {
                    "disable_provider_model"
                },
                "provider_model",
                &model_id,
                Some(&provider_id),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn remove_model_policy(
    database: &Database,
    provider_id: String,
    model_id: String,
    actor_id: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.remove_model_policy", move |connection| {
            lock_policy_state(connection)?;
            let removed = repository::delete_model_policy(connection, &provider_id, &model_id)?;
            if removed {
                repository::insert_audit(
                    connection,
                    &actor_id,
                    "revert_provider_model",
                    "provider_model",
                    &model_id,
                    Some(&provider_id),
                )?;
            }
            Ok(removed)
        })
        .await
}

pub(crate) async fn set_metadata(
    database: &Database,
    model_id: String,
    provider_id: Option<String>,
    overlay: MetadataOverride,
    actor_id: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.set_metadata", move |connection| {
            lock_policy_state(connection)?;
            repository::upsert_metadata(
                connection,
                &model_id,
                provider_id.as_deref(),
                &overlay,
                &actor_id,
            )?;
            repository::insert_audit(
                connection,
                &actor_id,
                "set_model_metadata",
                "metadata",
                &model_id,
                provider_id.as_deref(),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn remove_metadata(
    database: &Database,
    model_id: String,
    provider_id: Option<String>,
    actor_id: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.remove_metadata", move |connection| {
            lock_policy_state(connection)?;
            let removed =
                repository::delete_metadata(connection, &model_id, provider_id.as_deref())?;
            if removed {
                repository::insert_audit(
                    connection,
                    &actor_id,
                    "revert_model_metadata",
                    "metadata",
                    &model_id,
                    provider_id.as_deref(),
                )?;
            }
            Ok(removed)
        })
        .await
}

pub(crate) async fn set_capacity_policy(
    database: &Database,
    key: CapacityKey,
    max_concurrent: i64,
    queue_depth: i64,
    wait_budget_ms: i64,
    enabled: bool,
    actor_id: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.set_capacity_policy", move |connection| {
            lock_policy_state(connection)?;
            repository::upsert_capacity_policy(
                connection,
                &key,
                max_concurrent,
                queue_depth,
                wait_budget_ms,
                enabled,
                &actor_id,
            )?;
            let detail = format!(
                "max_concurrent={max_concurrent};queue_depth={queue_depth};wait_budget_ms={wait_budget_ms};enabled={enabled}"
            );
            repository::insert_audit(
                connection,
                &actor_id,
                "set_capacity_policy",
                key.kind().as_str(),
                &key.canonical_id(),
                Some(&detail),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn remove_capacity_policy(
    database: &Database,
    key: CapacityKey,
    actor_id: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("routing_policy.remove_capacity_policy", move |connection| {
            lock_policy_state(connection)?;
            let removed = repository::delete_capacity_policy(connection, &key)?;
            if removed {
                repository::insert_audit(
                    connection,
                    &actor_id,
                    "revert_capacity_policy",
                    key.kind().as_str(),
                    &key.canonical_id(),
                    None,
                )?;
            }
            Ok(removed)
        })
        .await
}

pub(crate) async fn recent_audit(
    database: &Database,
    limit: i64,
) -> Result<Vec<RoutingPolicyAuditRow>, DatabaseError> {
    database
        .sql_call(move |connection| repository::recent_audit(connection, limit))
        .await
}
