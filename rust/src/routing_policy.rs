//! Process-owned operator routing policy and its immutable request snapshot.
//!
//! The durable rows live in `crate::db::routing_policy`; this module owns the
//! validation, the snapshot shape routing consumes, and the freshness rule.
//! One service instance is shared across generations. `snapshot()` reads the
//! revision, returns a cached `Arc` when it matches, and otherwise rebuilds
//! the snapshot in one transaction. Nothing here runs inside the selection
//! lock: a request resolves its snapshot during admission and carries it as an
//! immutable value.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use thiserror::Error;

use crate::db::{
    Database, DatabaseError,
    routing_policy::{self as repository, ExposureMode, MetadataOverride, RoutingPolicyRows},
};

pub use crate::db::routing_policy::{
    MetadataOverride as ModelMetadataOverride, RoutingPolicyAuditRow,
};

/// Bounded policy failures. The unavailable variant is the fail-closed signal:
/// a configured disable must never be silently ignored because the store could
/// not be read.
#[derive(Debug, Error)]
pub enum RoutingPolicyError {
    #[error("routing policy input is invalid: {0}")]
    InvalidInput(&'static str),
    #[error("routing policy is unavailable")]
    Unavailable(#[from] DatabaseError),
}

/// Immutable routing policy for one request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoutingPolicySnapshot {
    revision: i64,
    exposure_mode: ExposureMode,
    /// provider_id -> model_id -> enabled.
    model_policy: BTreeMap<String, BTreeMap<String, bool>>,
    /// provider_id -> model_id -> overlay.
    provider_metadata: BTreeMap<String, BTreeMap<String, MetadataOverride>>,
    /// model_id -> overlay for the global scope.
    global_metadata: BTreeMap<String, MetadataOverride>,
}

impl RoutingPolicySnapshot {
    /// Build the immutable snapshot from durable rows.
    pub fn from_rows(rows: RoutingPolicyRows) -> Self {
        let mut model_policy: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
        for ((provider_id, model_id), policy) in rows.model_policy {
            model_policy
                .entry(provider_id)
                .or_default()
                .insert(model_id, policy.enabled);
        }
        let mut provider_metadata: BTreeMap<String, BTreeMap<String, MetadataOverride>> =
            BTreeMap::new();
        let mut global_metadata: BTreeMap<String, MetadataOverride> = BTreeMap::new();
        for ((model_id, provider_id), overlay) in rows.metadata {
            match provider_id {
                Some(provider_id) => {
                    provider_metadata
                        .entry(provider_id)
                        .or_default()
                        .insert(model_id, overlay);
                }
                None => {
                    global_metadata.insert(model_id, overlay);
                }
            }
        }
        Self {
            revision: rows.revision,
            exposure_mode: rows.exposure_mode,
            model_policy,
            provider_metadata,
            global_metadata,
        }
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn exposure_mode(&self) -> ExposureMode {
        self.exposure_mode
    }

    /// Whether the provider may serve the model. Absence means inherit, which
    /// is why this defaults to `true` rather than failing closed.
    pub fn model_enabled(&self, provider_id: &str, model_id: &str) -> bool {
        self.model_policy
            .get(provider_id)
            .and_then(|models| models.get(model_id))
            .copied()
            .unwrap_or(true)
    }

    /// The effective metadata overlay: provider scope first, then global.
    pub fn metadata_override(
        &self,
        model_id: &str,
        provider_id: Option<&str>,
    ) -> Option<&MetadataOverride> {
        provider_id
            .and_then(|provider_id| self.provider_metadata.get(provider_id))
            .and_then(|models| models.get(model_id))
            .or_else(|| self.global_metadata.get(model_id))
    }

    /// Every durable policy row, for the admin surface.
    pub fn model_policy_rows(&self) -> Vec<(String, String, bool)> {
        let mut rows = Vec::new();
        for (provider_id, models) in &self.model_policy {
            for (model_id, enabled) in models {
                rows.push((provider_id.clone(), model_id.clone(), *enabled));
            }
        }
        rows
    }

    /// Every durable metadata overlay, for the admin surface.
    pub fn metadata_rows(&self) -> Vec<(String, Option<String>, MetadataOverride)> {
        let mut rows = Vec::new();
        for (model_id, overlay) in &self.global_metadata {
            rows.push((model_id.clone(), None, overlay.clone()));
        }
        for (provider_id, models) in &self.provider_metadata {
            for (model_id, overlay) in models {
                rows.push((model_id.clone(), Some(provider_id.clone()), overlay.clone()));
            }
        }
        rows.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        rows
    }
}

/// Process-owned handle over the durable policy.
#[derive(Clone)]
pub struct RoutingPolicyService {
    database: Database,
    cache: Arc<Mutex<Option<Arc<RoutingPolicySnapshot>>>>,
}

impl std::fmt::Debug for RoutingPolicyService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cached_revision = self
            .cache
            .lock()
            .ok()
            .and_then(|cache| cache.as_ref().map(|snapshot| snapshot.revision()));
        formatter
            .debug_struct("RoutingPolicyService")
            .field("cached_revision", &cached_revision)
            .finish()
    }
}

