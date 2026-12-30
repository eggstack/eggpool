//! Agent integration context, renderers, and safe snippet delivery.
//!
//! Portable Codex/OpenCode policy (projection, rendering, catalog validation,
//! TOML mutation, connection profiles, tokens) lives in the small
//! `eggpool-client-config` crate. This module is the EggPool adapter: it
//! converts `Config`/catalog/database facts into those portable types,
//! resolves server keys/endpoints, owns local lifecycle paths, delivery, and
//! server-only projection loading. It must not grow a second divergent
//! Codex/OpenCode engine.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fmt,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use eggpool_client_config as client_config;
use serde_json::{Map, Value, json};
use thiserror::Error;
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

use crate::{
    Config, ConfigError,
    db::{
        AccountRepository, CatalogModel, CatalogRepository, Database, DatabaseError,
        ProviderModelMetadata,
    },
    operations::config_mutation::{self, MutationError},
};

pub use client_config::{
    AgentModelCapabilities, AgentModelProjection, AgentReasoningCapabilities, IntegrationModel,
    ModelLimits,
};

const MAX_SNIPPET_BYTES: usize = 4 * 1024 * 1024;
const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(5);
const DEPRECATED_MODEL_ID: &str = "__deprecated__";
const INTEGRATION_SCHEMA_VERSION: u32 = client_config::OWNERSHIP_SCHEMA_VERSION;
/// Stable EggPool-specific integration-profile endpoint.
pub const REMOTE_PROFILE_ENDPOINT: &str = "/api/integrations/v1/profile";
/// Stable `configremote --format json` schema identifier.
pub const CONFIGREMOTE_SCHEMA: &str = "eggpool.configremote/v1";
/// GitHub repository that publishes immutable EggPool release assets.
pub const RELEASE_REPOSITORY: &str = "eggstack/eggpool";
/// Reviewed POSIX desktop bootstrap published with each release.
pub const CONNECT_BOOTSTRAP_POSIX: &str = "eggpool-connect.sh";
/// Reviewed PowerShell desktop bootstrap published with each release.
pub const CONNECT_BOOTSTRAP_POWERSHELL: &str = "eggpool-connect.ps1";
/// Copy/paste bound for one rendered bootstrap command block.
pub const MAX_BOOTSTRAP_COMMAND_LEN: usize = 2048;
/// Auth environment reference carried by remote profiles (never a secret).
pub const REMOTE_AUTH_ENV: &str = client_config::EGGPOOL_API_KEY_ENV;

#[derive(Debug, Error)]
pub enum IntegrationError {
    #[error("configuration error: {0}")]
    Config(#[from] ConfigError),
    #[error("configuration mutation failed: {0}")]
    Mutation(#[from] MutationError),
    #[error("catalog read failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("integration JSON serialization failed")]
    Json(#[from] serde_json::Error),
    #[error("portable client configuration failed: {0}")]
    ClientConfig(#[from] client_config::ClientConfigError),
    #[error("--base-url must be an absolute HTTP(S) URL")]
    InvalidBaseUrl,
    #[error("member configuration cannot carry a resolved credential")]
    ResolvedMemberCredential,
    #[error("model is required for {target} in a member configuration")]
    MemberModelRequired { target: String },
    #[error(
        "--model is required for {target} in write mode because the catalog has {count} models"
    )]
    ModelRequired { target: String, count: usize },
    #[error("output file already exists: {path}")]
    OutputExists { path: PathBuf },
    #[error("integration output failed")]
    Io(#[source] io::Error),
    #[error("generated snippet is too large")]
    TooLarge,
    #[error("model catalog exceeds bounded size ({count} models)")]
    CatalogTooLarge { count: usize },
    #[error("client config drift detected: {detail}")]
    Drift { detail: String },
    #[error("refusing to rewrite {path}: {detail}")]
    UnsafeRewrite { path: PathBuf, detail: String },
    #[error("lifecycle flag is not supported for {target}")]
    UnsupportedLifecycle { target: String },
    #[error("no shareable remote endpoint is available: {detail}")]
    MissingAdvertisedEndpoint { detail: String },
    #[error("unsupported remote target: {target}")]
    UnsupportedRemoteTarget { target: String },
    #[error("integration profile is unavailable: {detail}")]
    ProfileUnavailable { detail: String },
    #[error("unsupported output format: {value}")]
    InvalidFormat { value: String },
    #[error("unsupported shell: {value}")]
    InvalidShell { value: String },
}

/// Derive a provider-neutral projection from one validated integration model.
///
/// Thin adapter over [`client_config::project_model`]; the portable crate is
/// the single authoritative implementation.
pub fn project_model(model: &IntegrationModel) -> AgentModelProjection {
    client_config::project_model(model)
}

/// Collapse multiple projections for one public ID into conservative
/// guaranteed capabilities.
///
/// Thin adapter over [`client_config::aggregate_projections`].
pub fn aggregate_projections(
    public_id: &str,
    display_name: &str,
    projections: &[AgentModelCapabilities],
) -> AgentModelCapabilities {
    client_config::aggregate_projections(public_id, display_name, projections)
}

/// The name of the environment variable a member's credential belongs in.
pub const MEMBER_API_KEY_ENV: &str = client_config::EGGPOOL_API_KEY_ENV;

/// What a rendered client artifact carries where a credential belongs.
#[derive(Clone, PartialEq, Eq)]
pub enum SnippetCredential {
    /// A resolved key. Only the operator's own path constructs this.
    Resolved(String),
    /// The name of the environment variable a credential belongs in.
    EnvVar(String),
}

impl SnippetCredential {
    /// Return the text a rendered artifact carries in place of a credential.
    pub fn rendered_value(&self) -> &str {
        match self {
            Self::Resolved(value) | Self::EnvVar(value) => value,
        }
    }
}

impl fmt::Debug for SnippetCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolved(value) => formatter
                .debug_tuple("Resolved")
                .field(&config_mutation::redact_key(value))
                .finish(),
            Self::EnvVar(value) => formatter.debug_tuple("EnvVar").field(value).finish(),
        }
    }
}

/// The narrow context a rendered client artifact is built from.
///
/// It carries no configuration path, no host, no port, and no mutation flag:
/// a member context has none of those.
#[derive(Debug, Clone, PartialEq)]
pub struct SnippetContext {
    pub base_url: String,
    pub base_url_root: String,
    pub credential: SnippetCredential,
    pub models: Vec<IntegrationModel>,
}

/// The API root of a base URL: the base URL without its `/v1` suffix.
///
/// Every context that carries a base-URL root derives it here, so a root
/// means one thing on every path that carries one: the root of that
/// context's own base URL. A base URL that does not carry the `/v1` suffix
/// is its own root.
pub fn derive_base_url_root(base_url: &str) -> String {
    base_url.strip_suffix("/v1").unwrap_or(base_url).to_owned()
}

/// Project every public model/alias in deterministic order.
///
/// Thin adapter: converts the application context into the portable slice
/// form and delegates to [`client_config::project_models`].
pub fn project_context_models(context: &IntegrationContext) -> Vec<AgentModelProjection> {
    client_config::project_models(&context.models)
}

/// Project every snippet model/alias in deterministic order.
///
/// Thin adapter over [`client_config::project_models`].
pub fn project_snippet_models(context: &SnippetContext) -> Vec<AgentModelProjection> {
    client_config::project_models(&context.models)
}

#[derive(Clone, PartialEq)]
pub struct IntegrationContext {
    pub config_path: PathBuf,
    pub api_key: String,
    pub base_url: String,
    pub base_url_root: String,
    pub host: String,
    pub port: u16,
    pub models: Vec<IntegrationModel>,
    pub collapse_models: bool,
    pub config_mutated: bool,
    pub transcoder_mutated: bool,
}

impl fmt::Debug for IntegrationContext {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IntegrationContext")
            .field("config_path", &self.config_path)
            .field("api_key", &config_mutation::redact_key(&self.api_key))
            .field("base_url", &self.base_url)
            .field("base_url_root", &self.base_url_root)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("models", &self.models)
            .field("collapse_models", &self.collapse_models)
            .field("config_mutated", &self.config_mutated)
            .field("transcoder_mutated", &self.transcoder_mutated)
            .finish()
    }
}

impl IntegrationContext {
    /// Build the equivalent narrow snippet context for an operator render.
    pub fn snippet_context(&self) -> SnippetContext {
        SnippetContext {
            base_url: self.base_url.clone(),
            base_url_root: self.base_url_root.clone(),
            credential: SnippetCredential::Resolved(self.api_key.clone()),
            models: self.models.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Opencode,
    ClaudeCode,
    Aider,
    Codex,
    QwenCode,
    Kilo,
    Continue,
    Cline,
    RooCode,
    Goose,
    Openhands,
}

impl Target {
    pub const ALL: [Self; 11] = [
        Self::Opencode,
        Self::ClaudeCode,
        Self::Aider,
        Self::Codex,
        Self::QwenCode,
        Self::Kilo,
        Self::Continue,
        Self::Cline,
        Self::RooCode,
        Self::Goose,
        Self::Openhands,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Opencode => "opencode",
            Self::ClaudeCode => "claude-code",
            Self::Aider => "aider",
            Self::Codex => "codex",
            Self::QwenCode => "qwen-code",
            Self::Kilo => "kilo",
            Self::Continue => "continue",
            Self::Cline => "cline",
            Self::RooCode => "roo-code",
            Self::Goose => "goose",
            Self::Openhands => "openhands",
        }
    }

    pub const fn requires_model(self) -> bool {
        matches!(self, Self::Continue | Self::Goose | Self::Openhands)
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Opencode => "OpenCode",
            Self::ClaudeCode => "Claude Code",
            Self::Aider => "Aider",
            Self::Codex => "Codex",
            Self::QwenCode => "Qwen Code",
            Self::Kilo => "Kilo Code",
            Self::Continue => "Continue",
            Self::Cline => "Cline",
            Self::RooCode => "Roo Code",
            Self::Goose => "Goose",
            Self::Openhands => "OpenHands",
        }
    }

    pub const fn client_name(self) -> &'static str {
        match self {
            Self::Opencode => "OpenCode",
            Self::ClaudeCode => "Claude Code",
            Self::Aider => "Aider",
            Self::Codex => "Codex",
            Self::QwenCode => "Qwen Code",
            Self::Kilo => "Kilo Code",
            Self::Continue => "Continue",
            Self::Cline => "Cline",
            Self::RooCode => "Roo Code",
            Self::Goose => "Goose",
            Self::Openhands => "OpenHands",
        }
    }

    pub const fn contains_secret(self) -> bool {
        // The generic delivery path remains fail-closed for targets whose
        // rendered artifact embeds the resolved key. Codex carries only the
        // environment-variable name and must remain printable by default.
        // OpenCode uses `{env:EGGPOOL_API_KEY}` interpolation and likewise
        // carries no resolved secret.
        !matches!(self, Self::Codex | Self::Opencode)
    }
}

#[derive(Debug, Clone)]
pub struct SnippetOptions {
    pub print_secret: bool,
    pub no_clipboard: bool,
    pub force: bool,
    pub output: Option<PathBuf>,
    pub write: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub stdout: Option<String>,
    pub messages: Vec<String>,
}

/// Build the full shared context.  This is the only target-facing path that
/// may resolve the key, read persisted catalog state, or enable transcoding.
pub async fn build_integration_context(
    config_path: &Path,
) -> Result<IntegrationContext, IntegrationError> {
    build_integration_context_with_credential(config_path, None).await
}

/// Build a client context using an explicit personal credential when supplied.
pub async fn build_integration_context_with_credential(
    config_path: &Path,
    credential: Option<&str>,
) -> Result<IntegrationContext, IntegrationError> {
    build_context(config_path, true, true, credential).await
}

/// Build only the endpoint/key context used by Claude Code.  Its frozen
/// command contract does not inspect catalog state or alter transcoder config.
pub fn build_endpoint_context(config_path: &Path) -> Result<IntegrationContext, IntegrationError> {
    build_endpoint_context_with_credential(config_path, None)
}

/// Endpoint-only context with an explicit personal credential.
pub fn build_endpoint_context_with_credential(
    config_path: &Path,
    credential: Option<&str>,
) -> Result<IntegrationContext, IntegrationError> {
    let config = Config::from_toml(config_path)?;
    let (api_key, config_mutated) = match credential {
        Some(value) if !value.trim().is_empty() => (value.to_owned(), false),
        _ => config_mutation::resolve_server_key(config_path)?,
    };
    let port = config.server.port;
    let host = detect_lan_ip();
    let base_url = format!("http://{host}:{port}/v1");
    let base_url_root = derive_base_url_root(&base_url);
    Ok(IntegrationContext {
        config_path: config_path.to_owned(),
        api_key,
        base_url,
        base_url_root,
        host,
        port,
        models: Vec::new(),
        collapse_models: config.models.collapse_models,
        config_mutated,
        transcoder_mutated: false,
    })
}

async fn build_context(
    config_path: &Path,
    load_catalog: bool,
    enable_transcoder: bool,
    credential: Option<&str>,
) -> Result<IntegrationContext, IntegrationError> {
    let config = Config::from_toml(config_path)?;
    let (api_key, config_mutated) = match credential {
        Some(value) if !value.trim().is_empty() => (value.to_owned(), false),
        _ => config_mutation::resolve_server_key(config_path)?,
    };
    let port = config.server.port;
    let host = detect_lan_ip();
    let (mut models, exposure) = if load_catalog {
        match load_catalog_models(&config, Some(config_path)).await {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(error = %error, "catalog unavailable while rendering integration config");
                (Vec::new(), None)
            }
        }
    } else {
        (Vec::new(), None)
    };
    // Static models are configuration facts and remain available when the
    // persisted catalog has not been created yet or cannot be read.
    merge_static_models(
        &mut models,
        &config,
        projection_is_separate(&config, exposure),
    );
    apply_model_overrides(&mut models, &config);
    models.sort_by(|left, right| left.model_id.cmp(&right.model_id));
    let should_enable_transcoder = enable_transcoder
        && !config.transcoder.enabled
        && config.providers.values().any(|provider| {
            provider.accounts.iter().any(|account| account.enabled)
                && provider
                    .protocols
                    .iter()
                    .any(|protocol| protocol == "anthropic")
                && !provider
                    .protocols
                    .iter()
                    .any(|protocol| protocol == "openai")
        });
    let transcoder_mutated = if should_enable_transcoder {
        config_mutation::set_transcoder_enabled(config_path, true)?
    } else {
        false
    };
    let base_url = format!("http://{host}:{port}/v1");
    let base_url_root = derive_base_url_root(&base_url);
    Ok(IntegrationContext {
        config_path: config_path.to_owned(),
        api_key,
        base_url,
        base_url_root,
        host,
        port,
        models,
        collapse_models: !projection_is_separate(&config, exposure),
        config_mutated,
        transcoder_mutated,
    })
}

// ---------------------------------------------------------------------------
// Remote (`configremote`) read-only export
// ---------------------------------------------------------------------------

/// Secret-free remote export context.
///
/// Unlike [`IntegrationContext`], this never carries the resolved server key.
/// It reports the auth reference (`EGGPOOL_API_KEY`) and whether server auth
/// is currently configured, without creating or rotating keys.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteIntegrationContext {
    pub config_path: PathBuf,
    pub base_url: String,
    pub base_url_root: String,
    pub port: u16,
    pub models: Vec<IntegrationModel>,
    pub collapse_models: bool,
    pub auth_env: String,
    pub auth_configured: bool,
}

fn is_loopback_host(host: &str) -> bool {
    crate::config::is_loopback_host(host)
}

fn is_wildcard_host(host: &str) -> bool {
    let normalized = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    normalized == "0.0.0.0" || normalized == "::" || normalized == "*"
}

/// Normalize an explicit `--base-url` override with the same strict contract
/// as `integrations.advertise_base_url`.
fn normalize_remote_override(raw: &str) -> Result<String, IntegrationError> {
    crate::config::normalize_advertise_base_url(raw).map_err(|_| IntegrationError::InvalidBaseUrl)
}

