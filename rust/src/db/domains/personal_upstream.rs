//! Secret-free persistence for personal-upstream grants and bindings.
//!
//! Config and environment file mutation remains in crate::personal_upstream;
//! this module owns the database statements, row mapping, and transactions.
use crate::db::sql;

use crate::db::sql::OptionalExtension;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalUpstreamOperation {
    InstanceGrant,
    EffectiveGrant,
    StoredUserGrant,
    AdminStoredUserGrants,
    SetInstanceGrant,
    SetUserGrant,
    AuthorizationFacts,
    ListBindings,
    AdminUserBindings,
    LoadSnapshot,
    NameIsBound,
    BindingIsActive,
    InsertBinding,
    WithdrawBinding,
    DeleteBinding,
    WithdrawUserBindings,
}

impl PersonalUpstreamOperation {
    pub const ALL: &'static [Self] = &[
        Self::InstanceGrant,
        Self::EffectiveGrant,
        Self::StoredUserGrant,
        Self::AdminStoredUserGrants,
        Self::SetInstanceGrant,
        Self::SetUserGrant,
        Self::AuthorizationFacts,
        Self::ListBindings,
        Self::AdminUserBindings,
        Self::LoadSnapshot,
        Self::NameIsBound,
        Self::BindingIsActive,
        Self::InsertBinding,
        Self::WithdrawBinding,
        Self::DeleteBinding,
        Self::WithdrawUserBindings,
    ];
}

