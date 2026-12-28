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

use crate::db::Database;
use crate::db::domains::identity as persistence;

pub(crate) const MAX_PASSWORD_BYTES: usize = 1024;
const MIN_PASSWORD_BYTES: usize = 12;
/// Minimum concurrent Argon2 workers kept available even on a one-core host.
const HASH_WORKER_FLOOR: usize = 2;
/// Hard ceiling for concurrent Argon2 workers. Each active worker holds the
/// fixed ~19 MiB Argon2id working set, so eight workers bound the process
/// hashing footprint to roughly 152 MiB without exposing a tuning knob.
const HASH_WORKER_CEILING: usize = 8;

/// Longest a caller waits for a hashing permit before the refusal is typed.
const HASH_PERMIT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

static HASH_SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();

/// Code-owned hash worker budget derived from available CPU parallelism.
///
/// Unavailable or zero parallelism falls back to the floor, and both extremes
/// clamp to `HASH_WORKER_FLOOR..=HASH_WORKER_CEILING`. No configuration leaf or
/// environment override exists.
fn hash_worker_budget(available_parallelism: Option<usize>) -> usize {
    available_parallelism
        .unwrap_or(HASH_WORKER_FLOOR)
        .clamp(HASH_WORKER_FLOOR, HASH_WORKER_CEILING)
}

fn hash_worker_slots() -> Arc<Semaphore> {
    HASH_SLOTS
        .get_or_init(|| {
            let parallelism = std::thread::available_parallelism()
                .ok()
                .map(|value| value.get());
            Arc::new(Semaphore::new(hash_worker_budget(parallelism)))
        })
        .clone()
}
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
    let limit = limit.clamp(1, 500) as i64;
    persistence::recent_user_requests(database, user_id.to_owned(), limit, cursor)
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

pub(crate) fn bounded_reason_code(value: Option<String>) -> Option<String> {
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
    persistence::gateway_audit_export(database, limit, fetch)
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
    match persistence::bootstrap_admin(
        database,
        id.clone(),
        credential_id,
        username.clone(),
        password_hash,
        selector,
        digest,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::BootstrapAdminOutcome::Created => Ok((
            UserSummary {
                id: id.clone(),
                username,
                role: "admin".to_owned(),
                state: "active".to_owned(),
                must_change_password: false,
            },
            IssuedCredential { user_id: id, token },
        )),
        persistence::BootstrapAdminOutcome::AlreadyInitialized => {
            Err(IdentityError::AdminAlreadyInitialized)
        }
    }
}

pub async fn list_users(database: &Database) -> Result<Vec<UserSummary>, IdentityError> {
    persistence::list_users(database)
        .await
        .map_err(IdentityError::Database)
}

