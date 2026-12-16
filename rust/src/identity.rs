//! Local downstream-user identity and credential storage.
//!
//! Hashing is deliberately performed before entering SQLite's single gate.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::SaltString,
};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio_rusqlite::rusqlite::OptionalExtension;

use crate::db::Database;

const MAX_PASSWORD_BYTES: usize = 1024;
const MIN_PASSWORD_BYTES: usize = 12;
const HASH_CONCURRENCY: usize = 2;

/// Longest a caller waits for a hashing permit before the refusal is typed.
const HASH_PERMIT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

static HASH_SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();
static FAILED_TOKEN_DIGESTS: OnceLock<Mutex<VecDeque<(String, Instant)>>> = OnceLock::new();
static DUMMY_PASSWORD_HASH: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();
const DUMMY_PASSWORD: &str = "eggpool-invalid-login-dummy-password";
const FAILED_TOKEN_CAPACITY: usize = 256;
const FAILED_TOKEN_TTL: Duration = Duration::from_secs(1);

#[derive(Debug, Error)]
pub enum IdentityError {
    #[error("username must be 1 to 64 ASCII letters, digits, dots, underscores, or hyphens")]
    InvalidUsername,
    #[error("password must contain between 12 and 1024 bytes")]
    InvalidPassword,
    #[error("credential label must contain between 1 and 80 bytes")]
    InvalidCredentialLabel,
    #[error("audit export limit must be between 1 and 2000")]
    InvalidAuditLimit,
    #[error("an administrator is already initialized")]
    AdminAlreadyInitialized,
    #[error("identity access state cannot be moved to managed")]
    InvalidAccessTransition,
    #[error("user was not found")]
    UserNotFound,
    #[error("administrator privileges are required")]
    AdministratorRequired,
    #[error("the last active administrator cannot be disabled")]
    LastAdminProtected,
    #[error("username is already in use")]
    UsernameConflict,
    #[error("credential was not found")]
    CredentialNotFound,
    #[error("credential entropy unavailable")]
    Entropy,
    #[error("password hashing worker failed")]
    HashWorker,
    #[error("password hash is invalid")]
    InvalidHash,
    #[error(transparent)]
    Database(#[from] crate::db::DatabaseError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSummary {
    pub id: String,
    pub username: String,
    pub role: String,
    pub state: String,
    pub must_change_password: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialSummary {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAuditEntry {
    pub actor_id: String,
    pub action: String,
    pub target_kind: String,
    pub target_id: String,
    pub created_at: String,
}

pub(crate) struct SecurityEventAuditEntry {
    pub(crate) window_start: String,
    pub(crate) event_code: crate::security_events::SecurityEventCode,
    pub(crate) outcome: crate::security_events::SecurityEventOutcome,
    pub(crate) principal_kind: crate::security_events::SecurityPrincipalKind,
    pub(crate) event_count: i64,
    pub(crate) username: Option<String>,
}

impl std::fmt::Debug for SecurityEventAuditEntry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SecurityEventAuditEntry")
            .field("window_start", &self.window_start)
            .field("event_code", &self.event_code)
            .field("outcome", &self.outcome)
            .field("principal_kind", &self.principal_kind)
            .field("event_count", &self.event_count)
            .field("has_username", &self.username.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserRequestSummary {
    pub id: i64,
    pub proxy_request_id: Option<String>,
    pub model_id: String,
    pub credential_label: Option<String>,
    pub status: String,
    pub status_code: Option<i64>,
    pub error_class: Option<String>,
    pub started_at: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_microdollars: i64,
    pub upstream_latency_ms: Option<f64>,
    pub first_byte_ms: Option<i64>,
    pub streamed: bool,
    pub retry_count: i64,
    pub principal_kind: String,
}

/// Return one user's bounded logical request history, newest first.
///
/// The cursor is the last row's (started_at, id) pair from the preceding
/// page. Internal selector children are excluded from this projection.
pub async fn recent_user_requests(
    database: &Database,
    user_id: &str,
    limit: usize,
    cursor: Option<(String, i64)>,
) -> Result<Vec<UserRequestSummary>, IdentityError> {
    let user_id = user_id.to_owned();
    let limit = limit.clamp(1, 500) as i64;
    database
        .call(move |connection| {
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
            let map_row = |row: &tokio_rusqlite::rusqlite::Row<'_>|
                -> tokio_rusqlite::rusqlite::Result<UserRequestSummary> {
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
        .map_err(IdentityError::Database)
}

pub const GATEWAY_AUDIT_SCHEMA_VERSION: u32 = 1;
pub const GATEWAY_AUDIT_DEFAULT_LIMIT: u32 = 500;
pub const GATEWAY_AUDIT_MAX_LIMIT: u32 = 2000;
pub const GATEWAY_AUDIT_KEYS: &[&str] = &[
    "schema_version",
    "kind",
    "actor_id",
    "action",
    "target_kind",
    "target_id",
    "created_at",
    "proxy_request_id",
    "user_id",
    "credential_id",
    "model_id",
    "protocol",
    "status",
    "input_tokens",
    "output_tokens",
    "latency_ms",
    "reason_code",
    "started_at",
    "truncated",
    "limit",
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GatewayAuditAdministration {
    pub schema_version: u32,
    pub kind: &'static str,
    pub actor_id: String,
    pub action: String,
    pub target_kind: String,
    pub target_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GatewayAuditInference {
    pub schema_version: u32,
    pub kind: &'static str,
    pub proxy_request_id: Option<String>,
    pub user_id: Option<String>,
    pub credential_id: Option<String>,
    pub model_id: String,
    pub protocol: String,
    pub status: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub latency_ms: i64,
    pub reason_code: Option<String>,
    pub started_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GatewayAuditTrailer {
    pub schema_version: u32,
    pub kind: &'static str,
    pub truncated: bool,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayAuditExport {
    pub administration: Vec<GatewayAuditAdministration>,
    pub inference: Vec<GatewayAuditInference>,
    pub truncated: bool,
    pub limit: u32,
}

impl GatewayAuditExport {
    pub fn to_json_lines(&self) -> String {
        let mut lines = Vec::with_capacity(self.administration.len() + self.inference.len() + 1);
        for row in &self.administration {
            lines.push(serde_json::to_string(row).unwrap_or_else(|_| "{}".to_owned()));
        }
        for row in &self.inference {
            lines.push(serde_json::to_string(row).unwrap_or_else(|_| "{}".to_owned()));
        }
        lines.push(
            serde_json::to_string(&GatewayAuditTrailer {
                schema_version: GATEWAY_AUDIT_SCHEMA_VERSION,
                kind: "export",
                truncated: self.truncated,
                limit: self.limit,
            })
            .unwrap_or_else(|_| "{}".to_owned()),
        );
        lines.push(String::new());
        lines.join("\n")
    }
}

pub fn normalize_audit_limit(limit: u32) -> Result<u32, &'static str> {
    if (1..=GATEWAY_AUDIT_MAX_LIMIT).contains(&limit) {
        Ok(limit)
    } else {
        Err("audit export limit must be between 1 and 2000")
    }
}

fn bounded_reason_code(value: Option<String>) -> Option<String> {
    let value = value?;
    if (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        Some(value)
    } else {
        None
    }
}

/// Content-free administrator projection of administration audit rows and
/// logical inference attribution. Each section is capped independently.
pub async fn gateway_audit_export(
    database: &Database,
    limit: u32,
) -> Result<GatewayAuditExport, IdentityError> {
    let limit = normalize_audit_limit(limit).map_err(|_| IdentityError::InvalidAuditLimit)?;
    let fetch = i64::from(limit) + 1;
    database
        .call(move |connection| {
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
                        reason_code: bounded_reason_code(reason_code),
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
        .map_err(IdentityError::Database)
}

#[derive(Clone, PartialEq, Eq)]
pub struct IssuedCredential {
    pub user_id: String,
    pub token: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum PrincipalKind {
    AgentToken,
    BrowserSession,
    LegacySharedKey,
}

impl PrincipalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentToken => "agent_token",
            Self::BrowserSession => "browser_session",
            Self::LegacySharedKey => "legacy_shared_key",
        }
    }
}

/// The fixed endpoint families enforced for agent-token credentials:
/// `inference` covers the five inference paths plus `/api/user-budget`,
/// `discovery` covers `/v1/models`, and `integrations` covers the versioned
/// integration profile. Browser sessions and legacy shared keys are outside
/// this scope gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredAgentScope {
    Inference,
    Discovery,
    Integrations,
}

impl RequiredAgentScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inference => "inference",
            Self::Discovery => "discovery",
            Self::Integrations => "integrations",
        }
    }
}

pub fn required_agent_scope(path: &str) -> Option<RequiredAgentScope> {
    match path {
        "/v1/chat/completions"
        | "/v1/messages"
        | "/v1/responses"
        | "/v1/responses/compact"
        | "/v1/embeddings"
        | "/api/user-budget" => Some(RequiredAgentScope::Inference),
        "/v1/models" => Some(RequiredAgentScope::Discovery),
        "/api/integrations/v1/profile" => Some(RequiredAgentScope::Integrations),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedPrincipal {
    pub user_id: Option<String>,
    pub credential_id: Option<String>,
    pub role: Option<String>,
    pub scopes: Vec<String>,
    pub auth_epoch: Option<i64>,
    pub kind: PrincipalKind,
}

impl AuthenticatedPrincipal {
    pub fn has_scope(&self, required: RequiredAgentScope) -> bool {
        self.scopes.iter().any(|scope| scope == required.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum AttributedRequestKind {
    Logical,
    InternalSelector,
}

impl AttributedRequestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Logical => "logical",
            Self::InternalSelector => "internal_selector",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestAttribution {
    pub user_id: Option<String>,
    pub credential_id: Option<String>,
    pub auth_epoch: Option<i64>,
    pub principal_kind: PrincipalKind,
    pub request_kind: AttributedRequestKind,
    pub parent_proxy_request_id: Option<String>,
}

impl RequestAttribution {
    pub fn selector_child(&self, parent_proxy_request_id: &str) -> Self {
        Self {
            request_kind: AttributedRequestKind::InternalSelector,
            parent_proxy_request_id: Some(parent_proxy_request_id.to_owned()),
            ..self.clone()
        }
    }
}

impl AuthenticatedPrincipal {
    pub fn legacy_shared_key() -> Self {
        Self {
            user_id: None,
            credential_id: None,
            role: None,
            scopes: vec!["inference".to_owned()],
            auth_epoch: None,
            kind: PrincipalKind::LegacySharedKey,
        }
    }

    pub fn is_user_principal(&self) -> bool {
        self.user_id.is_some()
    }

    pub fn request_attribution(&self) -> RequestAttribution {
        RequestAttribution {
            user_id: self.user_id.clone(),
            credential_id: self.credential_id.clone(),
            auth_epoch: self.auth_epoch,
            principal_kind: self.kind,
            request_kind: AttributedRequestKind::Logical,
            parent_proxy_request_id: None,
        }
    }

    pub fn selector_attribution(&self, parent_proxy_request_id: &str) -> RequestAttribution {
        RequestAttribution {
            request_kind: AttributedRequestKind::InternalSelector,
            parent_proxy_request_id: Some(parent_proxy_request_id.to_owned()),
            ..self.request_attribution()
        }
    }
}

/// Create the sole initial administrator and an inference-only personal key
/// in one transaction. The password hash is computed before acquiring SQLite.
pub async fn bootstrap_admin(
    database: &Database,
    username: &str,
    password: &str,
) -> Result<(UserSummary, IssuedCredential), IdentityError> {
    let username = validate_username(username)?;
    let password_hash = hash_password(password).await?;
    let id = random_hex(16)?;
    let credential_id = random_hex(16)?;
    let selector = random_hex(8)?;
    let secret = random_hex(32)?;
    let token = format!("epk1_{selector}_{secret}");
    let digest = digest(&token);
    let username_for_db = username.clone();
    let id_for_db = id.clone();
    let selector_for_db = selector.clone();
    let password_hash_for_db = password_hash.clone();

    let transaction_result = database
        .with_transaction(move |connection| {
            let user_count: i64 = connection.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?;
            if user_count != 0 {
                return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES (?1, ?2, ?3, 'admin', ?4)",
                (&id_for_db, &username_for_db, username_for_db.to_ascii_lowercase(), &password_hash_for_db),
            )?;
            connection.execute(
                "INSERT INTO user_credentials(id, user_id, label, selector, digest, scopes) VALUES (?1, ?2, 'initial admin client', ?3, ?4, 'inference,discovery,integrations')",
                (&credential_id, &id_for_db, &selector_for_db, &digest),
            )?;
            connection.execute(
                "UPDATE user_access_state SET state = 'admin_initialized', updated_at = CURRENT_TIMESTAMP WHERE singleton = 1",
                [],
            )?;
            Ok(())
        })
        .await;
    if let Err(error) = transaction_result {
        let initialized = database
            .call(|connection| {
                connection.query_row("SELECT EXISTS(SELECT 1 FROM users)", [], |row| {
                    row.get::<_, bool>(0)
                })
            })
            .await
            .unwrap_or(false);
        if initialized {
            return Err(IdentityError::AdminAlreadyInitialized);
        }
        return Err(IdentityError::Database(error));
    }

    Ok((
        UserSummary {
            id: id.clone(),
            username,
            role: "admin".to_owned(),
            state: "active".to_owned(),
            must_change_password: false,
        },
        IssuedCredential { user_id: id, token },
    ))
}

pub async fn list_users(database: &Database) -> Result<Vec<UserSummary>, IdentityError> {
    database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT id, username, role, state, must_change_password FROM users \
                 ORDER BY username COLLATE NOCASE, id LIMIT 500",
            )?;
            let rows = statement.query_map([], |row| {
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
        .map_err(IdentityError::Database)
}

pub async fn get_user_by_name(
    database: &Database,
    username: &str,
) -> Result<Option<UserSummary>, IdentityError> {
    let username = username.to_owned();
    database
        .call(move |connection| {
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
        .map_err(IdentityError::Database)
}

/// Create a member with a one-time temporary password. The forced password
/// change, managed-mode transition, and administrator audit row commit with
/// the new user.
pub async fn create_member(
    database: &Database,
    actor_id: &str,
    username: &str,
    temporary_password: &str,
) -> Result<UserSummary, IdentityError> {
    create_member_with_fence(
        database,
        actor_id,
        username,
        temporary_password,
        None,
        None,
        true,
    )
    .await
}

pub async fn create_member_with_profile(
    database: &Database,
    actor_id: &str,
    username: &str,
    temporary_password: &str,
    profile_id: Option<&str>,
) -> Result<UserSummary, IdentityError> {
    create_member_with_fence(
        database,
        actor_id,
        username,
        temporary_password,
        None,
        profile_id,
        true,
    )
    .await
}

pub async fn create_member_without_profile(
    database: &Database,
    actor_id: &str,
    username: &str,
    temporary_password: &str,
) -> Result<UserSummary, IdentityError> {
    create_member_with_fence(
        database,
        actor_id,
        username,
        temporary_password,
        None,
        None,
        false,
    )
    .await
}

pub async fn create_member_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    username: &str,
    temporary_password: &str,
) -> Result<UserSummary, IdentityError> {
    create_member_with_fence(
        database,
        &principal.user_id,
        username,
        temporary_password,
        Some(crate::web_session::SessionFence::from_principal(principal)),
        None,
        true,
    )
    .await
}

pub async fn create_member_without_profile_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    username: &str,
    temporary_password: &str,
) -> Result<UserSummary, IdentityError> {
    create_member_with_fence(
        database,
        &principal.user_id,
        username,
        temporary_password,
        Some(crate::web_session::SessionFence::from_principal(principal)),
        None,
        false,
    )
    .await
}

pub async fn create_member_with_profile_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    username: &str,
    temporary_password: &str,
    profile_id: &str,
) -> Result<UserSummary, IdentityError> {
    create_member_with_fence(
        database,
        &principal.user_id,
        username,
        temporary_password,
        Some(crate::web_session::SessionFence::from_principal(principal)),
        Some(profile_id),
        true,
    )
    .await
}

async fn create_member_with_fence(
    database: &Database,
    actor_id: &str,
    username: &str,
    temporary_password: &str,
    session_fence: Option<crate::web_session::SessionFence>,
    profile_id: Option<&str>,
    use_default_profile: bool,
) -> Result<UserSummary, IdentityError> {
    let username = validate_username(username)?;
    let password_hash = hash_password(temporary_password).await?;
    let id = random_hex(16)?;
    let actor_id = actor_id.to_owned();
    let normalized = username.to_ascii_lowercase();
    let session_fence = session_fence.clone();
    let profile_id = profile_id.map(str::to_owned);
    let outcome = database
        .with_transaction(move |connection| {
            let actor_is_admin = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
            } else {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
                    [&actor_id],
                    |row| row.get(0),
                )?
            };
            if !actor_is_admin {
                return Ok(AdminMutation::Forbidden);
            }
            let taken: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1)",
                [&normalized],
                |row| row.get(0),
            )?;
            if taken {
                return Ok(AdminMutation::Conflict);
            }
            let transition = transition_to_managed(connection)?;
            if transition == ManagedTransition::Invalid {
                return Ok(AdminMutation::InvalidTransition);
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
                    [],
                    |row| row.get::<_, Option<String>>(0),
                )?
            } else {
                None
            };
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash, must_change_password) \
                 VALUES (?1, ?2, ?3, 'member', ?4, 1)",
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
            Ok(AdminMutation::User(UserSummary {
                id,
                username,
                role: "member".to_owned(),
                state: "active".to_owned(),
                must_change_password: true,
            }))
        })
        .await?;
    match outcome {
        AdminMutation::User(user) => Ok(user),
        AdminMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        AdminMutation::Conflict => Err(IdentityError::UsernameConflict),
        AdminMutation::InvalidTransition => Err(IdentityError::InvalidAccessTransition),
        _ => Err(IdentityError::UserNotFound),
    }
}

/// Disable or reactivate a downstream account. Disabling revokes sessions and
/// credentials and advances auth_epoch in the same transaction.
pub async fn set_user_enabled(
    database: &Database,
    actor_id: &str,
    target_id: &str,
    enabled: bool,
) -> Result<(), IdentityError> {
    set_user_enabled_with_fence(database, actor_id, target_id, enabled, None).await
}

pub async fn set_user_enabled_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    target_id: &str,
    enabled: bool,
) -> Result<(), IdentityError> {
    set_user_enabled_with_fence(
        database,
        &principal.user_id,
        target_id,
        enabled,
        Some(crate::web_session::SessionFence::from_principal(principal)),
    )
    .await
}

async fn set_user_enabled_with_fence(
    database: &Database,
    actor_id: &str,
    target_id: &str,
    enabled: bool,
    session_fence: Option<crate::web_session::SessionFence>,
) -> Result<(), IdentityError> {
    let actor_id = actor_id.to_owned();
    let target_id = target_id.to_owned();
    let session_fence = session_fence.clone();
    let outcome = database
        .with_transaction(move |connection| {
            let actor_is_admin = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
            } else {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
                    [&actor_id],
                    |row| row.get(0),
                )?
            };
            if !actor_is_admin {
                return Ok(AdminMutation::Forbidden);
            }
            let target: Option<(String, String)> = connection
                .query_row(
                    "SELECT role, state FROM users WHERE id = ?1",
                    [&target_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((role, current_state)) = target else {
                return Ok(AdminMutation::Missing);
            };
            let next_state = if enabled { "active" } else { "disabled" };
            if current_state == next_state {
                return Ok(AdminMutation::Done);
            }
            if !enabled && role == "admin" {
                let active_admins: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM users WHERE role = 'admin' AND state = 'active'",
                    [],
                    |row| row.get(0),
                )?;
                if active_admins <= 1 {
                    return Ok(AdminMutation::LastAdmin);
                }
            }
            connection.execute(
                "UPDATE users SET state = ?1, auth_epoch = auth_epoch + 1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                (next_state, &target_id),
            )?;
            if !enabled {
                connection.execute(
                    "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&target_id],
                )?;
                connection.execute(
                    "UPDATE web_sessions SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = ?1 AND revoked_at IS NULL",
                    [&target_id],
                )?;
                crate::personal_upstream::withdraw_user_bindings(connection, &target_id)?;
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, ?2, 'user', ?3)",
                (&actor_id, if enabled { "reactivate_user" } else { "disable_user" }, &target_id),
            )?;
            Ok(AdminMutation::Done)
        })
        .await?;
    match outcome {
        AdminMutation::Done | AdminMutation::User(_) => Ok(()),
        AdminMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        AdminMutation::LastAdmin => Err(IdentityError::LastAdminProtected),
        AdminMutation::Missing => Err(IdentityError::UserNotFound),
        _ => Err(IdentityError::UsernameConflict),
    }
}

/// Set a temporary password for an active user and revoke all existing
/// sessions/credentials so the next browser login must change it.
pub async fn admin_reset_password(
    database: &Database,
    actor_id: &str,
    target_id: &str,
    temporary_password: &str,
) -> Result<(), IdentityError> {
    admin_reset_password_with_fence(database, actor_id, target_id, temporary_password, None).await
}

pub async fn admin_reset_password_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    target_id: &str,
    temporary_password: &str,
) -> Result<(), IdentityError> {
    admin_reset_password_with_fence(
        database,
        &principal.user_id,
        target_id,
        temporary_password,
        Some(crate::web_session::SessionFence::from_principal(principal)),
    )
    .await
}

async fn admin_reset_password_with_fence(
    database: &Database,
    actor_id: &str,
    target_id: &str,
    temporary_password: &str,
    session_fence: Option<crate::web_session::SessionFence>,
) -> Result<(), IdentityError> {
    let password_hash = hash_password(temporary_password).await?;
    let actor_id = actor_id.to_owned();
    let target_id = target_id.to_owned();
    let session_fence = session_fence.clone();
    let outcome = database
        .with_transaction(move |connection| {
            let actor_is_admin = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
            } else {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
                    [&actor_id],
                    |row| row.get(0),
                )?
            };
            if !actor_is_admin {
                return Ok(AdminMutation::Forbidden);
            }
            let changed = connection.execute(
                "UPDATE users SET password_hash = ?1, must_change_password = 1, auth_epoch = auth_epoch + 1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2 AND state = 'active'",
                (&password_hash, &target_id),
            )?;
            if changed == 0 {
                return Ok(AdminMutation::Missing);
            }
            connection.execute(
                "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = ?1 AND revoked_at IS NULL",
                [&target_id],
            )?;
            connection.execute(
                "UPDATE web_sessions SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = ?1 AND revoked_at IS NULL",
                [&target_id],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, 'reset_password', 'user', ?2)",
                (&actor_id, &target_id),
            )?;
            Ok(AdminMutation::Done)
        })
        .await?;
    match outcome {
        AdminMutation::Done | AdminMutation::User(_) => Ok(()),
        AdminMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        AdminMutation::Missing => Err(IdentityError::UserNotFound),
        _ => Err(IdentityError::UserNotFound),
    }
}