/// Resolve the advertised integration base URL with explicit precedence:
///
/// 1. explicit `--base-url` wins;
/// 2. configured `integrations.advertise_base_url` is next;
/// 3. detected LAN address only when structurally compatible with the listen
///    configuration (non-loopback bind; wildcard binds resolve via LAN
///    detection; explicit non-loopback binds use their own host);
/// 4. otherwise fail with guidance rather than emitting a misleading command.
pub fn resolve_advertised_base_url(
    config: &Config,
    base_url_override: Option<&str>,
) -> Result<String, IntegrationError> {
    if let Some(raw) = base_url_override {
        return normalize_remote_override(raw);
    }
    if let Some(configured) = config.integrations.advertise_base_url.as_deref() {
        return normalize_remote_override(configured);
    }
    let host = config.server.host.trim();
    if is_loopback_host(host) {
        return Err(IntegrationError::MissingAdvertisedEndpoint {
            detail: "server binds loopback-only; set [integrations].advertise_base_url or pass --base-url with a reachable http(s) URL ending in /v1".to_owned(),
        });
    }
    if is_wildcard_host(host) {
        let lan = detect_lan_ip();
        if is_loopback_host(&lan) {
            return Err(IntegrationError::MissingAdvertisedEndpoint {
                detail: "could not determine a reachable LAN address; set [integrations].advertise_base_url or pass --base-url".to_owned(),
            });
        }
        let candidate = format!("http://{}:{}/v1", lan, config.server.port);
        return normalize_remote_override(&candidate);
    }
    if host.is_empty() {
        return Err(IntegrationError::MissingAdvertisedEndpoint {
            detail:
                "server host is empty; set [integrations].advertise_base_url or pass --base-url"
                    .to_owned(),
        });
    }
    let candidate = format!(
        "http://{}:{}/v1",
        crate::config::http_authority_host(host),
        config.server.port
    );
    normalize_remote_override(&candidate)
}

/// Parse a `configremote` target (`codex`/`opencode` only).
pub fn parse_remote_target(raw: &str) -> Result<client_config::ClientTarget, IntegrationError> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "codex" => Ok(client_config::ClientTarget::Codex),
        "opencode" => Ok(client_config::ClientTarget::Opencode),
        _ => Err(IntegrationError::UnsupportedRemoteTarget {
            target: raw.to_owned(),
        }),
    }
}

/// Validate `--format command|token|json`.
pub fn validate_remote_format(raw: &str) -> Result<String, IntegrationError> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "command" | "token" | "json" => Ok(normalized),
        _ => Err(IntegrationError::InvalidFormat {
            value: raw.to_owned(),
        }),
    }
}

/// Validate `--shell auto|posix|powershell|all`.
pub fn validate_remote_shell(raw: &str) -> Result<String, IntegrationError> {
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "auto" | "posix" | "powershell" | "all" => Ok(normalized),
        _ => Err(IntegrationError::InvalidShell {
            value: raw.to_owned(),
        }),
    }
}

/// Build a read-only remote context from a config file.
///
/// - reads validated config;
/// - reads persisted catalog facts best-effort (missing DB yields static
///   models only; never creates the database file);
/// - merges static models/overrides through the authoritative projection path;
/// - resolves the advertised base URL;
/// - reports auth configuration without creating keys.
///
/// Performs no key creation/rotation, config mutation, transcoder mutation,
/// catalog refresh, upstream request, or routing/health/quota mutation.
pub async fn build_remote_context(
    config_path: &Path,
    base_url_override: Option<&str>,
) -> Result<RemoteIntegrationContext, IntegrationError> {
    let config = Config::from_toml(config_path)?;
    build_remote_context_from_config(&config, config_path, base_url_override, true).await
}

async fn build_remote_context_from_config(
    config: &Config,
    config_path: &Path,
    base_url_override: Option<&str>,
    read_catalog: bool,
) -> Result<RemoteIntegrationContext, IntegrationError> {
    let base_url = resolve_advertised_base_url(config, base_url_override)?;
    let base_url_root = derive_base_url_root(&base_url);
    let auth_env = REMOTE_AUTH_ENV.to_owned();
    // Remote profiles contain only an environment-variable reference. They
    // remain useful in managed mode without a shared server key; the receiving
    // operator supplies the member's personal token separately.
    let auth_configured = true;
    let (mut models, exposure) = if read_catalog {
        match load_remote_catalog_models(config, config_path).await {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(error = %error, "catalog unavailable while building remote profile");
                (Vec::new(), None)
            }
        }
    } else {
        (Vec::new(), None)
    };
    merge_static_models(
        &mut models,
        config,
        projection_is_separate(config, exposure),
    );
    apply_model_overrides(&mut models, config);
    models.sort_by(|left, right| left.model_id.cmp(&right.model_id));
    Ok(RemoteIntegrationContext {
        config_path: config_path.to_owned(),
        base_url,
        base_url_root,
        port: config.server.port,
        models,
        collapse_models: !projection_is_separate(config, exposure),
        auth_env,
        auth_configured,
    })
}

/// Whether a read-only export can take the missing-file shortcut.
///
/// The shortcut is SQLite-only: under PostgreSQL, `[database].path` is inert
/// and an absent local file says nothing about the configured database.
fn remote_catalog_path_missing(config: &Config) -> bool {
    config.database.backend == crate::config::DatabaseBackend::Sqlite
        && config.database.path != ":memory:"
        && !Config::runtime_path(&config.database.path).is_file()
}

async fn load_remote_catalog_models(
    config: &Config,
    config_path: &Path,
) -> Result<
    (
        Vec<IntegrationModel>,
        Option<crate::db::routing_policy::ExposureMode>,
    ),
    IntegrationError,
> {
    // Never create the database file for a read-only export.
    if remote_catalog_path_missing(config) {
        return Ok((Vec::new(), None));
    }
    load_catalog_models(config, Some(config_path)).await
}

/// Build the portable connection profile + `epc1` token for one remote target.
pub fn remote_connection_token(
    remote: &RemoteIntegrationContext,
    target: client_config::ClientTarget,
) -> Result<(client_config::ConnectionProfileV1, String), IntegrationError> {
    let profile = client_config::ConnectionProfileV1::new(
        vec![target],
        &remote.base_url,
        &remote.auth_env,
        REMOTE_PROFILE_ENDPOINT,
        client_config::INTEGRATION_PROFILE_SCHEMA_VERSION,
        Some(crate::version::PACKAGE_VERSION),
    )?;
    let token = client_config::encode_profile(&profile)?;
    // Secret-free by construction; defend the exporter boundary explicitly.
    debug_assert!(!token.contains("ep_test"));
    Ok((profile, token))
}

/// Build the served integration profile from authoritative server state.
///
/// Uses the same conservative projection as local `configsetup` (persisted
/// catalog + static models + overrides, deterministic ordering, bounded
/// revision). Performs no catalog refresh, upstream request, or health
/// mutation. Returns `ProfileUnavailable` when the projection cannot be
/// built rather than leaking internal diagnostics.
pub async fn build_integration_profile(
    config: &Config,
    database: &Database,
    base_url: &str,
    exposure: Option<crate::db::routing_policy::ExposureMode>,
) -> Result<client_config::AgentIntegrationProfileV1, IntegrationError> {
    let normalized = normalize_remote_override(base_url)?;
    let mut models = read_catalog_models(database, config, exposure)
        .await
        .map_err(|_| IntegrationError::ProfileUnavailable {
            detail: "integration projection is unavailable".to_owned(),
        })?;
    merge_static_models(
        &mut models,
        config,
        projection_is_separate(config, exposure),
    );
    apply_model_overrides(&mut models, config);
    models.sort_by(|left, right| left.model_id.cmp(&right.model_id));
    let projections = client_config::project_models(&models);
    client_config::AgentIntegrationProfileV1::new(
        &normalized,
        projections,
        client_config::IntegrationCapabilities::default(),
    )
    .map_err(|_| IntegrationError::ProfileUnavailable {
        detail: "integration projection is unavailable".to_owned(),
    })
}

/// Render stable `configremote --format json` (bounded, secret-free).
pub fn render_remote_json(
    target_name: &str,
    remote: &RemoteIntegrationContext,
    token: &str,
) -> Result<String, IntegrationError> {
    let version = crate::version::PACKAGE_VERSION;
    let posix = render_connect_posix(token, version);
    let powershell = render_connect_powershell(token, version);
    if posix.len() > MAX_BOOTSTRAP_COMMAND_LEN || powershell.len() > MAX_BOOTSTRAP_COMMAND_LEN {
        return Err(IntegrationError::TooLarge);
    }
    let value = serde_json::json!({
        "schema": CONFIGREMOTE_SCHEMA,
        "target": target_name,
        "base_url": remote.base_url,
        "profile": token,
        "auth": {
            "mode": "bearer_env",
            "env": remote.auth_env,
            "configured": remote.auth_configured,
        },
        "integration_profile": {
            "endpoint": REMOTE_PROFILE_ENDPOINT,
            "schema": client_config::INTEGRATION_PROFILE_SCHEMA_VERSION,
        },
        "issuer": {
            "eggpool_version": version,
        },
        "bootstrap": {
            "available": true,
            "version": version,
            "tag": connect_release_tag(version),
            "repository": RELEASE_REPOSITORY,
            "posix": {
                "file": CONNECT_BOOTSTRAP_POSIX,
                "url": connect_asset_url(version, CONNECT_BOOTSTRAP_POSIX),
                "command": posix,
            },
            "powershell": {
                "file": CONNECT_BOOTSTRAP_POWERSHELL,
                "url": connect_asset_url(version, CONNECT_BOOTSTRAP_POWERSHELL),
                "command": powershell,
            },
            "helper_assets": connect_helper_assets(version),
            "verify": "verify SHA-256 against the release SHA256SUMS before executing anything",
            "note": "helper binaries ship with EggPool releases carrying desktop-bootstrap support; a Windows helper does not imply Windows proxy support",
        },
    });
    let rendered = serde_json::to_string_pretty(&value)?;
    if rendered.len() > 16 * 1024 {
        return Err(IntegrationError::TooLarge);
    }
    Ok(rendered)
}

/// Release tag (`vX.Y.Z`) for immutable helper/bootstrap asset URLs.
pub fn connect_release_tag(version: &str) -> String {
    format!("v{version}")
}

/// Immutable URL for one version-pinned helper/bootstrap release asset.
pub fn connect_asset_url(version: &str, filename: &str) -> String {
    format!(
        "https://github.com/{RELEASE_REPOSITORY}/releases/download/{}/{}",
        connect_release_tag(version),
        filename
    )
}

/// Helper binary asset filenames published for `version`.
///
/// Desktop-only matrix: Linux x86_64/aarch64, macOS arm64, Windows x86_64.
/// Publishing the Windows helper never implies Windows proxy support; the
/// proxy release matrix is unchanged.
pub fn connect_helper_assets(version: &str) -> [String; 4] {
    [
        format!("eggpool-connect-{version}-linux-x86_64"),
        format!("eggpool-connect-{version}-linux-aarch64"),
        format!("eggpool-connect-{version}-macos-arm64"),
        format!("eggpool-connect-{version}-windows-x86_64.exe"),
    ]
}

/// Quote a profile token for POSIX `sh` (single-quote with `'\''` escapes).
pub fn posix_shell_quote(token: &str) -> String {
    let mut quoted = String::with_capacity(token.len() + 2);
    quoted.push('\'');
    for (index, part) in token.split('\'').enumerate() {
        if index > 0 {
            quoted.push_str("'\\''");
        }
        quoted.push_str(part);
    }
    quoted.push('\'');
    quoted
}

/// Quote a profile token for PowerShell (single-quote with `''` escapes).
pub fn powershell_quote(token: &str) -> String {
    format!("'{}'", token.replace('\'', "''"))
}

/// Render the verified POSIX bootstrap invocation pinned to `version`.
///
/// The block downloads the reviewed bootstrap plus the release SHA256SUMS
/// over HTTPS, verifies the bootstrap hash, then runs it with the token as
/// a data argument. It never evaluates the token and stays within
/// [`MAX_BOOTSTRAP_COMMAND_LEN`].
pub fn render_connect_posix(token: &str, version: &str) -> String {
    let tag = connect_release_tag(version);
    let base = format!("https://github.com/{RELEASE_REPOSITORY}/releases/download/{tag}");
    let quoted = posix_shell_quote(token);
    format!(
        "macOS/Linux (verified bootstrap, EggPool {version}):\n\
         tmp=/tmp/eggpool-connect-{version}.sh; sums=/tmp/eggpool-connect-{version}.SHA256SUMS\n\
         curl --fail --silent --show-error --location --proto '=https' --output \"$tmp\" \"{base}/eggpool-connect.sh\"\n\
         curl --fail --silent --show-error --location --proto '=https' --output \"$sums\" \"{base}/SHA256SUMS\"\n\
         test -n \"$(grep 'connect/eggpool-connect.sh$' \"$sums\" | cut -d ' ' -f 1)\" && test \"$(grep 'connect/eggpool-connect.sh$' \"$sums\" | cut -d ' ' -f 1)\" = \"$(sha256sum \"$tmp\" 2>/dev/null || shasum -a 256 \"$tmp\" | cut -d ' ' -f 1)\" || {{ echo 'bootstrap SHA-256 mismatch' >&2; exit 1; }}\n\
         sh \"$tmp\" --version {version} --profile {quoted}\n\
         rm -f \"$tmp\" \"$sums\""
    )
}

/// Render the verified PowerShell bootstrap invocation pinned to `version`.
pub fn render_connect_powershell(token: &str, version: &str) -> String {
    let tag = connect_release_tag(version);
    let base = format!("https://github.com/{RELEASE_REPOSITORY}/releases/download/{tag}");
    let quoted = powershell_quote(token);
    format!(
        "Windows PowerShell (verified bootstrap, EggPool {version}):\n\
         $V='{version}'; $T=\"$env:TEMP\\eggpool-connect-$V.ps1\"; $S=\"$env:TEMP\\eggpool-connect-$V.SHA256SUMS\"\n\
         Invoke-WebRequest -Uri \"{base}/eggpool-connect.ps1\" -OutFile $T\n\
         Invoke-WebRequest -Uri \"{base}/SHA256SUMS\" -OutFile $S\n\
         if (((Select-String -Path $S -Pattern 'connect/eggpool-connect.ps1$').Line.Split(' ')[0].ToLower()) -ne ((Get-FileHash -Path $T -Algorithm SHA256).Hash.ToLower())) {{ throw 'bootstrap SHA-256 mismatch' }}\n\
         & $T -Version $V -Profile {quoted}\n\
         Remove-Item -Force $T, $S"
    )
}

/// Render bootstrap commands for `--shell auto|posix|powershell|all`.
pub fn render_connect_bootstrap(
    shell: &str,
    token: &str,
    version: &str,
) -> Result<String, IntegrationError> {
    match shell {
        "posix" => Ok(render_connect_posix(token, version)),
        "powershell" => Ok(render_connect_powershell(token, version)),
        "auto" | "all" => Ok(format!(
            "{}\n\n{}",
            render_connect_posix(token, version),
            render_connect_powershell(token, version)
        )),
        _ => Err(IntegrationError::InvalidShell {
            value: shell.to_owned(),
        }),
    }
}

/// Render default human `configremote` output (secret-free, no mutable URLs).
pub fn render_remote_human(
    target_name: &str,
    remote: &RemoteIntegrationContext,
    token: &str,
    shell: &str,
    no_bootstrap: bool,
) -> String {
    let display_target = match target_name {
        "codex" => "Codex",
        "opencode" => "OpenCode",
        other => other,
    };
    let version = crate::version::PACKAGE_VERSION;
    let mut lines = vec![
        "EggPool remote configuration".to_owned(),
        format!("Target:   {display_target}"),
        format!("Endpoint: {}", remote.base_url),
        format!("Auth:     {} (credential not included)", remote.auth_env),
        format!("Profile:  {token}"),
        String::new(),
        "This profile contains no credential and may be shared with authorized users".to_owned(),
        "who can reach this EggPool instance.".to_owned(),
    ];
    if !no_bootstrap {
        lines.push(String::new());
        match render_connect_bootstrap(shell, token, version) {
            Ok(commands) => {
                lines.push(
                    "Desktop bootstrap (version-pinned, SHA-256 verified before execution):"
                        .to_owned(),
                );
                lines.push(commands);
                lines.push(String::new());
                lines.push("Each desktop still needs its user's personal EggPool token".to_owned());
                lines.push(
                    "in the environment that launches the client (EGGPOOL_API_KEY).".to_owned(),
                );
            }
            Err(_) => {
                lines.push("Bootstrap: unsupported --shell selection.".to_owned());
            }
        }
    }
    lines.join("\n")
}

