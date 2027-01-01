//! Typed TOML configuration for the native EggPool runtime.
//!
//! This module owns the supported configuration contract rather than mirroring
//! a class hierarchy: Serde handles shape/defaults and `Config::validate`
//! handles cross-field rules that cannot be expressed locally on a field.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use crate::secret::SecretString;
use thiserror::Error;

const DEFAULT_HOST: &str = "0.0.0.0";
const DEFAULT_PORT: u16 = 11_300;
const DEFAULT_PROVIDER_ID: &str = "opencode-go";
const DEFAULT_UPSTREAM_URL: &str = "https://opencode.ai/zen/go/v1";
const MAX_REQUEST_BODY_BYTES: u64 = 10 * 1024 * 1024;
const MAX_SERVER_REQUEST_BODY_BYTES: u64 = 1024 * 1024 * 1024;

fn default_database_path() -> String {
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"));
    root.join("eggpool/usage.sqlite3")
        .to_string_lossy()
        .into_owned()
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("Config file not found: {path}")]
    FileNotFound { path: String },
    #[error("Invalid TOML in configuration file: {path}: {detail}")]
    Parse { path: String, detail: String },
    #[error("Configuration validation failed: {detail}")]
    Validation { detail: String },
    #[error("Cannot read configuration file: {path}: {detail}")]
    Read { path: String, detail: String },
}

impl ConfigError {
    pub(crate) fn validation(detail: impl Into<String>) -> Self {
        Self::Validation {
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub api_key: Option<SecretString>,
    pub api_key_env: String,
    pub log_level: String,
    pub access_log: bool,
    pub threads: u32,
    pub max_request_body_bytes: u64,
}

impl std::fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("api_key_env", &self.api_key_env)
            .field("log_level", &self.log_level)
            .field("access_log", &self.access_log)
            .field("threads", &self.threads)
            .field("max_request_body_bytes", &self.max_request_body_bytes)
            .finish()
    }
}
impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.into(),
            port: DEFAULT_PORT,
            api_key: None,
            api_key_env: "SERVER_API_KEY".into(),
            log_level: "INFO".into(),
            access_log: false,
            threads: 1,
            max_request_body_bytes: MAX_REQUEST_BODY_BYTES,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct UpstreamConfig {
    pub base_url: String,
    pub connect_timeout_s: f64,
    pub read_timeout_s: f64,
    pub write_timeout_s: f64,
    pub pool_timeout_s: f64,
    pub max_connections: u32,
    pub max_keepalive: u32,
    pub keepalive_timeout_s: f64,
}
impl Default for UpstreamConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_UPSTREAM_URL.into(),
            connect_timeout_s: 5.0,
            read_timeout_s: 300.0,
            write_timeout_s: 30.0,
            pool_timeout_s: 30.0,
            max_connections: 16,
            max_keepalive: 4,
            keepalive_timeout_s: 30.0,
        }
    }
}

/// A retired configuration key.
///
/// The leaf has left the configuration surface, but the loader accepts the
/// key for one release so an existing operator file still loads. The value is
/// never read: the key is ignored, and the instance reports it once at
/// startup and on `eggpool check-config`.
pub const RETIRED_WORKER_THREADS_KEY: &str = "database.worker_threads";

/// The release in which the retired key stops being accepted.
///
/// The removal lands in 0.9.0, so the key is tolerated in 0.9.0 and stops
/// being accepted in 0.9.1.
pub const RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE: &str = "0.9.1";

/// The retired per-account redistribution attestation key.
///
/// The loader accepts the key for one release, ignores its value, and never
/// reads it. The notice names the key and the release in which the key stops
/// being accepted.
pub const RETIRED_REDISTRIBUTION_APPROVED_KEY: &str =
    "providers.<id>.accounts.redistribution_approved";

/// The release in which the retired attestation key stops being accepted.
pub const RETIRED_REDISTRIBUTION_APPROVED_LAST_ACCEPTED_RELEASE: &str = "0.9.1";

/// The retired model-info refresh-interval key.
///
/// Local materialization rides the existing catalog-refresh lifecycle, so the
/// leaf has left the configuration surface. The loader accepts it for one
/// release, ignores its value, and never reads it.
pub const RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY: &str = "model_info.refresh_interval_s";

/// The release in which the retired model-info refresh-interval key stops being accepted.
pub const RETIRED_MODEL_INFO_REFRESH_INTERVAL_LAST_ACCEPTED_RELEASE: &str = "0.9.1";

/// The retired model-info discovery-enrichment key.
///
/// `/v1/models` never carried model-info fields in this build; the loader
/// accepts the key for one release, ignores its value, and never reads it.
pub const RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY: &str =
    "model_info.include_in_models_endpoint";

/// The release in which the retired model-info discovery-enrichment key stops being accepted.
pub const RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_LAST_ACCEPTED_RELEASE: &str = "0.9.1";

/// The retired model-info raw-observation key.
///
/// Compaction stores normalized observations only; the loader accepts the key
/// for one release, ignores its value, and never reads it.
pub const RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY: &str = "model_info.store_raw_observations";

/// The release in which the retired model-info raw-observation key stops being accepted.
pub const RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_LAST_ACCEPTED_RELEASE: &str = "0.9.1";

/// The persistence backend an instance uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseBackend {
    /// Local/on-prem SQLite: the single connection, gate, and worker.
    #[default]
    Sqlite,
    /// Single-node PostgreSQL: bounded pool over the async driver.
    Postgres,
}

impl DatabaseBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct DatabaseConfig {
    pub backend: DatabaseBackend,
    pub path: String,
    pub busy_timeout_ms: u32,
    pub wal: bool,
    pub synchronous: String,
    /// Retired: the key is accepted for one release, ignored, and never
    /// read. It is excluded from the serialized shape, so it is not a schema
    /// path and the reload policy carries no row for it.
    #[serde(skip_serializing, rename = "worker_threads")]
    pub retired_worker_threads: Option<u8>,
    pub journal_size_limit: Option<u64>,
    /// The environment variable name holding the PostgreSQL connection URL.
    /// It is a name only; the value never enters the configuration model.
    pub url_env: Option<String>,
    /// Bounded PostgreSQL pool capacity.
    pub pool_max_connections: u32,
}
impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            backend: DatabaseBackend::Sqlite,
            path: default_database_path(),
            busy_timeout_ms: 5000,
            wal: true,
            synchronous: "NORMAL".into(),
            retired_worker_threads: None,
            journal_size_limit: None,
            url_env: None,
            pool_max_connections: 8,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ReadinessProbeConfig {
    pub enabled: bool,
    pub interval_s: f64,
    pub freshness_s: f64,
    pub timeout_s: f64,
    pub initial_probe: bool,
}
impl Default for ReadinessProbeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_s: 10.0,
            freshness_s: 30.0,
            timeout_s: 5.0,
            initial_probe: true,
        }
    }
}

/// Deployment posture. `local` is canonical and the default; an
/// operator-public profile is opt-in and refuses to start unless its declared
/// prerequisites hold. See [`crate::deployment`].
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct DeploymentConfig {
    /// Parsed by [`crate::deployment::resolve`]. This module deliberately
    /// repeats no accepted literal: the vocabulary has one owner.
    pub profile: String,
    /// Resolved by [`crate::deployment::resolve_capacity`]. The default is
    /// inherited from the selected deployment profile.
    pub capacity: String,
}

impl Default for DeploymentConfig {
    fn default() -> Self {
        Self {
            profile: crate::deployment::DeploymentProfile::default()
                .as_str()
                .to_owned(),
            capacity: crate::deployment::capacity_inherit_value().to_owned(),
        }
    }
}

impl DeploymentConfig {
    /// Resolve and check the declared profile against the whole configuration.
    /// This is the only conversion from configuration text to a profile.
    pub fn resolve(
        &self,
        config: &Config,
    ) -> Result<crate::deployment::DeploymentProfile, ConfigError> {
        self.resolve_near(config, None)
    }

    /// Resolve and check the declared profile, resolving environment-backed
    /// secrets from the process environment and the config-adjacent env file.
    pub fn resolve_near(
        &self,
        config: &Config,
        config_path: Option<&Path>,
    ) -> Result<crate::deployment::DeploymentProfile, ConfigError> {
        crate::deployment::resolve_near(&self.profile, config, config_path)
            .map_err(|error| ConfigError::validation(error.to_string()))
    }
}

/// Whether this process is the only node serving the deployment or one node
/// of an explicitly configured shared-PostgreSQL fleet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClusterMode {
    /// The deployment's existing process-local coordination and in-memory
    /// limiters. This is the default and leaves SQLite and single-node
    /// PostgreSQL behavior unchanged.
    #[default]
    Single,
    /// Several operator-public nodes share one PostgreSQL database and
    /// coordinate admission, capacity, health/quota visibility, and global
    /// background work through it. No local SQLite fallback exists.
    Multi,
}

impl ClusterMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Multi => "multi",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "single" => Some(Self::Single),
            "multi" => Some(Self::Multi),
            _ => None,
        }
    }

    pub const fn accepted_values() -> &'static str {
        "single, multi"
    }
}

/// Cluster coordination selection. The default keeps every existing
/// deployment on its process-local implementation.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ClusterConfig {
    pub mode: String,
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            mode: ClusterMode::Single.as_str().to_owned(),
        }
    }
}

fn bounded_config_value(value: &str) -> String {
    value.chars().take(64).collect()
}

/// Longest operator-supplied brand name.
pub(crate) const PUBLIC_SITE_BRAND_NAME_MAX: usize = 120;
/// Longest operator-supplied tagline.
pub(crate) const PUBLIC_SITE_TAGLINE_MAX: usize = 200;
/// Longest operator-supplied landing paragraph.
pub(crate) const PUBLIC_SITE_INTRO_MAX: usize = 2_000;
/// Longest operator-supplied pricing body.
pub(crate) const PUBLIC_SITE_PRICING_COPY_MAX: usize = 4_000;

/// Public-site branding.
///
/// There is deliberately no on/off switch here: the deployment profile is the
/// switch. A closed profile mounts no public route and reads no operator
/// asset, so a fully populated section changes nothing until the profile
/// allows it. Every leaf is restart-required because the branding snapshot is a
/// published-generation fact.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct PublicSiteConfig {
    /// Optional directory of operator images. Never read under a closed
    /// deployment profile.
    pub assets_dir: Option<String>,
    /// Displayed product name; empty uses the embedded name.
    pub brand_name: String,
    /// One line under the name.
    pub tagline: String,
    /// Landing paragraph.
    pub intro: String,
    /// Body of the pricing page.
    pub pricing_copy: String,
    /// Empty or a #rrggbb color.
    pub primary_color: String,
    /// Empty or a #rrggbb color.
    pub accent_color: String,
    /// Empty or an absolute http(s) URL.
    pub terms_url: String,
    /// Empty or an absolute http(s) URL.
    pub privacy_url: String,
}

/// Operator-configured authorship facts used only by public statistics.
///
/// Missing entries are intentionally unmapped; author names are never
/// inferred from model ids, providers, or catalogue metadata.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct PublicStatsConfig {
    /// Exact model-id to author-name mappings.
    pub model_authors: BTreeMap<String, String>,
}

impl PublicStatsConfig {
    /// Return the explicitly configured author for an exact model id.
    #[must_use]
    pub fn author_for_model(&self, model_id: &str) -> Option<&str> {
        self.model_authors.get(model_id).map(String::as_str)
    }
}

/// Whether a value is exactly a hash followed by six hexadecimal digits.
pub(crate) fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

/// Whether a value is an absolute http(s) URL with a host.
///
/// A relative path and a non-HTTP scheme such as a script URL are both
/// refused: the value is rendered into a link the public page emits.
pub(crate) fn is_absolute_http_url(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty() && host.contains('.')
}

/// Validate the public-site section.
///
/// The check is pure: it reads no file and touches no filesystem. The
/// operator-asset directory is checked where IO already happens, at
/// generation build.
fn validate_public_site(site: &PublicSiteConfig) -> Result<(), ConfigError> {
    if let Some(directory) = site.assets_dir.as_deref()
        && directory.trim().is_empty()
    {
        return Err(ConfigError::validation(
            "public_site.assets_dir must not be empty when it is set",
        ));
    }
    for (name, value, max) in [
        (
            "public_site.brand_name",
            site.brand_name.as_str(),
            PUBLIC_SITE_BRAND_NAME_MAX,
        ),
        (
            "public_site.tagline",
            site.tagline.as_str(),
            PUBLIC_SITE_TAGLINE_MAX,
        ),
        (
            "public_site.intro",
            site.intro.as_str(),
            PUBLIC_SITE_INTRO_MAX,
        ),
        (
            "public_site.pricing_copy",
            site.pricing_copy.as_str(),
            PUBLIC_SITE_PRICING_COPY_MAX,
        ),
    ] {
        if value.chars().count() > max {
            return Err(ConfigError::validation(format!(
                "{name} must be at most {max} characters"
            )));
        }
    }
    for (name, value) in [
        ("public_site.primary_color", site.primary_color.as_str()),
        ("public_site.accent_color", site.accent_color.as_str()),
    ] {
        if !value.is_empty() && !is_hex_color(value) {
            return Err(ConfigError::validation(format!(
                "{name} must be empty or a #rrggbb color"
            )));
        }
    }
    for (name, value) in [
        ("public_site.terms_url", site.terms_url.as_str()),
        ("public_site.privacy_url", site.privacy_url.as_str()),
    ] {
        if !value.is_empty() && !is_absolute_http_url(value) {
            return Err(ConfigError::validation(format!(
                "{name} must be empty or an absolute http(s) URL"
            )));
        }
    }
    Ok(())
}

/// Validate the exact model-id and author-name leaves in the public statistics map.
fn validate_public_stats(stats: &PublicStatsConfig) -> Result<(), ConfigError> {
    for (model_id, author_name) in &stats.model_authors {
        if model_id.is_empty()
            || model_id.trim() != model_id
            || model_id
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(ConfigError::validation(
                "public_stats.model_authors model ids must be non-empty and contain no whitespace or control characters",
            ));
        }
        // An author name is a display label, so an internal space is
        // legitimate; only the edges and control characters are refused.
        if author_name.is_empty()
            || author_name.trim() != author_name
            || author_name.chars().any(|character| character.is_control())
        {
            return Err(ConfigError::validation(
                "public_stats.model_authors author names must be non-empty, carry no leading or trailing whitespace, and contain no control characters",
            ));
        }
    }
    Ok(())
}

/// Longest accepted SMTP host name or IP literal.
const EMAIL_HOST_MAX: usize = 255;
/// Longest accepted address in a From header.
const EMAIL_ADDRESS_MAX: usize = 320;
/// Longest accepted local part of an address.
const EMAIL_LOCAL_PART_MAX: usize = 64;
/// Longest accepted operator base URL for a registration link.
const REGISTRATION_BASE_URL_MAX: usize = 2_048;

/// Whether a value is one bounded address: exactly one at-sign, a non-empty
/// local part, and a non-empty domain, with no whitespace or control byte.
pub(crate) fn is_email_address(value: &str) -> bool {
    if value.is_empty() || value.len() > EMAIL_ADDRESS_MAX {
        return false;
    }
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return false;
    }
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && local.len() <= EMAIL_LOCAL_PART_MAX
        && !domain.is_empty()
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

/// Outbound email delivery over standard SMTP.
///
/// There is deliberately no provider here: the section describes a plain SMTP
/// submission, so no vendor SDK, endpoint, or provider-specific field exists.
/// The password is a configuration secret and never reaches SQLite; the
/// section is inert unless email is enabled.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct EmailConfig {
    /// Whether outbound mail may be attempted at all.
    pub enabled: bool,
    /// SMTP server host or IP literal.
    pub host: String,
    /// SMTP submission port.
    pub port: u16,
    /// starttls, implicit, or none (loopback only).
    pub tls: String,
    /// SMTP username. Present with a password reference or absent.
    pub username: String,
    /// SMTP password, held as a configuration secret.
    pub password: Option<SecretString>,
    /// Environment variable naming the SMTP password.
    pub password_env: String,
    /// Envelope and header sender.
    pub from_address: String,
    /// Display name in the From header; empty uses the address.
    pub from_name: String,
    /// Connect and send timeout in seconds.
    pub timeout_s: u64,
}

impl std::fmt::Debug for EmailConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmailConfig")
            .field("enabled", &self.enabled)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("password_env", &self.password_env)
            .field("from_address", &self.from_address)
            .field("from_name", &self.from_name)
            .field("timeout_s", &self.timeout_s)
            .finish()
    }
}

impl Default for EmailConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: 587,
            tls: "starttls".into(),
            username: String::new(),
            password: None,
            password_env: String::new(),
            from_address: String::new(),
            from_name: String::new(),
            timeout_s: 10,
        }
    }
}

impl EmailConfig {
    /// Resolve the SMTP password, inline value first, then the environment.
    ///
    /// The value is returned only to the mailer that must present it.
    #[must_use]
    pub fn resolved_password(&self) -> Option<String> {
        self.resolved_password_near(None)
    }

    /// Resolve the SMTP password, inline value first, then the process
    /// environment or the config-adjacent env file. The value is never logged.
    #[must_use]
    pub fn resolved_password_near(&self, config_path: Option<&Path>) -> Option<String> {
        self.password
            .as_ref()
            .map(|secret| secret.expose_secret().to_owned())
            .or_else(|| secret_from_env(config_path, self.password_env.trim()))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// Whether every leaf a send needs is present.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.enabled && !self.host.trim().is_empty() && is_email_address(&self.from_address)
    }

    /// The display name for the From header.
    #[must_use]
    pub fn sender_name(&self) -> &str {
        let name = self.from_name.trim();
        if name.is_empty() {
            self.from_address.as_str()
        } else {
            name
        }
    }
}

/// Self-service registration.
///
/// Inert by default and inert under a closed deployment profile. The base URL
/// exists because a verification link must not be built from the request's
/// Host header, which is attacker-controlled.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct RegistrationConfig {
    /// Whether the registration routes are mounted.
    pub enabled: bool,
    /// The configured verification baseline; the stored override wins.
    pub verification_required: bool,
    /// Whether administrator-issued invitations may be accepted.
    pub invitations_enabled: bool,
    /// Absolute base URL used to build links. Required for either intake.
    pub base_url: String,
}

impl Default for RegistrationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            verification_required: true,
            invitations_enabled: false,
            base_url: String::new(),
        }
    }
}

impl RegistrationConfig {
    /// Whether this section declares a usable registration surface.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled && !self.base_url.trim().is_empty()
    }

    /// Whether administrator-issued invitations are a usable intake path.
    #[must_use]
    pub fn is_inviting(&self) -> bool {
        self.invitations_enabled && !self.base_url.trim().is_empty()
    }

    /// Whether either public member-intake path is usable.
    #[must_use]
    pub fn has_intake(&self) -> bool {
        self.is_enabled() || self.is_inviting()
    }
}

/// Longest accepted settlement endpoint URL.
const BILLING_ENDPOINT_MAX: usize = 2_048;

/// Settlement delivery to one operator-configured endpoint.
///
/// The section is inert unless the deployment profile is the paid one: a
/// closed or invited instance never reads it, resolves its
/// credential, or builds a client, so an absent section changes nothing.
///
/// The bearer credential is a configuration secret. It is held as
/// [`SecretString`], never stored in SQLite, never exported, and never rendered
/// by `Debug`.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct BillingConfig {
    /// Absolute endpoint URL: https, or http only for a loopback host.
    pub endpoint: String,
    /// Bearer credential, held as a configuration secret.
    pub token: Option<SecretString>,
    /// Environment variable naming the bearer credential.
    pub token_env: String,
    /// Per-attempt request timeout in seconds.
    pub timeout_s: u64,
    /// Settlement records attempted per delivery pass.
    pub batch_size: u32,
    /// Whether the prepaid/allowance ledger is authoritative for admission.
    ///
    /// Restart-required, profile-independent, and off by default: with it off
    /// no balance is read, no split row is written, and no `402` is reachable.
    pub allowance_accounting: bool,
}

impl std::fmt::Debug for BillingConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BillingConfig")
            .field("endpoint", &self.endpoint)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .field("token_env", &self.token_env)
            .field("timeout_s", &self.timeout_s)
            .field("batch_size", &self.batch_size)
            .field("allowance_accounting", &self.allowance_accounting)
            .finish()
    }
}

impl Default for BillingConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            token: None,
            token_env: String::new(),
            timeout_s: 10,
            batch_size: 32,
            allowance_accounting: false,
        }
    }
}

