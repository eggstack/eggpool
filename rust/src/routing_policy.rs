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
    CapacityKey, CapacityKeyKind, CapacityPolicy, CapacityPolicyRow,
    MetadataOverride as ModelMetadataOverride, RoutingPolicyAuditRow,
};

/// Effective cap for one candidate key, resolved from the request snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityPermitPolicy {
    pub key: CapacityKey,
    pub max_concurrent: usize,
    pub queue_depth: usize,
    pub wait_budget_ms: u64,
}

/// Operator input for one capacity override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityPolicyInput {
    pub key_kind: CapacityKeyKind,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub account_name: Option<String>,
    pub max_concurrent: i64,
    pub queue_depth: i64,
    pub wait_budget_ms: i64,
    pub enabled: bool,
}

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
    /// Canonical key -> stored capacity override.
    capacity: BTreeMap<CapacityKey, CapacityPolicy>,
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
            capacity: rows.capacity,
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

    /// Every durable capacity override, keyed deterministically.
    pub fn capacity_rows(&self) -> Vec<CapacityPolicyRow> {
        self.capacity
            .iter()
            .map(|(key, policy)| CapacityPolicyRow {
                key: key.clone(),
                max_concurrent: policy.max_concurrent,
                queue_depth: policy.queue_depth,
                wait_budget_ms: policy.wait_budget_ms,
                enabled: policy.enabled,
                updated_by: policy.updated_by.clone(),
                updated_at: policy.updated_at.clone(),
            })
            .collect()
    }

    /// Resolve every applicable cap for one candidate. The account key is
    /// always considered, the provider key and provider-model key join when
    /// configured, and every returned cap intersects. A more specific key
    /// never widens a broader one; the unique key prevents a same-kind
    /// conflict. Disabled and zero-limit rows contribute no permit.
    pub fn capacity_permits(
        &self,
        provider_id: &str,
        model_id: &str,
        account_name: &str,
    ) -> Vec<CapacityPermitPolicy> {
        let keys = [
            CapacityKey::Provider(provider_id.to_owned()),
            CapacityKey::ProviderModel {
                provider_id: provider_id.to_owned(),
                model_id: model_id.to_owned(),
            },
            CapacityKey::Account(account_name.to_owned()),
        ];
        let mut permits = Vec::new();
        for key in keys {
            let Some(policy) = self.capacity.get(&key) else {
                continue;
            };
            if !policy.enabled || policy.max_concurrent <= 0 {
                continue;
            }
            permits.push(CapacityPermitPolicy {
                key,
                max_concurrent: usize::try_from(policy.max_concurrent).unwrap_or(usize::MAX),
                queue_depth: usize::try_from(policy.queue_depth).unwrap_or(0),
                wait_budget_ms: u64::try_from(policy.wait_budget_ms).unwrap_or(0),
            });
        }
        permits.sort_by(|left, right| left.key.cmp(&right.key));
        permits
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
        let revision = crate::db::domains::routing_policy::read_revision(&self.database).await?;
        if let Ok(cache) = self.cache.lock()
            && let Some(snapshot) = cache.as_ref()
            && snapshot.revision() == revision
        {
            return Ok(Arc::clone(snapshot));
        }
        let rows = crate::db::domains::routing_policy::load_rows(&self.database).await?;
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
        crate::db::domains::routing_policy::set_exposure_mode(&self.database, mode, actor_id)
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
        crate::db::domains::routing_policy::set_model_policy(
            &self.database,
            provider_id,
            model_id,
            enabled,
            actor_id,
        )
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
        let removed = crate::db::domains::routing_policy::remove_model_policy(
            &self.database,
            provider_id,
            model_id,
            actor_id,
        )
        .await?;
        Ok(removed)
    }

    pub async fn set_capacity_policy(
        &self,
        input: &CapacityPolicyInput,
        actor_id: &str,
    ) -> Result<(), RoutingPolicyError> {
        let actor_id = validate_actor(actor_id)?.to_owned();
        let key = validate_capacity_key(
            input.key_kind,
            input.provider_id.as_deref(),
            input.model_id.as_deref(),
            input.account_name.as_deref(),
        )?;
        validate_capacity_limits(
            input.max_concurrent,
            input.queue_depth,
            input.wait_budget_ms,
        )?;
        crate::db::domains::routing_policy::set_capacity_policy(
            &self.database,
            key,
            input.max_concurrent,
            input.queue_depth,
            input.wait_budget_ms,
            input.enabled,
            actor_id,
        )
        .await?;
        Ok(())
    }

    pub async fn remove_capacity_policy(
        &self,
        key_kind: CapacityKeyKind,
        provider_id: Option<&str>,
        model_id: Option<&str>,
        account_name: Option<&str>,
        actor_id: &str,
    ) -> Result<bool, RoutingPolicyError> {
        let actor_id = validate_actor(actor_id)?.to_owned();
        let key = validate_capacity_key(key_kind, provider_id, model_id, account_name)?;
        let removed = crate::db::domains::routing_policy::remove_capacity_policy(
            &self.database,
            key,
            actor_id,
        )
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
        crate::db::domains::routing_policy::set_metadata(
            &self.database,
            model_id,
            provider_id,
            overlay,
            actor_id,
        )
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
        let removed = crate::db::domains::routing_policy::remove_metadata(
            &self.database,
            model_id,
            provider_id,
            actor_id,
        )
        .await?;
        Ok(removed)
    }

    pub async fn recent_audit(
        &self,
        limit: i64,
    ) -> Result<Vec<RoutingPolicyAuditRow>, RoutingPolicyError> {
        let rows = crate::db::domains::routing_policy::recent_audit(&self.database, limit).await?;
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

fn trimmed_option(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn validate_capacity_key(
    kind: CapacityKeyKind,
    provider_id: Option<&str>,
    model_id: Option<&str>,
    account_name: Option<&str>,
) -> Result<CapacityKey, RoutingPolicyError> {
    let provider_id = trimmed_option(provider_id);
    let model_id = trimmed_option(model_id);
    let account_name = trimmed_option(account_name);
    let key = match kind {
        CapacityKeyKind::Provider => {
            if model_id.is_some() || account_name.is_some() {
                return Err(RoutingPolicyError::InvalidInput(
                    "provider capacity accepts only a provider id",
                ));
            }
            let provider_id = provider_id.ok_or(RoutingPolicyError::InvalidInput(
                "provider capacity requires a provider id",
            ))?;
            CapacityKey::Provider(validate_provider_id(provider_id)?.to_owned())
        }
        CapacityKeyKind::ProviderModel => {
            if account_name.is_some() {
                return Err(RoutingPolicyError::InvalidInput(
                    "provider-model capacity does not accept an account name",
                ));
            }
            let provider_id = provider_id.ok_or(RoutingPolicyError::InvalidInput(
                "provider-model capacity requires a provider id",
            ))?;
            let model_id = model_id.ok_or(RoutingPolicyError::InvalidInput(
                "provider-model capacity requires a model id",
            ))?;
            CapacityKey::ProviderModel {
                provider_id: validate_provider_id(provider_id)?.to_owned(),
                model_id: validate_model_id(model_id)?.to_owned(),
            }
        }
        CapacityKeyKind::Account => {
            if provider_id.is_some() || model_id.is_some() {
                return Err(RoutingPolicyError::InvalidInput(
                    "account capacity accepts only an account name",
                ));
            }
            let account_name = account_name.ok_or(RoutingPolicyError::InvalidInput(
                "account capacity requires an account name",
            ))?;
            CapacityKey::Account(
                repository::validate_account_name(account_name)
                    .map_err(RoutingPolicyError::InvalidInput)?
                    .to_owned(),
            )
        }
    };
    if key.canonical_id().len() > 512 {
        return Err(RoutingPolicyError::InvalidInput(
            "capacity key must be between 1 and 512 bytes",
        ));
    }
    Ok(key)
}

fn validate_capacity_limits(
    max_concurrent: i64,
    queue_depth: i64,
    wait_budget_ms: i64,
) -> Result<(), RoutingPolicyError> {
    if !(0..=100_000).contains(&max_concurrent) {
        return Err(RoutingPolicyError::InvalidInput(
            "max concurrency must be between 0 and 100000",
        ));
    }
    if !(0..=1_024).contains(&queue_depth) {
        return Err(RoutingPolicyError::InvalidInput(
            "queue depth must be between 0 and 1024",
        ));
    }
    if !(0..=60_000).contains(&wait_budget_ms) {
        return Err(RoutingPolicyError::InvalidInput(
            "wait budget must be between 0 and 60000 milliseconds",
        ));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(
        max_concurrent: i64,
        queue_depth: i64,
        wait_budget_ms: i64,
        enabled: bool,
    ) -> CapacityPolicy {
        CapacityPolicy {
            max_concurrent,
            queue_depth,
            wait_budget_ms,
            enabled,
            updated_by: Some("admin-1".into()),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn capacity_permits_resolve_each_kind_in_canonical_order() {
        let mut rows = RoutingPolicyRows {
            revision: 4,
            exposure_mode: ExposureMode::Consolidated,
            ..RoutingPolicyRows::default()
        };
        rows.capacity.insert(
            CapacityKey::Account("account-a".into()),
            policy(4, 2, 50, true),
        );
        rows.capacity.insert(
            CapacityKey::ProviderModel {
                provider_id: "provider-a".into(),
                model_id: "model-a".into(),
            },
            policy(3, 1, 40, true),
        );
        rows.capacity.insert(
            CapacityKey::Provider("provider-a".into()),
            policy(2, 1, 30, true),
        );
        let snapshot = RoutingPolicySnapshot::from_rows(rows);
        let permits = snapshot.capacity_permits("provider-a", "model-a", "account-a");
        assert_eq!(
            permits
                .iter()
                .map(|permit| permit.key.clone())
                .collect::<Vec<_>>(),
            vec![
                CapacityKey::Provider("provider-a".into()),
                CapacityKey::ProviderModel {
                    provider_id: "provider-a".into(),
                    model_id: "model-a".into(),
                },
                CapacityKey::Account("account-a".into()),
            ],
            "effective permits follow the canonical acquisition order"
        );
        assert_eq!(
            permits
                .iter()
                .map(|permit| permit.max_concurrent)
                .collect::<Vec<_>>(),
            vec![2, 3, 4],
            "each key kind keeps its configured ceiling and intersection is the minimum"
        );
        assert_eq!(
            permits
                .iter()
                .map(|permit| (permit.queue_depth, permit.wait_budget_ms))
                .collect::<Vec<_>>(),
            vec![(1, 30), (1, 40), (2, 50)]
        );
        assert!(
            snapshot
                .capacity_permits("provider-b", "model-a", "account-b")
                .is_empty(),
            "an unrelated candidate matches no stored key"
        );
        let listed = snapshot.capacity_rows();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].key, CapacityKey::Provider("provider-a".into()));
        assert_eq!(
            listed[2].key,
            CapacityKey::Account("account-a".into()),
            "stored rows list deterministically"
        );
    }

    #[test]
    fn disabled_zero_and_absent_capacity_rows_contribute_no_permit() {
        let mut rows = RoutingPolicyRows::default();
        rows.capacity.insert(
            CapacityKey::Provider("provider-a".into()),
            policy(0, 4, 100, true),
        );
        rows.capacity.insert(
            CapacityKey::ProviderModel {
                provider_id: "provider-a".into(),
                model_id: "model-a".into(),
            },
            policy(5, 4, 100, false),
        );
        rows.capacity.insert(
            CapacityKey::Account("account-a".into()),
            policy(2, 3, 25, true),
        );
        let snapshot = RoutingPolicySnapshot::from_rows(rows);
        let permits = snapshot.capacity_permits("provider-a", "model-a", "account-a");
        assert_eq!(
            permits.len(),
            1,
            "zero maximum and disabled rows are not permits"
        );
        assert_eq!(permits[0].key, CapacityKey::Account("account-a".into()));
        assert_eq!(permits[0].max_concurrent, 2);
        assert_eq!(permits[0].queue_depth, 3);
        assert_eq!(permits[0].wait_budget_ms, 25);
    }
}
