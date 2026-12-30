//! Durable operator routing policy rows.
//!
//! This module owns SQL only. Validation, snapshot immutability, and cache
//! freshness live in `crate::routing_policy`; the repository stays a thin set
//! of functions over one connection so a caller can compose a write and its
//! audit row in a single transaction.

use std::collections::BTreeMap;

use crate::db::sql::{self, params};
use serde::{Deserialize, Serialize};

/// Exposure projection: canonical model names or provider-qualified names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExposureMode {
    #[default]
    Consolidated,
    Separate,
}

impl ExposureMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "consolidated" => Some(Self::Consolidated),
            "separate" => Some(Self::Separate),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Consolidated => "consolidated",
            Self::Separate => "separate",
        }
    }
}

/// One explicit per-provider-model decision. Absence of a row means inherit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderModelPolicy {
    pub enabled: bool,
}

/// One metadata overlay. `None` fields inherit the configuration baseline and
/// then the upstream catalog fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MetadataOverride {
    pub display_name: Option<String>,
    pub context_tokens: Option<u64>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

/// The three routing-capacity key kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapacityKeyKind {
    Provider,
    ProviderModel,
    Account,
}

impl CapacityKeyKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "provider" => Some(Self::Provider),
            "provider_model" => Some(Self::ProviderModel),
            "account" => Some(Self::Account),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::ProviderModel => "provider_model",
            Self::Account => "account",
        }
    }
}

/// One canonical capacity key. Enum variant order is the acquisition order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapacityKey {
    Provider(String),
    ProviderModel {
        provider_id: String,
        model_id: String,
    },
    Account(String),
}

impl CapacityKey {
    pub fn from_parts(
        kind: CapacityKeyKind,
        provider_id: Option<String>,
        model_id: Option<String>,
        account_name: Option<String>,
    ) -> Option<Self> {
        match (kind, provider_id, model_id, account_name) {
            (CapacityKeyKind::Provider, Some(provider_id), None, None) => {
                Some(Self::Provider(provider_id))
            }
            (CapacityKeyKind::ProviderModel, Some(provider_id), Some(model_id), None) => {
                Some(Self::ProviderModel {
                    provider_id,
                    model_id,
                })
            }
            (CapacityKeyKind::Account, None, None, Some(account_name)) => {
                Some(Self::Account(account_name))
            }
            _ => None,
        }
    }

    pub fn kind(&self) -> CapacityKeyKind {
        match self {
            Self::Provider(_) => CapacityKeyKind::Provider,
            Self::ProviderModel { .. } => CapacityKeyKind::ProviderModel,
            Self::Account(_) => CapacityKeyKind::Account,
        }
    }

    pub fn provider_id(&self) -> Option<&str> {
        match self {
            Self::Provider(provider_id) | Self::ProviderModel { provider_id, .. } => {
                Some(provider_id)
            }
            Self::Account(_) => None,
        }
    }

    pub fn model_id(&self) -> Option<&str> {
        match self {
            Self::ProviderModel { model_id, .. } => Some(model_id),
            _ => None,
        }
    }

    pub fn account_name(&self) -> Option<&str> {
        match self {
            Self::Account(account_name) => Some(account_name),
            _ => None,
        }
    }

    pub fn canonical_id(&self) -> String {
        match self {
            Self::Provider(provider_id) => format!("provider:{provider_id}"),
            Self::ProviderModel {
                provider_id,
                model_id,
            } => format!("provider_model:{provider_id}:{model_id}"),
            Self::Account(account_name) => format!("account:{account_name}"),
        }
    }
}

/// One durable capacity override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityPolicy {
    pub max_concurrent: i64,
    pub queue_depth: i64,
    pub wait_budget_ms: i64,
    pub enabled: bool,
    pub updated_by: Option<String>,
    pub updated_at: String,
}

/// A capacity policy row with its key, for the operator surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityPolicyRow {
    pub key: CapacityKey,
    pub max_concurrent: i64,
    pub queue_depth: i64,
    pub wait_budget_ms: i64,
    pub enabled: bool,
    pub updated_by: Option<String>,
    pub updated_at: String,
}

