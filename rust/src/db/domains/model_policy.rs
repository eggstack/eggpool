//! Model authorization policy persistence.
//!
//! Policy validation and authorization stay in the model-policy domain module;
//! this module owns stored rows, SQL, transaction boundaries, and row mapping.
use crate::db::sql;

use std::collections::{BTreeMap, BTreeSet};

use crate::db::sql::{Error as SqliteError, OptionalExtension};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};
use crate::model_policy::{PolicyProfileRuleSummary, PolicyProfileSummary, ProfileRateTier};
use crate::web_session::SessionFence;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelPolicyOperation {
    ReadRevision,
    ListProfiles,
    ListProfileAssignments,
    ListUserOverrides,
    ListProfileRules,
    DefaultMemberProfile,
    PrepaidProfile,
    RebuildSnapshot,
    CreateProfile,
    SetPrepaidProfile,
    SetDefaultMemberProfile,
    RemoveProfileRule,
    UpdateProfile,
    DeleteProfile,
    SetProfileRule,
    SetProfilePreference,
    AssignProfile,
    SetUserOverride,
    RemoveUserOverride,
    SetInstanceDenial,
}

impl ModelPolicyOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadRevision,
        Self::ListProfiles,
        Self::ListProfileAssignments,
        Self::ListUserOverrides,
        Self::ListProfileRules,
        Self::DefaultMemberProfile,
        Self::PrepaidProfile,
        Self::RebuildSnapshot,
        Self::CreateProfile,
        Self::SetPrepaidProfile,
        Self::SetDefaultMemberProfile,
        Self::RemoveProfileRule,
        Self::UpdateProfile,
        Self::DeleteProfile,
        Self::SetProfileRule,
        Self::SetProfilePreference,
        Self::AssignProfile,
        Self::SetUserOverride,
        Self::RemoveUserOverride,
        Self::SetInstanceDenial,
    ];
}

