//! Local selection claims and exact ownership compensation.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

use thiserror::Error;

static CLAIM_BOOK_POISONED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

use crate::{
    health::HealthManager,
    quota::{QuotaEstimator, QuotaInvariantError, RoutingScore},
};

use super::{
    FairnessDecision, RoutingCandidate, RoutingExclusion, RoutingPlan, RoutingRequestFacts,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaimState {
    Pending,
    Converted,
    Released,
    RolledBack,
}

#[derive(Debug, Error)]
pub enum ClaimError {
    #[error("claim {claim_id} is already {state}")]
    AlreadyTransitioned { claim_id: u64, state: &'static str },
    #[error("claim {claim_id} is not pending and cannot be converted")]
    NotPending { claim_id: u64 },
    #[error("claim quota ownership failed: {0}")]
    Quota(#[from] QuotaInvariantError),
    #[error("shared coordination storage is unavailable for routing claims")]
    CoordinationUnavailable,
    #[error("claim account {account_name:?} is not registered in local ownership")]
    UnknownAccount { account_name: String },
    #[error("active ownership for claim account {account_name:?} would underflow")]
    ActiveOwnershipUnderflow { account_name: String },
    #[error("claim book is poisoned; new claims are refused until restart")]
    Poisoned,
    #[error("claim book is at its retention cap and no retained record was releasable")]
    CapacityExhausted,
    #[error("capacity wait is required before a claim can be published")]
    CapacityQueued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimTransition {
    RolledBack,
    Converted,
    Released,
    AlreadyTransitioned,
}

/// Immutable evidence for one accepted local routing decision.
///
/// The snapshot is constructed from the pre-publication candidate state and
/// travels with the claim. It deliberately contains only bounded routing
/// metadata; request bodies, credentials, and provider error text never cross
/// this boundary.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SelectionSnapshot {
    pub requested_model_id: String,
    pub provider_id: Option<String>,
    pub protocol: Option<String>,
    pub request_surface: String,
    /// Admission-carried worst-case input bound for hard budget enforcement.
    pub budget_input_worst_case_tokens: i64,
    /// Admission-carried caller output cap, if any.
    pub budget_requested_output_tokens: Option<i64>,
    pub candidates: Vec<RoutingCandidate>,
    pub exclusions: Vec<RoutingExclusion>,
    pub eligible_candidate_count: usize,
    pub top_account_name: Option<String>,
    pub top_score: Option<RoutingScore>,
    pub selected_account_name: Option<String>,
    pub selected_account_id: Option<i64>,
    pub selected_provider_id: Option<String>,
    pub selected_model_id: Option<String>,
    pub selected_upstream_model_id: Option<String>,
    pub selected_protocol: Option<String>,
    pub selected_priority: Option<u32>,
    pub selected_requires_transcode: Option<bool>,
    pub selected_score: Option<RoutingScore>,
    pub fairness: Option<FairnessDecision>,
    pub local_claim_id: Option<u64>,
}

impl SelectionSnapshot {
    pub(crate) fn accepted(
        facts: &RoutingRequestFacts,
        candidates: Vec<RoutingCandidate>,
        exclusions: Vec<RoutingExclusion>,
        fairness: Option<FairnessDecision>,
        selected: &RoutingCandidate,
        selected_account_id: i64,
    ) -> Self {
        let top = candidates.first();
        Self {
            requested_model_id: facts.canonical_model_id.clone(),
            provider_id: facts.provider_id.clone(),
            protocol: facts.requested_protocol.clone(),
            request_surface: facts.request_surface.clone(),
            budget_input_worst_case_tokens: facts.budget_input_worst_case_tokens,
            budget_requested_output_tokens: facts.budget_requested_output_tokens,
            eligible_candidate_count: candidates.len(),
            top_account_name: top.map(|candidate| candidate.account_name.clone()),
            top_score: top.map(|candidate| candidate.score.clone()),
            candidates,
            exclusions,
            selected_account_name: Some(selected.account_name.clone()),
            selected_account_id: Some(selected_account_id),
            selected_provider_id: Some(selected.provider_id.clone()),
            selected_model_id: Some(selected.canonical_model_id.clone()),
            selected_upstream_model_id: Some(selected.upstream_model_id.clone()),
            selected_protocol: selected.protocol.clone(),
            selected_priority: Some(selected.priority),
            selected_requires_transcode: Some(selected.requires_transcode),
            selected_score: Some(selected.score.clone()),
            fairness,
            local_claim_id: None,
        }
    }

    pub(crate) fn from_plan(plan: RoutingPlan) -> Self {
        let top = plan.candidates.first();
        Self {
            requested_model_id: plan.requested_model_id,
            provider_id: plan.requested_provider_id,
            protocol: plan.requested_protocol,
            request_surface: plan.request_surface,
            budget_input_worst_case_tokens: 0,
            budget_requested_output_tokens: None,
            eligible_candidate_count: plan.candidates.len(),
            top_account_name: top.map(|candidate| candidate.account_name.clone()),
            top_score: top.map(|candidate| candidate.score.clone()),
            candidates: plan.candidates,
            exclusions: plan.exclusions,
            selected_account_name: None,
            selected_account_id: None,
            selected_provider_id: None,
            selected_model_id: None,
            selected_upstream_model_id: None,
            selected_protocol: None,
            selected_priority: None,
            selected_requires_transcode: None,
            selected_score: None,
            fairness: plan.fairness,
            local_claim_id: None,
        }
    }

    fn with_local_claim_id(mut self, id: u64) -> Self {
        self.local_claim_id = Some(id);
        self
    }
}

#[derive(Debug, Clone)]
struct OwnedClaim {
    state: ClaimState,
    quota_released: bool,
    converted: bool,
}

#[derive(Debug, Default)]
pub(crate) struct ClaimBook {
    next_id: u64,
    active_requests: BTreeMap<String, i64>,
    claims: BTreeMap<u64, OwnedClaim>,
    terminal_order: VecDeque<u64>,
}

/// A non-secret local ownership token returned after active/pending/probe
/// publication. It has no Drop side effects; callers must explicitly choose
/// rollback, conversion, and final active release.
#[derive(Debug, Clone)]
pub struct SelectionClaim {
    id: u64,
    account_id: i64,
    account_name: String,
    provider_id: String,
    canonical_model_id: String,
    upstream_model_id: String,
    protocol: Option<String>,
    priority: u32,
    requires_transcode: bool,
    projected_tokens: i64,
    projected_cost_microdollars: i64,
    owns_probe: bool,
    snapshot: Arc<SelectionSnapshot>,
    book: Arc<Mutex<ClaimBook>>,
    estimator: QuotaEstimator,
    health: Option<HealthManager>,
    shared_quota: Option<Arc<crate::coordination::SharedQuotaReservation>>,
    capacity: Option<Arc<super::capacity::CapacityLease>>,
    shared_capacity: Option<Arc<crate::coordination::SharedCapacityPermits>>,
}

impl SelectionClaim {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        account_id: i64,
        account_name: String,
        provider_id: String,
        canonical_model_id: String,
        upstream_model_id: String,
        protocol: Option<String>,
        priority: u32,
        requires_transcode: bool,
        projected_tokens: i64,
        projected_cost_microdollars: i64,
        owns_probe: bool,
        snapshot: SelectionSnapshot,
        book: Arc<Mutex<ClaimBook>>,
        estimator: QuotaEstimator,
        health: Option<HealthManager>,
        shared_quota: Option<Arc<crate::coordination::SharedQuotaReservation>>,
    ) -> Self {
        Self {
            id: 0,
            account_id,
            account_name,
            provider_id,
            canonical_model_id,
            upstream_model_id,
            protocol,
            priority,
            requires_transcode,
            projected_tokens,
            projected_cost_microdollars,
            owns_probe,
            snapshot: Arc::new(snapshot),
            book,
            estimator,
            health,
            shared_quota,
            capacity: None,
            shared_capacity: None,
        }
    }

    pub(crate) fn with_capacity(
        mut self,
        capacity: Option<Arc<super::capacity::CapacityLease>>,
    ) -> Self {
        self.capacity = capacity;
        self
    }

    pub(crate) fn with_shared_capacity(
        mut self,
        shared_capacity: Option<Arc<crate::coordination::SharedCapacityPermits>>,
    ) -> Self {
        self.shared_capacity = shared_capacity;
        self
    }

    /// Whether a failed shared permit renewal fenced this claim.
    ///
    /// A lease-lost guard never admits another upstream attempt; the claim is
    /// rolled back through the ordinary terminal path.
    pub(crate) fn capacity_lease_lost(&self) -> bool {
        self.shared_capacity
            .as_ref()
            .is_some_and(|shared| shared.lease_lost())
    }

    fn release_capacity(&self) {
        if let Some(capacity) = self.capacity.as_ref() {
            capacity.release();
        }
        if let Some(shared_capacity) = self.shared_capacity.as_ref() {
            shared_capacity.release();
        }
    }

    fn release_shared_quota(&self) {
        if let Some(shared) = self.shared_quota.as_ref() {
            shared.release_in_background();
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn account_id(&self) -> i64 {
        self.account_id
    }
    pub fn account_name(&self) -> &str {
        &self.account_name
    }
    pub fn provider_id(&self) -> &str {
        &self.provider_id
    }
    pub fn canonical_model_id(&self) -> &str {
        &self.canonical_model_id
    }
    pub fn upstream_model_id(&self) -> &str {
        &self.upstream_model_id
    }
    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }
    pub fn priority(&self) -> u32 {
        self.priority
    }
    pub fn requires_transcode(&self) -> bool {
        self.requires_transcode
    }
    pub fn projected_tokens(&self) -> i64 {
        self.projected_tokens
    }
    pub fn projected_cost_microdollars(&self) -> i64 {
        self.projected_cost_microdollars
    }
    pub fn budget_input_worst_case_tokens(&self) -> i64 {
        self.snapshot.budget_input_worst_case_tokens
    }
    pub fn budget_requested_output_tokens(&self) -> Option<i64> {
        self.snapshot.budget_requested_output_tokens
    }
    pub fn owns_probe(&self) -> bool {
        self.owns_probe
    }

    pub fn selection_snapshot(&self) -> &SelectionSnapshot {
        &self.snapshot
    }

    pub fn rollback_claim(&self) -> Result<ClaimTransition, ClaimError> {
        let mut book = lock_book(&self.book);
        let state = book
            .claims
            .get(&self.id)
            .map(|claim| claim.state)
            .ok_or_else(|| ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            })?;
        if state != ClaimState::Pending {
            return Ok(ClaimTransition::AlreadyTransitioned);
        }
        self.release_capacity();
        self.release_shared_quota();
        ensure_active_ownership(&book, &self.account_name)?;
        self.estimator.release_pending_claim(
            &self.account_name,
            self.projected_tokens,
            self.projected_cost_microdollars,
        )?;
        decrement_active(&mut book, &self.account_name)?;
        release_probe(&self.health, &self.account_name, self.owns_probe);
        let Some(claim) = book.claims.get_mut(&self.id) else {
            return Err(ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            });
        };
        claim.state = ClaimState::RolledBack;
        prune_terminal_claims(&mut book);
        Ok(ClaimTransition::RolledBack)
    }

    pub fn convert_claim_after_durable_publication(&self) -> Result<ClaimTransition, ClaimError> {
        let mut book = lock_book(&self.book);
        let claim = book
            .claims
            .get(&self.id)
            .ok_or_else(|| ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            })?;
        if claim.state == ClaimState::Converted {
            return Ok(ClaimTransition::AlreadyTransitioned);
        }
        if claim.state != ClaimState::Pending {
            return Err(ClaimError::NotPending { claim_id: self.id });
        }
        self.estimator.convert_pending_claim(
            &self.account_name,
            self.projected_tokens,
            self.projected_cost_microdollars,
        )?;
        let Some(claim) = book.claims.get_mut(&self.id) else {
            return Err(ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            });
        };
        claim.state = ClaimState::Converted;
        claim.converted = true;
        Ok(ClaimTransition::Converted)
    }

    pub fn release_active_claim(&self) -> Result<ClaimTransition, ClaimError> {
        let mut book = lock_book(&self.book);
        let claim = book
            .claims
            .get(&self.id)
            .ok_or_else(|| ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            })?;
        if matches!(claim.state, ClaimState::Released | ClaimState::RolledBack) {
            return Ok(ClaimTransition::AlreadyTransitioned);
        }
        self.release_capacity();
        self.release_shared_quota();
        if claim.state == ClaimState::Pending {
            ensure_active_ownership(&book, &self.account_name)?;
            self.estimator.release_pending_claim(
                &self.account_name,
                self.projected_tokens,
                self.projected_cost_microdollars,
            )?;
        }
        decrement_active(&mut book, &self.account_name)?;
        release_probe(&self.health, &self.account_name, self.owns_probe);
        let Some(claim) = book.claims.get_mut(&self.id) else {
            return Err(ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            });
        };
        claim.state = ClaimState::Released;
        prune_terminal_claims(&mut book);
        Ok(ClaimTransition::Released)
    }

    /// Release the converted quota reservation independently of active-count
    /// ownership.  C006 calls this after durable terminal convergence; the
    /// separate bit keeps duplicate finalization from subtracting twice.
    pub fn release_quota_reservation(&self) -> Result<ClaimTransition, ClaimError> {
        self.release_shared_quota();
        let mut book = lock_book(&self.book);
        let claim = book
            .claims
            .get(&self.id)
            .ok_or_else(|| ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            })?;
        if claim.quota_released || !claim.converted {
            return Ok(ClaimTransition::AlreadyTransitioned);
        }
        self.estimator.remove_reservation(
            &self.account_name,
            1,
            self.projected_tokens,
            self.projected_cost_microdollars,
        )?;
        let Some(claim) = book.claims.get_mut(&self.id) else {
            return Err(ClaimError::UnknownAccount {
                account_name: self.account_name.clone(),
            });
        };
        claim.quota_released = true;
        Ok(ClaimTransition::Released)
    }

    /// Release both active-count ownership and the converted quota
    /// reservation. Prefer this at terminal convergence so a forgotten second
    /// call cannot inflate `reserved_*` forever.
    pub fn release_all(&self) -> Result<(ClaimTransition, ClaimTransition), ClaimError> {
        let active = self.release_active_claim()?;
        let quota = self.release_quota_reservation()?;
        Ok((active, quota))
    }
}

