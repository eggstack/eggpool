//! Typed operator routing-policy operations.
//!
//! Validation, snapshot immutability, and cache freshness stay in
//! `crate::routing_policy`; this module owns the durable statements and
//! keeps each policy mutation and its audit row in one transaction.

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::routing_policy::{
    self as repository, ExposureMode, MetadataOverride, RoutingPolicyAuditRow, RoutingPolicyRows,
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
                    "routing_policy_state singleton row",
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
                    "model_metadata_override delete condition",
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

/// Connection-level revision probe for a fused admission snapshot.
pub(crate) fn read_revision_with(
    connection: &tokio_rusqlite::rusqlite::Connection,
) -> Result<i64, tokio_rusqlite::rusqlite::Error> {
    repository::read_revision(connection)
}

pub(crate) async fn read_revision(database: &Database) -> Result<i64, DatabaseError> {
    database
        .call(|connection| repository::read_revision(connection))
        .await
}

pub(crate) async fn load_rows(database: &Database) -> Result<RoutingPolicyRows, DatabaseError> {
    database
        .with_transaction(|connection| repository::load_rows(connection))
        .await
}

pub(crate) async fn set_exposure_mode(
    database: &Database,
    mode: ExposureMode,
    actor_id: String,
) -> Result<(), DatabaseError> {
    database
        .with_transaction(move |connection| {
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
        .with_transaction(move |connection| {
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
        .with_transaction(move |connection| {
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
        .with_transaction(move |connection| {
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
        .with_transaction(move |connection| {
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

pub(crate) async fn recent_audit(
    database: &Database,
    limit: i64,
) -> Result<Vec<RoutingPolicyAuditRow>, DatabaseError> {
    database
        .call(move |connection| repository::recent_audit(connection, limit))
        .await
}