pub async fn list_user_credentials(
    database: &Database,
    user_id: &str,
) -> Result<Vec<CredentialSummary>, IdentityError> {
    let user_id = user_id.to_owned();
    database
        .call(move |connection| {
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
        .map_err(IdentityError::Database)
}

pub async fn revoke_user_credential(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    credential_id: &str,
) -> Result<(), IdentityError> {
    revoke_user_credential_with_fence(database, actor_id, user_id, credential_id, None).await
}

pub async fn revoke_user_credential_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    user_id: &str,
    credential_id: &str,
) -> Result<(), IdentityError> {
    revoke_user_credential_with_fence(
        database,
        &principal.user_id,
        user_id,
        credential_id,
        Some(crate::web_session::SessionFence::from_principal(principal)),
    )
    .await
}

async fn revoke_user_credential_with_fence(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    credential_id: &str,
    session_fence: Option<crate::web_session::SessionFence>,
) -> Result<(), IdentityError> {
    let actor_id = actor_id.to_owned();
    let user_id = user_id.to_owned();
    let credential_id = credential_id.to_owned();
    let session_fence = session_fence.clone();
    let outcome = database
        .with_transaction(move |connection| {
            let authorized = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, actor_id != user_id)?
                    && connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND state = 'active')",
                        [&user_id],
                        |row| row.get(0),
                    )?
            } else {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users actor JOIN users target \
                     ON actor.id = ?1 AND actor.state = 'active' AND target.id = ?2 AND target.state = 'active' \
                     WHERE actor.role = 'admin' OR actor.id = target.id)",
                    (&actor_id, &user_id),
                    |row| row.get(0),
                )?
            };
            if !authorized {
                return Ok(AdminMutation::Forbidden);
            }
            let changed = connection.execute(
                "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP \
                 WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL",
                (&credential_id, &user_id),
            )?;
            if changed == 0 {
                return Ok(AdminMutation::Missing);
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'revoke_token', 'credential', ?2)",
                (&actor_id, &credential_id),
            )?;
            Ok(AdminMutation::Done)
        })
        .await?;
    match outcome {
        AdminMutation::Done | AdminMutation::User(_) => Ok(()),
        AdminMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        AdminMutation::Missing => Err(IdentityError::CredentialNotFound),
        _ => Err(IdentityError::CredentialNotFound),
    }
}

