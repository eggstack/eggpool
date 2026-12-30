//! Identity, credential, audit, and access-state persistence.
//!
//! Password hashing, token generation, constant-time digest comparison,
//! failure throttling, and error classification stay in `crate::identity`;
//! this module owns SQL and typed command outcomes.
use crate::db::sql;

use crate::db::sql::{Error as SqliteError, OptionalExtension, Type};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError, ReadKind};
use crate::identity::{
    AdminAuditEntry, AuthenticatedPrincipal, CredentialSummary, GATEWAY_AUDIT_SCHEMA_VERSION,
    GatewayAuditAdministration, GatewayAuditExport, GatewayAuditInference, ManagedTransition,
    SecurityEventAuditEntry, UserRequestSummary, UserSummary,
};
use crate::web_session::SessionFence;

#[derive(Debug)]
pub(crate) enum IdentityMutation<T> {
    Done(T),
    Forbidden,
    Missing,
    Conflict,
    LastAdmin,
    InvalidTransition,
}

fn lock_access_state(connection: &sql::Connection<'_>) -> Result<(), SqliteError> {
    let lock = connection.row_lock_clause();
    let query = format!("SELECT singleton FROM user_access_state WHERE singleton = 1{lock}");
    connection.query_row(&query, sql::params![], |_| Ok(()))?;
    Ok(())
}

fn lock_active_user(connection: &sql::Connection<'_>, user_id: &str) -> Result<bool, SqliteError> {
    let lock = connection.row_lock_clause();
    let query = format!("SELECT id FROM users WHERE id = ?1 AND state = 'active'{lock}");
    Ok(connection
        .query_row(&query, [user_id], |row| row.get::<_, String>(0))
        .optional()?
        .is_some())
}