/// The complete durable policy, ordered deterministically.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoutingPolicyRows {
    pub revision: i64,
    pub exposure_mode: ExposureMode,
    /// Keyed by (provider_id, model_id).
    pub model_policy: BTreeMap<(String, String), ProviderModelPolicy>,
    /// Keyed by (model_id, provider_id). A `None` provider is the global scope.
    pub metadata: BTreeMap<(String, Option<String>), MetadataOverride>,
    /// Keyed by the canonical capacity identity.
    pub capacity: BTreeMap<CapacityKey, CapacityPolicy>,
}

/// Read the monotonic policy revision.
pub fn read_revision(connection: &sql::Connection<'_>) -> sql::Result<i64> {
    connection.query_row(
        "SELECT revision FROM routing_policy_state WHERE singleton = 1",
        sql::params![],
        |row| row.get(0),
    )
}

/// Load every policy row. The caller wraps this in one transaction so the
/// revision and the rows it describes cannot disagree.
pub fn load_rows(connection: &sql::Connection<'_>) -> sql::Result<RoutingPolicyRows> {
    let (revision, mode) = connection.query_row(
        "SELECT revision, exposure_mode FROM routing_policy_state WHERE singleton = 1",
        sql::params![],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
    )?;
    let exposure_mode = ExposureMode::parse(&mode).unwrap_or_default();
    let mut model_policy = BTreeMap::new();
    let mut statement =
        connection.prepare("SELECT provider_id, model_id, enabled FROM provider_model_policy")?;
    let rows = statement.query_map(sql::params![], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
        ))
    })?;
    for row in rows {
        let (provider_id, model_id, enabled) = row?;
        model_policy.insert((provider_id, model_id), ProviderModelPolicy { enabled });
    }
    let mut metadata = BTreeMap::new();
    let mut statement = connection.prepare(
        "SELECT model_id, provider_id, display_name, context_tokens, input_tokens, output_tokens \
         FROM model_metadata_override",
    )?;
    let rows = statement.query_map(sql::params![], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            MetadataOverride {
                display_name: row.get(2)?,
                context_tokens: row.get::<_, Option<i64>>(3)?.map(|value| value as u64),
                input_tokens: row.get::<_, Option<i64>>(4)?.map(|value| value as u64),
                output_tokens: row.get::<_, Option<i64>>(5)?.map(|value| value as u64),
            },
        ))
    })?;
    for row in rows {
        let (model_id, provider_id, override_row) = row?;
        metadata.insert((model_id, provider_id), override_row);
    }
    let mut capacity = BTreeMap::new();
    let mut statement = connection.prepare(
        "SELECT key_kind, provider_id, model_id, account_name, max_concurrent, \
                queue_depth, wait_budget_ms, enabled, updated_by, updated_at \
         FROM capacity_policy",
    )?;
    let rows = statement.query_map(sql::params![], |row| {
        let kind: String = row.get(0)?;
        let provider_id: Option<String> = row.get(1)?;
        let model_id: Option<String> = row.get(2)?;
        let account_name: Option<String> = row.get(3)?;
        let kind = CapacityKeyKind::parse(&kind).ok_or(sql::Error::InvalidQuery)?;
        let key = CapacityKey::from_parts(kind, provider_id, model_id, account_name)
            .ok_or(sql::Error::InvalidQuery)?;
        Ok((
            key,
            CapacityPolicy {
                max_concurrent: row.get(4)?,
                queue_depth: row.get(5)?,
                wait_budget_ms: row.get(6)?,
                enabled: row.get(7)?,
                updated_by: row.get(8)?,
                updated_at: row.get(9)?,
            },
        ))
    })?;
    for row in rows {
        let (key, policy) = row?;
        capacity.insert(key, policy);
    }
    Ok(RoutingPolicyRows {
        revision,
        exposure_mode,
        model_policy,
        metadata,
        capacity,
    })
}

/// Set the exposure mode and advance the revision in one statement.
pub fn write_mode(
    connection: &mut sql::Connection<'_>,
    mode: ExposureMode,
    actor_id: &str,
) -> sql::Result<()> {
    connection.execute(
        "UPDATE routing_policy_state \
         SET exposure_mode = ?1, revision = revision + 1, \
             updated_by = ?2, updated_at = datetime('now') \
         WHERE singleton = 1",
        params![mode.as_str(), actor_id],
    )?;
    Ok(())
}