/// Apply the shared `--host`/`--base-url` endpoint overrides.
pub fn apply_overrides(
    mut context: IntegrationContext,
    host: Option<&str>,
    base_url: Option<&str>,
) -> Result<IntegrationContext, IntegrationError> {
    if let Some(base_url) = base_url {
        let uri = base_url
            .parse::<http::Uri>()
            .map_err(|_| IntegrationError::InvalidBaseUrl)?;
        let valid_scheme = uri
            .scheme_str()
            .is_some_and(|scheme| matches!(scheme, "http" | "https"));
        // Reject credential-bearing URLs (userinfo `@`).
        let has_userinfo = uri
            .authority()
            .is_some_and(|authority| authority.as_str().contains('@'));
        if !valid_scheme
            || uri.authority().is_none()
            || has_userinfo
            || base_url.chars().any(char::is_whitespace)
        {
            return Err(IntegrationError::InvalidBaseUrl);
        }
        let normalized = base_url.trim_end_matches('/').to_owned();
        let root = derive_base_url_root(&normalized);
        context.base_url = normalized;
        context.base_url_root = root;
        if let Some(host) = host {
            context.host = host.to_owned();
        }
    } else if let Some(host) = host {
        context.host = host.to_owned();
        let base_url = format!("http://{host}:{}/v1", context.port);
        context.base_url_root = derive_base_url_root(&base_url);
        context.base_url = base_url;
    }
    Ok(context)
}

pub fn resolve_model(
    target: Target,
    requested: Option<&str>,
    context: &IntegrationContext,
    write_mode: bool,
) -> Result<Option<String>, IntegrationError> {
    if let Some(model) = requested {
        return Ok(Some(model.to_owned()));
    }
    if context.models.len() == 1 {
        return Ok(Some(context.models[0].model_id.clone()));
    }
    if write_mode && target.requires_model() {
        return Err(IntegrationError::ModelRequired {
            target: target.name().to_owned(),
            count: context.models.len(),
        });
    }
    Ok(None)
}

pub fn render_target(
    target: Target,
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    match target {
        Target::Opencode => build_opencode_config_json(context),
        Target::ClaudeCode => build_claude_code_json(context),
        Target::Aider => Ok(build_aider_env_snippet(context, model)),
        Target::Codex => Ok(build_codex_toml_snippet(context, model)?),
        Target::QwenCode => Ok(build_qwen_code_provider_snippet(context, model)?),
        Target::Kilo => Ok(build_kilo_snippet(context, model)?),
        Target::Continue => Ok(build_continue_yaml_snippet(context, model)),
        Target::Cline => Ok(build_cline_snippet(context, model)?),
        Target::RooCode => Ok(build_roo_code_snippet(context, model)?),
        Target::Goose => Ok(build_goose_env_snippet(context, model)),
        Target::Openhands => Ok(build_openhands_env_snippet(context, model)),
    }
}

/// Build a member snippet context from the instance's declared public origin.
pub fn member_snippet_context(
    origin: &str,
    models: Vec<IntegrationModel>,
) -> Result<SnippetContext, IntegrationError> {
    let base_url = crate::config::normalize_advertise_base_url(origin)
        .map_err(|_| IntegrationError::InvalidBaseUrl)?;
    if base_url.len() > crate::config::MAX_ADVERTISE_BASE_URL_BYTES {
        return Err(IntegrationError::InvalidBaseUrl);
    }
    let base_url_root = derive_base_url_root(&base_url);
    Ok(SnippetContext {
        base_url,
        base_url_root,
        credential: SnippetCredential::EnvVar(MEMBER_API_KEY_ENV.to_owned()),
        models,
    })
}

/// Render a target for a member without allowing a resolved credential.
pub fn render_member_target(
    target: Target,
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    if matches!(&context.credential, SnippetCredential::Resolved(_)) {
        return Err(IntegrationError::ResolvedMemberCredential);
    }
    if target.requires_model() && model.is_none() {
        return Err(IntegrationError::MemberModelRequired {
            target: target.name().to_owned(),
        });
    }
    render_target(target, context, model)
}

pub async fn deliver(
    snippet: &str,
    target: Target,
    options: &SnippetOptions,
    default_path: Option<&Path>,
    paste_hint: Option<&str>,
) -> Result<Delivery, IntegrationError> {
    if snippet.len() > MAX_SNIPPET_BYTES {
        return Err(IntegrationError::TooLarge);
    }
    let secret = target.contains_secret();
    if options.output.is_some() || options.write {
        let path = options
            .output
            .clone()
            .or_else(|| default_path.map(Path::to_owned))
            .ok_or_else(|| {
                IntegrationError::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--write requires --output or a known default path",
                ))
            })?;
        let backup = write_snippet(&path, snippet, options.force)?;
        let mut messages = vec![format!("Wrote config to {}", path.display())];
        if let Some(backup) = backup {
            messages.insert(0, format!("Backup created: {}", backup.display()));
        }
        return Ok(Delivery {
            stdout: None,
            messages,
        });
    }

    let copied = if options.no_clipboard {
        false
    } else {
        copy_to_clipboard(snippet).await
    };
    let mut messages = Vec::new();
    if copied {
        messages.push("Copied config to clipboard.".to_owned());
        if secret && !options.print_secret {
            messages.push(
                "Secret included in clipboard. Use --print-secret to also print to stdout."
                    .to_owned(),
            );
            return Ok(Delivery {
                stdout: None,
                messages,
            });
        }
    }
    let stdout = if options.print_secret || !secret {
        Some(snippet.to_owned())
    } else {
        messages.push(
            "Secret not printed to stdout. Use --print-secret on a secure console, or issue a personal token with `eggpool users token USER --show-secret`."
                .to_owned(),
        );
        None
    };
    if let Some(hint) = paste_hint {
        messages.push(hint.to_owned());
    }
    Ok(Delivery { stdout, messages })
}

pub fn default_path(target: Target) -> Option<PathBuf> {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    match target {
        Target::Aider => Some(PathBuf::from(".env.eggpool")),
        Target::Continue => Some(home.join(".continue/eggpool.yaml")),
        Target::Cline => Some(PathBuf::from("cline-eggpool.json")),
        Target::RooCode => Some(PathBuf::from("roo-code-eggpool.json")),
        _ => None,
    }
}

pub fn paste_hint(target: Target) -> Option<&'static str> {
    match target {
        Target::Aider => Some("Source the file: source .env.eggpool"),
        Target::Continue => Some("Paste into ~/.continue/config.yaml under the models: key."),
        Target::Cline => {
            Some("Paste values into Cline extension settings (OpenAI Compatible provider).")
        }
        Target::RooCode => {
            Some("Paste values into Roo Code extension settings (OpenAI Compatible provider).")
        }
        Target::Goose => Some("Export these variables before running Goose."),
        Target::Openhands => Some("Pass these environment variables to the OpenHands runtime."),
        Target::Codex => Some(
            "Set EGGPOOL_API_KEY to the user's personal token in the environment used to launch Codex.",
        ),
        _ => None,
    }
}

pub fn build_aider_env_snippet(context: &SnippetContext, model: Option<&str>) -> String {
    let mut lines = vec![
        format!(
            "export OPENAI_API_KEY={}",
            shell_quote(context.credential.rendered_value())
        ),
        format!("export OPENAI_API_BASE={}", shell_quote(&context.base_url)),
    ];
    if let Some(model) = model {
        lines.push(format!("aider --model {}", shell_quote(model)));
    }
    lines.join("\n")
}

pub fn build_codex_toml_snippet(
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    Ok(client_config::render_codex_toml(&context.base_url, model)?)
}

pub fn build_codex_toml_snippet_with_catalog(
    context: &SnippetContext,
    model: Option<&str>,
    catalog_path: Option<&str>,
) -> Result<String, IntegrationError> {
    Ok(client_config::render_codex_toml_with_catalog(
        &context.base_url,
        model,
        catalog_path,
    )?)
}

/// Render a current Codex model catalog from the provider-neutral projection.
///
/// Thin adapter over [`client_config::build_codex_catalog_json`]; the
/// portable crate owns deterministic ordering, bounds, sanitization, and the
/// strict-parser contract. The catalog must never carry credentials.
pub fn build_codex_catalog_json(context: &SnippetContext) -> Result<String, IntegrationError> {
    let projections = project_snippet_models(context);
    let rendered =
        client_config::build_codex_catalog_json(&projections).map_err(|error| match error {
            client_config::ClientConfigError::CatalogTooLarge { count } => {
                IntegrationError::CatalogTooLarge { count }
            }
            client_config::ClientConfigError::DocumentTooLarge => IntegrationError::TooLarge,
            other => IntegrationError::ClientConfig(other),
        })?;
    // The catalog must never carry credentials or raw source metadata.
    if let SnippetCredential::Resolved(key) = &context.credential {
        debug_assert!(!rendered.contains(key));
    }
    Ok(rendered)
}

/// Validate that a generated catalog meets the strict-parser contract.
///
/// Thin adapter over [`client_config::validate_codex_catalog_json`].
pub fn validate_codex_catalog_json(
    catalog_json: &str,
    api_key: &str,
) -> Result<usize, IntegrationError> {
    Ok(client_config::validate_codex_catalog_json(
        catalog_json,
        api_key,
    )?)
}

fn build_claude_code_json(context: &SnippetContext) -> Result<String, IntegrationError> {
    Ok(format!(
        "{{\n  \"api_key\": {},\n  \"base_url\": {}\n}}",
        json_string(context.credential.rendered_value())?,
        json_string(&context.base_url)?,
    ))
}

fn build_qwen_code_provider_snippet(
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    let mut provider = BTreeMap::from([
        (
            "api_key",
            Value::String(context.credential.rendered_value().to_owned()),
        ),
        ("base_url", Value::String(context.base_url.clone())),
        ("name", Value::String("EggPool".to_owned())),
        ("type", Value::String("openai".to_owned())),
    ]);
    if let Some(model) = model {
        provider.insert("model", Value::String(model.to_owned()));
    }
    Ok(serde_json::to_string_pretty(&provider)?)
}

fn build_kilo_snippet(
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    let mut models = BTreeMap::new();
    for entry in &context.models {
        let mut model_entry: BTreeMap<String, Value> = BTreeMap::new();
        if let Some(value) = entry.limits.context_tokens.filter(|value| *value > 0) {
            model_entry.insert("context_length".to_owned(), json!(value));
        }
        models.insert(
            entry.model_id.clone(),
            Value::Object(model_entry.into_iter().collect()),
        );
    }
    if let Some(model) = model {
        models
            .entry(model.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    let provider = BTreeMap::from([
        ("apiBase", Value::String(context.base_url.clone())),
        (
            "apiKey",
            Value::String(context.credential.rendered_value().to_owned()),
        ),
        ("models", serde_json::to_value(models)?),
        ("name", Value::String("EggPool".to_owned())),
    ]);
    Ok(serde_json::to_string_pretty(&BTreeMap::from([(
        "openai_compatible",
        serde_json::to_value(provider)?,
    )]))?)
}

fn build_continue_yaml_snippet(context: &SnippetContext, model: Option<&str>) -> String {
    let mut lines = vec![
        "models:".to_owned(),
        format!("  - title: {}", yaml_string("EggPool")),
        format!("    provider: {}", yaml_string("openai")),
    ];
    if let Some(model) =
        model.or_else(|| (context.models.len() == 1).then(|| context.models[0].model_id.as_str()))
    {
        lines.push(format!("    model: {}", yaml_string(model)));
    }
    lines.extend([
        format!("    apiBase: {}", yaml_string(&context.base_url)),
        format!(
            "    apiKey: {}",
            yaml_string(context.credential.rendered_value())
        ),
    ]);
    lines.join("\n")
}

fn build_cline_snippet(
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    let mut profile = BTreeMap::from([
        ("apiProvider", Value::String("openai-compatible".to_owned())),
        (
            "openAiApiKey",
            Value::String(context.credential.rendered_value().to_owned()),
        ),
        ("openAiBaseUrl", Value::String(context.base_url.clone())),
    ]);
    if let Some(model) =
        model.or_else(|| (context.models.len() == 1).then(|| context.models[0].model_id.as_str()))
    {
        profile.insert("openAiModelId", Value::String(model.to_owned()));
    }
    Ok(serde_json::to_string_pretty(&profile)?)
}

fn build_roo_code_snippet(
    context: &SnippetContext,
    model: Option<&str>,
) -> Result<String, IntegrationError> {
    build_cline_snippet(context, model)
}

fn build_goose_env_snippet(context: &SnippetContext, model: Option<&str>) -> String {
    let mut lines = vec![
        format!(
            "export GOOSE_PROVIDER__BASE_URL={}",
            shell_quote(&context.base_url)
        ),
        format!(
            "export GOOSE_PROVIDER__API_KEY={}",
            shell_quote(context.credential.rendered_value())
        ),
    ];
    if let Some(model) = model {
        lines.push(format!(
            "export GOOSE_PROVIDER__MODEL={}",
            shell_quote(model)
        ));
    }
    lines.join("\n")
}

fn build_openhands_env_snippet(context: &SnippetContext, model: Option<&str>) -> String {
    let mut lines = vec![
        format!("export LLM_BASE_URL={}", shell_quote(&context.base_url)),
        format!(
            "export LLM_API_KEY={}",
            shell_quote(context.credential.rendered_value())
        ),
    ];
    if let Some(model) = model {
        lines.push(format!("export LLM_MODEL={}", shell_quote(model)));
    }
    lines.join("\n")
}

fn build_opencode_config_json(context: &SnippetContext) -> Result<String, IntegrationError> {
    let projections = project_snippet_models(context);
    Ok(client_config::render_opencode_config(
        &context.base_url,
        &projections,
    )?)
}

// ---------------------------------------------------------------------------
// Managed client lifecycle
// ---------------------------------------------------------------------------

/// Lifecycle actions shared by managed Codex/OpenCode installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleAction {
    Check,
    Apply,
    Sync,
    Remove,
    DryRun,
}

#[derive(Debug, Clone)]
pub struct LifecycleOptions {
    pub action: LifecycleAction,
    pub dry_run: bool,
    pub force: bool,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleReport {
    pub target: String,
    pub action: String,
    pub up_to_date: bool,
    pub changed: bool,
    pub messages: Vec<String>,
    pub diff: Option<String>,
}

impl LifecycleReport {
    fn new(target: &str, action: LifecycleAction, dry_run: bool) -> Self {
        let action_name = match (action, dry_run) {
            (_, true) if action != LifecycleAction::Check => {
                format!("{} --dry-run", action_name(action))
            }
            _ => action_name(action).to_owned(),
        };
        Self {
            target: target.to_owned(),
            action: action_name,
            up_to_date: true,
            changed: false,
            messages: Vec::new(),
            diff: None,
        }
    }
}

fn action_name(action: LifecycleAction) -> &'static str {
    match action {
        LifecycleAction::Check => "check",
        LifecycleAction::Apply => "apply",
        LifecycleAction::Sync => "sync",
        LifecycleAction::Remove => "remove",
        LifecycleAction::DryRun => "dry-run",
    }
}

type OwnershipManifest = client_config::OwnershipManifest;

fn sha256_hex(bytes: &[u8]) -> String {
    client_config::sha256_hex(bytes)
}

/// Resolve the EggPool-owned state directory for integration artifacts.
pub fn integration_state_dir() -> PathBuf {
    crate::operations::paths::RuntimePaths::resolve()
        .state_dir
        .join("integrations")
}

pub fn codex_catalog_path_for_state(state_dir: &Path) -> PathBuf {
    state_dir.join("codex").join("eggpool-codex-models.json")
}

pub fn codex_manifest_path_for_state(state_dir: &Path) -> PathBuf {
    state_dir.join("codex").join("manifest.json")
}

pub fn opencode_manifest_path_for_state(state_dir: &Path) -> PathBuf {
    state_dir.join("opencode").join("manifest.json")
}

/// Resolve the Codex client config path, respecting `CODEX_HOME`.
pub fn codex_config_path() -> PathBuf {
    if let Some(home) = env::var_os("CODEX_HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join("config.toml");
    }
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".codex").join("config.toml")
}

/// Resolve the OpenCode client config path.
///
/// Uses `OPENCODE_CONFIG` when set, otherwise platform conventions: Windows
/// uses `%APPDATA%` (never Unix-only `$HOME/.config` assumptions); other
/// systems honor `XDG_CONFIG_HOME` with a `~/.config` fallback. Mirrors the
/// receiving-machine resolver in `eggpool-connect` (`paths.rs`).
pub fn opencode_config_path() -> PathBuf {
    let custom = env::var_os("OPENCODE_CONFIG").map(PathBuf::from);
    let home = env::var_os("HOME").map(PathBuf::from);
    let xdg = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let appdata = env::var_os("APPDATA").map(PathBuf::from);
    resolve_opencode_config_path(cfg!(windows), custom, home, xdg, appdata)
}