#[derive(Debug)]
enum AdminMutation {
    Done,
    User(UserSummary),
    TokenCount(u64),
    Forbidden,
    LastAdmin,
    Missing,
    Conflict,
    InvalidTransition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManagedTransition {
    Changed,
    AlreadyManaged,
    Invalid,
}

pub(crate) fn transition_to_managed(
    connection: &tokio_rusqlite::rusqlite::Connection,
) -> Result<ManagedTransition, tokio_rusqlite::rusqlite::Error> {
    let changed = connection.execute(
        "UPDATE user_access_state SET state = 'managed', updated_at = CURRENT_TIMESTAMP \
         WHERE singleton = 1 AND state = 'admin_initialized' \
         AND EXISTS (SELECT 1 FROM users WHERE role = 'admin' AND state = 'active')",
        [],
    )?;
    if changed == 1 {
        return Ok(ManagedTransition::Changed);
    }
    let state: String = connection.query_row(
        "SELECT state FROM user_access_state WHERE singleton = 1",
        [],
        |row| row.get(0),
    )?;
    Ok(if state == "managed" {
        ManagedTransition::AlreadyManaged
    } else {
        ManagedTransition::Invalid
    })
}

pub async fn admin_audit(
    database: &Database,
    limit: usize,
) -> Result<Vec<AdminAuditEntry>, IdentityError> {
    let limit = limit.clamp(1, 500) as i64;
    database
        .call(move |connection| {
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
        .map_err(IdentityError::Database)
}

/// Return a newest-first, bounded projection for the administrator security
/// events section. Usernames are resolved for display only and never stored in
/// security-event rows.
pub(crate) async fn security_event_audit(
    database: &Database,
    limit: usize,
) -> Result<Vec<SecurityEventAuditEntry>, IdentityError> {
    use crate::security_events::{SecurityEventCode, SecurityEventOutcome, SecurityPrincipalKind};
    use tokio_rusqlite::rusqlite::types::Type;

    let limit = limit.clamp(1, 500) as i64;
    database
        .call(move |connection| {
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
                        tokio_rusqlite::rusqlite::Error::InvalidColumnType(
                            1,
                            "event_code".to_owned(),
                            Type::Text,
                        )
                    })?;
                    let outcome_text: String = row.get(2)?;
                    let outcome = SecurityEventOutcome::parse(&outcome_text).ok_or_else(|| {
                        tokio_rusqlite::rusqlite::Error::InvalidColumnType(
                            2,
                            "outcome".to_owned(),
                            Type::Text,
                        )
                    })?;
                    let principal_text: String = row.get(3)?;
                    let principal_kind =
                        SecurityPrincipalKind::parse(&principal_text).ok_or_else(|| {
                            tokio_rusqlite::rusqlite::Error::InvalidColumnType(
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
        .map_err(IdentityError::Database)
}

async fn issue_api_token_as(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    label: &str,
    session_fence: Option<crate::web_session::SessionFence>,
) -> Result<IssuedCredential, IdentityError> {
    let label = label.trim().to_owned();
    if label.is_empty() || label.len() > 80 {
        return Err(IdentityError::InvalidCredentialLabel);
    }
    let id = random_hex(16)?;
    let selector = random_hex(8)?;
    let secret = random_hex(32)?;
    let token = format!("epk1_{selector}_{secret}");
    let digest = digest(&token);
    let actor_id = actor_id.to_owned();
    let user_id = user_id.to_owned();
    let returned_user_id = user_id.clone();
    let session_fence = session_fence.clone();
    let outcome = database
        .with_transaction(move |connection| {
            let authorized = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, actor_id != user_id)?
                    && connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND state = 'active')",
                        [&user_id],
                        |row| row.get(0),
                    )?
            } else {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users actor JOIN users target \
                     ON actor.id = ?1 AND actor.state = 'active' AND target.id = ?2 AND target.state = 'active' \
                     WHERE actor.role = 'admin' OR actor.id = target.id)",
                    (&actor_id, &user_id),
                    |row| row.get(0),
                )?
            };
            if !authorized {
                return Ok(AdminMutation::Forbidden);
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
            Ok(AdminMutation::Done)
        })
        .await?;
    match outcome {
        AdminMutation::Done => Ok(IssuedCredential {
            user_id: returned_user_id,
            token,
        }),
        _ => Err(IdentityError::AdministratorRequired),
    }
}

pub async fn issue_personal_api_token(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    label: &str,
) -> Result<IssuedCredential, IdentityError> {
    issue_api_token_as(database, actor_id, user_id, label, None).await
}

pub async fn issue_personal_api_token_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    user_id: &str,
    label: &str,
) -> Result<IssuedCredential, IdentityError> {
    issue_api_token_as(
        database,
        &principal.user_id,
        user_id,
        label,
        Some(crate::web_session::SessionFence::from_principal(principal)),
    )
    .await
}