fn lock_active_admin(connection: &sql::Connection<'_>, user_id: &str) -> Result<bool, SqliteError> {
    let lock = connection.row_lock_clause();
    let query =
        format!("SELECT id FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active'{lock}");
    Ok(connection
        .query_row(&query, [user_id], |row| row.get::<_, String>(0))
        .optional()?
        .is_some())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BootstrapAdminOutcome {
    Created,
    AlreadyInitialized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityOperation {
    RecentUserRequests,
    GatewayAuditExport,
    BootstrapAdmin,
    ListUsers,
    GetUserByName,
    CreateMember,
    SetUserEnabled,
    AdminResetPassword,
    ListUserCredentials,
    AdminUserCredentials,
    RevokeUserCredential,
    TransitionToManaged,
    AdminAudit,
    SecurityEventAudit,
    IssueApiTokenAs,
    RevokeUserApiTokens,
    AccessState,
    AccessStateAndPrincipal,
    EnableManaged,
    MarkFreshUninitialized,
    ResetPassword,
    IssueApiToken,
    RevokeApiTokens,
    ActiveUserExists,
    VerifyPassword,
    VerifyApiTokenPrincipal,
}

impl IdentityOperation {
    pub const ALL: &'static [Self] = &[
        Self::RecentUserRequests,
        Self::GatewayAuditExport,
        Self::BootstrapAdmin,
        Self::ListUsers,
        Self::GetUserByName,
        Self::CreateMember,
        Self::SetUserEnabled,
        Self::AdminResetPassword,
        Self::ListUserCredentials,
        Self::AdminUserCredentials,
        Self::RevokeUserCredential,
        Self::TransitionToManaged,
        Self::AdminAudit,
        Self::SecurityEventAudit,
        Self::IssueApiTokenAs,
        Self::RevokeUserApiTokens,
        Self::AccessState,
        Self::AccessStateAndPrincipal,
        Self::EnableManaged,
        Self::MarkFreshUninitialized,
        Self::ResetPassword,
        Self::IssueApiToken,
        Self::RevokeApiTokens,
        Self::ActiveUserExists,
        Self::VerifyPassword,
        Self::VerifyApiTokenPrincipal,
    ];
}

/// The declared atomic contract for every identity operation.
pub const fn identity_operation_spec(operation: IdentityOperation) -> OperationSpec {
    match operation {
        IdentityOperation::RecentUserRequests => OperationSpec {
            name: "identity.recent_user_requests",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::GatewayAuditExport => OperationSpec {
            name: "identity.gateway_audit_export",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::BootstrapAdmin => OperationSpec {
            name: "identity.bootstrap_admin",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users empty bootstrap check",
                    "user_access_state singleton lock",
                    "user_credentials.selector unique",
                ],
            },
        },
        IdentityOperation::ListUsers => OperationSpec {
            name: "identity.list_users",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::GetUserByName => OperationSpec {
            name: "identity.get_user_by_name",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::CreateMember => OperationSpec {
            name: "identity.create_member",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.normalized_username unique",
                    "user_access_state singleton transition",
                    "user_profile_assignments foreign key",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::SetUserEnabled => OperationSpec {
            name: "identity.set_user_enabled",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.id row lock",
                    "last active administrator count",
                    "user_credentials revocation same transaction",
                    "web_sessions revocation same transaction",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::AdminResetPassword => OperationSpec {
            name: "identity.admin_reset_password",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.id row lock",
                    "user_credentials revocation same transaction",
                    "web_sessions revocation same transaction",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::ListUserCredentials => OperationSpec {
            name: "identity.list_user_credentials",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::AdminUserCredentials => OperationSpec {
            name: "identity.admin_user_credentials",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::RevokeUserCredential => OperationSpec {
            name: "identity.revoke_user_credential",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "user_credentials.id row lock",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::TransitionToManaged => OperationSpec {
            name: "identity.transition_to_managed",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "user_access_state singleton row lock",
                    "users active administrator exists",
                ],
            },
        },
        IdentityOperation::AdminAudit => OperationSpec {
            name: "identity.admin_audit",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::SecurityEventAudit => OperationSpec {
            name: "identity.security_event_audit",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::IssueApiTokenAs => OperationSpec {
            name: "identity.issue_api_token_as",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.id row lock",
                    "user_credentials.selector unique",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::RevokeUserApiTokens => OperationSpec {
            name: "identity.revoke_user_api_tokens",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.id row lock",
                    "user_credentials revocation same transaction",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::AccessState => OperationSpec {
            name: "identity.access_state",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::AccessStateAndPrincipal => OperationSpec {
            name: "identity.access_state_and_principal",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "user_access_state singleton read",
                    "user_credentials.last_used_at conditional update",
                ],
            },
        },
        IdentityOperation::EnableManaged => OperationSpec {
            name: "identity.enable_managed",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "user_access_state singleton row lock",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::MarkFreshUninitialized => OperationSpec {
            name: "identity.mark_fresh_uninitialized",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &["user_access_state singleton conditional update"],
            },
        },
        IdentityOperation::ResetPassword => OperationSpec {
            name: "identity.reset_password",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.normalized_username row lock",
                    "user_credentials revocation same transaction",
                    "web_sessions revocation same transaction",
                ],
            },
        },
        IdentityOperation::IssueApiToken => OperationSpec {
            name: "identity.issue_api_token",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "users.id row lock",
                    "user_credentials.selector unique",
                    "user_admin_audit insert same transaction",
                ],
            },
        },
        IdentityOperation::RevokeApiTokens => OperationSpec {
            name: "identity.revoke_api_tokens",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["user_credentials conditional update same transaction"],
            },
        },
        IdentityOperation::ActiveUserExists => OperationSpec {
            name: "identity.active_user_exists",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::VerifyPassword => OperationSpec {
            name: "identity.verify_password",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        IdentityOperation::VerifyApiTokenPrincipal => OperationSpec {
            name: "identity.verify_api_token_principal",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "user_credentials.selector unique",
                    "user_credentials.last_used_at conditional update",
                ],
            },
        },
    }
}

pub(crate) async fn recent_user_requests(
    database: &Database,
    user_id: String,
    limit: i64,
    cursor: Option<(String, i64)>,
) -> Result<Vec<UserRequestSummary>, DatabaseError> {
    database
        .sql_call(move |connection| {
            let sql = if cursor.is_some() {
                r#"SELECT r.id, r.proxy_request_id, r.model_id, user_credentials.label,
                          r.status, r.status_code, r.error_class, r.started_at,
                          COALESCE(r.input_tokens, 0), COALESCE(r.output_tokens, 0),
                          COALESCE(r.cost_microdollars, 0), r.upstream_latency_ms,
                          r.first_byte_ms, r.streamed, r.retry_count, r.principal_kind
                   FROM requests AS r
                   LEFT JOIN user_credentials
                     ON user_credentials.id = r.credential_id
                    AND user_credentials.user_id = r.user_id
                   WHERE r.user_id = ?1 AND r.request_kind = 'logical'
                     AND (r.started_at < ?2 OR (r.started_at = ?3 AND r.id < ?4))
                   ORDER BY r.started_at DESC, r.id DESC LIMIT ?5"#
            } else {
                r#"SELECT r.id, r.proxy_request_id, r.model_id, user_credentials.label,
                          r.status, r.status_code, r.error_class, r.started_at,
                          COALESCE(r.input_tokens, 0), COALESCE(r.output_tokens, 0),
                          COALESCE(r.cost_microdollars, 0), r.upstream_latency_ms,
                          r.first_byte_ms, r.streamed, r.retry_count, r.principal_kind
                   FROM requests AS r
                   LEFT JOIN user_credentials
                     ON user_credentials.id = r.credential_id
                    AND user_credentials.user_id = r.user_id
                   WHERE r.user_id = ?1 AND r.request_kind = 'logical'
                   ORDER BY r.started_at DESC, r.id DESC LIMIT ?2"#
            };
            let mut statement = connection.prepare(sql)?;
            let map_row = |row: &sql::Row<'_>| -> sql::Result<UserRequestSummary> {
                Ok(UserRequestSummary {
                    id: row.get(0)?,
                    proxy_request_id: row.get(1)?,
                    model_id: row.get(2)?,
                    credential_label: row.get(3)?,
                    status: row.get(4)?,
                    status_code: row.get(5)?,
                    error_class: row.get(6)?,
                    started_at: row.get(7)?,
                    input_tokens: row.get(8)?,
                    output_tokens: row.get(9)?,
                    cost_microdollars: row.get(10)?,
                    upstream_latency_ms: row.get(11)?,
                    first_byte_ms: row.get(12)?,
                    streamed: row.get(13)?,
                    retry_count: row.get(14)?,
                    principal_kind: row.get(15)?,
                })
            };
            let rows = match cursor {
                Some((cursor_started_at, cursor_id)) => statement.query_map(
                    (
                        user_id,
                        cursor_started_at.as_str(),
                        cursor_started_at.as_str(),
                        cursor_id,
                        limit,
                    ),
                    map_row,
                )?,
                None => statement.query_map((user_id, limit), map_row)?,
            };
            rows.collect::<Result<Vec<_>, _>>()
        })
        .await
}

pub(crate) async fn gateway_audit_export(
    database: &Database,
    limit: u32,
    fetch: i64,
) -> Result<GatewayAuditExport, DatabaseError> {
    database
        .sql_call(move |connection| {
            let mut administration_statement = connection.prepare(
                "SELECT actor_id, action, target_kind, target_id, created_at FROM ( \
                   SELECT actor_id, action, target_kind, target_id, created_at, id AS row_id \
                   FROM user_admin_audit \
                   UNION ALL \
                   SELECT actor_id, action, 'budget_rule' AS target_kind, CAST(user_id AS TEXT), \
                          created_at, id AS row_id FROM user_budget_rule_audit \
                 ) ORDER BY created_at DESC, row_id DESC LIMIT ?1",
            )?;
            let administration_rows = administration_statement
                .query_map([fetch], |row| {
                    Ok(GatewayAuditAdministration {
                        schema_version: GATEWAY_AUDIT_SCHEMA_VERSION,
                        kind: "administration",
                        actor_id: row.get(0)?,
                        action: row.get(1)?,
                        target_kind: row.get(2)?,
                        target_id: row.get(3)?,
                        created_at: row.get(4)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut inference_statement = connection.prepare(
                "SELECT proxy_request_id, user_id, credential_id, model_id, \
                        COALESCE(protocol, 'openai'), status, \
                        COALESCE(input_tokens, 0), COALESCE(output_tokens, 0), \
                        COALESCE(CAST(ROUND(upstream_latency_ms) AS INTEGER), 0), \
                        error_class, started_at \
                 FROM requests WHERE request_kind = 'logical' \
                 ORDER BY started_at DESC, id DESC LIMIT ?1",
            )?;
            let inference_rows = inference_statement
                .query_map([fetch], |row| {
                    let reason_code: Option<String> = row.get(9)?;
                    Ok(GatewayAuditInference {
                        schema_version: GATEWAY_AUDIT_SCHEMA_VERSION,
                        kind: "inference",
                        proxy_request_id: row.get(0)?,
                        user_id: row.get(1)?,
                        credential_id: row.get(2)?,
                        model_id: row.get(3)?,
                        protocol: row.get(4)?,
                        status: row.get(5)?,
                        input_tokens: row.get(6)?,
                        output_tokens: row.get(7)?,
                        latency_ms: row.get(8)?,
                        reason_code: crate::identity::bounded_reason_code(reason_code),
                        started_at: row.get(10)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let administration_truncated = administration_rows.len() > limit as usize;
            let inference_truncated = inference_rows.len() > limit as usize;
            Ok(GatewayAuditExport {
                administration: administration_rows
                    .into_iter()
                    .take(limit as usize)
                    .collect(),
                inference: inference_rows.into_iter().take(limit as usize).collect(),
                truncated: administration_truncated || inference_truncated,
                limit,
            })
        })
        .await
}

pub(crate) async fn bootstrap_admin(
    database: &Database,
    id: String,
    credential_id: String,
    username: String,
    password_hash: String,
    selector: String,
    digest: String,
) -> Result<BootstrapAdminOutcome, DatabaseError> {
    let normalized = username.to_ascii_lowercase();
    let transaction_result = database.sql_transaction_by_name("identity.bootstrap_admin",move |connection| {
            lock_access_state(connection)?;
            let user_count: i64 = connection.query_row("SELECT COUNT(*) FROM users", sql::params![], |row| row.get(0))?;
            if user_count != 0 {
                return Err(SqliteError::QueryReturnedNoRows);
            }
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES (?1, ?2, ?3, 'admin', ?4)",
                (&id, &username, &normalized, &password_hash),
            )?;
            connection.execute(
                "INSERT INTO user_credentials(id, user_id, label, selector, digest, scopes) VALUES (?1, ?2, 'initial admin client', ?3, ?4, 'inference,discovery,integrations')",
                (&credential_id, &id, &selector, &digest),
            )?;
            connection.execute(
                "UPDATE user_access_state SET state = 'admin_initialized', updated_at = datetime('now') WHERE singleton = 1",
                sql::params![],
            )?;
            Ok(())
        })
        .await;
    if let Err(error) = transaction_result {
        let initialized = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users)",
                    sql::params![],
                    |row| row.get::<_, bool>(0),
                )
            })
            .await
            .unwrap_or(false);
        if initialized {
            return Ok(BootstrapAdminOutcome::AlreadyInitialized);
        }
        return Err(error);
    }
    Ok(BootstrapAdminOutcome::Created)
}

pub(crate) async fn list_users(database: &Database) -> Result<Vec<UserSummary>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT id, username, role, state, must_change_password FROM users \
                 ORDER BY LOWER(username), id LIMIT 500",
            )?;
            let rows = statement.query_map(sql::params![], |row| {
                Ok(UserSummary {
                    id: row.get(0)?,
                    username: row.get(1)?,
                    role: row.get(2)?,
                    state: row.get(3)?,
                    must_change_password: row.get::<_, i64>(4)? != 0,
                })
            })?;
            rows.collect()
        })
        .await
}

pub(crate) async fn get_user_by_name(
    database: &Database,
    username: String,
) -> Result<Option<UserSummary>, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT id, username, role, state, must_change_password FROM users \
                     WHERE normalized_username = ?1",
                    [username.to_ascii_lowercase()],
                    |row| {
                        Ok(UserSummary {
                            id: row.get(0)?,
                            username: row.get(1)?,
                            role: row.get(2)?,
                            state: row.get(3)?,
                            must_change_password: row.get::<_, i64>(4)? != 0,
                        })
                    },
                )
                .optional()
        })
        .await
}

