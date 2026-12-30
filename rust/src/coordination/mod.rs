//! PostgreSQL-backed shared coordination for multi-instance public serving.
//!
//! One implementation owns every deployment-wide coordination port. Single
//! mode never constructs this type and keeps the existing process-local
//! implementations unchanged. Shared buckets and permits use database time,
//! short transactions, and advisory transaction locks; strict money and
//! authorization state never lives here.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::db::Database;
pub(crate) use crate::db::domains::coordination::consume_token_rate;
use crate::db::domains::coordination::{
    self as coordination_db, CoordinationStoreError, RawBodyGrowOutcome,
};
use crate::db::domains::usage::{UsageWindowRepository, UsageWindowSnapshot};
use crate::quota::QuotaPolicy;
use crate::registration::ThrottleVerdict;
use crate::request::AdmissionFairnessDecision;
use crate::request::admission_fairness::AdmissionFairnessPolicy;
use crate::request::resource_budget::{RawBodyBudgetContext, RawBodyBudgetRefusal};

/// Production leader-lease lifetime. One code-owned authority; there is no
/// configuration or environment override.
pub(crate) const LEADER_LEASE_TTL_SECONDS: f64 = 60.0;

/// Renewal cadence is derived from the leader lease TTL (TTL/3) so acquisition
/// and renewal cannot drift to a second timing authority.
pub(crate) fn leader_renewal_interval(ttl_seconds: f64) -> Duration {
    Duration::from_secs_f64(ttl_seconds / 3.0)
}
/// Renew the node lease at most this often while tasks run.
const NODE_LEASE_RENEW_SECONDS: u64 = 10;
/// Clean up expired coordination rows at most this often per process.
const PRUNE_INTERVAL_SECONDS: u64 = 60;
/// Shared capacity permits expire in database time unless the holder's
/// renewal loop extends them while its node lease remains live.
const CAPACITY_PERMIT_TTL_SECONDS: f64 = 30.0;
/// Renew an active shared capacity permit set at most this often.
const CAPACITY_PERMIT_RENEW_SECONDS: u64 = 10;
const LOGIN_WINDOW_SECONDS: f64 = 15.0 * 60.0;
const LOGIN_USERNAME_LIMIT: i64 = 10;
const LOGIN_IP_LIMIT: i64 = 30;
const LOGIN_BUCKET_LIMIT: usize = 2048;

/// Upper bound on a quota reservation row. A live node lease is the real
/// liveness fence; this bound only lets the bounded cleanup remove rows that
/// outlived any plausible in-flight request.

#[derive(Debug, Error)]
pub(crate) enum CoordinationError {
    #[error("shared coordination requires the PostgreSQL backend")]
    UnsupportedBackend,
    #[error("shared coordination identity generation failed")]
    Entropy,
    #[error("shared coordination storage is unavailable")]
    Database,
    #[error("shared coordination lease was lost")]
    LeaseLost,
    #[error("shared capacity permit input is invalid")]
    InvalidCapacity,
}

#[derive(Debug)]
pub(crate) enum SharedRawBodyReserveError {
    Refused(RawBodyBudgetRefusal),
    Coordination(CoordinationError),
}

#[derive(Debug)]
pub(crate) enum SharedRawBodyGrowError {
    Refused(RawBodyBudgetRefusal),
    Coordination(CoordinationError),
}

pub(crate) struct SharedCoordination {
    database: Database,
    node_id: String,
    last_node_renew: Mutex<Option<Instant>>,
    last_prune: Mutex<Option<Instant>>,
}

impl std::fmt::Debug for SharedCoordination {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SharedCoordination")
            .field("node_id", &self.node_id)
            .finish()
    }
}

impl SharedCoordination {
    pub(crate) async fn start(database: Database) -> Result<Arc<Self>, CoordinationError> {
        if database.backend() != crate::db::BackendKind::PostgreSql {
            return Err(CoordinationError::UnsupportedBackend);
        }
        let node_id = generate_node_id()?;
        let coordination = Arc::new(Self {
            database,
            node_id,
            last_node_renew: Mutex::new(None),
            last_prune: Mutex::new(None),
        });
        coordination.renew_node_lease().await?;
        Ok(coordination)
    }

    pub(crate) fn node_id(&self) -> &str {
        &self.node_id
    }

