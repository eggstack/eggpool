//! Pure, fail-closed configuration reload policy.
//!
//! This module owns semantic config comparison and redacted diagnostics; it
//! does not read files, build generations, touch the database, or publish
//! runtime state.

use std::{collections::BTreeSet, fmt, string::String, vec::Vec};

use serde::{Serialize, Serializer, ser::SerializeStruct};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReloadDisposition {
    Live,
    RestartRequired,
    Ignored,
}

impl fmt::Display for ReloadDisposition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Live => "live",
            Self::RestartRequired => "restart_required",
            Self::Ignored => "ignored",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigChange {
    pub path: String,
    pub disposition: ReloadDisposition,
    pub section: String,
    pub old_display: String,
    pub new_display: String,
    pub secret: bool,
}

impl fmt::Display for ConfigChange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} ({}) {} -> {}",
            self.path, self.disposition, self.old_display, self.new_display
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDiff {
    pub changes: Vec<ConfigChange>,
}

impl Serialize for ConfigDiff {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut state = serializer.serialize_struct("ConfigDiff", 3)?;
        state.serialize_field("changes", &self.changes)?;
        state.serialize_field("live", &self.live())?;
        state.serialize_field("restart_required", &self.restart_required())?;
        state.end()
    }
}

impl ConfigDiff {
    pub fn is_noop(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn live(&self) -> Vec<&ConfigChange> {
        self.changes
            .iter()
            .filter(|change| change.disposition == ReloadDisposition::Live)
            .collect()
    }

    pub fn restart_required(&self) -> Vec<&ConfigChange> {
        self.changes
            .iter()
            .filter(|change| change.disposition == ReloadDisposition::RestartRequired)
            .collect()
    }

    pub fn has_restart_required(&self) -> bool {
        self.changes
            .iter()
            .any(|change| change.disposition == ReloadDisposition::RestartRequired)
    }

    /// Stable, deduplicated top-level sections in path order.
    pub fn changed_sections(&self) -> Vec<String> {
        self.changes
            .iter()
            .filter_map(|change| change.path.split('.').next())
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigPolicyError {
    #[error("configuration semantic projection failed: {0}")]
    Serialization(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("configuration digest mismatch")]
pub struct DigestMismatch {
    pub expected: String,
    pub actual: String,
}

/// Return the stable semantic digest of a validated config.
///
/// Serde struct field order is fixed by the Rust schema and all dynamic maps
/// use `BTreeMap`, so TOML comments and formatting do not affect this digest.
pub fn semantic_digest(config: &Config) -> Result<String, ConfigPolicyError> {
    let bytes = serde_json::to_vec(config)
        .map_err(|error| ConfigPolicyError::Serialization(error.to_string()))?;
    let digest = Sha256::digest(bytes);
    Ok(format!("{digest:x}"))
}

/// Verify the optional caller expectation before any reload-side mutation.
pub fn verify_expected_digest(expected: Option<&str>, actual: &str) -> Result<(), DigestMismatch> {
    if expected.is_some_and(|expected| expected != actual) {
        return Err(DigestMismatch {
            expected: expected.unwrap_or_default().to_owned(),
            actual: actual.to_owned(),
        });
    }
    Ok(())
}

/// The single typed result for a validated configuration transition.
///
/// The result deliberately contains only the redacted diff.  Callers retain
/// their already-validated candidate config separately for generation or
/// process work, while diagnostics can safely display this value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigTransition {
    diff: ConfigDiff,
}

impl ConfigTransition {
    pub fn diff(&self) -> &ConfigDiff {
        &self.diff
    }

    pub fn is_noop(&self) -> bool {
        self.diff.is_noop()
    }

    pub fn has_restart_required(&self) -> bool {
        self.diff.has_restart_required()
    }

    pub fn changed_sections(&self) -> Vec<String> {
        self.diff.changed_sections()
    }

    pub fn restart_required_paths(&self) -> Vec<String> {
        self.diff
            .restart_required()
            .into_iter()
            .map(|change| change.path.clone())
            .collect()
    }
}

/// Classify a transition between two validated configs.
///
/// This is the canonical transition authority used by reload and operator
/// mutation paths.  It is pure and deterministic; it does not read files,
/// contact the server, build generations, or publish runtime state.
pub fn classify_transition(
    old: &Config,
    new: &Config,
) -> Result<ConfigTransition, ConfigPolicyError> {
    let old_value = serde_json::to_value(old)
        .map_err(|error| ConfigPolicyError::Serialization(error.to_string()))?;
    let new_value = serde_json::to_value(new)
        .map_err(|error| ConfigPolicyError::Serialization(error.to_string()))?;
    let mut changes = Vec::new();

    diff_dynamic_map(&old_value, &new_value, "providers", &mut changes, true);
    diff_accounts(&old_value, &new_value, &mut changes);

    for path in FIELD_DISPOSITIONS.iter().map(|(path, _)| *path) {
        if matches!(path, "providers" | "accounts") {
            continue;
        }
        let old_field = value_at(&old_value, path);
        let new_field = value_at(&new_value, path);
        match (old_field, new_field) {
            (None, None) => continue,
            (Some(old_field), Some(new_field)) => {
                if old_field == new_field {
                    continue;
                }
                let (old_display, new_display) = if path == "model_routers" {
                    (
                        display_router_count(old_field),
                        display_router_count(new_field),
                    )
                } else {
                    (
                        display_value(old_field, is_secret_path(path), path),
                        display_value(new_field, is_secret_path(path), path),
                    )
                };
                changes.push(change(path, old_display, new_display, is_secret_path(path)));
            }
            // Added/removed fields are real changes, not no-ops: emit a
            // record so `disposition_for` (RestartRequired by default)
            // forces a restart instead of silently treating it as live.
            (None, Some(new_field)) => {
                let new_display = if path == "model_routers" {
                    display_router_count(new_field)
                } else {
                    display_value(new_field, is_secret_path(path), path)
                };
                changes.push(change(path, "<absent>", new_display, is_secret_path(path)));
            }
            (Some(old_field), None) => {
                let old_display = if path == "model_routers" {
                    display_router_count(old_field)
                } else {
                    display_value(old_field, is_secret_path(path), path)
                };
                changes.push(change(path, old_display, "<absent>", is_secret_path(path)));
            }
        }
    }

    changes.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(ConfigTransition {
        diff: ConfigDiff { changes },
    })
}

/// Backwards-compatible name for callers that need the policy diff itself.
pub fn compute_diff(old: &Config, new: &Config) -> Result<ConfigDiff, ConfigPolicyError> {
    Ok(classify_transition(old, new)?.diff)
}

fn diff_dynamic_map(
    old: &Value,
    new: &Value,
    root: &str,
    changes: &mut Vec<ConfigChange>,
    structured: bool,
) {
    let old_map = old.get(root).and_then(Value::as_object);
    let new_map = new.get(root).and_then(Value::as_object);
    let keys = old_map
        .into_iter()
        .flat_map(|map| map.keys())
        .chain(new_map.into_iter().flat_map(|map| map.keys()))
        .map(String::as_str)
        .collect::<BTreeSet<_>>();

    for key in keys {
        let path = format!("{root}.{key}");
        let old_entry = old_map.and_then(|map| map.get(key));
        let new_entry = new_map.and_then(|map| map.get(key));
        match (old_entry, new_entry) {
            (None, Some(_)) => changes.push(change(path, "<missing>", "", false)),
            (Some(_), None) => changes.push(change(path, "", "<missing>", false)),
            (Some(old_entry), Some(new_entry)) if old_entry != new_entry => {
                // Always derive the secret flag from the path: a hardcoded
                // `false` here would put a provider `api_key` value into reload
                // diagnostics.
                let secret = is_secret_path(&path);
                if structured {
                    diff_structured(&path, old_entry, new_entry, changes);
                } else {
                    let old_display = display_value(old_entry, secret, &path);
                    let new_display = display_value(new_entry, secret, &path);
                    changes.push(change(path, old_display, new_display, secret));
                }
            }
            _ => {}
        }
    }
}

fn diff_accounts(old: &Value, new: &Value, changes: &mut Vec<ConfigChange>) {
    let mut old_accounts = std::collections::BTreeMap::new();
    let mut new_accounts = std::collections::BTreeMap::new();
    collect_accounts(old, &mut old_accounts);
    collect_accounts(new, &mut new_accounts);
    let keys = old_accounts
        .keys()
        .chain(new_accounts.keys())
        .map(String::as_str)
        .collect::<BTreeSet<_>>();

    for key in keys {
        let path = format!("accounts.{key}");
        match (old_accounts.get(key), new_accounts.get(key)) {
            (None, Some(account)) => {
                changes.push(change(path, "<missing>", account_env_name(account), false))
            }
            (Some(account), None) => {
                changes.push(change(path, account_env_name(account), "<missing>", false))
            }
            (Some(old_account), Some(new_account)) if old_account != new_account => {
                diff_structured(&path, old_account, new_account, changes)
            }
            _ => {}
        }
    }
}

fn account_env_name(account: &Value) -> String {
    account
        .get("api_key_env")
        .and_then(Value::as_str)
        .filter(|value| {
            !value.is_empty()
                && value
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '_')
        })
        .unwrap_or("")
        .to_owned()
}

fn collect_accounts<'a>(
    value: &'a Value,
    accounts: &mut std::collections::BTreeMap<String, &'a Value>,
) {
    let Some(providers) = value.get("providers").and_then(Value::as_object) else {
        return;
    };
    for (provider_id, provider) in providers {
        let Some(items) = provider.get("accounts").and_then(Value::as_array) else {
            continue;
        };
        for account in items {
            let Some(name) = account.get("name").and_then(Value::as_str) else {
                continue;
            };
            accounts.insert(format!("{provider_id}/{name}"), account);
        }
    }
}

fn diff_structured(path: &str, old: &Value, new: &Value, changes: &mut Vec<ConfigChange>) {
    let (Some(old_map), Some(new_map)) = (old.as_object(), new.as_object()) else {
        changes.push(change(
            path,
            display_value(old, false, path),
            display_value(new, false, path),
            false,
        ));
        return;
    };
    let keys = old_map
        .keys()
        .chain(new_map.keys())
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    for key in keys {
        let child_path = format!("{path}.{key}");
        let old_value = old_map.get(key);
        let new_value = new_map.get(key);
        match (old_value, new_value) {
            (None, Some(_)) => changes.push(change(child_path, "<missing>", "", false)),
            (Some(_), None) => changes.push(change(child_path, "", "<missing>", false)),
            (Some(old_value), Some(new_value)) if old_value != new_value => {
                let secret = is_secret_path(&child_path);
                let old_display = display_value(old_value, secret, &child_path);
                let new_display = display_value(new_value, secret, &child_path);
                changes.push(change(child_path, old_display, new_display, secret));
            }
            _ => {}
        }
    }
}

fn change(
    path: impl Into<String>,
    old_display: impl Into<String>,
    new_display: impl Into<String>,
    secret: bool,
) -> ConfigChange {
    let path = path.into();
    ConfigChange {
        disposition: disposition_for(&path),
        section: path.split('.').next().unwrap_or(&path).to_owned(),
        old_display: old_display.into(),
        new_display: new_display.into(),
        path,
        secret,
    }
}

fn value_at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(value, |cursor, segment| cursor.get(segment))
}

