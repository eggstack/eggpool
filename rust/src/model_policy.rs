//! Versioned, user-specific model authorization.
//!
//! Policy snapshots are immutable for one admitted request. SQLite revision
//! triggers invalidate the bounded process cache on the next request.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use thiserror::Error;

use crate::db::Database;

// Non-serving policy services retain a small default; each serving generation
// sizes its request snapshot cache from admission_fairness.max_tracked_principals.
const POLICY_CACHE_CAPACITY: usize = 256;

struct PolicyCacheEntry {
    snapshot: Arc<ModelPolicySnapshot>,
    last_access: u64,
}

struct PolicySnapshotCache {
    entries: HashMap<String, PolicyCacheEntry>,
    capacity: usize,
    access_sequence: u64,
}

impl PolicySnapshotCache {
    fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            capacity: capacity.max(1),
            access_sequence: 0,
        }
    }

    fn cached_snapshot(
        &mut self,
        user_id: &str,
        revision: i64,
    ) -> Option<Arc<ModelPolicySnapshot>> {
        let entry = self.entries.get(user_id)?;
        if entry.snapshot.revision != revision {
            return None;
        }
        let snapshot = Arc::clone(&entry.snapshot);
        let last_access = self.next_access_sequence();
        if let Some(entry) = self.entries.get_mut(user_id) {
            entry.last_access = last_access;
        }
        Some(snapshot)
    }

    fn insert(&mut self, user_id: String, snapshot: Arc<ModelPolicySnapshot>) {
        if !self.entries.contains_key(&user_id) && self.entries.len() >= self.capacity {
            self.evict_lru();
        }
        let last_access = self.next_access_sequence();
        self.entries.insert(
            user_id,
            PolicyCacheEntry {
                snapshot,
                last_access,
            },
        );
    }

    fn next_access_sequence(&mut self) -> u64 {
        if self.access_sequence == u64::MAX {
            self.rebase_access_sequence();
        }
        self.access_sequence += 1;
        self.access_sequence
    }

    fn rebase_access_sequence(&mut self) {
        let mut ordered = self
            .entries
            .iter()
            .map(|(user_id, entry)| (user_id.clone(), entry.last_access))
            .collect::<Vec<_>>();
        ordered.sort_unstable_by(|(left_id, left_access), (right_id, right_access)| {
            left_access
                .cmp(right_access)
                .then_with(|| left_id.cmp(right_id))
        });
        for (index, (user_id, _)) in ordered.into_iter().enumerate() {
            if let Some(entry) = self.entries.get_mut(&user_id) {
                entry.last_access = u64::try_from(index.saturating_add(1)).unwrap_or(u64::MAX);
            }
        }
        self.access_sequence = u64::try_from(self.entries.len()).unwrap_or(u64::MAX);
    }

    fn evict_lru(&mut self) {
        let eviction = self
            .entries
            .iter()
            .min_by(|(left_id, left), (right_id, right)| {
                left.last_access
                    .cmp(&right.last_access)
                    .then_with(|| left_id.cmp(right_id))
            })
            .map(|(user_id, _)| user_id.clone());
        if let Some(user_id) = eviction {
            self.entries.remove(&user_id);
        }
    }
}

/// Fixed upper bounds for a profile rate ceiling. A stored zero is invalid:
/// an empty admin field maps to `None` (inherit), never to zero.
pub const MAX_PROFILE_CONCURRENT: u32 = 1_000;
pub const MAX_PROFILE_REQUESTS_PER_MINUTE: u32 = 100_000;
pub const MAX_PROFILE_TOKENS_PER_SECOND: u32 = 10_000_000;

/// The three optional ceilings one authorization profile carries.
///
/// `None` means inherit: the ceiling does not narrow the existing rule or
/// instance limit. A present value is an upper bound, never a floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProfileRateTier {
    pub max_concurrent: Option<u32>,
    pub max_requests_per_minute: Option<u32>,
    pub max_tokens_per_second: Option<u32>,
}

impl ProfileRateTier {
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.max_concurrent.is_none()
            && self.max_requests_per_minute.is_none()
            && self.max_tokens_per_second.is_none()
    }
}

/// Code-owned default ceilings for a member on an operator-public instance.
pub const OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER: ProfileRateTier = ProfileRateTier {
    max_concurrent: Some(2),
    max_requests_per_minute: Some(30),
    max_tokens_per_second: Some(20_000),
};

/// Resolve the one source-specific tier used by an attributed request.
/// Explicit or partial tiers are preserved exactly; the default only fills a
/// wholly empty tier for a non-administrator on an operator-public profile.
#[must_use]
pub fn resolve_operator_public_member_rate_tier(
    deployment_profile: crate::deployment::DeploymentProfile,
    role: &str,
    configured: ProfileRateTier,
) -> ProfileRateTier {
    if deployment_profile.is_operator_public() && role != "admin" && configured.is_empty() {
        OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER
    } else {
        configured
    }
}

/// Funding source used to select a request's rate ceilings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateFundingSource {
    /// Plan allowance, including a split funded by both sources.
    Plan,
    /// Prepaid balance or a free request that draws from neither source.
    Prepaid,
}