    pub(crate) async fn renew_node_lease(&self) -> Result<(), CoordinationError> {
        coordination_db::renew_node_lease(&self.database, &self.node_id)
            .await
            .map_err(coordination_error)?;
        *self
            .last_node_renew
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Instant::now());
        Ok(())
    }

    /// Renew the node lease when the task loop has not done so recently.
    ///
    /// Every node-local and deployment-wide task tick calls this, so a serving
    /// node keeps its lease alive without a separate heartbeat task kind. A
    /// stopped node stops ticking and its lease expires in database time.
    pub(crate) async fn renew_node_lease_if_due(&self) -> Result<(), CoordinationError> {
        let due = {
            let last = self
                .last_node_renew
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            last.is_none_or(|instant| {
                instant.elapsed() >= Duration::from_secs(NODE_LEASE_RENEW_SECONDS)
            })
        };
        if due {
            self.renew_node_lease().await?;
        }
        Ok(())
    }

    /// Clean expired coordination rows when no tick has done so recently.
    pub(crate) async fn prune_expired_if_due(&self) -> Result<(), CoordinationError> {
        let due = {
            let last = self
                .last_prune
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            last.is_none_or(|instant| {
                instant.elapsed() >= Duration::from_secs(PRUNE_INTERVAL_SECONDS)
            })
        };
        if due {
            self.prune_expired().await?;
            *self
                .last_prune
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = Some(Instant::now());
        }
        Ok(())
    }

    pub(crate) async fn prune_expired(&self) -> Result<i64, CoordinationError> {
        coordination_db::prune_expired(&self.database)
            .await
            .map_err(coordination_error)
    }

    pub(crate) async fn admit_fairness(
        &self,
        policy: AdmissionFairnessPolicy,
        principal_id: Option<&str>,
    ) -> Result<AdmissionFairnessDecision, CoordinationError> {
        if policy.requests_per_minute_per_principal.is_none()
            && policy.global_requests_per_minute.is_none()
        {
            return Ok(AdmissionFairnessDecision::Disabled);
        }
        let principal_key = policy
            .requests_per_minute_per_principal
            .map(|_| match principal_id {
                Some(user_id) => hash_key("fairness-principal", user_id),
                None => "legacy".to_owned(),
            });
        coordination_db::admit_fairness(
            &self.database,
            &self.node_id,
            policy,
            principal_key.as_deref(),
        )
        .await
        .map_err(coordination_error)
    }

    /// Certify a possible global fairness refusal without consuming tokens.
    pub(crate) async fn certify_fairness_global_refusal(
        &self,
        policy: AdmissionFairnessPolicy,
    ) -> Result<Option<AdmissionFairnessDecision>, CoordinationError> {
        coordination_db::certify_fairness_global_refusal(&self.database, &self.node_id, policy)
            .await
            .map_err(coordination_error)
    }

    pub(crate) async fn reserve_raw_body(
        self: &Arc<Self>,
        context: &RawBodyBudgetContext,
        amount: usize,
    ) -> Result<Option<SharedRawBodyReservation>, SharedRawBodyReserveError> {
        if amount == 0 {
            return Ok(None);
        }
        let Some(ceiling) = context.per_principal_ceiling() else {
            return Ok(None);
        };
        if ceiling == 0 {
            return Err(SharedRawBodyReserveError::Refused(
                RawBodyBudgetRefusal::Principal,
            ));
        }
        let principal_key = context.shared_principal_key();
        let max_tracked = context.max_tracked_principals();
        let amount_i64 = i64::try_from(amount)
            .map_err(|_| SharedRawBodyReserveError::Refused(RawBodyBudgetRefusal::Principal))?;
        match coordination_db::reserve_raw_body(
            &self.database,
            &self.node_id,
            &principal_key,
            amount_i64,
            ceiling,
            max_tracked,
        )
        .await
        {
            Ok(Ok(Some((reservation_id, node_epoch)))) => Ok(Some(SharedRawBodyReservation {
                reservation_id,
                node_epoch,
                ceiling,
                coordination: Arc::clone(self),
                released: AtomicBool::new(false),
                runtime: tokio::runtime::Handle::try_current().ok(),
            })),
            Ok(Ok(None)) => Ok(None),
            Ok(Err(refusal)) => Err(SharedRawBodyReserveError::Refused(refusal)),
            Err(error) => Err(SharedRawBodyReserveError::Coordination(coordination_error(
                error,
            ))),
        }
    }

    async fn release_raw_body(&self, reservation_id: i64) -> Result<(), CoordinationError> {
        coordination_db::release_raw_body(&self.database, &self.node_id, reservation_id)
            .await
            .map_err(coordination_error)
    }

    /// Try to reserve durable hard-quota capacity for one admitted request.
    ///
    /// The check reads completed usage from `requests` and active reservations
    /// from live node epochs inside one transaction under an account-scoped
    /// advisory lock. It evaluates the same `AccountQuota` policy the local
    /// hard-cap check uses, so the policy math is not duplicated. A `None`
    /// result is a hard-cap refusal; a database failure is returned so the
    /// caller fails closed without an in-memory fallback.
    pub(crate) async fn try_reserve_quota(
        self: &Arc<Self>,
        account_id: i64,
        account_name: &str,
        projected_tokens: i64,
        projected_cost_microdollars: i64,
        weight: f64,
        policy: QuotaPolicy,
    ) -> Result<Option<SharedQuotaReservation>, CoordinationError> {
        if account_id <= 0 {
            return Ok(None);
        }
        let permit_ids = coordination_db::try_reserve_quota(
            &self.database,
            coordination_db::QuotaReservationInput {
                node_id: &self.node_id,
                account_id,
                account_name,
                projected_tokens: projected_tokens.max(0),
                projected_cost_microdollars: projected_cost_microdollars.max(0),
                weight,
                policy,
            },
        )
        .await
        .map_err(coordination_error)?;
        Ok(permit_ids.map(|permit_ids| SharedQuotaReservation {
            permit_ids,
            coordination: Arc::clone(self),
            released: AtomicBool::new(false),
            runtime: tokio::runtime::Handle::try_current().ok(),
        }))
    }

    async fn release_quota_permits(&self, permit_ids: &[i64]) -> Result<(), CoordinationError> {
        coordination_db::release_quota_permits(&self.database, &self.node_id, permit_ids)
            .await
            .map_err(coordination_error)
    }

    /// Acquire one shared, lease-backed capacity permit for each applicable
    /// `routing-policy-capacity` M003 cap key in one transaction.
    ///
    /// A `None` result is a full cap: no permit row was written and the
    /// caller follows its existing capacity exclusion and reselects. A storage
    /// or lease failure is returned so the caller fails closed and never
    /// falls back to process-local capacity state.
    pub(crate) async fn acquire_capacity_permits(
        self: &Arc<Self>,
        permits: &[crate::routing_policy::CapacityPermitPolicy],
    ) -> Result<Option<SharedCapacityPermits>, CoordinationError> {
        let keys = capacity_acquire_keys(permits)?;
        let outcome = coordination_db::acquire_capacity_permits(
            &self.database,
            &self.node_id,
            &keys,
            CAPACITY_PERMIT_TTL_SECONDS,
        )
        .await
        .map_err(coordination_error)?;
        Ok(outcome.map(|outcome| SharedCapacityPermits::new(self, outcome)))
    }

    async fn renew_capacity_permits(
        &self,
        node_epoch: i64,
        permit_ids: &[i64],
    ) -> Result<(), CoordinationError> {
        coordination_db::renew_capacity_permits(
            &self.database,
            &self.node_id,
            node_epoch,
            permit_ids,
            CAPACITY_PERMIT_TTL_SECONDS,
        )
        .await
        .map_err(coordination_error)
    }

    async fn release_capacity_permits(
        &self,
        node_epoch: i64,
        permit_ids: &[i64],
    ) -> Result<(), CoordinationError> {
        coordination_db::release_capacity_permits(
            &self.database,
            &self.node_id,
            node_epoch,
            permit_ids,
        )
        .await
        .map_err(coordination_error)
    }

    pub(crate) async fn acquire_leader(
        self: &Arc<Self>,
        task_kind: &str,
        ttl_seconds: f64,
    ) -> Result<Option<LeaderLease>, CoordinationError> {
        if !ttl_seconds.is_finite() || ttl_seconds <= 0.0 {
            return Ok(None);
        }
        let task_kind = task_kind.to_owned();
        let epoch =
            coordination_db::acquire_leader(&self.database, &self.node_id, &task_kind, ttl_seconds)
                .await
                .map_err(coordination_error)?;
        Ok(epoch.map(|epoch| LeaderLease {
            inner: Arc::new(LeaderLeaseInner {
                coordination: Arc::clone(self),
                task_kind,
                epoch,
                ttl_seconds,
                released: AtomicBool::new(false),
                runtime: tokio::runtime::Handle::try_current().ok(),
            }),
        }))
    }

    pub(crate) async fn visibility_revision(
        &self,
        namespace: &str,
    ) -> Result<i64, CoordinationError> {
        coordination_db::visibility_revision(&self.database, namespace)
            .await
            .map_err(coordination_error)
    }

    /// Bump one visibility namespace in its own transaction.
    ///
    /// Health and quota writers call this after their durable mutation
    /// commits, so every node's bounded refresh observes committed state.
    /// A bump failure is the caller's to report; the committed mutation is
    /// never rolled back by a visibility notification.
    pub(crate) async fn mark_visibility_changed(
        &self,
        namespace: &str,
    ) -> Result<i64, CoordinationError> {
        coordination_db::mark_visibility_changed(&self.database, namespace)
            .await
            .map_err(coordination_error)
    }

    /// Read every account's rolling usage at the database's own clock.
    ///
    /// The router's bounded visibility refresh calls this through the
    /// coordination facade so selection never holds a database handle.
    pub(crate) async fn usage_windows_now(
        &self,
    ) -> Result<BTreeMap<i64, UsageWindowSnapshot>, CoordinationError> {
        UsageWindowRepository::new(&self.database)
            .get_all_usage_windows_now()
            .await
            .map_err(|_| CoordinationError::Database)
    }

    pub(crate) async fn record_flush_event(
        &self,
        event_kind: &str,
        event_key: &str,
    ) -> Result<bool, CoordinationError> {
        coordination_db::record_flush_event(&self.database, &self.node_id, event_kind, event_key)
            .await
            .map_err(coordination_error)
    }

    pub(crate) async fn check_registration_throttle(
        &self,
        action: &str,
        peer: Option<IpAddr>,
        limit: u32,
        window_seconds: f64,
        bucket_limit: usize,
    ) -> Result<ThrottleVerdict, CoordinationError> {
        let Some(peer) = peer else {
            return Ok(ThrottleVerdict::Admitted);
        };
        let key = hash_key("registration-peer", &format!("{action}:{peer}"));
        coordination_db::check_registration_throttle(
            &self.database,
            &self.node_id,
            &key,
            limit,
            window_seconds,
            bucket_limit,
        )
        .await
        .map_err(coordination_error)
    }

    pub(crate) async fn login_allowed(
        &self,
        username: &str,
        peer: Option<IpAddr>,
    ) -> Result<bool, CoordinationError> {
        let account_key = login_account_key(username);
        let ip_key = login_ip_key(peer);
        coordination_db::login_allowed(
            &self.database,
            &self.node_id,
            &account_key,
            &ip_key,
            LOGIN_USERNAME_LIMIT,
            LOGIN_IP_LIMIT,
        )
        .await
        .map_err(coordination_error)
    }

    pub(crate) async fn record_login_failure(
        &self,
        username: &str,
        peer: Option<IpAddr>,
    ) -> Result<(), CoordinationError> {
        let account_key = login_account_key(username);
        let ip_key = login_ip_key(peer);
        coordination_db::record_login_failure(
            &self.database,
            &self.node_id,
            &account_key,
            &ip_key,
            coordination_db::LoginThrottlePolicy {
                account_limit: LOGIN_USERNAME_LIMIT,
                ip_limit: LOGIN_IP_LIMIT,
                window_seconds: LOGIN_WINDOW_SECONDS,
                bucket_limit: LOGIN_BUCKET_LIMIT,
            },
        )
        .await
        .map_err(coordination_error)
    }

    pub(crate) async fn clear_login_failures(
        &self,
        username: &str,
    ) -> Result<(), CoordinationError> {
        let key = login_account_key(username);
        coordination_db::clear_login_failures(&self.database, &self.node_id, &key)
            .await
            .map_err(coordination_error)
    }

    pub(crate) async fn personal_token_allowed(
        &self,
        peer: Option<IpAddr>,
    ) -> Result<bool, CoordinationError> {
        let key = login_ip_key(peer);
        coordination_db::personal_token_allowed(&self.database, &self.node_id, &key, LOGIN_IP_LIMIT)
            .await
            .map_err(coordination_error)
    }

    pub(crate) async fn record_personal_token_failure(
        &self,
        peer: Option<IpAddr>,
    ) -> Result<(), CoordinationError> {
        let key = login_ip_key(peer);
        coordination_db::record_personal_token_failure(
            &self.database,
            &self.node_id,
            &key,
            LOGIN_IP_LIMIT,
            LOGIN_WINDOW_SECONDS,
            LOGIN_BUCKET_LIMIT,
        )
        .await
        .map_err(coordination_error)
    }
}

