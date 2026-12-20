//! Process-local admission budgets for retained raw inference request bodies.
//!
//! Global and declared-public principal accounting share one short critical
//! section. The mutex is never held while the caller reads a body or awaits
//! coordinator work.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

use sha2::{Digest, Sha256};

pub(crate) const MIN_RAW_BODY_BUDGET_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const MAX_RAW_BODY_BUDGET_BYTES: usize = 256 * 1024 * 1024;

static BUDGET_STATE: OnceLock<Mutex<BudgetState>> = OnceLock::new();

fn budget_state() -> &'static Mutex<BudgetState> {
    BUDGET_STATE.get_or_init(|| Mutex::new(BudgetState::default()))
}

fn lock_budget_state() -> MutexGuard<'static, BudgetState> {
    budget_state()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug, Default)]
struct BudgetState {
    total_bytes: usize,
    principals: HashMap<PrincipalKey, usize>,
}

/// One immutable policy snapshot, resolved from the generation leased before
/// body collection begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RawBodyBudgetPolicy {
    pub(crate) declared_public: bool,
    pub(crate) aggregate_ceiling: usize,
    pub(crate) per_principal_ceiling: Option<usize>,
    pub(crate) live_request_limit: usize,
    pub(crate) max_tracked_principals: usize,
}

impl RawBodyBudgetPolicy {
    /// Resolve the body-budget policy from the generation's captured public
    /// declaration, live body limit, and validated active-key bound.
    pub(crate) fn resolve(
        declared_public: bool,
        live_request_limit: usize,
        max_tracked_principals: usize,
    ) -> Self {
        if declared_public {
            Self {
                declared_public,
                aggregate_ceiling: crate::deployment::PUBLIC_RAW_BODY_AGGREGATE_BUDGET_BYTES,
                per_principal_ceiling: Some(
                    crate::deployment::PUBLIC_RAW_BODY_PER_USER_BUDGET_BYTES,
                ),
                live_request_limit,
                max_tracked_principals,
            }
        } else {
            Self {
                declared_public,
                aggregate_ceiling: effective_ceiling(live_request_limit),
                per_principal_ceiling: None,
                live_request_limit,
                max_tracked_principals,
            }
        }
    }

    /// Preserve the historical selector-only ceiling when there is no
    /// request-scoped public policy to carry into an internal dispatch.
    pub(crate) fn selector_fallback() -> Self {
        Self::global_only(MAX_RAW_BODY_BUDGET_BYTES, 0)
    }

    /// Construct a global-only policy for compatibility paths whose existing
    /// byte ceiling is already resolved by their caller.
    pub(crate) fn global_only(aggregate_ceiling: usize, live_request_limit: usize) -> Self {
        Self {
            declared_public: false,
            aggregate_ceiling,
            per_principal_ceiling: None,
            live_request_limit,
            max_tracked_principals: 0,
        }
    }
}

/// A request's captured policy and stable accounting key.
#[derive(Clone)]
pub(crate) struct RawBodyBudgetContext {
    policy: RawBodyBudgetPolicy,
    principal: PrincipalKey,
}

impl std::fmt::Debug for RawBodyBudgetContext {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RawBodyBudgetContext")
            .field("policy", &self.policy)
            .field("principal", &"[redacted]")
            .finish()
    }
}

impl RawBodyBudgetContext {
    pub(crate) fn new(policy: RawBodyBudgetPolicy, user_id: Option<&str>) -> Self {
        Self {
            policy,
            principal: PrincipalKey::from_user_id(user_id),
        }
    }

    /// Re-key child work from the authenticated attribution carried by the
    /// selector while retaining the originating request's policy snapshot.
    pub(crate) fn for_user_id(&self, user_id: Option<&str>) -> Self {
        Self::new(self.policy, user_id)
    }

    pub(crate) fn is_declared_public(&self) -> bool {
        self.policy.declared_public
    }

    pub(crate) fn per_principal_ceiling(&self) -> Option<usize> {
        self.policy.per_principal_ceiling
    }