/// Pure OpenCode path resolver for deterministic cross-platform tests.
fn resolve_opencode_config_path(
    is_windows: bool,
    custom: Option<PathBuf>,
    home: Option<PathBuf>,
    xdg: Option<PathBuf>,
    appdata: Option<PathBuf>,
) -> PathBuf {
    if let Some(custom) = custom
        && !custom.as_os_str().is_empty()
    {
        return custom;
    }
    if is_windows {
        if let Some(dir) = appdata
            && !dir.as_os_str().is_empty()
        {
            return dir.join("opencode").join("opencode.json");
        }
    } else if let Some(dir) = xdg
        && !dir.as_os_str().is_empty()
    {
        return dir.join("opencode").join("opencode.json");
    }
    home.unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("opencode")
        .join("opencode.json")
}

fn load_manifest(path: &Path) -> Option<OwnershipManifest> {
    let bytes = fs::read(path).ok()?;
    if crate::request::admission::check_json_depth_bytes(&bytes).is_err() {
        return None;
    }
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    if crate::request::admission::validate_value_depth(&value, 0).is_err() {
        return None;
    }
    serde_json::from_value(value).ok()
}

fn save_manifest(path: &Path, manifest: &OwnershipManifest) -> Result<(), IntegrationError> {
    let bytes = serde_json::to_vec_pretty(manifest)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(IntegrationError::Io)?;
    }
    atomic_write(path, &bytes, None)?;
    Ok(())
}

type CodexPrevious = client_config::codex::CodexPrevious;

fn apply_codex_text_mutation(
    existing: &str,
    base_url: &str,
    catalog_path: &str,
    model: Option<&str>,
    manage_model: bool,
) -> (String, CodexPrevious) {
    client_config::apply_codex_text_mutation(existing, base_url, catalog_path, model, manage_model)
}

fn remove_codex_owned_text(existing: &str, previous: &CodexPrevious, owned_model: bool) -> String {
    client_config::remove_codex_owned_text(existing, previous, owned_model)
}

fn codex_expected_snippet(
    context: &SnippetContext,
    model: Option<&str>,
    catalog_path: &Path,
) -> Result<String, IntegrationError> {
    build_codex_toml_snippet_with_catalog(context, model, Some(&catalog_path.to_string_lossy()))
}

/// Semantic owned-field drift decision for Codex.
///
/// Returns true when a config that changed since EggPool's last write is
/// still safe to converge: either the owned fields match the last-written
/// snapshot (only unrelated settings changed) or they already match the
/// desired state (idempotent re-run). Anything else is owned drift.
fn codex_semantic_current(
    existing_text: &str,
    manifest: &OwnershipManifest,
    desired_base_url: &str,
    catalog_path: &Path,
    options_model: Option<&str>,
) -> bool {
    let catalog_str = catalog_path.to_string_lossy();
    let owns_model = manifest.owned_fields.contains(&"model".to_owned());
    // Last-written snapshot. Legacy manifests predate `applied_model`, so the
    // model check is skipped for them (provider fields still decide).
    let last_model = if owns_model {
        match &manifest.applied_model {
            Some(applied) => client_config::CodexModelExpectation::Managed(Some(applied)),
            None => client_config::CodexModelExpectation::ManagedUnknown,
        }
    } else {
        client_config::CodexModelExpectation::UserOwned
    };
    if client_config::codex_owned_matches(
        existing_text,
        &manifest.base_url,
        &catalog_str,
        last_model,
    ) {
        return true;
    }
    // Already converged to the desired state. The mutator only touches root
    // `model` when this run explicitly manages one, so unmanaged runs skip
    // the model check (preservation is safe).
    let desired_model = if options_model.is_some() {
        client_config::CodexModelExpectation::Managed(options_model)
    } else {
        client_config::CodexModelExpectation::UserOwned
    };
    client_config::codex_owned_matches(existing_text, desired_base_url, &catalog_str, desired_model)
}

fn check_codex_state(
    config_text: &str,
    context: &IntegrationContext,
    model: Option<&str>,
    manage_model: bool,
    catalog_path: &Path,
    catalog_json: &str,
) -> Vec<String> {
    // Filesystem observations stay in the adapter; pure TOML policy lives in
    // the portable crate.
    let catalog_exists = catalog_path.exists();
    let catalog_current = fs::read_to_string(catalog_path).ok().as_deref() == Some(catalog_json);
    client_config::check_codex_state(client_config::CodexStateCheck {
        config_text,
        base_url: &context.base_url,
        api_key: &context.api_key,
        model,
        manage_model,
        catalog_path: &catalog_path.to_string_lossy(),
        catalog_exists,
        catalog_current,
    })
}

/// Run the managed Codex lifecycle.
///
/// `state_dir` and `config_path` are injectable for deterministic tests;
/// pass `None` to use the XDG/`CODEX_HOME` resolution.
pub fn codex_lifecycle(
    context: &IntegrationContext,
    options: &LifecycleOptions,
    state_dir: Option<&Path>,
    config_path_override: Option<&Path>,
) -> Result<LifecycleReport, IntegrationError> {
    let default_state = integration_state_dir();
    let state_dir = state_dir.unwrap_or(&default_state);
    let default_config = codex_config_path();
    let config_path = config_path_override.unwrap_or(&default_config);
    let catalog_path = codex_catalog_path_for_state(state_dir);
    let manifest_path = codex_manifest_path_for_state(state_dir);

    let snippet_context = context.snippet_context();
    let catalog_json = build_codex_catalog_json(&snippet_context)?;
    validate_codex_catalog_json(&catalog_json, &context.api_key)?;
    let manage_model = options.model.is_some();
    let expected_snippet =
        codex_expected_snippet(&snippet_context, options.model.as_deref(), &catalog_path)?;

    let existing_text = fs::read_to_string(config_path).unwrap_or_default();
    let manifest = load_manifest(&manifest_path);

    let mut report = LifecycleReport::new("codex", options.action, options.dry_run);

    // Drift detection: if EggPool previously wrote this config and the file
    // changed since, compare EggPool-owned fields semantically. Edits to
    // unrelated settings are safe to preserve; only owned-field drift (or an
    // unreadable state) refuses without --force.
    if matches!(
        options.action,
        LifecycleAction::Apply | LifecycleAction::Sync | LifecycleAction::Remove
    ) && !options.dry_run
        && let Some(manifest) = &manifest
        && manifest.client_config_path == config_path
    {
        let current_hash = sha256_hex(existing_text.as_bytes());
        if current_hash != manifest.post_edit_hash
            && !options.force
            && !codex_semantic_current(
                &existing_text,
                manifest,
                &context.base_url,
                &catalog_path,
                options.model.as_deref(),
            )
        {
            return Err(IntegrationError::Drift {
                detail: format!(
                    "EggPool-owned Codex fields in {} changed since EggPool's last write; refusing to overwrite without --force",
                    config_path.display()
                ),
            });
        }
    }

    match options.action {
        LifecycleAction::Check => {
            let issues = check_codex_state(
                &existing_text,
                context,
                options.model.as_deref(),
                manage_model
                    || manifest.as_ref().is_some_and(|manifest| {
                        manifest.owned_fields.contains(&"model".to_owned())
                    }),
                &catalog_path,
                &catalog_json,
            );
            if issues.is_empty() {
                report.messages.push(format!(
                    "Codex config {} and catalog {} are current.",
                    config_path.display(),
                    catalog_path.display()
                ));
            } else {
                report.up_to_date = false;
                for issue in &issues {
                    report.messages.push(format!("drift: {issue}"));
                }
                report.diff = Some(expected_snippet);
            }
            Ok(report)
        }
        LifecycleAction::DryRun => {
            let (proposed, _) = apply_codex_text_mutation(
                &existing_text,
                &context.base_url,
                &catalog_path.to_string_lossy(),
                options.model.as_deref(),
                manage_model,
            );
            report.diff = Some(proposed.clone());
            report.messages.push(format!(
                "Would write catalog {} ({} bytes, {} models).",
                catalog_path.display(),
                catalog_json.len(),
                project_context_models(context).len()
            ));
            report.messages.push(format!(
                "Would update Codex config {}.",
                config_path.display()
            ));
            report.up_to_date = existing_text == proposed
                && catalog_path.exists()
                && fs::read_to_string(&catalog_path).ok().as_deref() == Some(&catalog_json);
            Ok(report)
        }
        LifecycleAction::Apply | LifecycleAction::Sync => {
            let (proposed, previous) = apply_codex_text_mutation(
                &existing_text,
                &context.base_url,
                &catalog_path.to_string_lossy(),
                options.model.as_deref(),
                manage_model,
            );
            if options.dry_run {
                report.diff = Some(proposed);
                report
                    .messages
                    .push("Dry run: no files written.".to_owned());
                return Ok(report);
            }
            let catalog_changed =
                fs::read_to_string(&catalog_path).ok().as_deref() != Some(&catalog_json);
            let config_changed = existing_text != proposed;
            if let Some(parent) = catalog_path.parent() {
                fs::create_dir_all(parent).map_err(IntegrationError::Io)?;
            }
            atomic_write(&catalog_path, catalog_json.as_bytes(), None)?;
            if config_changed {
                if let Some(parent) = config_path.parent() {
                    fs::create_dir_all(parent).map_err(IntegrationError::Io)?;
                }
                atomic_write(config_path, proposed.as_bytes(), None)?;
            }
            let mut owned_fields = vec![
                "model_provider".to_owned(),
                "model_catalog_json".to_owned(),
                "model_providers.eggpool".to_owned(),
            ];
            if manage_model
                || manifest
                    .as_ref()
                    .is_some_and(|manifest| manifest.owned_fields.contains(&"model".to_owned()))
            {
                owned_fields.push("model".to_owned());
            }
            let mut previous_values = manifest
                .as_ref()
                .map(|manifest| manifest.previous_values.clone())
                .unwrap_or_default();
            // Only capture pre-EggPool values on first ownership; later syncs
            // preserve the original restoration evidence.
            if manifest.is_none() {
                if let Some(value) = previous.model_provider {
                    previous_values.insert("model_provider".to_owned(), Value::String(value));
                }
                if let Some(value) = previous.model_catalog_json {
                    previous_values.insert("model_catalog_json".to_owned(), Value::String(value));
                }
                if let Some(value) = previous.model {
                    previous_values.insert("model".to_owned(), Value::String(value));
                }
                // A pre-existing provider table is restored exactly on
                // remove rather than blindly deleted.
                if let Some(table) = previous.provider_table {
                    previous_values.insert(
                        "model_providers.eggpool".to_owned(),
                        Value::String(table.join("\n")),
                    );
                }
            }
            let manifest = OwnershipManifest {
                schema_version: INTEGRATION_SCHEMA_VERSION,
                eggpool_version: crate::version::PACKAGE_VERSION.to_owned(),
                target: "codex".to_owned(),
                client_config_path: config_path.to_owned(),
                pre_edit_hash: manifest
                    .as_ref()
                    .map(|manifest| manifest.pre_edit_hash.clone())
                    .unwrap_or_else(|| sha256_hex(existing_text.as_bytes())),
                post_edit_hash: sha256_hex(proposed.as_bytes()),
                owned_fields,
                previous_values,
                applied_model: options.model.clone().or_else(|| {
                    manifest
                        .as_ref()
                        .and_then(|manifest| manifest.applied_model.clone())
                }),
                generated_catalog_path: Some(catalog_path.clone()),
                generated_catalog_hash: Some(sha256_hex(catalog_json.as_bytes())),
                base_url: context.base_url.clone(),
            };
            save_manifest(&manifest_path, &manifest)?;
            report.changed = catalog_changed || config_changed;
            report.up_to_date = true;
            if config_changed {
                report
                    .messages
                    .push(format!("Updated Codex config {}.", config_path.display()));
            }
            if catalog_changed {
                report
                    .messages
                    .push(format!("Wrote Codex catalog {}.", catalog_path.display()));
            }
            if !report.changed {
                report
                    .messages
                    .push("Codex config and catalog already current.".to_owned());
            }
            report.messages.push(
                "Set EGGPOOL_API_KEY to the user's personal token in the environment used to launch Codex.".to_owned(),
            );
            Ok(report)
        }
        LifecycleAction::Remove => {
            let Some(manifest) = manifest else {
                report
                    .messages
                    .push("No EggPool-owned Codex state to remove.".to_owned());
                return Ok(report);
            };
            if manifest.client_config_path != config_path {
                return Err(IntegrationError::Drift {
                    detail: "Codex ownership manifest points at a different config path".to_owned(),
                });
            }
            if options.dry_run {
                report.diff = Some(format!(
                    "Would remove catalog {} and restore owned Codex fields in {}.",
                    catalog_path.display(),
                    config_path.display()
                ));
                return Ok(report);
            }
            let previous = CodexPrevious {
                model_provider: manifest
                    .previous_values
                    .get("model_provider")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                model_catalog_json: manifest
                    .previous_values
                    .get("model_catalog_json")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                model: manifest
                    .previous_values
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                provider_table: manifest
                    .previous_values
                    .get("model_providers.eggpool")
                    .and_then(Value::as_str)
                    .map(|table| table.lines().map(str::to_owned).collect()),
            };
            let owned_model = manifest.owned_fields.contains(&"model".to_owned());
            let restored = remove_codex_owned_text(&existing_text, &previous, owned_model);
            if restored != existing_text && !existing_text.is_empty() {
                atomic_write(config_path, restored.as_bytes(), None)?;
                report.changed = true;
                report.messages.push(format!(
                    "Restored owned fields in {}.",
                    config_path.display()
                ));
            } else if existing_text.is_empty() {
                report
                    .messages
                    .push("Codex config already absent.".to_owned());
            } else {
                report
                    .messages
                    .push("No owned Codex fields to restore.".to_owned());
            }
            if catalog_path.exists() {
                fs::remove_file(&catalog_path).map_err(IntegrationError::Io)?;
                report.changed = true;
                report.messages.push(format!(
                    "Removed generated catalog {}.",
                    catalog_path.display()
                ));
            }
            if manifest_path.exists() {
                fs::remove_file(&manifest_path).map_err(IntegrationError::Io)?;
            }
            Ok(report)
        }
    }
}

/// Expected owned OpenCode provider value for an explicit variant.
fn opencode_expected_provider_for(
    variant: client_config::ClientSchemaVariant,
    context: &IntegrationContext,
) -> Result<Value, IntegrationError> {
    let projections = project_context_models(context);
    Ok(client_config::expected_opencode_provider_for(
        variant,
        &context.base_url,
        &projections,
    )?)
}

/// Semantic owned-entry drift decision for OpenCode.
///
/// Returns true when a config that changed since EggPool's last write is
/// still safe to converge: the owned entry is absent (fresh provider),
/// already equals the desired value, or differs only by model revision
/// (same runtime/auth/endpoint identity). Anything else is owned drift.
fn opencode_semantic_current(
    existing: &Value,
    variant: client_config::ClientSchemaVariant,
    expected: &Value,
) -> bool {
    match client_config::current_owned_entry(existing, variant) {
        None => true,
        Some(current) => {
            current == expected
                || client_config::owned_entry_allows_sync(current, expected, variant)
        }
    }
}

fn opencode_variant_label(variant: client_config::ClientSchemaVariant) -> &'static str {
    match variant {
        client_config::ClientSchemaVariant::OpencodeV2 => "providers.eggpool (V2)",
        _ => "provider.eggpool (V1)",
    }
}