/// Atomicity and PostgreSQL concurrency contract for personal-upstream persistence.
pub const fn personal_upstream_operation_spec(
    operation: PersonalUpstreamOperation,
) -> OperationSpec {
    use PersonalUpstreamOperation::*;
    match operation {
        InstanceGrant
        | EffectiveGrant
        | StoredUserGrant
        | AdminStoredUserGrants
        | AuthorizationFacts
        | ListBindings
        | AdminUserBindings
        | LoadSnapshot
        | NameIsBound
        | BindingIsActive => OperationSpec {
            name: match operation {
                InstanceGrant => "personal_upstream.instance_grant",
                EffectiveGrant => "personal_upstream.effective_grant",
                StoredUserGrant => "personal_upstream.stored_user_grant",
                AdminStoredUserGrants => "personal_upstream.admin_stored_user_grants",
                AuthorizationFacts => "personal_upstream.authorization_facts",
                ListBindings => "personal_upstream.list_bindings",
                AdminUserBindings => "personal_upstream.admin_user_bindings",
                LoadSnapshot => "personal_upstream.load_snapshot",
                NameIsBound => "personal_upstream.name_is_bound",
                BindingIsActive => "personal_upstream.binding_is_active",
                _ => "personal_upstream.read",
            },
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        SetInstanceGrant | SetUserGrant => OperationSpec {
            name: match operation {
                SetInstanceGrant => "personal_upstream.set_instance_grant",
                SetUserGrant => "personal_upstream.set_user_grant",
                _ => "personal_upstream.set_grant",
            },
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the active administrator actor row and, for user grants, the target user row while validating and writing",
                    "personal_upstream_grants PRIMARY KEY (scope, user_id) atomically arbitrates the ON CONFLICT upsert",
                    "grant upsert and user_admin_audit insert share one transaction",
                ],
            },
        },
        InsertBinding => OperationSpec {
            name: "personal_upstream.insert_binding",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "PostgreSQL SHARE ROW EXCLUSIVE lock serializes the global account_name check and insert",
                    "account_name is rechecked for any existing binding inside the write transaction",
                    "personal_upstream_bindings PRIMARY KEY (provider_id, account_name) enforces binding identity",
                    "binding insert and user_admin_audit insert share one transaction",
                ],
            },
        },
        WithdrawBinding => OperationSpec {
            name: "personal_upstream.withdraw_binding",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "withdrawal UPDATE is conditional on state = 'active' and targets the primary-key binding row",
                    "withdrawal audit insert remains in the same transaction, including when no active row changed",
                ],
            },
        },
        DeleteBinding => OperationSpec {
            name: "personal_upstream.delete_binding",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "delete targets personal_upstream_bindings PRIMARY KEY (provider_id, account_name)",
                ],
            },
        },
        WithdrawUserBindings => OperationSpec {
            name: "personal_upstream.withdraw_user_bindings",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "disable-user transaction conditionally updates only active bindings for the user",
                    "binding withdrawal commits or rolls back with the identity disable and audit",
                ],
            },
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantWriteOutcome {
    Saved,
    AdministratorRequired,
    UserNotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthorizationFacts {
    pub administrator: bool,
    pub actor_is_active_user: bool,
    pub target_exists: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalBindingRecord {
    pub provider_id: String,
    pub account_name: String,
    pub user_id: String,
    pub state: String,
}

pub async fn instance_grant(database: &Database) -> Result<String, DatabaseError> {
    database.sql_call(|connection| {
            connection.query_row(
                "SELECT effect FROM personal_upstream_grants WHERE scope = 'instance' AND user_id = ''",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
}

pub async fn effective_grant(
    database: &Database,
    user_id: String,
) -> Result<(Option<String>, String), DatabaseError> {
    database.sql_call(move |connection| {
            let user: Option<String> = connection
                .query_row(
                    "SELECT effect FROM personal_upstream_grants WHERE scope = 'user' AND user_id = ?1",
                    [&user_id],
                    |row| row.get(0),
                )
                .optional()?;
            let instance: String = connection.query_row(
                "SELECT effect FROM personal_upstream_grants WHERE scope = 'instance' AND user_id = ''",
                sql::params![],
                |row| row.get(0),
            )?;
            Ok((user, instance))
        })
        .await
}

pub async fn stored_user_grant(
    database: &Database,
    user_id: String,
) -> Result<Option<String>, DatabaseError> {
    database.sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT effect FROM personal_upstream_grants WHERE scope = 'user' AND user_id = ?1",
                    [&user_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
        })
        .await
}

pub async fn set_instance_grant(
    database: &Database,
    actor_id: String,
    effect: String,
) -> Result<GrantWriteOutcome, DatabaseError> {
    write_grant(
        database,
        actor_id,
        "instance",
        String::new(),
        effect,
        "instance".to_owned(),
    )
    .await
}

pub async fn set_user_grant(
    database: &Database,
    actor_id: String,
    user_id: String,
    effect: String,
) -> Result<GrantWriteOutcome, DatabaseError> {
    write_grant(database, actor_id, "user", user_id.clone(), effect, user_id).await
}

async fn write_grant(
    database: &Database,
    actor_id: String,
    scope: &'static str,
    user_id: String,
    effect: String,
    audit_target: String,
) -> Result<GrantWriteOutcome, DatabaseError> {
    let outcome = database.sql_transaction_by_name(if scope == "instance" { "personal_upstream.set_instance_grant" } else { "personal_upstream.set_user_grant" },move |connection| {
            if !actor_is_admin(connection, &actor_id, true)? {
                return Ok(GrantWriteOutcome::AdministratorRequired);
            }
            if scope == "user" && !user_exists(connection, &user_id, true)? {
                return Ok(GrantWriteOutcome::UserNotFound);
            }
            connection.execute(
                "INSERT INTO personal_upstream_grants(scope, user_id, effect, updated_by, updated_at)
                 VALUES (?1, ?2, ?3, ?4, datetime('now'))
                 ON CONFLICT(scope, user_id) DO UPDATE SET
                    effect = excluded.effect,
                    updated_by = excluded.updated_by,
                    updated_at = datetime('now')",
                (&scope, &user_id, &effect, &actor_id),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id)
                 VALUES (?1, 'upstream_grant', 'user', ?2)",
                (&actor_id, &audit_target),
            )?;
            Ok(GrantWriteOutcome::Saved)
        })
        .await?;
    Ok(outcome)
}

pub async fn authorization_facts(
    database: &Database,
    actor_id: String,
    user_id: String,
) -> Result<AuthorizationFacts, DatabaseError> {
    database.sql_call(move |connection| {
            Ok(AuthorizationFacts {
                administrator: actor_is_admin(connection, &actor_id, false)?,
                actor_is_active_user: connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND id = ?2 AND state = 'active')",
                    (&actor_id, &user_id),
                    |row| row.get(0),
                )?,
                target_exists: user_exists(connection, &user_id, false)?,
            })
        })
        .await
}

fn actor_is_admin(
    connection: &sql::Connection<'_>,
    actor_id: &str,
    for_update: bool,
) -> Result<bool, sql::Error> {
    let lock = if for_update {
        connection.row_lock_clause()
    } else {
        ""
    };
    let query =
        format!("SELECT id FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active'{lock}");
    let actor: Option<String> = connection
        .query_row(&query, [actor_id], |row| row.get(0))
        .optional()?;
    Ok(actor.is_some())
}

fn user_exists(
    connection: &sql::Connection<'_>,
    user_id: &str,
    for_update: bool,
) -> Result<bool, sql::Error> {
    let lock = if for_update {
        connection.row_lock_clause()
    } else {
        ""
    };
    let query = format!("SELECT id FROM users WHERE id = ?1{lock}");
    let user: Option<String> = connection
        .query_row(&query, [user_id], |row| row.get(0))
        .optional()?;
    Ok(user.is_some())
}

pub async fn list_bindings(
    database: &Database,
    user_id: Option<String>,
) -> Result<Vec<PersonalBindingRecord>, DatabaseError> {
    database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT provider_id, account_name, user_id, state
                 FROM personal_upstream_bindings
                 WHERE (CAST(?1 AS TEXT) IS NULL OR user_id = CAST(?1 AS TEXT))
                 ORDER BY provider_id, account_name",
            )?;
            let mapped = statement.query_map([&user_id], |row| {
                Ok(PersonalBindingRecord {
                    provider_id: row.get(0)?,
                    account_name: row.get(1)?,
                    user_id: row.get(2)?,
                    state: row.get(3)?,
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()
        })
        .await
}

pub async fn admin_stored_user_grants(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, String>, DatabaseError> {
    database
        .sql_snapshot_by_name("personal_upstream.admin_stored_user_grants", |connection| {
            let mut statement = connection.prepare(
                "SELECT user_id, effect FROM personal_upstream_grants
                 WHERE scope = 'user'
                   AND user_id IN (
                       SELECT id FROM users ORDER BY LOWER(username), id LIMIT 500
                   )
                 ORDER BY user_id",
            )?;
            statement
                .query_map(sql::params![], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<Result<std::collections::BTreeMap<_, _>, _>>()
        })
        .await
}

pub async fn admin_list_bindings(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, Vec<PersonalBindingRecord>>, DatabaseError> {
    database
        .sql_snapshot_by_name("personal_upstream.admin_user_bindings", |connection| {
            let mut statement = connection.prepare(
                "SELECT user_id, provider_id, account_name, state
                 FROM personal_upstream_bindings
                 WHERE user_id IN (
                     SELECT id FROM users ORDER BY LOWER(username), id LIMIT 500
                 )
                 ORDER BY user_id, provider_id, account_name",
            )?;
            let rows = statement
                .query_map(sql::params![], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        PersonalBindingRecord {
                            provider_id: row.get(1)?,
                            account_name: row.get(2)?,
                            user_id: row.get(0)?,
                            state: row.get(3)?,
                        },
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut grouped: std::collections::BTreeMap<String, Vec<PersonalBindingRecord>> =
                std::collections::BTreeMap::new();
            for (user_id, binding) in rows {
                grouped.entry(user_id).or_default().push(binding);
            }
            Ok(grouped)
        })
        .await
}

pub async fn load_snapshot(
    database: &Database,
) -> Result<Vec<PersonalBindingRecord>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT provider_id, account_name, user_id, state FROM personal_upstream_bindings",
            )?;
            let mapped = statement.query_map(sql::params![], |row| {
                Ok(PersonalBindingRecord {
                    provider_id: row.get(0)?,
                    account_name: row.get(1)?,
                    user_id: row.get(2)?,
                    state: row.get(3)?,
                })
            })?;
            mapped.collect::<Result<Vec<_>, _>>()
        })
        .await
}

pub async fn name_is_bound(
    database: &Database,
    provider_id: String,
    account_name: String,
) -> Result<bool, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM personal_upstream_bindings
                    WHERE account_name = ?1 OR (provider_id = ?2 AND account_name = ?1)
                 )",
                (&account_name, &provider_id),
                |row| row.get(0),
            )
        })
        .await
}