impl BillingConfig {
    /// Resolve the bearer credential, inline value first, then the environment.
    ///
    /// The value is returned only to the client that must present it. An empty
    /// or unset variable yields `None` rather than an empty header, so an
    /// unresolved credential can never become a request that the receiver
    /// rejects as unauthenticated while looking configured here.
    #[must_use]
    pub fn resolved_token(&self) -> Option<String> {
        self.resolved_token_near(None)
    }

    /// Resolve the bearer credential, inline value first, then the process
    /// environment or the config-adjacent env file. The value is never logged.
    #[must_use]
    pub fn resolved_token_near(&self, config_path: Option<&Path>) -> Option<String> {
        self.token
            .as_ref()
            .map(|secret| secret.expose_secret().to_owned())
            .or_else(|| secret_from_env(config_path, self.token_env.trim()))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// Whether this section declares a destination at all.
    #[must_use]
    pub fn has_endpoint(&self) -> bool {
        !self.endpoint.trim().is_empty()
    }

    /// Whether the section can actually deliver: a destination and a resolved
    /// credential.
    ///
    /// This is the question the paid profile's prerequisite asks. It reads the
    /// environment when `token_env` is used, which is why it is not part of
    /// [`Config::validate`]: an inert section must never make an unrelated
    /// `local` configuration fail to load.
    #[must_use]
    pub fn is_deliverable(&self) -> bool {
        self.is_deliverable_near(None)
    }

    /// Whether the section can actually deliver with a credential resolved
    /// from the process environment or the config-adjacent env file.
    #[must_use]
    pub fn is_deliverable_near(&self, config_path: Option<&Path>) -> bool {
        self.has_endpoint() && self.resolved_token_near(config_path).is_some()
    }

    /// The endpoint split into the origin a transport is built from and the
    /// path one record is posted to.
    ///
    /// The transport appends the target to the base path, so an endpoint with
    /// no path yields target `/` and reproduces the configured URL exactly.
    /// Returns `None` when no endpoint is configured.
    #[must_use]
    pub fn endpoint_parts(&self) -> Option<(String, String)> {
        let (scheme, authority, path) = split_endpoint(&self.endpoint)?;
        let origin = format!("{scheme}://{authority}");
        let target = if path.is_empty() {
            "/".to_owned()
        } else {
            path.to_owned()
        };
        Some((origin, target))
    }

    /// Whether the endpoint is both shaped correctly and secured the way the
    /// contract requires: `https`, or `http` only for a loopback host.
    ///
    /// The paid profile's prerequisite uses this so a refusal names the
    /// endpoint rule instead of surfacing a generic validation error.
    #[must_use]
    pub fn endpoint_is_usable(&self) -> bool {
        match split_endpoint(&self.endpoint) {
            Some((scheme, authority, _path)) => {
                scheme == "https" || is_loopback_host(authority_host(authority))
            }
            None => false,
        }
    }
}

/// Longest accepted checkout or top-up URL.
const PAYMENTS_URL_MAX: usize = 2_048;

/// One dollar expressed in the ledger's unit.
const PAYMENTS_DOLLAR_MICRODOLLARS: i64 = 1_000_000;

/// The operator payment boundary.
///
/// EggPool holds no payment instrument, no cardholder datum, and no processor
/// credential. This section names where a browser is sent for checkout, where
/// an auto top-up request is delivered, and the two shared secrets: the
/// redirect signing key and the credential the operator service presents when
/// it confirms a payment (ADR-0015 decision 4).
///
/// The section is inert when absent. Both credentials are configuration
/// secrets, held as [`SecretString`], never stored in SQLite, never exported,
/// and never rendered by `Debug`.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct PaymentsConfig {
    /// Absolute URL the browser is redirected to for checkout.
    pub checkout_base_url: String,
    /// HMAC key for the signed checkout redirect, held as a secret.
    pub signing_key: Option<SecretString>,
    /// Environment variable naming the signing key.
    pub signing_key_env: String,
    /// Credential the operator service presents, held as a secret.
    pub grant_token: Option<SecretString>,
    /// Environment variable naming the grant credential.
    pub grant_token_env: String,
    /// Absolute URL an auto top-up request is delivered to.
    pub topup_url: String,
    /// Default top-up amount in microdollars; whole dollars only.
    pub default_amount_microdollars: i64,
    /// Admin ceiling for one top-up or one plan price; whole dollars only.
    pub max_amount_microdollars: i64,
    /// Balance below which auto top-up fires; whole dollars only.
    pub auto_topup_threshold_microdollars: i64,
}

impl std::fmt::Debug for PaymentsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaymentsConfig")
            .field("checkout_base_url", &self.checkout_base_url)
            .field(
                "signing_key",
                &self.signing_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("signing_key_env", &self.signing_key_env)
            .field(
                "grant_token",
                &self.grant_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("grant_token_env", &self.grant_token_env)
            .field("topup_url", &self.topup_url)
            .field(
                "default_amount_microdollars",
                &self.default_amount_microdollars,
            )
            .field("max_amount_microdollars", &self.max_amount_microdollars)
            .field(
                "auto_topup_threshold_microdollars",
                &self.auto_topup_threshold_microdollars,
            )
            .finish()
    }
}

impl Default for PaymentsConfig {
    fn default() -> Self {
        Self {
            checkout_base_url: String::new(),
            signing_key: None,
            signing_key_env: String::new(),
            grant_token: None,
            grant_token_env: String::new(),
            topup_url: String::new(),
            default_amount_microdollars: 20_000_000,
            max_amount_microdollars: 50_000_000,
            auto_topup_threshold_microdollars: 5_000_000,
        }
    }
}

impl PaymentsConfig {
    /// Resolve the redirect signing key, inline value first, then the
    /// environment.
    ///
    /// The value is returned only to the code that must sign or verify a
    /// redirect. An empty or unset variable yields `None` rather than a zero
    /// key, so an unresolved secret can never silently sign anything.
    #[must_use]
    pub fn resolved_signing_key(&self) -> Option<String> {
        self.resolved_signing_key_near(None)
    }