/// Run the managed OpenCode lifecycle.
///
/// OpenCode configs are JSONC (comments plus trailing commas). All mutations
/// go through the portable trivia-preserving editor: comments, indentation,
/// ordering, unrelated providers, and nested settings survive apply/sync and
/// remove. Both schema variants are supported — V1 (`provider`) and V2
/// (`providers`) — selected shape-first from the existing document (V1
/// default for empty files, preserving historical behavior).
pub fn opencode_lifecycle(
    context: &IntegrationContext,
    options: &LifecycleOptions,
    state_dir: Option<&Path>,
    config_path_override: Option<&Path>,
) -> Result<LifecycleReport, IntegrationError> {
    let default_state = integration_state_dir();
    let state_dir = state_dir.unwrap_or(&default_state);
    let default_config = opencode_config_path();
    let config_path = config_path_override.unwrap_or(&default_config);
    let manifest_path = opencode_manifest_path_for_state(state_dir);

    let mut report = LifecycleReport::new("opencode", options.action, options.dry_run);
    let existing_raw = fs::read_to_string(config_path).unwrap_or_default();
    let manifest = load_manifest(&manifest_path);
    let existing_trivia_only = client_config::jsonc::is_trivia_only(&existing_raw).unwrap_or(false);

    // Same-host lifecycle has no client-version probe, so variant selection
    // is shape-first with the qualified V1 default (see
    // `select_opencode_variant`). Ambiguous or unparseable documents fail
    // closed with a bounded location before any mutation.
    let select_variant = |existing: &str| {
        client_config::select_opencode_variant(existing, None).map_err(|error| match error {
            client_config::ClientConfigError::UnsafeRewrite { detail } => {
                IntegrationError::UnsafeRewrite {
                    path: config_path.to_owned(),
                    detail,
                }
            }
            other => IntegrationError::ClientConfig(other),
        })
    };

    if matches!(
        options.action,
        LifecycleAction::Apply | LifecycleAction::Sync | LifecycleAction::Remove
    ) && !options.dry_run
        && let Some(manifest) = &manifest
        && manifest.client_config_path == config_path
    {
        let current_hash = sha256_hex(existing_raw.as_bytes());
        if current_hash != manifest.post_edit_hash && !options.force && !existing_trivia_only {
            let variant = select_variant(&existing_raw)?;
            let expected = opencode_expected_provider_for(variant, context)?;
            let existing = client_config::jsonc::parse_value(&existing_raw).map_err(|error| {
                IntegrationError::UnsafeRewrite {
                    path: config_path.to_owned(),
                    detail: error.detail(),
                }
            })?;
            if !opencode_semantic_current(&existing, variant, &expected) {
                return Err(IntegrationError::Drift {
                    detail: format!(
                        "EggPool-owned OpenCode entry in {} changed since EggPool's last write; refusing to overwrite without --force",
                        config_path.display()
                    ),
                });
            }
        }
    }

    match options.action {
        LifecycleAction::Check => {
            if existing_trivia_only {
                report.up_to_date = false;
                report.messages.push(if existing_raw.trim().is_empty() {
                    format!(
                        "OpenCode config {} is missing; apply would create it.",
                        config_path.display()
                    )
                } else {
                    format!(
                        "OpenCode config {} has no JSON object; apply would create it.",
                        config_path.display()
                    )
                });
                return Ok(report);
            }
            let variant = select_variant(&existing_raw)?;
            let expected = opencode_expected_provider_for(variant, context)?;
            let existing = client_config::jsonc::parse_value(&existing_raw).map_err(|_| {
                IntegrationError::Drift {
                    detail: "OpenCode config is not valid JSONC".to_owned(),
                }
            })?;
            let current = client_config::current_owned_entry(&existing, variant);
            if current == Some(&expected) {
                report.messages.push(format!(
                    "OpenCode config {} is current ({}).",
                    config_path.display(),
                    opencode_variant_label(variant)
                ));
            } else {
                report.up_to_date = false;
                report.messages.push(format!(
                    "OpenCode {} entry differs.",
                    opencode_variant_label(variant)
                ));
                report.diff = Some(serde_json::to_string_pretty(&expected)?);
            }
            Ok(report)
        }
        LifecycleAction::DryRun => {
            let variant = select_variant(&existing_raw)?;
            let expected = opencode_expected_provider_for(variant, context)?;
            let mutation =
                client_config::apply_opencode_document(&existing_raw, variant, &expected)?;
            report.diff = Some(mutation.text);
            report.messages.push(format!(
                "Would converge OpenCode {} entry in {}.",
                opencode_variant_label(variant),
                config_path.display()
            ));
            Ok(report)
        }
        LifecycleAction::Apply | LifecycleAction::Sync => {
            let variant = select_variant(&existing_raw)?;
            let expected = opencode_expected_provider_for(variant, context)?;
            let mutation =
                client_config::apply_opencode_document(&existing_raw, variant, &expected).map_err(
                    |error| match error {
                        client_config::ClientConfigError::UnsafeRewrite { detail } => {
                            IntegrationError::UnsafeRewrite {
                                path: config_path.to_owned(),
                                detail,
                            }
                        }
                        other => IntegrationError::ClientConfig(other),
                    },
                )?;
            let proposed = mutation.text;
            if options.dry_run {
                report.diff = Some(proposed);
                report
                    .messages
                    .push("Dry run: no files written.".to_owned());
                return Ok(report);
            }
            if existing_raw == proposed {
                report.messages.push(format!(
                    "OpenCode config {} already current.",
                    config_path.display()
                ));
                return Ok(report);
            }
            if let Some(parent) = config_path.parent() {
                fs::create_dir_all(parent).map_err(IntegrationError::Io)?;
            }
            atomic_write(config_path, proposed.as_bytes(), None)?;
            let owned_path = client_config::owned_path_for(variant).to_owned();
            // Only capture pre-EggPool values on first ownership; later
            // syncs preserve the original restoration evidence.
            let mut previous_values = manifest
                .as_ref()
                .map(|manifest| manifest.previous_values.clone())
                .unwrap_or_default();
            if manifest.is_none()
                && let Some(raw) = mutation.previous_raw
            {
                previous_values.insert(owned_path.clone(), Value::String(raw));
            }
            let manifest = OwnershipManifest {
                schema_version: INTEGRATION_SCHEMA_VERSION,
                eggpool_version: crate::version::PACKAGE_VERSION.to_owned(),
                target: "opencode".to_owned(),
                client_config_path: config_path.to_owned(),
                pre_edit_hash: manifest
                    .as_ref()
                    .map(|manifest| manifest.pre_edit_hash.clone())
                    .unwrap_or_else(|| sha256_hex(existing_raw.as_bytes())),
                post_edit_hash: sha256_hex(proposed.as_bytes()),
                owned_fields: vec![owned_path],
                previous_values,
                applied_model: None,
                generated_catalog_path: None,
                generated_catalog_hash: None,
                base_url: context.base_url.clone(),
            };
            save_manifest(&manifest_path, &manifest)?;
            report.changed = true;
            report.up_to_date = true;
            report.messages.push(format!(
                "Updated OpenCode config {}.",
                config_path.display()
            ));
            report
                .messages
                .push("Set EGGPOOL_API_KEY in the environment used to launch OpenCode.".to_owned());
            Ok(report)
        }
        LifecycleAction::Remove => {
            let Some(manifest) = manifest else {
                report
                    .messages
                    .push("No EggPool-owned OpenCode state to remove.".to_owned());
                return Ok(report);
            };
            if manifest.client_config_path != config_path {
                return Err(IntegrationError::Drift {
                    detail: "OpenCode ownership manifest points at a different config path"
                        .to_owned(),
                });
            }
            if existing_trivia_only {
                if manifest_path.exists() {
                    fs::remove_file(&manifest_path).map_err(IntegrationError::Io)?;
                }
                report.messages.push(if existing_raw.trim().is_empty() {
                    "OpenCode config already absent.".to_owned()
                } else {
                    "OpenCode config has no provider entry.".to_owned()
                });
                return Ok(report);
            }
            let variant = select_variant(&existing_raw)?;
            let owned_path = client_config::owned_path_for(variant);
            let previous_raw = manifest
                .previous_values
                .get(owned_path)
                .and_then(Value::as_str);
            // Without a capture, only remove an entry that still looks like
            // ours (or a safe revision refresh of it); otherwise refuse.
            if previous_raw.is_none() && !options.force {
                let expected = opencode_expected_provider_for(variant, context)?;
                let existing =
                    client_config::jsonc::parse_value(&existing_raw).map_err(|error| {
                        IntegrationError::UnsafeRewrite {
                            path: config_path.to_owned(),
                            detail: error.detail(),
                        }
                    })?;
                let current = client_config::current_owned_entry(&existing, variant);
                let ours = current.is_some_and(|entry| {
                    client_config::looks_like_eggpool_entry(entry, variant)
                        && (entry == &expected
                            || client_config::owned_entry_allows_sync(entry, &expected, variant))
                });
                if !ours {
                    return Err(IntegrationError::Drift {
                        detail: "EggPool-owned OpenCode entry changed externally; refusing automatic remove. Use `restore` or --force".to_owned(),
                    });
                }
            }
            let proposed =
                client_config::remove_opencode_document(&existing_raw, variant, previous_raw)
                    .map_err(|error| match error {
                        client_config::ClientConfigError::UnsafeRewrite { detail } => {
                            IntegrationError::UnsafeRewrite {
                                path: config_path.to_owned(),
                                detail,
                            }
                        }
                        other => IntegrationError::ClientConfig(other),
                    })?;
            if options.dry_run {
                report.diff = Some(proposed);
                return Ok(report);
            }
            atomic_write(config_path, proposed.as_bytes(), None)?;
            if manifest_path.exists() {
                fs::remove_file(&manifest_path).map_err(IntegrationError::Io)?;
            }
            report.changed = true;
            report.messages.push(format!(
                "Removed EggPool provider from {}.",
                config_path.display()
            ));
            Ok(report)
        }
    }
}

async fn load_catalog_models(
    config: &Config,
    config_path: Option<&Path>,
) -> Result<
    (
        Vec<IntegrationModel>,
        Option<crate::db::routing_policy::ExposureMode>,
    ),
    IntegrationError,
> {
    let database = Database::open(crate::db::DatabaseConfig::from_config_near(
        &config.database,
        config_path,
    ))
    .await?;
    // Best effort: a read-only export may run without a migrated database, in
    // which case the legacy `collapse_models` fallback applies.
    let exposure = crate::routing_policy::RoutingPolicyService::new(database.clone())
        .snapshot()
        .await
        .ok()
        .map(|snapshot| snapshot.exposure_mode());
    let result = read_catalog_models(&database, config, exposure).await;
    let close = database.close().await;
    match (result, close) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error.into()),
        (Ok(models), Ok(())) => Ok((models, exposure)),
    }
}

/// Project persisted catalog facts onto the portable client model shape.
///
/// The effective exposure mode is the single authority for the id shape:
/// `Consolidated` emits canonical ids and `Separate` emits `model/provider`
/// ids. `None` means no policy snapshot is available (for example a missing
/// database in a read-only export), where the legacy `models.collapse_models`
/// setting remains the fallback.
/// Whether the projection emits `model/provider` ids.
///
/// The effective exposure mode decides; `models.collapse_models` is only the
/// pre-policy fallback when no snapshot is available.
fn projection_is_separate(
    config: &Config,
    exposure: Option<crate::db::routing_policy::ExposureMode>,
) -> bool {
    match exposure {
        Some(crate::db::routing_policy::ExposureMode::Separate) => true,
        Some(crate::db::routing_policy::ExposureMode::Consolidated) => false,
        None => !config.models.collapse_models,
    }
}

async fn read_catalog_models(
    database: &Database,
    config: &Config,
    exposure: Option<crate::db::routing_policy::ExposureMode>,
) -> Result<Vec<IntegrationModel>, IntegrationError> {
    let catalog = CatalogRepository::new(database);
    let globals = catalog.list_models().await?;
    let providers = catalog.list_provider_models().await?;
    let supports = catalog.list_account_model_support().await?;
    let accounts = AccountRepository::new(database).list_all().await?;
    let enabled_accounts: BTreeMap<i64, String> = accounts
        .into_iter()
        .filter(|account| account.enabled)
        .map(|account| (account.id, account.provider_id))
        .collect();
    let active_pairs: BTreeSet<(String, String)> = supports
        .into_iter()
        .filter(|support| support.enabled)
        .filter_map(|support| {
            enabled_accounts
                .get(&support.account_id)
                .map(|provider| (support.model_id, provider.clone()))
        })
        .collect();
    let separate = projection_is_separate(config, exposure);
    let mut models = if separate {
        let selected = providers
            .iter()
            .filter(|row| supported_protocol(row.protocol.as_deref().unwrap_or_default()))
            .filter(|row| {
                active_pairs.is_empty()
                    || active_pairs.contains(&(row.model_id.clone(), row.provider_id.clone()))
            })
            .map(|row| model_from_provider(row, config))
            .collect::<Vec<_>>();
        if selected.is_empty() {
            providers
                .iter()
                .filter(|row| supported_protocol(row.protocol.as_deref().unwrap_or_default()))
                .map(|row| model_from_provider(row, config))
                .collect()
        } else {
            selected
        }
    } else {
        globals
            .iter()
            .filter(|row| row.model_id != DEPRECATED_MODEL_ID && supported_protocol(&row.protocol))
            .map(|row| model_from_global(row, config))
            .collect::<Vec<_>>()
    };
    merge_static_models(&mut models, config, separate);
    apply_model_overrides(&mut models, config);
    models.sort_by(|left, right| left.model_id.cmp(&right.model_id));
    Ok(models)
}

fn model_from_global(row: &CatalogModel, config: &Config) -> IntegrationModel {
    let capabilities = json_object(&row.capabilities);
    let source_metadata = json_object(&row.source_metadata);
    IntegrationModel {
        model_id: row.model_id.clone(),
        base_model_id: row.model_id.clone(),
        provider_id: None,
        display_name: display_name(&row.model_id, row.display_name.as_deref(), &source_metadata),
        limits: resolve_limits(config, None, &row.model_id, &capabilities, &source_metadata),
        capabilities,
        source_metadata,
    }
}

fn model_from_provider(row: &ProviderModelMetadata, config: &Config) -> IntegrationModel {
    let capabilities = json_object(&row.capabilities);
    let source_metadata = json_object(&row.source_metadata);
    let display = display_name(&row.model_id, row.display_name.as_deref(), &source_metadata);
    IntegrationModel {
        model_id: format!("{}/{}", row.model_id, row.provider_id),
        base_model_id: row.model_id.clone(),
        provider_id: Some(row.provider_id.clone()),
        display_name: display,
        limits: resolve_limits(
            config,
            Some(&row.provider_id),
            &row.model_id,
            &capabilities,
            &source_metadata,
        ),
        capabilities,
        source_metadata,
    }
}

fn merge_static_models(models: &mut Vec<IntegrationModel>, config: &Config, separate: bool) {
    let existing: BTreeSet<String> = models.iter().map(|model| model.model_id.clone()).collect();
    let mut seen = existing;
    for (provider_id, provider) in &config.providers {
        if !provider.accounts.iter().any(|account| account.enabled) {
            continue;
        }
        for static_model in &provider.static_models {
            let model_id = if separate {
                format!("{}/{}", static_model.id, provider_id)
            } else {
                static_model.id.clone()
            };
            if !seen.insert(model_id.clone()) {
                continue;
            }
            let mut capabilities = Map::new();
            if let Some(value) = static_model.supports_tools {
                capabilities.insert("supports_tools".to_owned(), json!(value));
            }
            if let Some(value) = static_model.supports_vision {
                capabilities.insert("supports_vision".to_owned(), json!(value));
            }
            if let Some(value) = static_model.max_context_tokens {
                capabilities.insert("max_context_tokens".to_owned(), json!(value));
            }
            if let Some(value) = static_model.max_input_tokens {
                capabilities.insert("max_input_tokens".to_owned(), json!(value));
            }
            if let Some(value) = static_model.max_output_tokens {
                capabilities.insert("max_output_tokens".to_owned(), json!(value));
            }
            let mut metadata = Map::new();
            for (key, value) in &static_model.source_metadata {
                metadata.insert(
                    key.clone(),
                    serde_json::to_value(value).unwrap_or(Value::Null),
                );
            }
            metadata.insert(
                "source".to_owned(),
                Value::String("static_config".to_owned()),
            );
            let capabilities = Value::Object(capabilities);
            let source_metadata = Value::Object(metadata);
            models.push(IntegrationModel {
                model_id,
                base_model_id: static_model.id.clone(),
                provider_id: Some(provider_id.clone()),
                display_name: static_model
                    .display_name
                    .clone()
                    .unwrap_or_else(|| static_model.id.clone()),
                limits: resolve_limits(
                    config,
                    Some(provider_id),
                    &static_model.id,
                    &capabilities,
                    &source_metadata,
                ),
                capabilities,
                source_metadata,
            });
        }
    }
}