pub async fn get_user_by_name(
    database: &Database,
    username: &str,
) -> Result<Option<UserSummary>, IdentityError> {
    persistence::get_user_by_name(database, username.to_owned())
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
    let normalized = username.to_ascii_lowercase();
    match persistence::create_member_with_fence(
        database,
        id,
        actor_id.to_owned(),
        username,
        normalized,
        password_hash,
        session_fence,
        profile_id.map(str::to_owned),
        use_default_profile,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(user) => Ok(user),
        persistence::IdentityMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        persistence::IdentityMutation::Conflict => Err(IdentityError::UsernameConflict),
        persistence::IdentityMutation::InvalidTransition => {
            Err(IdentityError::InvalidAccessTransition)
        }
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
    match persistence::set_user_enabled_with_fence(
        database,
        actor_id.to_owned(),
        target_id.to_owned(),
        enabled,
        session_fence,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(()) => Ok(()),
        persistence::IdentityMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        persistence::IdentityMutation::LastAdmin => Err(IdentityError::LastAdminProtected),
        persistence::IdentityMutation::Missing => Err(IdentityError::UserNotFound),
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
    match persistence::admin_reset_password_with_fence(
        database,
        actor_id.to_owned(),
        target_id.to_owned(),
        password_hash,
        session_fence,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(()) => Ok(()),
        persistence::IdentityMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        persistence::IdentityMutation::Missing => Err(IdentityError::UserNotFound),
        _ => Err(IdentityError::UserNotFound),
    }
}

pub async fn list_user_credentials(
    database: &Database,
    user_id: &str,
) -> Result<Vec<CredentialSummary>, IdentityError> {
    persistence::list_user_credentials(database, user_id.to_owned())
        .await
        .map_err(IdentityError::Database)
}

pub async fn admin_user_credentials(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, Vec<CredentialSummary>>, IdentityError> {
    persistence::admin_user_credentials(database)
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
    match persistence::revoke_user_credential_with_fence(
        database,
        actor_id.to_owned(),
        user_id.to_owned(),
        credential_id.to_owned(),
        session_fence,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(()) => Ok(()),
        persistence::IdentityMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        persistence::IdentityMutation::Missing => Err(IdentityError::CredentialNotFound),
        _ => Err(IdentityError::CredentialNotFound),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManagedTransition {
    Changed,
    AlreadyManaged,
    Invalid,
}

pub async fn admin_audit(
    database: &Database,
    limit: usize,
) -> Result<Vec<AdminAuditEntry>, IdentityError> {
    let limit = limit.clamp(1, 500) as i64;
    persistence::admin_audit(database, limit)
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
    let limit = limit.clamp(1, 500) as i64;
    persistence::security_event_audit(database, limit)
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
    let returned_user_id = user_id.to_owned();
    match persistence::issue_api_token_as(
        database,
        id,
        actor_id.to_owned(),
        returned_user_id.clone(),
        label,
        selector,
        digest,
        session_fence,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(()) => Ok(IssuedCredential {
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
    match persistence::revoke_user_api_tokens_with_fence(
        database,
        actor_id.to_owned(),
        user_id.to_owned(),
        session_fence,
    )
    .await
    .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(count) => Ok(count),
        persistence::IdentityMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        _ => Err(IdentityError::UserNotFound),
    }
}

pub async fn access_state(database: &Database) -> Result<String, IdentityError> {
    persistence::access_state(database)
        .await
        .map_err(IdentityError::Database)
}

pub async fn access_state_and_principal(
    database: &Database,
    token: Option<&str>,
    may_verify_credential: impl Fn(&str) -> bool + Send + 'static,
) -> Result<(String, Option<AuthenticatedPrincipal>), IdentityError> {
    persistence::access_state_and_principal(
        database,
        token.map(str::to_owned),
        may_verify_credential,
    )
    .await
    .map_err(IdentityError::Database)
}

pub async fn enable_managed(database: &Database, actor_id: &str) -> Result<(), IdentityError> {
    match persistence::enable_managed(database, actor_id.to_owned())
        .await
        .map_err(IdentityError::Database)?
    {
        persistence::IdentityMutation::Done(()) => Ok(()),
        persistence::IdentityMutation::Forbidden => Err(IdentityError::AdministratorRequired),
        persistence::IdentityMutation::InvalidTransition => {
            Err(IdentityError::InvalidAccessTransition)
        }
        _ => Err(IdentityError::InvalidAccessTransition),
    }
}

pub async fn mark_fresh_uninitialized(database: &Database) -> Result<(), IdentityError> {
    persistence::mark_fresh_uninitialized(database)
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
    match persistence::reset_password_with_fence(
        database,
        normalized.clone(),
        password_hash,
        session_fence,
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(error) => {
            if persistence::active_user_exists(database, normalized)
                .await
                .map_err(IdentityError::Database)?
            {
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
    match persistence::issue_api_token(
        database,
        id,
        normalized.clone(),
        label,
        selector,
        digest,
        scopes,
    )
    .await
    {
        Ok(user_id) => Ok(IssuedCredential { user_id, token }),
        Err(error) => {
            if persistence::active_user_exists(database, normalized)
                .await
                .map_err(IdentityError::Database)?
            {
                Err(IdentityError::Database(error))
            } else {
                Err(IdentityError::UserNotFound)
            }
        }
    }
}

pub async fn revoke_api_tokens(database: &Database, username: &str) -> Result<u64, IdentityError> {
    let normalized = validate_username(username)?.to_ascii_lowercase();
    match persistence::revoke_api_tokens(database, normalized.clone()).await {
        Ok(count) => Ok(count),
        Err(error) => {
            if persistence::active_user_exists(database, normalized)
                .await
                .map_err(IdentityError::Database)?
            {
                Err(IdentityError::Database(error))
            } else {
                Err(IdentityError::UserNotFound)
            }
        }
    }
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
    let account = persistence::load_password_account(database, normalized)
        .await
        .map_err(IdentityError::Database)?;
    let (password_hash, user) = account
        .map(|(password_hash, user)| (password_hash, Some(user)))
        .unwrap_or((dummy_hash, None));
    let slots = hash_worker_slots();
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
    persistence::verify_personal_token(database, selector, expected)
        .await
        .map_err(IdentityError::Database)
}

/// The selector and digest a personal token resolves to.
///
/// The parse is pure: it consults no cache and writes none, so a caller may
/// decide whether the credential is worth verifying before the token's
/// failure history is read.
pub(crate) fn personal_token_candidate(token: &str) -> Option<(String, String)> {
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

pub(crate) fn failed_token_recently_seen(token_digest: &str) -> bool {
    let now = Instant::now();
    let mut cache = FAILED_TOKEN_DIGESTS
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.retain(|(_, expires)| *expires > now);
    cache.iter().any(|(cached, _)| cached == token_digest)
}

pub(crate) fn remember_failed_token(token_digest: &str) {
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
    let slots = hash_worker_slots();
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
    run_hash_worker_waiting(slots, HASH_PERMIT_WAIT, operation).await
}

async fn run_hash_worker_waiting<T, F>(
    slots: Arc<Semaphore>,
    wait: Duration,
    operation: F,
) -> Result<T, IdentityError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    // A saturated pool must refuse within a bounded wait instead of parking an
    // unauthenticated request indefinitely behind the bounded worker permits.
    let permit = tokio::time::timeout(wait, slots.acquire_owned())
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
    let mut difference = left.len() ^ right.len();
    for index in 0..left.len().max(right.len()) {
        difference |= usize::from(
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

pub(crate) fn credential_digest_matches(stored: &str, expected: &str) -> bool {
    constant_time_equal(stored.as_bytes(), expected.as_bytes())
}

pub(crate) fn agent_principal_from_stored(
    user_id: String,
    credential_id: String,
    scopes: &str,
    auth_epoch: i64,
) -> AuthenticatedPrincipal {
    let scopes = scopes
        .split(',')
        .map(str::trim)
        .filter(|scope| !scope.is_empty())
        .map(str::to_owned)
        .collect();
    AuthenticatedPrincipal {
        user_id: Some(user_id),
        credential_id: Some(credential_id),
        role: Some("agent".to_owned()),
        scopes,
        auth_epoch: Some(auth_epoch),
        kind: PrincipalKind::AgentToken,
    }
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

    #[test]
    fn constant_time_equality_rejects_different_lengths_beyond_u8() {
        assert!(constant_time_equal(b"digest", b"digest"));
        assert!(!constant_time_equal(b"digest", b"digesT"));
        let mut padded = b"digest".to_vec();
        padded.resize(262, 0);
        // 262 ^ 6 == 256, which used to truncate to zero as u8.
        assert!(!constant_time_equal(b"digest", &padded));
    }

    #[test]
    fn derived_hash_worker_budget_is_clamped_code_owned_and_preserves_argon2() {
        assert_eq!(HASH_WORKER_FLOOR, 2);
        assert_eq!(HASH_WORKER_CEILING, 8);
        for (parallelism, expected) in [
            (None, 2),
            (Some(0), 2),
            (Some(1), 2),
            (Some(2), 2),
            (Some(3), 3),
            (Some(8), 8),
            (Some(9), 8),
            (Some(64), 8),
            (Some(usize::MAX), 8),
        ] {
            assert_eq!(hash_worker_budget(parallelism), expected, "{parallelism:?}");
        }
        assert_eq!(HASH_PERMIT_WAIT, Duration::from_secs(5));
        let source = include_str!("identity.rs");
        let production = source
            .split("#[cfg(test)]\nmod hash_worker_tests")
            .next()
            .expect("test module follows production source");
        assert!(!production.contains("HASH_CONCURRENCY"));
        assert!(production.contains("fn hash_worker_slots() -> Arc<Semaphore>"));
        assert!(production.contains("Semaphore::new(hash_worker_budget(parallelism))"));
        assert!(production.contains("Params::new(19_456, 2, 1, None)"));
        assert!(production.contains("parsed.algorithm.as_str() != \"argon2id\""));
        assert!(production.contains("parsed.version != Some(19)"));
        assert!(production.contains("parsed.params.get_decimal(\"m\") != Some(19_456)"));
        assert!(production.contains("parsed.params.get_decimal(\"t\") != Some(2)"));
        assert!(production.contains("parsed.params.get_decimal(\"p\") != Some(1)"));
        assert!(production.contains(".unwrap_or((dummy_hash, None))"));
        assert!(production.contains("DUMMY_PASSWORD_HASH"));
        assert!(!production.contains("env::var"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn saturated_derived_budget_refuses_after_bounded_wait_and_keeps_runtime_responsive() {
        let parallelism = std::thread::available_parallelism()
            .ok()
            .map(|value| value.get());
        let budget = hash_worker_budget(parallelism);
        let slots = Arc::new(Semaphore::new(budget));
        let (started_tx, mut started_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        let mut releases = Vec::new();
        let mut tasks = Vec::new();
        for _ in 0..budget {
            let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
            releases.push(release_tx);
            let started = started_tx.clone();
            let worker_slots = Arc::clone(&slots);
            tasks.push(tokio::spawn(async move {
                run_hash_worker(worker_slots, move || {
                    let _ = started.send(());
                    release_rx
                        .recv()
                        .expect("test releases the bounded hash worker");
                })
                .await
            }));
        }
        for _ in 0..budget {
            tokio::time::timeout(Duration::from_secs(5), started_rx.recv())
                .await
                .expect("hash worker starts within a bounded interval")
                .expect("started channel stays open");
        }
        assert_eq!(slots.available_permits(), 0);
        let independent =
            tokio::time::timeout(Duration::from_secs(1), tokio::spawn(async { 7_u8 }))
                .await
                .expect("current-thread runtime services independent work while hashing saturates")
                .expect("independent task completes");
        assert_eq!(independent, 7);
        let refused =
            run_hash_worker_waiting(Arc::clone(&slots), Duration::from_millis(50), || 0_u8).await;
        assert!(matches!(refused, Err(IdentityError::HashWorker)));
        for release in releases {
            release.send(()).expect("hash worker is waiting");
        }
        for task in tasks {
            tokio::time::timeout(Duration::from_secs(5), task)
                .await
                .expect("hash worker caller finishes within a bounded interval")
                .expect("hash worker caller joins")
                .expect("hash worker succeeds");
        }
        assert_eq!(slots.available_permits(), budget);
    }
}