/// Fails before any estimator mutation when the active count cannot absorb one
/// decrement. Callers hold the book lock across this check and the matching
/// `decrement_active`, so the two cannot diverge; checking first keeps a
/// stranded `Pending` claim from decrementing the estimator a second time.
fn ensure_active_ownership(book: &ClaimBook, account_name: &str) -> Result<(), ClaimError> {
    if book.active_requests.get(account_name).copied().unwrap_or(0) < 1 {
        return Err(ClaimError::ActiveOwnershipUnderflow {
            account_name: account_name.into(),
        });
    }
    Ok(())
}

fn decrement_active(book: &mut ClaimBook, account_name: &str) -> Result<(), ClaimError> {
    ensure_active_ownership(book, account_name)?;
    let count = book.active_requests.get(account_name).copied().unwrap_or(0);
    book.active_requests.insert(account_name.into(), count - 1);
    Ok(())
}

fn release_probe(health: &Option<HealthManager>, account_name: &str, owns_probe: bool) {
    if owns_probe && let Some(health) = health {
        health.release_request(account_name);
    }
}

pub(crate) fn book() -> Arc<Mutex<ClaimBook>> {
    Arc::new(Mutex::new(ClaimBook::default()))
}

/// Fail closed on a poisoned lock without discarding in-flight counts.
/// A previous holder panicking must not turn one bad path into quota drift:
/// the poisoned snapshot is preserved and new publishes are refused until
/// restart/recovery, while conversions/releases on preserved counts can still
/// drain. Poison is operator-visible via `tracing::error`.
fn lock_book(book: &Arc<Mutex<ClaimBook>>) -> std::sync::MutexGuard<'_, ClaimBook> {
    book.lock().unwrap_or_else(|error| {
        tracing::error!("claim book lock poisoned; new claims refused until restart");
        CLAIM_BOOK_POISONED.store(true, std::sync::atomic::Ordering::SeqCst);
        error.into_inner()
    })
}

