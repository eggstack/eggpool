//! Shared multi-instance coordination persistence.
//!
//! This module owns SQL, row mapping, and transaction boundaries for shared
//! leases, permits, buckets, throttles, and visibility revisions.

use crate::db::connection::SessionLockKey;
use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::sql;
use crate::db::sql::{OptionalExtension, params};
use crate::db::{Database, DatabaseError};
use crate::quota::{AccountQuota, PersistedWindowSnapshot, QuotaPolicy};
use crate::registration::ThrottleVerdict;
use crate::request::admission_fairness::AdmissionFairnessPolicy;
use crate::request::resource_budget::RawBodyBudgetRefusal;
use crate::request::{AdmissionFairnessDecision, TokenRateDecision};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoordinationOperation {
    RenewNodeLease,
    PruneExpired,
    AdmitFairness,
    CertifyFairness,
    ReserveRawBody,
    GrowRawBody,
    ReleaseRawBody,
    TryReserveQuota,
    ReleaseQuotaPermits,
    TryAcquireCapacity,
    ReleaseCapacity,
    AcquireLeader,
    RenewLeader,
    VerifyLeader,
    ReleaseLeader,
    RenewCapacity,
    MarkVisibilityChanged,
    RecordFlushEvent,
    CheckRegistrationThrottle,
    LoginAllowed,
    RecordLoginFailure,
    ClearLoginFailures,
    PersonalTokenAllowed,
    RecordPersonalTokenFailure,
}

impl CoordinationOperation {
    pub(crate) const ALL: &'static [Self] = &[
        Self::RenewNodeLease,
        Self::PruneExpired,
        Self::AdmitFairness,
        Self::CertifyFairness,
        Self::ReserveRawBody,
        Self::GrowRawBody,
        Self::ReleaseRawBody,
        Self::TryReserveQuota,
        Self::ReleaseQuotaPermits,
        Self::TryAcquireCapacity,
        Self::ReleaseCapacity,
        Self::AcquireLeader,
        Self::RenewLeader,
        Self::VerifyLeader,
        Self::ReleaseLeader,
        Self::RenewCapacity,
        Self::MarkVisibilityChanged,
        Self::RecordFlushEvent,
        Self::CheckRegistrationThrottle,
        Self::LoginAllowed,
        Self::RecordLoginFailure,
        Self::ClearLoginFailures,
        Self::PersonalTokenAllowed,
        Self::RecordPersonalTokenFailure,
    ];
}

pub(crate) const fn coordination_operation_spec(operation: CoordinationOperation) -> OperationSpec {
    let name = match operation {
        CoordinationOperation::RenewNodeLease => "coordination.renew_node_lease",
        CoordinationOperation::PruneExpired => "coordination.prune_expired",
        CoordinationOperation::AdmitFairness => "coordination.admit_fairness",
        CoordinationOperation::CertifyFairness => "coordination.certify_fairness",
        CoordinationOperation::ReserveRawBody => "coordination.reserve_raw_body",
        CoordinationOperation::GrowRawBody => "coordination.grow_raw_body",
        CoordinationOperation::ReleaseRawBody => "coordination.release_raw_body",
        CoordinationOperation::TryReserveQuota => "coordination.try_reserve_quota",
        CoordinationOperation::ReleaseQuotaPermits => "coordination.release_quota_permits",
        CoordinationOperation::TryAcquireCapacity => "coordination.try_acquire_capacity",
        CoordinationOperation::ReleaseCapacity => "coordination.release_capacity",
        CoordinationOperation::AcquireLeader => "coordination.acquire_leader",
        CoordinationOperation::RenewLeader => "coordination.renew_leader",
        CoordinationOperation::VerifyLeader => "coordination.verify_leader",
        CoordinationOperation::ReleaseLeader => "coordination.release_leader",
        CoordinationOperation::RenewCapacity => "coordination.renew_capacity",
        CoordinationOperation::MarkVisibilityChanged => "coordination.mark_visibility_changed",
        CoordinationOperation::RecordFlushEvent => "coordination.record_flush_event",
        CoordinationOperation::CheckRegistrationThrottle => {
            "coordination.check_registration_throttle"
        }
        CoordinationOperation::LoginAllowed => "coordination.login_allowed",
        CoordinationOperation::RecordLoginFailure => "coordination.record_login_failure",
        CoordinationOperation::ClearLoginFailures => "coordination.clear_login_failures",
        CoordinationOperation::PersonalTokenAllowed => "coordination.personal_token_allowed",
        CoordinationOperation::RecordPersonalTokenFailure => {
            "coordination.record_personal_token_failure"
        }
    };
    if matches!(operation, CoordinationOperation::CertifyFairness) {
        return OperationSpec {
            name,
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        };
    }
    OperationSpec {
        name,
        kind: OperationKind::Command,
        concurrency: ConcurrencyRequirement::AtomicCommand {
            locking: LockingRequirement::SerializedTransaction,
            constraints: &[
                "lease checks, fencing, and coordination state changes share one serialized transaction",
            ],
        },
    }
}

const LEASE_LOST_DETAIL: &str = "shared coordination lease is no longer held";
const NODE_LEASE_TTL_SECONDS: f64 = 30.0;
const BUCKET_STALE_SECONDS: f64 = 120.0;
const FAIRNESS_WINDOW_SECONDS: f64 = 60.0;
const RAW_BODY_TTL_SECONDS: f64 = 300.0;
const QUOTA_RESERVATION_TTL_SECONDS: f64 = 24.0 * 60.0 * 60.0;
const FLUSH_EVENT_RETENTION_SECONDS: f64 = 7.0 * 24.0 * 60.0 * 60.0;
const NODE_LEASE_RETENTION_SECONDS: f64 = 24.0 * 60.0 * 60.0;

const FAIRNESS_PRINCIPAL_KIND: &str = "fairness:principal";
const FAIRNESS_GLOBAL_KIND: &str = "fairness:global";
const TOKEN_RATE_KIND: &str = "token-rate";
const REGISTRATION_THROTTLE_KIND: &str = "registration";
const LOGIN_ACCOUNT_KIND: &str = "login-account";
const LOGIN_IP_KIND: &str = "login-ip";
const PERSONAL_TOKEN_KIND: &str = "personal-token-ip";
const QUOTA_PERMIT_KIND: &str = "quota_reservation";
pub(crate) const CAPACITY_PRUNE_BATCH: i64 = 256;
/// Maximum expired coordination rows one prune tick deletes from a table.
const COORDINATION_PRUNE_BATCH: i64 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoordinationStoreError {
    Database,
    LeaseLost,
    Invalid,
}

#[derive(Debug)]
pub(crate) enum RawBodyGrowOutcome {
    Applied,
    Refused(RawBodyBudgetRefusal),
    LeaseLost,
}

pub(crate) struct QuotaReservationInput<'a> {
    pub(crate) node_id: &'a str,
    pub(crate) account_id: i64,
    pub(crate) account_name: &'a str,
    pub(crate) projected_tokens: i64,
    pub(crate) projected_cost_microdollars: i64,
    pub(crate) weight: f64,
    pub(crate) policy: QuotaPolicy,
}

#[derive(Clone, Copy)]
pub(crate) struct LoginThrottlePolicy {
    pub(crate) account_limit: i64,
    pub(crate) ip_limit: i64,
    pub(crate) window_seconds: f64,
    pub(crate) bucket_limit: usize,
}

/// One requested cap key for an atomic shared capacity permit set.
pub(crate) struct CapacityAcquireKey {
    pub(crate) cap_kind: String,
    pub(crate) cap_key: String,
    pub(crate) slots: i64,
    pub(crate) limit: i64,
}

/// One committed shared capacity permit row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CapacityPermitRecord {
    pub(crate) permit_id: i64,
    pub(crate) cap_kind: String,
    pub(crate) cap_key: String,
    pub(crate) slots: i64,
    pub(crate) expires_at: f64,
}

/// The committed permit set and the node epoch that fences it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CapacityAcquireOutcome {
    pub(crate) node_epoch: i64,
    pub(crate) permits: Vec<CapacityPermitRecord>,
}

fn map_database_error(error: DatabaseError) -> CoordinationStoreError {
    match &error {
        DatabaseError::LeaseLost => CoordinationStoreError::LeaseLost,
        DatabaseError::Query { source, .. }
            if matches!(
                source.as_ref(),
                sql::Error::Backend { detail } if detail == LEASE_LOST_DETAIL
            ) =>
        {
            CoordinationStoreError::LeaseLost
        }
        _ => CoordinationStoreError::Database,
    }
}

fn lease_lost_error() -> sql::Error {
    sql::Error::Backend {
        detail: LEASE_LOST_DETAIL.to_owned(),
    }
}

fn database_now(connection: &mut sql::Connection<'_>) -> Result<f64, sql::Error> {
    let query = if connection.is_postgres() {
        "SELECT CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)"
    } else {
        "SELECT CAST(unixepoch('now', 'subsec') AS DOUBLE PRECISION)"
    };
    connection.query_row(query, params![], |row| row.get(0))
}

/// The leader epoch and lease identity a durable task effect must prove.
#[derive(Debug, Clone)]
pub(crate) struct LeaderFence {
    node_id: String,
    task_kind: String,
    epoch: i64,
}

impl LeaderFence {
    pub(crate) fn new(node_id: String, task_kind: String, epoch: i64) -> Self {
        Self {
            node_id,
            task_kind,
            epoch,
        }
    }

    pub(crate) fn epoch(&self) -> i64 {
        self.epoch
    }

    pub(crate) fn task_kind(&self) -> &str {
        &self.task_kind
    }

    pub(crate) fn verify(&self, connection: &mut sql::Connection<'_>) -> Result<(), sql::Error> {
        verify_leader_tx(connection, &self.node_id, &self.task_kind, self.epoch)
    }
}

fn verify_leader_tx(
    connection: &mut sql::Connection<'_>,
    node_id: &str,
    task_kind: &str,
    epoch: i64,
) -> Result<(), sql::Error> {
    let now = database_now(connection)?;
    let lock = connection.row_lock_clause();
    let query = format!(
        "SELECT holder_id, fencing_epoch, expires_at FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = ?1{lock}"
    );
    let existing = connection
        .query_row(&query, params![task_kind], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, f64>(2)?,
            ))
        })
        .optional()?;
    match existing {
        Some((holder, current_epoch, expires_at))
            if holder == node_id && current_epoch == epoch && expires_at > now =>
        {
            Ok(())
        }
        _ => Err(lease_lost_error()),
    }
}

const FAIRNESS_NAMESPACE: &str = "fairness";
const RAW_BODY_NAMESPACE: &str = "raw-body";
const LOGIN_ACCOUNT_THROTTLE_NAMESPACE: &str = "throttle-login-account";
const LOGIN_IP_THROTTLE_NAMESPACE: &str = "throttle-login-ip";
const PERSONAL_TOKEN_THROTTLE_NAMESPACE: &str = "throttle-personal-token";
const REGISTRATION_THROTTLE_NAMESPACE: &str = "throttle-registration";
const LOGIN_BUCKET_THROTTLE_NAMESPACE: &str = "throttle-login-bucket";
const REGISTRATION_BUCKET_THROTTLE_NAMESPACE: &str = "throttle-registration-bucket";