/// Select the complete ceiling set associated with a funding source.
#[must_use]
pub fn resolve_rate_tier(
    plan: ProfileRateTier,
    prepaid: ProfileRateTier,
    source: RateFundingSource,
) -> ProfileRateTier {
    match source {
        RateFundingSource::Plan => plan,
        RateFundingSource::Prepaid => prepaid,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    Allow,
    Deny,
}

impl Effect {
    fn parse(value: &str) -> Self {
        if value == "allow" {
            Self::Allow
        } else {
            Self::Deny
        }
    }
}

#[derive(Debug, Error)]
pub enum ModelPolicyError {
    #[error("user policy is unavailable")]
    UserUnavailable,
    #[error("model policy input is invalid")]
    InvalidPolicyInput,
    #[error("preferred model is not allowed by its profile")]
    PreferredModelDenied,
    #[error("member default profile was not found")]
    DefaultProfileNotFound,
    #[error(transparent)]
    Database(#[from] crate::db::DatabaseError),
}

#[derive(Debug, Clone)]
pub struct ModelPolicySnapshot {
    revision: i64,
    role: String,
    default_effect: Option<Effect>,
    preferred_model_id: Option<String>,
    profile_rules: BTreeMap<String, Effect>,
    user_overrides: BTreeMap<String, Effect>,
    rate_tier: ProfileRateTier,
    prepaid_rate_tier: ProfileRateTier,
    instance_denials: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyProfileSummary {
    pub id: String,
    pub name: String,
    pub default_effect: String,
    pub preferred_model_id: Option<String>,
    pub rate_tier: ProfileRateTier,
    pub version: i64,
    pub assigned_users: i64,
    pub model_rules: i64,
    pub is_default_member_profile: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyProfileRuleSummary {
    pub profile_id: String,
    pub model_id: String,
    pub effect: String,
}

impl ModelPolicySnapshot {
    /// Monotonic persisted revision used by discovery ETags and diagnostics.
    pub fn revision(&self) -> i64 {
        self.revision
    }

    /// Whether a member has an assigned profile policy. Administrators may
    /// intentionally be unprofiled and retain the administrator default.
    pub fn has_profile(&self) -> bool {
        self.default_effect.is_some()
    }

    pub fn preferred_model_id(&self) -> Option<&str> {
        self.preferred_model_id.as_deref()
    }

    /// The effective rate ceilings of the profile in force. A member with no
    /// assignment resolves the default member profile; an unset ceiling does
    /// not narrow anything.
    pub fn rate_tier(&self) -> ProfileRateTier {
        self.rate_tier
    }

    /// The member-own or operator-designated prepaid rate ceilings.
    pub fn prepaid_rate_tier(&self) -> ProfileRateTier {
        self.prepaid_rate_tier
    }

    /// Clone this immutable policy with the deployment-specific default
    /// resolved for both funding-source tiers. Admission and publication then
    /// select from the same effective snapshot.
    pub(crate) fn with_operator_public_member_rate_defaults(
        &self,
        deployment_profile: crate::deployment::DeploymentProfile,
    ) -> Self {
        let mut resolved = self.clone();
        resolved.rate_tier = resolve_operator_public_member_rate_tier(
            deployment_profile,
            &self.role,
            self.rate_tier,
        );
        resolved.prepaid_rate_tier = resolve_operator_public_member_rate_tier(
            deployment_profile,
            &self.role,
            self.prepaid_rate_tier,
        );
        resolved
    }

    /// Select the complete rate tier for a request's funding source.
    pub fn rate_tier_for(&self, source: RateFundingSource) -> ProfileRateTier {
        resolve_rate_tier(self.rate_tier, self.prepaid_rate_tier, source)
    }

    /// Resolve exact provider-qualified rules before the canonical model rule.
    /// A global instance denial is always checked first.
    pub fn allows(&self, model_id: &str, provider_id: Option<&str>) -> bool {
        let qualified = provider_id.map(|provider| format!("{model_id}/{provider}"));
        if self.instance_denials.contains(model_id)
            || qualified
                .as_ref()
                .is_some_and(|model| self.instance_denials.contains(model))
        {
            return false;
        }
        if let Some(effect) = exact_effect(&self.user_overrides, model_id, qualified.as_deref()) {
            return *effect == Effect::Allow;
        }
        if let Some(effect) = exact_effect(&self.profile_rules, model_id, qualified.as_deref()) {
            return *effect == Effect::Allow;
        }
        self.default_effect.unwrap_or(if self.role == "admin" {
            Effect::Allow
        } else {
            Effect::Deny
        }) == Effect::Allow
    }

    pub fn filter_models(&self, model_ids: impl IntoIterator<Item = String>) -> Vec<String> {
        model_ids
            .into_iter()
            .filter(|model_id| self.allows_catalog_id(model_id))
            .collect()
    }

    /// Catalog and integration identifiers append the provider as a suffix.
    pub fn allows_catalog_id(&self, public_id: &str) -> bool {
        match public_id.rsplit_once('/') {
            Some((model_id, provider_id)) => self.allows(model_id, Some(provider_id)),
            None => self.allows(public_id, None),
        }
    }
}

fn exact_effect<'a>(
    rules: &'a BTreeMap<String, Effect>,
    model_id: &str,
    qualified: Option<&str>,
) -> Option<&'a Effect> {
    qualified
        .and_then(|model| rules.get(model))
        .or_else(|| rules.get(model_id))
}

#[derive(Clone)]
pub struct ModelPolicyService {
    database: Database,
    cache: Arc<Mutex<PolicySnapshotCache>>,
    mutation_fence: Option<AdminSessionFence>,
}

type AdminSessionFence = crate::web_session::SessionFence;

fn validate_mutation_actor(
    connection: &mut tokio_rusqlite::rusqlite::Connection,
    actor_id: &str,
    fence: Option<&AdminSessionFence>,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    let Some(fence) = fence else {
        return Ok(());
    };
    if !fence.validates_actor(connection, actor_id, true)? {
        return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
    }
    Ok(())
}

/// A designation naming a missing profile is a typed refusal. The body error
/// arrives as `Sqlite` from the transaction runner, and as `Transaction` only
/// when a rollback also failed; both mean the same missing row.
fn designation_error(error: crate::db::DatabaseError) -> ModelPolicyError {
    let missing_profile = match &error {
        crate::db::DatabaseError::Sqlite { source, .. }
        | crate::db::DatabaseError::Transaction { source } => matches!(
            source.as_ref(),
            tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows
        ),
        _ => false,
    };
    if missing_profile {
        ModelPolicyError::DefaultProfileNotFound
    } else {
        ModelPolicyError::Database(error)
    }
}

impl std::fmt::Debug for ModelPolicyService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModelPolicyService")
            .field(
                "cached_users",
                &self
                    .cache
                    .lock()
                    .map(|cache| cache.entries.len())
                    .unwrap_or(0),
            )
            .finish()
    }
}