pub async fn revoke_user_api_tokens(
    database: &Database,
    actor_id: &str,
    user_id: &str,
) -> Result<u64, IdentityError> {
    revoke_user_api_tokens_with_fence(database, actor_id, user_id, None).await
}

pub async fn revoke_user_api_tokens_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    user_id: &str,
) -> Result<u64, IdentityError> {
    revoke_user_api_tokens_with_fence(
        database,
        &principal.user_id,
        user_id,
        Some(crate::web_session::SessionFence::from_principal(principal)),
    )
    .await
}

async fn revoke_user_api_tokens_with_fence(
    database: &Database,
    actor_id: &str,
    user_id: &str,
    session_fence: Option<crate::web_session::SessionFence>,
) -> Result<u64, IdentityError> {
    let actor_id = actor_id.to_owned();
    let user_id = user_id.to_owned();
    let session_fence = session_fence.clone();
    let outcome = database
        .with_transaction(move |connection| {
            let authorized = if let Some(fence) = session_fence.as_ref() {
                fence.validates_actor(connection, &actor_id, true)?
                    && connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND state = 'active')",
                        [&user_id],
                        |row| row.get(0),
                    )?
            } else {
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users actor JOIN users target \
                     ON actor.id = ?1 AND actor.role = 'admin' AND actor.state = 'active' \
                        AND target.id = ?2 AND target.state = 'active')",
                    (&actor_id, &user_id),
                    |row| row.get(0),
                )?
            };
            if !authorized {
                return Ok(AdminMutation::Forbidden);
            }
            let revoked = connection.execute(
                "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP \
                 WHERE user_id = ?1 AND revoked_at IS NULL",
                [&user_id],
            )? as u64;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'revoke_user_tokens', 'user', ?2)",
                (&actor_id, &user_id),
            )?;
            Ok(AdminMutation::TokenCount(revoked))
        })
        .await?;
    match outcome {
        AdminMutation::TokenCount(count) => Ok(count),
        AdminMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        _ => Err(IdentityError::UserNotFound),
    }
}