    pub(crate) fn max_tracked_principals(&self) -> usize {
        self.policy.max_tracked_principals
    }

    /// A stable, non-reversible key for the shared per-principal reservation
    /// table. Coordination rows never need the raw member identifier.
    pub(crate) fn shared_principal_key(&self) -> String {
        match &self.principal {
            PrincipalKey::User(user_id) => {
                let digest = Sha256::digest(user_id.as_bytes());
                let mut key = String::with_capacity(5 + digest.len() * 2);
                key.push_str("user:");
                for byte in digest {
                    use std::fmt::Write;
                    let _ = write!(key, "{byte:02x}");
                }
                key
            }
            PrincipalKey::Unattributed => "unattributed".to_owned(),
        }
    }

    #[cfg(test)]
    pub(crate) fn usage_for_test(&self) -> (usize, usize) {
        let state = lock_budget_state();
        let principal_bytes = state
            .principals
            .get(&self.principal)
            .copied()
            .unwrap_or_default();
        (state.total_bytes, principal_bytes)
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
enum PrincipalKey {
    User(String),
    Unattributed,
}

impl PrincipalKey {
    fn from_user_id(user_id: Option<&str>) -> Self {
        match user_id {
            Some(user_id) => Self::User(user_id.to_owned()),
            None => Self::Unattributed,
        }
    }
}

impl std::fmt::Debug for PrincipalKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::User(_) => formatter.write_str("User([redacted])"),
            Self::Unattributed => formatter.write_str("Unattributed"),
        }
    }
}

/// The refusal scope for one atomic reservation or growth operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawBodyBudgetRefusal {
    Global,
    Principal,
    PrincipalKeyCapacity,
}

/// RAII accounting for bytes retained by a request body owner.
pub(crate) struct RawBodyReservation {
    amount: usize,
    context: RawBodyBudgetContext,
    shared: Option<crate::coordination::SharedRawBodyReservation>,
}

#[derive(Debug)]
pub(crate) enum RawBodyAdmissionError {
    Refused(RawBodyBudgetRefusal),
    Coordination(crate::coordination::CoordinationError),
}

#[derive(Debug)]
pub(crate) enum RawBodyGrowthError {
    Refused(RawBodyBudgetRefusal),
    Coordination(crate::coordination::CoordinationError),
}

impl RawBodyReservation {
    /// Compatibility entry point for existing global-only budget callers.
    pub(crate) fn try_acquire(amount: usize, ceiling: usize) -> Option<Self> {
        let policy = if ceiling == MAX_RAW_BODY_BUDGET_BYTES {
            RawBodyBudgetPolicy::selector_fallback()
        } else {
            RawBodyBudgetPolicy::global_only(ceiling, 0)
        };
        let context = RawBodyBudgetContext::new(policy, None);
        Self::try_acquire_for_request(amount, &context).ok()
    }

    /// Atomically reserve global bytes and, for declared-public policy,
    /// principal bytes and active-key capacity.
    pub(crate) fn try_acquire_for_request(
        amount: usize,
        context: &RawBodyBudgetContext,
    ) -> Result<Self, RawBodyBudgetRefusal> {
        if amount != 0 {
            let mut state = lock_budget_state();
            reserve_bytes(&mut state, context, amount)?;
        }
        Ok(Self {
            amount,
            context: context.clone(),
            shared: None,
        })
    }

    /// Acquire one request body reservation, using the shared per-principal
    /// budget in multi mode while still retaining this node's aggregate guard.
    pub(crate) async fn acquire_for_request(
        amount: usize,
        context: &RawBodyBudgetContext,
        coordination: Option<&Arc<crate::coordination::SharedCoordination>>,
    ) -> Result<Self, RawBodyAdmissionError> {
        let mut reservation = Self::try_acquire_for_request(amount, context)
            .map_err(RawBodyAdmissionError::Refused)?;
        if let Some(coordination) = coordination {
            match coordination.reserve_raw_body(context, amount).await {
                Ok(Some(shared)) => reservation.shared = Some(shared),
                Ok(None) => {}
                Err(crate::coordination::SharedRawBodyReserveError::Refused(refusal)) => {
                    return Err(RawBodyAdmissionError::Refused(refusal));
                }
                Err(crate::coordination::SharedRawBodyReserveError::Coordination(error)) => {
                    return Err(RawBodyAdmissionError::Coordination(error));
                }
            }
        }
        Ok(reservation)
    }