fn apply_model_overrides(models: &mut [IntegrationModel], config: &Config) {
    for model in models {
        let override_config = model
            .provider_id
            .as_deref()
            .and_then(|provider| config.providers.get(provider))
            .and_then(|provider| provider.model_capabilities.get(&model.base_model_id))
            .or_else(|| config.model_capabilities.get(&model.base_model_id));
        let Some(override_config) = override_config else {
            continue;
        };
        let Ok(value) = serde_json::to_value(override_config) else {
            continue;
        };
        if let (Some(base), Some(overrides)) =
            (model.capabilities.as_object_mut(), value.as_object())
        {
            for (key, value) in overrides {
                if !value.is_null() {
                    base.insert(key.clone(), value.clone());
                }
            }
        }
        if override_config
            .multimodal
            .as_ref()
            .and_then(|media| media.image_input.as_ref())
            .is_some_and(|image| image.base64 == Some(true) || image.url == Some(true))
            && let Some(base) = model.capabilities.as_object_mut()
        {
            base.insert("supports_vision".to_owned(), Value::Bool(true));
        }
    }
}

fn resolve_limits(
    config: &Config,
    provider_id: Option<&str>,
    model_id: &str,
    capabilities: &Value,
    source_metadata: &Value,
) -> ModelLimits {
    let provider_override = provider_id
        .and_then(|provider| config.providers.get(provider))
        .and_then(|provider| provider.model_overrides.get(model_id));
    let global_override = config.model_overrides.get(model_id);
    ModelLimits {
        context_tokens: first_limit(
            provider_override.and_then(|value| value.max_context_tokens),
            global_override.and_then(|value| value.max_context_tokens),
            capabilities,
            source_metadata,
            &[
                "max_context_tokens",
                "context_window",
                "context_length",
                "max_position_embeddings",
            ],
        ),
        input_tokens: first_limit(
            provider_override.and_then(|value| value.max_input_tokens),
            global_override.and_then(|value| value.max_input_tokens),
            capabilities,
            source_metadata,
            &["max_input_tokens", "input_token_limit"],
        ),
        output_tokens: first_limit(
            provider_override.and_then(|value| value.max_output_tokens),
            global_override.and_then(|value| value.max_output_tokens),
            capabilities,
            source_metadata,
            &[
                "max_output_tokens",
                "output_token_limit",
                "max_completion_tokens",
            ],
        ),
    }
}

fn first_limit(
    provider: Option<u64>,
    global: Option<u64>,
    capabilities: &Value,
    metadata: &Value,
    keys: &[&str],
) -> Option<u64> {
    provider
        .or(global)
        .or_else(|| {
            keys.iter()
                .find_map(|key| positive_u64(capabilities.get(*key)))
        })
        .or_else(|| keys.iter().find_map(|key| positive_u64(metadata.get(*key))))
}

fn positive_u64(value: Option<&Value>) -> Option<u64> {
    value
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
        .or_else(|| {
            value
                .and_then(Value::as_str)
                .and_then(|value| value.trim().parse().ok())
                .filter(|value: &u64| *value > 0)
        })
}

fn json_object(raw: &str) -> Value {
    if crate::request::admission::check_json_depth_bytes(raw.as_bytes()).is_err() {
        return Value::Object(Map::new());
    }
    let value: Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) => return Value::Object(Map::new()),
    };
    if crate::request::admission::validate_value_depth(&value, 0).is_err() {
        return Value::Object(Map::new());
    }
    if value.is_object() {
        value
    } else {
        Value::Object(Map::new())
    }
}

fn display_name(model_id: &str, display_name: Option<&str>, metadata: &Value) -> String {
    display_name
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            metadata
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| model_id.to_owned())
}

fn supported_protocol(protocol: &str) -> bool {
    matches!(protocol, "openai" | "anthropic")
}

fn detect_lan_ip() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("10.255.255.255:1")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_owned())
}

fn json_string(value: &str) -> Result<String, IntegrationError> {
    Ok(serde_json::to_string(value)?)
}

fn yaml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&byte))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn write_snippet(
    path: &Path,
    snippet: &str,
    force: bool,
) -> Result<Option<PathBuf>, IntegrationError> {
    if path.exists() && !force {
        return Err(IntegrationError::OutputExists {
            path: path.to_owned(),
        });
    }
    let mut backup = None;
    let existing_mode = fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    if path.exists() {
        let existing = fs::read_to_string(path).map_err(IntegrationError::Io)?;
        let expected = format!("{snippet}\n");
        if existing != expected {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_secs());
            let stem = path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("config");
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .map_or(String::new(), |value| format!(".{value}"));
            let parent = path.parent().unwrap_or_else(|| Path::new("."));
            let mut candidate = parent.join(format!("{stem}.eggpool.bak.{timestamp}{extension}"));
            let mut suffix = 1_u32;
            while candidate.exists() {
                candidate = parent.join(format!(
                    "{stem}.eggpool.bak.{timestamp}-{suffix}{extension}"
                ));
                suffix += 1;
            }
            atomic_write(&candidate, existing.as_bytes(), None)?;
            backup = Some(candidate);
        }
    }
    atomic_write(path, format!("{snippet}\n").as_bytes(), existing_mode)?;
    Ok(backup)
}