pub async fn access_state(database: &Database) -> Result<String, IdentityError> {
    database
        .call(|connection| {
            connection.query_row(
                "SELECT state FROM user_access_state WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
        })
        .await
        .map_err(IdentityError::Database)
}

/// The access state and, when the caller allows it, the personal credential,
/// read in one gate acquisition.
///
/// The legacy shared key is a server-layer policy: the caller decides
/// whether the access state it reads permits a personal credential, so this
/// module never learns which access state means legacy and never widens a
/// credential check on its own. A caller that must not verify a credential
/// passes no token, and a caller whose access state refuses one has its
/// token left unverified exactly as it was before.
///
/// The credential keeps its own throttle and failure bookkeeping: a token
/// that does not resolve is remembered in the failure cache here, in the
/// same place the standalone verification remembers it.
/// Read access state and an optional personal credential using a connection
/// owned by the request-path composer. The caller keeps the acquisition; this
/// owner keeps the access and credential statements and failure bookkeeping.
pub(crate) fn access_state_and_principal_with(
    connection: &mut tokio_rusqlite::rusqlite::Connection,
    token: Option<&str>,
    may_verify_credential: impl Fn(&str) -> bool,
) -> Result<(String, Option<AuthenticatedPrincipal>), tokio_rusqlite::rusqlite::Error> {
    let candidate = token.and_then(personal_token_candidate);
    let access_state: String = connection.query_row(
        "SELECT state FROM user_access_state WHERE singleton = 1",
        [],
        |row| row.get(0),
    )?;
    let principal = match candidate {
        Some((selector, expected)) if may_verify_credential(&access_state) => {
            if failed_token_recently_seen(&expected) {
                None
            } else {
                verify_api_token_principal_with(connection, &selector, &expected)?
            }
        }
        _ => None,
    };
    Ok((access_state, principal))
}

pub async fn access_state_and_principal(
    database: &Database,
    token: Option<&str>,
    may_verify_credential: impl Fn(&str) -> bool + Send + 'static,
) -> Result<(String, Option<AuthenticatedPrincipal>), IdentityError> {
    let token = token.map(str::to_owned);
    database
        .call_with_read_kind(crate::db::ReadKind::Credential, move |connection| {
            access_state_and_principal_with(connection, token.as_deref(), may_verify_credential)
        })
        .await
        .map_err(IdentityError::Database)
}

pub async fn enable_managed(database: &Database, actor_id: &str) -> Result<(), IdentityError> {
    let actor_id = actor_id.to_owned();
    let outcome = database
        .with_transaction(move |connection| {
            let actor_is_admin: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
                [&actor_id],
                |row| row.get(0),
            )?;
            if !actor_is_admin {
                return Ok(AdminMutation::Forbidden);
            }
            let transition = transition_to_managed(connection)?;
            match transition {
                ManagedTransition::Changed => {
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                         VALUES (?1, 'enable_managed', 'instance', 'singleton')",
                        [&actor_id],
                    )?;
                    Ok(AdminMutation::Done)
                }
                ManagedTransition::AlreadyManaged => Ok(AdminMutation::Done),
                ManagedTransition::Invalid => Ok(AdminMutation::InvalidTransition),
            }
        })
        .await?;
    match outcome {
        AdminMutation::Done => Ok(()),
        AdminMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        AdminMutation::InvalidTransition => Err(IdentityError::InvalidAccessTransition),
        _ => Err(IdentityError::InvalidAccessTransition),
    }
}