impl RoutingPolicyService {
    pub fn new(database: Database) -> Self {
        Self {
            database,
            cache: Arc::new(Mutex::new(None)),
        }
    }

    /// The cached snapshot, when it carries the revision the caller just
    /// probed.
    ///
    /// A poisoned cache answers None, so the caller falls back to the
    /// owner's own rebuild path instead of serving an unreadable snapshot.
    pub(crate) fn cached_snapshot(&self, revision: i64) -> Option<Arc<RoutingPolicySnapshot>> {
        let cache = self.cache.lock().ok()?;
        let snapshot = cache.as_ref()?;
        (snapshot.revision() == revision).then(|| Arc::clone(snapshot))
    }

    /// Return the current snapshot. One indexed revision read per call; the
    /// rebuild happens only when the revision moved.
    pub async fn snapshot(&self) -> Result<Arc<RoutingPolicySnapshot>, RoutingPolicyError> {
        let revision = self
            .database
            .call(|connection| repository::read_revision(connection))
            .await?;
        if let Ok(cache) = self.cache.lock()
            && let Some(snapshot) = cache.as_ref()
            && snapshot.revision() == revision
        {
            return Ok(Arc::clone(snapshot));
        }
        let rows = self
            .database
            .with_transaction(|connection| repository::load_rows(connection))
            .await?;
        let snapshot = Arc::new(RoutingPolicySnapshot::from_rows(rows));
        if let Ok(mut cache) = self.cache.lock() {
            *cache = Some(Arc::clone(&snapshot));
        }
        Ok(snapshot)
    }