fn node_lock_key(node_id: &str) -> String {
    format!("eggpool:node:{node_id}")
}

fn quota_lock_key(account_id: i64) -> String {
    format!("eggpool:quota:{account_id}")
}

fn capacity_lock_key(cap_kind: &str, cap_key: &str) -> String {
    format!("eggpool:capacity:{cap_kind}:{cap_key}")
}

/// Derive one hashed, namespace-scoped advisory lock key for a subject key.
/// The namespace is part of both the printable key and the hash input so
/// fairness, raw-body, and future throttle namespaces cannot collide.
fn scoped_subject_lock_key(namespace: &str, subject: &str) -> String {
    format!(
        "eggpool:{namespace}:{}",
        crate::coordination::hash_key(namespace, subject)
    )
}

fn namespace_gate_key(namespace: &str) -> String {
    format!("eggpool:{namespace}:namespace-gate")
}

fn fairness_global_lock_key() -> String {
    scoped_subject_lock_key(FAIRNESS_NAMESPACE, "global")
}

fn fairness_principal_lock_key(principal_key: &str) -> String {
    scoped_subject_lock_key(FAIRNESS_NAMESPACE, principal_key)
}

fn fairness_namespace_gate_key() -> String {
    namespace_gate_key(FAIRNESS_NAMESPACE)
}

fn raw_body_principal_lock_key(principal_key: &str) -> String {
    scoped_subject_lock_key(RAW_BODY_NAMESPACE, principal_key)
}

fn raw_body_namespace_gate_key() -> String {
    namespace_gate_key(RAW_BODY_NAMESPACE)
}

fn login_account_throttle_lock_key(subject: &str) -> String {
    scoped_subject_lock_key(LOGIN_ACCOUNT_THROTTLE_NAMESPACE, subject)
}

fn login_ip_throttle_lock_key(subject: &str) -> String {
    scoped_subject_lock_key(LOGIN_IP_THROTTLE_NAMESPACE, subject)
}

fn personal_token_throttle_lock_key(subject: &str) -> String {
    scoped_subject_lock_key(PERSONAL_TOKEN_THROTTLE_NAMESPACE, subject)
}

fn registration_throttle_lock_key(subject: &str) -> String {
    scoped_subject_lock_key(REGISTRATION_THROTTLE_NAMESPACE, subject)
}

fn login_bucket_throttle_gate_key() -> String {
    namespace_gate_key(LOGIN_BUCKET_THROTTLE_NAMESPACE)
}

fn registration_bucket_throttle_gate_key() -> String {
    namespace_gate_key(REGISTRATION_BUCKET_THROTTLE_NAMESPACE)
}

fn token_rate_lock_key(key: &str) -> String {
    format!("eggpool:token-rate:{key}")
}

/// Build the canonical sorted, deduplicated session pre-lock set: the shared
/// node fence key followed by every scoped key this operation may need.
fn keyed_session_locks(
    node_id: &str,
    keys: impl IntoIterator<Item = SessionLockKey>,
) -> Vec<SessionLockKey> {
    let mut locks = Vec::new();
    locks.push(SessionLockKey::shared(node_lock_key(node_id)));
    locks.extend(keys);
    crate::db::connection::normalize_session_lock_keys(locks)
}