    /// Grow the local aggregate guard and, in multi mode, the shared
    /// per-principal lease. A shared refusal drops the extra local hold when
    /// the caller's reservation is released on the refusal path.
    pub(crate) async fn try_grow_for_request_async(
        &mut self,
        additional: usize,
    ) -> Result<(), RawBodyGrowthError> {
        self.try_grow_for_request(additional)
            .map_err(RawBodyGrowthError::Refused)?;
        if let Some(shared) = self.shared.as_ref() {
            shared.grow(additional).await.map_err(|error| match error {
                crate::coordination::SharedRawBodyGrowError::Refused(refusal) => {
                    RawBodyGrowthError::Refused(refusal)
                }
                crate::coordination::SharedRawBodyGrowError::Coordination(error) => {
                    RawBodyGrowthError::Coordination(error)
                }
            })?;
        }
        Ok(())
    }

    /// Compatibility growth entry point for global-only callers.
    #[allow(dead_code)] // Retained for existing global-only budget callers.
    pub(crate) fn try_grow(&mut self, additional: usize, ceiling: usize) -> bool {
        let mut context = self.context.clone();
        context.policy.aggregate_ceiling = ceiling;
        self.try_grow_with_context(additional, &context).is_ok()
    }

    /// Grow a reservation using the same captured policy and principal key.
    pub(crate) fn try_grow_for_request(
        &mut self,
        additional: usize,
    ) -> Result<(), RawBodyBudgetRefusal> {
        self.try_grow_with_context(additional, &self.context.clone())
    }

    fn try_grow_with_context(
        &mut self,
        additional: usize,
        context: &RawBodyBudgetContext,
    ) -> Result<(), RawBodyBudgetRefusal> {
        if additional == 0 {
            return Ok(());
        }
        let next_amount = self
            .amount
            .checked_add(additional)
            .ok_or(RawBodyBudgetRefusal::Global)?;
        {
            let mut state = lock_budget_state();
            reserve_bytes(&mut state, context, additional)?;
        }
        self.amount = next_amount;
        Ok(())
    }

    #[cfg(test)]
    fn snapshot_for_test() -> (usize, HashMap<PrincipalKey, usize>) {
        let state = lock_budget_state();
        (state.total_bytes, state.principals.clone())
    }

    #[cfg(test)]
    fn amount_for_test(&self) -> usize {
        self.amount
    }
}

fn reserve_bytes(
    state: &mut BudgetState,
    context: &RawBodyBudgetContext,
    amount: usize,
) -> Result<(), RawBodyBudgetRefusal> {
    let next_global = state
        .total_bytes
        .checked_add(amount)
        .ok_or(RawBodyBudgetRefusal::Global)?;
    if next_global > context.policy.aggregate_ceiling {
        return Err(RawBodyBudgetRefusal::Global);
    }

    let Some(principal_ceiling) = context.policy.per_principal_ceiling else {
        state.total_bytes = next_global;
        return Ok(());
    };

    let current_principal = state
        .principals
        .get(&context.principal)
        .copied()
        .unwrap_or_default();
    let next_principal = current_principal
        .checked_add(amount)
        .ok_or(RawBodyBudgetRefusal::Principal)?;
    if next_principal > principal_ceiling {
        return Err(RawBodyBudgetRefusal::Principal);
    }

    let principal_is_active = state.principals.contains_key(&context.principal);
    if !principal_is_active && state.principals.len() >= context.policy.max_tracked_principals {
        return Err(RawBodyBudgetRefusal::PrincipalKeyCapacity);
    }

    // Commit both counters while holding the same lock only after every check
    // succeeds. Zero-byte operations are filtered before this function.
    state.total_bytes = next_global;
    state
        .principals
        .insert(context.principal.clone(), next_principal);
    Ok(())
}