    pub async fn set_exposure_mode(
        &self,
        mode: ExposureMode,
        actor_id: &str,
    ) -> Result<(), RoutingPolicyError> {
        let actor_id = validate_actor(actor_id)?.to_owned();
        self.database
            .with_transaction(move |connection| {
                repository::write_mode(connection, mode, &actor_id)?;
                repository::insert_audit(
                    connection,
                    &actor_id,
                    "set_exposure_mode",
                    "mode",
                    "singleton",
                    Some(mode.as_str()),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn set_model_policy(
        &self,
        provider_id: &str,
        model_id: &str,
        enabled: bool,
        actor_id: &str,
    ) -> Result<(), RoutingPolicyError> {
        let provider_id = validate_provider_id(provider_id)?.to_owned();
        let model_id = validate_model_id(model_id)?.to_owned();
        let actor_id = validate_actor(actor_id)?.to_owned();
        self.database
            .with_transaction(move |connection| {
                repository::upsert_model_policy(
                    connection,
                    &provider_id,
                    &model_id,
                    enabled,
                    &actor_id,
                )?;
                repository::insert_audit(
                    connection,
                    &actor_id,
                    if enabled {
                        "enable_provider_model"
                    } else {
                        "disable_provider_model"
                    },
                    "provider_model",
                    &model_id,
                    Some(&provider_id),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn remove_model_policy(
        &self,
        provider_id: &str,
        model_id: &str,
        actor_id: &str,
    ) -> Result<bool, RoutingPolicyError> {
        let provider_id = validate_provider_id(provider_id)?.to_owned();
        let model_id = validate_model_id(model_id)?.to_owned();
        let actor_id = validate_actor(actor_id)?.to_owned();
        let removed = self
            .database
            .with_transaction(move |connection| {
                let removed = repository::delete_model_policy(connection, &provider_id, &model_id)?;
                if removed {
                    repository::insert_audit(
                        connection,
                        &actor_id,
                        "revert_provider_model",
                        "provider_model",
                        &model_id,
                        Some(&provider_id),
                    )?;
                }
                Ok(removed)
            })
            .await?;
        Ok(removed)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn set_metadata(
        &self,
        model_id: &str,
        provider_id: Option<&str>,
        overlay: &MetadataOverride,
        actor_id: &str,
    ) -> Result<(), RoutingPolicyError> {
        let model_id = validate_model_id(model_id)?.to_owned();
        let provider_id = provider_id
            .map(validate_provider_id)
            .transpose()?
            .map(str::to_owned);
        let overlay = validate_metadata(overlay)?;
        let actor_id = validate_actor(actor_id)?.to_owned();
        self.database
            .with_transaction(move |connection| {
                repository::upsert_metadata(
                    connection,
                    &model_id,
                    provider_id.as_deref(),
                    &overlay,
                    &actor_id,
                )?;
                repository::insert_audit(
                    connection,
                    &actor_id,
                    "set_model_metadata",
                    "metadata",
                    &model_id,
                    provider_id.as_deref(),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn remove_metadata(
        &self,
        model_id: &str,
        provider_id: Option<&str>,
        actor_id: &str,
    ) -> Result<bool, RoutingPolicyError> {
        let model_id = validate_model_id(model_id)?.to_owned();
        let provider_id = provider_id
            .map(validate_provider_id)
            .transpose()?
            .map(str::to_owned);
        let actor_id = validate_actor(actor_id)?.to_owned();
        let removed = self
            .database
            .with_transaction(move |connection| {
                let removed =
                    repository::delete_metadata(connection, &model_id, provider_id.as_deref())?;
                if removed {
                    repository::insert_audit(
                        connection,
                        &actor_id,
                        "revert_model_metadata",
                        "metadata",
                        &model_id,
                        provider_id.as_deref(),
                    )?;
                }
                Ok(removed)
            })
            .await?;
        Ok(removed)
    }

    pub async fn recent_audit(
        &self,
        limit: i64,
    ) -> Result<Vec<RoutingPolicyAuditRow>, RoutingPolicyError> {
        let rows = self
            .database
            .call(move |connection| repository::recent_audit(connection, limit))
            .await?;
        Ok(rows)
    }
}

fn validate_actor(actor_id: &str) -> Result<&str, RoutingPolicyError> {
    let actor_id = actor_id.trim();
    if actor_id.is_empty() || actor_id.len() > 128 {
        return Err(RoutingPolicyError::InvalidInput(
            "actor id must be between 1 and 128 bytes",
        ));
    }
    Ok(actor_id)
}

fn validate_provider_id(value: &str) -> Result<&str, RoutingPolicyError> {
    repository::validate_provider_id(value).map_err(RoutingPolicyError::InvalidInput)
}

fn validate_model_id(value: &str) -> Result<&str, RoutingPolicyError> {
    repository::validate_model_id(value).map_err(RoutingPolicyError::InvalidInput)
}

fn validate_metadata(overlay: &MetadataOverride) -> Result<MetadataOverride, RoutingPolicyError> {
    let display_name = match overlay.display_name.as_deref() {
        Some(value) => Some(
            repository::validate_display_name(value)
                .map_err(RoutingPolicyError::InvalidInput)?
                .to_owned(),
        ),
        None => None,
    };
    Ok(MetadataOverride {
        display_name,
        context_tokens: repository::validate_limit(overlay.context_tokens)
            .map_err(RoutingPolicyError::InvalidInput)?,
        input_tokens: repository::validate_limit(overlay.input_tokens)
            .map_err(RoutingPolicyError::InvalidInput)?,
        output_tokens: repository::validate_limit(overlay.output_tokens)
            .map_err(RoutingPolicyError::InvalidInput)?,
    })
}