struct LeaderLeaseInner {
    coordination: Arc<SharedCoordination>,
    task_kind: String,
    epoch: i64,
    ttl_seconds: f64,
    released: AtomicBool,
    runtime: Option<tokio::runtime::Handle>,
}

#[derive(Clone)]
pub(crate) struct LeaderLease {
    inner: Arc<LeaderLeaseInner>,
}

impl std::fmt::Debug for LeaderLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LeaderLease")
            .field("task_kind", &self.inner.task_kind)
            .field("epoch", &self.inner.epoch)
            .finish()
    }
}

impl LeaderLease {
    pub(crate) fn epoch(&self) -> i64 {
        self.inner.epoch
    }

    pub(crate) fn fence(&self) -> coordination_db::LeaderFence {
        coordination_db::LeaderFence::new(
            self.inner.coordination.node_id.clone(),
            self.inner.task_kind.clone(),
            self.inner.epoch,
        )
    }

    pub(crate) fn ttl_seconds(&self) -> f64 {
        self.inner.ttl_seconds
    }

    /// The single derived renewal cadence for this lease's TTL.
    pub(crate) fn renewal_interval(&self) -> Duration {
        leader_renewal_interval(self.inner.ttl_seconds)
    }

    pub(crate) async fn renew(&self, ttl_seconds: f64) -> Result<(), CoordinationError> {
        if self.inner.released.load(Ordering::Acquire) {
            return Err(CoordinationError::LeaseLost);
        }
        coordination_db::renew_leader(
            &self.inner.coordination.database,
            &self.inner.coordination.node_id,
            &self.inner.task_kind,
            self.inner.epoch,
            ttl_seconds,
        )
        .await
        .map_err(coordination_error)
    }