/// The declared consistency and concurrency contract for model-policy SQL.
pub const fn model_policy_operation_spec(operation: ModelPolicyOperation) -> OperationSpec {
    match operation {
        ModelPolicyOperation::ReadRevision => OperationSpec {
            name: "model_policy.read_revision",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::ListProfiles => OperationSpec {
            name: "model_policy.list_profiles",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::ListProfileAssignments => OperationSpec {
            name: "model_policy.list_profile_assignments",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::ListUserOverrides => OperationSpec {
            name: "model_policy.list_user_overrides",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::ListProfileRules => OperationSpec {
            name: "model_policy.list_profile_rules",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::DefaultMemberProfile => OperationSpec {
            name: "model_policy.default_member_profile",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::PrepaidProfile => OperationSpec {
            name: "model_policy.prepaid_profile",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::RebuildSnapshot => OperationSpec {
            name: "model_policy.rebuild_snapshot",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ModelPolicyOperation::CreateProfile => OperationSpec {
            name: "model_policy.create_profile",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "policy_profiles.id primary key and name unique",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        ModelPolicyOperation::SetPrepaidProfile => OperationSpec {
            name: "model_policy.set_prepaid_profile",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "policy_state singleton row lock and conditional update",
                    "policy_profiles.id row lock for non-null designation",
                    "user_admin_audit insert same transaction when changed",
                ],
            },
        },
        ModelPolicyOperation::SetDefaultMemberProfile => OperationSpec {
            name: "model_policy.set_default_member_profile",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "policy_state singleton row lock and conditional update",
                    "policy_profiles.id row lock for non-null designation",
                    "user_admin_audit insert same transaction when changed",
                ],
            },
        },
        ModelPolicyOperation::RemoveProfileRule => OperationSpec {
            name: "model_policy.remove_profile_rule",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "profile_model_rules(profile_id, model_id) conditional delete",
                    "policy_profiles.version bump only when a rule was removed",
                    "user_admin_audit insert only when a rule was removed",
                ],
            },
        },
        ModelPolicyOperation::UpdateProfile => OperationSpec {
            name: "model_policy.update_profile",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::OptimisticVersion,
                constraints: &[
                    "policy_profiles.id/version compare-and-swap",
                    "policy_profiles.name unique",
                    "user_admin_audit insert same transaction when changed",
                ],
            },
        },
        ModelPolicyOperation::DeleteProfile => OperationSpec {
            name: "model_policy.delete_profile",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "policy_profiles.id row lock and version-conditional delete",
                    "user_profile_assignments.profile_id foreign key prevents concurrent assignment",
                    "policy_state.singleton row lock protects default designation check",
                    "user_admin_audit insert same transaction when deleted",
                ],
            },
        },
        ModelPolicyOperation::SetProfileRule => OperationSpec {
            name: "model_policy.set_profile_rule",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "profile_model_rules(profile_id, model_id) unique upsert",
                    "policy_profiles.version bump in same transaction",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        ModelPolicyOperation::SetProfilePreference => OperationSpec {
            name: "model_policy.set_profile_preference",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "policy profile, exact rule, and instance denial checks in same transaction",
                    "serialize model-policy writes across absent-row denial check",
                    "policy_profiles.version update and user_admin_audit insert same transaction",
                ],
            },
        },
        ModelPolicyOperation::AssignProfile => OperationSpec {
            name: "model_policy.assign_profile",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "user_profile_assignments.user_id unique upsert",
                    "user_profile_assignments user/profile foreign keys",
                    "user_plan_assignments displaced profile follows the operator assignment",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        ModelPolicyOperation::SetUserOverride => OperationSpec {
            name: "model_policy.set_user_override",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "user_policy_overrides(user_id, model_id) unique upsert",
                    "user_policy_overrides.user_id foreign key",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        ModelPolicyOperation::RemoveUserOverride => OperationSpec {
            name: "model_policy.remove_user_override",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "user_policy_overrides(user_id, model_id) conditional delete",
                    "user_admin_audit insert only when an override was removed",
                ],
            },
        },
        ModelPolicyOperation::SetInstanceDenial => OperationSpec {
            name: "model_policy.set_instance_denial",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "instance_model_denials.model_id unique insert or delete",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DesignationOutcome {
    Changed(bool),
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfilePreferenceOutcome {
    Updated,
    PreferredModelDenied,
}

#[derive(Debug)]
pub(crate) struct StoredPolicyProfile {
    pub id: String,
    pub default_effect: String,
    pub preferred_model_id: Option<String>,
    pub rate_tier: ProfileRateTier,
}

#[derive(Debug)]
pub(crate) struct UpdateProfileCommand {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) effect: &'static str,
    pub(crate) rate_tier: ProfileRateTier,
    pub(crate) expected_version: i64,
    pub(crate) actor_id: String,
    pub(crate) fence: Option<SessionFence>,
}

#[derive(Debug)]
pub(crate) struct ModelPolicySnapshotData {
    pub revision: i64,
    pub role: String,
    pub default_member_profile_id: Option<String>,
    pub designated_prepaid_profile_id: Option<String>,
    pub assigned_profile: Option<StoredPolicyProfile>,
    pub plan_displaced_profile_id: Option<Option<String>>,
    pub plan_has_policy_profile: bool,
    pub profile_rate_tiers: BTreeMap<String, ProfileRateTier>,
    pub profile_rules: Vec<(String, String)>,
    pub user_overrides: Vec<(String, String)>,
    pub instance_denials: Vec<String>,
}

/// Connection-level revision probe used by the fused admission read.
pub(crate) fn read_revision(connection: &sql::Connection<'_>) -> Result<i64, sql::Error> {
    connection.query_row(
        "SELECT revision FROM policy_state WHERE singleton = 1",
        sql::params![],
        |row| row.get::<_, i64>(0),
    )
}

fn tier_from_parts(
    max_concurrent: Option<i64>,
    max_requests_per_minute: Option<i64>,
    max_tokens_per_second: Option<i64>,
) -> ProfileRateTier {
    let convert = |value: Option<i64>| {
        value
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
    };
    ProfileRateTier {
        max_concurrent: convert(max_concurrent),
        max_requests_per_minute: convert(max_requests_per_minute),
        max_tokens_per_second: convert(max_tokens_per_second),
    }
}

fn read_profile_rate_tier(
    connection: &sql::Connection<'_>,
    profile_id: &str,
) -> Result<Option<ProfileRateTier>, SqliteError> {
    connection
        .query_row(
            "SELECT max_concurrent, max_requests_per_minute, max_tokens_per_second \
             FROM policy_profiles WHERE id = ?1",
            [profile_id],
            |row| Ok(tier_from_parts(row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
}

fn validate_mutation_actor(
    connection: &sql::Connection<'_>,
    actor_id: &str,
    fence: Option<&SessionFence>,
) -> Result<(), SqliteError> {
    if let Some(fence) = fence
        && !fence.validates_actor(connection, actor_id, true)?
    {
        return Err(SqliteError::QueryReturnedNoRows);
    }
    Ok(())
}

fn lock_policy_state(connection: &sql::Connection<'_>) -> Result<(), SqliteError> {
    let lock = connection.row_lock_clause();
    let query = format!("SELECT singleton FROM policy_state WHERE singleton = 1{lock}");
    connection.query_row(&query, sql::params![], |_| Ok(()))?;
    Ok(())
}

fn lock_profile(connection: &sql::Connection<'_>, profile_id: &str) -> Result<bool, SqliteError> {
    let lock = connection.row_lock_clause();
    let query = format!("SELECT id FROM policy_profiles WHERE id = ?1{lock}");
    Ok(connection
        .query_row(&query, [profile_id], |row| row.get::<_, String>(0))
        .optional()?
        .is_some())
}

fn is_query_returned_no_rows(error: &DatabaseError) -> bool {
    match error {
        DatabaseError::Query { source, .. } => {
            matches!(source.as_ref(), SqliteError::QueryReturnedNoRows)
        }
        DatabaseError::Sqlite { source, .. } | DatabaseError::Transaction { source } => {
            matches!(
                source.as_ref(),
                tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows
            )
        }
        _ => false,
    }
}

fn is_invalid_parameter_name(error: &DatabaseError) -> bool {
    match error {
        DatabaseError::Query { source, .. } => {
            matches!(source.as_ref(), SqliteError::InvalidParameterName(_))
        }
        DatabaseError::Sqlite { source, .. } | DatabaseError::Transaction { source } => {
            matches!(
                source.as_ref(),
                tokio_rusqlite::rusqlite::Error::InvalidParameterName(_)
            )
        }
        _ => false,
    }
}

pub(crate) async fn create_profile(
    database: &Database,
    id: String,
    name: String,
    default_effect: &'static str,
    rate_tier: ProfileRateTier,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.create_profile", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            connection.execute(
                "INSERT INTO policy_profiles(id, name, default_effect, max_concurrent, \
                 max_requests_per_minute, max_tokens_per_second, created_by, updated_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                (
                    &id,
                    &name,
                    default_effect,
                    rate_tier.max_concurrent.map(i64::from),
                    rate_tier.max_requests_per_minute.map(i64::from),
                    rate_tier.max_tokens_per_second.map(i64::from),
                    &actor_id,
                ),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'create_profile', 'profile', ?2)",
                (&actor_id, &id),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn list_profiles(
    database: &Database,
) -> Result<Vec<PolicyProfileSummary>, DatabaseError> {
    database.sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT p.id, p.name, p.default_effect, p.preferred_model_id, p.version, \
                        p.max_concurrent, p.max_requests_per_minute, p.max_tokens_per_second, \
                        (SELECT COUNT(*) FROM user_profile_assignments a WHERE a.profile_id = p.id), \
                        (SELECT COUNT(*) FROM profile_model_rules r WHERE r.profile_id = p.id), \
                        COALESCE(p.id = (SELECT default_member_profile_id FROM policy_state WHERE singleton = 1), FALSE) \
                 FROM policy_profiles p ORDER BY LOWER(p.name), p.id LIMIT 200",
            )?;
            statement
                .query_map(sql::params![], |row| {
                    Ok(PolicyProfileSummary {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        default_effect: row.get(2)?,
                        preferred_model_id: row.get(3)?,
                        version: row.get(4)?,
                        rate_tier: tier_from_parts(row.get(5)?, row.get(6)?, row.get(7)?),
                        assigned_users: row.get(8)?,
                        model_rules: row.get(9)?,
                        is_default_member_profile: row.get(10)?,
                    })
                })?
                .collect()
        })
        .await
}

pub(crate) async fn list_profile_assignments(
    database: &Database,
) -> Result<Vec<(String, String)>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT user_id, profile_id FROM user_profile_assignments ORDER BY user_id",
            )?;
            statement
                .query_map(sql::params![], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .await
}