/// Insert or replace one per-provider-model decision.
pub fn upsert_model_policy(
    connection: &mut sql::Connection<'_>,
    provider_id: &str,
    model_id: &str,
    enabled: bool,
    actor_id: &str,
) -> sql::Result<bool> {
    connection.execute(
        "INSERT INTO provider_model_policy(provider_id, model_id, enabled, updated_by) \
         VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(provider_id, model_id) DO UPDATE SET \
             enabled = excluded.enabled, \
             updated_by = excluded.updated_by, \
             updated_at = datetime('now')",
        params![provider_id, model_id, enabled, actor_id],
    )?;
    Ok(true)
}

/// Delete one decision. Returns whether a row existed.
pub fn delete_model_policy(
    connection: &mut sql::Connection<'_>,
    provider_id: &str,
    model_id: &str,
) -> sql::Result<bool> {
    let removed = connection.execute(
        "DELETE FROM provider_model_policy WHERE provider_id = ?1 AND model_id = ?2",
        params![provider_id, model_id],
    )?;
    Ok(removed == 1)
}

/// Insert or replace one metadata overlay scope.
pub fn upsert_metadata(
    connection: &mut sql::Connection<'_>,
    model_id: &str,
    provider_id: Option<&str>,
    overlay: &MetadataOverride,
    actor_id: &str,
) -> sql::Result<()> {
    let updated = connection.execute(
        "UPDATE model_metadata_override SET \
             display_name = ?3, context_tokens = ?4, input_tokens = ?5, \
             output_tokens = ?6, updated_by = ?7, updated_at = datetime('now') \
         WHERE model_id = ?1 AND provider_id IS NOT DISTINCT FROM ?2",
        params![
            model_id,
            provider_id,
            overlay.display_name,
            overlay.context_tokens.map(|value| value as i64),
            overlay.input_tokens.map(|value| value as i64),
            overlay.output_tokens.map(|value| value as i64),
            actor_id,
        ],
    )?;
    if updated == 1 {
        return Ok(());
    }
    connection.execute(
        "INSERT INTO model_metadata_override( \
             model_id, provider_id, display_name, context_tokens, input_tokens, \
             output_tokens, updated_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            model_id,
            provider_id,
            overlay.display_name,
            overlay.context_tokens.map(|value| value as i64),
            overlay.input_tokens.map(|value| value as i64),
            overlay.output_tokens.map(|value| value as i64),
            actor_id,
        ],
    )?;
    Ok(())
}

/// Delete one metadata scope. Returns whether a row existed.
pub fn delete_metadata(
    connection: &mut sql::Connection<'_>,
    model_id: &str,
    provider_id: Option<&str>,
) -> sql::Result<bool> {
    let removed = connection.execute(
        "DELETE FROM model_metadata_override WHERE model_id = ?1 AND provider_id IS NOT DISTINCT FROM ?2",
        params![model_id, provider_id],
    )?;
    Ok(removed == 1)
}

/// Insert or replace one capacity policy key.
pub fn upsert_capacity_policy(
    connection: &mut sql::Connection<'_>,
    key: &CapacityKey,
    max_concurrent: i64,
    queue_depth: i64,
    wait_budget_ms: i64,
    enabled: bool,
    actor_id: &str,
) -> sql::Result<()> {
    let provider_id = key.provider_id();
    let model_id = key.model_id();
    let account_name = key.account_name();
    let updated = connection.execute(
        "UPDATE capacity_policy SET \
             max_concurrent = ?5, queue_depth = ?6, wait_budget_ms = ?7, \
             enabled = ?8, updated_by = ?9, updated_at = datetime('now') \
         WHERE key_kind = ?1 \
           AND provider_id IS NOT DISTINCT FROM ?2 \
           AND model_id IS NOT DISTINCT FROM ?3 \
           AND account_name IS NOT DISTINCT FROM ?4",
        params![
            key.kind().as_str(),
            provider_id,
            model_id,
            account_name,
            max_concurrent,
            queue_depth,
            wait_budget_ms,
            enabled,
            actor_id,
        ],
    )?;
    if updated == 1 {
        return Ok(());
    }
    connection.execute(
        "INSERT INTO capacity_policy( \
             key_kind, provider_id, model_id, account_name, max_concurrent, \
             queue_depth, wait_budget_ms, enabled, updated_by) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            key.kind().as_str(),
            provider_id,
            model_id,
            account_name,
            max_concurrent,
            queue_depth,
            wait_budget_ms,
            enabled,
            actor_id,
        ],
    )?;
    Ok(())
}