pub(crate) fn is_claim_book_poisoned() -> bool {
    CLAIM_BOOK_POISONED.load(std::sync::atomic::Ordering::SeqCst)
}

/// The poison flag is process-wide, so the poison regression test restores
/// it afterwards: one poisoned book must not refuse claims in another test.
#[cfg(test)]
fn reset_claim_book_poison_flag() {
    CLAIM_BOOK_POISONED.store(false, std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn publish(
    book: &Arc<Mutex<ClaimBook>>,
    mut claim: SelectionClaim,
) -> Result<SelectionClaim, ClaimError> {
    if is_claim_book_poisoned() {
        return Err(ClaimError::Poisoned);
    }
    let mut state = lock_book(book);
    if is_claim_book_poisoned() {
        return Err(ClaimError::Poisoned);
    }
    // Bound leaked `Pending`/unreleased-`Converted` records: prune what is
    // releasable, then refuse rather than grow `claims` + `terminal_order`
    // without bound.
    prune_terminal_claims(&mut state);
    if state.claims.len() >= CLAIM_RECORD_HARD_CAP {
        // Capacity, not poison: the book is healthy, but every retained
        // record is still owed a reservation, so the refusal carries its
        // own outcome instead of the poison outcome.
        tracing::warn!(
            "claim book is at its retention cap; new claims are refused until a retained record settles"
        );
        return Err(ClaimError::CapacityExhausted);
    }
    // Fail closed on ID exhaustion: saturating would reuse `u64::MAX` and
    // overwrite the live claim while still incrementing `active_requests`.
    let Some(id) = state.next_id.checked_add(1) else {
        return Err(ClaimError::Poisoned);
    };
    state.next_id = id;
    // The right-hand side is evaluated before the entry is inserted, so the
    // `or_default` zero is the pre-increment value. Reordering these two
    // operands would turn the increment into a reset.
    *state
        .active_requests
        .entry(claim.account_name.clone())
        .or_default() = state
        .active_requests
        .get(&claim.account_name)
        .copied()
        .unwrap_or(0)
        .saturating_add(1);
    state.claims.insert(
        id,
        OwnedClaim {
            state: ClaimState::Pending,
            quota_released: false,
            converted: false,
        },
    );
    state.terminal_order.push_back(id);
    claim.id = id;
    claim.snapshot = Arc::new((*claim.snapshot).clone().with_local_claim_id(id));
    Ok(claim)
}

/// Upper bound on retained claim records and shared threshold read by the
/// `publish` guard and `prune_terminal_claims`: both engage at
/// `claims.len() >= CLAIM_RECORD_HARD_CAP`, so a full book is pruned before
/// publication refuses it.
const CLAIM_RECORD_HARD_CAP: usize = 4_096;

/// Alias used by the prune regression tests.
#[cfg(test)]
const CLAIM_RECORD_HARD_CAP_TEST: usize = CLAIM_RECORD_HARD_CAP;

fn prune_terminal_claims(book: &mut ClaimBook) {
    for _ in 0..book.terminal_order.len() {
        if book.claims.len() < CLAIM_RECORD_HARD_CAP {
            break;
        }
        let Some(id) = book.terminal_order.pop_front() else {
            break;
        };
        if book.claims.get(&id).is_some_and(|claim| {
            // A converted claim whose reservation is still outstanding keeps
            // its record: evicting it would strand `reserved_*` permanently,
            // because the later `release_quota_reservation` resolves the
            // record and fails with `UnknownAccount`.
            (claim.quota_released || !claim.converted)
                && matches!(claim.state, ClaimState::Released | ClaimState::RolledBack)
        }) {
            book.claims.remove(&id);
        } else {
            book.terminal_order.push_back(id);
        }
    }
}

pub(crate) fn active_snapshot(book: &Arc<Mutex<ClaimBook>>) -> BTreeMap<String, i64> {
    lock_book(book).active_requests.clone()
}

pub(crate) fn active_count(book: &Arc<Mutex<ClaimBook>>, account_name: &str) -> i64 {
    lock_book(book)
        .active_requests
        .get(account_name)
        .copied()
        .unwrap_or(0)
}

pub(crate) fn claim_ids(book: &Arc<Mutex<ClaimBook>>) -> usize {
    lock_book(book).claims.len()
}

#[cfg(test)]
mod tests {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{Arc, Mutex},
    };

    use super::{
        CLAIM_RECORD_HARD_CAP_TEST, ClaimBook, ClaimError, ClaimState, OwnedClaim, RoutingPlan,
        SelectionClaim, SelectionSnapshot, claim_ids, is_claim_book_poisoned,
        prune_terminal_claims, publish, reset_claim_book_poison_flag,
    };

    fn seed(book: &mut ClaimBook, id: u64, state: ClaimState, converted: bool, released: bool) {
        book.claims.insert(
            id,
            OwnedClaim {
                state,
                converted,
                quota_released: released,
            },
        );
        book.terminal_order.push_back(id);
    }

    /// A converted claim whose reservation is still owed must survive pruning;
    /// evicting it would strand `reserved_*` because the later
    /// `release_quota_reservation` resolves the record and fails.
    #[test]
    fn prune_keeps_a_converted_claim_whose_reservation_is_still_owed() {
        let mut book = ClaimBook::default();
        // Fill past the cap so pruning actually engages.
        for id in 0..CLAIM_RECORD_HARD_CAP_TEST as u64 {
            seed(&mut book, id, ClaimState::Released, false, true);
        }
        let owed = CLAIM_RECORD_HARD_CAP_TEST as u64;
        seed(&mut book, owed, ClaimState::Released, true, false);
        assert!(book.claims.len() > CLAIM_RECORD_HARD_CAP_TEST);

        prune_terminal_claims(&mut book);

        assert!(
            book.claims.contains_key(&owed),
            "a converted claim with an outstanding reservation must not be pruned"
        );
    }

    /// A fully settled terminal claim is still pruned once over the cap.
    #[test]
    fn prune_still_reaps_fully_settled_terminal_claims() {
        let mut book = ClaimBook::default();
        for id in 0..CLAIM_RECORD_HARD_CAP_TEST as u64 {
            seed(&mut book, id, ClaimState::Released, true, true);
        }
        let before = book.claims.len();
        prune_terminal_claims(&mut book);
        assert!(
            book.claims.len() <= CLAIM_RECORD_HARD_CAP_TEST,
            "settled claims must be reclaimed, saw {} before",
            before
        );
    }

    fn test_claim(book: Arc<Mutex<ClaimBook>>) -> SelectionClaim {
        SelectionClaim::new(
            1,
            "test-account".into(),
            "test-provider".into(),
            "test-model".into(),
            "test-model".into(),
            None,
            0,
            false,
            0,
            0,
            false,
            SelectionSnapshot::from_plan(RoutingPlan {
                requested_model_id: "test-model".into(),
                requested_provider_id: None,
                requested_protocol: None,
                request_surface: "test".into(),
                eligible_account_names: Vec::new(),
                candidates: Vec::new(),
                exclusions: Vec::new(),
                fairness: None,
                catalog_version: 0,
                health_version: 0,
            }),
            book,
            crate::quota::QuotaEstimator::default(),
            None,
            None,
        )
    }

    #[test]
    fn publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations() {
        let settled_book = super::book();
        {
            let mut state = settled_book.lock().unwrap();
            for id in 0..CLAIM_RECORD_HARD_CAP_TEST as u64 {
                seed(&mut state, id, ClaimState::Released, true, true);
            }
        }

        let published = publish(&settled_book, test_claim(settled_book.clone()))
            .expect("publish must reclaim a settled record at the cap");
        assert!(published.id() > 0);
        assert!(claim_ids(&settled_book) <= CLAIM_RECORD_HARD_CAP_TEST);

        let owed_book = super::book();
        {
            let mut state = owed_book.lock().unwrap();
            for id in 0..CLAIM_RECORD_HARD_CAP_TEST as u64 {
                seed(&mut state, id, ClaimState::Released, true, false);
            }
        }

        assert!(
            matches!(
                publish(&owed_book, test_claim(owed_book.clone())),
                Err(ClaimError::CapacityExhausted)
            ),
            "a full book with outstanding converted reservations must still refuse publication"
        );
        assert_eq!(claim_ids(&owed_book), CLAIM_RECORD_HARD_CAP_TEST);
    }

    /// A poisoned book still refuses every later publish with the poison
    /// outcome, so the capacity outcome cannot weaken the fail-closed
    /// behaviour a poisoned lock already had.
    #[test]
    fn poisoned_book_still_refuses_publication_with_the_poison_outcome() {
        let poisoned = super::book();
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let poisoned_result = catch_unwind(AssertUnwindSafe(|| {
            let _held = poisoned.lock().unwrap();
            panic!("intentional claim book mutex poison");
        }));
        std::panic::set_hook(previous_hook);
        assert!(
            poisoned_result.is_err(),
            "the claim book mutex must be poisoned"
        );

        let error = publish(&poisoned, test_claim(poisoned.clone()))
            .expect_err("a poisoned book refuses every publish");
        assert!(
            matches!(error, ClaimError::Poisoned),
            "a poisoned book must report poison, saw {error:?}"
        );
        assert!(
            is_claim_book_poisoned(),
            "poison must stay operator-visible"
        );

        // The flag is process-wide: restore it so no later test in this
        // binary inherits a poisoned book.
        reset_claim_book_poison_flag();
        assert!(!is_claim_book_poisoned());
    }
}