    pub(crate) async fn verify(&self) -> Result<(), CoordinationError> {
        if self.inner.released.load(Ordering::Acquire) {
            return Err(CoordinationError::LeaseLost);
        }
        coordination_db::verify_leader(
            &self.inner.coordination.database,
            &self.inner.coordination.node_id,
            &self.inner.task_kind,
            self.inner.epoch,
        )
        .await
        .map_err(coordination_error)
    }

    pub(crate) async fn release(&self) -> Result<(), CoordinationError> {
        if self.inner.released.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        coordination_db::release_leader(
            &self.inner.coordination.database,
            &self.inner.coordination.node_id,
            &self.inner.task_kind,
            self.inner.epoch,
        )
        .await
        .map_err(coordination_error)
    }
}

impl Drop for LeaderLeaseInner {
    fn drop(&mut self) {
        if self.released.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(handle) = self.runtime.clone() {
            let coordination = Arc::clone(&self.coordination);
            let task_kind = self.task_kind.clone();
            let epoch = self.epoch;
            let node_id = coordination.node_id.clone();
            handle.spawn(async move {
                let _ = coordination_db::release_leader(
                    &coordination.database,
                    &node_id,
                    &task_kind,
                    epoch,
                )
                .await;
            });
        }
    }
}

pub(crate) struct SharedRawBodyReservation {
    reservation_id: i64,
    node_epoch: i64,
    ceiling: usize,
    coordination: Arc<SharedCoordination>,
    released: AtomicBool,
    runtime: Option<tokio::runtime::Handle>,
}