fn atomic_write(
    path: &Path,
    bytes: &[u8],
    mode: Option<fs::Permissions>,
) -> Result<(), IntegrationError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(IntegrationError::Io)?;
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| {
            IntegrationError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "output path has no file name",
            ))
        })?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let temporary = parent.join(format!(".{name}.tmp-{}-{nonce}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary).map_err(IntegrationError::Io)?;
    let result = (|| {
        file.write_all(bytes).map_err(IntegrationError::Io)?;
        file.sync_all().map_err(IntegrationError::Io)?;
        if let Some(mode) = mode {
            fs::set_permissions(&temporary, mode).map_err(IntegrationError::Io)?;
        }
        fs::rename(&temporary, path).map_err(IntegrationError::Io)?;
        if let Ok(directory) = File::open(parent) {
            let _ = directory.sync_all();
        }
        Ok::<(), IntegrationError>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

async fn copy_to_clipboard(text: &str) -> bool {
    let commands: [(&str, &[&str]); 3] = [
        ("pbcopy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    for (program, args) in commands {
        if which(program).is_none() {
            continue;
        }
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let Some(mut stdin) = child.stdin.take() else {
            // The child is already running: kill and reap it before moving on,
            // or it becomes a zombie.
            reap_child(&mut child).await;
            continue;
        };
        let result = timeout(CLIPBOARD_TIMEOUT, async {
            stdin.write_all(text.as_bytes()).await?;
            drop(stdin);
            child.wait().await
        })
        .await;
        if matches!(result, Ok(Ok(status)) if status.success()) {
            return true;
        }
        // A timed-out or broken child (for example `EPIPE` because the helper
        // exited early) is killed *and* waited on, so no zombie survives the
        // loop.
        reap_child(&mut child).await;
    }
    false
}

async fn reap_child(child: &mut tokio::process::Child) {
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.start_kill();
    }
    let _ = child.wait().await;
}

fn which(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        // An empty `PATH` component means the current directory, which must
        // never supply a helper binary.
        .filter(|directory| !directory.as_os_str().is_empty())
        .map(|directory| directory.join(name))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(candidate: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    candidate
        .metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(candidate: &Path) -> bool {
    candidate.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> IntegrationContext {
        IntegrationContext {
            config_path: PathBuf::from("/dev/null"),
            api_key: "ep_test_key_123".to_owned(),
            base_url: "http://192.168.1.100:11300/v1".to_owned(),
            base_url_root: "http://192.168.1.100:11300".to_owned(),
            host: "192.168.1.100".to_owned(),
            port: 11300,
            models: vec![IntegrationModel {
                model_id: "gpt-4o/openai".to_owned(),
                base_model_id: "gpt-4o".to_owned(),
                provider_id: Some("openai".to_owned()),
                display_name: "GPT-4o".to_owned(),
                capabilities: Value::Object(Map::new()),
                source_metadata: Value::Object(Map::new()),
                limits: ModelLimits {
                    context_tokens: Some(128_000),
                    ..Default::default()
                },
            }],
            collapse_models: false,
            config_mutated: false,
            transcoder_mutated: false,
        }
    }

    #[test]
    fn all_parser_targets_have_renderers() {
        let context = context();
        for target in Target::ALL {
            let model = if target.requires_model() {
                Some("gpt-4o/openai")
            } else {
                None
            };
            let snippet = render_target(target, &context.snippet_context(), model)
                .unwrap_or_else(|_| panic!("{}", target.name()));
            assert!(!snippet.is_empty(), "{}", target.name());
        }
    }

    #[test]
    fn operator_rendered_output_is_byte_identical_for_all_targets() {
        let context = context();
        let snippet_context = context.snippet_context();
        let expected = [
            (
                Target::Opencode,
                r#"{
  "$schema": "https://opencode.ai/config.json",
  "provider": {
    "eggpool": {
      "npm": "@ai-sdk/openai",
      "name": "EggPool",
      "options": {
        "baseURL": "http://192.168.1.100:11300/v1",
        "apiKey": "{env:EGGPOOL_API_KEY}"
      },
      "models": {
        "gpt-4o/openai": {
          "name": "GPT-4o",
          "limit": {
            "context": 128000
          },
          "modalities": {
            "input": [
              "text"
            ],
            "output": [
              "text"
            ]
          }
        }
      }
    }
  }
}"#,
            ),
            (
                Target::ClaudeCode,
                r#"{
  "api_key": "ep_test_key_123",
  "base_url": "http://192.168.1.100:11300/v1"
}"#,
            ),
            (
                Target::Aider,
                "export OPENAI_API_KEY=ep_test_key_123\nexport OPENAI_API_BASE=http://192.168.1.100:11300/v1",
            ),
            (
                Target::Codex,
                "model_provider = \"eggpool\"\n\n[model_providers.eggpool]\nname = \"EggPool\"\nbase_url = \"http://192.168.1.100:11300/v1\"\nwire_api = \"responses\"\nsupports_websockets = false\nenv_key = \"EGGPOOL_API_KEY\"",
            ),
            (
                Target::QwenCode,
                r#"{
  "api_key": "ep_test_key_123",
  "base_url": "http://192.168.1.100:11300/v1",
  "name": "EggPool",
  "type": "openai"
}"#,
            ),
            (
                Target::Kilo,
                r#"{
  "openai_compatible": {
    "apiBase": "http://192.168.1.100:11300/v1",
    "apiKey": "ep_test_key_123",
    "models": {
      "gpt-4o/openai": {
        "context_length": 128000
      }
    },
    "name": "EggPool"
  }
}"#,
            ),
            (
                Target::Continue,
                "models:\n  - title: \"EggPool\"\n    provider: \"openai\"\n    model: \"gpt-4o/openai\"\n    apiBase: \"http://192.168.1.100:11300/v1\"\n    apiKey: \"ep_test_key_123\"",
            ),
            (
                Target::Cline,
                r#"{
  "apiProvider": "openai-compatible",
  "openAiApiKey": "ep_test_key_123",
  "openAiBaseUrl": "http://192.168.1.100:11300/v1",
  "openAiModelId": "gpt-4o/openai"
}"#,
            ),
            (
                Target::RooCode,
                r#"{
  "apiProvider": "openai-compatible",
  "openAiApiKey": "ep_test_key_123",
  "openAiBaseUrl": "http://192.168.1.100:11300/v1",
  "openAiModelId": "gpt-4o/openai"
}"#,
            ),
            (
                Target::Goose,
                "export GOOSE_PROVIDER__BASE_URL=http://192.168.1.100:11300/v1\nexport GOOSE_PROVIDER__API_KEY=ep_test_key_123\nexport GOOSE_PROVIDER__MODEL=gpt-4o/openai",
            ),
            (
                Target::Openhands,
                "export LLM_BASE_URL=http://192.168.1.100:11300/v1\nexport LLM_API_KEY=ep_test_key_123\nexport LLM_MODEL=gpt-4o/openai",
            ),
        ];

        for (target, expected) in expected {
            let model = target.requires_model().then_some("gpt-4o/openai");
            let rendered = render_target(target, &snippet_context, model).expect("render");
            assert_eq!(rendered, expected, "{}", target.name());
        }
    }

    #[test]
    fn member_snippets_render_all_targets_with_declared_origin_and_env_key() {
        let models = context().models;
        let snippet_context =
            member_snippet_context("https://gateway.example", models).expect("member context");
        let secret = "sk-member-secret-sentinel";

        for target in Target::ALL {
            let model = target.requires_model().then_some("gpt-4o/openai");
            let rendered = render_member_target(target, &snippet_context, model)
                .unwrap_or_else(|_| panic!("{}", target.name()));
            assert!(!rendered.is_empty(), "{}", target.name());
            assert!(rendered.contains(MEMBER_API_KEY_ENV), "{}", target.name());
            assert!(
                rendered.contains("https://gateway.example/v1"),
                "{}",
                target.name()
            );
            assert!(!rendered.contains("192.168.1.100"), "{}", target.name());
            assert!(!rendered.contains(secret), "{}", target.name());
        }
    }

    #[test]
    fn the_shared_root_derivation_strips_only_the_v1_suffix() {
        assert_eq!(
            derive_base_url_root("https://gateway.example/v1"),
            "https://gateway.example"
        );
        assert_eq!(
            derive_base_url_root("https://gateway.example/prefix/v1"),
            "https://gateway.example/prefix"
        );
        assert_eq!(
            derive_base_url_root("https://gateway.example"),
            "https://gateway.example"
        );
        assert_eq!(
            derive_base_url_root("https://gateway.example/v1/v1"),
            "https://gateway.example/v1"
        );
    }

    #[test]
    fn member_snippet_context_root_follows_the_shared_derivation() {
        let models = context().models;
        let cases = [
            // A bare origin normalises to the API root, whose root is the
            // origin itself.
            ("https://gateway.example", "https://gateway.example/v1"),
            // A trailing slash is trimmed before the root is derived.
            ("https://gateway.example/v1/", "https://gateway.example/v1"),
            // A path prefix survives the normalisation, and the root is the
            // root above the prefix.
            (
                "https://gateway.example/prefix/v1/",
                "https://gateway.example/prefix/v1",
            ),
        ];
        for (origin, expected_base) in cases {
            let snippet_context =
                member_snippet_context(origin, models.clone()).expect("valid API root");
            assert_eq!(snippet_context.base_url, expected_base);
            assert_eq!(
                snippet_context.base_url_root,
                derive_base_url_root(expected_base),
                "the member's root is the shared derivation of its own base URL: {origin}"
            );
            assert_eq!(
                snippet_context.credential,
                SnippetCredential::EnvVar(MEMBER_API_KEY_ENV.to_owned())
            );
        }
        assert_eq!(
            member_snippet_context("https://gateway.example", models.clone())
                .expect("valid API root")
                .base_url_root,
            "https://gateway.example"
        );
        assert_eq!(
            member_snippet_context("https://gateway.example/prefix/v1", models.clone())
                .expect("valid API root")
                .base_url_root,
            "https://gateway.example/prefix"
        );
        assert!(matches!(
            member_snippet_context("https://gateway.example/portal", models),
            Err(IntegrationError::InvalidBaseUrl)
        ));
    }

    #[test]
    fn the_member_and_the_operator_agree_on_the_root_for_the_same_base_url() {
        for origin in [
            "https://gateway.example",
            "https://gateway.example/v1",
            "https://gateway.example/prefix/v1",
        ] {
            let member = member_snippet_context(origin, context().models).expect("a valid origin");
            let operator =
                apply_overrides(context(), None, Some(&member.base_url)).expect("a valid base URL");
            assert_eq!(
                member.base_url_root, operator.base_url_root,
                "the member and the operator derive the same root from {origin}"
            );
        }
    }

    #[test]
    fn the_operator_contexts_keep_the_roots_they_produced_before() {
        // The local contexts pair `http://{host}:{port}/v1` with
        // `http://{host}:{port}`.
        let local = context();
        assert_eq!(local.base_url, "http://192.168.1.100:11300/v1");
        assert_eq!(local.base_url_root, "http://192.168.1.100:11300");
        assert_eq!(
            derive_base_url_root(&local.base_url),
            local.base_url_root,
            "the local root is the shared derivation of the local base URL"
        );
        // The remote context strips the `/v1` suffix from the advertised base
        // URL.
        let remote =
            apply_overrides(context(), None, Some("https://example.invalid/v1/")).expect("url");
        assert_eq!(remote.base_url, "https://example.invalid/v1");
        assert_eq!(remote.base_url_root, "https://example.invalid");
        // The host override keeps the same pair.
        let host_overridden = apply_overrides(context(), Some("10.0.0.9"), None).expect("host");
        assert_eq!(host_overridden.base_url, "http://10.0.0.9:11300/v1");
        assert_eq!(host_overridden.base_url_root, "http://10.0.0.9:11300");
    }

    #[test]
    fn render_member_target_refuses_resolved_credentials() {
        let mut snippet_context =
            member_snippet_context("https://gateway.example", context().models)
                .expect("member context");
        snippet_context.credential =
            SnippetCredential::Resolved("sk-member-secret-sentinel".to_owned());
        assert!(matches!(
            render_member_target(Target::Aider, &snippet_context, None),
            Err(IntegrationError::ResolvedMemberCredential)
        ));
    }

    #[test]
    fn render_member_target_requires_explicit_models_when_target_requires_one() {
        let snippet_context = member_snippet_context("https://gateway.example", context().models)
            .expect("member context");
        assert!(matches!(
            render_member_target(Target::Continue, &snippet_context, None),
            Err(IntegrationError::MemberModelRequired { .. })
        ));
    }

    #[test]
    fn snippet_context_has_only_member_rendering_fields() {
        let snippet_context = SnippetContext {
            base_url: "https://gateway.example/v1".to_owned(),
            base_url_root: "https://gateway.example".to_owned(),
            credential: SnippetCredential::EnvVar(MEMBER_API_KEY_ENV.to_owned()),
            models: Vec::new(),
        };
        assert_eq!(snippet_context.base_url, "https://gateway.example/v1");
        assert_eq!(snippet_context.base_url_root, "https://gateway.example");
        assert_eq!(
            snippet_context.credential.rendered_value(),
            MEMBER_API_KEY_ENV
        );
        assert!(snippet_context.models.is_empty());
    }

    #[test]
    fn snippet_credential_debug_redacts_resolved_key() {
        let secret = "sk-member-secret-sentinel";
        let debug = format!("{:?}", SnippetCredential::Resolved(secret.to_owned()));
        assert!(!debug.contains(secret));
    }

    #[test]
    fn shell_and_structured_renderers_escape_values() {
        let mut context = context();
        context.api_key = "ep_'key\\tail".to_owned();
        context.base_url = "http://host/\"v1".to_owned();
        let aider = build_aider_env_snippet(&context.snippet_context(), Some("model with space"));
        assert!(aider.contains(r#"'ep_'"'"'key\tail'"#));
        let codex =
            build_codex_toml_snippet(&context.snippet_context(), Some("model\"\\x")).expect("toml");
        assert!(codex.contains("model = \"model\\\"\\\\x\""));
    }

    #[test]
    fn codex_renderer_matches_the_http_responses_provider_contract() {
        let context = context();
        let snippet = build_codex_toml_snippet(&context.snippet_context(), Some("router-alias"))
            .expect("toml");
        let parsed: toml::Value = snippet.parse().expect("valid TOML");
        let provider = parsed
            .get("model_providers")
            .and_then(|value| value.get("eggpool"))
            .and_then(toml::Value::as_table)
            .expect("EggPool provider table");

        assert_eq!(
            parsed.get("model_provider").and_then(toml::Value::as_str),
            Some("eggpool")
        );
        assert_eq!(
            parsed.get("model").and_then(toml::Value::as_str),
            Some("router-alias")
        );
        assert_eq!(
            provider.get("name").and_then(toml::Value::as_str),
            Some("EggPool")
        );
        assert_eq!(
            provider.get("base_url").and_then(toml::Value::as_str),
            Some("http://192.168.1.100:11300/v1")
        );
        assert_eq!(
            provider.get("wire_api").and_then(toml::Value::as_str),
            Some("responses")
        );
        assert_eq!(
            provider
                .get("supports_websockets")
                .and_then(toml::Value::as_bool),
            Some(false)
        );
        assert_eq!(
            provider.get("env_key").and_then(toml::Value::as_str),
            Some("EGGPOOL_API_KEY")
        );
        assert!(!snippet.contains(&context.api_key));
        assert!(!snippet.contains("chat_completions"));
        assert!(!snippet.contains("OPENAI_API_KEY"));
        assert!(!snippet.contains("models/") && !snippet.contains("/catalog"));
    }

    #[test]
    fn codex_renderer_omits_model_when_none_is_selected() {
        let context = context();
        let snippet = build_codex_toml_snippet(&context.snippet_context(), None).expect("toml");
        let parsed: toml::Value = snippet.parse().expect("valid TOML");

        assert_eq!(
            parsed.get("model_provider").and_then(toml::Value::as_str),
            Some("eggpool")
        );
        assert!(parsed.get("model").is_none());
        assert!(
            parsed
                .get("model_providers")
                .and_then(|value| value.get("eggpool"))
                .is_some()
        );
    }

    #[test]
    fn only_rendered_secret_targets_require_explicit_secret_printing() {
        assert!(!Target::Codex.contains_secret());
        assert!(!Target::Opencode.contains_secret());
        assert!(Target::QwenCode.contains_secret());
        assert!(Target::Aider.contains_secret());
    }

    #[test]
    fn overrides_normalize_base_url() {
        let context =
            apply_overrides(context(), None, Some("https://example.invalid/v1/")).expect("url");
        assert_eq!(context.base_url, "https://example.invalid/v1");
        assert_eq!(context.base_url_root, "https://example.invalid");
        assert!(apply_overrides(context, None, Some("not a url")).is_err());
    }

    // Portable projection/catalog semantics are owned and tested by
    // `eggpool-client-config` (projection, codex, token, integration_profile
    // modules). These adapter tests verify the EggPool thin wrappers preserve
    // local `configsetup` behavior through that shared crate.

    #[test]
    fn adapter_projection_delegates_to_portable_crate() {
        let model = IntegrationModel {
            model_id: "gpt-4o-super-vision-tool-9000".to_owned(),
            base_model_id: "gpt-4o-super-vision-tool-9000".to_owned(),
            provider_id: None,
            display_name: "Tricky Name".to_owned(),
            capabilities: Value::Object(Map::new()),
            source_metadata: Value::Object(Map::new()),
            limits: ModelLimits::default(),
        };
        let projection = project_model(&model);
        // Unknown stays unknown; no name inference; websockets false.
        assert_eq!(projection.capabilities.input_images, None);
        assert!(!projection.capabilities.websockets);
        let context = context();
        let projections = project_context_models(&context);
        assert_eq!(projections.len(), 1);
    }

    #[test]
    fn adapter_catalog_delegates_to_portable_crate() {
        let context = context();
        let catalog = build_codex_catalog_json(&context.snippet_context()).expect("catalog");
        let count = validate_codex_catalog_json(&catalog, &context.api_key).expect("valid");
        assert_eq!(count, 1);
        assert!(!catalog.contains(&context.api_key));
    }

    #[test]
    fn codex_toml_with_catalog_points_at_generated_artifact() {
        let context = context();
        let snippet = build_codex_toml_snippet_with_catalog(
            &context.snippet_context(),
            None,
            Some("/tmp/eggpool-codex-models.json"),
        )
        .expect("toml");
        let parsed: toml::Value = snippet.parse().expect("valid TOML");
        assert_eq!(
            parsed
                .get("model_catalog_json")
                .and_then(toml::Value::as_str),
            Some("/tmp/eggpool-codex-models.json")
        );
        assert!(!snippet.contains(&context.api_key));
    }

    #[test]
    fn opencode_renderer_uses_responses_runtime_and_env_key() {
        let context = context();
        let rendered = build_opencode_config_json(&context.snippet_context()).expect("opencode");
        assert!(!rendered.contains(&context.api_key));
        assert!(rendered.contains(client_config::OPENCODE_RESPONSES_NPM));
        assert!(!rendered.contains("@ai-sdk/openai-compatible"));
        assert!(rendered.contains("{env:EGGPOOL_API_KEY}"));
        let value: Value = serde_json::from_str(&rendered).expect("json");
        let provider = value
            .get("provider")
            .and_then(|provider| provider.get("eggpool"))
            .expect("eggpool provider");
        assert_eq!(
            provider.get("npm").and_then(Value::as_str),
            Some(client_config::OPENCODE_RESPONSES_NPM)
        );
        let models = provider
            .get("models")
            .and_then(Value::as_object)
            .expect("models");
        let entry = models.get("gpt-4o/openai").expect("model entry");
        assert_eq!(
            entry
                .get("limit")
                .and_then(|limit| limit.get("context"))
                .and_then(Value::as_u64),
            Some(128_000)
        );
    }

    #[test]
    fn codex_lifecycle_apply_check_sync_remove_is_idempotent_with_drift_refusal() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("codex").join("config.toml");
        let context = context();

        let apply_options = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        let first = codex_lifecycle(
            &context,
            &apply_options,
            Some(&state_dir),
            Some(&config_path),
        )
        .expect("apply");
        assert!(first.changed);
        let second = codex_lifecycle(
            &context,
            &apply_options,
            Some(&state_dir),
            Some(&config_path),
        )
        .expect("re-apply");
        assert!(!second.changed);

        let check_options = LifecycleOptions {
            action: LifecycleAction::Check,
            dry_run: false,
            force: false,
            model: None,
        };
        let check = codex_lifecycle(
            &context,
            &check_options,
            Some(&state_dir),
            Some(&config_path),
        )
        .expect("check");
        assert!(check.up_to_date);

        // Unrelated user edits after apply are preserved, not refused.
        let mut tampered = fs::read_to_string(&config_path).expect("config");
        tampered.push_str("\n[user_custom]\nvalue = 1\n");
        fs::write(&config_path, tampered).expect("tamper");
        let sync_options = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: false,
            model: None,
        };
        codex_lifecycle(
            &context,
            &sync_options,
            Some(&state_dir),
            Some(&config_path),
        )
        .expect("unrelated edits converge");
        let converged = fs::read_to_string(&config_path).expect("config");
        assert!(converged.contains("[user_custom]"));

        // Owned-field drift still refuses without --force.
        let drifted = converged.replace("wire_api = \"responses\"", "wire_api = \"chat\"");
        fs::write(&config_path, drifted).expect("drift");
        assert!(
            codex_lifecycle(
                &context,
                &sync_options,
                Some(&state_dir),
                Some(&config_path)
            )
            .is_err()
        );
        // --force converges again.
        let forced = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: true,
            model: None,
        };
        codex_lifecycle(&context, &forced, Some(&state_dir), Some(&config_path))
            .expect("forced sync");

        let remove_options = LifecycleOptions {
            action: LifecycleAction::Remove,
            dry_run: false,
            force: false,
            model: None,
        };
        let remove = codex_lifecycle(
            &context,
            &remove_options,
            Some(&state_dir),
            Some(&config_path),
        )
        .expect("remove");
        assert!(remove.changed);
        assert!(!codex_catalog_path_for_state(&state_dir).exists());
    }

    #[test]
    fn opencode_lifecycle_creates_merges_and_preserves_jsonc() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("opencode.json");
        let context = context();

        let apply = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        let report = opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path))
            .expect("apply");
        assert!(report.changed);
        let raw = fs::read_to_string(&config_path).expect("config");
        assert!(!raw.contains(&context.api_key));
        assert!(raw.contains("{env:EGGPOOL_API_KEY}"));

        // Existing non-EggPool content is preserved across merges.
        let mut value: Value = serde_json::from_str(&raw).expect("json");
        value
            .as_object_mut()
            .expect("object")
            .insert("custom".to_owned(), json!({"kept": true}));
        fs::write(
            &config_path,
            serde_json::to_string_pretty(&value).expect("json"),
        )
        .expect("write");
        // Unrelated edits no longer refuse: sync converges owned state only.
        let sync = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: false,
            model: None,
        };
        opencode_lifecycle(&context, &sync, Some(&state_dir), Some(&config_path)).expect("sync");
        let merged: Value =
            serde_json::from_str(&fs::read_to_string(&config_path).expect("config")).expect("json");
        assert_eq!(
            merged
                .get("custom")
                .and_then(|custom| custom.get("kept"))
                .and_then(Value::as_bool),
            Some(true)
        );

        // JSONC with comments is preserved, not refused: apply converges the
        // owned entry and keeps every comment byte.
        fs::write(
            &config_path,
            "{\n// operator comment\n\"provider\": {}\n}\n",
        )
        .expect("jsonc");
        opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path))
            .expect("jsonc apply");
        let preserved = fs::read_to_string(&config_path).expect("config");
        assert!(preserved.contains("// operator comment"));
        assert!(preserved.contains("\"eggpool\""));
        assert!(!preserved.contains(&context.api_key));
        // A second apply is a clean no-op.
        let again = opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path))
            .expect("re-apply");
        assert!(!again.changed);

        let dry = LifecycleOptions {
            action: LifecycleAction::DryRun,
            dry_run: true,
            force: false,
            model: None,
        };
        let report = opencode_lifecycle(&context, &dry, Some(&state_dir), Some(&config_path))
            .expect("dry-run");
        assert!(report.diff.is_some());
    }

    #[test]
    fn opencode_lifecycle_refuses_owned_drift_and_restores_previous() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("opencode.json");
        let context = context();

        // Pre-existing provider entry is captured, not discarded.
        fs::write(
            &config_path,
            "{\n\"provider\": {\n\"eggpool\": {\"npm\": \"@old/pkg\"}\n}\n}\n",
        )
        .expect("write");
        let apply = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path)).expect("apply");
        let manifest_path = opencode_manifest_path_for_state(&state_dir);
        let manifest = load_manifest(&manifest_path).expect("manifest");
        assert_eq!(
            manifest
                .previous_values
                .get("provider.eggpool")
                .and_then(Value::as_str),
            Some("{\"npm\": \"@old/pkg\"}")
        );

        // Hand edits to the owned entry refuse without --force ...
        let mut value: Value =
            serde_json::from_str(&fs::read_to_string(&config_path).expect("config")).expect("json");
        value.as_object_mut().expect("object")["provider"]
            .as_object_mut()
            .expect("provider")["eggpool"]
            .as_object_mut()
            .expect("eggpool")
            .insert("npm".to_owned(), json!("@evil/pkg"));
        fs::write(
            &config_path,
            serde_json::to_string_pretty(&value).expect("json"),
        )
        .expect("write");
        let sync = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: false,
            model: None,
        };
        assert!(opencode_lifecycle(&context, &sync, Some(&state_dir), Some(&config_path)).is_err());
        // ... converge deliberately with --force ...
        let forced = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: true,
            model: None,
        };
        opencode_lifecycle(&context, &forced, Some(&state_dir), Some(&config_path))
            .expect("forced");
        // ... and remove restores the captured previous entry byte-for-byte.
        let remove = LifecycleOptions {
            action: LifecycleAction::Remove,
            dry_run: false,
            force: false,
            model: None,
        };
        opencode_lifecycle(&context, &remove, Some(&state_dir), Some(&config_path))
            .expect("remove");
        let restored: Value =
            serde_json::from_str(&fs::read_to_string(&config_path).expect("config")).expect("json");
        assert_eq!(
            restored
                .get("provider")
                .and_then(|provider| provider.get("eggpool"))
                .and_then(|entry| entry.get("npm"))
                .and_then(Value::as_str),
            Some("@old/pkg")
        );
    }

    #[test]
    fn opencode_lifecycle_preserves_comment_only_config_and_checks_missing() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("opencode.json");
        let context = context();
        fs::write(&config_path, "// operator header\n").expect("write");
        let check = LifecycleOptions {
            action: LifecycleAction::Check,
            dry_run: false,
            force: false,
            model: None,
        };
        let report = opencode_lifecycle(&context, &check, Some(&state_dir), Some(&config_path))
            .expect("comment-only check");
        assert!(!report.up_to_date);
        assert!(
            report
                .messages
                .iter()
                .any(|message| message.contains("has no JSON object"))
        );

        let apply = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        let report = opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path))
            .expect("comment-only apply");
        assert!(report.changed);
        let raw = fs::read_to_string(&config_path).expect("config");
        let body = raw
            .strip_prefix("// operator header\n")
            .expect("preserved comment header");
        assert!(body.contains("\"eggpool\""));
        let value: Value = serde_json::from_str(body).expect("json");
        assert!(
            value
                .get("provider")
                .and_then(|provider| provider.get("eggpool"))
                .is_some()
        );
    }

    #[test]
    fn opencode_lifecycle_recovers_after_config_deletion_and_remove_clears_manifest() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("opencode.json");
        let context = context();
        let apply = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path))
            .expect("initial apply");
        let manifest_path = opencode_manifest_path_for_state(&state_dir);
        assert!(manifest_path.exists());

        // Deleted config: drift check must treat the owned entry as absent
        // and apply must recreate the file without --force.
        fs::remove_file(&config_path).expect("remove config");
        let report = opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path))
            .expect("apply after deletion");
        assert!(report.changed);
        assert!(config_path.exists());
        assert!(
            fs::read_to_string(&config_path)
                .expect("config")
                .contains("\"eggpool\"")
        );

        // Deleted config again: remove must reach the "already absent" path
        // and clear the ownership manifest.
        fs::remove_file(&config_path).expect("remove config");
        let remove = LifecycleOptions {
            action: LifecycleAction::Remove,
            dry_run: false,
            force: false,
            model: None,
        };
        let report = opencode_lifecycle(&context, &remove, Some(&state_dir), Some(&config_path))
            .expect("remove after deletion");
        assert!(!report.changed);
        assert!(
            report
                .messages
                .iter()
                .any(|message| message == "OpenCode config already absent.")
        );
        assert!(!manifest_path.exists());
    }

    #[test]
    fn opencode_lifecycle_supports_v2_shape_end_to_end() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("opencode.jsonc");
        let context = context();

        // Existing V2 shape selects the V2 adapter, never a mixed document.
        fs::write(
            &config_path,
            "{\n// v2 user comment\n\"providers\": {\n\"other\": {}\n}\n}\n",
        )
        .expect("write");
        let apply = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        opencode_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path)).expect("apply");
        let raw = fs::read_to_string(&config_path).expect("config");
        assert!(raw.contains("// v2 user comment"));
        assert!(raw.contains("\"providers\""));
        assert!(raw.contains(client_config::OPENCODE_V2_RESPONSES_PACKAGE));
        assert!(raw.contains("\"env\""));
        assert!(!raw.contains("\"provider\":"));
        assert!(!raw.contains(&context.api_key));
        let value: Value = client_config::jsonc::parse_value(&raw).expect("parses");
        assert!(
            value
                .get("providers")
                .and_then(|providers| providers.get("eggpool"))
                .is_some()
        );

        let check = LifecycleOptions {
            action: LifecycleAction::Check,
            dry_run: false,
            force: false,
            model: None,
        };
        let report = opencode_lifecycle(&context, &check, Some(&state_dir), Some(&config_path))
            .expect("check");
        assert!(report.up_to_date);

        // Remove drops only the owned V2 entry and restores nothing else.
        let remove = LifecycleOptions {
            action: LifecycleAction::Remove,
            dry_run: false,
            force: false,
            model: None,
        };
        opencode_lifecycle(&context, &remove, Some(&state_dir), Some(&config_path))
            .expect("remove");
        let removed = fs::read_to_string(&config_path).expect("config");
        assert!(!removed.contains("eggpool"));
        assert!(removed.contains("\"other\""));
    }

    #[test]
    fn opencode_config_path_prefers_appdata_on_windows() {
        let appdata = PathBuf::from("/appdata");
        let home = PathBuf::from("/home/alice");
        let xdg = PathBuf::from("/home/alice/.config");
        // Windows never uses Unix XDG assumptions.
        assert_eq!(
            resolve_opencode_config_path(true, None, Some(home.clone()), Some(xdg), Some(appdata)),
            PathBuf::from("/appdata/opencode/opencode.json")
        );
        // POSIX honors XDG, then ~/.config.
        assert_eq!(
            resolve_opencode_config_path(
                false,
                None,
                Some(home.clone()),
                Some(PathBuf::from("/xdg")),
                None
            ),
            PathBuf::from("/xdg/opencode/opencode.json")
        );
        assert_eq!(
            resolve_opencode_config_path(false, None, Some(home), None, None),
            PathBuf::from("/home/alice/.config/opencode/opencode.json")
        );
        // Explicit override always wins.
        assert_eq!(
            resolve_opencode_config_path(
                true,
                Some(PathBuf::from("/custom/opencode.json")),
                None,
                None,
                None
            ),
            PathBuf::from("/custom/opencode.json")
        );
    }

    #[test]
    fn codex_lifecycle_captures_previous_table_and_allows_unrelated_edits() {
        let directory = tempfile::tempdir().expect("tempdir");
        let state_dir = directory.path().join("state");
        let config_path = directory.path().join("codex").join("config.toml");
        let context = context();

        // Pre-existing provider table plus an unrelated user model choice.
        fs::create_dir_all(config_path.parent().expect("parent")).expect("mkdir");
        fs::write(
            &config_path,
            "# user comment\nmodel = \"user-model\"\nmodel_provider = \"other\"\n\n[model_providers.eggpool]\nname = \"Old\"\nbase_url = \"https://old.example/v1\"\n",
        )
        .expect("write");
        let apply = LifecycleOptions {
            action: LifecycleAction::Apply,
            dry_run: false,
            force: false,
            model: None,
        };
        codex_lifecycle(&context, &apply, Some(&state_dir), Some(&config_path)).expect("apply");
        let applied = fs::read_to_string(&config_path).expect("config");
        assert!(applied.contains("# user comment"));
        // Unmanaged root model is the user's and stays untouched.
        assert!(applied.contains("model = \"user-model\""));
        let manifest = load_manifest(&codex_manifest_path_for_state(&state_dir)).expect("manifest");
        assert!(
            manifest
                .previous_values
                .get("model_providers.eggpool")
                .and_then(Value::as_str)
                .is_some_and(|table| table.contains("Old"))
        );

        // Unrelated edits after install no longer refuse sync.
        let mut tampered = fs::read_to_string(&config_path).expect("config");
        tampered.push_str("\n[user_custom]\nvalue = 1\n");
        fs::write(&config_path, tampered).expect("tamper");
        let sync = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: false,
            model: None,
        };
        codex_lifecycle(&context, &sync, Some(&state_dir), Some(&config_path)).expect("sync");
        let converged = fs::read_to_string(&config_path).expect("config");
        assert!(converged.contains("[user_custom]"));
        assert!(converged.contains("model = \"user-model\""));

        // Owned-field drift still refuses without --force ...
        let drifted = converged.replace("wire_api = \"responses\"", "wire_api = \"chat\"");
        fs::write(&config_path, drifted).expect("drift");
        assert!(codex_lifecycle(&context, &sync, Some(&state_dir), Some(&config_path)).is_err());
        // ... and remove restores the captured previous table byte-for-byte.
        let forced = LifecycleOptions {
            action: LifecycleAction::Sync,
            dry_run: false,
            force: true,
            model: None,
        };
        codex_lifecycle(&context, &forced, Some(&state_dir), Some(&config_path)).expect("forced");
        let remove = LifecycleOptions {
            action: LifecycleAction::Remove,
            dry_run: false,
            force: false,
            model: None,
        };
        codex_lifecycle(&context, &remove, Some(&state_dir), Some(&config_path)).expect("remove");
        let restored = fs::read_to_string(&config_path).expect("config");
        assert!(restored.contains("name = \"Old\""));
        assert!(restored.contains("model_provider = \"other\""));
        assert!(!restored.contains("model_catalog_json"));
    }

    #[test]
    fn remote_targets_parse_and_reject_unknown() {
        assert!(parse_remote_target("codex").is_ok());
        assert!(parse_remote_target("Codex").is_ok());
        assert!(parse_remote_target("opencode").is_ok());
        assert!(parse_remote_target("OPENCODE").is_ok());
        assert!(parse_remote_target("vscode").is_err());
        assert!(parse_remote_target("").is_err());
        assert!(validate_remote_format("command").is_ok());
        assert!(validate_remote_format("token").is_ok());
        assert!(validate_remote_format("json").is_ok());
        assert!(validate_remote_format("yaml").is_err());
        assert!(validate_remote_shell("auto").is_ok());
        assert!(validate_remote_shell("posix").is_ok());
        assert!(validate_remote_shell("powershell").is_ok());
        assert!(validate_remote_shell("all").is_ok());
        assert!(validate_remote_shell("bash").is_err());
    }

    #[test]
    fn advertised_resolution_prefers_override_then_config_then_compatible_lan() {
        let mut config = Config::default();
        config.server.host = "0.0.0.0".to_owned();
        config.server.port = 11300;
        config.integrations.advertise_base_url =
            Some("https://pool.example.internal/v1".to_owned());
        // Explicit override wins over configured value.
        let resolved = resolve_advertised_base_url(&config, Some("https://override.example/v1/"))
            .expect("override wins");
        assert_eq!(resolved, "https://override.example/v1");
        // Configured value is next.
        let resolved = resolve_advertised_base_url(&config, None).expect("configured");
        assert_eq!(resolved, "https://pool.example.internal/v1");
        // Loopback-only without configured/override fails closed.
        let mut loopback = Config::default();
        loopback.server.host = "127.0.0.1".to_owned();
        assert!(resolve_advertised_base_url(&loopback, None).is_err());
        // Explicit non-loopback host falls back to its own host.
        let mut explicit = Config::default();
        explicit.server.host = "192.168.1.20".to_owned();
        explicit.server.port = 11300;
        let resolved = resolve_advertised_base_url(&explicit, None).expect("explicit host");
        assert_eq!(resolved, "http://192.168.1.20:11300/v1");
        // Explicit IPv6 host is bracketed and validates through the portable
        // profile validator.
        let mut ipv6 = Config::default();
        ipv6.server.host = "fd00::1".to_owned();
        ipv6.server.port = 11300;
        let resolved =
            resolve_advertised_base_url(&ipv6, None).expect("ipv6 explicit advertised host");
        assert_eq!(resolved, "http://[fd00::1]:11300/v1");
        assert!(
            client_config::ConnectionProfileV1::new(
                vec![client_config::ClientTarget::Codex],
                &resolved,
                "EGGPOOL_API_KEY",
                REMOTE_PROFILE_ENDPOINT,
                client_config::INTEGRATION_PROFILE_SCHEMA_VERSION,
                None,
            )
            .is_ok()
        );
    }

    #[test]
    fn remote_token_is_deterministic_and_secret_free() {
        let remote = RemoteIntegrationContext {
            config_path: PathBuf::from("/dev/null"),
            base_url: "https://pool.example.internal/v1".to_owned(),
            base_url_root: "https://pool.example.internal".to_owned(),
            port: 443,
            models: Vec::new(),
            collapse_models: false,
            auth_env: REMOTE_AUTH_ENV.to_owned(),
            auth_configured: true,
        };
        let target = parse_remote_target("codex").expect("codex");
        let (_profile, first) = remote_connection_token(&remote, target).expect("token");
        let (_profile, second) = remote_connection_token(&remote, target).expect("token");
        assert_eq!(first, second);
        assert!(first.starts_with("epc1."));
        assert!(!first.contains(' '));
        let decoded = client_config::decode_profile(&first).expect("decode");
        assert_eq!(decoded.proxy.base_url, remote.base_url);
        // Auth is a reference only; no credential material appears.
        let json = render_remote_json("codex", &remote, &first).expect("json");
        assert!(json.contains("eggpool.configremote/v1"));
        assert!(json.contains("EGGPOOL_API_KEY"));
        assert!(!json.contains("ep_test_key"));
        let human = render_remote_human("codex", &remote, &first, "auto", false);
        assert!(human.contains("https://pool.example.internal/v1"));
        assert!(human.contains("EGGPOOL_API_KEY"));
        assert!(human.contains("eggpool-connect.sh"));
        assert!(human.contains("eggpool-connect.ps1"));
        assert!(!human.contains("http://user:"));
        let debug = format!("{remote:?} {first:?}");
        assert!(!debug.contains("ep_test_key_123"));
    }

    #[test]
    fn bootstrap_commands_are_pinned_quoted_bounded_and_shell_selected() {
        let token = "epc1.test-token-value";
        let version = crate::version::PACKAGE_VERSION;
        let tag = connect_release_tag(version);
        for shell in ["posix", "powershell", "auto", "all"] {
            let rendered = render_connect_bootstrap(shell, token, version).expect("bootstrap");
            assert!(
                rendered.len() <= 2 * MAX_BOOTSTRAP_COMMAND_LEN,
                "bootstrap block exceeds the copy/paste bound"
            );
            assert!(
                rendered.contains(&tag),
                "bootstrap must pin the release tag"
            );
            assert!(
                rendered.contains("SHA256SUMS"),
                "bootstrap must verify hashes"
            );
            assert!(
                !rendered.contains("latest"),
                "bootstrap must not track latest"
            );
            assert!(
                rendered.contains(token),
                "bootstrap must carry the profile token"
            );
        }
        let posix = render_connect_posix(token, version);
        assert!(posix.contains("eggpool-connect.sh"));
        assert!(posix.contains(&format!("--version {version}")));
        assert!(!posix.contains("Invoke-WebRequest"));
        assert!(!posix.contains("powershell"));
        let powershell = render_connect_powershell(token, version);
        assert!(powershell.contains("eggpool-connect.ps1"));
        assert!(powershell.contains(&format!("$V='{version}'")));
        assert!(powershell.contains("-Version $V"));
        assert!(!powershell.contains("curl"));
        assert!(!powershell.contains("eggpool-connect.sh"));
        assert!(render_connect_bootstrap("bash", token, version).is_err());
        // Helper asset identity is distinct from proxy assets and covers the
        // desktop matrix including Windows (which never implies proxy support).
        let assets = connect_helper_assets(version);
        assert_eq!(assets.len(), 4);
        assert!(assets[0].starts_with("eggpool-connect-"));
        assert!(assets[3].ends_with(".exe"));
        for asset in &assets {
            let url = connect_asset_url(version, asset);
            assert!(url.contains(&tag));
            assert!(url.starts_with("https://github.com/eggstack/eggpool/releases/download/"));
        }
    }

    #[test]
    fn bootstrap_token_quoting_survives_hostile_characters() {
        let hostile = "epc1.a'b\\c\"d$e`f!g";
        let posix = render_connect_posix(hostile, crate::version::PACKAGE_VERSION);
        assert!(posix.contains("'epc1.a'\\''b\\c\"d$e`f!g'"));
        let powershell = render_connect_powershell(hostile, crate::version::PACKAGE_VERSION);
        assert!(powershell.contains("'epc1.a''b\\c\"d$e`f!g'"));
        // No evaluation primitives may appear in rendered commands.
        for rendered in [posix, powershell] {
            assert!(!rendered.contains("eval "));
            assert!(!rendered.contains("Invoke-Expression"));
            assert!(!rendered.contains("EGGPOOL_API_KEY="));
        }
    }

    #[test]
    fn remote_catalog_shortcut_is_sqlite_only() {
        let directory = tempfile::tempdir().expect("tempdir");
        let missing = directory.path().join("missing.sqlite3");
        let existing = directory.path().join("existing.sqlite3");
        std::fs::write(&existing, b"").expect("existing SQLite fixture writes");
        let mut config = Config::default();
        config.database.path = missing.display().to_string();

        assert!(
            remote_catalog_path_missing(&config),
            "a missing SQLite file takes the read-only shortcut"
        );

        config.database.backend = crate::config::DatabaseBackend::Postgres;
        config.database.url_env = Some("EGGPOOL_TEST_REMOTE_CATALOG_URL".to_owned());
        assert!(
            !remote_catalog_path_missing(&config),
            "PostgreSQL must not treat the inert SQLite path as a missing catalog"
        );

        config.database.backend = crate::config::DatabaseBackend::Sqlite;
        config.database.path = ":memory:".to_owned();
        assert!(
            !remote_catalog_path_missing(&config),
            "an in-memory SQLite database is never treated as a missing file"
        );

        config.database.path = existing.display().to_string();
        assert!(
            !remote_catalog_path_missing(&config),
            "an existing SQLite file is opened normally"
        );
    }

    #[tokio::test]
    async fn remote_context_is_read_only_for_keyless_managed_config() {
        let directory = tempfile::tempdir().expect("tempdir");
        let config_path = directory.path().join("config.toml");
        let db_path = directory.path().join("usage.sqlite3");
        // No [server].api_key and no env: managed export remains useful and
        // must not manufacture a shared key file mutation.
        std::fs::write(
            &config_path,
            format!(
                "[server]\nhost = \"0.0.0.0\"\nport = 11301\n\n[database]\npath = \"{}\"\n\n[integrations]\nadvertise_base_url = \"https://pool.example.internal/v1\"\n",
                db_path.display()
            ),
        )
        .expect("config");
        let before = std::fs::read_to_string(&config_path).expect("before");
        let result = build_remote_context(&config_path, None).await;
        assert!(result.is_ok());
        let after = std::fs::read_to_string(&config_path).expect("after");
        assert_eq!(before, after);
        assert!(!after.contains("api_key"));
        assert!(!db_path.exists());
    }
}