/// The policy revision the request path probes before it serves a cached
/// snapshot.
///
/// The probe stays a per-request read: an operator command can commit a
/// revision while the instance is serving, so a cached snapshot is never
/// served without a fresh revision.
pub(crate) fn read_revision(
    connection: &tokio_rusqlite::rusqlite::Connection,
) -> Result<i64, tokio_rusqlite::rusqlite::Error> {
    connection.query_row(
        "SELECT revision FROM policy_state WHERE singleton = 1",
        [],
        |row| row.get::<_, i64>(0),
    )
}

impl ModelPolicyService {
    pub fn new(database: Database) -> Self {
        Self::with_cache_capacity(database, POLICY_CACHE_CAPACITY)
    }

    /// Construct the service owned by one immutable serving generation.
    /// Rebuilt generations receive the new configured bound on live reload.
    pub(crate) fn for_generation(database: Database, config: &crate::config::Config) -> Self {
        Self::with_cache_capacity(database, config.admission_fairness.max_tracked_principals)
    }

    pub(crate) fn with_cache_capacity(database: Database, capacity: usize) -> Self {
        Self {
            database,
            cache: Arc::new(Mutex::new(PolicySnapshotCache::new(capacity))),
            mutation_fence: None,
        }
    }

    #[cfg(test)]
    fn cache_capacity(&self) -> Option<usize> {
        self.cache.lock().ok().map(|cache| cache.capacity)
    }

    /// The store this service reads.
    pub(crate) fn database(&self) -> &Database {
        &self.database
    }

    /// The cached snapshot for one principal, when it carries the revision
    /// the caller just probed.
    ///
    /// A poisoned cache answers None, so the caller falls back to the
    /// owner's own rebuild path instead of serving an unreadable snapshot.
    pub(crate) fn cached_snapshot(
        &self,
        user_id: &str,
        revision: i64,
    ) -> Option<Arc<ModelPolicySnapshot>> {
        self.cache.lock().ok()?.cached_snapshot(user_id, revision)
    }

    /// Fence browser-admin mutations against session revocation or user
    /// changes that occur after middleware admits the request.
    pub fn with_browser_admin_session(mut self, principal: &crate::web_session::Principal) -> Self {
        self.mutation_fence = Some(AdminSessionFence::from_principal(principal));
        self
    }