pub(crate) async fn list_user_overrides(
    database: &Database,
) -> Result<Vec<(String, String, String)>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT user_id, model_id, effect FROM user_policy_overrides \
                 ORDER BY user_id, model_id",
            )?;
            statement
                .query_map(sql::params![], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?
                .collect()
        })
        .await
}

pub(crate) async fn list_profile_rules(
    database: &Database,
) -> Result<Vec<PolicyProfileRuleSummary>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT profile_id, model_id, effect FROM profile_model_rules \
                 ORDER BY profile_id, model_id LIMIT 2000",
            )?;
            statement
                .query_map(sql::params![], |row| {
                    Ok(PolicyProfileRuleSummary {
                        profile_id: row.get(0)?,
                        model_id: row.get(1)?,
                        effect: row.get(2)?,
                    })
                })?
                .collect()
        })
        .await
}

pub(crate) async fn default_member_profile(
    database: &Database,
) -> Result<Option<String>, DatabaseError> {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT default_member_profile_id FROM policy_state WHERE singleton = 1",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
}

pub(crate) async fn prepaid_profile(database: &Database) -> Result<Option<String>, DatabaseError> {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT prepaid_profile_id FROM policy_state WHERE singleton = 1",
                sql::params![],
                |row| row.get::<_, Option<String>>(0),
            )
        })
        .await
}