pub async fn mark_fresh_uninitialized(database: &Database) -> Result<(), IdentityError> {
    database
        .with_transaction(|connection| {
            connection.execute(
                "UPDATE user_access_state SET state = 'fresh_uninitialized', updated_at = CURRENT_TIMESTAMP WHERE singleton = 1 AND state = 'legacy_unmigrated' AND NOT EXISTS (SELECT 1 FROM users)",
                [],
            )?;
            Ok(())
        })
        .await
        .map_err(IdentityError::Database)
}

/// Replace a password and revoke all the user's client credentials. The
/// browser-session migration adds session revocation to this same boundary.
pub async fn reset_password(
    database: &Database,
    username: &str,
    password: &str,
) -> Result<(), IdentityError> {
    reset_password_with_fence(database, username, password, None).await
}

pub async fn reset_password_from_browser(
    database: &Database,
    principal: &crate::web_session::Principal,
    password: &str,
) -> Result<(), IdentityError> {
    reset_password_with_fence(
        database,
        &principal.username,
        password,
        Some(crate::web_session::SessionFence::from_principal(principal)),
    )
    .await
}

async fn reset_password_with_fence(
    database: &Database,
    username: &str,
    password: &str,
    session_fence: Option<crate::web_session::SessionFence>,
) -> Result<(), IdentityError> {
    let normalized = validate_username(username)?.to_ascii_lowercase();
    let password_hash = hash_password(password).await?;
    let normalized_for_error = normalized.clone();
    let session_fence = session_fence.clone();
    let result = database
        .with_transaction(move |connection| {
            let changed = if let Some(fence) = session_fence.as_ref() {
                if !fence.validates_current_session(connection, fence.user_id())? {
                    return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
                }
                connection.execute(
                    "UPDATE users SET password_hash = ?1, must_change_password = 0, auth_epoch = auth_epoch + 1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2 AND normalized_username = ?3 AND state = 'active'",
                    (&password_hash, fence.user_id(), &normalized),
                )?
            } else {
                connection.execute(
                    "UPDATE users SET password_hash = ?1, must_change_password = 0, auth_epoch = auth_epoch + 1, updated_at = CURRENT_TIMESTAMP WHERE normalized_username = ?2 AND state = 'active'",
                    (&password_hash, &normalized),
                )?
            };
            if changed == 0 {
                return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = (SELECT id FROM users WHERE normalized_username = ?1) AND revoked_at IS NULL",
                [&normalized],
            )?;
            connection.execute(
                "UPDATE web_sessions SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = (SELECT id FROM users WHERE normalized_username = ?1) AND revoked_at IS NULL",
                [&normalized],
            )?;
            Ok(())
        })
        .await;
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            if active_user_exists(database, normalized_for_error).await? {
                Err(IdentityError::Database(error))
            } else {
                Err(IdentityError::UserNotFound)
            }
        }
    }
}