// One atomic command carries the member row, actor, and fence together.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_member_with_fence(
    database: &Database,
    id: String,
    actor_id: String,
    username: String,
    normalized: String,
    password_hash: String,
    session_fence: Option<SessionFence>,
    profile_id: Option<String>,
    use_default_profile: bool,
) -> Result<IdentityMutation<UserSummary>, DatabaseError> {
    database.sql_transaction_by_name("identity.create_member",move |connection| {
            let actor_is_admin = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
            } else {
                lock_active_admin(connection, &actor_id)?
            };
            if !actor_is_admin {
                return Ok(IdentityMutation::Forbidden);
            }
            let taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1)",
                [&normalized],
                |row| row.get(0),
            )?;
            if taken {
                return Ok(IdentityMutation::Conflict);
            }
            let transition = transition_to_managed(connection)?;
            if transition == ManagedTransition::Invalid {
                return Ok(IdentityMutation::InvalidTransition);
            }
            if transition == ManagedTransition::Changed {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'enable_managed', 'instance', 'singleton')",
                    [&actor_id],
                )?;
            }
            let selected_profile_id = if profile_id.is_some() {
                profile_id.clone()
            } else if use_default_profile {
                connection.query_row(
                    "SELECT default_member_profile_id FROM policy_state WHERE singleton = 1",
                    sql::params![],
                    |row| row.get::<_, Option<String>>(0),
                )?
            } else {
                None
            };
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash, must_change_password) \
                 VALUES (?1, ?2, ?3, 'member', ?4, TRUE)",
                (&id, &username, &normalized, &password_hash),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'create_user', 'user', ?2)",
                (&actor_id, &id),
            )?;
            if let Some(profile_id) = selected_profile_id.as_ref() {
                connection.execute(
                    "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by) \
                     VALUES (?1, ?2, ?3)",
                    (&id, profile_id, &actor_id),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'assign_profile', 'user', ?2)",
                    (&actor_id, &id),
                )?;
            }
            Ok(IdentityMutation::Done(UserSummary {
                id: id.clone(),
                username: username.clone(),
                role: "member".to_owned(),
                state: "active".to_owned(),
                must_change_password: true,
            }))
        })
        .await
}