pub(crate) async fn set_prepaid_profile(
    database: &Database,
    profile_id: Option<String>,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<DesignationOutcome, DatabaseError> {
    let result = database
        .sql_transaction_by_name("model_policy.set_prepaid_profile", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            if let Some(profile_id) = profile_id.as_deref()
                && !lock_profile(connection, profile_id)?
            {
                return Err(SqliteError::QueryReturnedNoRows);
            }
            lock_policy_state(connection)?;
            let current: Option<String> = connection.query_row(
                "SELECT prepaid_profile_id FROM policy_state WHERE singleton = 1",
                sql::params![],
                |row| row.get(0),
            )?;
            if current == profile_id {
                return Ok(false);
            }
            connection.execute(
                "UPDATE policy_state SET prepaid_profile_id = ?1 WHERE singleton = 1",
                [profile_id.as_deref()],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, ?2, ?3, ?4)",
                (
                    &actor_id,
                    if profile_id.is_some() {
                        "set_prepaid_profile"
                    } else {
                        "clear_prepaid_profile"
                    },
                    if profile_id.is_some() {
                        "profile"
                    } else {
                        "instance"
                    },
                    profile_id.as_deref().unwrap_or("singleton"),
                ),
            )?;
            Ok(true)
        })
        .await;
    match result {
        Ok(changed) => Ok(DesignationOutcome::Changed(changed)),
        Err(error) if is_query_returned_no_rows(&error) => Ok(DesignationOutcome::Missing),
        Err(error) => Err(error),
    }
}

pub(crate) async fn set_default_member_profile(
    database: &Database,
    profile_id: Option<String>,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<DesignationOutcome, DatabaseError> {
    let result = database
        .sql_transaction_by_name(
            "model_policy.set_default_member_profile",
            move |connection| {
                validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
                if let Some(profile_id) = profile_id.as_deref()
                    && !lock_profile(connection, profile_id)?
                {
                    return Err(SqliteError::QueryReturnedNoRows);
                }
                lock_policy_state(connection)?;
                let current: Option<String> = connection.query_row(
                    "SELECT default_member_profile_id FROM policy_state WHERE singleton = 1",
                    sql::params![],
                    |row| row.get(0),
                )?;
                if current == profile_id {
                    return Ok(false);
                }
                connection.execute(
                    "UPDATE policy_state SET default_member_profile_id = ?1 WHERE singleton = 1",
                    [profile_id.as_deref()],
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, ?2, ?3, ?4)",
                    (
                        &actor_id,
                        if profile_id.is_some() {
                            "set_default_member_profile"
                        } else {
                            "clear_default_member_profile"
                        },
                        if profile_id.is_some() {
                            "profile"
                        } else {
                            "instance"
                        },
                        profile_id.as_deref().unwrap_or("singleton"),
                    ),
                )?;
                Ok(true)
            },
        )
        .await;
    match result {
        Ok(changed) => Ok(DesignationOutcome::Changed(changed)),
        Err(error) if is_query_returned_no_rows(&error) => Ok(DesignationOutcome::Missing),
        Err(error) => Err(error),
    }
}