    pub async fn create_profile(
        &self,
        id: &str,
        name: &str,
        default_effect: &str,
        rate_tier: ProfileRateTier,
        actor_id: &str,
    ) -> Result<(), ModelPolicyError> {
        let id = id.trim();
        let name = name.trim().to_owned();
        if id.is_empty() || id.len() > 64 || name.is_empty() || name.len() > 64 {
            return Err(ModelPolicyError::InvalidPolicyInput);
        }
        let id = id.to_owned();
        let default_effect = validate_effect(default_effect)?;
        let rate_tier = validate_rate_tier(rate_tier)?;
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                connection.execute(
                    "INSERT INTO policy_profiles(id, name, default_effect, max_concurrent, \
                     max_requests_per_minute, max_tokens_per_second, created_by, updated_by) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                    (
                        &id,
                        &name,
                        default_effect,
                        rate_tier.max_concurrent.map(i64::from),
                        rate_tier.max_requests_per_minute.map(i64::from),
                        rate_tier.max_tokens_per_second.map(i64::from),
                        &actor_id,
                    ),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'create_profile', 'profile', ?2)",
                    (&actor_id, &id),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn list_profiles(&self) -> Result<Vec<PolicyProfileSummary>, ModelPolicyError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT p.id, p.name, p.default_effect, p.preferred_model_id, p.version, \
                            p.max_concurrent, p.max_requests_per_minute, p.max_tokens_per_second, \
                            (SELECT COUNT(*) FROM user_profile_assignments a WHERE a.profile_id = p.id), \
                            (SELECT COUNT(*) FROM profile_model_rules r WHERE r.profile_id = p.id), \
                            COALESCE(p.id = (SELECT default_member_profile_id FROM policy_state WHERE singleton = 1), 0) \
                     FROM policy_profiles p ORDER BY p.name COLLATE NOCASE, p.id LIMIT 200",
                )?;
                statement
                    .query_map([], |row| {
                        Ok(PolicyProfileSummary {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            default_effect: row.get(2)?,
                            preferred_model_id: row.get(3)?,
                            version: row.get(4)?,
                            rate_tier: tier_from_parts(row.get(5)?, row.get(6)?, row.get(7)?),
                            assigned_users: row.get(8)?,
                            model_rules: row.get(9)?,
                            is_default_member_profile: row.get(10)?,
                        })
                    })?
                    .collect()
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn list_profile_assignments(
        &self,
    ) -> Result<Vec<(String, String)>, ModelPolicyError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT user_id, profile_id FROM user_profile_assignments ORDER BY user_id",
                )?;
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn list_user_overrides(
        &self,
    ) -> Result<Vec<(String, String, String)>, ModelPolicyError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT user_id, model_id, effect FROM user_policy_overrides \
                     ORDER BY user_id, model_id",
                )?;
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect()
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn list_profile_rules(
        &self,
    ) -> Result<Vec<PolicyProfileRuleSummary>, ModelPolicyError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT profile_id, model_id, effect FROM profile_model_rules \
                     ORDER BY profile_id, model_id LIMIT 2000",
                )?;
                statement
                    .query_map([], |row| {
                        Ok(PolicyProfileRuleSummary {
                            profile_id: row.get(0)?,
                            model_id: row.get(1)?,
                            effect: row.get(2)?,
                        })
                    })?
                    .collect()
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn default_member_profile(&self) -> Result<Option<String>, ModelPolicyError> {
        self.database
            .call(|connection| {
                connection.query_row(
                    "SELECT default_member_profile_id FROM policy_state WHERE singleton = 1",
                    [],
                    |row| row.get(0),
                )
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn prepaid_profile(&self) -> Result<Option<String>, ModelPolicyError> {
        self.database
            .call(|connection| {
                connection.query_row(
                    "SELECT prepaid_profile_id FROM policy_state WHERE singleton = 1",
                    [],
                    |row| row.get::<_, Option<String>>(0),
                )
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn set_prepaid_profile(
        &self,
        profile_id: Option<&str>,
        actor_id: &str,
    ) -> Result<bool, ModelPolicyError> {
        let profile_id = profile_id
            .map(|id| {
                let id = id.trim();
                if id.is_empty() || id.len() > 64 {
                    Err(ModelPolicyError::InvalidPolicyInput)
                } else {
                    Ok(id.to_owned())
                }
            })
            .transpose()?;
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                if let Some(profile_id) = profile_id.as_deref() {
                    let exists = connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM policy_profiles WHERE id = ?1)",
                        [profile_id],
                        |row| row.get::<_, bool>(0),
                    )?;
                    if !exists {
                        return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
                    }
                }
                let current: Option<String> = connection.query_row(
                    "SELECT prepaid_profile_id FROM policy_state WHERE singleton = 1",
                    [],
                    |row| row.get(0),
                )?;
                if current == profile_id {
                    return Ok(false);
                }
                connection.execute(
                    "UPDATE policy_state SET prepaid_profile_id = ?1 WHERE singleton = 1",
                    [profile_id.as_deref()],
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, ?2, ?3, ?4)",
                    (
                        &actor_id,
                        if profile_id.is_some() {
                            "set_prepaid_profile"
                        } else {
                            "clear_prepaid_profile"
                        },
                        if profile_id.is_some() {
                            "profile"
                        } else {
                            "instance"
                        },
                        profile_id.as_deref().unwrap_or("singleton"),
                    ),
                )?;
                Ok(true)
            })
            .await
            .map_err(designation_error)
    }

    pub async fn set_default_member_profile(
        &self,
        profile_id: Option<&str>,
        actor_id: &str,
    ) -> Result<bool, ModelPolicyError> {
        let profile_id = profile_id
            .map(|id| {
                let id = id.trim();
                if id.is_empty() || id.len() > 64 {
                    Err(ModelPolicyError::InvalidPolicyInput)
                } else {
                    Ok(id.to_owned())
                }
            })
            .transpose()?;
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                if let Some(profile_id) = profile_id.as_deref() {
                    let exists = connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM policy_profiles WHERE id = ?1)",
                        [profile_id],
                        |row| row.get::<_, bool>(0),
                    )?;
                    if !exists {
                        return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
                    }
                }
                let current: Option<String> = connection.query_row(
                    "SELECT default_member_profile_id FROM policy_state WHERE singleton = 1",
                    [],
                    |row| row.get(0),
                )?;
                if current == profile_id {
                    return Ok(false);
                }
                connection.execute(
                    "UPDATE policy_state SET default_member_profile_id = ?1 WHERE singleton = 1",
                    [profile_id.as_deref()],
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, ?2, ?3, ?4)",
                    (
                        &actor_id,
                        if profile_id.is_some() {
                            "set_default_member_profile"
                        } else {
                            "clear_default_member_profile"
                        },
                        if profile_id.is_some() {
                            "profile"
                        } else {
                            "instance"
                        },
                        profile_id.as_deref().unwrap_or("singleton"),
                    ),
                )?;
                Ok(true)
            })
            .await
            .map_err(designation_error)
    }

    pub async fn remove_profile_rule(
        &self,
        profile_id: &str,
        model_id: &str,
        actor_id: &str,
    ) -> Result<bool, ModelPolicyError> {
        let model_id = validate_model_id(model_id)?.to_owned();
        let profile_id = profile_id.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                let removed = connection.execute(
                    "DELETE FROM profile_model_rules WHERE profile_id = ?1 AND model_id = ?2",
                    (&profile_id, &model_id),
                )?;
                if removed == 1 {
                    connection.execute(
                        "UPDATE policy_profiles SET version = version + 1, updated_by = ?2, \
                         updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                        (&profile_id, &actor_id),
                    )?;
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                         VALUES (?1, 'remove_profile_rule', 'profile', ?2)",
                        (&actor_id, &profile_id),
                    )?;
                }
                Ok(removed == 1)
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    /// Compare-and-swap profile metadata. A stale browser form gets a conflict
    /// instead of silently overwriting a newer administrator edit.
    pub async fn update_profile(
        &self,
        id: &str,
        name: &str,
        default_effect: &str,
        rate_tier: ProfileRateTier,
        expected_version: i64,
        actor_id: &str,
    ) -> Result<bool, ModelPolicyError> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.len() > 64 || expected_version <= 0 {
            return Err(ModelPolicyError::InvalidPolicyInput);
        }
        let effect = validate_effect(default_effect)?;
        let rate_tier = validate_rate_tier(rate_tier)?;
        let id = id.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                let changed = connection.execute(
                    "UPDATE policy_profiles SET name = ?1, default_effect = ?2, \
                     max_concurrent = ?3, max_requests_per_minute = ?4, \
                     max_tokens_per_second = ?5, version = version + 1, updated_by = ?6, \
                     updated_at = CURRENT_TIMESTAMP \
                     WHERE id = ?7 AND version = ?8",
                    (
                        &name,
                        effect,
                        rate_tier.max_concurrent.map(i64::from),
                        rate_tier.max_requests_per_minute.map(i64::from),
                        rate_tier.max_tokens_per_second.map(i64::from),
                        &actor_id,
                        &id,
                        expected_version,
                    ),
                )?;
                if changed == 1 {
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                         VALUES (?1, 'update_profile', 'profile', ?2)",
                        (&actor_id, &id),
                    )?;
                }
                Ok(changed == 1)
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn delete_profile(
        &self,
        id: &str,
        expected_version: i64,
        actor_id: &str,
    ) -> Result<bool, ModelPolicyError> {
        if expected_version <= 0 {
            return Err(ModelPolicyError::InvalidPolicyInput);
        }
        let id = id.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                let assigned: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM user_profile_assignments WHERE profile_id = ?1)",
                    [&id],
                    |row| row.get(0),
                )?;
                let is_default: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM policy_state WHERE singleton = 1 AND default_member_profile_id = ?1)",
                    [&id],
                    |row| row.get(0),
                )?;
                if assigned || is_default {
                    return Ok(false);
                }
                let changed = connection.execute(
                    "DELETE FROM policy_profiles WHERE id = ?1 AND version = ?2",
                    (&id, expected_version),
                )?;
                if changed == 1 {
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                         VALUES (?1, 'delete_profile', 'profile', ?2)",
                        (&actor_id, &id),
                    )?;
                }
                Ok(changed == 1)
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn set_profile_rule(
        &self,
        profile_id: &str,
        model_id: &str,
        effect: &str,
        actor_id: &str,
    ) -> Result<(), ModelPolicyError> {
        let model_id = validate_model_id(model_id)?.to_owned();
        let effect = validate_effect(effect)?;
        let profile_id = profile_id.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                connection.execute(
                    "INSERT INTO profile_model_rules(profile_id, model_id, effect, created_by, updated_by) \
                     VALUES (?1, ?2, ?3, ?4, ?4) \
                     ON CONFLICT(profile_id, model_id) DO UPDATE SET \
                         effect = excluded.effect, updated_by = excluded.updated_by, \
                         updated_at = CURRENT_TIMESTAMP",
                    (&profile_id, &model_id, effect, &actor_id),
                )?;
                connection.execute(
                    "UPDATE policy_profiles SET version = version + 1, updated_by = ?2, \
                     updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                    (&profile_id, &actor_id),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'set_profile_rule', 'profile', ?2)",
                    (&actor_id, &profile_id),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn set_profile_preference(
        &self,
        profile_id: &str,
        model_id: Option<&str>,
        actor_id: &str,
    ) -> Result<(), ModelPolicyError> {
        let profile_id = profile_id.to_owned();
        let model_id = model_id
            .map(validate_model_id)
            .transpose()?
            .map(str::to_owned);
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                let default_effect = connection.query_row(
                    "SELECT default_effect FROM policy_profiles WHERE id = ?1",
                    [&profile_id],
                    |row| row.get::<_, String>(0),
                )?;
                if let Some(model_id) = model_id.as_deref() {
                    let rule = connection
                        .query_row(
                            "SELECT effect FROM profile_model_rules \
                             WHERE profile_id = ?1 AND model_id = ?2",
                            (&profile_id, model_id),
                            |row| row.get::<_, String>(0),
                        )
                        .optional()?;
                    let effect = rule
                        .as_deref()
                        .map(Effect::parse)
                        .unwrap_or_else(|| Effect::parse(&default_effect));
                    let instance_denied = connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM instance_model_denials WHERE model_id = ?1)",
                        [model_id],
                        |row| row.get::<_, bool>(0),
                    )?;
                    if effect == Effect::Deny || instance_denied {
                        return Err(tokio_rusqlite::rusqlite::Error::InvalidParameterName(
                            "preferred model is denied by policy".to_owned(),
                        ));
                    }
                }
                connection.execute(
                    "UPDATE policy_profiles SET preferred_model_id = ?2, \
                     version = version + 1, updated_by = ?3, updated_at = CURRENT_TIMESTAMP \
                     WHERE id = ?1",
                    (&profile_id, model_id, &actor_id),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'set_profile_preference', 'profile', ?2)",
                    (&actor_id, &profile_id),
                )?;
                Ok(())
            })
            .await
            .map_err(|error| {
                let preferred_denied = match &error {
                    crate::db::DatabaseError::Transaction { source }
                    | crate::db::DatabaseError::Sqlite { source, .. } => matches!(
                        source.as_ref(),
                        tokio_rusqlite::rusqlite::Error::InvalidParameterName(_)
                    ),
                    _ => false,
                };
                if preferred_denied {
                    ModelPolicyError::PreferredModelDenied
                } else {
                    ModelPolicyError::Database(error)
                }
            })?;
        Ok(())
    }

    pub async fn assign_profile(
        &self,
        user_id: &str,
        profile_id: &str,
        actor_id: &str,
    ) -> Result<(), ModelPolicyError> {
        let user_id = user_id.to_owned();
        let profile_id = profile_id.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                connection.execute(
                    "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by) \
                     VALUES (?1, ?2, ?3) \
                     ON CONFLICT(user_id) DO UPDATE SET \
                         profile_id = excluded.profile_id, \
                         version = user_profile_assignments.version + 1, \
                         assigned_by = excluded.assigned_by, updated_at = CURRENT_TIMESTAMP",
                    (&user_id, &profile_id, &actor_id),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'assign_profile', 'user', ?2)",
                    (&actor_id, &user_id),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn set_user_override(
        &self,
        user_id: &str,
        model_id: &str,
        effect: &str,
        actor_id: &str,
    ) -> Result<(), ModelPolicyError> {
        let user_id = user_id.to_owned();
        let model_id = validate_model_id(model_id)?.to_owned();
        let effect = validate_effect(effect)?;
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                connection.execute(
                    "INSERT INTO user_policy_overrides(user_id, model_id, effect, updated_by) \
                     VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT(user_id, model_id) DO UPDATE SET \
                         effect = excluded.effect, updated_by = excluded.updated_by, \
                         updated_at = CURRENT_TIMESTAMP",
                    (&user_id, &model_id, effect, &actor_id),
                )?;
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'set_user_override', 'user', ?2)",
                    (&actor_id, &user_id),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn remove_user_override(
        &self,
        user_id: &str,
        model_id: &str,
        actor_id: &str,
    ) -> Result<bool, ModelPolicyError> {
        let user_id = user_id.to_owned();
        let model_id = validate_model_id(model_id)?.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                let removed = connection.execute(
                    "DELETE FROM user_policy_overrides WHERE user_id = ?1 AND model_id = ?2",
                    (&user_id, &model_id),
                )?;
                if removed == 1 {
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                         VALUES (?1, 'remove_user_override', 'user', ?2)",
                        (&actor_id, &user_id),
                    )?;
                }
                Ok(removed == 1)
            })
            .await
            .map_err(ModelPolicyError::Database)
    }

    pub async fn set_instance_denial(
        &self,
        model_id: &str,
        actor_id: &str,
        denied: bool,
    ) -> Result<(), ModelPolicyError> {
        let model_id = validate_model_id(model_id)?.to_owned();
        let actor_id = actor_id.to_owned();
        let mutation_fence = self.mutation_fence.clone();
        self.database
            .with_transaction(move |connection| {
                validate_mutation_actor(connection, &actor_id, mutation_fence.as_ref())?;
                if denied {
                    connection.execute(
                        "INSERT INTO instance_model_denials(model_id, created_by) \
                         VALUES (?1, ?2) ON CONFLICT(model_id) DO NOTHING",
                        (&model_id, &actor_id),
                    )?;
                } else {
                    connection.execute(
                        "DELETE FROM instance_model_denials WHERE model_id = ?1",
                        [&model_id],
                    )?;
                }
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, ?2, 'model', ?3)",
                    (
                        &actor_id,
                        if denied { "deny_model" } else { "allow_model" },
                        &model_id,
                    ),
                )?;
                Ok(())
            })
            .await?;
        Ok(())
    }

    pub async fn snapshot(
        &self,
        user_id: &str,
    ) -> Result<Arc<ModelPolicySnapshot>, ModelPolicyError> {
        let key = user_id.to_owned();
        let revision = self
            .database
            .call(|connection| read_revision(connection))
            .await?;
        if let Some(snapshot) = self.cached_snapshot(&key, revision) {
            return Ok(snapshot);
        }
        self.rebuild(&key).await
    }

    /// Rebuild the snapshot for one principal without a preceding probe.
    ///
    /// The caller owns the acquisition. A caller that already probed the
    /// revision uses this, so a cold snapshot costs the single transaction it
    /// costs on its own path and not a second probe.
    pub(crate) async fn rebuild(
        &self,
        user_id: &str,
    ) -> Result<Arc<ModelPolicySnapshot>, ModelPolicyError> {
        let key = user_id.to_owned();
        let user_id_for_db = key.clone();
        let snapshot = self
            .database
            .with_transaction(move |connection| {
                let (revision, default_member_profile_id, designated_prepaid_profile_id) =
                    connection.query_row(
                        "SELECT revision, default_member_profile_id, prepaid_profile_id \
                         FROM policy_state WHERE singleton = 1",
                        [],
                        |row| {
                            Ok((
                                row.get::<_, i64>(0)?,
                                row.get::<_, Option<String>>(1)?,
                                row.get::<_, Option<String>>(2)?,
                            ))
                        },
                    )?;
                let user = connection
                    .query_row(
                        "SELECT role FROM users WHERE id = ?1 AND state = 'active'",
                        [&user_id_for_db],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?;
                let Some(role) = user else {
                    return Ok(None);
                };
                let profile = connection
                    .query_row(
                        "SELECT p.id, p.default_effect, p.preferred_model_id, p.max_concurrent, \
                                p.max_requests_per_minute, p.max_tokens_per_second \
                         FROM user_profile_assignments a \
                         JOIN policy_profiles p ON p.id = a.profile_id \
                         WHERE a.user_id = ?1",
                        [&user_id_for_db],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, Option<String>>(2)?,
                                tier_from_parts(row.get(3)?, row.get(4)?, row.get(5)?),
                            ))
                        },
                    )
                    .optional()?;
                let plan_displaced_profile_id: Option<Option<String>> = connection
                    .query_row(
                        "SELECT displaced_profile_id FROM user_plan_assignments WHERE user_id = ?1",
                        [&user_id_for_db],
                        |row| row.get(0),
                    )
                    .optional()?;
                let member_own_profile_id = match plan_displaced_profile_id {
                    Some(displaced_profile_id) => displaced_profile_id,
                    None => profile.as_ref().map(|(id, _, _, _)| id.clone()),
                };
                let default_member_rate_tier = default_member_profile_id
                    .as_deref()
                    .map(|profile_id| read_profile_rate_tier(connection, profile_id))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                // The assignment ceiling remains unchanged. Its fallback carries
                // ceilings only; authorization continues to use the assigned profile.
                let rate_tier = profile
                    .as_ref()
                    .map(|(_, _, _, tier)| *tier)
                    .unwrap_or(default_member_rate_tier);
                let prepaid_profile_id = designated_prepaid_profile_id
                    .as_deref()
                    .or(member_own_profile_id.as_deref())
                    .or(default_member_profile_id.as_deref());
                let prepaid_rate_tier = match prepaid_profile_id {
                    Some(profile_id)
                        if profile
                            .as_ref()
                            .is_some_and(|(assigned_id, _, _, _)| assigned_id == profile_id) =>
                    {
                        profile
                            .as_ref()
                            .map(|(_, _, _, tier)| *tier)
                            .unwrap_or_default()
                    }
                    Some(profile_id)
                        if default_member_profile_id.as_deref() == Some(profile_id) =>
                    {
                        default_member_rate_tier
                    }
                    Some(profile_id) => {
                        read_profile_rate_tier(connection, profile_id)?.unwrap_or_default()
                    }
                    None => ProfileRateTier::default(),
                };
                let profile_rules = query_rules(
                    connection,
                    "SELECT r.model_id, r.effect FROM profile_model_rules r \
                     JOIN user_profile_assignments a ON a.profile_id = r.profile_id \
                     WHERE a.user_id = ?1",
                    &user_id_for_db,
                )?;
                let user_overrides = query_rules(
                    connection,
                    "SELECT model_id, effect FROM user_policy_overrides WHERE user_id = ?1",
                    &user_id_for_db,
                )?;
                let mut statement =
                    connection.prepare("SELECT model_id FROM instance_model_denials")?;
                let instance_denials = statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<Result<BTreeSet<_>, _>>()?;
                Ok(Some(ModelPolicySnapshot {
                    revision,
                    role,
                    default_effect: profile
                        .as_ref()
                        .map(|(_, effect, _, _)| Effect::parse(effect)),
                    preferred_model_id: profile.and_then(|(_, _, preferred, _)| preferred),
                    rate_tier,
                    prepaid_rate_tier,
                    profile_rules,
                    user_overrides,
                    instance_denials,
                }))
            })
            .await?
            .ok_or(ModelPolicyError::UserUnavailable)?;
        let snapshot = Arc::new(snapshot);
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(key, snapshot.clone());
        }
        Ok(snapshot)
    }
}