pub async fn binding_is_active(
    database: &Database,
    provider_id: String,
    account_name: String,
    user_id: String,
) -> Result<bool, DatabaseError> {
    database.sql_call(move |connection| {
            connection.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM personal_upstream_bindings
                    WHERE provider_id = ?1 AND account_name = ?2 AND user_id = ?3 AND state = 'active'
                 )",
                (&provider_id, &account_name, &user_id),
                |row| row.get(0),
            )
        })
        .await
}

pub async fn insert_binding(
    database: &Database,
    actor_id: String,
    user_id: String,
    provider_id: String,
    account_name: String,
    state: String,
    action: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("personal_upstream.insert_binding", move |connection| {
            // The global account-name invariant has no database unique key.
            // Serialize PostgreSQL writers even when no matching row exists,
            // then recheck inside this transaction before inserting.
            if !connection.row_lock_clause().is_empty() {
                connection.execute_batch(
                    "LOCK TABLE personal_upstream_bindings IN SHARE ROW EXCLUSIVE MODE",
                )?;
            }
            let name_is_bound: bool = connection.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM personal_upstream_bindings WHERE account_name = ?1
                 )",
                [&account_name],
                |row| row.get(0),
            )?;
            if name_is_bound {
                return Err(sql::Error::Constraint {
                    operation: "personal_upstream.insert_binding".to_owned(),
                    detail: "account name is already bound".to_owned(),
                    conflict: true,
                });
            }
            connection.execute(
                "INSERT INTO personal_upstream_bindings(
                    provider_id, account_name, user_id, state, actor_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5)",
                (&provider_id, &account_name, &user_id, &state, &actor_id),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id)
                 VALUES (?1, ?2, 'account', ?3)",
                (&actor_id, &action, &account_name),
            )?;
            Ok(())
        })
        .await
}