impl std::fmt::Debug for SharedRawBodyReservation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SharedRawBodyReservation")
            .field("reservation_id", &self.reservation_id)
            .field("released", &self.released.load(Ordering::Acquire))
            .finish()
    }
}

impl SharedRawBodyReservation {
    pub(crate) async fn grow(&self, additional: usize) -> Result<(), SharedRawBodyGrowError> {
        if additional == 0 {
            return Ok(());
        }
        if self.released.load(Ordering::Acquire) {
            return Err(SharedRawBodyGrowError::Coordination(
                CoordinationError::LeaseLost,
            ));
        }
        let Some(additional_i64) = i64::try_from(additional).ok() else {
            return Err(SharedRawBodyGrowError::Refused(
                RawBodyBudgetRefusal::Principal,
            ));
        };
        if additional > self.ceiling {
            return Err(SharedRawBodyGrowError::Refused(
                RawBodyBudgetRefusal::Principal,
            ));
        }
        match coordination_db::grow_raw_body(
            &self.coordination.database,
            &self.coordination.node_id,
            self.reservation_id,
            self.node_epoch,
            additional_i64,
            self.ceiling,
        )
        .await
        {
            Ok(RawBodyGrowOutcome::Applied) => Ok(()),
            Ok(RawBodyGrowOutcome::Refused(refusal)) => {
                Err(SharedRawBodyGrowError::Refused(refusal))
            }
            Ok(RawBodyGrowOutcome::LeaseLost) => Err(SharedRawBodyGrowError::Coordination(
                CoordinationError::LeaseLost,
            )),
            Err(error) => Err(SharedRawBodyGrowError::Coordination(coordination_error(
                error,
            ))),
        }
    }
}