pub async fn issue_api_token(
    database: &Database,
    username: &str,
    label: &str,
) -> Result<IssuedCredential, IdentityError> {
    let normalized = validate_username(username)?.to_ascii_lowercase();
    let label = label.trim().to_owned();
    if label.is_empty() || label.len() > 80 {
        return Err(IdentityError::InvalidCredentialLabel);
    }
    let id = random_hex(16)?;
    let selector = random_hex(8)?;
    let secret = random_hex(32)?;
    let token = format!("epk1_{selector}_{secret}");
    let digest = digest(&token);
    let scopes = "inference,discovery,integrations".to_owned();
    let (id, user_id) = (id.clone(), normalized.clone());
    let normalized_for_error = normalized.clone();
    match database
        .with_transaction(move |connection| {
            let user_id: Option<String> = connection
                .query_row(
                    "SELECT id FROM users WHERE normalized_username = ?1 AND state = 'active'",
                    [&user_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(user_id) = user_id else {
                return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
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
    {
        Ok(user_id) => Ok(IssuedCredential { user_id, token }),
        Err(error) => {
            if active_user_exists(database, normalized_for_error).await? {
                Err(IdentityError::Database(error))
            } else {
                Err(IdentityError::UserNotFound)
            }
        }
    }
}

pub async fn revoke_api_tokens(database: &Database, username: &str) -> Result<u64, IdentityError> {
    let normalized = validate_username(username)?.to_ascii_lowercase();
    let normalized_for_error = normalized.clone();
    match database
        .with_transaction(move |connection| {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1)",
                [&normalized],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
            }
            let changed = connection.execute(
                "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP WHERE user_id = (SELECT id FROM users WHERE normalized_username = ?1) AND revoked_at IS NULL",
                [&normalized],
            )?;
            Ok(changed as u64)
        })
        .await
    {
        Ok(count) => Ok(count),
        Err(error) => {
            if active_user_exists(database, normalized_for_error).await? {
                Err(IdentityError::Database(error))
            } else {
                Err(IdentityError::UserNotFound)
            }
        }
    }
}

async fn active_user_exists(
    database: &Database,
    normalized: String,
) -> Result<bool, IdentityError> {
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE normalized_username = ?1 AND state = 'active')",
                [&normalized],
                |row| row.get(0),
            )
        })
        .await
        .map_err(IdentityError::Database)
}

pub async fn verify_password(
    database: &Database,
    username: &str,
    password: &str,
) -> Result<Option<UserSummary>, IdentityError> {
    if password.len() > MAX_PASSWORD_BYTES {
        return Ok(None);
    }
    let dummy_hash = DUMMY_PASSWORD_HASH
        .get_or_try_init(|| async { hash_password(DUMMY_PASSWORD).await })
        .await?
        .clone();
    let normalized = validate_username(username)?.to_ascii_lowercase();
    let account: Option<(String, UserSummary)> = database.call(move |connection| {
        connection.query_row(
            "SELECT id, username, role, state, must_change_password, password_hash FROM users WHERE normalized_username = ?1",
            [&normalized],
            |row| {
                let summary = UserSummary {
                    id: row.get(0)?, username: row.get(1)?, role: row.get(2)?, state: row.get(3)?,
                    must_change_password: row.get::<_, i64>(4)? != 0,
                };
                Ok((row.get(5)?, summary))
            },
        ).optional()
    }).await.map_err(IdentityError::Database)?;
    let (password_hash, user) = account
        .map(|(password_hash, user)| (password_hash, Some(user)))
        .unwrap_or((dummy_hash, None));
    let slots = HASH_SLOTS
        .get_or_init(|| Arc::new(Semaphore::new(HASH_CONCURRENCY)))
        .clone();
    let password = password.to_owned();
    let verified = run_hash_worker(slots, move || {
        let parsed = PasswordHash::new(&password_hash).map_err(|_| IdentityError::InvalidHash)?;
        if parsed.algorithm.as_str() != "argon2id"
            || parsed.version != Some(19)
            || parsed.params.get_decimal("m") != Some(19_456)
            || parsed.params.get_decimal("t") != Some(2)
            || parsed.params.get_decimal("p") != Some(1)
        {
            return Err(IdentityError::InvalidHash);
        }
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok())
    })
    .await??;
    Ok(verified
        .then_some(user)
        .flatten()
        .filter(|user| user.state == "active"))
}

/// Resolve a high-entropy personal token by its non-secret selector. Only the
/// digest is stored; the final digest check is fixed length and branchless.
pub async fn verify_api_token(database: &Database, token: &str) -> Result<bool, IdentityError> {
    Ok(verify_api_token_principal(database, token).await?.is_some())
}

pub async fn verify_api_token_principal(
    database: &Database,
    token: &str,
) -> Result<Option<AuthenticatedPrincipal>, IdentityError> {
    let Some((selector, expected)) = personal_token_candidate(token) else {
        return Ok(None);
    };
    if failed_token_recently_seen(&expected) {
        return Ok(None);
    }
    let selector_for_db = selector.clone();
    database
        .call(move |connection| {
            verify_api_token_principal_with(connection, &selector_for_db, &expected)
        })
        .await
        .map_err(IdentityError::Database)
}

/// The selector and digest a personal token resolves to.
///
/// The parse is pure: it consults no cache and writes none, so a caller may
/// decide whether the credential is worth verifying before the token's
/// failure history is read.
fn personal_token_candidate(token: &str) -> Option<(String, String)> {
    let rest = token.strip_prefix("epk1_")?;
    let (selector, _secret) = rest.split_once('_')?;
    if selector.len() != 16
        || !selector.bytes().all(|byte| byte.is_ascii_hexdigit())
        || token.len() > 128
    {
        return None;
    }
    Some((selector.to_owned(), digest(token)))
}