fn is_secret_path(path: &str) -> bool {
    path.rsplit('.').next().is_some_and(is_secret_name)
}

fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "api_key"
            | "api_key_env"
            | "proxy_url"
            | "proxy_url_env"
            | "signing_key"
            | "signing_key_env"
            // A provider's static header collection carries credentials
            // through `ProviderStaticHeaderConfig.value`; hide the whole
            // collection rather than exposing individual header values.
            | "headers"
    ) || name.contains("token")
        || name.contains("password")
        || name.contains("secret")
        || name.contains("credential")
}

fn display_router_count(value: &Value) -> String {
    let count = value.as_object().map_or(0, serde_json::Map::len);
    format!(
        "{count} configured {}",
        if count == 1 { "router" } else { "routers" }
    )
}

fn display_value(value: &Value, secret: bool, context: &str) -> String {
    if secret {
        return "<changed>".to_owned();
    }
    match value {
        Value::Null => "None".to_owned(),
        Value::Bool(value) => if *value { "True" } else { "False" }.to_owned(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => sanitize_text_for_audit(value, context),
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(|value| display_value(value, false, context))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(values) => {
            let mut keys = values.keys().collect::<Vec<_>>();
            keys.sort();
            let rendered = keys
                .into_iter()
                .map(|key| {
                    let child = format!("{context}.{key}");
                    let secret =
                        is_secret_name(key) || (key == "url" && context.starts_with("proxies"));
                    format!("{key}={}", display_value(&values[key], secret, &child))
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{rendered}}}")
        }
    }
}

/// Scrub common credential-shaped text before it reaches operator output.
pub fn sanitize_text_for_audit(value: &str, context: &str) -> String {
    let mut output = value.to_owned();
    for marker in [
        "Bearer ",
        "Basic ",
        "secret=",
        "secret:",
        "token=",
        "token:",
        "password=",
        "password:",
        "api_key=",
        "api_key:",
        "api-key=",
        "api-key:",
    ] {
        while let Some(start) = find_ascii_case_insensitive(&output, marker) {
            let value_start = start + marker.len();
            let end = output[value_start..]
                .find(char::is_whitespace)
                .map_or(output.len(), |offset| value_start + offset);
            output.replace_range(start..end, "<redacted>");
        }
    }
    for prefix in [
        "sk-proj-", "sk-or-", "sk-ant-", "sk-", "key-", "glpat-", "ghp_", "xai-",
    ] {
        while let Some(start) = find_ascii_case_insensitive(&output, prefix) {
            let value_start = start + prefix.len();
            let end = output[value_start..]
                .find(|character: char| {
                    !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
                })
                .map_or(output.len(), |offset| value_start + offset);
            if end == value_start {
                break;
            }
            output.replace_range(start..end, "<redacted>");
        }
    }
    if let Some(scheme_end) = output.find("://") {
        let credentials_start = scheme_end + 3;
        if let Some(at_offset) = output[credentials_start..].find('@') {
            let at = credentials_start + at_offset;
            if output[credentials_start..at].contains(':') {
                output.replace_range(credentials_start..at, "<redacted>");
            }
        }
    }
    let _ = context;
    output
}

/// First byte offset of `needle` in `value`, compared ASCII-case-insensitively
/// without allocating. Scanning one byte at a time is correct because a UTF-8
/// continuation byte can never begin an ASCII needle.
fn find_ascii_case_insensitive(value: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || needle.len() > value.len() {
        return None;
    }
    let bytes = value.as_bytes();
    let needle = needle.as_bytes();
    (0..=value.len() - needle.len())
        .find(|index| bytes[*index..*index + needle.len()].eq_ignore_ascii_case(needle))
}

const DYNAMIC_RULES: &[(&str, ReloadDisposition)] = &[
    ("providers.<provider_id>", ReloadDisposition::Live),
    (
        "accounts.<provider_id>/<account_name>",
        ReloadDisposition::Live,
    ),
    ("model_overrides.<model_id>", ReloadDisposition::Live),
    ("model_capabilities.<model_id>", ReloadDisposition::Live),
    ("transcoder.<field>", ReloadDisposition::Live),
    ("cache.<field>", ReloadDisposition::RestartRequired),
    ("models.<field>", ReloadDisposition::Live),
];

// R001's established compatibility policy is copied as a reviewable, sorted
// Rust table.
const FIELD_DISPOSITIONS: &[(&str, ReloadDisposition)] = &[
    ("accounts", ReloadDisposition::Live),
    (
        "admission_fairness.global_requests_per_minute",
        ReloadDisposition::Live,
    ),
    (
        "admission_fairness.max_tracked_principals",
        ReloadDisposition::Live,
    ),
    (
        "admission_fairness.requests_per_minute_per_principal",
        ReloadDisposition::Live,
    ),
    ("backup.directory", ReloadDisposition::RestartRequired),
    ("backup.enabled", ReloadDisposition::Live),
    ("backup.include_env", ReloadDisposition::RestartRequired),
    ("backup.interval_s", ReloadDisposition::Live),
    ("backup.retain_count", ReloadDisposition::Live),
    ("backup.startup_delay_s", ReloadDisposition::Live),
    // The accounting switch widens the admission snapshot gate and decides
    // whether the finalizer posts a debit, so it is captured by the published
    // generation rather than read per request. Restart-required for the same
    // reason as `deployment.profile`: an in-flight request must not observe a
    // different admission rule than the one it was admitted under.
    (
        "billing.allowance_accounting",
        ReloadDisposition::RestartRequired,
    ),
    // Settlement delivery is built with the generation: the client, its
    // endpoint, and its credential are all process-fixed, so a change under a
    // running instance is not available.
    ("billing.batch_size", ReloadDisposition::RestartRequired),
    ("billing.endpoint", ReloadDisposition::RestartRequired),
    ("billing.timeout_s", ReloadDisposition::RestartRequired),
    ("billing.token", ReloadDisposition::RestartRequired),
    ("billing.token_env", ReloadDisposition::RestartRequired),
    ("dashboard.enabled", ReloadDisposition::RestartRequired),
    ("dashboard.public", ReloadDisposition::RestartRequired),
    (
        "dashboard.refresh_interval_s",
        ReloadDisposition::RestartRequired,
    ),
    ("dashboard.retain_event_days", ReloadDisposition::Live),
    (
        "dashboard.retain_request_stats_days",
        ReloadDisposition::Live,
    ),
    (
        "dashboard.store_request_content",
        ReloadDisposition::RestartRequired,
    ),
    ("dashboard.theme", ReloadDisposition::RestartRequired),
    // Deprecated unused key (embedded dashboard assets); changing it is a
    // no-op and never requires a restart.
    ("dashboard.themes_dir", ReloadDisposition::Live),
    ("database.backend", ReloadDisposition::RestartRequired),
    (
        "database.busy_timeout_ms",
        ReloadDisposition::RestartRequired,
    ),
    (
        "database.journal_size_limit",
        ReloadDisposition::RestartRequired,
    ),
    ("database.path", ReloadDisposition::RestartRequired),
    (
        "database.pool_max_connections",
        ReloadDisposition::RestartRequired,
    ),
    ("database.synchronous", ReloadDisposition::RestartRequired),
    ("database.url_env", ReloadDisposition::RestartRequired),
    ("database.wal", ReloadDisposition::RestartRequired),
    // Exposure posture is a startup decision: the published generation
    // carries the resolved profile and server adapters read it from there, so
    // a change cannot be applied to a live instance. Do not "optimize" this
    // to Live.
    ("deployment.profile", ReloadDisposition::RestartRequired),
    // Capacity posture is fixed for admitted work: an in-flight request must
    // not observe two postures.
    ("deployment.capacity", ReloadDisposition::RestartRequired),
    // Cluster coordination is selected once at startup; a running generation
    // must not switch between process-local and shared limiters.
    ("cluster.mode", ReloadDisposition::RestartRequired),
    // Email delivery and registration are published-generation facts: the
    // mailer and the route mount are built with the generation, so a change
    // under a running instance is not available. Both sections are inert
    // unless the deployment profile allows them.
    ("email.enabled", ReloadDisposition::RestartRequired),
    ("email.from_address", ReloadDisposition::RestartRequired),
    ("email.from_name", ReloadDisposition::RestartRequired),
    ("email.host", ReloadDisposition::RestartRequired),
    ("email.password", ReloadDisposition::RestartRequired),
    ("email.password_env", ReloadDisposition::RestartRequired),
    ("email.port", ReloadDisposition::RestartRequired),
    ("email.timeout_s", ReloadDisposition::RestartRequired),
    ("email.tls", ReloadDisposition::RestartRequired),
    ("email.username", ReloadDisposition::RestartRequired),
    ("integrations.advertise_base_url", ReloadDisposition::Live),
    (
        "limits.five_hour_microdollars",
        ReloadDisposition::RestartRequired,
    ),
    (
        "limits.monthly_microdollars",
        ReloadDisposition::RestartRequired,
    ),
    (
        "limits.weekly_microdollars",
        ReloadDisposition::RestartRequired,
    ),
    (
        "maintenance.contention_defer_above_lock_wait_p95_ms",
        ReloadDisposition::Live,
    ),
    ("maintenance.max_batches_per_tick", ReloadDisposition::Live),
    ("maintenance.max_deferral_age_s", ReloadDisposition::Live),
    ("maintenance.max_rows_per_batch", ReloadDisposition::Live),
    ("maintenance.max_tick_duration_ms", ReloadDisposition::Live),
    (
        "maintenance.p0_max_batches_per_tick",
        ReloadDisposition::Live,
    ),
    ("maintenance.p0_max_rows_per_batch", ReloadDisposition::Live),
    (
        "maintenance.p0_max_tick_duration_ms",
        ReloadDisposition::Live,
    ),
    ("metrics.aggregate_only", ReloadDisposition::RestartRequired),
    (
        "metrics.cleanup_interval_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "metrics.cleanup_max_rows_per_pass",
        ReloadDisposition::RestartRequired,
    ),
    ("metrics.detailed_span_sample_rate", ReloadDisposition::Live),
    (
        "metrics.dispatch_spans.sample_rate",
        ReloadDisposition::Live,
    ),
    (
        "metrics.dispatch_spans.window_size",
        ReloadDisposition::RestartRequired,
    ),
    (
        "metrics.event_loop_lag_enabled",
        ReloadDisposition::RestartRequired,
    ),
    ("metrics.flush_interval_s", ReloadDisposition::Live),
    (
        "metrics.max_buffered_events",
        ReloadDisposition::RestartRequired,
    ),
    (
        "metrics.operational_event_retain_days",
        ReloadDisposition::Live,
    ),
    (
        "metrics.rollup_retain_days",
        ReloadDisposition::RestartRequired,
    ),
    (
        "metrics.routing_decision_retain_days",
        ReloadDisposition::Live,
    ),
    (
        "metrics.timeseries_bucket_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "metrics.trace_sample_rate",
        ReloadDisposition::RestartRequired,
    ),
    ("metrics.write_mode", ReloadDisposition::RestartRequired),
    ("model_capabilities", ReloadDisposition::Live),
    ("model_info.aliases", ReloadDisposition::RestartRequired),
    (
        "model_info.conflict_ttl_s",
        ReloadDisposition::RestartRequired,
    ),
    ("model_info.enabled", ReloadDisposition::Live),
    (
        "model_info.include_in_models_endpoint",
        ReloadDisposition::RestartRequired,
    ),
    ("model_info.known_ttl_s", ReloadDisposition::RestartRequired),
    (
        "model_info.max_models_per_cycle",
        ReloadDisposition::RestartRequired,
    ),
    ("model_info.overrides", ReloadDisposition::RestartRequired),
    (
        "model_info.partial_ttl_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "model_info.refresh_interval_s",
        ReloadDisposition::RestartRequired,
    ),
    ("model_info.sources", ReloadDisposition::RestartRequired),
    (
        "model_info.sparse_new_accelerated_days",
        ReloadDisposition::RestartRequired,
    ),
    (
        "model_info.sparse_new_initial_ttl_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "model_info.sparse_new_later_ttl_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "model_info.startup_refresh",
        ReloadDisposition::RestartRequired,
    ),
    (
        "model_info.store_raw_observations",
        ReloadDisposition::RestartRequired,
    ),
    ("model_overrides", ReloadDisposition::Live),
    ("model_routers", ReloadDisposition::Live),
    ("models.allow_stale_catalog", ReloadDisposition::Live),
    (
        "models.catalog_withdrawal_policy",
        ReloadDisposition::RestartRequired,
    ),
    ("models.collapse_models", ReloadDisposition::Live),
    ("models.expose_mode", ReloadDisposition::Live),
    ("models.ping_retain_days", ReloadDisposition::Live),
    ("models.refresh_interval_s", ReloadDisposition::Live),
    ("models.stale_after_s", ReloadDisposition::Live),
    ("models.startup_refresh", ReloadDisposition::RestartRequired),
    (
        "network.connect_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "network.keepalive_expiry_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "network.max_connections",
        ReloadDisposition::RestartRequired,
    ),
    ("network.max_keepalive", ReloadDisposition::RestartRequired),
    ("network.read_timeout_s", ReloadDisposition::RestartRequired),
    // The payment boundary is a constructor fact, not a per-request read: the
    // checkout signer, the inbound grant credential, and the top-up delivery
    // client are all built with the generation, and the route group is mounted
    // only when the section is configured. A change under a running instance
    // is therefore not available, exactly like the `[billing]` credential.
    (
        "payments.auto_topup_threshold_microdollars",
        ReloadDisposition::RestartRequired,
    ),
    (
        "payments.checkout_base_url",
        ReloadDisposition::RestartRequired,
    ),
    (
        "payments.default_amount_microdollars",
        ReloadDisposition::RestartRequired,
    ),
    ("payments.grant_token", ReloadDisposition::RestartRequired),
    (
        "payments.grant_token_env",
        ReloadDisposition::RestartRequired,
    ),
    (
        "payments.max_amount_microdollars",
        ReloadDisposition::RestartRequired,
    ),
    ("payments.signing_key", ReloadDisposition::RestartRequired),
    (
        "payments.signing_key_env",
        ReloadDisposition::RestartRequired,
    ),
    ("payments.topup_url", ReloadDisposition::RestartRequired),
    (
        "pricing.catalogs.aliases",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.api_key",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.base_url",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.enabled",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.max_entries",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.options",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.priority",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.opencode_zen.ttl_seconds",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.api_key",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.base_url",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.enabled",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.max_entries",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.options",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.priority",
        ReloadDisposition::RestartRequired,
    ),
    (
        "pricing.catalogs.openrouter.ttl_seconds",
        ReloadDisposition::RestartRequired,
    ),
    ("pricing.fallback", ReloadDisposition::RestartRequired),
    ("providers", ReloadDisposition::Live),
    ("proxies", ReloadDisposition::RestartRequired),
    // The public-site branding snapshot is a published-generation fact, so
    // every leaf is restart-required. Do not "optimize" these to Live.
    (
        "public_site.accent_color",
        ReloadDisposition::RestartRequired,
    ),
    ("public_site.assets_dir", ReloadDisposition::RestartRequired),
    ("public_site.brand_name", ReloadDisposition::RestartRequired),
    ("public_site.intro", ReloadDisposition::RestartRequired),
    (
        "public_site.primary_color",
        ReloadDisposition::RestartRequired,
    ),
    (
        "public_site.pricing_copy",
        ReloadDisposition::RestartRequired,
    ),
    (
        "public_site.privacy_url",
        ReloadDisposition::RestartRequired,
    ),
    ("public_site.tagline", ReloadDisposition::RestartRequired),
    ("public_site.terms_url", ReloadDisposition::RestartRequired),
    // Author attribution changes only the public projection and can be applied
    // by publishing a reloaded configuration; it is not an authorization fact.
    ("public_stats.model_authors", ReloadDisposition::Live),
    (
        "readiness_probe.enabled",
        ReloadDisposition::RestartRequired,
    ),
    (
        "readiness_probe.freshness_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "readiness_probe.initial_probe",
        ReloadDisposition::RestartRequired,
    ),
    (
        "readiness_probe.interval_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "readiness_probe.timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    // Registration is a route-mount and generation fact: the routes are
    // mounted from the published generation's configuration, so a change
    // under a running instance is not available.
    ("registration.base_url", ReloadDisposition::RestartRequired),
    ("registration.enabled", ReloadDisposition::RestartRequired),
    (
        "registration.invitations_enabled",
        ReloadDisposition::RestartRequired,
    ),
    (
        "registration.verification_required",
        ReloadDisposition::RestartRequired,
    ),
    ("routing.fairness_epsilon", ReloadDisposition::Live),
    ("routing.fairness_mode", ReloadDisposition::Live),
    ("routing.fairness_scope", ReloadDisposition::Live),
    ("routing.health_penalty", ReloadDisposition::Live),
    ("routing.inflight_penalty", ReloadDisposition::Live),
    ("routing.local_quota_mode", ReloadDisposition::Live),
    ("routing.max_retries_before_stream", ReloadDisposition::Live),
    ("routing.near_tie_epsilon", ReloadDisposition::Live),
    (
        "routing.quota_exhausted_cooldown_seconds",
        ReloadDisposition::Live,
    ),
    ("routing.randomize_near_ties", ReloadDisposition::Live),
    ("routing.strategy", ReloadDisposition::Live),
    (
        "routing.trace.flush_interval_s",
        ReloadDisposition::RestartRequired,
    ),
    ("routing.trace.guard_cooldown_s", ReloadDisposition::Live),
    (
        "routing.trace.guard_oldest_event_age_s",
        ReloadDisposition::Live,
    ),
    (
        "routing.trace.guard_queue_occupancy_threshold",
        ReloadDisposition::Live,
    ),
    (
        "routing.trace.include_score_components",
        ReloadDisposition::Live,
    ),
    (
        "routing.trace.max_batch_size",
        ReloadDisposition::RestartRequired,
    ),
    ("routing.trace.mode", ReloadDisposition::Live),
    (
        "routing.trace.queue_capacity",
        ReloadDisposition::RestartRequired,
    ),
    ("routing.trace.sample_rate", ReloadDisposition::Live),
    (
        "routing.trace.shutdown_flush_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "routing.trace.skip_above_lock_wait_p95_ms",
        ReloadDisposition::Live,
    ),
    (
        "routing.unknown_request_reservation_microdollars",
        ReloadDisposition::Live,
    ),
    (
        "routing.wire_negotiation.cache_max_entries",
        ReloadDisposition::Live,
    ),
    ("routing.wire_negotiation.enabled", ReloadDisposition::Live),
    (
        "routing.wire_negotiation.learned_preference_ttl_s",
        ReloadDisposition::Live,
    ),
    (
        "routing.wire_negotiation.max_concurrent_per_provider",
        ReloadDisposition::Live,
    ),
    (
        "routing.wire_negotiation.min_negotiation_interval_s",
        ReloadDisposition::Live,
    ),
    (
        "routing.wire_negotiation.rejection_cooldown_s",
        ReloadDisposition::Live,
    ),
    (
        "security.allow_insecure_web_auth",
        ReloadDisposition::RestartRequired,
    ),
    ("security.allowed_hosts", ReloadDisposition::RestartRequired),
    ("security.cors_origins", ReloadDisposition::RestartRequired),
    (
        "security.persist_redacted_error_detail",
        ReloadDisposition::Live,
    ),
    (
        "security.redact_headers",
        ReloadDisposition::RestartRequired,
    ),
    (
        "security.trusted_proxies",
        ReloadDisposition::RestartRequired,
    ),
    ("server.access_log", ReloadDisposition::RestartRequired),
    ("server.api_key", ReloadDisposition::RestartRequired),
    ("server.api_key_env", ReloadDisposition::RestartRequired),
    ("server.host", ReloadDisposition::RestartRequired),
    ("server.log_level", ReloadDisposition::RestartRequired),
    ("server.max_request_body_bytes", ReloadDisposition::Live),
    ("server.port", ReloadDisposition::RestartRequired),
    ("server.threads", ReloadDisposition::RestartRequired),
    // Operator-only diagnostic connection. It is read by a short-lived CLI
    // command and is absent from runtime generations.
    ("tools", ReloadDisposition::RestartRequired),
    ("transcoder", ReloadDisposition::Live),
    ("update_checker.enabled", ReloadDisposition::RestartRequired),
    ("upstream.base_url", ReloadDisposition::RestartRequired),
    (
        "upstream.connect_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "upstream.keepalive_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "upstream.max_connections",
        ReloadDisposition::RestartRequired,
    ),
    ("upstream.max_keepalive", ReloadDisposition::RestartRequired),
    (
        "upstream.pool_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "upstream.read_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
    (
        "upstream.write_timeout_s",
        ReloadDisposition::RestartRequired,
    ),
];

pub fn field_dispositions() -> &'static [(&'static str, ReloadDisposition)] {
    FIELD_DISPOSITIONS
}

pub fn dynamic_rules() -> &'static [(&'static str, ReloadDisposition)] {
    DYNAMIC_RULES
}