impl Drop for SharedRawBodyReservation {
    fn drop(&mut self) {
        if self.released.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(handle) = self.runtime.clone() {
            let coordination = Arc::clone(&self.coordination);
            let reservation_id = self.reservation_id;
            handle.spawn(async move {
                let _ = coordination.release_raw_body(reservation_id).await;
            });
        }
    }
}

/// Leased, node-fenced hard-quota reservation for one in-flight request.
///
/// Its permit rows are counted only while the owning node epoch's lease is
/// live, so a crashed node's reservations stop consuming capacity without a
/// process-local lease cache. Explicit rollback or terminal release deletes
/// them; dropping the handle schedules the same idempotent deletion.
#[derive(Debug)]
pub(crate) struct SharedQuotaReservation {
    permit_ids: Vec<i64>,
    coordination: Arc<SharedCoordination>,
    released: AtomicBool,
    runtime: Option<tokio::runtime::Handle>,
}

impl SharedQuotaReservation {
    /// Delete the reservation rows now and return any database failure.
    #[cfg(all(test, feature = "postgres"))]
    pub(crate) async fn release(&self) -> Result<(), CoordinationError> {
        if self.released.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        self.coordination
            .release_quota_permits(&self.permit_ids)
            .await
    }

    pub(crate) fn release_in_background(&self) {
        if self.released.swap(true, Ordering::AcqRel) {
            return;
        }
        if self.permit_ids.is_empty() {
            return;
        }
        if let Some(handle) = self.runtime.clone() {
            let coordination = Arc::clone(&self.coordination);
            let permit_ids = self.permit_ids.clone();
            handle.spawn(async move {
                let _ = coordination.release_quota_permits(&permit_ids).await;
            });
        }
    }
}

impl Drop for SharedQuotaReservation {
    fn drop(&mut self) {
        self.release_in_background();
    }
}

/// One leased, node-fenced permit for one shared capacity slot.
///
/// A permit is only built from a committed typed acquire, so it always
/// carries the identity, node epoch, cap kind and key, slot count, and
/// database-time expiry that renewal and release verify. It has no drop side
/// effect of its own; the owning [`SharedCapacityPermits`] set releases the
/// whole set.
pub(crate) struct CapacityPermit {
    permit_id: i64,
    node_epoch: i64,
    cap_kind: String,
    cap_key: String,
    slots: i64,
    expires_at: f64,
}

impl std::fmt::Debug for CapacityPermit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CapacityPermit")
            .field("permit_id", &self.permit_id)
            .field("node_epoch", &self.node_epoch)
            .field("cap_kind", &self.cap_kind)
            .field("cap_key", &self.cap_key)
            .field("slots", &self.slots)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The typed shared capacity permit set one admitted request holds.
///
/// The set owns renewal and release. Release is idempotent and stops
/// renewal. The guard captures the runtime handle at construction, so dropping
/// it without an explicit release schedules the same best-effort deletion
/// instead of relying on the current task runtime; if no runtime was captured,
/// database-time expiry and bounded cleanup remain the backstop. A failed
/// renewal marks the guard lease-lost.
pub(crate) struct SharedCapacityPermits {
    inner: Arc<CapacityPermitSet>,
    runtime: Option<tokio::runtime::Handle>,
}

struct CapacityPermitSet {
    permits: Vec<CapacityPermit>,
    coordination: Arc<SharedCoordination>,
    released: AtomicBool,
    lease_lost: AtomicBool,
    shutdown: tokio::sync::watch::Sender<bool>,
}

impl std::fmt::Debug for SharedCapacityPermits {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SharedCapacityPermits")
            .field("permit_ids", &self.permit_ids())
            .field("node_epoch", &self.node_epoch())
            .field("released", &self.inner.released.load(Ordering::Acquire))
            .field("lease_lost", &self.inner.lease_lost.load(Ordering::Acquire))
            .finish()
    }
}