pub(crate) async fn set_user_enabled_with_fence(
    database: &Database,
    actor_id: String,
    target_id: String,
    enabled: bool,
    session_fence: Option<SessionFence>,
) -> Result<IdentityMutation<()>, DatabaseError> {
    database.sql_transaction_by_name("identity.set_user_enabled",move |connection| {
            let actor_is_admin = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
            } else {
                lock_active_admin(connection, &actor_id)?
            };
            if !actor_is_admin {
                return Ok(IdentityMutation::Forbidden);
            }
            let lock = connection.row_lock_clause();
            let target_query = format!("SELECT role, state FROM users WHERE id = ?1{lock}");
            let target: Option<(String, String)> = connection
                .query_row(
                    &target_query,
                    [&target_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((role, current_state)) = target else {
                return Ok(IdentityMutation::Missing);
            };
            let next_state = if enabled { "active" } else { "disabled" };
            if current_state == next_state {
                return Ok(IdentityMutation::Done(()));
            }
            if !enabled && role == "admin" {
                lock_access_state(connection)?;
                let active_admins: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM users WHERE role = 'admin' AND state = 'active'",
                    sql::params![],
                    |row| row.get(0),
                )?;
                if active_admins <= 1 {
                    return Ok(IdentityMutation::LastAdmin);
                }
            }
            connection.execute(
                "UPDATE users SET state = ?1, auth_epoch = auth_epoch + 1, updated_at = datetime('now') WHERE id = ?2",
                (next_state, &target_id),
            )?;
            if !enabled {
                connection.execute(
                    "UPDATE user_credentials SET revoked_at = datetime('now') WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&target_id],
                )?;
                connection.execute(
                    "UPDATE web_sessions SET revoked_at = datetime('now') WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&target_id],
                )?;
                crate::db::domains::personal_upstream::withdraw_user_bindings(connection, &target_id)?;
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, ?2, 'user', ?3)",
                (&actor_id, if enabled { "reactivate_user" } else { "disable_user" }, &target_id),
            )?;
            Ok(IdentityMutation::Done(()))
        })
        .await
}