pub(crate) async fn remove_profile_rule(
    database: &Database,
    profile_id: String,
    model_id: String,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.remove_profile_rule", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            if !lock_profile(connection, &profile_id)? {
                return Ok(false);
            }
            lock_policy_state(connection)?;
            let removed = connection.execute(
                "DELETE FROM profile_model_rules WHERE profile_id = ?1 AND model_id = ?2",
                (&profile_id, &model_id),
            )?;
            if removed == 1 {
                connection.execute(
                    "UPDATE policy_profiles SET version = version + 1, updated_by = ?2, \
                     updated_at = datetime('now') WHERE id = ?1",
                    (&profile_id, &actor_id),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'remove_profile_rule', 'profile', ?2)",
                    (&actor_id, &profile_id),
                )?;
            }
            Ok(removed == 1)
        })
        .await
}

pub(crate) async fn update_profile(
    database: &Database,
    command: UpdateProfileCommand,
) -> Result<bool, DatabaseError> {
    let UpdateProfileCommand {
        id,
        name,
        effect,
        rate_tier,
        expected_version,
        actor_id,
        fence,
    } = command;
    database
        .sql_transaction_by_name("model_policy.update_profile", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            if !lock_profile(connection, &id)? {
                return Ok(false);
            }
            lock_policy_state(connection)?;
            let changed = connection.execute(
                "UPDATE policy_profiles SET name = ?1, default_effect = ?2, \
                 max_concurrent = ?3, max_requests_per_minute = ?4, \
                 max_tokens_per_second = ?5, version = version + 1, updated_by = ?6, \
                 updated_at = datetime('now') \
                 WHERE id = ?7 AND version = ?8",
                (
                    &name,
                    effect,
                    rate_tier.max_concurrent.map(i64::from),
                    rate_tier.max_requests_per_minute.map(i64::from),
                    rate_tier.max_tokens_per_second.map(i64::from),
                    &actor_id,
                    &id,
                    expected_version,
                ),
            )?;
            if changed == 1 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'update_profile', 'profile', ?2)",
                    (&actor_id, &id),
                )?;
            }
            Ok(changed == 1)
        })
        .await
}

pub(crate) async fn delete_profile(
    database: &Database,
    id: String,
    expected_version: i64,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<bool, DatabaseError> {
    database.sql_transaction_by_name("model_policy.delete_profile",move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            if !lock_profile(connection, &id)? {
                return Ok(false);
            }
            lock_policy_state(connection)?;
            let assigned: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM user_profile_assignments WHERE profile_id = ?1)",
                [&id],
                |row| row.get(0),
            )?;
            let is_default: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM policy_state WHERE singleton = 1 AND default_member_profile_id = ?1)",
                [&id],
                |row| row.get(0),
            )?;
            if assigned || is_default {
                return Ok(false);
            }
            let changed = connection.execute(
                "DELETE FROM policy_profiles WHERE id = ?1 AND version = ?2",
                (&id, expected_version),
            )?;
            if changed == 1 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'delete_profile', 'profile', ?2)",
                    (&actor_id, &id),
                )?;
            }
            Ok(changed == 1)
        })
        .await
}