/// Replay in-transaction reentrant usage locks in canonical key order. Every
/// key in the slice was already acquired as a session lock before BEGIN, so
/// these calls only defend the transaction body and never wait on new state.
fn lock_session_keys_reentrant(
    connection: &mut sql::Connection<'_>,
    keys: &[String],
) -> Result<(), sql::Error> {
    let mut ordered = keys.iter().map(String::as_str).collect::<Vec<_>>();
    ordered.sort_unstable();
    ordered.dedup();
    for key in ordered {
        advisory_lock(connection, key)?;
    }
    Ok(())
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn fairness_principal_lock_key_for_test(principal_key: &str) -> String {
    fairness_principal_lock_key(principal_key)
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn fairness_global_lock_key_for_test() -> String {
    fairness_global_lock_key()
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn raw_body_principal_lock_key_for_test(principal_key: &str) -> String {
    raw_body_principal_lock_key(principal_key)
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn fairness_namespace_gate_key_for_test() -> String {
    fairness_namespace_gate_key()
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn raw_body_namespace_gate_key_for_test() -> String {
    raw_body_namespace_gate_key()
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn login_account_throttle_lock_key_for_test(subject: &str) -> String {
    login_account_throttle_lock_key(subject)
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn login_ip_throttle_lock_key_for_test(subject: &str) -> String {
    login_ip_throttle_lock_key(subject)
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn personal_token_throttle_lock_key_for_test(subject: &str) -> String {
    personal_token_throttle_lock_key(subject)
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn registration_throttle_lock_key_for_test(subject: &str) -> String {
    registration_throttle_lock_key(subject)
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn login_bucket_throttle_gate_key_for_test() -> String {
    login_bucket_throttle_gate_key()
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) fn registration_bucket_throttle_gate_key_for_test() -> String {
    registration_bucket_throttle_gate_key()
}

/// Session advisory keys a capacity acquisition pre-locks before BEGIN. The
/// shared node key is included because the transaction verifies the live node
/// lease, so the session pre-lock inventory matches the transaction's lock
/// work; every capacity key stays exclusive.
fn capacity_session_locks(node_id: &str, keys: &[CapacityAcquireKey]) -> Vec<SessionLockKey> {
    let mut locks = Vec::with_capacity(keys.len() + 1);
    locks.push(SessionLockKey::shared(node_lock_key(node_id)));
    locks.extend(
        keys.iter()
            .map(|key| SessionLockKey::exclusive(capacity_lock_key(&key.cap_kind, &key.cap_key))),
    );
    locks
}

fn leader_lock_key(task_kind: &str) -> String {
    format!("eggpool:leader:{task_kind}")
}

fn advisory_lock(connection: &mut sql::Connection<'_>, key: &str) -> Result<(), sql::Error> {
    connection.query_row(
        "SELECT pg_advisory_xact_lock(hashtextextended(?1, 0))",
        params![key],
        |_| Ok(()),
    )
}

fn ensure_node_lease_tx(
    connection: &mut sql::Connection<'_>,
    node_id: &str,
    now: f64,
) -> Result<i64, sql::Error> {
    advisory_lock(connection, &node_lock_key(node_id))?;
    let existing = load_lease_tx(connection, "node", node_id)?;
    match existing {
        None => {
            connection.execute(
                "INSERT INTO coordination_leases (lease_kind, lease_key, holder_id, fencing_epoch, expires_at, updated_at) VALUES ('node', ?1, ?1, 1, ?2, ?3)",
                params![node_id, now + NODE_LEASE_TTL_SECONDS, now],
            )?;
            Ok(1)
        }
        Some((holder, epoch, expires_at)) => {
            if holder != node_id {
                return Err(sql::Error::Backend {
                    detail: "node lease holder mismatch".to_owned(),
                });
            }
            if expires_at <= now {
                let next = epoch.saturating_add(1);
                connection.execute(
                    "UPDATE coordination_leases SET fencing_epoch = ?2, expires_at = ?3, updated_at = ?4 WHERE lease_kind = 'node' AND lease_key = ?1",
                    params![node_id, next, now + NODE_LEASE_TTL_SECONDS, now],
                )?;
                connection.execute(
                    "DELETE FROM coordination_capacity_permits WHERE node_id = ?1 AND node_epoch < ?2",
                    params![node_id, next],
                )?;
                connection.execute(
                    "DELETE FROM coordination_raw_body_reservations WHERE node_id = ?1 AND node_epoch < ?2",
                    params![node_id, next],
                )?;
                Ok(next)
            } else {
                connection.execute(
                    "UPDATE coordination_leases SET expires_at = ?2, updated_at = ?3 WHERE lease_kind = 'node' AND lease_key = ?1",
                    params![node_id, now + NODE_LEASE_TTL_SECONDS, now],
                )?;
                Ok(epoch)
            }
        }
    }
}

/// Read-only active-node-lease lookup: loads holder, fencing epoch, expiry,
/// and database time in one query. Returns `None` when the lease is missing,
/// expired, held by another node, or does not match the expected epoch.
fn active_node_lease_tx(
    connection: &mut sql::Connection<'_>,
    node_id: &str,
    expected_epoch: Option<i64>,
) -> Result<Option<(i64, f64)>, sql::Error> {
    let now_expression = if connection.is_postgres() {
        "CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)"
    } else {
        "CAST(unixepoch('now', 'subsec') AS DOUBLE PRECISION)"
    };
    let query = format!(
        "SELECT holder_id, fencing_epoch, expires_at, {now_expression} FROM coordination_leases WHERE lease_kind = 'node' AND lease_key = ?1"
    );
    let existing = connection
        .query_row(&query, params![node_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
            ))
        })
        .optional()?;
    Ok(match existing {
        Some((holder, epoch, expires_at, now))
            if holder == node_id
                && expires_at > now
                && expected_epoch.is_none_or(|expected| epoch == expected) =>
        {
            Some((epoch, now))
        }
        _ => None,
    })
}

fn verify_active_node_lease_tx(
    connection: &mut sql::Connection<'_>,
    node_id: &str,
    expected_epoch: Option<i64>,
) -> Result<(i64, f64), sql::Error> {
    active_node_lease_tx(connection, node_id, expected_epoch)?.ok_or_else(lease_lost_error)
}

fn load_lease_tx(
    connection: &mut sql::Connection<'_>,
    lease_kind: &str,
    lease_key: &str,
) -> Result<Option<(String, i64, f64)>, sql::Error> {
    connection.query_row(
        "SELECT holder_id, fencing_epoch, expires_at FROM coordination_leases WHERE lease_kind = ?1 AND lease_key = ?2",
        params![lease_kind, lease_key],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
}

pub(crate) async fn renew_node_lease(
    database: &Database,
    node_id: &str,
) -> Result<(), CoordinationStoreError> {
    let node_id = node_id.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.renew_node_lease",
            vec![SessionLockKey::exclusive(node_lock_key(&node_id))],
            move |connection| {
                let now = database_now(connection)?;
                ensure_node_lease_tx(connection, &node_id, now)?;
                Ok(())
            },
        )
        .await
        .map_err(map_database_error)
}

pub(crate) async fn prune_expired(database: &Database) -> Result<i64, CoordinationStoreError> {
    database
        .sql_coordination_transaction_by_name(
            "coordination.prune_expired",
            Vec::new(),
            move |connection| {
            let now = database_now(connection)?;
            // Every table drains one bounded batch per tick so maintenance can
            // never hold one unbounded delete under public traffic.
            connection.execute(
                "DELETE FROM coordination_buckets WHERE (bucket_kind, bucket_key) IN (SELECT bucket_kind, bucket_key FROM coordination_buckets WHERE expires_at <= ?1 ORDER BY expires_at, bucket_kind, bucket_key LIMIT ?2)",
                params![now, COORDINATION_PRUNE_BATCH],
            )?;
            connection.execute(
                "DELETE FROM coordination_throttles WHERE (throttle_kind, throttle_key) IN (SELECT throttle_kind, throttle_key FROM coordination_throttles WHERE expires_at <= ?1 ORDER BY expires_at, throttle_kind, throttle_key LIMIT ?2)",
                params![now, COORDINATION_PRUNE_BATCH],
            )?;
            let capacity_removed = connection.execute(
                "DELETE FROM coordination_capacity_permits WHERE permit_id IN (SELECT p.permit_id FROM coordination_capacity_permits p WHERE p.expires_at <= ?1 OR NOT EXISTS (SELECT 1 FROM coordination_leases l WHERE l.lease_kind = 'node' AND l.lease_key = p.node_id AND l.fencing_epoch = p.node_epoch AND l.expires_at > ?1) ORDER BY p.permit_id LIMIT ?2)",
                params![now, CAPACITY_PRUNE_BATCH],
            )?;
            connection.execute(
                "DELETE FROM coordination_raw_body_reservations WHERE reservation_id IN (SELECT reservation_id FROM coordination_raw_body_reservations WHERE expires_at <= ?1 ORDER BY reservation_id LIMIT ?2)",
                params![now, COORDINATION_PRUNE_BATCH],
            )?;
            connection.execute(
                "DELETE FROM coordination_flush_events WHERE event_id IN (SELECT event_id FROM coordination_flush_events WHERE created_at <= ?1 ORDER BY event_id LIMIT ?2)",
                params![now - FLUSH_EVENT_RETENTION_SECONDS, COORDINATION_PRUNE_BATCH],
            )?;
            connection.execute(
                "DELETE FROM coordination_leases WHERE (lease_kind, lease_key) IN (SELECT lease_kind, lease_key FROM coordination_leases WHERE lease_kind = 'node' AND expires_at <= ?1 ORDER BY lease_key LIMIT ?2)",
                params![now - NODE_LEASE_RETENTION_SECONDS, COORDINATION_PRUNE_BATCH],
            )?;
            Ok(i64::try_from(capacity_removed).unwrap_or(i64::MAX))
        })
        .await
        .map_err(map_database_error)
}

enum FairnessAttempt {
    Decision(AdmissionFairnessDecision),
    NeedsNamespaceGate,
}

async fn admit_fairness_attempt(
    database: &Database,
    node_id: &str,
    policy: AdmissionFairnessPolicy,
    principal_key: Option<&str>,
    gate_prelocked: bool,
) -> Result<FairnessAttempt, DatabaseError> {
    let mut extra_locks = Vec::new();
    if policy.global_requests_per_minute.is_some() {
        extra_locks.push(SessionLockKey::exclusive(fairness_global_lock_key()));
    }
    if let Some(key) = principal_key
        && policy.requests_per_minute_per_principal.is_some()
    {
        extra_locks.push(SessionLockKey::exclusive(fairness_principal_lock_key(key)));
    }
    if gate_prelocked {
        extra_locks.push(SessionLockKey::exclusive(fairness_namespace_gate_key()));
    }
    let session_locks = keyed_session_locks(node_id, extra_locks);
    let node_id = node_id.to_owned();
    let principal_key = principal_key.map(str::to_owned);
    database
        .sql_coordination_transaction_by_name(
            "coordination.admit_fairness",
            session_locks,
            move |connection| {
                admit_fairness_tx(
                    connection,
                    &node_id,
                    policy,
                    principal_key.as_deref(),
                    gate_prelocked,
                )
            },
        )
        .await
}

pub(crate) async fn admit_fairness(
    database: &Database,
    node_id: &str,
    policy: AdmissionFairnessPolicy,
    principal_key: Option<&str>,
) -> Result<AdmissionFairnessDecision, CoordinationStoreError> {
    match admit_fairness_attempt(database, node_id, policy, principal_key, false)
        .await
        .map_err(map_database_error)?
    {
        FairnessAttempt::Decision(decision) => Ok(decision),
        FairnessAttempt::NeedsNamespaceGate => {
            match admit_fairness_attempt(database, node_id, policy, principal_key, true)
                .await
                .map_err(map_database_error)?
            {
                FairnessAttempt::Decision(decision) => Ok(decision),
                FairnessAttempt::NeedsNamespaceGate => Err(CoordinationStoreError::Invalid),
            }
        }
    }
}

/// Certify a possible global fairness refusal without consuming tokens or
/// mutating any bucket row.
///
/// This mirrors the process-local `certify_global_refusal` conservative
/// conditions over one snapshot read: it answers only when the global bucket
/// is the first possible refusal for every identity and member-rate shape, and
/// falls back to the consuming admission decision otherwise.
pub(crate) async fn certify_fairness_global_refusal(
    database: &Database,
    node_id: &str,
    policy: AdmissionFairnessPolicy,
) -> Result<Option<AdmissionFairnessDecision>, CoordinationStoreError> {
    if policy.global_requests_per_minute.is_none()
        || policy.global_requests_per_minute == Some(0)
        || policy.requests_per_minute_per_principal == Some(0)
    {
        return Ok(None);
    }
    let node_id = node_id.to_owned();
    database
        .sql_snapshot_by_name(
            "coordination.certify_fairness",
            move |connection| {
                let (_, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
                let global_bucket = bucket_row(connection, FAIRNESS_GLOBAL_KIND, "global", now)?;
                let (live_principal_count, min_principal_tokens): (i64, Option<f64>) =
                    connection.query_row(
                        "SELECT COUNT(*), MIN(tokens) FROM coordination_buckets WHERE bucket_kind = ?1 AND expires_at > ?2",
                        params![FAIRNESS_PRINCIPAL_KIND, now],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )?;
                Ok(certify_global_refusal_decision(
                    policy,
                    global_bucket,
                    live_principal_count,
                    min_principal_tokens,
                    now,
                ))
            },
        )
        .await
        .map_err(map_database_error)
}

enum RawBodyReserveAttempt {
    Complete(Result<Option<(i64, i64)>, RawBodyBudgetRefusal>),
    NeedsCapacityGate,
}

struct RawBodyReserveTx<'a> {
    node_id: &'a str,
    principal_key: &'a str,
    principal_lock_key: &'a str,
    amount: i64,
    ceiling: usize,
    max_tracked: usize,
    gate_prelocked: bool,
}

fn reserve_raw_body_tx(
    connection: &mut sql::Connection<'_>,
    request: RawBodyReserveTx<'_>,
) -> Result<RawBodyReserveAttempt, sql::Error> {
    let RawBodyReserveTx {
        node_id,
        principal_key,
        principal_lock_key,
        amount,
        ceiling,
        max_tracked,
        gate_prelocked,
    } = request;
    let (epoch, now) = verify_active_node_lease_tx(connection, node_id, None)?;
    let mut reentrant = vec![principal_lock_key.to_owned()];
    if gate_prelocked {
        reentrant.push(raw_body_namespace_gate_key());
    }
    lock_session_keys_reentrant(connection, &reentrant)?;
    let current = principal_bytes(connection, principal_key, now)?;
    let next = current
        .checked_add(amount)
        .ok_or_else(|| sql::Error::Backend {
            detail: "raw body reservation overflow".to_owned(),
        })?;
    let ceiling_i64 = i64::try_from(ceiling).map_err(|_| sql::Error::Backend {
        detail: "raw body ceiling out of range".to_owned(),
    })?;
    if next > ceiling_i64 {
        return Ok(RawBodyReserveAttempt::Complete(Err(
            RawBodyBudgetRefusal::Principal,
        )));
    }
    let exists: Option<i64> = connection
        .query_row(
            "SELECT reservation_id FROM coordination_raw_body_reservations WHERE principal_key = ?1 AND expires_at > ?2 LIMIT 1",
            params![principal_key, now],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        if !gate_prelocked {
            return Ok(RawBodyReserveAttempt::NeedsCapacityGate);
        }
        let count: i64 = connection.query_row(
            "SELECT COUNT(DISTINCT principal_key) FROM coordination_raw_body_reservations WHERE expires_at > ?1",
            params![now],
            |row| row.get(0),
        )?;
        if usize::try_from(count).unwrap_or(usize::MAX) >= max_tracked {
            return Ok(RawBodyReserveAttempt::Complete(Err(
                RawBodyBudgetRefusal::PrincipalKeyCapacity,
            )));
        }
    }
    connection.execute(
        "INSERT INTO coordination_raw_body_reservations (principal_key, node_id, node_epoch, bytes, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![principal_key, node_id, epoch, amount, now, now + RAW_BODY_TTL_SECONDS],
    )?;
    let id = connection.last_insert_rowid()?;
    Ok(RawBodyReserveAttempt::Complete(Ok(Some((id, epoch)))))
}

async fn reserve_raw_body_attempt(
    database: &Database,
    node_id: &str,
    principal_key: &str,
    amount: i64,
    ceiling: usize,
    max_tracked: usize,
    gate_prelocked: bool,
) -> Result<RawBodyReserveAttempt, DatabaseError> {
    let principal_lock_key = raw_body_principal_lock_key(principal_key);
    let mut extra_locks = vec![SessionLockKey::exclusive(principal_lock_key.clone())];
    if gate_prelocked {
        extra_locks.push(SessionLockKey::exclusive(raw_body_namespace_gate_key()));
    }
    let session_locks = keyed_session_locks(node_id, extra_locks);
    let node_id = node_id.to_owned();
    let principal_key = principal_key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.reserve_raw_body",
            session_locks,
            move |connection| {
                reserve_raw_body_tx(
                    connection,
                    RawBodyReserveTx {
                        node_id: node_id.as_str(),
                        principal_key: principal_key.as_str(),
                        principal_lock_key: principal_lock_key.as_str(),
                        amount,
                        ceiling,
                        max_tracked,
                        gate_prelocked,
                    },
                )
            },
        )
        .await
}

pub(crate) async fn reserve_raw_body(
    database: &Database,
    node_id: &str,
    principal_key: &str,
    amount: i64,
    ceiling: usize,
    max_tracked: usize,
) -> Result<Result<Option<(i64, i64)>, RawBodyBudgetRefusal>, CoordinationStoreError> {
    match reserve_raw_body_attempt(
        database,
        node_id,
        principal_key,
        amount,
        ceiling,
        max_tracked,
        false,
    )
    .await
    .map_err(map_database_error)?
    {
        RawBodyReserveAttempt::Complete(outcome) => Ok(outcome),
        RawBodyReserveAttempt::NeedsCapacityGate => match reserve_raw_body_attempt(
            database,
            node_id,
            principal_key,
            amount,
            ceiling,
            max_tracked,
            true,
        )
        .await
        .map_err(map_database_error)?
        {
            RawBodyReserveAttempt::Complete(outcome) => Ok(outcome),
            RawBodyReserveAttempt::NeedsCapacityGate => Err(CoordinationStoreError::Invalid),
        },
    }
}

pub(crate) async fn grow_raw_body(
    database: &Database,
    node_id: &str,
    reservation_id: i64,
    node_epoch: i64,
    additional: i64,
    ceiling: usize,
) -> Result<RawBodyGrowOutcome, CoordinationStoreError> {
    let lookup_node_id = node_id.to_owned();
    let principal_key = database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT principal_key FROM coordination_raw_body_reservations WHERE reservation_id = ?1 AND node_id = ?2",
                    params![reservation_id, lookup_node_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
        })
        .await
        .map_err(map_database_error)?;
    let Some(principal_key) = principal_key else {
        return Ok(RawBodyGrowOutcome::LeaseLost);
    };
    let node_id = node_id.to_owned();
    let principal_lock_key = raw_body_principal_lock_key(&principal_key);
    let session_locks = keyed_session_locks(
        &node_id,
        vec![SessionLockKey::exclusive(principal_lock_key.clone())],
    );
    database
        .sql_coordination_transaction_by_name(
            "coordination.grow_raw_body",
            session_locks,
            move |connection| {
                let Some((_, now)) =
                    active_node_lease_tx(connection, &node_id, Some(node_epoch))?
                else {
                    return Ok(RawBodyGrowOutcome::LeaseLost);
                };
                lock_session_keys_reentrant(
                    connection,
                    std::slice::from_ref(&principal_lock_key),
                )?;
                let row: Option<(String, i64, f64)> = connection
                    .query_row(
                        "SELECT principal_key, bytes, expires_at FROM coordination_raw_body_reservations WHERE reservation_id = ?1 AND node_id = ?2",
                        params![reservation_id, node_id],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )
                    .optional()?;
                let Some((row_principal_key, bytes, expires_at)) = row else {
                    return Ok(RawBodyGrowOutcome::LeaseLost);
                };
                if row_principal_key != principal_key || expires_at <= now {
                    return Ok(RawBodyGrowOutcome::LeaseLost);
                }
                let others: i64 = connection.query_row(
                    "SELECT CAST(COALESCE(SUM(bytes), 0) AS BIGINT) FROM coordination_raw_body_reservations WHERE principal_key = ?1 AND reservation_id <> ?2 AND expires_at > ?3",
                    params![principal_key.as_str(), reservation_id, now],
                    |row| row.get(0),
                )?;
                let next_bytes = bytes.checked_add(additional).ok_or_else(|| sql::Error::Backend {
                    detail: "raw body reservation overflow".to_owned(),
                })?;
                let total = others.checked_add(next_bytes).ok_or_else(|| sql::Error::Backend {
                    detail: "raw body reservation overflow".to_owned(),
                })?;
                let ceiling_i64 = i64::try_from(ceiling).map_err(|_| sql::Error::Backend {
                    detail: "raw body ceiling out of range".to_owned(),
                })?;
                if total > ceiling_i64 {
                    return Ok(RawBodyGrowOutcome::Refused(RawBodyBudgetRefusal::Principal));
                }
                connection.execute(
                    "UPDATE coordination_raw_body_reservations SET bytes = ?1, expires_at = ?2 WHERE reservation_id = ?3 AND node_id = ?4",
                    params![next_bytes, now + RAW_BODY_TTL_SECONDS, reservation_id, node_id],
                )?;
                Ok(RawBodyGrowOutcome::Applied)
            },
        )
        .await
        .map_err(map_database_error)
}

pub(crate) async fn release_raw_body(
    database: &Database,
    node_id: &str,
    reservation_id: i64,
) -> Result<(), CoordinationStoreError> {
    let node_id = node_id.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.release_raw_body",
            Vec::new(),
            move |connection| {
            connection.execute(
                "DELETE FROM coordination_raw_body_reservations WHERE reservation_id = ?1 AND node_id = ?2",
                params![reservation_id, node_id],
            )?;
            Ok(())
        })
        .await
        .map_err(map_database_error)
}

fn quota_permit_key(account_id: i64, dimension: &str) -> String {
    format!("account:{account_id}:{dimension}")
}

pub(crate) async fn try_reserve_quota(
    database: &Database,
    input: QuotaReservationInput<'_>,
) -> Result<Option<Vec<i64>>, CoordinationStoreError> {
    let QuotaReservationInput {
        node_id,
        account_id,
        account_name,
        projected_tokens,
        projected_cost_microdollars,
        weight,
        policy,
    } = input;
    let node_id = node_id.to_owned();
    let account_name = account_name.to_owned();
    let token_key = quota_permit_key(account_id, "tokens");
    let request_key = quota_permit_key(account_id, "requests");
    let cost_key = quota_permit_key(account_id, "cost");
    let projected_tokens = projected_tokens.max(0);
    let projected_cost_microdollars = projected_cost_microdollars.max(0);
    database
        .sql_coordination_transaction_by_name(
            "coordination.try_reserve_quota",
            vec![
                SessionLockKey::shared(node_lock_key(&node_id)),
                SessionLockKey::exclusive(quota_lock_key(account_id)),
            ],
            move |connection| {
            let (epoch, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
            advisory_lock(connection, &quota_lock_key(account_id))?;
            let snapshot =
                crate::db::domains::usage::query_account_usage_windows(connection, account_id, now.floor() as i64)?;
            let mut quota = AccountQuota::new(account_name.clone());
            quota.weight = weight;
            quota.policy = policy;
            quota.persisted_snapshot = Some(PersistedWindowSnapshot {
                account_id,
                cost_5h: snapshot.cost_5h,
                cost_7d: snapshot.cost_7d,
                cost_30d: snapshot.cost_30d,
                request_count_5h: snapshot.request_count_5h,
                request_count_7d: snapshot.request_count_7d,
                request_count_30d: snapshot.request_count_30d,
                token_count_5h: snapshot.token_count_5h,
                token_count_7d: snapshot.token_count_7d,
                token_count_30d: snapshot.token_count_30d,
                loaded_at: now,
            });
            quota.reserved_tokens = active_quota_slots(connection, QUOTA_PERMIT_KIND, &token_key, now)?;
            quota.reserved_requests = active_quota_slots(connection, QUOTA_PERMIT_KIND, &request_key, now)?;
            quota.reserved_cost = active_quota_slots(connection, QUOTA_PERMIT_KIND, &cost_key, now)?;
            if !quota.is_within_limits(now, projected_tokens) {
                return Ok(None);
            }
            let expires_at = now + QUOTA_RESERVATION_TTL_SECONDS;
            let mut permit_ids = Vec::with_capacity(3);
            for (cap_key, slots) in [
                (&token_key, projected_tokens),
                (&request_key, 1),
                (&cost_key, projected_cost_microdollars),
            ] {
                if slots <= 0 {
                    continue;
                }
                connection.execute(
                    "INSERT INTO coordination_capacity_permits (cap_kind, cap_key, node_id, node_epoch, slots, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![QUOTA_PERMIT_KIND, cap_key, node_id, epoch, slots, now, expires_at],
                )?;
                permit_ids.push(connection.last_insert_rowid()?);
            }
            Ok(Some(permit_ids))
        })
        .await
        .map_err(map_database_error)
}

fn active_quota_slots(
    connection: &mut sql::Connection<'_>,
    cap_kind: &str,
    cap_key: &str,
    now: f64,
) -> Result<i64, sql::Error> {
    connection.query_row(
        r#"SELECT CAST(COALESCE(SUM(p.slots), 0) AS BIGINT)
           FROM coordination_capacity_permits p
           JOIN coordination_leases l
             ON l.lease_kind = 'node'
            AND l.lease_key = p.node_id
            AND l.fencing_epoch = p.node_epoch
           WHERE p.cap_kind = ?1
             AND p.cap_key = ?2
             AND p.expires_at > ?3
             AND l.expires_at > ?3"#,
        params![cap_kind, cap_key, now],
        |row| row.get(0),
    )
}

fn capacity_kind_rank(cap_kind: &str) -> Option<u8> {
    match cap_kind {
        "provider" => Some(0),
        "provider_model" => Some(1),
        "account" => Some(2),
        _ => None,
    }
}

fn capacity_acquire_input_is_valid(keys: &[CapacityAcquireKey], ttl_seconds: f64) -> bool {
    if keys.is_empty() || !ttl_seconds.is_finite() || ttl_seconds <= 0.0 {
        return false;
    }
    let mut seen = std::collections::BTreeSet::new();
    keys.iter().all(|key| {
        capacity_kind_rank(&key.cap_kind).is_some()
            && !key.cap_key.trim().is_empty()
            && key.slots > 0
            && key.limit > 0
            && seen.insert((key.cap_kind.as_str(), key.cap_key.as_str()))
    })
}

fn capacity_active_slots(
    connection: &mut sql::Connection<'_>,
    cap_kind: &str,
    cap_key: &str,
    now: f64,
) -> Result<i64, sql::Error> {
    connection.query_row(
        r#"SELECT CAST(COALESCE(SUM(p.slots), 0) AS BIGINT)
           FROM coordination_capacity_permits p
           JOIN coordination_leases l
             ON l.lease_kind = 'node'
            AND l.lease_key = p.node_id
            AND l.fencing_epoch = p.node_epoch
           WHERE p.cap_kind = ?1
             AND p.cap_key = ?2
             AND p.expires_at > ?3
             AND l.expires_at > ?3"#,
        params![cap_kind, cap_key, now],
        |row| row.get(0),
    )
}

pub(crate) async fn release_quota_permits(
    database: &Database,
    node_id: &str,
    permit_ids: &[i64],
) -> Result<(), CoordinationStoreError> {
    if permit_ids.is_empty() {
        return Ok(());
    }
    let node_id = node_id.to_owned();
    let ids = permit_ids.to_vec();
    database
        .sql_coordination_transaction_by_name(
            "coordination.release_quota_permits",
            Vec::new(),
            move |connection| {
            for permit_id in &ids {
                connection.execute(
                    "DELETE FROM coordination_capacity_permits WHERE permit_id = ?1 AND node_id = ?2 AND cap_kind = ?3",
                    params![permit_id, node_id, QUOTA_PERMIT_KIND],
                )?;
            }
            Ok(())
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn acquire_capacity_permits(
    database: &Database,
    node_id: &str,
    keys: &[CapacityAcquireKey],
    ttl_seconds: f64,
) -> Result<Option<CapacityAcquireOutcome>, CoordinationStoreError> {
    if !capacity_acquire_input_is_valid(keys, ttl_seconds) {
        return Err(CoordinationStoreError::Invalid);
    }
    let mut ordered = keys
        .iter()
        .map(|key| CapacityAcquireKey {
            cap_kind: key.cap_kind.clone(),
            cap_key: key.cap_key.clone(),
            slots: key.slots,
            limit: key.limit,
        })
        .collect::<Vec<_>>();
    ordered.sort_by(|left, right| {
        capacity_kind_rank(&left.cap_kind)
            .cmp(&capacity_kind_rank(&right.cap_kind))
            .then_with(|| left.cap_key.cmp(&right.cap_key))
    });
    let session_locks = capacity_session_locks(node_id, &ordered);
    let node_id = node_id.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.try_acquire_capacity",
            session_locks,
            move |connection| {
            let (epoch, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
            for key in &ordered {
                advisory_lock(
                    connection,
                    &capacity_lock_key(&key.cap_kind, &key.cap_key),
                )?;
            }
            for key in &ordered {
                let used = capacity_active_slots(connection, &key.cap_kind, &key.cap_key, now)?;
                let next = used.checked_add(key.slots).ok_or_else(|| sql::Error::Backend {
                    detail: "capacity permit overflow".to_owned(),
                })?;
                if next > key.limit {
                    return Ok(None);
                }
            }
            let expires_at = now + ttl_seconds;
            let mut permits = Vec::with_capacity(ordered.len());
            for key in &ordered {
                connection.execute(
                    "INSERT INTO coordination_capacity_permits (cap_kind, cap_key, node_id, node_epoch, slots, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![&key.cap_kind, &key.cap_key, &node_id, epoch, key.slots, now, expires_at],
                )?;
                permits.push(CapacityPermitRecord {
                    permit_id: connection.last_insert_rowid()?,
                    cap_kind: key.cap_kind.clone(),
                    cap_key: key.cap_key.clone(),
                    slots: key.slots,
                    expires_at,
                });
            }
            Ok(Some(CapacityAcquireOutcome {
                node_epoch: epoch,
                permits,
            }))
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn release_capacity_permits(
    database: &Database,
    node_id: &str,
    node_epoch: i64,
    permit_ids: &[i64],
) -> Result<(), CoordinationStoreError> {
    if node_epoch <= 0 || permit_ids.is_empty() {
        return Ok(());
    }
    let node_id = node_id.to_owned();
    let permit_ids = permit_ids.to_vec();
    database
        .sql_coordination_transaction_by_name(
            "coordination.release_capacity",
            Vec::new(),
            move |connection| {
            for permit_id in &permit_ids {
                connection.execute(
                    "DELETE FROM coordination_capacity_permits WHERE permit_id = ?1 AND node_id = ?2 AND node_epoch = ?3",
                    params![permit_id, &node_id, node_epoch],
                )?;
            }
            Ok(())
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn acquire_leader(
    database: &Database,
    node_id: &str,
    task_kind: &str,
    ttl_seconds: f64,
) -> Result<Option<i64>, CoordinationStoreError> {
    let node_id = node_id.to_owned();
    let task_kind = task_kind.to_owned();
    let lock_key = leader_lock_key(&task_kind);
    database
        .sql_coordination_transaction_by_name(
            "coordination.acquire_leader",
            vec![SessionLockKey::exclusive(lock_key.clone())],
            move |connection| {
            let now = database_now(connection)?;
            advisory_lock(connection, &lock_key)?;
            let existing = load_lease_tx(connection, "leader", &task_kind)?;
            match existing {
                Some((holder, epoch, expires_at)) if holder == node_id && expires_at > now => {
                    connection.execute(
                        "UPDATE coordination_leases SET expires_at = ?4, updated_at = ?5 WHERE lease_kind = 'leader' AND lease_key = ?1 AND holder_id = ?2 AND fencing_epoch = ?3",
                        params![task_kind, node_id, epoch, now + ttl_seconds, now],
                    )?;
                    Ok(Some(epoch))
                }
                Some((_holder, _epoch, expires_at)) if expires_at > now => Ok(None),
                Some((_holder, epoch, _expires_at)) => {
                    let next = epoch.saturating_add(1);
                    connection.execute(
                        "UPDATE coordination_leases SET holder_id = ?2, fencing_epoch = ?3, expires_at = ?4, updated_at = ?5 WHERE lease_kind = 'leader' AND lease_key = ?1",
                        params![task_kind, node_id, next, now + ttl_seconds, now],
                    )?;
                    Ok(Some(next))
                }
                None => {
                    connection.execute(
                        "INSERT INTO coordination_leases (lease_kind, lease_key, holder_id, fencing_epoch, expires_at, updated_at) VALUES ('leader', ?1, ?2, 1, ?3, ?4)",
                        params![task_kind, node_id, now + ttl_seconds, now],
                    )?;
                    Ok(Some(1))
                }
            }
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn renew_leader(
    database: &Database,
    node_id: &str,
    task_kind: &str,
    epoch: i64,
    ttl_seconds: f64,
) -> Result<(), CoordinationStoreError> {
    let node_id = node_id.to_owned();
    let task_kind = task_kind.to_owned();
    let lock_key = leader_lock_key(&task_kind);
    database
        .sql_coordination_transaction_by_name(
            "coordination.renew_leader",
            vec![SessionLockKey::exclusive(lock_key.clone())],
            move |connection| {
            let now = database_now(connection)?;
            advisory_lock(connection, &lock_key)?;
            let existing = load_lease_tx(connection, "leader", &task_kind)?;
            match existing {
                Some((holder, current_epoch, expires_at))
                    if holder == node_id && current_epoch == epoch && expires_at > now =>
                {
                    connection.execute(
                        "UPDATE coordination_leases SET expires_at = ?4, updated_at = ?5 WHERE lease_kind = 'leader' AND lease_key = ?1 AND holder_id = ?2 AND fencing_epoch = ?3",
                        params![task_kind, node_id, epoch, now + ttl_seconds, now],
                    )?;
                    Ok(())
                }
                _ => Err(lease_lost_error()),
            }
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn verify_leader(
    database: &Database,
    node_id: &str,
    task_kind: &str,
    epoch: i64,
) -> Result<(), CoordinationStoreError> {
    let node_id = node_id.to_owned();
    let task_kind = task_kind.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.verify_leader",
            Vec::new(),
            move |connection| verify_leader_tx(connection, &node_id, &task_kind, epoch),
        )
        .await
        .map_err(map_database_error)
}

pub(crate) async fn release_leader(
    database: &Database,
    node_id: &str,
    task_kind: &str,
    epoch: i64,
) -> Result<(), CoordinationStoreError> {
    let node_id = node_id.to_owned();
    let task_kind = task_kind.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.release_leader",
            Vec::new(),
            move |connection| {
            connection.execute(
                "DELETE FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = ?1 AND holder_id = ?2 AND fencing_epoch = ?3",
                params![task_kind, node_id, epoch],
            )?;
            Ok(())
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn renew_capacity_permits(
    database: &Database,
    node_id: &str,
    node_epoch: i64,
    permit_ids: &[i64],
    ttl_seconds: f64,
) -> Result<(), CoordinationStoreError> {
    if permit_ids.is_empty() || node_epoch <= 0 || !ttl_seconds.is_finite() || ttl_seconds <= 0.0 {
        return Err(CoordinationStoreError::Invalid);
    }
    let node_id = node_id.to_owned();
    let permit_ids = permit_ids.to_vec();
    database
        .sql_coordination_transaction_by_name(
            "coordination.renew_capacity",
            Vec::new(),
            move |connection| {
            let now = database_now(connection)?;
            let expires_at = now + ttl_seconds;
            for permit_id in &permit_ids {
                let changed = connection.execute(
                    "UPDATE coordination_capacity_permits SET expires_at = ?1 WHERE permit_id = ?2 AND node_id = ?3 AND node_epoch = ?4 AND expires_at > ?5 AND EXISTS (SELECT 1 FROM coordination_leases l WHERE l.lease_kind = 'node' AND l.lease_key = ?3 AND l.fencing_epoch = ?4 AND l.expires_at > ?5)",
                    params![expires_at, permit_id, &node_id, node_epoch, now],
                )?;
                if changed == 0 {
                    return Err(lease_lost_error());
                }
            }
            Ok(())
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn visibility_revision(
    database: &Database,
    namespace: &str,
) -> Result<i64, CoordinationStoreError> {
    let namespace = namespace.to_owned();
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT COALESCE((SELECT revision FROM coordination_visibility WHERE namespace = ?1), 0)",
                params![namespace],
                |row| row.get(0),
            )
        })
        .await
        .map_err(map_database_error)
}

pub(crate) async fn mark_visibility_changed(
    database: &Database,
    namespace: &str,
) -> Result<i64, CoordinationStoreError> {
    let namespace = namespace.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.mark_visibility_changed",
            Vec::new(),
            move |connection| bump_visibility(connection, &namespace),
        )
        .await
        .map_err(map_database_error)
}

pub(crate) async fn record_flush_event(
    database: &Database,
    node_id: &str,
    event_kind: &str,
    event_key: &str,
) -> Result<bool, CoordinationStoreError> {
    let node_id = node_id.to_owned();
    let event_kind = event_kind.to_owned();
    let event_key = event_key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.record_flush_event",
            Vec::new(),
            move |connection| {
            let now = database_now(connection)?;
            let inserted = connection.execute(
                "INSERT INTO coordination_flush_events (node_id, event_kind, event_key, created_at) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(node_id, event_kind, event_key) DO NOTHING",
                params![node_id, event_kind, event_key, now],
            )?;
            Ok(inserted > 0)
        })
        .await
        .map_err(map_database_error)
}

enum ThrottleAttempt<T> {
    Complete(T),
    NeedsNamespaceGate,
}

async fn check_registration_throttle_attempt(
    database: &Database,
    node_id: &str,
    key: &str,
    limit: u32,
    window_seconds: f64,
    bucket_limit: usize,
    gate_prelocked: bool,
) -> Result<ThrottleAttempt<ThrottleVerdict>, DatabaseError> {
    let subject_lock = registration_throttle_lock_key(key);
    let gate_key = registration_bucket_throttle_gate_key();
    let mut extra_locks = vec![SessionLockKey::exclusive(subject_lock.clone())];
    if gate_prelocked {
        extra_locks.push(SessionLockKey::exclusive(gate_key.clone()));
    }
    let session_locks = keyed_session_locks(node_id, extra_locks);
    let node_id = node_id.to_owned();
    let key = key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.check_registration_throttle",
            session_locks,
            move |connection| {
                let (_, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
                let mut reentrant = vec![subject_lock.clone()];
                if gate_prelocked {
                    reentrant.push(gate_key.clone());
                }
                lock_session_keys_reentrant(connection, &reentrant)?;
                let existing: Option<i64> = connection
                    .query_row(
                        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2 AND expires_at > ?3",
                        params![REGISTRATION_THROTTLE_KIND, key, now],
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(attempts) = existing {
                    if attempts >= i64::from(limit) {
                        return Ok(ThrottleAttempt::Complete(ThrottleVerdict::Exceeded));
                    }
                    connection.execute(
                        "UPDATE coordination_throttles SET attempts = attempts + 1 WHERE throttle_kind = ?1 AND throttle_key = ?2",
                        params![REGISTRATION_THROTTLE_KIND, key],
                    )?;
                    return Ok(ThrottleAttempt::Complete(ThrottleVerdict::Admitted));
                }
                if !gate_prelocked {
                    return Ok(ThrottleAttempt::NeedsNamespaceGate);
                }
                let count: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = ?1 AND expires_at > ?2",
                    params![REGISTRATION_THROTTLE_KIND, now],
                    |row| row.get(0),
                )?;
                if usize::try_from(count).unwrap_or(usize::MAX) >= bucket_limit {
                    return Ok(ThrottleAttempt::Complete(ThrottleVerdict::AtCapacity));
                }
                connection.execute(
                    "DELETE FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2 AND expires_at <= ?3",
                    params![REGISTRATION_THROTTLE_KIND, key, now],
                )?;
                connection.execute(
                    "INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) VALUES (?1, ?2, 1, ?3, ?4)",
                    params![REGISTRATION_THROTTLE_KIND, key, now, now + window_seconds],
                )?;
                Ok(ThrottleAttempt::Complete(ThrottleVerdict::Admitted))
            },
        )
        .await
}

pub(crate) async fn check_registration_throttle(
    database: &Database,
    node_id: &str,
    key: &str,
    limit: u32,
    window_seconds: f64,
    bucket_limit: usize,
) -> Result<ThrottleVerdict, CoordinationStoreError> {
    match check_registration_throttle_attempt(
        database,
        node_id,
        key,
        limit,
        window_seconds,
        bucket_limit,
        false,
    )
    .await
    .map_err(map_database_error)?
    {
        ThrottleAttempt::Complete(verdict) => Ok(verdict),
        ThrottleAttempt::NeedsNamespaceGate => match check_registration_throttle_attempt(
            database,
            node_id,
            key,
            limit,
            window_seconds,
            bucket_limit,
            true,
        )
        .await
        .map_err(map_database_error)?
        {
            ThrottleAttempt::Complete(verdict) => Ok(verdict),
            ThrottleAttempt::NeedsNamespaceGate => Err(CoordinationStoreError::Invalid),
        },
    }
}

pub(crate) async fn login_allowed(
    database: &Database,
    node_id: &str,
    account_key: &str,
    ip_key: &str,
    account_limit: i64,
    ip_limit: i64,
) -> Result<bool, CoordinationStoreError> {
    let account_lock = login_account_throttle_lock_key(account_key);
    let ip_lock = login_ip_throttle_lock_key(ip_key);
    let session_locks = keyed_session_locks(
        node_id,
        vec![
            SessionLockKey::exclusive(account_lock.clone()),
            SessionLockKey::exclusive(ip_lock.clone()),
        ],
    );
    let node_id = node_id.to_owned();
    let account_key = account_key.to_owned();
    let ip_key = ip_key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.login_allowed",
            session_locks,
            move |connection| {
                let (_, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
                lock_session_keys_reentrant(connection, &[account_lock.clone(), ip_lock.clone()])?;
                let account = login_attempts(connection, LOGIN_ACCOUNT_KIND, &account_key, now)?;
                let ip = login_attempts(connection, LOGIN_IP_KIND, &ip_key, now)?;
                Ok(account.is_none_or(|attempts| attempts < account_limit)
                    && ip.is_none_or(|attempts| attempts < ip_limit))
            },
        )
        .await
        .map_err(map_database_error)
}

async fn record_login_failure_attempt(
    database: &Database,
    node_id: &str,
    account_key: &str,
    ip_key: &str,
    policy: LoginThrottlePolicy,
    gate_prelocked: bool,
) -> Result<ThrottleAttempt<()>, DatabaseError> {
    let LoginThrottlePolicy {
        account_limit,
        ip_limit,
        window_seconds,
        bucket_limit,
    } = policy;
    let account_lock = login_account_throttle_lock_key(account_key);
    let ip_lock = login_ip_throttle_lock_key(ip_key);
    let gate_key = login_bucket_throttle_gate_key();
    let mut extra_locks = vec![
        SessionLockKey::exclusive(account_lock.clone()),
        SessionLockKey::exclusive(ip_lock.clone()),
    ];
    if gate_prelocked {
        extra_locks.push(SessionLockKey::exclusive(gate_key.clone()));
    }
    let session_locks = keyed_session_locks(node_id, extra_locks);
    let node_id = node_id.to_owned();
    let account_key = account_key.to_owned();
    let ip_key = ip_key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.record_login_failure",
            session_locks,
            move |connection| {
                let (_, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
                let mut reentrant = vec![account_lock.clone(), ip_lock.clone()];
                if gate_prelocked {
                    reentrant.push(gate_key.clone());
                }
                lock_session_keys_reentrant(connection, &reentrant)?;
                let account_active =
                    login_bucket_is_active(connection, LOGIN_ACCOUNT_KIND, &account_key, now)?;
                let ip_active = login_bucket_is_active(connection, LOGIN_IP_KIND, &ip_key, now)?;
                if !(account_active && ip_active) && !gate_prelocked {
                    return Ok(ThrottleAttempt::NeedsNamespaceGate);
                }
                record_login_bucket(
                    connection,
                    LOGIN_ACCOUNT_KIND,
                    &account_key,
                    account_limit,
                    now,
                    window_seconds,
                    bucket_limit,
                )?;
                record_login_bucket(
                    connection,
                    LOGIN_IP_KIND,
                    &ip_key,
                    ip_limit,
                    now,
                    window_seconds,
                    bucket_limit,
                )?;
                Ok(ThrottleAttempt::Complete(()))
            },
        )
        .await
}

pub(crate) async fn record_login_failure(
    database: &Database,
    node_id: &str,
    account_key: &str,
    ip_key: &str,
    policy: LoginThrottlePolicy,
) -> Result<(), CoordinationStoreError> {
    match record_login_failure_attempt(database, node_id, account_key, ip_key, policy, false)
        .await
        .map_err(map_database_error)?
    {
        ThrottleAttempt::Complete(()) => Ok(()),
        ThrottleAttempt::NeedsNamespaceGate => {
            match record_login_failure_attempt(database, node_id, account_key, ip_key, policy, true)
                .await
                .map_err(map_database_error)?
            {
                ThrottleAttempt::Complete(()) => Ok(()),
                ThrottleAttempt::NeedsNamespaceGate => Err(CoordinationStoreError::Invalid),
            }
        }
    }
}

pub(crate) async fn clear_login_failures(
    database: &Database,
    node_id: &str,
    account_key: &str,
) -> Result<(), CoordinationStoreError> {
    let subject_lock = login_account_throttle_lock_key(account_key);
    let session_locks = keyed_session_locks(
        node_id,
        vec![SessionLockKey::exclusive(subject_lock.clone())],
    );
    let node_id = node_id.to_owned();
    let key = account_key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.clear_login_failures",
            session_locks,
            move |connection| {
                verify_active_node_lease_tx(connection, &node_id, None)?;
                lock_session_keys_reentrant(connection, std::slice::from_ref(&subject_lock))?;
                connection.execute(
                    "DELETE FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2",
                    params![LOGIN_ACCOUNT_KIND, key],
                )?;
                Ok(())
            },
        )
        .await
        .map_err(map_database_error)
}

pub(crate) async fn personal_token_allowed(
    database: &Database,
    node_id: &str,
    key: &str,
    limit: i64,
) -> Result<bool, CoordinationStoreError> {
    let subject_lock = personal_token_throttle_lock_key(key);
    let session_locks = keyed_session_locks(
        node_id,
        vec![SessionLockKey::exclusive(subject_lock.clone())],
    );
    let node_id = node_id.to_owned();
    let key = key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.personal_token_allowed",
            session_locks,
            move |connection| {
                let (_, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
                lock_session_keys_reentrant(connection, std::slice::from_ref(&subject_lock))?;
                let attempts = login_attempts(connection, PERSONAL_TOKEN_KIND, &key, now)?;
                Ok(attempts.is_none_or(|attempts| attempts < limit))
            },
        )
        .await
        .map_err(map_database_error)
}

async fn record_personal_token_failure_attempt(
    database: &Database,
    node_id: &str,
    key: &str,
    limit: i64,
    window_seconds: f64,
    bucket_limit: usize,
    gate_prelocked: bool,
) -> Result<ThrottleAttempt<()>, DatabaseError> {
    let subject_lock = personal_token_throttle_lock_key(key);
    let gate_key = login_bucket_throttle_gate_key();
    let mut extra_locks = vec![SessionLockKey::exclusive(subject_lock.clone())];
    if gate_prelocked {
        extra_locks.push(SessionLockKey::exclusive(gate_key.clone()));
    }
    let session_locks = keyed_session_locks(node_id, extra_locks);
    let node_id = node_id.to_owned();
    let key = key.to_owned();
    database
        .sql_coordination_transaction_by_name(
            "coordination.record_personal_token_failure",
            session_locks,
            move |connection| {
                let (_, now) = verify_active_node_lease_tx(connection, &node_id, None)?;
                let mut reentrant = vec![subject_lock.clone()];
                if gate_prelocked {
                    reentrant.push(gate_key.clone());
                }
                lock_session_keys_reentrant(connection, &reentrant)?;
                if !login_bucket_is_active(connection, PERSONAL_TOKEN_KIND, &key, now)?
                    && !gate_prelocked
                {
                    return Ok(ThrottleAttempt::NeedsNamespaceGate);
                }
                record_login_bucket(
                    connection,
                    PERSONAL_TOKEN_KIND,
                    &key,
                    limit,
                    now,
                    window_seconds,
                    bucket_limit,
                )?;
                Ok(ThrottleAttempt::Complete(()))
            },
        )
        .await
}

pub(crate) async fn record_personal_token_failure(
    database: &Database,
    node_id: &str,
    key: &str,
    limit: i64,
    window_seconds: f64,
    bucket_limit: usize,
) -> Result<(), CoordinationStoreError> {
    match record_personal_token_failure_attempt(
        database,
        node_id,
        key,
        limit,
        window_seconds,
        bucket_limit,
        false,
    )
    .await
    .map_err(map_database_error)?
    {
        ThrottleAttempt::Complete(()) => Ok(()),
        ThrottleAttempt::NeedsNamespaceGate => match record_personal_token_failure_attempt(
            database,
            node_id,
            key,
            limit,
            window_seconds,
            bucket_limit,
            true,
        )
        .await
        .map_err(map_database_error)?
        {
            ThrottleAttempt::Complete(()) => Ok(()),
            ThrottleAttempt::NeedsNamespaceGate => Err(CoordinationStoreError::Invalid),
        },
    }
}

fn refill_tokens(
    tokens: f64,
    capacity: u32,
    window_seconds: f64,
    updated_at: f64,
    now: f64,
) -> f64 {
    crate::coordination::refill_tokens(tokens, capacity, window_seconds, updated_at, now)
}

fn retry_after_tokens(tokens: f64, capacity: u32, window_seconds: f64) -> u64 {
    crate::coordination::retry_after_tokens(tokens, capacity, window_seconds)
}

fn upsert_bucket(
    connection: &mut sql::Connection<'_>,
    bucket_kind: &str,
    bucket_key: &str,
    tokens: f64,
    now: f64,
) -> Result<(), sql::Error> {
    connection.execute(
        "INSERT INTO coordination_buckets (bucket_kind, bucket_key, tokens, updated_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(bucket_kind, bucket_key) DO UPDATE SET tokens = excluded.tokens, updated_at = excluded.updated_at, expires_at = excluded.expires_at",
        params![bucket_kind, bucket_key, tokens, now, now + BUCKET_STALE_SECONDS],
    )?;
    Ok(())
}

fn bucket_row(
    connection: &mut sql::Connection<'_>,
    bucket_kind: &str,
    bucket_key: &str,
    now: f64,
) -> Result<Option<(f64, f64)>, sql::Error> {
    connection.query_row(
        "SELECT tokens, updated_at FROM coordination_buckets WHERE bucket_kind = ?1 AND bucket_key = ?2 AND expires_at > ?3",
        params![bucket_kind, bucket_key, now],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

/// Pure conservative global-refusal decision shared by the snapshot-read
/// certification path and its unit tests. It mirrors the local limiter's
/// `certify_global_refusal` conditions over stored database state.
fn certify_global_refusal_decision(
    policy: AdmissionFairnessPolicy,
    global_bucket: Option<(f64, f64)>,
    live_principal_count: i64,
    min_principal_tokens: Option<f64>,
    now: f64,
) -> Option<AdmissionFairnessDecision> {
    let capacity = policy.global_requests_per_minute?;
    if capacity == 0 || policy.requests_per_minute_per_principal == Some(0) {
        return None;
    }
    let (tokens, updated_at) = global_bucket?;
    let refilled = refill_tokens(tokens, capacity, FAIRNESS_WINDOW_SECONDS, updated_at, now);
    if refilled >= 1.0 || min_principal_tokens.is_some_and(|tokens| tokens < 1.0) {
        return None;
    }
    let live_principal_count = usize::try_from(live_principal_count.max(0)).unwrap_or(usize::MAX);
    if live_principal_count >= policy.max_tracked_principals {
        return None;
    }
    Some(AdmissionFairnessDecision::Limited {
        retry_after_seconds: retry_after_tokens(refilled, capacity, FAIRNESS_WINDOW_SECONDS),
        scope: "global",
    })
}

fn admit_fairness_tx(
    connection: &mut sql::Connection<'_>,
    node_id: &str,
    policy: AdmissionFairnessPolicy,
    principal_key: Option<&str>,
    gate_prelocked: bool,
) -> Result<FairnessAttempt, sql::Error> {
    let (_, now) = verify_active_node_lease_tx(connection, node_id, None)?;
    let mut reentrant = Vec::new();
    if policy.global_requests_per_minute.is_some() {
        reentrant.push(fairness_global_lock_key());
    }
    if let Some(key) = principal_key
        && policy.requests_per_minute_per_principal.is_some()
    {
        reentrant.push(fairness_principal_lock_key(key));
    }
    if gate_prelocked {
        reentrant.push(fairness_namespace_gate_key());
    }
    lock_session_keys_reentrant(connection, &reentrant)?;
    let principal_capacity = policy.requests_per_minute_per_principal;
    let principal_existing = match (principal_capacity, principal_key) {
        (Some(_), Some(key)) => bucket_row(connection, FAIRNESS_PRINCIPAL_KIND, key, now)?,
        _ => None,
    };
    if principal_capacity.is_some() && principal_key.is_some() && principal_existing.is_none() {
        if !gate_prelocked {
            return Ok(FairnessAttempt::NeedsNamespaceGate);
        }
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = ?1 AND expires_at > ?2",
            params![FAIRNESS_PRINCIPAL_KIND, now],
            |row| row.get(0),
        )?;
        if usize::try_from(count).unwrap_or(usize::MAX) >= policy.max_tracked_principals {
            let earliest: Option<f64> = connection
                .query_row(
                    "SELECT MIN(expires_at) FROM coordination_buckets WHERE bucket_kind = ?1 AND expires_at > ?2",
                    params![FAIRNESS_PRINCIPAL_KIND, now],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            let retry_after_seconds = earliest
                .map(|expires_at| (expires_at - now).floor().max(1.0) as u64)
                .unwrap_or(1);
            return Ok(FairnessAttempt::Decision(
                AdmissionFairnessDecision::Limited {
                    retry_after_seconds,
                    scope: "principal_state_capacity",
                },
            ));
        }
    }
    let mut principal_bucket = match (principal_capacity, principal_existing) {
        (Some(capacity), Some((tokens, updated_at))) => Some((
            refill_tokens(tokens, capacity, FAIRNESS_WINDOW_SECONDS, updated_at, now),
            capacity,
        )),
        (Some(capacity), None) if principal_key.is_some() => Some((f64::from(capacity), capacity)),
        _ => None,
    };
    let mut global_bucket = match policy.global_requests_per_minute {
        Some(capacity) => match bucket_row(connection, FAIRNESS_GLOBAL_KIND, "global", now)? {
            Some((tokens, updated_at)) => Some((
                refill_tokens(tokens, capacity, FAIRNESS_WINDOW_SECONDS, updated_at, now),
                capacity,
            )),
            None => Some((f64::from(capacity), capacity)),
        },
        None => None,
    };
    if let Some((tokens, capacity)) = principal_bucket
        && tokens < 1.0
    {
        return Ok(FairnessAttempt::Decision(
            AdmissionFairnessDecision::Limited {
                retry_after_seconds: retry_after_tokens(tokens, capacity, FAIRNESS_WINDOW_SECONDS),
                scope: "principal",
            },
        ));
    }
    if let Some((tokens, capacity)) = global_bucket
        && tokens < 1.0
    {
        return Ok(FairnessAttempt::Decision(
            AdmissionFairnessDecision::Limited {
                retry_after_seconds: retry_after_tokens(tokens, capacity, FAIRNESS_WINDOW_SECONDS),
                scope: "global",
            },
        ));
    }
    let mut remaining = u32::MAX;
    if let (Some(key), Some((tokens, _))) = (principal_key, principal_bucket.as_mut()) {
        *tokens -= 1.0;
        remaining = remaining.min(tokens.floor().max(0.0) as u32);
        upsert_bucket(connection, FAIRNESS_PRINCIPAL_KIND, key, *tokens, now)?;
    }
    if let Some((tokens, _)) = global_bucket.as_mut() {
        *tokens -= 1.0;
        remaining = remaining.min(tokens.floor().max(0.0) as u32);
        upsert_bucket(connection, FAIRNESS_GLOBAL_KIND, "global", *tokens, now)?;
    }
    let scope = match (
        policy.requests_per_minute_per_principal.is_some(),
        policy.global_requests_per_minute.is_some(),
    ) {
        (true, true) => "principal,global",
        (true, false) => "principal",
        (false, true) => "global",
        (false, false) => "none",
    };
    Ok(FairnessAttempt::Decision(
        AdmissionFairnessDecision::Allowed { remaining, scope },
    ))
}

// This connection-composable operation remains in the DB module because
// user_budget::admit_token_rate invokes it inside its existing transaction.
pub(crate) fn consume_token_rate(
    connection: &mut sql::Connection<'_>,
    node_id: &str,
    limit: u32,
    user_id: &str,
    tokens: i64,
    max_tracked_principals: usize,
) -> Result<TokenRateDecision, sql::Error> {
    let key = crate::coordination::hash_key("token-rate-principal", user_id);
    // Publication composes this charge in a READ COMMITTED transaction with
    // no session lock: the live-lease check is a point-in-time fail-closed
    // gate and every later shared operation verifies the lease again.
    let (_, now) = verify_active_node_lease_tx(connection, node_id, None)?;
    advisory_lock(connection, &token_rate_lock_key(&key))?;
    let existing = bucket_row(connection, TOKEN_RATE_KIND, &key, now)?;
    let capacity = f64::from(limit);
    let required = (tokens.max(1)) as f64;
    let available = match existing {
        Some((bucket_tokens, updated_at)) => {
            refill_tokens(bucket_tokens, limit, 1.0, updated_at, now)
        }
        None => {
            let bound = max_tracked_principals.max(1);
            let count: i64 = connection.query_row(
                "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = ?1 AND expires_at > ?2",
                params![TOKEN_RATE_KIND, now],
                |row| row.get(0),
            )?;
            let count = usize::try_from(count).unwrap_or(usize::MAX);
            if count >= bound {
                let excess = count - bound + 1;
                let excess = i64::try_from(excess).unwrap_or(i64::MAX);
                connection.execute(
                    "DELETE FROM coordination_buckets WHERE bucket_kind = ?1 AND expires_at > ?2 AND bucket_key IN (SELECT bucket_key FROM coordination_buckets WHERE bucket_kind = ?1 AND expires_at > ?2 ORDER BY updated_at ASC, bucket_key ASC LIMIT ?3)",
                    params![TOKEN_RATE_KIND, now, excess],
                )?;
            }
            capacity
        }
    };
    if available < required {
        upsert_bucket(connection, TOKEN_RATE_KIND, &key, available, now)?;
        let retry_after_seconds =
            crate::coordination::retry_after_token_rate(required, available, limit);
        return Ok(TokenRateDecision::Limited {
            retry_after_seconds,
        });
    }
    let remaining_tokens = available - required;
    upsert_bucket(connection, TOKEN_RATE_KIND, &key, remaining_tokens, now)?;
    Ok(TokenRateDecision::Allowed {
        remaining: remaining_tokens.floor().max(0.0) as u32,
    })
}

fn principal_bytes(
    connection: &mut sql::Connection<'_>,
    principal_key: &str,
    now: f64,
) -> Result<i64, sql::Error> {
    connection.query_row(
        "SELECT CAST(COALESCE(SUM(bytes), 0) AS BIGINT) FROM coordination_raw_body_reservations WHERE principal_key = ?1 AND expires_at > ?2",
        params![principal_key, now],
        |row| row.get(0),
    )
}

fn login_bucket_is_active(
    connection: &mut sql::Connection<'_>,
    throttle_kind: &str,
    throttle_key: &str,
    now: f64,
) -> Result<bool, sql::Error> {
    let existing: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2 AND expires_at > ?3 LIMIT 1",
            params![throttle_kind, throttle_key, now],
            |row| row.get(0),
        )
        .optional()?;
    Ok(existing.is_some())
}

fn login_attempts(
    connection: &mut sql::Connection<'_>,
    throttle_kind: &str,
    throttle_key: &str,
    now: f64,
) -> Result<Option<i64>, sql::Error> {
    connection
        .query_row(
            "SELECT attempts FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2 AND expires_at > ?3",
            params![throttle_kind, throttle_key, now],
            |row| row.get(0),
        )
        .optional()
}

fn record_login_bucket(
    connection: &mut sql::Connection<'_>,
    throttle_kind: &str,
    throttle_key: &str,
    limit: i64,
    now: f64,
    window_seconds: f64,
    bucket_limit: usize,
) -> Result<(), sql::Error> {
    let existing: Option<(i64, f64)> = connection
        .query_row(
            "SELECT attempts, expires_at FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2",
            params![throttle_kind, throttle_key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((attempts, expires_at)) = existing {
        if expires_at > now {
            let next = attempts.saturating_add(1).min(limit);
            connection.execute(
                "UPDATE coordination_throttles SET attempts = ?3 WHERE throttle_kind = ?1 AND throttle_key = ?2",
                params![throttle_kind, throttle_key, next],
            )?;
            return Ok(());
        }
        // Reset only the matching expired row; expired peers are ignored by
        // every read and reclaimed by the bounded background prune.
        connection.execute(
            "DELETE FROM coordination_throttles WHERE throttle_kind = ?1 AND throttle_key = ?2",
            params![throttle_kind, throttle_key],
        )?;
    }
    let count: i64 = connection.query_row(
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind IN (?1, ?2, ?3) AND expires_at > ?4",
        params![LOGIN_ACCOUNT_KIND, LOGIN_IP_KIND, PERSONAL_TOKEN_KIND, now],
        |row| row.get(0),
    )?;
    if usize::try_from(count).unwrap_or(usize::MAX) >= bucket_limit {
        connection.execute(
            "DELETE FROM coordination_throttles WHERE (throttle_kind, throttle_key) IN (SELECT throttle_kind, throttle_key FROM coordination_throttles WHERE throttle_kind IN (?1, ?2, ?3) AND expires_at > ?4 ORDER BY window_started ASC, throttle_kind ASC, throttle_key ASC LIMIT 1)",
            params![LOGIN_ACCOUNT_KIND, LOGIN_IP_KIND, PERSONAL_TOKEN_KIND, now],
        )?;
    }
    connection.execute(
        "INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) VALUES (?1, ?2, 1, ?3, ?4)",
        params![throttle_kind, throttle_key, now, now + window_seconds],
    )?;
    Ok(())
}

fn bump_visibility(
    connection: &mut sql::Connection<'_>,
    namespace: &str,
) -> Result<i64, sql::Error> {
    let now = database_now(connection)?;
    connection.query_row(
        "INSERT INTO coordination_visibility (namespace, revision, updated_at) VALUES (?1, 1, ?2) ON CONFLICT(namespace) DO UPDATE SET revision = coordination_visibility.revision + 1, updated_at = excluded.updated_at RETURNING revision",
        params![namespace, now],
        |row| row.get(0),
    )
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) async fn seed_expired_capacity_permits_fixture(
    database: &Database,
    count: i64,
) -> Result<(), DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.execute(
                "INSERT INTO coordination_capacity_permits (cap_kind, cap_key, node_id, node_epoch, slots, created_at, expires_at) SELECT 'provider', 'expired:' || g, 'node-expired', 1, 1, 0, 0 FROM generate_series(1, ?1) AS g",
                params![count],
            )
        })
        .await
        .map(|_| ())
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) async fn expire_capacity_permit_fixture(
    database: &Database,
    permit_id: i64,
) -> Result<(), DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.execute(
                "UPDATE coordination_capacity_permits SET expires_at = 0 WHERE permit_id = ?1",
                params![permit_id],
            )
        })
        .await
        .map(|_| ())
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) async fn expire_leader_lease_fixture(
    database: &Database,
    task_kind: &str,
) -> Result<(), DatabaseError> {
    let task_kind = task_kind.to_owned();
    database
        .sql_call(move |connection| {
            connection.execute(
                "UPDATE coordination_leases SET expires_at = 0 WHERE lease_kind = 'leader' AND lease_key = ?1",
                params![task_kind],
            )
        })
        .await
        .map(|_| ())
}

#[cfg(all(test, feature = "postgres"))]
pub(crate) async fn expire_node_lease_fixture(
    database: &Database,
    node_id: &str,
) -> Result<(), DatabaseError> {
    let node_id = node_id.to_owned();
    database
        .sql_call(move |connection| {
            connection.execute(
                "UPDATE coordination_leases SET expires_at = 0 WHERE lease_kind = 'node' AND lease_key = ?1",
                params![node_id],
            )
        })
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::connection::SessionLockMode;

    fn capacity_key(kind: &str, key: &str) -> CapacityAcquireKey {
        CapacityAcquireKey {
            cap_kind: kind.to_owned(),
            cap_key: key.to_owned(),
            slots: 1,
            limit: 4,
        }
    }

    fn fairness_policy(
        per_principal: Option<u32>,
        global: Option<u32>,
        max: usize,
    ) -> AdmissionFairnessPolicy {
        AdmissionFairnessPolicy {
            requests_per_minute_per_principal: per_principal,
            global_requests_per_minute: global,
            max_tracked_principals: max,
        }
    }

    #[test]
    fn certify_global_refusal_mirrors_the_local_conservative_conditions() {
        let now = 1_000.0;
        let policy = fairness_policy(Some(10), Some(2), 8);
        let limited = Some(AdmissionFairnessDecision::Limited {
            retry_after_seconds: 30,
            scope: "global",
        });
        assert_eq!(
            certify_global_refusal_decision(policy, Some((0.0, now)), 0, None, now),
            limited
        );
        assert_eq!(
            certify_global_refusal_decision(policy, Some((0.0, now)), 2, Some(1.0), now),
            limited
        );
        let saturated = fairness_policy(Some(10), Some(2), 2);
        // Two live principals fill the table and decline; one live plus an
        // expired stale row stays certifiable under the local stale boundary.
        assert_eq!(
            certify_global_refusal_decision(saturated, Some((0.0, now)), 1, Some(1.0), now),
            limited
        );
        assert_eq!(
            certify_global_refusal_decision(saturated, Some((0.0, now)), 2, Some(1.0), now),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(
                fairness_policy(Some(10), None, 8),
                Some((0.0, now)),
                0,
                None,
                now,
            ),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(
                fairness_policy(Some(10), Some(0), 8),
                Some((0.0, now)),
                0,
                None,
                now,
            ),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(
                fairness_policy(Some(0), Some(2), 8),
                Some((0.0, now)),
                0,
                None,
                now,
            ),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(policy, None, 0, None, now),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(policy, Some((0.0, now - 60.0)), 0, None, now),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(policy, Some((0.0, now)), 0, Some(0.5), now),
            None
        );
        assert_eq!(
            certify_global_refusal_decision(policy, Some((0.0, now)), 8, None, now),
            None
        );
    }

    #[test]
    fn capacity_session_locks_include_node_key_and_every_capacity_key() {
        let ordered = vec![
            capacity_key("provider", "upstream-a"),
            capacity_key("account", "7"),
        ];
        let locks = capacity_session_locks("node-a", &ordered);
        assert_eq!(locks.len(), 3);
        assert_eq!(locks[0].key(), "eggpool:node:node-a");
        assert_eq!(locks[0].mode(), SessionLockMode::Shared);
        assert!(locks.iter().any(|entry| {
            entry.key() == "eggpool:capacity:provider:upstream-a"
                && entry.mode() == SessionLockMode::Exclusive
        }));
        assert!(locks.iter().any(|entry| {
            entry.key() == "eggpool:capacity:account:7"
                && entry.mode() == SessionLockMode::Exclusive
        }));
    }

    #[test]
    fn scoped_lock_keys_are_deterministic_hashed_and_namespaced() {
        let principal = "account-123456";
        let fairness = fairness_principal_lock_key(principal);
        let raw = raw_body_principal_lock_key(principal);
        assert_eq!(fairness, fairness_principal_lock_key(principal));
        assert_eq!(raw, raw_body_principal_lock_key(principal));
        assert_ne!(fairness, raw);
        assert_ne!(fairness, fairness_principal_lock_key("account-654321"));
        assert_ne!(fairness, fairness_global_lock_key());
        assert!(
            !fairness.contains(principal) && !raw.contains(principal),
            "raw principal identifiers never appear in advisory lock keys"
        );
        assert_eq!(
            fairness,
            format!(
                "eggpool:fairness:{}",
                crate::coordination::hash_key("fairness", principal)
            )
        );
        assert_eq!(
            raw,
            format!(
                "eggpool:raw-body:{}",
                crate::coordination::hash_key("raw-body", principal)
            )
        );
        assert_eq!(
            fairness_namespace_gate_key(),
            "eggpool:fairness:namespace-gate"
        );
        assert_eq!(
            raw_body_namespace_gate_key(),
            "eggpool:raw-body:namespace-gate"
        );
        assert_eq!(token_rate_lock_key("abc"), "eggpool:token-rate:abc");
    }

    #[test]
    fn keyed_session_locks_are_sorted_deduplicated_and_exclusive_dominant() {
        let locks = keyed_session_locks(
            "node-a",
            vec![
                SessionLockKey::shared("eggpool:bbb"),
                SessionLockKey::shared("eggpool:aaa"),
                SessionLockKey::exclusive("eggpool:bbb"),
                SessionLockKey::shared("eggpool:aaa"),
            ],
        );
        assert_eq!(locks.len(), 3);
        assert_eq!(locks[0].key(), "eggpool:aaa");
        assert_eq!(locks[0].mode(), SessionLockMode::Shared);
        assert_eq!(locks[1].key(), "eggpool:bbb");
        assert_eq!(locks[1].mode(), SessionLockMode::Exclusive);
        assert_eq!(locks[2].key(), "eggpool:node:node-a");
        assert_eq!(locks[2].mode(), SessionLockMode::Shared);
    }

    #[test]
    fn shared_coordination_has_no_global_fairness_or_raw_body_lock() {
        let source = include_str!("coordination.rs");
        let production = source
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("test module follows production source");
        assert!(!production.contains("FAIRNESS_LOCK_KEY"));
        assert!(!production.contains("RAW_BODY_LOCK_KEY"));
        assert!(!production.contains("\"eggpool:fairness\""));
        assert!(!production.contains("\"eggpool:raw-body\""));
    }

    #[test]
    fn throttle_lock_keys_are_hashed_namespaced_and_never_expose_subjects() {
        let subject = "login-username:0123456789abcdef";
        let account = login_account_throttle_lock_key(subject);
        let ip = login_ip_throttle_lock_key(subject);
        let token = personal_token_throttle_lock_key(subject);
        let registration = registration_throttle_lock_key(subject);
        assert_eq!(account, login_account_throttle_lock_key(subject));
        assert_ne!(account, ip);
        assert_ne!(account, token);
        assert_ne!(account, registration);
        assert_ne!(ip, token);
        assert_eq!(
            account,
            format!(
                "eggpool:throttle-login-account:{}",
                crate::coordination::hash_key("throttle-login-account", subject)
            )
        );
        assert_eq!(
            registration,
            format!(
                "eggpool:throttle-registration:{}",
                crate::coordination::hash_key("throttle-registration", subject)
            )
        );
        let raw_subject = "alice@example.com";
        let raw_lock = login_account_throttle_lock_key(raw_subject);
        assert!(
            !account.contains(subject)
                && !ip.contains(subject)
                && !token.contains(subject)
                && !registration.contains(subject)
                && !raw_lock.contains(raw_subject),
            "raw throttle subjects never appear in advisory lock keys"
        );
        assert_eq!(
            login_account_throttle_lock_key("other"),
            login_account_throttle_lock_key("other")
        );
        assert_ne!(raw_lock, login_account_throttle_lock_key("bob@example.com"));
        assert_eq!(
            login_bucket_throttle_gate_key(),
            "eggpool:throttle-login-bucket:namespace-gate"
        );
        assert_eq!(
            registration_bucket_throttle_gate_key(),
            "eggpool:throttle-registration-bucket:namespace-gate"
        );
        assert_ne!(account, login_bucket_throttle_gate_key());
        assert_ne!(registration, registration_bucket_throttle_gate_key());
    }

    #[test]
    fn shared_throttle_operations_have_no_global_auth_lock() {
        let source = include_str!("coordination.rs");
        let production = source
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("test module follows production source");
        assert!(!production.contains("LOGIN_THROTTLE_LOCK_KEY"));
        assert!(!production.contains("REGISTRATION_THROTTLE_LOCK_KEY"));
        assert!(!production.contains("\"eggpool:throttle:login\""));
        assert!(!production.contains("\"eggpool:throttle:registration\""));
        assert!(production.contains("login_bucket_throttle_gate_key"));
        assert!(production.contains("registration_bucket_throttle_gate_key"));
    }
}