pub(crate) async fn admin_reset_password_with_fence(
    database: &Database,
    actor_id: String,
    target_id: String,
    password_hash: String,
    session_fence: Option<SessionFence>,
) -> Result<IdentityMutation<()>, DatabaseError> {
    database.sql_transaction_by_name("identity.admin_reset_password",move |connection| {
            let actor_is_admin = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
            } else {
                lock_active_admin(connection, &actor_id)?
            };
            if !actor_is_admin {
                return Ok(IdentityMutation::Forbidden);
            }
            let changed = connection.execute(
                "UPDATE users SET password_hash = ?1, must_change_password = TRUE, auth_epoch = auth_epoch + 1, updated_at = datetime('now') WHERE id = ?2 AND state = 'active'",
                (&password_hash, &target_id),
            )?;
            if changed == 0 {
                return Ok(IdentityMutation::Missing);
            }
            connection.execute(
                "UPDATE user_credentials SET revoked_at = datetime('now') WHERE user_id = ?1 AND revoked_at IS NULL",
                [&target_id],
            )?;
            connection.execute(
                "UPDATE web_sessions SET revoked_at = datetime('now') WHERE user_id = ?1 AND revoked_at IS NULL",
                [&target_id],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, 'reset_password', 'user', ?2)",
                (&actor_id, &target_id),
            )?;
            Ok(IdentityMutation::Done(()))
        })
        .await
}

pub(crate) async fn list_user_credentials(
    database: &Database,
    user_id: String,
) -> Result<Vec<CredentialSummary>, DatabaseError> {
    database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT id, label, created_at, last_used_at, expires_at FROM user_credentials \
                 WHERE user_id = ?1 AND revoked_at IS NULL ORDER BY created_at DESC, id DESC LIMIT 100",
            )?;
            statement
                .query_map([user_id], |row| {
                    Ok(CredentialSummary {
                        id: row.get(0)?,
                        label: row.get(1)?,
                        created_at: row.get(2)?,
                        last_used_at: row.get(3)?,
                        expires_at: row.get(4)?,
                    })
                })?
                .collect()
        })
        .await
}

pub(crate) async fn admin_user_credentials(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, Vec<CredentialSummary>>, DatabaseError> {
    database
        .sql_snapshot_by_name("identity.admin_user_credentials", |connection| {
            let mut statement = connection.prepare(
                "SELECT user_id, id, label, created_at, last_used_at, expires_at
                 FROM (
                     SELECT user_id, id, label, created_at, last_used_at, expires_at,
                            ROW_NUMBER() OVER (
                                PARTITION BY user_id
                                ORDER BY created_at DESC, id DESC
                            ) AS credential_rank
                     FROM user_credentials
                     WHERE revoked_at IS NULL
                       AND user_id IN (
                           SELECT id FROM users ORDER BY LOWER(username), id LIMIT 500
                       )
                 ) AS ranked
                 WHERE credential_rank <= 100
                 ORDER BY user_id, created_at DESC, id DESC",
            )?;
            let rows = statement
                .query_map(sql::params![], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        CredentialSummary {
                            id: row.get(1)?,
                            label: row.get(2)?,
                            created_at: row.get(3)?,
                            last_used_at: row.get(4)?,
                            expires_at: row.get(5)?,
                        },
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut grouped: std::collections::BTreeMap<String, Vec<CredentialSummary>> =
                std::collections::BTreeMap::new();
            for (user_id, credential) in rows {
                grouped.entry(user_id).or_default().push(credential);
            }
            Ok(grouped)
        })
        .await
}

pub(crate) async fn revoke_user_credential_with_fence(
    database: &Database,
    actor_id: String,
    user_id: String,
    credential_id: String,
    session_fence: Option<SessionFence>,
) -> Result<IdentityMutation<()>, DatabaseError> {
    database
        .sql_transaction_by_name("identity.revoke_user_credential", move |connection| {
            let authorized = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, actor_id != user_id)?
                    && lock_active_user(connection, &user_id)?
            } else {
                (lock_active_admin(connection, &actor_id)? || actor_id == user_id)
                    && lock_active_user(connection, &user_id)?
            };
            if !authorized {
                return Ok(IdentityMutation::Forbidden);
            }
            let changed = connection.execute(
                "UPDATE user_credentials SET revoked_at = datetime('now') \
                 WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL",
                (&credential_id, &user_id),
            )?;
            if changed == 0 {
                return Ok(IdentityMutation::Missing);
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'revoke_token', 'credential', ?2)",
                (&actor_id, &credential_id),
            )?;
            Ok(IdentityMutation::Done(()))
        })
        .await
}