pub(crate) async fn set_profile_rule(
    database: &Database,
    profile_id: String,
    model_id: String,
    effect: &'static str,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("model_policy.set_profile_rule",move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            if !lock_profile(connection, &profile_id)? {
                return Err(SqliteError::QueryReturnedNoRows);
            }
            lock_policy_state(connection)?;
            connection.execute(
                "INSERT INTO profile_model_rules(profile_id, model_id, effect, created_by, updated_by) \
                 VALUES (?1, ?2, ?3, ?4, ?4) \
                 ON CONFLICT(profile_id, model_id) DO UPDATE SET \
                     effect = excluded.effect, updated_by = excluded.updated_by, \
                     updated_at = datetime('now')",
                (&profile_id, &model_id, effect, &actor_id),
            )?;
            connection.execute(
                "UPDATE policy_profiles SET version = version + 1, updated_by = ?2, \
                 updated_at = datetime('now') WHERE id = ?1",
                (&profile_id, &actor_id),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'set_profile_rule', 'profile', ?2)",
                (&actor_id, &profile_id),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn set_profile_preference<F>(
    database: &Database,
    profile_id: String,
    model_id: Option<String>,
    actor_id: String,
    fence: Option<SessionFence>,
    mut is_allowed: F,
) -> Result<ProfilePreferenceOutcome, DatabaseError>
where
    F: FnMut(&str, Option<&str>, bool) -> bool + Send + 'static,
{
    let result = database
        .sql_transaction_by_name("model_policy.set_profile_preference", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            if !lock_profile(connection, &profile_id)? {
                return Err(SqliteError::QueryReturnedNoRows);
            }
            lock_policy_state(connection)?;
            let default_effect = connection.query_row(
                "SELECT default_effect FROM policy_profiles WHERE id = ?1",
                [&profile_id],
                |row| row.get::<_, String>(0),
            )?;
            if let Some(model_id) = model_id.as_deref() {
                let rule = connection
                    .query_row(
                        "SELECT effect FROM profile_model_rules \
                         WHERE profile_id = ?1 AND model_id = ?2",
                        (&profile_id, model_id),
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?;
                let instance_denied = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM instance_model_denials WHERE model_id = ?1)",
                    [model_id],
                    |row| row.get::<_, bool>(0),
                )?;
                if !is_allowed(&default_effect, rule.as_deref(), instance_denied) {
                    return Err(SqliteError::InvalidParameterName(
                        "preferred model is denied by policy".to_owned(),
                    ));
                }
            }
            connection.execute(
                "UPDATE policy_profiles SET preferred_model_id = ?2, \
                 version = version + 1, updated_by = ?3, updated_at = datetime('now') \
                 WHERE id = ?1",
                (&profile_id, &model_id, &actor_id),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'set_profile_preference', 'profile', ?2)",
                (&actor_id, &profile_id),
            )?;
            Ok(())
        })
        .await;
    match result {
        Ok(()) => Ok(ProfilePreferenceOutcome::Updated),
        Err(error) if is_invalid_parameter_name(&error) => {
            Ok(ProfilePreferenceOutcome::PreferredModelDenied)
        }
        Err(error) => Err(error),
    }
}

pub(crate) async fn assign_profile(
    database: &Database,
    user_id: String,
    profile_id: String,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.assign_profile", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            let _profile_exists = lock_profile(connection, &profile_id)?;
            lock_policy_state(connection)?;
            connection.execute(
                "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by) \
                 VALUES (?1, ?2, ?3) \
                 ON CONFLICT(user_id) DO UPDATE SET \
                     profile_id = excluded.profile_id, \
                     version = user_profile_assignments.version + 1, \
                     assigned_by = excluded.assigned_by, updated_at = datetime('now')",
                (&user_id, &profile_id, &actor_id),
            )?;
            connection.execute(
                "UPDATE user_plan_assignments
                 SET displaced_profile_id = ?2, updated_at = datetime('now')
                 WHERE user_id = ?1",
                (&user_id, &profile_id),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'assign_profile', 'user', ?2)",
                (&actor_id, &user_id),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn set_user_override(
    database: &Database,
    user_id: String,
    model_id: String,
    effect: &'static str,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.set_user_override", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            connection.execute(
                "INSERT INTO user_policy_overrides(user_id, model_id, effect, updated_by) \
                 VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT(user_id, model_id) DO UPDATE SET \
                     effect = excluded.effect, updated_by = excluded.updated_by, \
                     updated_at = datetime('now')",
                (&user_id, &model_id, effect, &actor_id),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'set_user_override', 'user', ?2)",
                (&actor_id, &user_id),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn remove_user_override(
    database: &Database,
    user_id: String,
    model_id: String,
    actor_id: String,
    fence: Option<SessionFence>,
) -> Result<bool, DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.remove_user_override", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            let removed = connection.execute(
                "DELETE FROM user_policy_overrides WHERE user_id = ?1 AND model_id = ?2",
                (&user_id, &model_id),
            )?;
            if removed == 1 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'remove_user_override', 'user', ?2)",
                    (&actor_id, &user_id),
                )?;
            }
            Ok(removed == 1)
        })
        .await
}

