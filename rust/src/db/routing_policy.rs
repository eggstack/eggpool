//! Durable operator routing policy rows.
//!
//! This module owns SQL only. Validation, snapshot immutability, and cache
//! freshness live in `crate::routing_policy`; the repository stays a thin set
//! of functions over one connection so a caller can compose a write and its
//! audit row in a single transaction.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tokio_rusqlite::rusqlite::{self, params};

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

/// The complete durable policy, ordered deterministically.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoutingPolicyRows {
    pub revision: i64,
    pub exposure_mode: ExposureMode,
    /// Keyed by (provider_id, model_id).
    pub model_policy: BTreeMap<(String, String), ProviderModelPolicy>,
    /// Keyed by (model_id, provider_id). A `None` provider is the global scope.
    pub metadata: BTreeMap<(String, Option<String>), MetadataOverride>,
}

/// Read the monotonic policy revision.
pub fn read_revision(connection: &rusqlite::Connection) -> rusqlite::Result<i64> {
    connection.query_row(
        "SELECT revision FROM routing_policy_state WHERE singleton = 1",
        [],
        |row| row.get(0),
    )
}

/// Load every policy row. The caller wraps this in one transaction so the
/// revision and the rows it describes cannot disagree.
pub fn load_rows(connection: &rusqlite::Connection) -> rusqlite::Result<RoutingPolicyRows> {
    let (revision, mode) = connection.query_row(
        "SELECT revision, exposure_mode FROM routing_policy_state WHERE singleton = 1",
        [],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
    )?;
    let exposure_mode = ExposureMode::parse(&mode).unwrap_or_default();
    let mut model_policy = BTreeMap::new();
    let mut statement =
        connection.prepare("SELECT provider_id, model_id, enabled FROM provider_model_policy")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (provider_id, model_id, enabled) = row?;
        model_policy.insert(
            (provider_id, model_id),
            ProviderModelPolicy {
                enabled: enabled != 0,
            },
        );
    }
    let mut metadata = BTreeMap::new();
    let mut statement = connection.prepare(
        "SELECT model_id, provider_id, display_name, context_tokens, input_tokens, output_tokens \
         FROM model_metadata_override",
    )?;
    let rows = statement.query_map([], |row| {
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
    Ok(RoutingPolicyRows {
        revision,
        exposure_mode,
        model_policy,
        metadata,
    })
}

/// Set the exposure mode and advance the revision in one statement.
pub fn write_mode(
    connection: &mut rusqlite::Connection,
    mode: ExposureMode,
    actor_id: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE routing_policy_state \
         SET exposure_mode = ?1, revision = revision + 1, \
             updated_by = ?2, updated_at = CURRENT_TIMESTAMP \
         WHERE singleton = 1",
        params![mode.as_str(), actor_id],
    )?;
    Ok(())
}

/// Insert or replace one per-provider-model decision.
pub fn upsert_model_policy(
    connection: &mut rusqlite::Connection,
    provider_id: &str,
    model_id: &str,
    enabled: bool,
    actor_id: &str,
) -> rusqlite::Result<bool> {
    connection.execute(
        "INSERT INTO provider_model_policy(provider_id, model_id, enabled, updated_by) \
         VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(provider_id, model_id) DO UPDATE SET \
             enabled = excluded.enabled, \
             updated_by = excluded.updated_by, \
             updated_at = CURRENT_TIMESTAMP",
        params![provider_id, model_id, i64::from(enabled), actor_id],
    )?;
    Ok(true)
}

/// Delete one decision. Returns whether a row existed.
pub fn delete_model_policy(
    connection: &mut rusqlite::Connection,
    provider_id: &str,
    model_id: &str,
) -> rusqlite::Result<bool> {
    let removed = connection.execute(
        "DELETE FROM provider_model_policy WHERE provider_id = ?1 AND model_id = ?2",
        params![provider_id, model_id],
    )?;
    Ok(removed == 1)
}

/// Insert or replace one metadata overlay scope.
pub fn upsert_metadata(
    connection: &mut rusqlite::Connection,
    model_id: &str,
    provider_id: Option<&str>,
    overlay: &MetadataOverride,
    actor_id: &str,
) -> rusqlite::Result<()> {
    let updated = connection.execute(
        "UPDATE model_metadata_override SET \
             display_name = ?3, context_tokens = ?4, input_tokens = ?5, \
             output_tokens = ?6, updated_by = ?7, updated_at = CURRENT_TIMESTAMP \
         WHERE model_id = ?1 AND provider_id IS ?2",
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
    connection: &mut rusqlite::Connection,
    model_id: &str,
    provider_id: Option<&str>,
) -> rusqlite::Result<bool> {
    let removed = connection.execute(
        "DELETE FROM model_metadata_override WHERE model_id = ?1 AND provider_id IS ?2",
        params![model_id, provider_id],
    )?;
    Ok(removed == 1)
}

/// Append one policy audit row. Callers run this in the mutation transaction.
pub fn insert_audit(
    connection: &rusqlite::Connection,
    actor_id: &str,
    action: &str,
    target_kind: &str,
    target_id: &str,
    detail: Option<&str>,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO routing_policy_audit(actor_id, action, target_kind, target_id, detail) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![actor_id, action, target_kind, target_id, detail],
    )?;
    Ok(())
}

/// Read the newest policy audit rows for the admin page.
pub fn recent_audit(
    connection: &rusqlite::Connection,
    limit: i64,
) -> rusqlite::Result<Vec<RoutingPolicyAuditRow>> {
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