/// Exact policy lookup, with only the established blanket dynamic rules.
/// Everything else is restart-required. Prefixes mirror `DYNAMIC_RULES`
/// (`models.*` is Live, `cache.*` is RestartRequired).
pub fn disposition_for(path: &str) -> ReloadDisposition {
    if let Some((_, disposition)) = FIELD_DISPOSITIONS.iter().find(|(known, _)| *known == path) {
        return *disposition;
    }
    for (prefix, disposition) in [
        ("providers.", ReloadDisposition::Live),
        ("accounts.", ReloadDisposition::Live),
        ("model_overrides.", ReloadDisposition::Live),
        ("model_capabilities.", ReloadDisposition::Live),
        ("transcoder.", ReloadDisposition::Live),
        ("models.", ReloadDisposition::Live),
        ("cache.", ReloadDisposition::RestartRequired),
    ] {
        if path.starts_with(prefix) {
            return disposition;
        }
    }
    ReloadDisposition::RestartRequired
}

const SCHEMA_COLLAPSE: &[&str] = &[
    "accounts",
    "model_capabilities",
    "model_info.aliases",
    "model_info.overrides",
    "model_info.sources",
    "model_overrides",
    "model_routers",
    "providers",
    "proxies",
    "transcoder",
    "tools",
];