pub(crate) fn transition_to_managed(
    connection: &sql::Connection<'_>,
) -> Result<ManagedTransition, SqliteError> {
    let changed = connection.execute(
        "UPDATE user_access_state SET state = 'managed', updated_at = datetime('now') \
         WHERE singleton = 1 AND state = 'admin_initialized' \
         AND EXISTS (SELECT 1 FROM users WHERE role = 'admin' AND state = 'active')",
        sql::params![],
    )?;
    if changed == 1 {
        return Ok(ManagedTransition::Changed);
    }
    let state: String = connection.query_row(
        "SELECT state FROM user_access_state WHERE singleton = 1",
        sql::params![],
        |row| row.get(0),
    )?;
    Ok(if state == "managed" {
        ManagedTransition::AlreadyManaged
    } else {
        ManagedTransition::Invalid
    })
}

pub(crate) async fn admin_audit(
    database: &Database,
    limit: i64,
) -> Result<Vec<AdminAuditEntry>, DatabaseError> {
    database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT actor_id, action, target_kind, target_id, created_at FROM ( \
                   SELECT actor_id, action, target_kind, target_id, created_at, id AS row_id \
                   FROM user_admin_audit \
                   UNION ALL \
                   SELECT actor_id, action, 'budget_rule' AS target_kind, CAST(user_id AS TEXT), \
                          created_at, id AS row_id FROM user_budget_rule_audit \
                 ) ORDER BY created_at DESC, row_id DESC LIMIT ?1",
            )?;
            statement
                .query_map([limit], |row| {
                    Ok(AdminAuditEntry {
                        actor_id: row.get(0)?,
                        action: row.get(1)?,
                        target_kind: row.get(2)?,
                        target_id: row.get(3)?,
                        created_at: row.get(4)?,
                    })
                })?
                .collect()
        })
        .await
}

pub(crate) async fn security_event_audit(
    database: &Database,
    limit: i64,
) -> Result<Vec<SecurityEventAuditEntry>, DatabaseError> {
    use crate::security_events::{SecurityEventCode, SecurityEventOutcome, SecurityPrincipalKind};

    database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT strftime('%Y-%m-%d %H:%M:00', event.window_start, 'unixepoch'), \
                        event.event_code, event.outcome, event.principal_kind, \
                        event.event_count, users.username \
                 FROM security_events AS event \
                 LEFT JOIN users ON users.id = event.user_id \
                 ORDER BY event.window_start DESC, event.id DESC LIMIT ?1",
            )?;
            statement
                .query_map([limit], |row| {
                    let code_text: String = row.get(1)?;
                    let event_code = SecurityEventCode::parse(&code_text).ok_or_else(|| {
                        SqliteError::InvalidColumnType(1, "event_code".to_owned(), Type::Text)
                    })?;
                    let outcome_text: String = row.get(2)?;
                    let outcome = SecurityEventOutcome::parse(&outcome_text).ok_or_else(|| {
                        SqliteError::InvalidColumnType(2, "outcome".to_owned(), Type::Text)
                    })?;
                    let principal_text: String = row.get(3)?;
                    let principal_kind =
                        SecurityPrincipalKind::parse(&principal_text).ok_or_else(|| {
                            SqliteError::InvalidColumnType(
                                3,
                                "principal_kind".to_owned(),
                                Type::Text,
                            )
                        })?;
                    Ok(SecurityEventAuditEntry {
                        window_start: row.get(0)?,
                        event_code,
                        outcome,
                        principal_kind,
                        event_count: row.get(4)?,
                        username: row.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()
        })
        .await
}

// One atomic command carries the token row, actor, and fence together.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn issue_api_token_as(
    database: &Database,
    id: String,
    actor_id: String,
    user_id: String,
    label: String,
    selector: String,
    digest: String,
    session_fence: Option<SessionFence>,
) -> Result<IdentityMutation<()>, DatabaseError> {
    database
        .sql_transaction_by_name("identity.issue_api_token_as", move |connection| {
            let authorized = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, actor_id != user_id)?
                    && lock_active_user(connection, &user_id)?
            } else {
                (lock_active_admin(connection, &actor_id)? || actor_id == user_id)
                    && lock_active_user(connection, &user_id)?
            };
            if !authorized {
                return Ok(IdentityMutation::Forbidden);
            }
            connection.execute(
                "INSERT INTO user_credentials(id, user_id, label, selector, digest, scopes) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 'inference,discovery,integrations')",
                (&id, &user_id, &label, &selector, &digest),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'issue_token', 'credential', ?2)",
                (&actor_id, &id),
            )?;
            Ok(IdentityMutation::Done(()))
        })
        .await
}