    /// Resolve the redirect signing key, inline value first, then the process
    /// environment or the config-adjacent env file. The value is never logged.
    #[must_use]
    pub fn resolved_signing_key_near(&self, config_path: Option<&Path>) -> Option<String> {
        self.signing_key
            .as_ref()
            .map(|secret| secret.expose_secret().to_owned())
            .or_else(|| secret_from_env(config_path, self.signing_key_env.trim()))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// Resolve the credential the operator service presents, inline value
    /// first, then the environment.
    #[must_use]
    pub fn resolved_grant_token(&self) -> Option<String> {
        self.resolved_grant_token_near(None)
    }

    /// Resolve the credential the operator service presents, inline value
    /// first, then the process environment or the config-adjacent env file.
    #[must_use]
    pub fn resolved_grant_token_near(&self, config_path: Option<&Path>) -> Option<String> {
        self.grant_token
            .as_ref()
            .map(|secret| secret.expose_secret().to_owned())
            .or_else(|| secret_from_env(config_path, self.grant_token_env.trim()))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    fn has_signing_key_leaf(&self) -> bool {
        self.signing_key
            .as_ref()
            .is_some_and(|secret| !secret.expose_secret().trim().is_empty())
            || !self.signing_key_env.trim().is_empty()
    }

    /// Whether a member can start a checkout redirect.
    #[must_use]
    pub fn checkout_configured(&self) -> bool {
        !self.checkout_base_url.trim().is_empty() && self.has_signing_key_leaf()
    }

    /// Whether the operator service may present a credit grant.
    #[must_use]
    pub fn grants_configured(&self) -> bool {
        self.grant_token
            .as_ref()
            .is_some_and(|secret| !secret.expose_secret().trim().is_empty())
            || !self.grant_token_env.trim().is_empty()
    }

    /// Whether an auto top-up request has a destination.
    #[must_use]
    pub fn topup_configured(&self) -> bool {
        !self.topup_url.trim().is_empty() && self.has_signing_key_leaf()
    }

    /// Whether any part of the boundary is configured.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.checkout_configured() || self.grants_configured() || self.topup_configured()
    }
}

/// Validate the payment boundary.
///
/// Pure: it reads no file, resolves no name, and opens no socket. A missing
/// signing key, a cleartext non-loopback URL, a ceiling below the default, or
/// a threshold above the ceiling is a configuration defect rather than a
/// choice, because the first charge would otherwise be the discovery.
fn validate_payments(payments: &PaymentsConfig) -> Result<(), ConfigError> {
    let amounts = [
        payments.default_amount_microdollars,
        payments.max_amount_microdollars,
        payments.auto_topup_threshold_microdollars,
    ];
    if amounts
        .iter()
        .any(|value| value % PAYMENTS_DOLLAR_MICRODOLLARS != 0)
    {
        return Err(ConfigError::validation(
            "payments amounts must be whole dollars expressed as integer microdollars",
        ));
    }
    if payments.default_amount_microdollars <= 0
        || payments.max_amount_microdollars < payments.default_amount_microdollars
        || payments.auto_topup_threshold_microdollars < 0
        || payments.auto_topup_threshold_microdollars > payments.max_amount_microdollars
    {
        return Err(ConfigError::validation(
            "payments.max_amount_microdollars must be at least the default, and the threshold must be between zero and the ceiling",
        ));
    }
    let inline_signing = payments
        .signing_key
        .as_ref()
        .map(|secret| secret.expose_secret().trim().to_owned())
        .filter(|value| !value.is_empty());
    if payments.signing_key.is_some() && inline_signing.is_none() {
        return Err(ConfigError::validation(
            "payments.signing_key must not be empty",
        ));
    }
    if inline_signing.is_some() && !payments.signing_key_env.trim().is_empty() {
        return Err(ConfigError::validation(
            "payments.signing_key and payments.signing_key_env are mutually exclusive",
        ));
    }
    let inline_grant = payments
        .grant_token
        .as_ref()
        .map(|secret| secret.expose_secret().trim().to_owned())
        .filter(|value| !value.is_empty());
    if payments.grant_token.is_some() && inline_grant.is_none() {
        return Err(ConfigError::validation(
            "payments.grant_token must not be empty",
        ));
    }
    if inline_grant.is_some() && !payments.grant_token_env.trim().is_empty() {
        return Err(ConfigError::validation(
            "payments.grant_token and payments.grant_token_env are mutually exclusive",
        ));
    }
    for (leaf, value) in [
        (
            "payments.checkout_base_url",
            payments.checkout_base_url.as_str(),
        ),
        ("payments.topup_url", payments.topup_url.as_str()),
    ] {
        if value.trim().is_empty() {
            continue;
        }
        if value.len() > PAYMENTS_URL_MAX {
            return Err(ConfigError::validation(format!(
                "{leaf} must be at most {PAYMENTS_URL_MAX} bytes"
            )));
        }
        let Some((scheme, authority, _path)) = split_endpoint(value) else {
            return Err(ConfigError::validation(format!(
                "{leaf} must be an absolute http(s) URL with a host and no query or fragment"
            )));
        };
        if scheme == "http" && !is_loopback_host(authority_host(authority)) {
            return Err(ConfigError::validation(format!(
                "{leaf} must use https unless the host is loopback"
            )));
        }
    }
    let has_signing = inline_signing.is_some() || !payments.signing_key_env.trim().is_empty();
    if (!payments.checkout_base_url.trim().is_empty() || !payments.topup_url.trim().is_empty())
        && !has_signing
    {
        return Err(ConfigError::validation(
            "payments.checkout_base_url and payments.topup_url require payments.signing_key or payments.signing_key_env",
        ));
    }
    Ok(())
}

/// Split an absolute endpoint into scheme, authority, and path.
///
/// Returns `None` for anything that is not an absolute http(s) URL: a
/// relative path, another scheme, an empty authority, and any query or
/// fragment are all refused. The check is textual and resolves no name.
fn split_endpoint(value: &str) -> Option<(&str, &str, &str)> {
    let value = value.trim();
    if value.len() > BILLING_ENDPOINT_MAX || value.contains(['?', '#']) {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    if !matches!(scheme, "https" | "http") {
        return None;
    }
    if rest.contains('@') {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }
    Some((scheme, authority, path))
}

/// The host part of an authority, without a port and without IPv6 brackets.
fn authority_host(authority: &str) -> &str {
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or_default();
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    }
}

/// Validate the billing section.
///
/// The check is pure: it reads no file and resolves no name. Credential
/// resolution happens at the paid profile's prerequisite, which is the only
/// place the section is used, so an unresolved environment variable is a
/// refusal to start rather than a silently empty header.
fn validate_billing(billing: &BillingConfig) -> Result<(), ConfigError> {
    if !(1..=60).contains(&billing.timeout_s) {
        return Err(ConfigError::validation(
            "billing.timeout_s must be between 1 and 60",
        ));
    }
    if !(1..=128).contains(&billing.batch_size) {
        return Err(ConfigError::validation(
            "billing.batch_size must be between 1 and 128",
        ));
    }
    // A blank inline secret is a half-written leaf, not a configured
    // credential: `resolved_token` drops it, so treating it as present here
    // would let validation pass and then refuse the profile for a token the
    // operator believes they set.
    let inline_token = billing
        .token
        .as_ref()
        .map(|secret| secret.expose_secret().trim().to_owned())
        .filter(|value| !value.is_empty());
    if billing.token.is_some() && inline_token.is_none() {
        return Err(ConfigError::validation("billing.token must not be empty"));
    }
    let has_inline = inline_token.is_some();
    let has_env = !billing.token_env.trim().is_empty();
    if has_inline && has_env {
        return Err(ConfigError::validation(
            "billing.token and billing.token_env are mutually exclusive",
        ));
    }
    if !billing.has_endpoint() {
        // A credential with no destination is a half-written section, not an
        // inert one: it is refused so the operator notices before a public
        // profile is selected.
        if has_inline || has_env {
            return Err(ConfigError::validation(
                "billing.endpoint must be set when a bearer credential is configured",
            ));
        }
        return Ok(());
    }
    if !has_inline && !has_env {
        return Err(ConfigError::validation(
            "billing.endpoint requires billing.token or billing.token_env",
        ));
    }
    let Some((scheme, authority, _path)) = split_endpoint(&billing.endpoint) else {
        return Err(ConfigError::validation(
            "billing.endpoint must be an absolute http(s) URL with a host and no query or fragment",
        ));
    };
    if scheme == "http" && !is_loopback_host(authority_host(authority)) {
        return Err(ConfigError::validation(
            "billing.endpoint must use https unless the host is loopback: a bearer credential on              a cleartext connection is a configuration defect",
        ));
    }
    Ok(())
}

/// Validate the email section.
///
/// The check is pure: it reads no file, resolves no name, and opens no socket.
/// A credential on a cleartext non-loopback connection is refused as a
/// configuration defect rather than accepted as a choice.
fn validate_email(email: &EmailConfig) -> Result<(), ConfigError> {
    if email.host.len() > EMAIL_HOST_MAX {
        return Err(ConfigError::validation(format!(
            "email.host must be at most {EMAIL_HOST_MAX} bytes"
        )));
    }
    if email.port == 0 {
        return Err(ConfigError::validation(
            "email.port must be between 1 and 65535",
        ));
    }
    if !(1..=60).contains(&email.timeout_s) {
        return Err(ConfigError::validation(
            "email.timeout_s must be between 1 and 60",
        ));
    }
    validate_enum(&email.tls, &["starttls", "implicit", "none"], "email.tls")?;
    let has_username = !email.username.trim().is_empty();
    // The same rule as the billing token: an empty inline secret resolves to
    // nothing, so it is refused here instead of producing a mailer that cannot
    // authenticate while the section looks complete.
    let inline_password = email
        .password
        .as_ref()
        .map(|secret| !secret.expose_secret().trim().is_empty())
        .unwrap_or(false);
    if email.password.is_some() && !inline_password {
        return Err(ConfigError::validation("email.password must not be empty"));
    }
    let has_password = inline_password || !email.password_env.trim().is_empty();
    if has_username != has_password {
        return Err(ConfigError::validation(
            "email.username and email.password or email.password_env must be set together",
        ));
    }
    if !email.from_address.is_empty() && !is_email_address(&email.from_address) {
        return Err(ConfigError::validation(
            "email.from_address must be one bounded address with exactly one at-sign",
        ));
    }
    if !email.enabled {
        return Ok(());
    }
    if email.host.trim().is_empty() {
        return Err(ConfigError::validation(
            "email.host must not be empty when email.enabled is true",
        ));
    }
    if !is_email_address(&email.from_address) {
        return Err(ConfigError::validation(
            "email.from_address must be one bounded address when email.enabled is true",
        ));
    }
    if email.tls == "none" && !is_loopback_host(&email.host) {
        return Err(ConfigError::validation(
            "email.tls = \"none\" is accepted only for a loopback email.host: a credential on a \
             cleartext non-loopback connection is a configuration defect",
        ));
    }
    Ok(())
}

/// Validate the registration section.
fn validate_registration(registration: &RegistrationConfig) -> Result<(), ConfigError> {
    if !registration.base_url.is_empty() {
        if registration.base_url.len() > REGISTRATION_BASE_URL_MAX {
            return Err(ConfigError::validation(format!(
                "registration.base_url must be at most {REGISTRATION_BASE_URL_MAX} bytes"
            )));
        }
        if !is_absolute_http_url(&registration.base_url) {
            return Err(ConfigError::validation(
                "registration.base_url must be an absolute http(s) URL with a host",
            ));
        }
        let rest = registration
            .base_url
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or_default();
        if registration.base_url.contains('#') {
            return Err(ConfigError::validation(
                "registration.base_url must not carry a fragment",
            ));
        }
        let authority = rest.split('/').next().unwrap_or_default();
        if authority.contains('@') {
            return Err(ConfigError::validation(
                "registration.base_url must not carry credentials",
            ));
        }
        // A query is refused anywhere in the value, not just in the
        // authority: `https://host/path?x=1` would otherwise pass and then
        // produce a link with two question marks.
        if registration.base_url.contains('?') {
            return Err(ConfigError::validation(
                "registration.base_url must not carry a query",
            ));
        }
    }
    if (registration.enabled || registration.invitations_enabled)
        && registration.base_url.trim().is_empty()
    {
        return Err(ConfigError::validation(
            "registration.base_url must be set when registration.enabled or registration.invitations_enabled is true",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelsConfig {
    pub refresh_interval_s: u64,
    pub expose_mode: String,
    pub startup_refresh: bool,
    pub stale_after_s: u64,
    pub allow_stale_catalog: bool,
    pub ping_retain_days: u64,
    pub collapse_models: bool,
    pub catalog_withdrawal_policy: String,
}
impl Default for ModelsConfig {
    fn default() -> Self {
        Self {
            refresh_interval_s: 300,
            expose_mode: "union".into(),
            startup_refresh: true,
            stale_after_s: 7200,
            allow_stale_catalog: true,
            ping_retain_days: 7,
            collapse_models: false,
            catalog_withdrawal_policy: "preserve_until_health".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct RoutingTraceConfig {
    pub mode: String,
    pub sample_rate: f64,
    pub include_score_components: bool,
    pub skip_above_lock_wait_p95_ms: f64,
    pub queue_capacity: u32,
    pub flush_interval_s: f64,
    pub max_batch_size: u32,
    pub shutdown_flush_timeout_s: f64,
    pub guard_queue_occupancy_threshold: f64,
    pub guard_oldest_event_age_s: f64,
    pub guard_cooldown_s: f64,
}
impl Default for RoutingTraceConfig {
    fn default() -> Self {
        Self {
            mode: "off".into(),
            sample_rate: 0.0,
            include_score_components: false,
            skip_above_lock_wait_p95_ms: 200.0,
            queue_capacity: 1000,
            flush_interval_s: 1.0,
            max_batch_size: 50,
            shutdown_flush_timeout_s: 5.0,
            guard_queue_occupancy_threshold: 0.8,
            guard_oldest_event_age_s: 30.0,
            guard_cooldown_s: 5.0,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct WireNegotiationConfig {
    pub enabled: bool,
    pub max_concurrent_per_provider: u8,
    pub min_negotiation_interval_s: f64,
    pub rejection_cooldown_s: f64,
    pub learned_preference_ttl_s: f64,
    pub cache_max_entries: u32,
}
impl Default for WireNegotiationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_concurrent_per_provider: 1,
            min_negotiation_interval_s: 1.0,
            rejection_cooldown_s: 300.0,
            learned_preference_ttl_s: 86_400.0,
            cache_max_entries: 2048,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct RoutingConfig {
    pub strategy: String,
    pub near_tie_epsilon: f64,
    pub max_retries_before_stream: u32,
    pub unknown_request_reservation_microdollars: u64,
    pub inflight_penalty: u64,
    pub health_penalty: u64,
    pub randomize_near_ties: bool,
    pub quota_exhausted_cooldown_seconds: f64,
    pub local_quota_mode: String,
    pub fairness_mode: String,
    pub fairness_epsilon: Option<f64>,
    pub fairness_scope: String,
    pub wire_negotiation: WireNegotiationConfig,
    pub trace: RoutingTraceConfig,
}
impl Default for RoutingConfig {
    fn default() -> Self {
        Self {
            strategy: "quota_fair".into(),
            near_tie_epsilon: 0.1,
            max_retries_before_stream: 3,
            unknown_request_reservation_microdollars: 1_000_000,
            inflight_penalty: 100_000,
            health_penalty: 500_000,
            randomize_near_ties: true,
            quota_exhausted_cooldown_seconds: 300.0,
            local_quota_mode: "score_only".into(),
            fairness_mode: "round_robin".into(),
            fairness_epsilon: None,
            fairness_scope: "provider_model_protocol".into(),
            wire_negotiation: WireNegotiationConfig::default(),
            trace: RoutingTraceConfig::default(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct PricingCatalogEntry {
    pub enabled: bool,
    pub priority: u32,
    pub ttl_seconds: u64,
    pub max_entries: u64,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub options: BTreeMap<String, toml::Value>,
}

impl std::fmt::Debug for PricingCatalogEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PricingCatalogEntry")
            .field("enabled", &self.enabled)
            .field("priority", &self.priority)
            .field("ttl_seconds", &self.ttl_seconds)
            .field("max_entries", &self.max_entries)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("options", &self.options)
            .finish()
    }
}
impl Default for PricingCatalogEntry {
    fn default() -> Self {
        Self {
            enabled: false,
            priority: 100,
            ttl_seconds: 86_400,
            max_entries: 4096,
            base_url: None,
            api_key: None,
            options: BTreeMap::new(),
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct PricingCatalogsConfig {
    pub openrouter: PricingCatalogEntry,
    pub opencode_zen: PricingCatalogEntry,
    pub aliases: Vec<BTreeMap<String, toml::Value>>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct PricingConfig {
    pub catalogs: PricingCatalogsConfig,
    pub fallback: String,
}
impl Default for PricingConfig {
    fn default() -> Self {
        Self {
            catalogs: PricingCatalogsConfig::default(),
            fallback: "generic_estimate".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct LimitsConfig {
    pub five_hour_microdollars: u64,
    pub weekly_microdollars: u64,
    pub monthly_microdollars: u64,
}
impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            five_hour_microdollars: 12_000_000,
            weekly_microdollars: 30_000_000,
            monthly_microdollars: 60_000_000,
        }
    }
}

/// Optional process-local fairness controls for authenticated inference.
/// Both rates use a 60-second token bucket; `None` keeps that rule disabled.
/// `max_tracked_principals` bounds per-principal fairness buckets, raw-body
/// active keys, policy snapshots, and requested-token buckets; live changes
/// apply to subsequent requests on the serving generation.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct AdmissionFairnessConfig {
    pub requests_per_minute_per_principal: Option<u32>,
    pub global_requests_per_minute: Option<u32>,
    pub max_tracked_principals: usize,
}

impl Default for AdmissionFairnessConfig {
    fn default() -> Self {
        Self {
            requests_per_minute_per_principal: None,
            global_requests_per_minute: None,
            max_tracked_principals: 4096,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct DispatchSpansConfig {
    pub sample_rate: f64,
    pub window_size: u32,
}
impl Default for DispatchSpansConfig {
    fn default() -> Self {
        Self {
            sample_rate: 0.0,
            window_size: 200,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct MetricsConfig {
    pub write_mode: String,
    pub flush_interval_s: u64,
    pub max_buffered_events: u64,
    pub timeseries_bucket_s: u64,
    pub trace_sample_rate: f64,
    pub aggregate_only: bool,
    pub rollup_retain_days: u64,
    pub operational_event_retain_days: u64,
    pub routing_decision_retain_days: u64,
    pub cleanup_interval_s: u64,
    pub cleanup_max_rows_per_pass: u64,
    pub event_loop_lag_enabled: bool,
    pub dispatch_spans: DispatchSpansConfig,
    pub detailed_span_sample_rate: Option<f64>,
}
impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            write_mode: "low_wear".into(),
            flush_interval_s: 120,
            max_buffered_events: 250,
            timeseries_bucket_s: 300,
            trace_sample_rate: 0.05,
            aggregate_only: true,
            rollup_retain_days: 90,
            operational_event_retain_days: 90,
            routing_decision_retain_days: 90,
            cleanup_interval_s: 86_400,
            cleanup_max_rows_per_pass: 5000,
            event_loop_lag_enabled: false,
            dispatch_spans: DispatchSpansConfig::default(),
            detailed_span_sample_rate: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct DashboardConfig {
    pub enabled: bool,
    pub public: bool,
    pub theme: String,
    /// Deprecated unused key: the dashboard always uses embedded assets.
    /// Retained for config compatibility; has no effect.
    pub themes_dir: Option<String>,
    pub retain_request_stats_days: u64,
    pub retain_event_days: u64,
    pub store_request_content: bool,
    pub refresh_interval_s: u64,
}
impl Default for DashboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            public: true,
            theme: "Cyber Red".into(),
            themes_dir: None,
            retain_request_stats_days: 30,
            retain_event_days: 90,
            store_request_content: false,
            refresh_interval_s: 60,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct SecurityConfig {
    pub allowed_hosts: Vec<String>,
    pub allow_insecure_web_auth: bool,
    pub cors_origins: Vec<String>,
    /// Literal proxy IPs whose single `X-Forwarded-Proto: https` value may
    /// establish the external scheme for browser authentication.
    pub trusted_proxies: Vec<String>,
    pub redact_headers: Vec<String>,
    pub persist_redacted_error_detail: bool,
}
impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            allowed_hosts: Vec::new(),
            cors_origins: Vec::new(),
            trusted_proxies: Vec::new(),
            allow_insecure_web_auth: false,
            redact_headers: vec!["authorization".into(), "x-api-key".into()],
            persist_redacted_error_detail: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProxyConfig {
    pub url: Option<String>,
    pub url_env: Option<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct AccountConfig {
    pub name: String,
    pub api_key: Option<SecretString>,
    pub api_key_env: String,
    pub enabled: bool,
    /// Retired: the key is accepted for one release, ignored, and never
    /// read. It is excluded from the serialized shape, so it is not a schema
    /// path and the reload policy carries no row for it.
    #[serde(skip_serializing, rename = "redistribution_approved")]
    pub retired_redistribution_approved: Option<bool>,
    pub weight: f64,
    pub five_hour_offset_microdollars: i64,
    pub weekly_offset_microdollars: i64,
    pub monthly_offset_microdollars: i64,
    pub proxy: Option<String>,
    pub proxy_url: Option<String>,
    pub proxy_url_env: Option<String>,
}

impl std::fmt::Debug for AccountConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountConfig")
            .field("name", &self.name)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("api_key_env", &self.api_key_env)
            .field("enabled", &self.enabled)
            .field("weight", &self.weight)
            .field(
                "five_hour_offset_microdollars",
                &self.five_hour_offset_microdollars,
            )
            .field(
                "weekly_offset_microdollars",
                &self.weekly_offset_microdollars,
            )
            .field(
                "monthly_offset_microdollars",
                &self.monthly_offset_microdollars,
            )
            .field("proxy", &self.proxy)
            .field("proxy_url", &self.proxy_url)
            .field("proxy_url_env", &self.proxy_url_env)
            .finish()
    }
}
impl Default for AccountConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            api_key: None,
            api_key_env: String::new(),
            enabled: true,
            retired_redistribution_approved: None,
            weight: 1.0,
            five_hour_offset_microdollars: 0,
            weekly_offset_microdollars: 0,
            monthly_offset_microdollars: 0,
            proxy: None,
            proxy_url: None,
            proxy_url_env: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderAdditionalAuthConfig {
    pub mode: String,
    pub header: String,
    pub scheme: String,
}
impl Default for ProviderAdditionalAuthConfig {
    fn default() -> Self {
        Self {
            mode: "bearer".into(),
            header: "Authorization".into(),
            scheme: "Bearer".into(),
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderAuthConfig {
    pub mode: String,
    pub header: String,
    pub scheme: String,
    pub additional: Vec<ProviderAdditionalAuthConfig>,
}
impl Default for ProviderAuthConfig {
    fn default() -> Self {
        Self {
            mode: "bearer".into(),
            header: "Authorization".into(),
            scheme: "Bearer".into(),
            additional: Vec::new(),
        }
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderStaticHeaderConfig {
    pub name: String,
    pub value: Option<SecretString>,
    pub value_env: Option<String>,
}

impl std::fmt::Debug for ProviderStaticHeaderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderStaticHeaderConfig")
            .field("name", &self.name)
            .field("value", &self.value.as_ref().map(|_| "[REDACTED]"))
            .field("value_env", &self.value_env)
            .finish()
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderWireSurfaceConfig {
    pub path_template: String,
    pub stream_path_template: Option<String>,
    pub priority: u32,
    pub auth: Option<ProviderAuthConfig>,
    pub headers: Vec<ProviderStaticHeaderConfig>,
    /// Historical `POST /v1/responses/compact` support on this surface.
    /// `compact_path_template` selects the upstream compact path; the flag
    /// must also be true before the coordinator forwards a compact operation
    /// natively. Both default to unsupported so existing providers keep the
    /// local-compaction contract until an operator opts in.
    pub supports_remote_compaction_v1: bool,
    pub compact_path_template: Option<String>,
    /// Current Codex v2 `compaction_trigger` items over the normal Responses
    /// endpoint. Never advertised until the complete request/result path is
    /// qualified end to end; the custom-provider default remains unsupported.
    pub supports_remote_compaction_v2: bool,
}
impl Default for ProviderWireSurfaceConfig {
    fn default() -> Self {
        Self {
            path_template: String::new(),
            stream_path_template: None,
            priority: 100,
            auth: None,
            headers: Vec::new(),
            supports_remote_compaction_v1: false,
            compact_path_template: None,
            supports_remote_compaction_v2: false,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ModelWirePreference {
    pub preferred_surface: String,
    pub fixed: bool,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderModelsEndpointConfig {
    pub method: String,
    pub path: String,
    pub body: Option<toml::Value>,
    pub query: BTreeMap<String, String>,
    pub required: bool,
}
impl Default for ProviderModelsEndpointConfig {
    fn default() -> Self {
        Self {
            method: "GET".into(),
            path: "/models".into(),
            body: None,
            query: BTreeMap::new(),
            required: true,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderStaticModelConfig {
    pub id: String,
    pub display_name: Option<String>,
    pub protocol: Option<String>,
    pub max_context_tokens: Option<u64>,
    pub max_input_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub supports_tools: Option<bool>,
    pub supports_vision: Option<bool>,
    pub source_metadata: BTreeMap<String, toml::Value>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderVerifyConfig {
    pub probe_model: Option<String>,
    pub probe_protocol: String,
    pub require_models: bool,
}
impl Default for ProviderVerifyConfig {
    fn default() -> Self {
        Self {
            probe_model: None,
            probe_protocol: "openai".into(),
            require_models: true,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderStreamTimeoutConfig {
    pub first_byte_timeout_s: Option<f64>,
    pub idle_timeout_s: Option<f64>,
    pub max_lifetime_s: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderConfig {
    pub id: String,
    pub base_url: String,
    pub protocols: Vec<String>,
    pub kind: Option<String>,
    pub openai_path: String,
    pub anthropic_path: String,
    pub responses_path: Option<String>,
    pub models_method: String,
    pub models_path: String,
    pub connect_timeout_s: f64,
    pub read_timeout_s: f64,
    pub write_timeout_s: f64,
    pub pool_timeout_s: f64,
    pub stream_completion_policy: String,
    pub stream_timeouts: ProviderStreamTimeoutConfig,
    pub max_connections: u32,
    pub max_keepalive: u32,
    pub keepalive_timeout_s: f64,
    pub routing_priority: u32,
    pub accounts: Vec<AccountConfig>,
    pub model_overrides: BTreeMap<String, ModelOverrideConfig>,
    pub model_capabilities: BTreeMap<String, ModelCapabilitiesOverrideConfig>,
    pub wire_surfaces: BTreeMap<String, ProviderWireSurfaceConfig>,
    pub model_wire: BTreeMap<String, ModelWirePreference>,
    pub auth: ProviderAuthConfig,
    pub headers: Vec<ProviderStaticHeaderConfig>,
    pub models_endpoint: Option<ProviderModelsEndpointConfig>,
    pub static_models: Vec<ProviderStaticModelConfig>,
    /// Exact downstream model identifiers whose upstream embedding endpoint
    /// and response behavior have been operator-qualified. This is a strict
    /// allowlist; chat capability never implies embedding support.
    pub embedding_models: BTreeSet<String>,
    /// Explicit OpenAI-compatible embeddings route, for example
    /// `/v1/embeddings`. No route is guessed from the chat path.
    pub embeddings_path: Option<String>,
    pub verify: ProviderVerifyConfig,
    pub budget: ProviderBudgetConfig,
}
impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            base_url: String::new(),
            protocols: vec!["openai".into()],
            kind: None,
            openai_path: "/chat/completions".into(),
            anthropic_path: "/messages".into(),
            responses_path: None,
            models_method: "GET".into(),
            models_path: "/models".into(),
            connect_timeout_s: 5.0,
            read_timeout_s: 300.0,
            write_timeout_s: 30.0,
            pool_timeout_s: 30.0,
            stream_completion_policy: "strict".into(),
            stream_timeouts: ProviderStreamTimeoutConfig::default(),
            max_connections: 32,
            max_keepalive: 8,
            keepalive_timeout_s: 30.0,
            routing_priority: 0,
            accounts: Vec::new(),
            model_overrides: BTreeMap::new(),
            model_capabilities: BTreeMap::new(),
            wire_surfaces: BTreeMap::new(),
            model_wire: BTreeMap::new(),
            auth: ProviderAuthConfig::default(),
            headers: Vec::new(),
            models_endpoint: None,
            static_models: Vec::new(),
            embedding_models: BTreeSet::new(),
            embeddings_path: None,
            verify: ProviderVerifyConfig::default(),
            budget: ProviderBudgetConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderBudgetConfig {
    /// Operator-specified conservative price ceiling for this provider in
    /// microdollars per million tokens. This is the ONLY price source hard
    /// USD budget rules trust: estimator fallbacks (EWMA, family, generic)
    /// are never a hard price. `None` means unknown price, so hard USD
    /// admission fails closed for this provider. `Some(0)` is an explicit
    /// verified zero-cost declaration (free local model), distinct from
    /// unknown. Applies to every model dispatched to this provider, so it
    /// must cover the most expensive one; per-model refinement is a
    /// non-goal. Live-reloadable like other provider fields; each admitted
    /// request snapshots the tariff of its generation, and in-flight holds
    /// keep their original reservation.
    pub max_microdollars_per_million_tokens: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelLimitOverrideConfig {
    pub max_context_tokens: Option<u64>,
    pub max_input_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub enforce_context_limit: bool,
}
impl Default for ModelLimitOverrideConfig {
    fn default() -> Self {
        Self {
            max_context_tokens: None,
            max_input_tokens: None,
            max_output_tokens: None,
            enforce_context_limit: true,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelOverrideConfig {
    pub max_context_tokens: Option<u64>,
    pub max_input_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub enforce_context_limit: bool,
    pub protocol: Option<String>,
    pub input_price_per_1k: Option<f64>,
    pub output_price_per_1k: Option<f64>,
    pub cache_read_per_million_microdollars: Option<u64>,
    pub cache_write_per_million_microdollars: Option<u64>,
}
impl Default for ModelOverrideConfig {
    fn default() -> Self {
        Self {
            max_context_tokens: None,
            max_input_tokens: None,
            max_output_tokens: None,
            enforce_context_limit: true,
            protocol: None,
            input_price_per_1k: None,
            output_price_per_1k: None,
            cache_read_per_million_microdollars: None,
            cache_write_per_million_microdollars: None,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ThinkingCapabilityOverrideConfig {
    pub status: Option<String>,
    pub source: Option<String>,
    pub native_protocols: Option<Vec<String>>,
    pub budget_tokens_min: Option<u64>,
    pub budget_tokens_max: Option<u64>,
    pub supported_efforts: Option<Vec<String>>,
    pub effort_to_budget_tokens: Option<BTreeMap<String, u64>>,
    pub toggle: Option<String>,
    pub effort: Option<String>,
    pub budget: Option<String>,
    pub notes: Option<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct MediaCapabilityOverrideConfig {
    pub base64: Option<bool>,
    pub url: Option<bool>,
    pub max_source_bytes: Option<u64>,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct MultimodalCapabilityOverrideConfig {
    pub image_input: Option<MediaCapabilityOverrideConfig>,
    pub document_input: Option<MediaCapabilityOverrideConfig>,
    pub audio_input: Option<MediaCapabilityOverrideConfig>,
    pub non_text_tool_result: Option<bool>,
    pub max_serialized_request_bytes: Option<u64>,
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ModelCapabilitiesOverrideConfig {
    pub thinking: Option<ThinkingCapabilityOverrideConfig>,
    pub transcoding: Option<toml::Value>,
    pub multimodal: Option<MultimodalCapabilityOverrideConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct NetworkConfig {
    pub connect_timeout_s: f64,
    pub read_timeout_s: f64,
    pub max_connections: u32,
    pub max_keepalive: u32,
    pub keepalive_expiry_s: f64,
}
impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            connect_timeout_s: 10.0,
            read_timeout_s: 30.0,
            max_connections: 8,
            max_keepalive: 2,
            keepalive_expiry_s: 90.0,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct MaintenanceBudgetConfig {
    pub max_rows_per_batch: u32,
    pub max_batches_per_tick: u32,
    pub max_tick_duration_ms: f64,
    pub contention_defer_above_lock_wait_p95_ms: f64,
    pub max_deferral_age_s: f64,
    pub p0_max_rows_per_batch: u32,
    pub p0_max_batches_per_tick: u32,
    pub p0_max_tick_duration_ms: f64,
}
impl Default for MaintenanceBudgetConfig {
    fn default() -> Self {
        Self {
            max_rows_per_batch: 500,
            max_batches_per_tick: 4,
            max_tick_duration_ms: 500.0,
            contention_defer_above_lock_wait_p95_ms: 200.0,
            max_deferral_age_s: 3600.0,
            p0_max_rows_per_batch: 1000,
            p0_max_batches_per_tick: 2,
            p0_max_tick_duration_ms: 1000.0,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct BackupConfig {
    pub enabled: bool,
    pub interval_s: u64,
    pub retain_count: u64,
    pub startup_delay_s: u64,
    pub directory: Option<String>,
    pub include_env: bool,
}
impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_s: 86_400,
            retain_count: 14,
            startup_delay_s: 300,
            directory: None,
            include_env: true,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct UpdateCheckerConfig {
    pub enabled: bool,
}

/// Explicit advertised integration endpoint for remote clients.
///
/// `[server].host`/`port` describe the local listen socket. This section
/// describes the URL desktop clients should place in provider configuration
/// (DNS, reverse proxy, Tailscale/WireGuard, LAN interface). It never changes
/// the listening socket or request runtime.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct IntegrationsConfig {
    pub advertise_base_url: Option<String>,
}

/// Retired `[tools]` switches. Parsing remains so an old file can be
/// rejected. True execution switches fail validation; false or absent
/// starts nothing.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ToolBackendConfig {
    pub enabled: bool,
    pub gateway_enabled: bool,
    pub hosted_execution_enabled: bool,
    pub hosted_models: Vec<String>,
    pub base_url: String,
    pub connect_timeout_s: f64,
    pub read_timeout_s: f64,
}

impl Default for ToolBackendConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            gateway_enabled: false,
            hosted_execution_enabled: false,
            hosted_models: Vec::new(),
            base_url: "http://127.0.0.1:11320/mcp".into(),
            connect_timeout_s: 2.0,
            read_timeout_s: 3.0,
        }
    }
}

/// Maximum advertised integration URL bytes (matches portable profile bound).
pub const MAX_ADVERTISE_BASE_URL_BYTES: usize = 2048;

/// Validate and deterministically normalize an advertised integration URL.
///
/// Rules: absolute `http://`/`https://`, authority/host required, no userinfo
/// (`@`), no fragment (`#`), no query (`?`), no whitespace/control, bounded
/// length, trailing slash stripped, and normalized to the EggPool API root
/// (`.../v1`). A bare host (`https://pool.example`) normalizes to
/// `https://pool.example/v1`; a `.../v1` path (including reverse-proxy
/// prefixes like `/prefix/v1`) is preserved; arbitrary paths are rejected
/// rather than silently rewritten.
pub fn normalize_advertise_base_url(raw: &str) -> Result<String, ConfigError> {
    if raw.is_empty() || raw.len() > MAX_ADVERTISE_BASE_URL_BYTES {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url has invalid length",
        ));
    }
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must not contain whitespace or control characters",
        ));
    }
    if raw.contains('#') {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must not contain a fragment",
        ));
    }
    if raw.contains('?') {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must not contain a query",
        ));
    }
    let lower = raw.to_ascii_lowercase();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must be an absolute http:// or https:// URL",
        ));
    };
    // Normalize scheme to lowercase; preserve authority/path case.
    let scheme = lower[..scheme_len].to_owned();
    let trimmed = raw.trim_end_matches('/');
    if trimmed.len() <= scheme_len {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must contain an authority/host",
        ));
    }
    let rest_original = &trimmed[scheme_len..];
    if rest_original.is_empty() {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must contain an authority/host",
        ));
    }
    // Authority is up to the first '/'; remainder is the path (query/fragment
    // already rejected above).
    let authority_end = rest_original.find('/').unwrap_or(rest_original.len());
    let authority = &rest_original[..authority_end];
    let path = &rest_original[authority_end..];
    if authority.is_empty() || authority.starts_with(':') || authority.starts_with('/') {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must contain an authority/host",
        ));
    }
    if authority.contains('@') {
        return Err(ConfigError::validation(
            "integrations.advertise_base_url must not contain userinfo credentials",
        ));
    }
    // Recombine with lowercased scheme for determinism.
    let normalized_base = format!("{scheme}{rest_original}");
    if path.is_empty() {
        return Ok(format!("{normalized_base}/v1"));
    }
    if path == "/v1" || path.ends_with("/v1") {
        return Ok(normalized_base);
    }
    Err(ConfigError::validation(
        "integrations.advertise_base_url must be a bare host or end with /v1",
    ))
}

/// Shared loopback-host check for bind and advertisement paths.
///
/// Covers `localhost` (case-insensitive), the full `127.0.0.0/8` range,
/// `::1` (including `0:0:0:0:0:0:0:1`), and IPv4-mapped loopback
/// (`::ffff:127.0.0.1` and the full mapped `127/8` range).
pub fn is_loopback_host(host: &str) -> bool {
    let normalized = host.trim().trim_matches(['[', ']']);
    if normalized.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let without_zone = normalized.split('%').next().unwrap_or(normalized);
    if let Ok(addr) = without_zone.parse::<std::net::IpAddr>() {
        match addr {
            std::net::IpAddr::V4(v4) => return v4.is_loopback(),
            std::net::IpAddr::V6(v6) => {
                if v6.is_loopback() {
                    return true;
                }
                // IPv4-mapped loopback (`::ffff:127.0.0.1`, full 127/8).
                if let Some(mapped) = v6.to_ipv4_mapped()
                    && mapped.is_loopback()
                {
                    return true;
                }
            }
        }
    }
    // Fall back to textual 127/8 and mapped forms when parsing fails
    // (e.g. zone IDs or unusual bracketing).
    let lower = without_zone.to_ascii_lowercase();
    if lower == "::1" || lower == "0:0:0:0:0:0:0:1" {
        return true;
    }
    if let Some(mapped) = lower.strip_prefix("::ffff:") {
        let mapped = mapped.trim_matches(['[', ']']);
        if let Ok(addr) = mapped.parse::<std::net::IpAddr>() {
            return addr.is_loopback();
        }
        return is_dotted_quad_first_octet(mapped, 127);
    }
    // Textual `127/8` fallback for forms the strict parse above rejected
    // (zone IDs, unusual bracketing). It must stay anchored to a real
    // dotted-quad: a bare string-shape match treats any four-label hostname
    // starting with `127` (`127.attacker.example.com`) as loopback, which
    // would silently skip the bind-address API-key gate. A host that does
    // not parse as an address literal is never loopback.
    is_dotted_quad_first_octet(&lower, 127)
}

/// Render a configured host for use as an HTTP URL authority host.
///
/// IPv6 literals are bracketed exactly once; an already bracketed host is
/// normalized to one bracket pair. IPv4 addresses and hostnames are returned
/// unchanged. Surrounding whitespace is trimmed.
pub fn http_authority_host(host: &str) -> String {
    let trimmed = host.trim();
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(trimmed);
    if unbracketed.contains(':') {
        format!("[{unbracketed}]")
    } else {
        unbracketed.to_owned()
    }
}

/// Whether `host` is exactly four decimal octets whose first octet is
/// `expected`. Anything else (a hostname, a different label count, a
/// non-numeric or out-of-range octet) is not a dotted quad.
fn is_dotted_quad_first_octet(host: &str, expected: u8) -> bool {
    let octets: Vec<&str> = host.split('.').collect();
    octets.len() == 4
        && octets
            .iter()
            .all(|octet| !octet.is_empty() && octet.bytes().all(|byte| byte.is_ascii_digit()))
        && octets[0].parse::<u8>().is_ok_and(|first| first == expected)
        && octets[1..].iter().all(|octet| octet.parse::<u8>().is_ok())
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelInfoSourceConfig {
    pub enabled: bool,
    pub priority: u32,
    pub ttl_seconds: u64,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub api_key_env: Option<String>,
    pub max_entries: u64,
    pub options: BTreeMap<String, toml::Value>,
}

impl std::fmt::Debug for ModelInfoSourceConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelInfoSourceConfig")
            .field("enabled", &self.enabled)
            .field("priority", &self.priority)
            .field("ttl_seconds", &self.ttl_seconds)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("api_key_env", &self.api_key_env)
            .field("max_entries", &self.max_entries)
            .field("options", &self.options)
            .finish()
    }
}
impl Default for ModelInfoSourceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            priority: 100,
            ttl_seconds: 86_400,
            base_url: None,
            api_key: None,
            api_key_env: None,
            max_entries: 4096,
            options: BTreeMap::new(),
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelInfoSourcesConfig {
    pub provider_catalog: ModelInfoSourceConfig,
    pub openrouter: ModelInfoSourceConfig,
    pub artificial_analysis: ModelInfoSourceConfig,
    pub huggingface: ModelInfoSourceConfig,
}
impl Default for ModelInfoSourcesConfig {
    fn default() -> Self {
        Self {
            provider_catalog: ModelInfoSourceConfig {
                priority: 0,
                ttl_seconds: 300,
                ..Default::default()
            },
            openrouter: Default::default(),
            artificial_analysis: ModelInfoSourceConfig {
                enabled: false,
                priority: 50,
                ..Default::default()
            },
            huggingface: ModelInfoSourceConfig {
                enabled: false,
                priority: 200,
                ttl_seconds: 604_800,
                ..Default::default()
            },
        }
    }
}
impl ModelInfoSourcesConfig {
    /// Enabled external model-info sources that have no fetcher in this build.
    pub fn enabled_external_sources(&self) -> Vec<&'static str> {
        [
            ("openrouter", self.openrouter.enabled),
            ("artificial_analysis", self.artificial_analysis.enabled),
            ("huggingface", self.huggingface.enabled),
        ]
        .into_iter()
        .filter_map(|(name, enabled)| enabled.then_some(name))
        .collect()
    }

    /// A truthful, secret-free notice for sources configured but not fetched.
    pub fn external_source_notice(&self) -> Option<String> {
        let enabled = self.enabled_external_sources();
        if enabled.is_empty() {
            return None;
        }
        let source_word = if enabled.len() == 1 {
            "source"
        } else {
            "sources"
        };
        let verb = if enabled.len() == 1 { "has" } else { "have" };
        Some(format!(
            "Enabled external model-info {source_word} ({}) {verb} no fetcher in this build and will publish nothing.",
            enabled.join(", ")
        ))
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelInfoAliasConfig {
    pub provider_id: String,
    pub model_id: String,
    pub source: String,
    pub source_model_id: String,
    pub confidence: String,
    pub notes: Option<String>,
}
impl Default for ModelInfoAliasConfig {
    fn default() -> Self {
        Self {
            provider_id: String::new(),
            model_id: String::new(),
            source: String::new(),
            source_model_id: String::new(),
            confidence: "curated".into(),
            notes: None,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ModelInfoOverrideConfig {
    pub summary: Option<String>,
    pub family: Option<String>,
    pub display_name: Option<String>,
    pub notes: Option<String>,
    pub hide_benchmark_sources: bool,
    pub status_override: Option<String>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelInfoConfig {
    pub enabled: bool,
    pub startup_refresh: bool,
    pub known_ttl_s: u64,
    pub partial_ttl_s: u64,
    pub sparse_new_initial_ttl_s: u64,
    pub sparse_new_later_ttl_s: u64,
    pub sparse_new_accelerated_days: u64,
    pub conflict_ttl_s: u64,
    pub max_models_per_cycle: u64,
    /// Retired: accepted for one release, ignored, and never read.
    #[serde(skip_serializing, rename = "refresh_interval_s")]
    pub retired_refresh_interval_s: Option<u64>,
    /// Retired: accepted for one release, ignored, and never read.
    #[serde(skip_serializing, rename = "include_in_models_endpoint")]
    pub retired_include_in_models_endpoint: Option<bool>,
    /// Retired: accepted for one release, ignored, and never read.
    #[serde(skip_serializing, rename = "store_raw_observations")]
    pub retired_store_raw_observations: Option<bool>,
    pub sources: ModelInfoSourcesConfig,
    pub aliases: Vec<ModelInfoAliasConfig>,
    pub overrides: BTreeMap<String, ModelInfoOverrideConfig>,
}
impl Default for ModelInfoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            startup_refresh: true,
            known_ttl_s: 86_400,
            partial_ttl_s: 43_200,
            sparse_new_initial_ttl_s: 3600,
            sparse_new_later_ttl_s: 21_600,
            sparse_new_accelerated_days: 7,
            conflict_ttl_s: 7200,
            max_models_per_cycle: 50,
            retired_refresh_interval_s: None,
            retired_include_in_models_endpoint: None,
            retired_store_raw_observations: None,
            sources: Default::default(),
            aliases: Vec::new(),
            overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderControlPolicyConfig {
    pub unsupported_control: String,
    pub unknown_contract: String,
    pub allow_compatibility_retry: bool,
}
impl Default for ProviderControlPolicyConfig {
    fn default() -> Self {
        Self {
            unsupported_control: "reject".into(),
            unknown_contract: "allow_with_warning".into(),
            allow_compatibility_retry: false,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct CapabilityPolicy {
    pub unsupported_thinking: String,
    pub unknown_thinking: String,
    pub mixed_collapsed_thinking: String,
}
impl Default for CapabilityPolicy {
    fn default() -> Self {
        Self {
            unsupported_thinking: "reject".into(),
            unknown_thinking: "reject".into(),
            mixed_collapsed_thinking: "filter".into(),
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct TranscoderFeatures {
    pub tools: bool,
    pub vision: bool,
    pub thinking: bool,
    pub structured_outputs: bool,
    pub anthropic_primitives: bool,
}
impl Default for TranscoderFeatures {
    fn default() -> Self {
        Self {
            tools: true,
            vision: false,
            thinking: true,
            structured_outputs: false,
            anthropic_primitives: false,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ThinkingBudgetDefaults {
    pub low: u64,
    pub medium: u64,
    pub high: u64,
}
impl Default for ThinkingBudgetDefaults {
    fn default() -> Self {
        Self {
            low: 1024,
            medium: 4096,
            high: 16_384,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct OpenaiReasoningFields {
    pub non_stream: Vec<String>,
    pub stream_delta: Vec<String>,
    pub emit_compat_aliases: bool,
}
impl Default for OpenaiReasoningFields {
    fn default() -> Self {
        Self {
            non_stream: vec!["reasoning_content".into()],
            stream_delta: vec!["reasoning".into()],
            emit_compat_aliases: false,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct TranscoderPolicy {
    pub enabled: bool,
    pub loss_policy: String,
    pub prefer_native: bool,
    pub features: TranscoderFeatures,
    pub capability_policy: CapabilityPolicy,
    pub thinking_budget_defaults: ThinkingBudgetDefaults,
    pub budget_resolution_policy: String,
    pub openai_reasoning_fields: OpenaiReasoningFields,
    pub provider_control_policy: ProviderControlPolicyConfig,
}
impl Default for TranscoderPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            loss_policy: "warn".into(),
            prefer_native: true,
            features: Default::default(),
            capability_policy: Default::default(),
            thinking_budget_defaults: Default::default(),
            budget_resolution_policy: "lenient".into(),
            openai_reasoning_fields: Default::default(),
            provider_control_policy: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct ModelRouteConfig {
    pub model: String,
    pub description: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct ModelRouterConfig {
    pub selector_model: String,
    pub default_model: String,
    pub routes: BTreeMap<String, ModelRouteConfig>,
    pub sticky: bool,
    pub affinity_ttl_s: f64,
    pub selector_timeout_s: f64,
    pub max_input_bytes: u64,
    pub repair_attempts: u8,
}
impl Default for ModelRouterConfig {
    fn default() -> Self {
        Self {
            selector_model: String::new(),
            default_model: String::new(),
            routes: BTreeMap::new(),
            sticky: true,
            affinity_ttl_s: 43_200.0,
            selector_timeout_s: 2.0,
            max_input_bytes: 2048,
            repair_attempts: 1,
        }
    }
}

pub(crate) fn model_router_policy(
    router: &ModelRouterConfig,
) -> eggpool_model_routing::ModelRouterPolicy {
    eggpool_model_routing::ModelRouterPolicy {
        selector_model: router.selector_model.clone(),
        default_model: router.default_model.clone(),
        routes: router
            .routes
            .iter()
            .map(|(label, route)| {
                (
                    label.clone(),
                    eggpool_model_routing::ModelRoutePolicy {
                        model: route.model.clone(),
                        description: route.description.clone(),
                    },
                )
            })
            .collect(),
        sticky: router.sticky,
        affinity_ttl_s: router.affinity_ttl_s,
        selector_timeout_s: router.selector_timeout_s,
        max_input_bytes: router.max_input_bytes,
        repair_attempts: router.repair_attempts,
    }
}

fn model_router_policies(
    routers: &BTreeMap<String, ModelRouterConfig>,
) -> BTreeMap<String, eggpool_model_routing::ModelRouterPolicy> {
    routers
        .iter()
        .map(|(virtual_model, router)| (virtual_model.clone(), model_router_policy(router)))
        .collect()
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub deployment: DeploymentConfig,
    pub cluster: ClusterConfig,
    pub public_site: PublicSiteConfig,
    pub public_stats: PublicStatsConfig,
    pub email: EmailConfig,
    pub registration: RegistrationConfig,
    pub billing: BillingConfig,
    pub payments: PaymentsConfig,
    pub server: ServerConfig,
    pub upstream: UpstreamConfig,
    pub database: DatabaseConfig,
    pub models: ModelsConfig,
    pub model_routers: BTreeMap<String, ModelRouterConfig>,
    pub routing: RoutingConfig,
    pub limits: LimitsConfig,
    pub admission_fairness: AdmissionFairnessConfig,
    pub pricing: PricingConfig,
    pub dashboard: DashboardConfig,
    pub security: SecurityConfig,
    pub metrics: MetricsConfig,
    pub maintenance: MaintenanceBudgetConfig,
    pub backup: BackupConfig,
    pub readiness_probe: ReadinessProbeConfig,
    pub network: NetworkConfig,
    pub proxies: BTreeMap<String, ProxyConfig>,
    pub accounts: Vec<AccountConfig>,
    pub providers: BTreeMap<String, ProviderConfig>,
    pub model_overrides: BTreeMap<String, ModelOverrideConfig>,
    pub model_capabilities: BTreeMap<String, ModelCapabilitiesOverrideConfig>,
    pub transcoder: TranscoderPolicy,
    pub model_info: ModelInfoConfig,
    pub update_checker: UpdateCheckerConfig,
    pub integrations: IntegrationsConfig,
    pub tools: ToolBackendConfig,
}

pub type AppConfig = Config;

impl Config {
    /// The profile this configuration selects.
    ///
    /// An unvalidated configuration whose value is unrecognized falls back to
    /// `local`, which is the closed posture: an unknown value can never widen
    /// exposure. Load-time validation rejects it long before this is read.
    ///
    /// This answers *which* profile is configured. Whether the instance may
    /// start under it is a separate question answered by
    /// [`crate::deployment::resolve`], which configuration validation and the
    /// generation factory both call. Keeping the two apart is what lets a
    /// selection policy reason about an operator-public posture before the
    /// milestone that makes such an instance startable.
    pub fn deployment_profile(&self) -> crate::deployment::DeploymentProfile {
        crate::deployment::DeploymentProfile::parse(&self.deployment.profile).unwrap_or_default()
    }

    /// Resolve the configured capacity posture. This accessor is
    /// deterministic and performs no network or database I/O; validation and
    /// operator diagnostics share the same owner.
    pub fn capacity(&self) -> Result<crate::deployment::ResolvedCapacity, ConfigError> {
        self.capacity_near(None)
    }

    /// Resolve the configured capacity posture, resolving environment-backed
    /// proxy references from the process environment and the config-adjacent
    /// env file.
    pub fn capacity_near(
        &self,
        config_path: Option<&Path>,
    ) -> Result<crate::deployment::ResolvedCapacity, ConfigError> {
        crate::deployment::resolve_capacity_near(self, config_path)
            .map_err(|error| ConfigError::validation(error.to_string()))
    }

    /// Resolve the configured cluster coordination mode.
    ///
    /// An unrecognized value is refused at validation; before validation it
    /// falls back to `single`, the closed process-local behavior.
    pub fn cluster_mode(&self) -> Result<ClusterMode, ConfigError> {
        ClusterMode::parse(&self.cluster.mode).ok_or_else(|| {
            ConfigError::validation(format!(
                "cluster.mode must be one of {}; got {}",
                ClusterMode::accepted_values(),
                bounded_config_value(&self.cluster.mode)
            ))
        })
    }

    /// The validated mode, or the closed single-node default when this
    /// configuration has not been validated yet.
    pub fn resolved_cluster_mode(&self) -> ClusterMode {
        self.cluster_mode().unwrap_or_default()
    }

    /// Compile the optional virtual-router registry before publishing a
    /// configuration candidate.  Compilation is structural only and never
    /// queries catalog/provider state.
    pub fn compile_model_router_registry(
        &self,
    ) -> Result<crate::model_router::ModelRouterRegistry, ConfigError> {
        let policies = model_router_policies(&self.model_routers);
        eggpool_model_routing::ModelRouterRegistry::from_policies(&policies)
            .map_err(|error| ConfigError::validation(error.to_string()))
    }

    /// Resolve an account's explicit outbound proxy using the established
    /// precedence contract.  Environment values are trimmed at the boundary;
    /// inline values are retained exactly and are validated by the transport
    /// constructor.  Secret values never appear in the returned errors.
    pub fn resolve_account_proxy_url(
        &self,
        account: &AccountConfig,
    ) -> Result<Option<String>, ConfigError> {
        self.resolve_account_proxy_url_near(account, None)
    }

    /// Resolve an account's explicit outbound proxy using the established
    /// precedence contract, resolving environment-backed leaves from the
    /// process environment and the config-adjacent env file.
    pub fn resolve_account_proxy_url_near(
        &self,
        account: &AccountConfig,
        config_path: Option<&Path>,
    ) -> Result<Option<String>, ConfigError> {
        if let Some(proxy_url) = &account.proxy_url {
            return Ok(Some(proxy_url.clone()));
        }
        if let Some(env_name) = &account.proxy_url_env {
            return Self::resolve_proxy_url_env(env_name, &account.name, config_path).map(Some);
        }
        let Some(proxy_name) = &account.proxy else {
            return Ok(None);
        };
        let Some(proxy) = self.proxies.get(proxy_name) else {
            return Err(ConfigError::validation(
                "account references an unknown proxy",
            ));
        };
        if let Some(proxy_url) = &proxy.url {
            return Ok(Some(proxy_url.clone()));
        }
        let Some(env_name) = &proxy.url_env else {
            return Err(ConfigError::validation("proxy url_env is not set"));
        };
        Self::resolve_proxy_url_env(env_name, &account.name, config_path).map(Some)
    }

    fn resolve_proxy_url_env(
        env_name: &str,
        account_name: &str,
        config_path: Option<&Path>,
    ) -> Result<String, ConfigError> {
        let value = secret_from_env(config_path, env_name);
        Self::resolve_proxy_url_env_value(env_name, account_name, value)
    }

    fn resolve_proxy_url_env_value(
        env_name: &str,
        account_name: &str,
        value: Option<String>,
    ) -> Result<String, ConfigError> {
        let value = value.ok_or_else(|| {
            ConfigError::validation(format!(
                "Account {account_name:?} references proxy env var {env_name:?}, but it is not set"
            ))
        })?;
        if value.is_empty() {
            return Err(ConfigError::validation(format!(
                "Account {account_name:?} references proxy env var {env_name:?}, but it is not set"
            )));
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(ConfigError::validation(format!(
                "Account {account_name:?} references proxy env var {env_name:?}, but it is whitespace-only"
            )));
        }
        Ok(trimmed.to_owned())
    }

    pub fn from_toml(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        if !path.exists() {
            return Err(ConfigError::FileNotFound {
                path: path.display().to_string(),
            });
        }
        let content = fs::read_to_string(path).map_err(|error| ConfigError::Read {
            path: path.display().to_string(),
            detail: error.kind().to_string(),
        })?;
        Self::from_toml_bytes(path, content.as_bytes())
    }

    /// Parse and validate already-read TOML while retaining the canonical
    /// path in secret-free diagnostics.  Reload callers use this to avoid a
    /// second read between digest verification and candidate construction.
    pub fn from_toml_bytes(path: impl AsRef<Path>, content: &[u8]) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let content = std::str::from_utf8(content).map_err(|error| ConfigError::Parse {
            path: path.display().to_string(),
            detail: format!(
                "content is not valid UTF-8 (valid up to byte {})",
                error.valid_up_to()
            ),
        })?;
        let value: toml::Value =
            content
                .parse()
                .map_err(|error: toml::de::Error| ConfigError::Parse {
                    path: path.display().to_string(),
                    detail: error.to_string(),
                })?;
        let mut config: Self = value.try_into().map_err(|error: toml::de::Error| {
            ConfigError::validation(format!(
                "configuration contains an unsupported field, type, or value: {error}"
            ))
        })?;
        config.validate_near(Some(path))?;
        if config.server.port == 0 {
            return Err(ConfigError::validation(
                "server.port must be between 1 and 65535 in production configuration",
            ));
        }
        Ok(config)
    }

    pub fn validate(&mut self) -> Result<(), ConfigError> {
        self.validate_near(None)
    }

    /// Validate the configuration, resolving environment-backed secret
    /// references from the process environment and the config-adjacent env
    /// file.
    pub fn validate_near(&mut self, config_path: Option<&Path>) -> Result<(), ConfigError> {
        // Exposure posture first: a configuration that names an unimplemented
        // profile must never reach account, model, or account-credential work
        // that assumes an ordinary `local` instance.
        self.deployment.resolve_near(self, config_path)?;
        crate::deployment::resolve_capacity_near(self, config_path)
            .map_err(|error| ConfigError::validation(error.to_string()))?;
        let cluster_mode = self.cluster_mode()?;
        if cluster_mode == ClusterMode::Multi {
            if !self.deployment_profile().is_operator_public() {
                return Err(ConfigError::validation(
                    "cluster.mode = \"multi\" requires an operator-public deployment profile",
                ));
            }
            if self.database.backend != DatabaseBackend::Postgres {
                return Err(ConfigError::validation(
                    "cluster.mode = \"multi\" requires database.backend = \"postgres\"",
                ));
            }
            if !cfg!(feature = "postgres") {
                return Err(ConfigError::validation(
                    "cluster.mode = \"multi\" requires the 'postgres' feature",
                ));
            }
        }
        validate_public_site(&self.public_site)?;
        validate_public_stats(&self.public_stats)?;
        validate_email(&self.email)?;
        validate_registration(&self.registration)?;
        validate_billing(&self.billing)?;
        validate_payments(&self.payments)?;
        // The two leaves have different ceilings, because they measure
        // different things. The per-principal rate is one caller's share of
        // the instance, so sixty thousand a minute is already an extreme
        // ceiling for a single caller. The global rate is the instance's own
        // envelope: a public deployment sized for several thousand requests
        // per second needs a ceiling the code-owned default sits below, and
        // the operator must be able to express a larger envelope explicitly.
        // The code-owned default is therefore never stricter than the
        // operator's own maximum.
        for (name, rate, maximum) in [
            (
                "admission_fairness.requests_per_minute_per_principal",
                self.admission_fairness.requests_per_minute_per_principal,
                60_000_u32,
            ),
            (
                "admission_fairness.global_requests_per_minute",
                self.admission_fairness.global_requests_per_minute,
                600_000,
            ),
        ] {
            if rate.is_some_and(|rate| rate == 0 || rate > maximum) {
                return Err(ConfigError::validation(format!(
                    "{name} must be between 1 and {maximum} when set"
                )));
            }
        }
        if !(1..=65_536).contains(&self.admission_fairness.max_tracked_principals) {
            return Err(ConfigError::validation(
                "admission_fairness.max_tracked_principals must be between 1 and 65536",
            ));
        }
        for proxy in &self.security.trusted_proxies {
            if proxy.parse::<std::net::IpAddr>().is_err() {
                return Err(ConfigError::validation(
                    "security.trusted_proxies entries must be literal IP addresses",
                ));
            }
        }
        let wire_registry = crate::wire::WireProfileRegistry::embedded().map_err(|error| {
            ConfigError::validation(format!("invalid wire profile registry: {error}"))
        })?;
        if self.providers.is_empty() && !self.accounts.is_empty() {
            let accounts = std::mem::take(&mut self.accounts);
            self.providers.insert(
                DEFAULT_PROVIDER_ID.into(),
                ProviderConfig {
                    id: DEFAULT_PROVIDER_ID.into(),
                    base_url: self.upstream.base_url.clone(),
                    protocols: vec!["openai".into(), "anthropic".into()],
                    accounts,
                    ..Default::default()
                },
            );
        }
        for proxy in self.proxies.values() {
            let count = [proxy.url.as_ref(), proxy.url_env.as_ref()]
                .into_iter()
                .filter(|value| value.is_some_and(|value| !value.is_empty()))
                .count();
            if count != 1 {
                return Err(ConfigError::validation(
                    "Proxy config must set exactly one of url or url_env",
                ));
            }
        }
        let mut account_names = BTreeSet::new();
        for (provider_id, provider) in &mut self.providers {
            if provider.id != *provider_id {
                return Err(ConfigError::validation(format!(
                    "Provider key does not match declared id for {provider_id}"
                )));
            }
            validate_provider(provider, &self.proxies, &mut account_names, &wire_registry)?;
        }
        validate_model_routers(&self.model_routers)?;
        for override_config in self.model_overrides.values() {
            validate_model_limits(
                override_config.max_context_tokens,
                override_config.max_input_tokens,
                override_config.max_output_tokens,
            )?;
        }
        validate_enum(
            &self.models.expose_mode,
            &["union", "intersection", "healthy_union"],
            "models.expose_mode",
        )?;
        validate_enum(
            &self.models.catalog_withdrawal_policy,
            &["preserve_until_health", "confirmed_once", "confirmed_twice"],
            "models.catalog_withdrawal_policy",
        )?;
        validate_enum(&self.routing.strategy, &["quota_fair"], "routing.strategy")?;
        validate_enum(
            &self.routing.local_quota_mode,
            &["score_only", "hard_cap"],
            "routing.local_quota_mode",
        )?;
        validate_enum(
            &self.routing.fairness_mode,
            &["off", "round_robin", "random"],
            "routing.fairness_mode",
        )?;
        validate_enum(
            &self.routing.fairness_scope,
            &[
                "provider_model_protocol",
                "provider_model",
                "priority_model_protocol",
            ],
            "routing.fairness_scope",
        )?;
        // Both fairness band edges must be finite: a non-finite epsilon makes
        // `(score - best).abs() >= epsilon` false for every candidate, so
        // load-based selection silently degrades to round-robin while the
        // routing trace still reports the fairness band as applied.
        if !self.routing.near_tie_epsilon.is_finite()
            || self.routing.near_tie_epsilon < 0.0
            || self
                .routing
                .fairness_epsilon
                .is_some_and(|epsilon| !epsilon.is_finite() || epsilon < 0.0)
        {
            return Err(ConfigError::validation(
                "routing.near_tie_epsilon and routing.fairness_epsilon must be finite and non-negative",
            ));
        }
        // The maintenance budget is read straight into `Duration`
        // arithmetic; a non-finite millisecond budget would panic
        // `Duration::from_secs_f64` inside the retention task instead of
        // failing startup with a named cause.
        for (name, value, maximum) in [
            (
                "maintenance.max_tick_duration_ms",
                self.maintenance.max_tick_duration_ms,
                86_400_000.0,
            ),
            (
                "maintenance.p0_max_tick_duration_ms",
                self.maintenance.p0_max_tick_duration_ms,
                86_400_000.0,
            ),
            (
                "maintenance.contention_defer_above_lock_wait_p95_ms",
                self.maintenance.contention_defer_above_lock_wait_p95_ms,
                86_400_000.0,
            ),
            (
                "maintenance.max_deferral_age_s",
                self.maintenance.max_deferral_age_s,
                604_800.0,
            ),
        ] {
            if !value.is_finite() || value < 0.0 || value > maximum {
                return Err(ConfigError::validation(format!(
                    "{name} must be finite and within its supported bounds"
                )));
            }
        }
        validate_enum(
            &self.pricing.fallback,
            &["generic_estimate", "off"],
            "pricing.fallback",
        )?;
        validate_enum(
            &self.transcoder.loss_policy,
            &["warn", "reject"],
            "transcoder.loss_policy",
        )?;
        validate_enum(
            &self.transcoder.budget_resolution_policy,
            &["lenient", "strict"],
            "transcoder.budget_resolution_policy",
        )?;
        if self.dashboard.store_request_content {
            return Err(ConfigError::validation(
                "dashboard.store_request_content must be false; request content must not be persisted",
            ));
        }
        if self.server.threads == 0 || self.server.threads > 64 {
            return Err(ConfigError::validation(
                "server.threads must be between 1 and 64",
            ));
        }
        if self.server.max_request_body_bytes == 0
            || self.server.max_request_body_bytes > MAX_SERVER_REQUEST_BODY_BYTES
        {
            return Err(ConfigError::validation(
                "server.max_request_body_bytes must be greater than zero and no greater than 1 GiB",
            ));
        }
        if self.metrics.flush_interval_s == 0 {
            return Err(ConfigError::validation(
                "metrics.flush_interval_s must be greater than zero",
            ));
        }
        if self.metrics.cleanup_interval_s == 0 {
            return Err(ConfigError::validation(
                "metrics.cleanup_interval_s must be greater than zero",
            ));
        }
        let wire = &self.routing.wire_negotiation;
        if !(1..=8).contains(&wire.max_concurrent_per_provider) {
            return Err(ConfigError::validation(
                "routing.wire_negotiation.max_concurrent_per_provider must be between 1 and 8",
            ));
        }
        if !(1..=65_536).contains(&wire.cache_max_entries) {
            return Err(ConfigError::validation(
                "routing.wire_negotiation.cache_max_entries must be between 1 and 65536",
            ));
        }
        for (name, value, maximum) in [
            (
                "routing.wire_negotiation.min_negotiation_interval_s",
                wire.min_negotiation_interval_s,
                1_800.0,
            ),
            (
                "routing.wire_negotiation.rejection_cooldown_s",
                wire.rejection_cooldown_s,
                1_800.0,
            ),
            (
                "routing.wire_negotiation.learned_preference_ttl_s",
                wire.learned_preference_ttl_s,
                604_800.0,
            ),
        ] {
            let lower_bound_invalid = name.ends_with("learned_preference_ttl_s") && value <= 0.0;
            if !value.is_finite() || value < 0.0 || value > maximum || lower_bound_invalid {
                return Err(ConfigError::validation(format!(
                    "{name} must be finite and within its supported bounds",
                )));
            }
        }
        validate_positive_pair(
            self.upstream.max_keepalive,
            self.upstream.max_connections,
            "upstream",
        )?;
        validate_positive_pair(
            self.network.max_keepalive,
            self.network.max_connections,
            "network",
        )?;
        if self.readiness_probe.freshness_s <= self.readiness_probe.interval_s {
            return Err(ConfigError::validation(
                "readiness_probe.freshness_s must be greater than readiness_probe.interval_s",
            ));
        }
        if !(1..=64).contains(&self.database.pool_max_connections) {
            return Err(ConfigError::validation(
                "database.pool_max_connections must be between 1 and 64",
            ));
        }
        match self.database.backend {
            DatabaseBackend::Sqlite => {
                if self.database.busy_timeout_ms == 0 {
                    return Err(ConfigError::validation(
                        "database.busy_timeout_ms must be greater than zero",
                    ));
                }
            }
            DatabaseBackend::Postgres => {
                #[cfg(not(feature = "postgres"))]
                {
                    return Err(ConfigError::validation(
                        "database.backend = \"postgres\" requires the 'postgres' feature",
                    ));
                }
                #[cfg(feature = "postgres")]
                {
                    let Some(url_env) = self.database.url_env.as_deref() else {
                        return Err(ConfigError::validation(
                            "database.backend = \"postgres\" requires database.url_env to name the environment variable holding the PostgreSQL URL",
                        ));
                    };
                    let url_env = url_env.trim();
                    let valid_name = !url_env.is_empty()
                        && url_env.len() <= 128
                        && !url_env.as_bytes()[0].is_ascii_digit()
                        && url_env
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
                    if !valid_name {
                        return Err(ConfigError::validation(
                            "database.url_env must name an environment variable, never a connection URL or value",
                        ));
                    }
                }
            }
        }
        if self.limits.five_hour_microdollars == 0
            || self.limits.weekly_microdollars == 0
            || self.limits.monthly_microdollars == 0
        {
            return Err(ConfigError::validation("limits must be greater than zero"));
        }
        if let Some(raw) = self.integrations.advertise_base_url.clone() {
            let normalized = normalize_advertise_base_url(&raw)?;
            self.integrations.advertise_base_url = Some(normalized);
        }
        validate_tool_backend(&self.tools)?;
        Ok(())
    }

    pub fn all_accounts(&self) -> Vec<&AccountConfig> {
        self.providers
            .values()
            .flat_map(|p| p.accounts.iter())
            .collect()
    }
}

pub(crate) fn account_secret_from_env(config_path: Option<&Path>, name: &str) -> Option<String> {
    secret_from_env(config_path, name)
}

/// Why a required secret reference did not resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecretEnvironmentError {
    /// The name is empty, the process variable is absent, and the env file has
    /// no assignment for it.
    Missing,
    /// The process variable exists but is not valid Unicode and the env file
    /// has no assignment for it.
    NotUnicode,
}

/// Resolve one secret reference from the process environment, then the
/// resolved env file (see [`resolve_env_path`]). The name is trimmed once here
/// so every reference has the same tolerance for surrounding whitespace. The
/// value is never logged.
pub(crate) fn required_secret_from_env(
    config_path: Option<&Path>,
    name: &str,
) -> Result<String, SecretEnvironmentError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SecretEnvironmentError::Missing);
    }
    let process_error = match env::var(name) {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    if let Some(path) = resolve_env_path(config_path)
        && let Some(value) = env_file_assignment(&path, name)
    {
        return Ok(value);
    }
    Err(match process_error {
        env::VarError::NotUnicode(_) => SecretEnvironmentError::NotUnicode,
        env::VarError::NotPresent => SecretEnvironmentError::Missing,
    })
}

/// Resolve one secret reference from the process environment, then the
/// resolved env file (see [`resolve_env_path`]). The value is never logged.
pub(crate) fn secret_from_env(config_path: Option<&Path>, name: &str) -> Option<String> {
    required_secret_from_env(config_path, name).ok()
}

fn resolve_static_header_values(
    headers: &mut [ProviderStaticHeaderConfig],
    config_path: Option<&Path>,
) {
    for header in headers {
        if header.value.is_some() {
            continue;
        }
        let Some(name) = header.value_env.clone() else {
            continue;
        };
        let Some(value) = secret_from_env(config_path, &name) else {
            continue;
        };
        header.value = Some(SecretString::from(value));
        header.value_env = None;
    }
}

fn env_file_assignment(path: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != name {
            continue;
        }
        return Some(unquote_env_value(raw.trim()));
    }
    None
}

fn unquote_env_value(raw: &str) -> String {
    let Some(inner) = raw
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    else {
        return raw.trim_matches('\'').to_owned();
    };
    let mut output = String::new();
    let mut escaped = false;
    for character in inner.chars() {
        if escaped {
            output.push(character);
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else {
            output.push(character);
        }
    }
    output
}

impl Config {
    pub fn validate_account_credentials(&self) -> Result<(), ConfigError> {
        self.validate_account_credentials_near(None)
    }

    pub fn validate_account_credentials_near(
        &self,
        config_path: Option<&Path>,
    ) -> Result<(), ConfigError> {
        for (provider_id, provider) in &self.providers {
            if provider.auth.mode == "none"
                && provider
                    .wire_surfaces
                    .values()
                    .all(|s| s.auth.as_ref().is_none_or(|a| a.mode == "none"))
            {
                continue;
            }
            for account in &provider.accounts {
                if !account.enabled {
                    continue;
                }
                let value = account
                    .api_key
                    .as_ref()
                    .map(|secret| secret.expose_secret().to_owned())
                    .or_else(|| account_secret_from_env(config_path, account.api_key_env.as_str()));
                let Some(key) = value else {
                    return Err(ConfigError::validation(format!(
                        "Provider {provider_id:?} account {:?}: credential is not set",
                        account.name
                    )));
                };
                if key.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
                    return Err(ConfigError::validation(format!(
                        "Provider {provider_id:?} account {:?}: credential contains CR, LF, or NUL",
                        account.name
                    )));
                }
                if key.trim().is_empty() {
                    return Err(ConfigError::validation(format!(
                        "Account {:?} has a whitespace-only API key",
                        account.name
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn runtime_path(path: &str) -> PathBuf {
        expand_path(path)
    }

    /// Resolve the server key using the inline-before-environment rule.
    /// The value is used only by inbound authentication.
    pub fn resolved_server_api_key(&self) -> Option<String> {
        self.resolved_server_api_key_near(None)
    }

    /// Resolve the server key using the inline-before-environment rule,
    /// resolving an environment reference from the process environment and the
    /// config-adjacent env file. The value is used only by inbound
    /// authentication.
    pub fn resolved_server_api_key_near(&self, config_path: Option<&Path>) -> Option<String> {
        self.server
            .api_key
            .as_ref()
            .map(|secret| secret.expose_secret().to_owned())
            .or_else(|| secret_from_env(config_path, self.server.api_key_env.trim()))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    }

    /// Return a generation-local copy whose provider and wire-surface static
    /// header environment references resolve from the process environment and
    /// the config-adjacent env file.
    ///
    /// A resolved header moves its value into `value` and clears `value_env`,
    /// preserving the exactly-one `value`/`value_env` invariant every
    /// downstream consumer relies on. Unresolved references stay in place.
    #[must_use]
    pub fn with_resolved_static_headers_near(&self, config_path: Option<&Path>) -> Self {
        let mut resolved = self.clone();
        for provider in resolved.providers.values_mut() {
            resolve_static_header_values(&mut provider.headers, config_path);
            for surface in provider.wire_surfaces.values_mut() {
                resolve_static_header_values(&mut surface.headers, config_path);
            }
        }
        resolved
    }

    /// Parsed security settings that remain accepted for compatibility but
    /// have no runtime consumer. Only non-default values are reported.
    #[must_use]
    pub fn reserved_security_settings(&self) -> Vec<&'static str> {
        let defaults = SecurityConfig::default();
        let mut reserved = Vec::new();
        if !self.security.allowed_hosts.is_empty() {
            reserved.push("security.allowed_hosts");
        }
        if !self.security.cors_origins.is_empty() {
            reserved.push("security.cors_origins");
        }
        if self.security.redact_headers != defaults.redact_headers {
            reserved.push("security.redact_headers");
        }
        if self.security.persist_redacted_error_detail {
            reserved.push("security.persist_redacted_error_detail");
        }
        if self.server.access_log {
            reserved.push("server.access_log");
        }
        reserved
    }

    /// Whether this parsed configuration contains a non-empty inline secret
    /// covered by the startup file-permission warning.
    pub(crate) fn has_inline_secret_values(&self) -> bool {
        let has_value = |value: &SecretString| !value.expose_secret().trim().is_empty();
        self.server.api_key.as_ref().is_some_and(has_value)
            || self.providers.values().any(|provider| {
                provider
                    .accounts
                    .iter()
                    .any(|account| account.api_key.as_ref().is_some_and(has_value))
                    || provider
                        .headers
                        .iter()
                        .any(|header| header.value.as_ref().is_some_and(has_value))
                    || provider.wire_surfaces.values().any(|surface| {
                        surface
                            .headers
                            .iter()
                            .any(|header| header.value.as_ref().is_some_and(has_value))
                    })
            })
    }
}

const TOOL_EXECUTION_WITHDRAWN: &str =
    "tool execution belongs to the client; the EggPool execution surface is withdrawn";

fn validate_tool_backend(backend: &ToolBackendConfig) -> Result<(), ConfigError> {
    if backend.enabled {
        return Err(ConfigError::validation(format!(
            "tools.enabled is set; {TOOL_EXECUTION_WITHDRAWN}"
        )));
    }
    if backend.gateway_enabled {
        return Err(ConfigError::validation(format!(
            "tools.gateway_enabled is set; {TOOL_EXECUTION_WITHDRAWN}"
        )));
    }
    if backend.hosted_execution_enabled {
        return Err(ConfigError::validation(format!(
            "tools.hosted_execution_enabled is set; {TOOL_EXECUTION_WITHDRAWN}"
        )));
    }
    Ok(())
}

/// Config keys that would contact an EggPool-owned external metadata or
/// update source. The operator's own provider catalog is not one of them.
pub fn local_metadata_violations(config: &Config) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if config.model_info.sources.openrouter.enabled {
        keys.push("model_info.sources.openrouter.enabled");
    }
    if config.model_info.sources.artificial_analysis.enabled {
        keys.push("model_info.sources.artificial_analysis.enabled");
    }
    if config.model_info.sources.huggingface.enabled {
        keys.push("model_info.sources.huggingface.enabled");
    }
    if config.pricing.catalogs.openrouter.enabled {
        keys.push("pricing.catalogs.openrouter.enabled");
    }
    if config.pricing.catalogs.opencode_zen.enabled {
        keys.push("pricing.catalogs.opencode_zen.enabled");
    }
    if config.update_checker.enabled {
        keys.push("update_checker.enabled");
    }
    keys
}

fn validate_positive_pair(
    keepalive: u32,
    connections: u32,
    section: &str,
) -> Result<(), ConfigError> {
    if keepalive == 0 || connections == 0 {
        return Err(ConfigError::validation(format!(
            "{section} connection limits must be greater than zero"
        )));
    }
    if keepalive > connections {
        return Err(ConfigError::validation(format!(
            "{section}.max_keepalive must not exceed max_connections"
        )));
    }
    Ok(())
}

fn validate_enum(value: &str, allowed: &[&str], field: &str) -> Result<(), ConfigError> {
    if !allowed.contains(&value) {
        return Err(ConfigError::validation(format!("{field} is invalid")));
    }
    Ok(())
}

fn validate_embedding_provider_config(provider: &ProviderConfig) -> Result<(), ConfigError> {
    match provider.embeddings_path.as_deref() {
        Some(path)
            if !provider.embedding_models.is_empty()
                && path.starts_with('/')
                && !path
                    .chars()
                    .any(|character| matches!(character, '?' | '#' | '{' | '}'))
                && path.len() <= 256 => {}
        None if provider.embedding_models.is_empty() => {}
        _ => {
            return Err(ConfigError::validation(
                "provider embeddings_path and embedding_models must be configured together with a fixed absolute path",
            ));
        }
    }
    if provider.embedding_models.iter().any(|model| {
        model.trim().is_empty() || model.len() > 256 || model.chars().any(char::is_whitespace)
    }) {
        return Err(ConfigError::validation(
            "provider embedding model identifiers must be bounded exact identifiers",
        ));
    }
    Ok(())
}

fn validate_provider(
    provider: &mut ProviderConfig,
    proxies: &BTreeMap<String, ProxyConfig>,
    names: &mut BTreeSet<String>,
    wire_registry: &crate::wire::WireProfileRegistry,
) -> Result<(), ConfigError> {
    if provider.id.is_empty()
        || !provider
            .id
            .bytes()
            .enumerate()
            .all(|(index, byte)| byte.is_ascii_alphanumeric() || (index > 0 && byte == b'-'))
        || provider.id.ends_with('-')
    {
        return Err(ConfigError::validation(
            "Provider id must be alphanumeric with optional hyphens",
        ));
    }
    let authority = provider
        .base_url
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .unwrap_or_default();
    if provider.base_url.trim() != provider.base_url
        || provider.base_url.chars().any(char::is_whitespace)
        || !(provider.base_url.starts_with("http://") || provider.base_url.starts_with("https://"))
        || authority.is_empty()
        || authority.starts_with(':')
        || provider.base_url.contains('@')
        || provider.base_url.contains('?')
        || provider.base_url.contains('#')
    {
        return Err(ConfigError::validation(
            "Provider base_url must be an absolute credential-free HTTP(S) URL without whitespace, query, or fragment",
        ));
    }
    if provider.protocols.is_empty()
        || provider
            .protocols
            .iter()
            .any(|p| p != "openai" && p != "anthropic")
    {
        return Err(ConfigError::validation(
            "Provider protocols must contain only openai or anthropic",
        ));
    }
    validate_embedding_provider_config(provider)?;
    validate_positive_pair(provider.max_keepalive, provider.max_connections, "provider")?;
    for value in [
        provider.connect_timeout_s,
        provider.read_timeout_s,
        provider.write_timeout_s,
        provider.pool_timeout_s,
    ] {
        if !value.is_finite() || value <= 0.0 {
            return Err(ConfigError::validation(
                "provider timeout must be greater than zero",
            ));
        }
    }
    if !provider.keepalive_timeout_s.is_finite() || provider.keepalive_timeout_s < 0.0 {
        return Err(ConfigError::validation(
            "provider.keepalive_timeout_s must be non-negative",
        ));
    }
    validate_enum(
        &provider.stream_completion_policy,
        &["strict", "compatible", "permissive_observe"],
        "provider.stream_completion_policy",
    )?;
    for value in [
        provider.stream_timeouts.first_byte_timeout_s,
        provider.stream_timeouts.idle_timeout_s,
    ] {
        if value.is_some_and(|value| !value.is_finite() || value <= 0.0 || value > 86_400.0) {
            return Err(ConfigError::validation(
                "provider stream timeout is invalid",
            ));
        }
    }
    if provider
        .budget
        .max_microdollars_per_million_tokens
        .is_some_and(|tariff| tariff > i64::MAX as u64)
    {
        return Err(ConfigError::validation(
            "provider.budget.max_microdollars_per_million_tokens must fit in a signed 64-bit integer",
        ));
    }
    if provider
        .stream_timeouts
        .max_lifetime_s
        .is_some_and(|value| !value.is_finite() || !(0.0..=86_400.0).contains(&value))
    {
        return Err(ConfigError::validation(
            "provider max_lifetime_s is invalid",
        ));
    }
    provider.models_method = provider.models_method.to_ascii_uppercase();
    if provider.models_method != "GET" && provider.models_method != "POST" {
        return Err(ConfigError::validation(
            "provider models_method must be GET or POST",
        ));
    }
    if provider.models_endpoint.is_none() && !provider.models_path.is_empty() {
        provider.models_endpoint = Some(ProviderModelsEndpointConfig {
            method: provider.models_method.clone(),
            path: provider.models_path.clone(),
            ..Default::default()
        });
    }
    if provider.wire_surfaces.is_empty() {
        if provider.protocols.iter().any(|p| p == "openai") && !provider.openai_path.is_empty() {
            provider.wire_surfaces.insert(
                "openai_chat_completions".into(),
                ProviderWireSurfaceConfig {
                    path_template: provider.openai_path.clone(),
                    ..Default::default()
                },
            );
        }
        if provider.responses_path.is_some() {
            provider.wire_surfaces.insert(
                "openai_responses".into(),
                ProviderWireSurfaceConfig {
                    path_template: provider.responses_path.clone().unwrap_or_default(),
                    ..Default::default()
                },
            );
        }
        if provider.protocols.iter().any(|p| p == "anthropic")
            && !provider.anthropic_path.is_empty()
        {
            provider.wire_surfaces.insert(
                "anthropic_messages".into(),
                ProviderWireSurfaceConfig {
                    path_template: provider.anthropic_path.clone(),
                    ..Default::default()
                },
            );
        }
    }
    validate_auth(&provider.auth)?;
    validate_headers(&provider.headers, Some(&provider.auth), "provider")?;
    crate::wire::validate_provider_references(
        wire_registry,
        &provider.wire_surfaces,
        &provider.model_wire,
    )
    .map_err(|error| ConfigError::validation(error.to_string()))?;
    for (surface, candidate) in &provider.wire_surfaces {
        validate_path(&candidate.path_template)?;
        if let Some(path) = &candidate.stream_path_template {
            validate_path(path)?;
        }
        if let Some(path) = &candidate.compact_path_template {
            validate_path(path)?;
        }
        if candidate.supports_remote_compaction_v1 && candidate.compact_path_template.is_none() {
            return Err(ConfigError::validation(format!(
                "provider surface {surface:?} advertises supports_remote_compaction_v1 without a compact_path_template"
            )));
        }
        if candidate.supports_remote_compaction_v2 && *surface != "openai_responses" {
            return Err(ConfigError::validation(format!(
                "provider surface {surface:?} advertises supports_remote_compaction_v2 on a non-Responses surface"
            )));
        }
        if let Some(auth) = &candidate.auth {
            validate_auth(auth)?;
        }
        validate_headers(
            &candidate.headers,
            candidate.auth.as_ref().or(Some(&provider.auth)),
            surface,
        )?;
    }
    let mut static_model_ids = BTreeSet::new();
    for model in &provider.static_models {
        if model.id.trim().is_empty()
            || !static_model_ids.insert(model.id.clone())
            || model
                .protocol
                .as_ref()
                .is_some_and(|protocol| protocol != "openai" && protocol != "anthropic")
            || model.max_context_tokens.is_some_and(|context| context == 0)
            || model.max_input_tokens.is_some_and(|limit| limit == 0)
            || model.max_output_tokens.is_some_and(|limit| limit == 0)
            || model
                .max_input_tokens
                .zip(model.max_context_tokens)
                .is_some_and(|(limit, context)| limit > context)
            || model
                .max_output_tokens
                .zip(model.max_context_tokens)
                .is_some_and(|(limit, context)| limit > context)
        {
            return Err(ConfigError::validation(
                "provider static model declaration is invalid",
            ));
        }
    }
    for override_config in provider.model_overrides.values() {
        validate_model_limits(
            override_config.max_context_tokens,
            override_config.max_input_tokens,
            override_config.max_output_tokens,
        )?;
        for value in [
            override_config.input_price_per_1k,
            override_config.output_price_per_1k,
        ] {
            if value.is_some_and(|value| !value.is_finite() || value < 0.0) {
                return Err(ConfigError::validation("model price must be non-negative"));
            }
        }
    }
    for capabilities in provider.model_capabilities.values() {
        if let Some(thinking) = &capabilities.thinking
            && (thinking
                .budget_tokens_min
                .zip(thinking.budget_tokens_max)
                .is_some_and(|(minimum, maximum)| minimum > maximum)
                || thinking.budget_tokens_min.is_some_and(|value| value == 0)
                || thinking.budget_tokens_max.is_some_and(|value| value == 0)
                || thinking
                    .effort_to_budget_tokens
                    .as_ref()
                    .is_some_and(|map| map.values().any(|value| *value == 0)))
        {
            return Err(ConfigError::validation(
                "thinking capability override is invalid",
            ));
        }
    }
    for (model, preference) in &provider.model_wire {
        if model.trim().is_empty()
            || !provider
                .wire_surfaces
                .contains_key(&preference.preferred_surface)
        {
            return Err(ConfigError::validation(
                "provider model_wire references an unavailable wire surface",
            ));
        }
    }
    for account in &provider.accounts {
        if account.name.trim().is_empty() {
            return Err(ConfigError::validation("account name must not be empty"));
        }
        if !names.insert(account.name.clone()) {
            return Err(ConfigError::validation(format!(
                "Duplicate account name: {:?}",
                account.name
            )));
        }
        if !account.weight.is_finite() || account.weight <= 0.0 {
            return Err(ConfigError::validation(format!(
                "Account {:?} has non-positive or non-finite weight",
                account.name
            )));
        }
        let proxy_count = [
            account.proxy.as_ref(),
            account.proxy_url.as_ref(),
            account.proxy_url_env.as_ref(),
        ]
        .into_iter()
        .filter(|v| v.is_some())
        .count();
        if proxy_count > 1 {
            return Err(ConfigError::validation(format!(
                "Account {:?} must set at most one proxy source",
                account.name
            )));
        }
        if let Some(name) = &account.proxy
            && !proxies.contains_key(name)
        {
            return Err(ConfigError::validation(
                "account references an unknown proxy",
            ));
        }
        let needs_key = provider.auth.mode != "none"
            || provider
                .wire_surfaces
                .values()
                .any(|s| s.auth.as_ref().is_some_and(|a| a.mode != "none"));
        if needs_key && account.api_key.is_none() && account.api_key_env.trim().is_empty() {
            return Err(ConfigError::validation(format!(
                "Account {:?} must set api_key or api_key_env",
                account.name
            )));
        }
    }
    Ok(())
}

fn validate_model_limits(
    context: Option<u64>,
    input: Option<u64>,
    output: Option<u64>,
) -> Result<(), ConfigError> {
    if context.is_some_and(|value| value == 0)
        || input.is_some_and(|value| value == 0)
        || output.is_some_and(|value| value == 0)
        || input
            .zip(context)
            .is_some_and(|(input, context)| input > context)
        || output
            .zip(context)
            .is_some_and(|(output, context)| output > context)
    {
        return Err(ConfigError::validation(
            "model input/output limits are invalid",
        ));
    }
    Ok(())
}

fn validate_auth(auth: &ProviderAuthConfig) -> Result<(), ConfigError> {
    if !["bearer", "api_key", "raw_authorization", "none"].contains(&auth.mode.as_str())
        || !valid_header_name(&auth.header)
        || auth.scheme.is_empty()
        || auth.scheme.chars().any(char::is_whitespace)
    {
        return Err(ConfigError::validation(
            "invalid provider authentication configuration",
        ));
    }
    let mut seen = BTreeSet::from([auth.header.to_ascii_lowercase()]);
    if auth.mode == "none" && !auth.additional.is_empty() {
        return Err(ConfigError::validation(
            "provider auth has additional entries but mode is none",
        ));
    }
    for item in &auth.additional {
        if !["bearer", "api_key", "raw_authorization"].contains(&item.mode.as_str())
            || !valid_header_name(&item.header)
            || item.scheme.is_empty()
            || item.scheme.chars().any(char::is_whitespace)
            || !seen.insert(item.header.to_ascii_lowercase())
        {
            return Err(ConfigError::validation(
                "invalid or duplicate provider authentication header",
            ));
        }
    }
    Ok(())
}
fn validate_headers(
    headers: &[ProviderStaticHeaderConfig],
    auth: Option<&ProviderAuthConfig>,
    owner: &str,
) -> Result<(), ConfigError> {
    let mut seen = BTreeSet::new();
    let auth_names: BTreeSet<String> = auth
        .into_iter()
        .flat_map(|a| {
            std::iter::once(a.header.to_ascii_lowercase())
                .chain(a.additional.iter().map(|x| x.header.to_ascii_lowercase()))
        })
        .collect();
    for h in headers {
        if !valid_header_name(&h.name)
            || (h.value.is_none() == h.value_env.is_none())
            || !seen.insert(h.name.to_ascii_lowercase())
            || auth_names.contains(&h.name.to_ascii_lowercase())
        {
            return Err(ConfigError::validation(format!(
                "{owner} contains an invalid, duplicate, or authentication-conflicting static header"
            )));
        }
        if h.value.as_ref().is_some_and(|v| {
            v.expose_secret()
                .chars()
                .any(|c| matches!(c, '\r' | '\n' | '\0'))
        }) {
            return Err(ConfigError::validation(
                "HTTP header values must not contain CR, LF, or NUL",
            ));
        }
    }
    Ok(())
}
fn valid_header_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}
fn validate_path(value: &str) -> Result<(), ConfigError> {
    let without_model = value.replace("{model}", "");
    if value.is_empty()
        || value.trim() != value
        || !value.starts_with('/')
        || value.contains('?')
        || value.contains('#')
        || without_model.contains('{')
        || without_model.contains('}')
    {
        return Err(ConfigError::validation(
            "wire path template must be a non-empty relative path",
        ));
    }
    Ok(())
}

fn validate_model_routers(
    routers: &BTreeMap<String, ModelRouterConfig>,
) -> Result<(), ConfigError> {
    let policies = model_router_policies(routers);
    eggpool_model_routing::validate_model_router_mapping(&policies)
        .map_err(|error| ConfigError::validation(error.to_string()))
}

pub fn resolve_config_path(cli_value: Option<&Path>) -> PathBuf {
    let config_env = env::var("EGGPOOL_CONFIG").ok();
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    resolve_config_path_with(
        cli_value,
        config_env.as_deref(),
        xdg_config_home.as_deref(),
        &env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    )
}

/// Pure form of config resolution used by differential tests and callers that
/// already own an environment snapshot.
pub fn resolve_config_path_with(
    cli_value: Option<&Path>,
    config_env: Option<&str>,
    xdg_config_home: Option<&Path>,
    cwd: &Path,
) -> PathBuf {
    if let Some(value) = cli_value.filter(|value| !value.as_os_str().is_empty()) {
        return expand_path_from(&value.to_string_lossy(), cwd);
    }
    if let Some(value) = config_env.filter(|value| !value.trim().is_empty()) {
        return expand_path_from(value, cwd);
    }
    let xdg = xdg_config_home
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home_dir().join(".config"));
    let installed = xdg.join("eggpool/config.toml");
    if installed.exists() {
        return absolute(installed);
    }
    absolute(cwd.join("config.toml"))
}

pub fn default_config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("eggpool")
}

pub fn default_data_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("eggpool")
}

pub fn default_config_path() -> PathBuf {
    default_config_dir().join("config.toml")
}

pub fn default_env_path() -> PathBuf {
    default_config_dir().join(".env")
}

pub fn default_state_dir() -> PathBuf {
    env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/state"))
        .join("eggpool")
}

pub fn resolve_env_path(config_path: Option<&Path>) -> Option<PathBuf> {
    let explicit = env::var_os("EGGPOOL_ENV");
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    resolve_env_path_with(
        config_path,
        explicit.as_deref(),
        &default_env_path(),
        &cwd,
        &home_dir(),
    )
}

fn resolve_env_path_with(
    config_path: Option<&Path>,
    explicit_env: Option<&OsStr>,
    default_env: &Path,
    cwd: &Path,
    home: &Path,
) -> Option<PathBuf> {
    if let Some(path) = explicit_env_path_from(explicit_env, cwd, home) {
        return path.exists().then_some(path);
    }
    if let Some(config_path) = config_path {
        let config_path = if config_path.is_absolute() {
            config_path.to_path_buf()
        } else {
            cwd.join(config_path)
        };
        let path = config_path.parent()?.join(".env");
        if path.exists() {
            return Some(path);
        }
    }
    let path = if default_env.is_absolute() {
        default_env.to_path_buf()
    } else {
        cwd.join(default_env)
    };
    path.exists().then_some(path)
}

/// Resolve the environment file a mutation writes: a non-empty `$EGGPOOL_ENV`
/// override with `~/` expanded, otherwise the config-adjacent `.env`. The
/// target need not exist yet.
pub(crate) fn env_file_write_path(config_path: &Path) -> PathBuf {
    let explicit = env::var_os("EGGPOOL_ENV");
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    env_file_write_path_with(config_path, explicit.as_deref(), &cwd, &home_dir())
}

fn env_file_write_path_with(
    config_path: &Path,
    explicit_env: Option<&OsStr>,
    cwd: &Path,
    home: &Path,
) -> PathBuf {
    explicit_env_path_from(explicit_env, cwd, home).unwrap_or_else(|| {
        config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(".env")
    })
}

fn explicit_env_path_from(
    explicit_env: Option<&OsStr>,
    cwd: &Path,
    home: &Path,
) -> Option<PathBuf> {
    let value = explicit_env.filter(|value| !value.to_string_lossy().trim().is_empty())?;
    Some(expand_path_from_home(&value.to_string_lossy(), cwd, home))
}

fn expand_path(value: &str) -> PathBuf {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    expand_path_from(value, &cwd)
}

fn expand_path_from(value: &str, cwd: &Path) -> PathBuf {
    expand_path_from_home(value, cwd, &home_dir())
}

fn expand_path_from_home(value: &str, cwd: &Path, home: &Path) -> PathBuf {
    let value = value.strip_prefix("~/").map_or_else(
        || value.to_owned(),
        |tail| home.join(tail).to_string_lossy().into_owned(),
    );
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    }
}
fn absolute(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

pub fn content_digest(path: &Path) -> Result<String, ConfigError> {
    let bytes = fs::read(path).map_err(|error| ConfigError::Read {
        path: path.display().to_string(),
        detail: error.kind().to_string(),
    })?;
    let digest = Sha256::digest(bytes);
    Ok(format!("{digest:x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_stats_author_map_defaults_empty_and_uses_exact_lookups() {
        let mut absent: Config = toml::from_str("").expect("parse absent config");
        absent.validate().expect("absent author map is valid");
        assert!(absent.public_stats.model_authors.is_empty());
        assert_eq!(absent.public_stats.author_for_model("missing-model"), None);

        let mut empty: Config =
            toml::from_str("[public_stats]\nmodel_authors = {}\n").expect("parse empty author map");
        empty.validate().expect("empty author map is valid");
        assert!(empty.public_stats.model_authors.is_empty());
        assert_eq!(empty.public_stats.author_for_model("missing-model"), None);

        let mut populated: Config =
            toml::from_str("[public_stats.model_authors]\n\"vendor/model-a\" = \"OpenAI\"\n")
                .expect("parse populated author map");
        populated.validate().expect("populated author map is valid");
        assert_eq!(populated.public_stats.model_authors.len(), 1);
        assert_eq!(
            populated.public_stats.author_for_model("vendor/model-a"),
            Some("OpenAI")
        );
        assert_eq!(
            populated.public_stats.author_for_model("vendor/model-b"),
            None
        );

        let mut multiword: Config =
            toml::from_str("[public_stats.model_authors]\n\"vendor/model-c\" = \"OpenAI Inc\"\n")
                .expect("parse a multiword author name");
        multiword
            .validate()
            .expect("a multiword author name is valid");
        assert_eq!(
            multiword.public_stats.author_for_model("vendor/model-c"),
            Some("OpenAI Inc")
        );
    }

    #[test]
    fn public_stats_author_map_rejects_whitespace_and_control_leaves() {
        for (model_id, author_name) in [
            ("", "OpenAI"),
            (" model", "OpenAI"),
            ("model id", "OpenAI"),
            ("model\u{0001}id", "OpenAI"),
            ("model", ""),
            ("model", " OpenAI"),
            ("model", "OpenAI "),
            ("model", "OpenAI"),
        ] {
            let mut config = Config::default();
            config
                .public_stats
                .model_authors
                .insert(model_id.to_owned(), author_name.to_owned());
            let error = config.validate().expect_err("invalid author mapping");
            assert!(error.to_string().contains("public_stats.model_authors"));
        }
    }

    #[test]
    fn defaults_match_the_current_product_contract() {
        let config = Config::default();
        assert_eq!(config.server.host, "0.0.0.0");
        assert_eq!(config.server.port, 11300);
        assert_eq!(config.server.api_key_env, "SERVER_API_KEY");
        assert!(config.dashboard.enabled);
        assert!(
            config.dashboard.public,
            "the default dashboard is public and read-only; inference and sensitive control endpoints stay authenticated"
        );
        assert_eq!(config.upstream.base_url, DEFAULT_UPSTREAM_URL);
        assert_eq!(config.database.busy_timeout_ms, 5000);
        assert!(config.database.wal);
        assert_eq!(config.models.refresh_interval_s, 300);
        assert_eq!(config.limits.monthly_microdollars, 60_000_000);
        assert!(config.transcoder.enabled);
        assert!(config.model_info.enabled);
        assert_eq!(config.server.max_request_body_bytes, 10 * 1024 * 1024);
        assert_eq!(config.admission_fairness.max_tracked_principals, 4096);
        assert_eq!(
            config.admission_fairness.requests_per_minute_per_principal,
            None
        );
    }

    #[test]
    fn reserved_security_settings_report_only_non_default_values() {
        let mut config = Config::default();
        assert!(config.reserved_security_settings().is_empty());

        config.security.allowed_hosts.push("example.test".into());
        config
            .security
            .cors_origins
            .push("https://example.test".into());
        config.security.redact_headers = vec!["x-private".into()];
        config.security.persist_redacted_error_detail = true;
        config.server.access_log = true;
        assert_eq!(
            config.reserved_security_settings(),
            vec![
                "security.allowed_hosts",
                "security.cors_origins",
                "security.redact_headers",
                "security.persist_redacted_error_detail",
                "server.access_log",
            ]
        );

        let example: Config = toml::from_str(include_str!("../config.example.toml"))
            .expect("the example remains parseable");
        assert!(example.reserved_security_settings().is_empty());
    }

    #[test]
    fn config_owned_secret_fields_round_trip_and_never_appear_in_debug() {
        let source = r#"
            [server]
            api_key = "sentinel-server-secret"

            [providers.demo]
            [[providers.demo.accounts]]
            name = "demo-account"
            api_key = "sentinel-account-secret"

            [[providers.demo.headers]]
            name = "x-static-secret"
            value = "sentinel-header-secret"
        "#;
        let config: Config = toml::from_str(source).expect("parse config secrets");
        let rendered = toml::to_string(&config).expect("serialize config secrets");
        for sentinel in [
            "sentinel-server-secret",
            "sentinel-account-secret",
            "sentinel-header-secret",
        ] {
            assert!(rendered.contains(sentinel));
            assert!(!format!("{config:?}").contains(sentinel));
        }

        let parsed: Config = toml::from_str(&rendered).expect("round-trip config");
        assert_eq!(
            parsed
                .server
                .api_key
                .as_ref()
                .map(SecretString::expose_secret),
            Some("sentinel-server-secret")
        );
        assert_eq!(
            parsed.providers["demo"].accounts[0]
                .api_key
                .as_ref()
                .map(SecretString::expose_secret),
            Some("sentinel-account-secret")
        );
        assert_eq!(
            parsed.providers["demo"].headers[0]
                .value
                .as_ref()
                .map(SecretString::expose_secret),
            Some("sentinel-header-secret")
        );
    }

    #[test]
    fn embeddings_require_an_explicit_fixed_route_and_model_allowlist() {
        let mut provider = ProviderConfig::default();
        assert!(validate_embedding_provider_config(&provider).is_ok());
        provider.embedding_models.insert("embed-model".into());
        assert!(validate_embedding_provider_config(&provider).is_err());
        provider.embeddings_path = Some("/v1/embeddings".into());
        assert!(validate_embedding_provider_config(&provider).is_ok());
        for path in ["relative", "/v1/{model}", "/v1/embeddings?x=1"] {
            provider.embeddings_path = Some(path.into());
            assert!(validate_embedding_provider_config(&provider).is_err());
        }
        provider.embeddings_path = Some("/v1/embeddings".into());
        provider.embedding_models.insert("bad model".into());
        assert!(validate_embedding_provider_config(&provider).is_err());
    }

    #[test]
    fn request_body_limit_matches_eggserve_hard_ceiling() {
        let mut config = Config::default();
        config.server.max_request_body_bytes = MAX_SERVER_REQUEST_BODY_BYTES;
        assert!(config.validate().is_ok());
        config.server.max_request_body_bytes += 1;
        assert!(config.validate().is_err());
    }

    #[test]
    fn short_window_fairness_values_are_bounded_and_optional() {
        let mut config = Config::default();
        assert!(config.validate().is_ok());

        config.admission_fairness.requests_per_minute_per_principal = Some(1);
        config.admission_fairness.global_requests_per_minute = Some(600_000);
        config.admission_fairness.max_tracked_principals = 65_536;
        assert!(config.validate().is_ok());

        for rate in [Some(0), Some(60_001)] {
            let mut invalid = Config::default();
            invalid.admission_fairness.requests_per_minute_per_principal = rate;
            assert!(invalid.validate().is_err());
        }
        // The global rate carries the instance's envelope, so its ceiling is
        // higher than one caller's share.
        for rate in [Some(0), Some(600_001)] {
            let mut invalid = Config::default();
            invalid.admission_fairness.global_requests_per_minute = rate;
            assert!(invalid.validate().is_err());
        }
        // The code-owned global default must be expressible by an operator,
        // so the operator's own ceiling is never stricter than it.
        let mut at_the_ceiling = Config::default();
        at_the_ceiling.admission_fairness.global_requests_per_minute =
            Some(crate::deployment::PUBLIC_GLOBAL_REQUESTS_PER_MINUTE);
        assert!(at_the_ceiling.validate().is_ok());

        for limit in [0, 65_537] {
            let mut invalid = Config::default();
            invalid.admission_fairness.max_tracked_principals = limit;
            assert!(invalid.validate().is_err());
        }
    }

    #[test]
    fn http_authority_host_brackets_ipv6_literals_once() {
        assert_eq!(http_authority_host("::"), "[::]");
        assert_eq!(http_authority_host("[::]"), "[::]");
        assert_eq!(http_authority_host("::1"), "[::1]");
        assert_eq!(http_authority_host("[::1]"), "[::1]");
        assert_eq!(http_authority_host(" 2001:db8::1 "), "[2001:db8::1]");
        assert_eq!(http_authority_host("127.0.0.1"), "127.0.0.1");
        assert_eq!(http_authority_host("pool.example"), "pool.example");
    }

    #[test]
    fn loopback_detection_never_fails_open_on_a_hostname() {
        // The bind-address API-key gate skips the key only for a loopback
        // bind address. A four-label hostname whose first label is `127` must
        // not satisfy that test.
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.0.0.53"));
        assert!(is_loopback_host("127.1.2.3"));
        assert!(is_loopback_host("[::1]"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("::ffff:127.0.0.1"));
        assert!(!is_loopback_host("127.attacker.example.com"));
        assert!(!is_loopback_host("127.0.0.example.com"));
        assert!(!is_loopback_host("127.0.0.1.example.com"));
        assert!(!is_loopback_host("0127.0.0.1.example"));
        assert!(!is_loopback_host("127.0.0"));
        assert!(!is_loopback_host("127.0.0.1.4"));
        assert!(!is_loopback_host("127.0.0.999"));
        assert!(!is_loopback_host("128.0.0.1"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LocalHost"));
        assert!(!is_loopback_host("localhost.attacker.example.com"));
        assert!(!is_loopback_host("0.0.0.0"));
    }

    #[test]
    fn non_finite_routing_band_edges_are_rejected() {
        // A non-finite epsilon makes the near-tie comparison false for every
        // candidate, silently degrading fairness to round-robin while the trace
        // still claims the band was applied.
        for epsilon in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut config = Config::default();
            config.routing.near_tie_epsilon = epsilon;
            assert!(config.validate().is_err(), "near_tie_epsilon {epsilon}");

            let mut config = Config::default();
            config.routing.fairness_epsilon = Some(epsilon);
            assert!(config.validate().is_err(), "fairness_epsilon {epsilon}");
        }
        let mut config = Config::default();
        config.routing.near_tie_epsilon = -0.1;
        assert!(config.validate().is_err());
        config.routing.near_tie_epsilon = 0.1;
        config.routing.fairness_epsilon = Some(-0.1);
        assert!(config.validate().is_err());
        config.routing.fairness_epsilon = None;
        assert!(config.validate().is_ok());
    }

    #[test]
    fn non_finite_maintenance_budgets_are_rejected() {
        // These reach `Duration::from_secs_f64` inside the retention task,
        // which panics on a non-finite argument.
        for value in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            let mut config = Config::default();
            config.maintenance.max_tick_duration_ms = value;
            assert!(config.validate().is_err(), "max_tick_duration_ms {value}");

            let mut config = Config::default();
            config.maintenance.p0_max_tick_duration_ms = value;
            assert!(
                config.validate().is_err(),
                "p0_max_tick_duration_ms {value}"
            );

            let mut config = Config::default();
            config.maintenance.max_deferral_age_s = value;
            assert!(config.validate().is_err(), "max_deferral_age_s {value}");

            let mut config = Config::default();
            config.maintenance.contention_defer_above_lock_wait_p95_ms = value;
            assert!(
                config.validate().is_err(),
                "contention_defer_above_lock_wait_p95_ms {value}"
            );
        }
        assert!(Config::default().validate().is_ok());
    }

    #[test]
    fn config_resolution_preserves_documented_precedence() {
        let root = env::temp_dir().join(format!("eggpool-f003-{}", std::process::id()));
        let xdg = root.join("xdg");
        std::fs::create_dir_all(xdg.join("eggpool")).expect("create test roots");
        std::fs::write(xdg.join("eggpool/config.toml"), "").expect("write xdg config");
        let cli = root.join("cli.toml");
        let env_path = root.join("env.toml");
        let from_cli = resolve_config_path_with(
            Some(&cli),
            Some(env_path.to_str().unwrap()),
            Some(&xdg),
            &root,
        );
        assert_eq!(from_cli, cli);
        let from_env =
            resolve_config_path_with(None, Some(env_path.to_str().unwrap()), Some(&xdg), &root);
        assert_eq!(from_env, env_path);
        let from_xdg = resolve_config_path_with(None, None, Some(&xdg), &root);
        assert_eq!(from_xdg, xdg.join("eggpool/config.toml"));
        let empty_xdg = root.join("empty-xdg");
        let from_cwd = resolve_config_path_with(None, None, Some(&empty_xdg), &root);
        assert_eq!(from_cwd, root.join("config.toml"));
        std::fs::remove_dir_all(root).expect("remove test roots");
    }

    #[test]
    fn validation_rejects_proxy_header_url_and_router_contract_errors() {
        let mut config = Config::default();
        config.proxies.insert(
            "bad".into(),
            ProxyConfig {
                url: Some("".into()),
                url_env: None,
            },
        );
        assert!(config.validate().is_err());

        let mut config = Config::default();
        config.providers.insert(
            "edge".into(),
            ProviderConfig {
                id: "edge".into(),
                base_url: "https://example.test".into(),
                headers: vec![ProviderStaticHeaderConfig {
                    name: "Authorization".into(),
                    value: Some("x".into()),
                    value_env: None,
                }],
                ..Default::default()
            },
        );
        assert!(config.validate().is_err());

        let mut config = Config::default();
        config.model_routers.insert(
            "virtual".into(),
            ModelRouterConfig {
                selector_model: "virtual".into(),
                default_model: "real".into(),
                routes: BTreeMap::from([(
                    "r".into(),
                    ModelRouteConfig {
                        model: "real".into(),
                        description: "route".into(),
                    },
                )]),
                ..Default::default()
            },
        );
        assert!(config.validate().is_err());
    }

    #[test]
    fn account_proxy_resolution_matches_precedence_and_env_trimming() {
        let mut config = Config::default();
        config.proxies.insert(
            "shared".into(),
            ProxyConfig {
                url: Some("http://named.example:8080".into()),
                url_env: None,
            },
        );
        assert_eq!(
            config
                .resolve_account_proxy_url(&AccountConfig {
                    name: "inline".into(),
                    proxy_url: Some("  socks5://inline.example:1080  ".into()),
                    ..Default::default()
                })
                .unwrap(),
            Some("  socks5://inline.example:1080  ".into())
        );
        assert_eq!(
            config
                .resolve_account_proxy_url(&AccountConfig {
                    name: "named".into(),
                    proxy: Some("shared".into()),
                    ..Default::default()
                })
                .unwrap(),
            Some("http://named.example:8080".into())
        );
        assert_eq!(
            config
                .resolve_account_proxy_url(&AccountConfig {
                    name: "direct".into(),
                    ..Default::default()
                })
                .unwrap(),
            None
        );
        assert_eq!(
            Config::resolve_proxy_url_env_value(
                "ACCOUNT_PROXY",
                "account",
                Some(" \tsocks5://proxy.example:1080 \n".into())
            )
            .unwrap(),
            "socks5://proxy.example:1080"
        );
        for (value, expected) in [
            (None, "not set"),
            (Some(String::new()), "not set"),
            (Some(" \t\n ".into()), "whitespace-only"),
        ] {
            let error = Config::resolve_proxy_url_env_value("MISSING", "account", value)
                .expect_err("invalid proxy environment value");
            assert!(error.to_string().contains(expected));
        }
    }

    #[test]
    fn advertise_base_url_validates_and_normalizes_deterministically() {
        assert_eq!(
            normalize_advertise_base_url("https://pool.example.internal/v1").expect("valid https"),
            "https://pool.example.internal/v1"
        );
        assert_eq!(
            normalize_advertise_base_url("http://192.168.1.10:11300/v1").expect("valid http"),
            "http://192.168.1.10:11300/v1"
        );
        // Trailing slash is stripped deterministically.
        assert_eq!(
            normalize_advertise_base_url("https://pool.example.internal/v1/")
                .expect("trailing slash"),
            "https://pool.example.internal/v1"
        );
        // Bare host normalizes to the API root.
        assert_eq!(
            normalize_advertise_base_url("https://pool.example.internal").expect("bare host"),
            "https://pool.example.internal/v1"
        );
        assert_eq!(
            normalize_advertise_base_url("https://pool.example.internal/").expect("bare slash"),
            "https://pool.example.internal/v1"
        );
        // Reverse-proxy prefix ending in /v1 is preserved.
        assert_eq!(
            normalize_advertise_base_url("https://example.com/prefix/v1").expect("prefix"),
            "https://example.com/prefix/v1"
        );
        // Invalid shapes fail closed without secrets in the message.
        for raw in [
            "ftp://pool.example/v1",
            "file:///v1",
            "ssh://pool.example/v1",
            "data:text/plain,hi",
            "pool.example/v1",
            "https://user:pass@pool.example/v1",
            "https://pool.example/v1#frag",
            "https://pool.example/v1?x=1",
            "https://pool.example/v1 with space",
            "https://pool.example/v1\n",
            "https://pool.example/custom",
            "https://pool.example/v1/extra",
            "https://",
            "",
        ] {
            assert!(
                normalize_advertise_base_url(raw).is_err(),
                "must reject {raw:?}"
            );
        }
        // Oversize is bounded.
        let oversize = format!("https://example.com/{}", "a".repeat(3000));
        assert!(normalize_advertise_base_url(&oversize).is_err());

        // Config validation normalizes in place.
        let mut config = Config::default();
        config.integrations.advertise_base_url =
            Some("https://pool.example.internal/v1/".to_owned());
        config.validate().expect("advertise validates");
        assert_eq!(
            config.integrations.advertise_base_url.as_deref(),
            Some("https://pool.example.internal/v1")
        );
        let mut bad = Config::default();
        bad.integrations.advertise_base_url = Some("https://pool.example/custom".to_owned());
        assert!(bad.validate().is_err());
    }

    #[test]
    fn withdrawn_tool_execution_switches_fail_without_echoing_the_backend() {
        let mut config = Config::default();
        assert!(!config.tools.enabled);
        assert!(!config.tools.gateway_enabled);
        assert!(!config.tools.hosted_execution_enabled);
        config
            .validate()
            .expect("absent execution switches validate");

        let secret_url = "http://user:super-secret-token@127.0.0.1:11320/mcp?x=1";
        let cases = [
            "tools.enabled",
            "tools.gateway_enabled",
            "tools.hosted_execution_enabled",
        ];
        for field in cases {
            let mut invalid = Config::default();
            invalid.tools.base_url = secret_url.to_owned();
            match field {
                "tools.enabled" => invalid.tools.enabled = true,
                "tools.gateway_enabled" => invalid.tools.gateway_enabled = true,
                _ => invalid.tools.hosted_execution_enabled = true,
            }
            let error = invalid.validate().expect_err(field);
            let message = error.to_string();
            assert!(message.contains(field), "{message}");
            assert!(
                message.contains("tool execution belongs to the client"),
                "{message}"
            );
            assert!(!message.contains("super-secret-token"), "{message}");
            assert!(!message.contains(secret_url), "{message}");
        }

        let mut disabled = Config::default();
        disabled.tools.base_url = secret_url.to_owned();
        disabled.tools.connect_timeout_s = f64::NAN;
        disabled
            .validate()
            .expect("false switches do not start execution");
    }

    #[test]
    fn inert_external_model_info_notice_is_secret_free_and_ignores_disabled_sources() {
        let mut config = Config::default();
        config.model_info.sources.openrouter.api_key = Some("secret-sentinel".to_owned());
        let notice = config
            .model_info
            .sources
            .external_source_notice()
            .expect("default enabled external source is reported");
        assert!(notice.contains("openrouter"));
        assert!(notice.contains("no fetcher in this build"));
        assert!(notice.contains("publish nothing"));
        assert!(!notice.contains("secret-sentinel"));
        assert!(!notice.contains("provider_catalog"));

        config.model_info.sources.openrouter.enabled = false;
        assert!(config.model_info.sources.external_source_notice().is_none());
        config.model_info.sources.artificial_analysis.enabled = true;
        let notice = config
            .model_info
            .sources
            .external_source_notice()
            .expect("enabled artificial-analysis source is reported");
        assert!(notice.contains("artificial_analysis"));
        assert!(!notice.contains("openrouter"));
        assert!(!notice.contains("secret-sentinel"));

        config.model_info.sources.artificial_analysis.enabled = false;
        config.model_info.sources.huggingface.enabled = false;
        assert!(config.model_info.sources.external_source_notice().is_none());
    }

    #[test]
    fn local_metadata_profile_names_external_sources_and_keeps_defaults() {
        let mut defaults = Config::default();
        assert!(defaults.validate().is_ok());
        assert_eq!(
            local_metadata_violations(&defaults),
            vec!["model_info.sources.openrouter.enabled"]
        );
        let mut local = defaults;
        local.model_info.sources.openrouter.enabled = false;
        local.model_info.sources.provider_catalog.enabled = true;
        assert!(local_metadata_violations(&local).is_empty());

        let mut openrouter = local.clone();
        openrouter.model_info.sources.openrouter.enabled = true;
        openrouter.model_info.sources.openrouter.api_key =
            Some("sk-local-doctor-secret".to_owned());
        let openrouter_keys = local_metadata_violations(&openrouter);
        assert_eq!(
            openrouter_keys,
            vec!["model_info.sources.openrouter.enabled"]
        );
        assert!(!openrouter_keys.join(" ").contains("sk-local-doctor-secret"));

        let mut pricing = local.clone();
        pricing.pricing.catalogs.openrouter.enabled = true;
        assert_eq!(
            local_metadata_violations(&pricing),
            vec!["pricing.catalogs.openrouter.enabled"]
        );
        let mut updates = local.clone();
        updates.update_checker.enabled = true;
        assert_eq!(
            local_metadata_violations(&updates),
            vec!["update_checker.enabled"]
        );

        let mut example = Config::from_toml(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("config.local.example.toml"),
        )
        .expect("local example parses");
        assert!(example.validate().is_ok());
        assert!(local_metadata_violations(&example).is_empty());
        let message = format!(
            "local profile rejects outbound metadata or update sources: {}",
            local_metadata_violations(&openrouter).join(", ")
        );
        assert!(message.contains("model_info.sources.openrouter.enabled"));
        assert!(!message.contains("sk-local-doctor-secret"));
    }

    #[test]
    fn database_backend_defaults_to_sqlite_and_pool_capacity_is_bounded() {
        let mut config = Config::default();
        assert_eq!(config.database.backend, DatabaseBackend::Sqlite);
        assert_eq!(config.database.pool_max_connections, 8);
        config
            .validate()
            .expect("default SQLite database config validates");

        for capacity in [1, 64] {
            let mut bounded = Config::default();
            bounded.database.pool_max_connections = capacity;
            bounded
                .validate()
                .expect("pool capacity boundary validates");
        }
        for capacity in [0, 65] {
            let mut invalid = Config::default();
            invalid.database.pool_max_connections = capacity;
            let error = invalid.validate().expect_err("out-of-range pool capacity");
            assert!(error.to_string().contains("database.pool_max_connections"));
        }
    }

    #[test]
    fn sqlite_backend_does_not_validate_the_inert_postgres_url_environment_name() {
        for url_env in [
            None,
            Some(String::new()),
            Some("not a variable name".to_owned()),
        ] {
            let mut config = Config::default();
            config.database.url_env = url_env;
            config
                .validate()
                .expect("PostgreSQL URL environment setting is inert for SQLite");
        }
    }

    #[cfg(feature = "postgres")]
    #[test]
    fn postgres_requires_a_bounded_environment_variable_name_not_a_connection_value() {
        let mut valid = Config::default();
        valid.database.backend = DatabaseBackend::Postgres;
        valid.database.url_env = Some("POSTGRES_URL_1".to_owned());
        valid
            .validate()
            .expect("environment variable name validates");

        for url_env in [
            None,
            Some(String::new()),
            Some(" \t ".to_owned()),
            Some("1POSTGRES_URL".to_owned()),
            Some("postgresql://user:secret@db.invalid/app".to_owned()),
            Some("POSTGRES-URL".to_owned()),
            Some("A".repeat(129)),
        ] {
            let mut invalid = Config::default();
            invalid.database.backend = DatabaseBackend::Postgres;
            invalid.database.url_env = url_env;
            let error = invalid.validate().expect_err("invalid PostgreSQL env name");
            assert!(error.to_string().contains("database.url_env"));
            assert!(!error.to_string().contains("secret"));
        }
    }

    #[cfg(feature = "postgres")]
    #[test]
    fn postgres_accepts_sqlite_only_settings_as_inert_values() {
        let mut config = Config::default();
        config.database.backend = DatabaseBackend::Postgres;
        config.database.url_env = Some("POSTGRES_URL".to_owned());
        config.database.path = "unused-sqlite-path".to_owned();
        config.database.busy_timeout_ms = 0;
        config.database.wal = false;
        config.database.synchronous = "FULL".to_owned();
        config.database.journal_size_limit = Some(4096);
        config
            .validate()
            .expect("SQLite maintenance settings do not constrain PostgreSQL");
    }

    #[cfg(not(feature = "postgres"))]
    #[test]
    fn postgres_backend_without_feature_returns_typed_configuration_refusal() {
        let mut config = Config::default();
        config.database.backend = DatabaseBackend::Postgres;
        let error = config.validate().expect_err("PostgreSQL feature is absent");
        let ConfigError::Validation { detail } = error else {
            panic!("feature refusal must remain a typed configuration validation error");
        };
        assert!(detail.contains("requires the 'postgres' feature"));
    }

    #[test]
    fn env_file_resolution_prefers_override_then_adjacent_then_default() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let cwd = root.join("cwd");
        let home = root.join("home");
        let config_path = root.join("config").join("config.toml");
        let adjacent = root.join("config").join(".env");
        let default_env = root.join("default").join(".env");
        let override_env = root.join("override.env");
        fs::create_dir_all(adjacent.parent().expect("adjacent parent")).expect("config directory");
        fs::create_dir_all(default_env.parent().expect("default parent"))
            .expect("default directory");
        fs::create_dir_all(&cwd).expect("working directory");
        fs::create_dir_all(&home).expect("home directory");
        fs::write(&override_env, "OVERRIDE_KEY=override-value\n").expect("override env");
        fs::write(&adjacent, "ADJACENT_KEY=adjacent-value\n").expect("adjacent env");
        fs::write(&default_env, "DEFAULT_KEY=default-value\n").expect("default env");

        assert_eq!(
            resolve_env_path_with(
                Some(&config_path),
                Some(override_env.as_os_str()),
                &default_env,
                &cwd,
                &home
            ),
            Some(override_env.clone())
        );

        let home_override = home.join("home.env");
        fs::write(&home_override, "HOME_KEY=home-value\n").expect("home env");
        assert_eq!(
            resolve_env_path_with(
                Some(&config_path),
                Some(OsStr::new("~/home.env")),
                &default_env,
                &cwd,
                &home
            ),
            Some(home_override)
        );

        let relative_override = cwd.join("relative.env");
        fs::write(&relative_override, "RELATIVE_KEY=relative-value\n").expect("relative env");
        assert_eq!(
            resolve_env_path_with(
                Some(&config_path),
                Some(OsStr::new("relative.env")),
                &default_env,
                &cwd,
                &home
            ),
            Some(relative_override)
        );

        for explicit in [None, Some(OsStr::new("")), Some(OsStr::new(" \t "))] {
            assert_eq!(
                resolve_env_path_with(Some(&config_path), explicit, &default_env, &cwd, &home),
                Some(adjacent.clone())
            );
        }
        assert_eq!(
            env_file_assignment(&adjacent, "ADJACENT_KEY").as_deref(),
            Some("adjacent-value")
        );
        assert_eq!(
            resolve_env_path_with(
                Some(&config_path),
                Some(OsStr::new("missing.env")),
                &default_env,
                &cwd,
                &home
            ),
            None
        );

        fs::remove_file(&adjacent).expect("remove adjacent env");
        assert_eq!(
            resolve_env_path_with(Some(&config_path), None, &default_env, &cwd, &home),
            Some(default_env.clone())
        );
        fs::remove_file(&default_env).expect("remove default env");
        assert_eq!(
            resolve_env_path_with(Some(&config_path), None, &default_env, &cwd, &home),
            None
        );
        assert_eq!(
            resolve_env_path_with(None, None, &default_env, &cwd, &home),
            None
        );
    }

    #[test]
    fn personal_env_write_path_ignores_empty_override_and_expands_home() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let cwd = root.join("cwd");
        let home = root.join("home");
        let config_path = root.join("profile").join("config.toml");
        let adjacent = root.join("profile").join(".env");

        for explicit in [None, Some(OsStr::new("")), Some(OsStr::new(" \t "))] {
            assert_eq!(
                env_file_write_path_with(&config_path, explicit, &cwd, &home),
                adjacent
            );
        }
        assert_eq!(
            env_file_write_path_with(&config_path, Some(OsStr::new("~/custom.env")), &cwd, &home),
            home.join("custom.env")
        );
        assert_eq!(
            env_file_write_path_with(
                &config_path,
                Some(OsStr::new("relative/custom.env")),
                &cwd,
                &home
            ),
            cwd.join("relative/custom.env")
        );
        let absolute = root.join("absolute.env");
        assert_eq!(
            env_file_write_path_with(&config_path, Some(absolute.as_os_str()), &cwd, &home),
            absolute
        );
        assert_eq!(
            env_file_write_path_with(Path::new("config.toml"), None, &cwd, &home),
            PathBuf::from(".env")
        );
    }

    #[test]
    fn env_file_lookup_skips_lines_without_assignments() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let env_file = directory.path().join(".env");
        fs::write(
            &env_file,
            "BARE_LINE\n# comment\nOTHER=first\nTARGET=\"quoted\\\"value\"\n",
        )
        .expect("env file writes");
        assert_eq!(
            env_file_assignment(&env_file, "TARGET").as_deref(),
            Some("quoted\"value")
        );
        assert_eq!(
            env_file_assignment(&env_file, "OTHER").as_deref(),
            Some("first")
        );
        assert_eq!(env_file_assignment(&env_file, "MISSING"), None);
    }

    #[test]
    fn near_secret_resolvers_read_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let suffix = std::process::id();
        let server_env = format!("EGGPOOL_CYCLE17_SERVER_KEY_{suffix}");
        let email_env = format!("EGGPOOL_CYCLE17_EMAIL_PASSWORD_{suffix}");
        let billing_env = format!("EGGPOOL_CYCLE17_BILLING_TOKEN_{suffix}");
        let signing_env = format!("EGGPOOL_CYCLE17_SIGNING_KEY_{suffix}");
        let grant_env = format!("EGGPOOL_CYCLE17_GRANT_TOKEN_{suffix}");
        fs::write(
            root.join(".env"),
            format!(
                "{server_env}=server-key-value\n\
                 {email_env}=smtp-password-value\n\
                 {billing_env}=billing-token-value\n\
                 {signing_env}=signing-key-value\n\
                 {grant_env}=grant-token-value\n"
            ),
        )
        .expect("env file writes");

        let mut config = Config::default();
        config.server.api_key_env = server_env;
        config.email.password_env = email_env;
        config.billing.endpoint = "https://billing.example.test/settlements".to_owned();
        config.billing.token_env = billing_env;
        config.payments.signing_key_env = signing_env;
        config.payments.grant_token_env = grant_env;

        assert_eq!(
            config
                .resolved_server_api_key_near(Some(&config_path))
                .as_deref(),
            Some("server-key-value")
        );
        assert_eq!(
            config
                .email
                .resolved_password_near(Some(&config_path))
                .as_deref(),
            Some("smtp-password-value")
        );
        assert_eq!(
            config
                .billing
                .resolved_token_near(Some(&config_path))
                .as_deref(),
            Some("billing-token-value")
        );
        assert!(config.billing.is_deliverable_near(Some(&config_path)));
        assert_eq!(
            config
                .payments
                .resolved_signing_key_near(Some(&config_path))
                .as_deref(),
            Some("signing-key-value")
        );
        assert_eq!(
            config
                .payments
                .resolved_grant_token_near(Some(&config_path))
                .as_deref(),
            Some("grant-token-value")
        );

        // Without a configuration path the unique references stay unresolved
        // from the process environment.
        assert_eq!(config.resolved_server_api_key(), None);
        assert_eq!(config.email.resolved_password(), None);
        assert_eq!(config.billing.resolved_token(), None);
        assert!(!config.billing.is_deliverable());
        assert_eq!(config.payments.resolved_signing_key(), None);
        assert_eq!(config.payments.resolved_grant_token(), None);
    }

    #[test]
    fn proxy_env_resolution_reads_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let suffix = std::process::id();
        let direct_env = format!("EGGPOOL_CYCLE17_ACCOUNT_PROXY_{suffix}");
        let named_env = format!("EGGPOOL_CYCLE17_NAMED_PROXY_{suffix}");
        fs::write(
            root.join(".env"),
            format!(
                "{direct_env}=http://direct-proxy.example:8080\n\
                 {named_env}=socks5://named-proxy.example:1080\n"
            ),
        )
        .expect("env file writes");
        let mut config = Config::default();
        config.proxies.insert(
            "named".into(),
            ProxyConfig {
                url: None,
                url_env: Some(named_env),
            },
        );
        let account = AccountConfig {
            name: "env-proxied".into(),
            proxy_url_env: Some(direct_env),
            ..Default::default()
        };
        assert_eq!(
            config
                .resolve_account_proxy_url_near(&account, Some(&config_path))
                .unwrap(),
            Some("http://direct-proxy.example:8080".into())
        );
        let named_account = AccountConfig {
            name: "named-proxied".into(),
            proxy: Some("named".into()),
            ..Default::default()
        };
        assert_eq!(
            config
                .resolve_account_proxy_url_near(&named_account, Some(&config_path))
                .unwrap(),
            Some("socks5://named-proxy.example:1080".into())
        );
        assert!(config.resolve_account_proxy_url(&account).is_err());
        assert!(config.resolve_account_proxy_url(&named_account).is_err());
    }

    #[test]
    fn static_header_env_references_resolve_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let suffix = std::process::id();
        let provider_env = format!("EGGPOOL_CYCLE17_PROVIDER_HEADER_{suffix}");
        let surface_env = format!("EGGPOOL_CYCLE17_SURFACE_HEADER_{suffix}");
        let unresolved_env = format!("EGGPOOL_CYCLE17_UNRESOLVED_HEADER_{suffix}");
        fs::write(
            root.join(".env"),
            format!(
                "{provider_env}=provider-header-secret\n\
                 {surface_env}=surface-header-secret\n"
            ),
        )
        .expect("env file writes");
        let mut config = Config::default();
        config.providers.insert(
            "header-provider".into(),
            ProviderConfig {
                id: "header-provider".into(),
                base_url: "https://provider.example/v1".into(),
                headers: vec![
                    ProviderStaticHeaderConfig {
                        name: "x-provider".into(),
                        value: None,
                        value_env: Some(provider_env),
                    },
                    ProviderStaticHeaderConfig {
                        name: "x-unresolved".into(),
                        value: None,
                        value_env: Some(unresolved_env.clone()),
                    },
                ],
                wire_surfaces: BTreeMap::from([(
                    "openai_responses".to_owned(),
                    ProviderWireSurfaceConfig {
                        path_template: "/responses".into(),
                        headers: vec![ProviderStaticHeaderConfig {
                            name: "x-surface".into(),
                            value: None,
                            value_env: Some(surface_env),
                        }],
                        ..Default::default()
                    },
                )]),
                ..Default::default()
            },
        );

        let resolved = config.with_resolved_static_headers_near(Some(&config_path));
        let provider = resolved
            .providers
            .get("header-provider")
            .expect("provider exists");
        assert_eq!(
            provider.headers[0]
                .value
                .as_ref()
                .map(|secret| secret.expose_secret()),
            Some("provider-header-secret")
        );
        assert!(provider.headers[0].value_env.is_none());
        assert!(provider.headers[1].value.is_none());
        assert_eq!(
            provider.headers[1].value_env.as_deref(),
            Some(unresolved_env.as_str())
        );
        let surface = provider
            .wire_surfaces
            .get("openai_responses")
            .expect("surface exists");
        assert_eq!(
            surface.headers[0]
                .value
                .as_ref()
                .map(|secret| secret.expose_secret()),
            Some("surface-header-secret")
        );
        assert!(surface.headers[0].value_env.is_none());

        // The original configuration keeps its environment references.
        let original = config
            .providers
            .get("header-provider")
            .expect("provider exists");
        assert!(original.headers[0].value.is_none());
        assert!(original.headers[0].value_env.is_some());
    }

    #[test]
    fn validate_near_accepts_a_paid_profile_with_env_file_secrets() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let suffix = std::process::id();
        let billing_env = format!("EGGPOOL_CYCLE17_VALIDATE_BILLING_{suffix}");
        let account_env = format!("EGGPOOL_CYCLE17_VALIDATE_ACCOUNT_{suffix}");
        fs::write(
            root.join(".env"),
            format!(
                "{billing_env}=validated-billing-token\n\
                 {account_env}=validated-upstream-key\n"
            ),
        )
        .expect("env file writes");
        let mut config = Config::default();
        config.deployment.profile = crate::deployment::DeploymentProfile::PublicPaid
            .as_str()
            .to_owned();
        config.registration.base_url = "https://eggpool.example.test".to_owned();
        config.billing.endpoint = "https://billing.example.test/settlements".to_owned();
        config.billing.token_env = billing_env;
        config.providers.insert(
            "provider".to_owned(),
            ProviderConfig {
                id: "provider".to_owned(),
                base_url: "http://127.0.0.1:1/v1".to_owned(),
                protocols: vec!["openai".to_owned()],
                max_connections: 64,
                pool_timeout_s: 10.0,
                accounts: vec![AccountConfig {
                    name: "paid-account".to_owned(),
                    enabled: true,
                    api_key_env: account_env,
                    ..AccountConfig::default()
                }],
                ..ProviderConfig::default()
            },
        );
        assert!(config.validate_near(None).is_err());
        config
            .validate_near(Some(&config_path))
            .expect("paid profile resolves with env-file secrets");
    }

    #[test]
    fn generic_secret_resolver_reads_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        fs::write(
            root.join(".env"),
            "EGGPOOL_GENERIC_SECRET_RESOLVER_TEST=file-secret\nEGGPOOL_GENERIC_SECRET_EMPTY=\n",
        )
        .expect("env file writes");
        assert_eq!(
            secret_from_env(Some(&config_path), "EGGPOOL_GENERIC_SECRET_RESOLVER_TEST").as_deref(),
            Some("file-secret")
        );
        assert_eq!(
            secret_from_env(
                Some(&config_path),
                "  EGGPOOL_GENERIC_SECRET_RESOLVER_TEST  "
            )
            .as_deref(),
            Some("file-secret"),
            "the resolver trims a padded reference name"
        );
        assert_eq!(
            required_secret_from_env(Some(&config_path), "EGGPOOL_GENERIC_SECRET_RESOLVER_TEST"),
            Ok("file-secret".to_owned())
        );
        assert_eq!(
            required_secret_from_env(Some(&config_path), "EGGPOOL_GENERIC_SECRET_EMPTY"),
            Ok(String::new()),
            "an empty assignment stays an empty value, not Missing"
        );
        assert_eq!(
            required_secret_from_env(Some(&config_path), "EGGPOOL_GENERIC_SECRET_ABSENT"),
            Err(SecretEnvironmentError::Missing)
        );
        assert_eq!(secret_from_env(Some(&config_path), "   "), None);
    }
}