fn read_profile_rate_tier(
    connection: &tokio_rusqlite::rusqlite::Connection,
    profile_id: &str,
) -> Result<Option<ProfileRateTier>, tokio_rusqlite::rusqlite::Error> {
    connection
        .query_row(
            "SELECT max_concurrent, max_requests_per_minute, max_tokens_per_second \
             FROM policy_profiles WHERE id = ?1",
            [profile_id],
            |row| Ok(tier_from_parts(row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
}

fn validate_rate_tier(tier: ProfileRateTier) -> Result<ProfileRateTier, ModelPolicyError> {
    let valid =
        |value: Option<u32>, maximum: u32| value.is_none_or(|value| (1..=maximum).contains(&value));
    if valid(tier.max_concurrent, MAX_PROFILE_CONCURRENT)
        && valid(
            tier.max_requests_per_minute,
            MAX_PROFILE_REQUESTS_PER_MINUTE,
        )
        && valid(tier.max_tokens_per_second, MAX_PROFILE_TOKENS_PER_SECOND)
    {
        Ok(tier)
    } else {
        Err(ModelPolicyError::InvalidPolicyInput)
    }
}

fn tier_from_parts(
    max_concurrent: Option<i64>,
    max_requests_per_minute: Option<i64>,
    max_tokens_per_second: Option<i64>,
) -> ProfileRateTier {
    let convert = |value: Option<i64>| {
        value
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
    };
    ProfileRateTier {
        max_concurrent: convert(max_concurrent),
        max_requests_per_minute: convert(max_requests_per_minute),
        max_tokens_per_second: convert(max_tokens_per_second),
    }
}

fn validate_effect(effect: &str) -> Result<&'static str, ModelPolicyError> {
    match effect {
        "allow" => Ok("allow"),
        "deny" => Ok("deny"),
        _ => Err(ModelPolicyError::InvalidPolicyInput),
    }
}

fn validate_model_id(model_id: &str) -> Result<&str, ModelPolicyError> {
    if model_id.is_empty()
        || model_id.len() > 512
        || model_id.trim() != model_id
        || model_id.chars().any(char::is_whitespace)
        || model_id.contains('*')
    {
        return Err(ModelPolicyError::InvalidPolicyInput);
    }
    Ok(model_id)
}

fn query_rules(
    connection: &tokio_rusqlite::rusqlite::Connection,
    sql: &str,
    user_id: &str,
) -> Result<BTreeMap<String, Effect>, tokio_rusqlite::rusqlite::Error> {
    let mut statement = connection.prepare(sql)?;
    statement
        .query_map([user_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .map(|row| {
            let (model_id, effect) = row?;
            Ok((model_id, Effect::parse(&effect)))
        })
        .collect()
}

use tokio_rusqlite::rusqlite::OptionalExtension;

#[cfg(test)]
mod policy_cache_tests {
    use super::*;
    use std::{
        collections::{BTreeMap, BTreeSet},
        panic::{AssertUnwindSafe, catch_unwind},
        sync::Arc,
    };

    fn snapshot(revision: i64) -> Arc<ModelPolicySnapshot> {
        Arc::new(ModelPolicySnapshot {
            revision,
            role: "member".to_owned(),
            default_effect: None,
            preferred_model_id: None,
            profile_rules: BTreeMap::new(),
            user_overrides: BTreeMap::new(),
            rate_tier: ProfileRateTier::default(),
            prepaid_rate_tier: ProfileRateTier::default(),
            instance_denials: BTreeSet::new(),
        })
    }

    #[test]
    fn a_valid_cache_hit_promotes_the_snapshot_before_lru_eviction() {
        let mut cache = PolicySnapshotCache::new(2);
        let a = snapshot(1);
        cache.insert("a".to_owned(), Arc::clone(&a));
        cache.insert("b".to_owned(), snapshot(1));

        assert!(Arc::ptr_eq(
            &cache.cached_snapshot("a", 1).expect("revision matches"),
            &a
        ));
        cache.insert("c".to_owned(), snapshot(1));

        assert!(cache.cached_snapshot("a", 1).is_some());
        assert!(cache.cached_snapshot("b", 1).is_none());
        assert!(cache.cached_snapshot("c", 1).is_some());
        assert_eq!(cache.entries.len(), 2);
    }

    #[test]
    fn capacity_one_and_revision_mismatch_never_serve_stale_snapshots() {
        let mut cache = PolicySnapshotCache::new(1);
        cache.insert("a".to_owned(), snapshot(1));
        assert!(cache.cached_snapshot("a", 2).is_none());
        assert_eq!(cache.cached_snapshot("a", 1).unwrap().revision(), 1);

        cache.insert("b".to_owned(), snapshot(3));
        assert!(cache.cached_snapshot("a", 1).is_none());
        assert_eq!(cache.cached_snapshot("b", 3).unwrap().revision(), 3);
        assert_eq!(cache.entries.len(), 1);
    }

    #[tokio::test]
    async fn a_serving_generation_uses_its_configured_capacity_after_reload() {
        let database = Database::open(crate::db::DatabaseConfig::default())
            .await
            .expect("in-memory database opens");
        let mut initial_config = crate::config::Config::default();
        initial_config.admission_fairness.max_tracked_principals = 2;
        let initial = ModelPolicyService::for_generation(database.clone(), &initial_config);
        assert_eq!(initial.cache_capacity(), Some(2));

        let mut reloaded_config = initial_config.clone();
        reloaded_config.admission_fairness.max_tracked_principals = 3;
        let reloaded = ModelPolicyService::for_generation(database, &reloaded_config);
        assert_eq!(reloaded.cache_capacity(), Some(3));
        assert!(!Arc::ptr_eq(&initial.cache, &reloaded.cache));
    }

    #[tokio::test]
    async fn a_poisoned_cache_falls_back_instead_of_serving_a_snapshot() {
        let database = Database::open(crate::db::DatabaseConfig::default())
            .await
            .expect("in-memory database opens");
        let service = ModelPolicyService::new(database);
        let cache = Arc::clone(&service.cache);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _guard = cache.lock().expect("cache starts unpoisoned");
            panic!("intentionally poison policy cache");
        }));
        assert!(result.is_err());
        assert!(service.cached_snapshot("member", 0).is_none());
    }
}