/// The credential verification itself, over a connection the caller holds.
///
/// The caller owns the acquisition, so this module keeps the statement and
/// the failure bookkeeping but never opens a gate of its own.
fn verify_api_token_principal_with(
    connection: &mut tokio_rusqlite::rusqlite::Connection,
    selector: &str,
    expected_digest: &str,
) -> Result<Option<AuthenticatedPrincipal>, tokio_rusqlite::rusqlite::Error> {
    let stored: Option<(String, String, String, String, i64)> = connection
        .query_row(
            "SELECT c.digest, c.id, c.user_id, c.scopes, u.auth_epoch FROM user_credentials c JOIN users u ON u.id = c.user_id WHERE c.selector = ?1 AND c.revoked_at IS NULL AND (c.expires_at IS NULL OR c.expires_at > CURRENT_TIMESTAMP) AND u.state = 'active'",
            [selector],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()?;
    let Some((stored, credential_id, user_id, scopes, auth_epoch)) = stored else {
        remember_failed_token(expected_digest);
        return Ok(None);
    };
    let matches = constant_time_equal(stored.as_bytes(), expected_digest.as_bytes());
    if matches {
        connection.execute("UPDATE user_credentials SET last_used_at = CURRENT_TIMESTAMP WHERE selector = ?1 AND (last_used_at IS NULL OR last_used_at < datetime('now', '-15 minutes'))", [selector])?;
        let scopes = scopes
            .split(',')
            .map(str::trim)
            .filter(|scope| !scope.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Some(AuthenticatedPrincipal {
            user_id: Some(user_id),
            credential_id: Some(credential_id),
            role: Some("agent".to_owned()),
            scopes,
            auth_epoch: Some(auth_epoch),
            kind: PrincipalKind::AgentToken,
        }))
    } else {
        remember_failed_token(expected_digest);
        Ok(None)
    }
}

fn failed_token_recently_seen(token_digest: &str) -> bool {
    let now = Instant::now();
    let mut cache = FAILED_TOKEN_DIGESTS
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.retain(|(_, expires)| *expires > now);
    cache.iter().any(|(cached, _)| cached == token_digest)
}

fn remember_failed_token(token_digest: &str) {
    let now = Instant::now();
    let mut cache = FAILED_TOKEN_DIGESTS
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.retain(|(_, expires)| *expires > now);
    cache.retain(|(cached, _)| cached != token_digest);
    if cache.len() == FAILED_TOKEN_CAPACITY {
        cache.pop_front();
    }
    cache.push_back((token_digest.to_owned(), now + FAILED_TOKEN_TTL));
}

pub fn validate_username(username: &str) -> Result<String, IdentityError> {
    let username = username.trim();
    if username.is_empty()
        || username.len() > 64
        || !username
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err(IdentityError::InvalidUsername);
    }
    Ok(username.to_owned())
}

pub(crate) async fn hash_password(password: &str) -> Result<String, IdentityError> {
    if !(MIN_PASSWORD_BYTES..=MAX_PASSWORD_BYTES).contains(&password.len()) {
        return Err(IdentityError::InvalidPassword);
    }
    let slots = HASH_SLOTS
        .get_or_init(|| Arc::new(Semaphore::new(HASH_CONCURRENCY)))
        .clone();
    let password = password.to_owned();
    run_hash_worker(slots, move || {
        let mut salt = [0_u8; 16];
        getrandom::fill(&mut salt).map_err(|_| IdentityError::Entropy)?;
        let salt = SaltString::encode_b64(&salt).map_err(|_| IdentityError::Entropy)?;
        Argon2::new(
            Algorithm::Argon2id,
            Version::V0x13,
            Params::new(19_456, 2, 1, None).map_err(|_| IdentityError::InvalidHash)?,
        )
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| IdentityError::InvalidHash)
    })
    .await?
}

async fn run_hash_worker<T, F>(slots: Arc<Semaphore>, operation: F) -> Result<T, IdentityError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    // A saturated pool must refuse within a bounded wait instead of parking an
    // unauthenticated request indefinitely behind the two sign-in permits.
    let permit = tokio::time::timeout(HASH_PERMIT_WAIT, slots.acquire_owned())
        .await
        .map_err(|_| IdentityError::HashWorker)?
        .map_err(|_| IdentityError::HashWorker)?;
    tokio::task::spawn_blocking(move || {
        // The blocking worker can outlive its async caller. Keep its bounded
        // Argon2 slot until the actual CPU work exits, even on cancellation.
        let _permit = permit;
        operation()
    })
    .await
    .map_err(|_| IdentityError::HashWorker)
}

fn random_hex(length: usize) -> Result<String, IdentityError> {
    let mut bytes = vec![0; length];
    getrandom::fill(&mut bytes).map_err(|_| IdentityError::Entropy)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn digest(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    let mut difference = (left.len() ^ right.len()) as u8;
    for index in 0..left.len().max(right.len()) {
        difference |=
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0);
    }
    difference == 0
}

#[cfg(test)]
mod hash_worker_tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn canceled_hash_caller_keeps_worker_slot_until_hash_exits() {
        let slots = Arc::new(Semaphore::new(1));
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (finished_tx, finished_rx) = tokio::sync::oneshot::channel();
        let worker_slots = Arc::clone(&slots);
        let caller = tokio::spawn(async move {
            run_hash_worker(worker_slots, move || {
                let _ = started_tx.send(());
                release_rx
                    .recv()
                    .expect("test releases the bounded hash worker");
                let _ = finished_tx.send(());
            })
            .await
        });
        started_rx.await.expect("hash worker reaches test barrier");
        caller.abort();
        assert!(caller.await.expect_err("caller is canceled").is_cancelled());
        assert_eq!(slots.available_permits(), 0);

        release_tx.send(()).expect("hash worker is waiting");
        tokio::time::timeout(Duration::from_secs(2), finished_rx)
            .await
            .expect("blocking hash work finishes within a bounded interval")
            .expect("hash worker completion is observed");
        tokio::time::timeout(
            Duration::from_secs(2),
            run_hash_worker(Arc::clone(&slots), || 1_u8),
        )
        .await
        .expect("released hash slot admits bounded follow-up work")
        .expect("follow-up hash worker succeeds");
        assert_eq!(slots.available_permits(), 1);
    }
}