pub(crate) async fn revoke_user_api_tokens_with_fence(
    database: &Database,
    actor_id: String,
    user_id: String,
    session_fence: Option<SessionFence>,
) -> Result<IdentityMutation<u64>, DatabaseError> {
    database
        .sql_transaction_by_name("identity.revoke_user_api_tokens", move |connection| {
            let authorized = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
                    && lock_active_user(connection, &user_id)?
            } else {
                lock_active_admin(connection, &actor_id)? && lock_active_user(connection, &user_id)?
            };
            if !authorized {
                return Ok(IdentityMutation::Forbidden);
            }
            let revoked = connection.execute(
                "UPDATE user_credentials SET revoked_at = datetime('now') \
                 WHERE user_id = ?1 AND revoked_at IS NULL",
                [&user_id],
            )? as u64;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'revoke_user_tokens', 'user', ?2)",
                (&actor_id, &user_id),
            )?;
            Ok(IdentityMutation::Done(revoked))
        })
        .await
}

pub(crate) async fn access_state(database: &Database) -> Result<String, DatabaseError> {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT state FROM user_access_state WHERE singleton = 1",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
}

pub(crate) fn access_state_and_principal_with(
    connection: &mut sql::Connection<'_>,
    token: Option<&str>,
    may_verify_credential: impl Fn(&str) -> bool,
) -> Result<(String, Option<AuthenticatedPrincipal>), SqliteError> {
    let candidate = token.and_then(crate::identity::personal_token_candidate);
    let access_state: String = connection.query_row(
        "SELECT state FROM user_access_state WHERE singleton = 1",
        sql::params![],
        |row| row.get(0),
    )?;
    let principal = match candidate {
        Some((selector, expected)) if may_verify_credential(&access_state) => {
            if crate::identity::failed_token_recently_seen(&expected) {
                None
            } else {
                verify_api_token_principal_with(connection, &selector, &expected)?
            }
        }
        _ => None,
    };
    Ok((access_state, principal))
}

pub(crate) async fn access_state_and_principal(
    database: &Database,
    token: Option<String>,
    may_verify_credential: impl Fn(&str) -> bool + Send + 'static,
) -> Result<(String, Option<AuthenticatedPrincipal>), DatabaseError> {
    database
        .sql_call_with_read_kind(ReadKind::Credential, move |connection| {
            access_state_and_principal_with(connection, token.as_deref(), may_verify_credential)
        })
        .await
}

pub(crate) async fn enable_managed(
    database: &Database,
    actor_id: String,
) -> Result<IdentityMutation<()>, DatabaseError> {
    database
        .sql_transaction_by_name("identity.enable_managed", move |connection| {
            let actor_is_admin = lock_active_admin(connection, &actor_id)?;
            if !actor_is_admin {
                return Ok(IdentityMutation::Forbidden);
            }
            let transition = transition_to_managed(connection)?;
            match transition {
                ManagedTransition::Changed => {
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                         VALUES (?1, 'enable_managed', 'instance', 'singleton')",
                        [&actor_id],
                    )?;
                    Ok(IdentityMutation::Done(()))
                }
                ManagedTransition::AlreadyManaged => Ok(IdentityMutation::Done(())),
                ManagedTransition::Invalid => Ok(IdentityMutation::InvalidTransition),
            }
        })
        .await
}