impl SharedCapacityPermits {
    fn new(
        coordination: &Arc<SharedCoordination>,
        outcome: coordination_db::CapacityAcquireOutcome,
    ) -> Self {
        let node_epoch = outcome.node_epoch;
        let permits = outcome
            .permits
            .into_iter()
            .map(|record| CapacityPermit {
                permit_id: record.permit_id,
                node_epoch,
                cap_kind: record.cap_kind,
                cap_key: record.cap_key,
                slots: record.slots,
                expires_at: record.expires_at,
            })
            .collect::<Vec<_>>();
        let (shutdown, receiver) = tokio::sync::watch::channel(false);
        let runtime = tokio::runtime::Handle::try_current().ok();
        let inner = Arc::new(CapacityPermitSet {
            permits,
            coordination: Arc::clone(coordination),
            released: AtomicBool::new(false),
            lease_lost: AtomicBool::new(false),
            shutdown,
        });
        if let Some(handle) = runtime.clone() {
            let weak = Arc::downgrade(&inner);
            handle.spawn(async move {
                capacity_permit_renewal(weak, receiver).await;
            });
        }
        Self { inner, runtime }
    }

    /// Release the permit set now and stop renewal. Release is idempotent.
    ///
    /// The database delete is best effort: a failure is not surfaced here
    /// because database-time expiry and bounded cleanup are the backstop, and a
    /// lease-lost guard must never be treated as still holding capacity.
    pub(crate) fn release(&self) {
        if self.inner.released.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.inner.shutdown.send(true);
        let Some(handle) = self.runtime.clone() else {
            return;
        };
        let coordination = Arc::clone(&self.inner.coordination);
        let node_epoch = self.node_epoch();
        let permit_ids = self.permit_ids();
        handle.spawn(async move {
            let _ = coordination
                .release_capacity_permits(node_epoch, &permit_ids)
                .await;
        });
    }

    /// Whether a failed renewal has fenced this permit set.
    pub(crate) fn lease_lost(&self) -> bool {
        self.inner.lease_lost.load(Ordering::Acquire)
    }

    /// Deterministic test companion to the best-effort drop path.
    #[cfg(all(test, feature = "postgres"))]
    pub(crate) async fn release_now(&self) {
        if self.inner.released.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.inner.shutdown.send(true);
        let _ = self
            .inner
            .coordination
            .release_capacity_permits(self.node_epoch(), &self.permit_ids())
            .await;
    }

    fn node_epoch(&self) -> i64 {
        self.inner
            .permits
            .first()
            .map_or(0, |permit| permit.node_epoch)
    }

    fn permit_ids(&self) -> Vec<i64> {
        self.inner
            .permits
            .iter()
            .map(|permit| permit.permit_id)
            .collect()
    }
}

impl Drop for SharedCapacityPermits {
    fn drop(&mut self) {
        self.release();
    }
}

async fn capacity_permit_renewal(
    weak: std::sync::Weak<CapacityPermitSet>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(CAPACITY_PERMIT_RENEW_SECONDS)) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        let Some(inner) = weak.upgrade() else {
            return;
        };
        if inner.released.load(Ordering::Acquire) {
            return;
        }
        let permit_ids = inner
            .permits
            .iter()
            .map(|permit| permit.permit_id)
            .collect::<Vec<_>>();
        let node_epoch = inner.permits.first().map_or(0, |permit| permit.node_epoch);
        if inner
            .coordination
            .renew_capacity_permits(node_epoch, &permit_ids)
            .await
            .is_err()
        {
            inner.lease_lost.store(true, Ordering::Release);
            return;
        }
    }
}

fn capacity_acquire_keys(
    permits: &[crate::routing_policy::CapacityPermitPolicy],
) -> Result<Vec<coordination_db::CapacityAcquireKey>, CoordinationError> {
    if permits.is_empty() {
        return Err(CoordinationError::InvalidCapacity);
    }
    let mut keys = Vec::with_capacity(permits.len());
    for permit in permits {
        let limit =
            i64::try_from(permit.max_concurrent).map_err(|_| CoordinationError::InvalidCapacity)?;
        keys.push(coordination_db::CapacityAcquireKey {
            cap_kind: permit.key.kind().as_str().to_owned(),
            cap_key: permit.key.canonical_id(),
            slots: 1,
            limit,
        });
    }
    Ok(keys)
}

fn coordination_error(error: CoordinationStoreError) -> CoordinationError {
    match error {
        CoordinationStoreError::LeaseLost => CoordinationError::LeaseLost,
        CoordinationStoreError::Database => CoordinationError::Database,
        CoordinationStoreError::Invalid => CoordinationError::InvalidCapacity,
    }
}

fn generate_node_id() -> Result<String, CoordinationError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| CoordinationError::Entropy)?;
    let mut id = String::with_capacity(5 + bytes.len() * 2);
    id.push_str("node-");
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(id, "{byte:02x}");
    }
    Ok(id)
}