pub(crate) async fn set_instance_denial(
    database: &Database,
    model_id: String,
    actor_id: String,
    denied: bool,
    fence: Option<SessionFence>,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.set_instance_denial", move |connection| {
            validate_mutation_actor(connection, &actor_id, fence.as_ref())?;
            lock_policy_state(connection)?;
            if denied {
                connection.execute(
                    "INSERT INTO instance_model_denials(model_id, created_by) \
                     VALUES (?1, ?2) ON CONFLICT(model_id) DO NOTHING",
                    (&model_id, &actor_id),
                )?;
            } else {
                connection.execute(
                    "DELETE FROM instance_model_denials WHERE model_id = ?1",
                    [&model_id],
                )?;
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, ?2, 'model', ?3)",
                (
                    &actor_id,
                    if denied { "deny_model" } else { "allow_model" },
                    &model_id,
                ),
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn rebuild_snapshot(
    database: &Database,
    user_id: String,
) -> Result<Option<ModelPolicySnapshotData>, DatabaseError> {
    database
        .sql_transaction_by_name("model_policy.rebuild_snapshot", move |connection| {
            let (revision, default_member_profile_id, designated_prepaid_profile_id) = connection
                .query_row(
                "SELECT revision, default_member_profile_id, prepaid_profile_id \
                     FROM policy_state WHERE singleton = 1",
                sql::params![],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )?;
            let role = connection
                .query_row(
                    "SELECT role FROM users WHERE id = ?1 AND state = 'active'",
                    [&user_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let Some(role) = role else {
                return Ok(None);
            };
            let assigned_profile = connection
                .query_row(
                    "SELECT p.id, p.default_effect, p.preferred_model_id, p.max_concurrent, \
                            p.max_requests_per_minute, p.max_tokens_per_second \
                     FROM user_profile_assignments a \
                     JOIN policy_profiles p ON p.id = a.profile_id \
                     WHERE a.user_id = ?1",
                    [&user_id],
                    |row| {
                        Ok(StoredPolicyProfile {
                            id: row.get(0)?,
                            default_effect: row.get(1)?,
                            preferred_model_id: row.get(2)?,
                            rate_tier: tier_from_parts(row.get(3)?, row.get(4)?, row.get(5)?),
                        })
                    },
                )
                .optional()?;
            let plan_assignment: Option<(Option<String>, bool)> = connection
                .query_row(
                    "SELECT a.displaced_profile_id,
                            EXISTS(SELECT 1 FROM commercial_plans p
                                   WHERE p.id = a.plan_id
                                     AND p.policy_profile_id IS NOT NULL)
                     FROM user_plan_assignments a WHERE a.user_id = ?1",
                    [&user_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let (plan_displaced_profile_id, plan_has_policy_profile) = match plan_assignment {
                Some((displaced_profile_id, has_policy_profile)) => {
                    (Some(displaced_profile_id), has_policy_profile)
                }
                None => (None, false),
            };

            let mut profile_ids = BTreeSet::new();
            profile_ids.extend(default_member_profile_id.iter().cloned());
            profile_ids.extend(designated_prepaid_profile_id.iter().cloned());
            if let Some(Some(profile_id)) = &plan_displaced_profile_id {
                profile_ids.insert(profile_id.clone());
            }
            let mut profile_rate_tiers = BTreeMap::new();
            for profile_id in profile_ids {
                if let Some(rate_tier) = read_profile_rate_tier(connection, &profile_id)? {
                    profile_rate_tiers.insert(profile_id, rate_tier);
                }
            }

            let profile_rules = {
                let mut statement = connection.prepare(
                    "SELECT r.model_id, r.effect FROM profile_model_rules r \
                     JOIN user_profile_assignments a ON a.profile_id = r.profile_id \
                     WHERE a.user_id = ?1",
                )?;
                statement
                    .query_map([&user_id], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let user_overrides = {
                let mut statement = connection.prepare(
                    "SELECT model_id, effect FROM user_policy_overrides WHERE user_id = ?1",
                )?;
                statement
                    .query_map([&user_id], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let instance_denials = {
                let mut statement =
                    connection.prepare("SELECT model_id FROM instance_model_denials")?;
                statement
                    .query_map(sql::params![], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            Ok(Some(ModelPolicySnapshotData {
                revision,
                role,
                default_member_profile_id,
                designated_prepaid_profile_id,
                assigned_profile,
                plan_displaced_profile_id,
                plan_has_policy_profile,
                profile_rate_tiers,
                profile_rules,
                user_overrides,
                instance_denials,
            }))
        })
        .await
}