pub(crate) async fn mark_fresh_uninitialized(database: &Database) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("identity.mark_fresh_uninitialized",|connection| {
            connection.execute(
                "UPDATE user_access_state SET state = 'fresh_uninitialized', updated_at = datetime('now') WHERE singleton = 1 AND state = 'legacy_unmigrated' AND NOT EXISTS (SELECT 1 FROM users)",
                sql::params![],
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn reset_password_with_fence(
    database: &Database,
    normalized: String,
    password_hash: String,
    session_fence: Option<SessionFence>,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("identity.reset_password",move |connection| {
            let changed = if let Some(fence) = session_fence.as_ref() {
                if !fence.validates_current_session(connection, fence.user_id())? {
                    return Err(SqliteError::QueryReturnedNoRows);
                }
                connection.execute(
                    "UPDATE users SET password_hash = ?1, must_change_password = FALSE, auth_epoch = auth_epoch + 1, updated_at = datetime('now') WHERE id = ?2 AND normalized_username = ?3 AND state = 'active'",
                    (&password_hash, fence.user_id(), &normalized),
                )?
            } else {
                connection.execute(
                    "UPDATE users SET password_hash = ?1, must_change_password = FALSE, auth_epoch = auth_epoch + 1, updated_at = datetime('now') WHERE normalized_username = ?2 AND state = 'active'",
                    (&password_hash, &normalized),
                )?
            };
            if changed == 0 {
                return Err(SqliteError::QueryReturnedNoRows);
            }
            connection.execute(
                "UPDATE user_credentials SET revoked_at = datetime('now') WHERE user_id = (SELECT id FROM users WHERE normalized_username = ?1) AND revoked_at IS NULL",
                [&normalized],
            )?;
            connection.execute(
                "UPDATE web_sessions SET revoked_at = datetime('now') WHERE user_id = (SELECT id FROM users WHERE normalized_username = ?1) AND revoked_at IS NULL",
                [&normalized],
            )?;
            Ok(())
        })
        .await
}

pub(crate) async fn issue_api_token(
    database: &Database,
    id: String,
    normalized: String,
    label: String,
    selector: String,
    digest: String,
    scopes: String,
) -> Result<String, DatabaseError> {
    database.sql_transaction_by_name("identity.issue_api_token",move |connection| {
            let lock = connection.row_lock_clause();
            let query = format!(
                "SELECT id FROM users WHERE normalized_username = ?1 AND state = 'active'{lock}"
            );
            let user_id: Option<String> = connection
                .query_row(&query, [&normalized], |row| row.get(0))
                .optional()?;
            let Some(user_id) = user_id else {
                return Err(SqliteError::QueryReturnedNoRows);
            };
            connection.execute(
                "INSERT INTO user_credentials(id, user_id, label, selector, digest, scopes) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (&id, &user_id, &label, &selector, &digest, &scopes),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, 'issue_token', 'credential', ?2)",
                (&user_id, &id),
            )?;
            Ok(user_id)
        })
        .await
}

pub(crate) async fn revoke_api_tokens(
    database: &Database,
    normalized: String,
) -> Result<u64, DatabaseError> {
    database.sql_transaction_by_name("identity.revoke_api_tokens",move |connection| {
            let lock = connection.row_lock_clause();
            let query = format!("SELECT id FROM users WHERE normalized_username = ?1{lock}");
            let user_id: Option<String> = connection
                .query_row(&query, [&normalized], |row| row.get(0))
                .optional()?;
            let Some(user_id) = user_id else {
                return Err(SqliteError::QueryReturnedNoRows);
            };
            let changed = connection.execute(
                "UPDATE user_credentials SET revoked_at = datetime('now') WHERE user_id = ?1 AND revoked_at IS NULL",
                [&user_id],
            )?;
            Ok(changed as u64)
        })
        .await
}

pub(crate) async fn active_user_exists(
    database: &Database,
    normalized: String,
) -> Result<bool, DatabaseError> {
    database.sql_call(move |connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1 AND state = 'active')",
                [&normalized],
                |row| row.get(0),
            )
        })
        .await
}

pub(crate) async fn load_password_account(
    database: &Database,
    normalized: String,
) -> Result<Option<(String, UserSummary)>, DatabaseError> {
    database.sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT id, username, role, state, must_change_password, password_hash FROM users WHERE normalized_username = ?1",
                    [&normalized],
                    |row| {
                        let summary = UserSummary {
                            id: row.get(0)?,
                            username: row.get(1)?,
                            role: row.get(2)?,
                            state: row.get(3)?,
                            must_change_password: row.get::<_, i64>(4)? != 0,
                        };
                        Ok((row.get(5)?, summary))
                    },
                )
                .optional()
        })
        .await
}

pub(crate) async fn verify_personal_token(
    database: &Database,
    selector: String,
    expected_digest: String,
) -> Result<Option<AuthenticatedPrincipal>, DatabaseError> {
    database
        .sql_call(move |connection| {
            verify_api_token_principal_with(connection, &selector, &expected_digest)
        })
        .await
}

pub(crate) fn verify_api_token_principal_with(
    connection: &mut sql::Connection<'_>,
    selector: &str,
    expected_digest: &str,
) -> Result<Option<AuthenticatedPrincipal>, SqliteError> {
    let stored: Option<(String, String, String, String, i64)> = connection
        .query_row(
            "SELECT c.digest, c.id, c.user_id, c.scopes, u.auth_epoch FROM user_credentials c JOIN users u ON u.id = c.user_id WHERE c.selector = ?1 AND c.revoked_at IS NULL AND (c.expires_at IS NULL OR c.expires_at > datetime('now')) AND u.state = 'active'",
            [selector],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let Some((stored, credential_id, user_id, scopes, auth_epoch)) = stored else {
        crate::identity::remember_failed_token(expected_digest);
        return Ok(None);
    };
    if crate::identity::credential_digest_matches(&stored, expected_digest) {
        connection.execute(
            "UPDATE user_credentials SET last_used_at = datetime('now') WHERE selector = ?1 AND (last_used_at IS NULL OR last_used_at < datetime('now', '-15 minutes'))",
            [selector],
        )?;
        Ok(Some(crate::identity::agent_principal_from_stored(
            user_id,
            credential_id,
            &scopes,
            auth_epoch,
        )))
    } else {
        crate::identity::remember_failed_token(expected_digest);
        Ok(None)
    }
}