fn effective_ceiling(live_limit: usize) -> usize {
    MIN_RAW_BODY_BUDGET_BYTES
        .max(live_limit)
        .min(MAX_RAW_BODY_BUDGET_BYTES)
}

impl Drop for RawBodyReservation {
    fn drop(&mut self) {
        if self.amount == 0 {
            return;
        }
        let mut state = lock_budget_state();
        let next_global = state
            .total_bytes
            .checked_sub(self.amount)
            .expect("raw-body global reservation accounting underflow");
        let next_principal = if self.context.policy.per_principal_ceiling.is_some() {
            Some(
                state
                    .principals
                    .get(&self.context.principal)
                    .copied()
                    .expect("active raw-body principal reservation exists")
                    .checked_sub(self.amount)
                    .expect("raw-body principal reservation accounting underflow"),
            )
        } else {
            None
        };

        state.total_bytes = next_global;
        if let Some(next_principal) = next_principal {
            if next_principal == 0 {
                state.principals.remove(&self.context.principal);
            } else {
                state
                    .principals
                    .insert(self.context.principal.clone(), next_principal);
            }
        }
        self.amount = 0;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Barrier, mpsc},
        thread,
        time::Duration,
    };

    use super::{
        MAX_RAW_BODY_BUDGET_BYTES, MIN_RAW_BODY_BUDGET_BYTES, RawBodyBudgetContext,
        RawBodyBudgetPolicy, RawBodyBudgetRefusal, RawBodyReservation, effective_ceiling,
    };

    const MIB: usize = 1024 * 1024;

    fn public_policy(limit: usize, max_keys: usize) -> RawBodyBudgetPolicy {
        RawBodyBudgetPolicy::resolve(true, limit, max_keys)
    }

    fn local_policy(limit: usize) -> RawBodyBudgetPolicy {
        RawBodyBudgetPolicy::resolve(false, limit, 4096)
    }

    fn context(policy: RawBodyBudgetPolicy, user_id: Option<&str>) -> RawBodyBudgetContext {
        RawBodyBudgetContext::new(policy, user_id)
    }

    fn refusal<T>(result: Result<T, RawBodyBudgetRefusal>) -> RawBodyBudgetRefusal {
        match result {
            Ok(_) => panic!("expected body-budget refusal"),
            Err(reason) => reason,
        }
    }

    fn snapshot() -> (usize, HashMap<super::PrincipalKey, usize>) {
        RawBodyReservation::snapshot_for_test()
    }

    fn assert_clean() {
        let state = snapshot();
        assert_eq!(state.0, 0, "test must start with no raw-body bytes");
        assert!(
            state.1.is_empty(),
            "test must start with no active principals"
        );
    }

    #[test]
    fn policy_resolution_preserves_explicit_public_and_local_inherit_postures() {
        assert_clean();
        let default_limit = crate::config::Config::default()
            .server
            .max_request_body_bytes as usize;
        let public_limits = [default_limit, 256 * MIB, 384 * MIB, 1024 * MIB];
        for live_limit in public_limits {
            let public = public_policy(live_limit, 17);
            assert!(public.declared_public);
            assert_eq!(public.aggregate_ceiling, 512 * MIB);
            assert_eq!(public.per_principal_ceiling, Some(64 * MIB));
            assert_eq!(public.live_request_limit, live_limit);
            assert_eq!(public.max_tracked_principals, 17);
        }

        let local_limits = [default_limit, 256 * MIB, 384 * MIB, 1024 * MIB];
        for live_limit in local_limits {
            let policy = RawBodyBudgetPolicy::resolve(false, live_limit, 4096);
            assert!(!policy.declared_public);
            assert_eq!(policy.aggregate_ceiling, effective_ceiling(live_limit));
            assert_eq!(policy.per_principal_ceiling, None);
            assert_eq!(policy.live_request_limit, live_limit);
        }
        assert_eq!(effective_ceiling(0), MIN_RAW_BODY_BUDGET_BYTES);
        assert_eq!(effective_ceiling(256 * MIB), MAX_RAW_BODY_BUDGET_BYTES);
        assert_eq!(effective_ceiling(384 * MIB), MAX_RAW_BODY_BUDGET_BYTES);
        assert_eq!(effective_ceiling(1024 * MIB), MAX_RAW_BODY_BUDGET_BYTES);
    }

    #[test]
    fn one_gibibyte_live_limits_are_refused_by_resource_scopes_not_request_size() {
        assert_clean();
        let live_limit = 1024 * MIB;
        let local = local_policy(live_limit);
        assert_eq!(local.aggregate_ceiling, 256 * MIB);
        let local_context = context(local, Some("local-user"));
        let local_reservation =
            RawBodyReservation::try_acquire_for_request(256 * MIB, &local_context)
                .expect("the local clamp boundary is accepted");
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(
                1,
                &local_context
            )),
            RawBodyBudgetRefusal::Global
        );
        drop(local_reservation);

        let public = public_policy(live_limit, 8);
        let public_context = context(public, Some("public-user"));
        let public_reservation =
            RawBodyReservation::try_acquire_for_request(64 * MIB, &public_context)
                .expect("the public per-user boundary is accepted");
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(
                1,
                &public_context
            )),
            RawBodyBudgetRefusal::Principal
        );
        drop(public_reservation);
        assert_clean();
    }

    #[test]
    fn global_principal_limits_partial_growth_and_refusal_order_are_exact() {
        assert_clean();
        let policy = RawBodyBudgetPolicy {
            declared_public: true,
            aggregate_ceiling: 100,
            per_principal_ceiling: Some(60),
            live_request_limit: 100,
            max_tracked_principals: 2,
        };
        let user_a = context(policy, Some("user-a"));
        let first =
            RawBodyReservation::try_acquire_for_request(40, &user_a).expect("first reservation");
        let mut second = RawBodyReservation::try_acquire_for_request(20, &user_a)
            .expect("second reservation at exact principal ceiling");
        assert_eq!(
            second.try_grow_for_request(1),
            Err(RawBodyBudgetRefusal::Principal)
        );
        assert_eq!(snapshot().0, 60);
        assert_eq!(snapshot().1.len(), 1);
        drop(first);
        assert_eq!(snapshot().0, 20);
        drop(second);
        assert_clean();

        let exact_global = RawBodyBudgetPolicy {
            aggregate_ceiling: 60,
            ..policy
        };
        let exact_global_user = context(exact_global, Some("global-user"));
        let other_user = context(exact_global, Some("other-user"));
        let global_first =
            RawBodyReservation::try_acquire_for_request(40, &exact_global_user).unwrap();
        let global_second =
            RawBodyReservation::try_acquire_for_request(20, &exact_global_user).unwrap();
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(1, &other_user)),
            RawBodyBudgetRefusal::Global
        );
        drop(global_first);
        drop(global_second);
        assert_clean();

        let policy = RawBodyBudgetPolicy {
            aggregate_ceiling: 100,
            ..policy
        };
        let user_a = context(policy, Some("user-a"));
        let user_b = context(policy, Some("user-b"));
        let user_c = context(policy, Some("user-c"));
        let a = RawBodyReservation::try_acquire_for_request(10, &user_a).unwrap();
        let b = RawBodyReservation::try_acquire_for_request(10, &user_b).unwrap();
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(1, &user_c)),
            RawBodyBudgetRefusal::PrincipalKeyCapacity
        );
        drop(a);
        assert_eq!(snapshot().1.len(), 1, "an empty key is removed immediately");
        let c = RawBodyReservation::try_acquire_for_request(1, &user_c)
            .expect("released key capacity is reusable");
        drop(b);
        drop(c);
        assert_clean();
    }

    #[test]
    fn key_capacity_uses_each_new_requests_captured_bound_without_eviction() {
        assert_clean();
        let old_policy = RawBodyBudgetPolicy {
            declared_public: true,
            aggregate_ceiling: 100,
            per_principal_ceiling: Some(60),
            live_request_limit: 100,
            max_tracked_principals: 3,
        };
        let new_policy = RawBodyBudgetPolicy {
            max_tracked_principals: 1,
            ..old_policy
        };
        let a =
            RawBodyReservation::try_acquire_for_request(1, &context(old_policy, Some("active-a")))
                .unwrap();
        let b =
            RawBodyReservation::try_acquire_for_request(1, &context(old_policy, Some("active-b")))
                .unwrap();
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(
                1,
                &context(new_policy, Some("new-c")),
            )),
            RawBodyBudgetRefusal::PrincipalKeyCapacity
        );
        let same_key =
            RawBodyReservation::try_acquire_for_request(1, &context(new_policy, Some("active-a")))
                .expect("existing active key remains usable without eviction");
        drop(a);
        drop(b);
        drop(same_key);
        assert_clean();
    }

    #[test]
    fn zero_reservation_does_not_allocate_a_key_and_release_cleans_empty_keys() {
        assert_clean();
        let ctx = context(public_policy(0, 1), Some("zero-user"));
        let zero = RawBodyReservation::try_acquire_for_request(0, &ctx).unwrap();
        assert_eq!(snapshot(), (0, HashMap::new()));
        let one = RawBodyReservation::try_acquire_for_request(1, &ctx).unwrap();
        assert_eq!(snapshot().1.len(), 1);
        drop(one);
        assert!(snapshot().1.is_empty());
        drop(zero);
        assert_clean();
    }

    #[test]
    fn small_aggregate_refusal_is_global_and_leaves_both_ledgers_unchanged() {
        assert_clean();
        // Do not exhaust the real HTTP aggregate here: the code-owned 512 MiB
        // ceiling and the roughly 2 MiB Axum extractor cap require about 256
        // concurrent uploads and roughly 1 GiB of process memory. This
        // deterministic ledger-level case is the covering global-refusal evidence.
        let policy = RawBodyBudgetPolicy {
            declared_public: true,
            aggregate_ceiling: 10,
            per_principal_ceiling: Some(10),
            live_request_limit: 10,
            max_tracked_principals: 4,
        };
        let user_a = context(policy, Some("aggregate-a"));
        let user_b = context(policy, Some("aggregate-b"));
        let user_c = context(policy, Some("aggregate-c"));
        let a = RawBodyReservation::try_acquire_for_request(4, &user_a).unwrap();
        let b = RawBodyReservation::try_acquire_for_request(4, &user_b).unwrap();
        let before = snapshot();
        assert_eq!(before.0, 8);
        assert_eq!(before.1.len(), 2);
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(3, &user_c)),
            RawBodyBudgetRefusal::Global
        );
        assert_eq!(
            snapshot(),
            before,
            "failed global admission is not partially charged"
        );
        drop(a);
        drop(b);
        assert_clean();
    }

    #[test]
    fn overflow_and_failed_growth_leave_both_ledgers_unchanged() {
        assert_clean();
        let global = context(RawBodyBudgetPolicy::global_only(usize::MAX, 0), None);
        let mut reservation =
            RawBodyReservation::try_acquire_for_request(usize::MAX - 1, &global).unwrap();
        assert_eq!(
            reservation.try_grow_for_request(2),
            Err(RawBodyBudgetRefusal::Global)
        );
        assert_eq!(snapshot().0, usize::MAX - 1);
        drop(reservation);
        assert_clean();

        let policy = RawBodyBudgetPolicy {
            declared_public: true,
            aggregate_ceiling: 100,
            per_principal_ceiling: Some(8),
            live_request_limit: 100,
            max_tracked_principals: 1,
        };
        let ctx = context(policy, Some("grow-user"));
        let mut reservation = RawBodyReservation::try_acquire_for_request(4, &ctx).unwrap();
        assert_eq!(
            reservation.try_grow_for_request(5),
            Err(RawBodyBudgetRefusal::Principal)
        );
        assert_eq!(snapshot().0, 4);
        assert_eq!(snapshot().1.values().copied().sum::<usize>(), 4);
        assert_eq!(reservation.amount_for_test(), 4);
        assert!(reservation.try_grow_for_request(4).is_ok());
        assert_eq!(snapshot().0, 8);
        drop(reservation);
        assert_clean();
    }

    #[test]
    fn shared_unattributed_key_is_principal_scoped_and_release_is_exact_once() {
        assert_clean();
        let policy = RawBodyBudgetPolicy {
            declared_public: true,
            aggregate_ceiling: 10,
            per_principal_ceiling: Some(5),
            live_request_limit: 10,
            max_tracked_principals: 1,
        };
        let unattributed = context(policy, None);
        let first =
            Arc::new(RawBodyReservation::try_acquire_for_request(3, &unattributed).unwrap());
        assert_eq!(snapshot().0, 3);
        let clone = Arc::clone(&first);
        assert_eq!(
            refusal(RawBodyReservation::try_acquire_for_request(
                3,
                &unattributed
            )),
            RawBodyBudgetRefusal::Principal
        );
        drop(first);
        assert_eq!(snapshot().0, 3, "the final owner still retains the guard");
        drop(clone);
        assert_clean();
    }

    #[test]
    fn barrier_race_keeps_global_and_principal_counters_atomic_and_bounded() {
        assert_clean();
        const THREADS: usize = 12;
        let policy = RawBodyBudgetPolicy {
            declared_public: true,
            aggregate_ceiling: 100,
            per_principal_ceiling: Some(60),
            live_request_limit: 100,
            max_tracked_principals: 3,
        };
        let start = Arc::new(Barrier::new(THREADS + 1));
        let (result_tx, result_rx) = mpsc::channel();
        let mut release_senders = Vec::with_capacity(THREADS);
        let mut joins = Vec::with_capacity(THREADS);

        for index in 0..THREADS {
            let start = Arc::clone(&start);
            let result_tx = result_tx.clone();
            let (release_tx, release_rx) = mpsc::channel();
            release_senders.push(release_tx);
            joins.push(thread::spawn(move || {
                start.wait();
                let user_id = format!("race-user-{}", index % 3);
                let context = context(policy, Some(&user_id));
                let mut reservation =
                    RawBodyReservation::try_acquire_for_request(30, &context).ok();
                let mut grow_30 = false;
                let mut grow_40 = false;
                if let Some(reservation) = reservation.as_mut() {
                    grow_30 = reservation.try_grow_for_request(30).is_ok();
                    grow_40 = reservation.try_grow_for_request(40).is_ok();
                }
                let amount = reservation
                    .as_ref()
                    .map(RawBodyReservation::amount_for_test)
                    .unwrap_or_default();
                result_tx
                    .send((user_id, amount, grow_30, grow_40))
                    .expect("main test thread receives race result");
                let _ = release_rx.recv_timeout(Duration::from_secs(5));
                drop(reservation);
            }));
        }
        drop(result_tx);
        start.wait();
        let results: Vec<_> = (0..THREADS)
            .map(|_| {
                result_rx
                    .recv_timeout(Duration::from_secs(5))
                    .expect("all race workers finish bounded accounting")
            })
            .collect();
        let (total, principals) = snapshot();
        let expected_total: usize = results.iter().map(|(_, amount, _, _)| amount).sum();
        let mut expected_principals = HashMap::<String, usize>::new();
        for (user_id, amount, _, _) in &results {
            if *amount != 0 {
                *expected_principals.entry(user_id.clone()).or_default() += amount;
            }
        }
        let actual_principals: HashMap<String, usize> = principals
            .iter()
            .map(|(key, amount)| match key {
                super::PrincipalKey::User(user_id) => (user_id.clone(), *amount),
                super::PrincipalKey::Unattributed => ("<unattributed>".to_owned(), *amount),
            })
            .collect();
        for sender in release_senders {
            let _ = sender.send(());
        }
        for join in joins {
            join.join().expect("race worker does not panic");
        }
        assert!(total <= 100);
        assert!(principals.values().all(|amount| *amount <= 60));
        assert!(principals.len() <= 3);
        assert_eq!(
            total, expected_total,
            "failed operations charged no global bytes"
        );
        assert_eq!(actual_principals, expected_principals);
        assert_clean();
    }
}