/// Delete one capacity policy key. Returns whether a row existed.
pub fn delete_capacity_policy(
    connection: &mut sql::Connection<'_>,
    key: &CapacityKey,
) -> sql::Result<bool> {
    let removed = connection.execute(
        "DELETE FROM capacity_policy \
         WHERE key_kind = ?1 \
           AND provider_id IS NOT DISTINCT FROM ?2 \
           AND model_id IS NOT DISTINCT FROM ?3 \
           AND account_name IS NOT DISTINCT FROM ?4",
        params![
            key.kind().as_str(),
            key.provider_id(),
            key.model_id(),
            key.account_name(),
        ],
    )?;
    Ok(removed == 1)
}

/// Append one policy audit row. Callers run this in the mutation transaction.
pub fn insert_audit(
    connection: &sql::Connection<'_>,
    actor_id: &str,
    action: &str,
    target_kind: &str,
    target_id: &str,
    detail: Option<&str>,
) -> sql::Result<()> {
    connection.execute(
        "INSERT INTO routing_policy_audit(actor_id, action, target_kind, target_id, detail) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![actor_id, action, target_kind, target_id, detail],
    )?;
    Ok(())
}

/// Read the newest policy audit rows for the admin page.
pub fn recent_audit(
    connection: &sql::Connection<'_>,
    limit: i64,
) -> sql::Result<Vec<RoutingPolicyAuditRow>> {
    let mut statement = connection.prepare(
        "SELECT actor_id, action, target_kind, target_id, detail, created_at \
         FROM routing_policy_audit ORDER BY created_at DESC, id DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([limit.max(0)], |row| {
        Ok(RoutingPolicyAuditRow {
            actor_id: row.get(0)?,
            action: row.get(1)?,
            target_kind: row.get(2)?,
            target_id: row.get(3)?,
            detail: row.get(4)?,
            created_at: row.get(5)?,
        })
    })?;
    rows.collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingPolicyAuditRow {
    pub actor_id: String,
    pub action: String,
    pub target_kind: String,
    pub target_id: String,
    pub detail: Option<String>,
    pub created_at: String,
}

/// Validate a provider identifier against the schema bounds and emptiness.
pub fn validate_provider_id(value: &str) -> Result<&str, &'static str> {
    let value = value.trim();
    if value.is_empty() || value.len() > 128 {
        return Err("provider id must be between 1 and 128 bytes");
    }
    Ok(value)
}

/// Validate a model identifier against the schema bounds and emptiness.
pub fn validate_model_id(value: &str) -> Result<&str, &'static str> {
    let value = value.trim();
    if value.is_empty() || value.len() > 512 {
        return Err("model id must be between 1 and 512 bytes");
    }
    Ok(value)
}

/// Validate an account key.
pub fn validate_account_name(value: &str) -> Result<&str, &'static str> {
    let value = value.trim();
    if value.is_empty() || value.len() > 128 {
        return Err("account name must be between 1 and 128 bytes");
    }
    Ok(value)
}

/// Validate a display-name override.
pub fn validate_display_name(value: &str) -> Result<&str, &'static str> {
    let value = value.trim();
    if value.is_empty() || value.len() > 256 {
        return Err("display name must be between 1 and 256 bytes");
    }
    Ok(value)
}

/// Validate an optional token limit.
pub fn validate_limit(value: Option<u64>) -> Result<Option<u64>, &'static str> {
    match value {
        None => Ok(None),
        Some(0) => Err("token limits must be greater than zero"),
        Some(value) if value > 100_000_000 => Err("token limits are bounded to 100000000"),
        Some(value) => Ok(Some(value)),
    }
}