pub async fn withdraw_binding(
    database: &Database,
    actor_id: String,
    provider_id: String,
    account_name: String,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("personal_upstream.withdraw_binding", move |connection| {
            connection.execute(
                "UPDATE personal_upstream_bindings
                 SET state = 'withdrawn', actor_id = ?1, updated_at = datetime('now')
                 WHERE provider_id = ?2 AND account_name = ?3 AND state = 'active'",
                (&actor_id, &provider_id, &account_name),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id)
                 VALUES (?1, 'upstream_remove', 'account', ?2)",
                (&actor_id, &account_name),
            )?;
            Ok(())
        })
        .await
}

pub async fn delete_binding(
    database: &Database,
    provider_id: String,
    account_name: String,
) -> Result<(), DatabaseError> {
    database.sql_call(move |connection| {
            connection.execute(
                "DELETE FROM personal_upstream_bindings WHERE provider_id = ?1 AND account_name = ?2",
                (&provider_id, &account_name),
            )?;
            Ok(())
        })
        .await
}

pub(crate) fn withdraw_user_bindings(
    connection: &sql::Connection<'_>,
    user_id: &str,
) -> Result<(), sql::Error> {
    connection.execute(
        "UPDATE personal_upstream_bindings
         SET state = 'withdrawn', updated_at = datetime('now')
         WHERE user_id = ?1 AND state = 'active'",
        [user_id],
    )?;
    Ok(())
}