/// Return the stable leaf projection used by the schema-coverage guard.
pub fn schema_paths() -> Result<Vec<String>, ConfigPolicyError> {
    let value = serde_json::to_value(Config::default())
        .map_err(|error| ConfigPolicyError::Serialization(error.to_string()))?;
    let mut paths = Vec::new();
    collect_schema_paths(&value, "", &mut paths);
    paths.sort();
    Ok(paths)
}

fn collect_schema_paths(value: &Value, prefix: &str, paths: &mut Vec<String>) {
    if !prefix.is_empty() && SCHEMA_COLLAPSE.contains(&prefix) {
        paths.push(prefix.to_owned());
        return;
    }
    match value {
        Value::Object(values) if values.is_empty() => {
            if !prefix.is_empty() {
                paths.push(prefix.to_owned());
            }
        }
        Value::Object(values) => {
            for (key, value) in values {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                collect_schema_paths(value, &path, paths);
            }
        }
        Value::Array(_) => paths.push(prefix.to_owned()),
        _ => paths.push(prefix.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_stats_author_mapping_classifies_as_live() {
        let old = Config::default();
        let mut new = old.clone();
        new.public_stats
            .model_authors
            .insert("vendor/model".to_owned(), "OpenAI".to_owned());

        let transition = classify_transition(&old, &new).expect("classify transition");
        let changes = &transition.diff().changes;
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "public_stats.model_authors");
        assert_eq!(changes[0].disposition, ReloadDisposition::Live);
        assert_eq!(
            disposition_for("public_stats.model_authors"),
            ReloadDisposition::Live
        );
    }

    #[test]
    fn capacity_posture_changes_require_a_restart() {
        let old = Config::default();
        let mut new = old.clone();
        new.deployment.capacity = crate::deployment::CapacityPosture::Local
            .as_str()
            .to_owned();

        let transition = classify_transition(&old, &new).expect("classify transition");
        let changes = &transition.diff().changes;
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "deployment.capacity");
        assert_eq!(changes[0].disposition, ReloadDisposition::RestartRequired);
        assert_eq!(
            disposition_for("deployment.capacity"),
            ReloadDisposition::RestartRequired
        );
    }

    #[test]
    fn admission_fairness_principal_bound_changes_are_live() {
        let old = Config::default();
        let mut new = old.clone();
        new.admission_fairness.max_tracked_principals = 8_192;

        let transition = classify_transition(&old, &new).expect("classify transition");
        let changes = &transition.diff().changes;
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, "admission_fairness.max_tracked_principals");
        assert_eq!(changes[0].disposition, ReloadDisposition::Live);
        assert_eq!(
            disposition_for("admission_fairness.max_tracked_principals"),
            ReloadDisposition::Live
        );
    }
}