pub(crate) fn hash_key(kind: &str, value: &str) -> String {
    let digest = Sha256::digest(format!("{kind}:{value}").as_bytes());
    let mut key = String::with_capacity(kind.len() + 1 + digest.len() * 2);
    key.push_str(kind);
    key.push(':');
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(key, "{byte:02x}");
    }
    key
}

fn login_account_key(username: &str) -> String {
    hash_key("login-username", &username.trim().to_ascii_lowercase())
}

fn login_ip_key(peer: Option<IpAddr>) -> String {
    let value = peer.map_or_else(|| "unknown".to_owned(), |ip| ip.to_string());
    hash_key("login-ip", &value)
}

pub(crate) fn refill_tokens(
    tokens: f64,
    capacity: u32,
    window_seconds: f64,
    updated_at: f64,
    now: f64,
) -> f64 {
    let elapsed = (now - updated_at).max(0.0);
    let rate = f64::from(capacity) / window_seconds;
    (tokens + elapsed * rate).min(f64::from(capacity))
}

pub(crate) fn retry_after_tokens(tokens: f64, capacity: u32, window_seconds: f64) -> u64 {
    let rate = f64::from(capacity) / window_seconds;
    if rate <= 0.0 {
        return u64::MAX;
    }
    (((1.0 - tokens).max(0.0)) / rate).ceil().max(1.0) as u64
}

pub(crate) fn retry_after_token_rate(required: f64, available: f64, limit: u32) -> u64 {
    let rate = f64::from(limit);
    if rate <= 0.0 {
        return u64::MAX;
    }
    (((required - available).max(0.0)) / rate).ceil().max(1.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_identity_has_the_bounded_prefixed_shape() {
        let first = generate_node_id().expect("node identity");
        let second = generate_node_id().expect("second node identity");
        assert_eq!(first.len(), 37);
        assert!(first.starts_with("node-"));
        assert!(first[5..].bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn principal_keys_are_hashed_and_stable() {
        let first = hash_key("token-rate-principal", "member-a");
        let second = hash_key("token-rate-principal", "member-a");
        let other = hash_key("token-rate-principal", "member-b");
        assert_eq!(first, second);
        assert_ne!(first, other);
        assert!(first.starts_with("token-rate-principal:"));
        assert!(!first.contains("member-a"));
        assert_eq!(
            login_account_key(" Member-A "),
            login_account_key("member-a")
        );
    }

    #[test]
    fn refill_and_retry_match_the_local_bucket_math() {
        assert_eq!(refill_tokens(0.0, 60, 60.0, 10.0, 11.0), 1.0);
        assert_eq!(refill_tokens(0.0, 60, 60.0, 10.0, 100.0), 60.0);
        assert_eq!(retry_after_tokens(0.0, 60, 60.0), 1);
        assert_eq!(retry_after_tokens(0.5, 30, 60.0), 1);
        assert_eq!(retry_after_tokens(0.0, 2, 60.0), 30);
    }

    #[test]
    fn leader_lease_ttl_and_renewal_cadence_are_single_and_bounded() {
        assert!(
            LEADER_LEASE_TTL_SECONDS.is_finite(),
            "leader lease TTL must be finite"
        );
        const {
            assert!(LEADER_LEASE_TTL_SECONDS > 0.0);
            assert!(LEADER_LEASE_TTL_SECONDS <= 60.0);
        }
        assert_eq!(LEADER_LEASE_TTL_SECONDS, 60.0);
        let cadence = leader_renewal_interval(LEADER_LEASE_TTL_SECONDS);
        assert_eq!(cadence, Duration::from_secs(20));
        assert!(cadence.as_secs_f64() <= LEADER_LEASE_TTL_SECONDS / 3.0);
        assert!(
            LEADER_LEASE_TTL_SECONDS / cadence.as_secs_f64() >= 2.0,
            "the lease window must leave at least two renewal attempts"
        );
        assert_eq!(
            leader_renewal_interval(0.9),
            Duration::from_millis(300),
            "short internal test TTLs derive cadence from the same helper"
        );
    }

    #[test]
    fn coordination_errors_are_secret_free() {
        assert_eq!(
            CoordinationError::UnsupportedBackend.to_string(),
            "shared coordination requires the PostgreSQL backend"
        );
        assert_eq!(
            CoordinationError::LeaseLost.to_string(),
            "shared coordination lease was lost"
        );
    }
}

#[cfg(all(test, feature = "postgres"))]
mod postgres_tests;
