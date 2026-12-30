//! Process-owned logical concurrency capacity registry.
//!
//! A permit is a count of live work for one of the three routing keys. Every
//! applicable key is acquired atomically in canonical order; a request that
//! cannot acquire all keys acquires none. Waiters are bounded per key and hold
//! no permit until promoted by a release. The registry is process-owned and
//! survives generation swaps.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::oneshot;

use crate::routing_policy::{CapacityKey, CapacityPermitPolicy};

const WAIT_BUCKET_BOUNDS_MS: [u64; 3] = [10, 100, 1_000];

fn wait_bucket(elapsed: Duration) -> usize {
    let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    WAIT_BUCKET_BOUNDS_MS
        .iter()
        .position(|bound| millis <= *bound)
        .unwrap_or(WAIT_BUCKET_BOUNDS_MS.len())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityKeyMetrics {
    pub key: CapacityKey,
    pub active: usize,
    pub max_observed: usize,
    pub queued: usize,
    pub wait_samples: [u64; 4],
    pub overflow_count: u64,
}

impl CapacityKeyMetrics {
    pub fn wait_count(&self) -> u64 {
        self.wait_samples.iter().sum()
    }
}

#[derive(Debug, Default)]
struct KeyState {
    active: usize,
    max_observed: usize,
    queue: VecDeque<u64>,
    wait_samples: [u64; 4],
    overflow_count: u64,
}

#[derive(Debug)]
struct WaiterState {
    permits: Vec<CapacityPermitPolicy>,
    blocked_key: CapacityKey,
    queued_at: Instant,
    queued: bool,
    granted: bool,
    notify: Option<oneshot::Sender<()>>,
}

#[derive(Debug, Default)]
struct RegistryState {
    next_waiter_id: u64,
    keys: BTreeMap<CapacityKey, KeyState>,
    waiters: BTreeMap<u64, WaiterState>,
    waiter_order: VecDeque<u64>,
}

/// Process-owned capacity counters, waiters, and metrics.
#[derive(Debug, Clone, Default)]
pub struct CapacityRegistry {
    inner: Arc<Mutex<RegistryState>>,
}

impl CapacityRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Acquire every permit atomically, enqueue once when every key has queue
    /// room, or overflow immediately when any key is full or cannot wait.
    pub fn acquire(&self, account_name: &str, permits: &[CapacityPermitPolicy]) -> CapacityAcquire {
        let permits = normalized_permits(permits);
        if permits.is_empty() {
            return CapacityAcquire::Acquired(CapacityLease::empty(self.clone()));
        }
        let mut state = lock_state(&self.inner);
        let blocked = permits.iter().find(|permit| {
            state.keys.get(&permit.key).map_or(0, |key| key.active) >= permit.max_concurrent
        });
        let Some(blocked) = blocked else {
            let keys = increment_active(&mut state, &permits);
            return CapacityAcquire::Acquired(CapacityLease::new(self.clone(), keys));
        };
        let unavailable = permits.iter().find(|permit| {
            let key = state.keys.get(&permit.key);
            let queued = key.map_or(0, |key| key.queue.len());
            permit.wait_budget_ms == 0 || permit.queue_depth == 0 || queued >= permit.queue_depth
        });
        if let Some(unavailable) = unavailable {
            let queue_full = state
                .keys
                .get(&unavailable.key)
                .is_some_and(|key| key.queue.len() >= unavailable.queue_depth)
                && unavailable.queue_depth > 0;
            state
                .keys
                .entry(unavailable.key.clone())
                .or_default()
                .overflow_count += 1;
            return CapacityAcquire::Overflow(CapacityOverflow {
                key: unavailable.key.clone(),
                queue_full,
            });
        }
        let blocked_key = blocked.key.clone();
        let wait_budget_ms = permits
            .iter()
            .map(|permit| permit.wait_budget_ms)
            .min()
            .unwrap_or(0);
        let waiter_id = state.next_waiter_id;
        state.next_waiter_id = state.next_waiter_id.saturating_add(1);
        let (notify, receiver) = oneshot::channel();
        for permit in &permits {
            state
                .keys
                .entry(permit.key.clone())
                .or_default()
                .queue
                .push_back(waiter_id);
        }
        state.waiters.insert(
            waiter_id,
            WaiterState {
                permits,
                blocked_key: blocked_key.clone(),
                queued_at: Instant::now(),
                queued: true,
                granted: false,
                notify: Some(notify),
            },
        );
        state.waiter_order.push_back(waiter_id);
        CapacityAcquire::Queued(CapacityWait {
            registry: self.clone(),
            waiter_id,
            account_name: account_name.to_owned(),
            blocked_key,
            wait_budget_ms,
            receiver: Some(receiver),
            settled: false,
        })
    }

    /// Return every key's current counters and bounded metrics.
    pub fn metrics(&self) -> Vec<CapacityKeyMetrics> {
        let state = lock_state(&self.inner);
        state
            .keys
            .iter()
            .map(|(key, state)| CapacityKeyMetrics {
                key: key.clone(),
                active: state.active,
                max_observed: state.max_observed,
                queued: state.queue.len(),
                wait_samples: state.wait_samples,
                overflow_count: state.overflow_count,
            })
            .collect()
    }

    pub fn active_count(&self, key: &CapacityKey) -> usize {
        lock_state(&self.inner)
            .keys
            .get(key)
            .map_or(0, |state| state.active)
    }

    pub fn queued_count(&self, key: &CapacityKey) -> usize {
        lock_state(&self.inner)
            .keys
            .get(key)
            .map_or(0, |state| state.queue.len())
    }

    fn release_keys(&self, keys: &[CapacityKey]) {
        let mut state = lock_state(&self.inner);
        for key in keys {
            if let Some(key_state) = state.keys.get_mut(key) {
                key_state.active = key_state.active.saturating_sub(1);
            }
        }
        promote_waiters(&mut state);
    }

    fn complete_wait(&self, waiter_id: u64, timed_out: bool) -> CapacityWaitOutcome {
        let mut state = lock_state(&self.inner);
        let Some(waiter) = state.waiters.remove(&waiter_id) else {
            return CapacityWaitOutcome::TimedOut;
        };
        if waiter.granted {
            if timed_out {
                for key in &waiter.permits {
                    if let Some(key_state) = state.keys.get_mut(&key.key) {
                        key_state.active = key_state.active.saturating_sub(1);
                    }
                }
                state
                    .keys
                    .entry(waiter.blocked_key.clone())
                    .or_default()
                    .overflow_count += 1;
                promote_waiters(&mut state);
                return CapacityWaitOutcome::TimedOut;
            }
            let keys = waiter
                .permits
                .iter()
                .map(|permit| permit.key.clone())
                .collect();
            return CapacityWaitOutcome::Granted(CapacityLease::new(self.clone(), keys));
        }
        remove_queued_waiter(&mut state, waiter_id, &waiter.permits);
        if timed_out {
            state
                .keys
                .entry(waiter.blocked_key.clone())
                .or_default()
                .overflow_count += 1;
        }
        record_wait(&mut state, &waiter);
        promote_waiters(&mut state);
        CapacityWaitOutcome::TimedOut
    }

    fn cancel_waiter(&self, waiter_id: u64) {
        let mut state = lock_state(&self.inner);
        let Some(waiter) = state.waiters.remove(&waiter_id) else {
            return;
        };
        if waiter.granted {
            for permit in &waiter.permits {
                if let Some(key_state) = state.keys.get_mut(&permit.key) {
                    key_state.active = key_state.active.saturating_sub(1);
                }
            }
            promote_waiters(&mut state);
        } else if waiter.queued {
            remove_queued_waiter(&mut state, waiter_id, &waiter.permits);
        }
    }
}

fn normalized_permits(permits: &[CapacityPermitPolicy]) -> Vec<CapacityPermitPolicy> {
    let mut normalized: BTreeMap<CapacityKey, CapacityPermitPolicy> = BTreeMap::new();
    for permit in permits {
        if permit.max_concurrent == 0 {
            continue;
        }
        normalized
            .entry(permit.key.clone())
            .and_modify(|existing| {
                existing.max_concurrent = existing.max_concurrent.min(permit.max_concurrent);
                existing.queue_depth = existing.queue_depth.min(permit.queue_depth);
                existing.wait_budget_ms = existing.wait_budget_ms.min(permit.wait_budget_ms);
            })
            .or_insert_with(|| permit.clone());
    }
    normalized.into_values().collect()
}

fn increment_active(
    state: &mut RegistryState,
    permits: &[CapacityPermitPolicy],
) -> Vec<CapacityKey> {
    let mut keys = Vec::with_capacity(permits.len());
    for permit in permits {
        let key_state = state.keys.entry(permit.key.clone()).or_default();
        key_state.active = key_state.active.saturating_add(1);
        key_state.max_observed = key_state.max_observed.max(key_state.active);
        keys.push(permit.key.clone());
    }
    keys
}

fn remove_queued_waiter(
    state: &mut RegistryState,
    waiter_id: u64,
    permits: &[CapacityPermitPolicy],
) {
    for permit in permits {
        if let Some(key_state) = state.keys.get_mut(&permit.key) {
            key_state.queue.retain(|queued| *queued != waiter_id);
        }
    }
    state.waiter_order.retain(|queued| *queued != waiter_id);
}

fn record_wait(state: &mut RegistryState, waiter: &WaiterState) {
    let elapsed = waiter.queued_at.elapsed();
    let bucket = wait_bucket(elapsed);
    for permit in &waiter.permits {
        let key_state = state.keys.entry(permit.key.clone()).or_default();
        key_state.wait_samples[bucket] = key_state.wait_samples[bucket].saturating_add(1);
    }
}

fn promote_waiters(state: &mut RegistryState) {
    let queued = state.waiter_order.len();
    for _ in 0..queued {
        let Some(waiter_id) = state.waiter_order.pop_front() else {
            break;
        };
        let fits = state.waiters.get(&waiter_id).is_some_and(|waiter| {
            !waiter.granted
                && waiter.queued
                && waiter.permits.iter().all(|permit| {
                    state.keys.get(&permit.key).map_or(0, |key| key.active) < permit.max_concurrent
                })
        });
        if fits {
            let Some(waiter) = state.waiters.get_mut(&waiter_id) else {
                continue;
            };
            waiter.queued = false;
            waiter.granted = true;
            for permit in &waiter.permits {
                let key_state = state.keys.entry(permit.key.clone()).or_default();
                key_state.queue.retain(|queued| *queued != waiter_id);
                key_state.active = key_state.active.saturating_add(1);
                key_state.max_observed = key_state.max_observed.max(key_state.active);
                let bucket = wait_bucket(waiter.queued_at.elapsed());
                key_state.wait_samples[bucket] = key_state.wait_samples[bucket].saturating_add(1);
            }
            if let Some(notify) = waiter.notify.take() {
                let _ = notify.send(());
            }
        } else if state.waiters.contains_key(&waiter_id) {
            state.waiter_order.push_back(waiter_id);
        }
    }
}

fn lock_state(inner: &Arc<Mutex<RegistryState>>) -> std::sync::MutexGuard<'_, RegistryState> {
    inner.lock().unwrap_or_else(|error| error.into_inner())
}

/// One synchronous acquisition outcome.
#[derive(Debug)]
pub enum CapacityAcquire {
    Acquired(CapacityLease),
    Queued(CapacityWait),
    Overflow(CapacityOverflow),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapacityOverflow {
    pub key: CapacityKey,
    pub queue_full: bool,
}

/// A bounded permit lease. Release is idempotent and also runs on drop as the
/// cancellation backstop.
#[derive(Debug)]
pub struct CapacityLease {
    registry: CapacityRegistry,
    keys: Vec<CapacityKey>,
    released: AtomicBool,
}

impl CapacityLease {
    fn new(registry: CapacityRegistry, keys: Vec<CapacityKey>) -> Self {
        Self {
            registry,
            keys,
            released: AtomicBool::new(false),
        }
    }

    fn empty(registry: CapacityRegistry) -> Self {
        Self::new(registry, Vec::new())
    }

    pub fn keys(&self) -> &[CapacityKey] {
        &self.keys
    }

    pub fn is_released(&self) -> bool {
        self.released.load(Ordering::Acquire)
    }

    pub fn release(&self) {
        if !self.released.swap(true, Ordering::AcqRel) {
            self.registry.release_keys(&self.keys);
        }
    }
}

impl Drop for CapacityLease {
    fn drop(&mut self) {
        self.release();
    }
}

/// One queued waiter. Dropping it cancels the wait and releases a grant that
/// arrived before the request consumed it.
pub struct CapacityWait {
    registry: CapacityRegistry,
    waiter_id: u64,
    account_name: String,
    blocked_key: CapacityKey,
    wait_budget_ms: u64,
    receiver: Option<oneshot::Receiver<()>>,
    settled: bool,
}

impl std::fmt::Debug for CapacityWait {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CapacityWait")
            .field("waiter_id", &self.waiter_id)
            .field("account_name", &self.account_name)
            .field("blocked_key", &self.blocked_key)
            .field("wait_budget_ms", &self.wait_budget_ms)
            .finish()
    }
}

impl CapacityWait {
    pub fn account_name(&self) -> &str {
        &self.account_name
    }

    pub fn blocked_key(&self) -> &CapacityKey {
        &self.blocked_key
    }

    pub fn wait_budget_ms(&self) -> u64 {
        self.wait_budget_ms
    }

    pub fn cancel(mut self) {
        if !self.settled {
            self.registry.cancel_waiter(self.waiter_id);
            self.settled = true;
        }
    }

    /// Wait up to the admitted budget. A promotion reserves the permits before
    /// the notification, so a timed-out or cancelled request releases them.
    pub async fn wait(mut self) -> CapacityWaitOutcome {
        let timed_out = match self.receiver.take() {
            Some(receiver) => {
                match tokio::time::timeout(Duration::from_millis(self.wait_budget_ms), receiver)
                    .await
                {
                    Ok(Ok(())) => false,
                    Ok(Err(_)) | Err(_) => true,
                }
            }
            None => true,
        };
        let outcome = self.registry.complete_wait(self.waiter_id, timed_out);
        self.settled = true;
        outcome
    }
}

impl Drop for CapacityWait {
    fn drop(&mut self) {
        if !self.settled {
            self.registry.cancel_waiter(self.waiter_id);
        }
    }
}

#[derive(Debug)]
pub enum CapacityWaitOutcome {
    Granted(CapacityLease),
    TimedOut,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permit(
        key: CapacityKey,
        max_concurrent: usize,
        queue_depth: usize,
        wait_budget_ms: u64,
    ) -> CapacityPermitPolicy {
        CapacityPermitPolicy {
            key,
            max_concurrent,
            queue_depth,
            wait_budget_ms,
        }
    }

    fn provider() -> CapacityKey {
        CapacityKey::Provider("provider-a".into())
    }

    fn provider_model() -> CapacityKey {
        CapacityKey::ProviderModel {
            provider_id: "provider-a".into(),
            model_id: "model-a".into(),
        }
    }

    fn account(name: &str) -> CapacityKey {
        CapacityKey::Account(name.into())
    }

    fn key_metrics(registry: &CapacityRegistry, key: &CapacityKey) -> CapacityKeyMetrics {
        registry
            .metrics()
            .into_iter()
            .find(|metrics| metrics.key == *key)
            .expect("key metrics exist")
    }

    #[test]
    fn canonical_order_acquires_every_key_and_release_is_idempotent() {
        let registry = CapacityRegistry::new();
        let permits = vec![
            permit(account("account-a"), 1, 1, 100),
            permit(provider_model(), 1, 1, 100),
            permit(provider(), 1, 1, 100),
        ];
        let CapacityAcquire::Acquired(lease) = registry.acquire("account-a", &permits) else {
            panic!("permit is available");
        };
        assert_eq!(
            lease.keys(),
            &[provider(), provider_model(), account("account-a")],
            "every acquisition uses the canonical key order"
        );
        assert_eq!(registry.active_count(&provider()), 1);
        assert_eq!(registry.active_count(&provider_model()), 1);
        assert_eq!(registry.active_count(&account("account-a")), 1);
        assert_eq!(
            registry.metrics().len(),
            3,
            "one metric entry exists per acquired key"
        );
        assert!(
            registry
                .metrics()
                .iter()
                .all(|metrics| metrics.max_observed == 1)
        );

        lease.release();
        assert!(lease.is_released());
        assert_eq!(registry.active_count(&provider()), 0);
        assert_eq!(registry.active_count(&provider_model()), 0);
        assert_eq!(registry.active_count(&account("account-a")), 0);
        lease.release();
        drop(lease);
        assert_eq!(
            registry.active_count(&provider()),
            0,
            "a double release and drop never decrement twice"
        );
        assert_eq!(key_metrics(&registry, &provider()).max_observed, 1);
    }

    #[test]
    fn a_blocked_key_admits_no_other_key_and_cancel_leaves_no_waiter() {
        let registry = CapacityRegistry::new();
        let held = match registry.acquire("account-a", &[permit(provider(), 1, 1, 100)]) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("unexpected acquisition: {other:?}"),
        };
        let permits = vec![
            permit(account("account-b"), 1, 1, 100),
            permit(provider(), 1, 1, 100),
        ];
        let wait = match registry.acquire("account-b", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("expected queued: {other:?}"),
        };
        assert_eq!(wait.blocked_key(), &provider());
        assert_eq!(wait.account_name(), "account-b");
        assert_eq!(
            registry.active_count(&account("account-b")),
            0,
            "a queued acquisition increments no other key"
        );
        assert_eq!(registry.queued_count(&account("account-b")), 1);
        assert_eq!(registry.queued_count(&provider()), 1);

        wait.cancel();
        assert_eq!(registry.queued_count(&account("account-b")), 0);
        assert_eq!(registry.queued_count(&provider()), 0);
        assert_eq!(registry.active_count(&account("account-b")), 0);
        held.release();
        assert_eq!(registry.active_count(&provider()), 0);
    }

    #[test]
    fn bounded_queue_overflows_immediately_when_full_or_unwaitable() {
        let registry = CapacityRegistry::new();
        let permits = vec![permit(provider(), 1, 1, 500)];
        let held = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("first acquisition: {other:?}"),
        };
        let queued = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("queue depth admits one waiter: {other:?}"),
        };
        let overflow = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Overflow(overflow) => overflow,
            other => panic!("full queue overflows: {other:?}"),
        };
        assert_eq!(overflow.key, provider());
        assert!(overflow.queue_full);
        assert_eq!(registry.queued_count(&provider()), 1);
        assert_eq!(key_metrics(&registry, &provider()).overflow_count, 1);
        queued.cancel();

        let zero_budget = vec![permit(provider(), 1, 1, 0)];
        let overflow = match registry.acquire("account-a", &zero_budget) {
            CapacityAcquire::Overflow(overflow) => overflow,
            other => panic!("zero budget overflows: {other:?}"),
        };
        assert_eq!(overflow.key, provider());
        assert!(!overflow.queue_full);
        assert_eq!(registry.queued_count(&provider()), 0);
        assert_eq!(key_metrics(&registry, &provider()).overflow_count, 2);
        held.release();
    }

    #[tokio::test]
    async fn release_promotes_waiters_in_fifo_order_under_the_admitted_cap() {
        let registry = CapacityRegistry::new();
        let permits = vec![permit(provider(), 1, 2, 500)];
        let held = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("first acquisition: {other:?}"),
        };
        let first = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("first waiter: {other:?}"),
        };
        let second = match registry.acquire("account-b", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("second waiter: {other:?}"),
        };
        assert_eq!(registry.queued_count(&provider()), 2);

        held.release();
        assert_eq!(
            registry.active_count(&provider()),
            1,
            "the first waiter is promoted synchronously and reserves the permit"
        );
        assert_eq!(registry.queued_count(&provider()), 1);
        second.cancel();
        assert_eq!(registry.queued_count(&provider()), 0);

        let lease = match first.wait().await {
            CapacityWaitOutcome::Granted(lease) => lease,
            CapacityWaitOutcome::TimedOut => panic!("the promoted waiter is granted"),
        };
        assert_eq!(lease.keys(), &[provider()]);
        assert_eq!(registry.active_count(&provider()), 1);
        lease.release();
        assert_eq!(registry.active_count(&provider()), 0);
    }

    #[tokio::test]
    async fn cancelled_or_dropped_grant_releases_the_reserved_permit() {
        let registry = CapacityRegistry::new();
        let permits = vec![permit(provider(), 1, 1, 500)];

        let held = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("first acquisition: {other:?}"),
        };
        let cancelled = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("first waiter: {other:?}"),
        };
        held.release();
        assert_eq!(registry.active_count(&provider()), 1);
        assert_eq!(registry.queued_count(&provider()), 0);
        cancelled.cancel();
        assert_eq!(
            registry.active_count(&provider()),
            0,
            "cancelling an already granted waiter releases the reserved permit"
        );

        let held = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("second acquisition: {other:?}"),
        };
        let dropped = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("second waiter: {other:?}"),
        };
        held.release();
        assert_eq!(registry.active_count(&provider()), 1);
        drop(dropped);
        assert_eq!(
            registry.active_count(&provider()),
            0,
            "dropping a granted waiter releases the reserved permit"
        );
    }

    #[tokio::test]
    async fn wait_budget_timeout_records_the_wait_and_overflow() {
        let registry = CapacityRegistry::new();
        let permits = vec![permit(provider(), 1, 1, 1)];
        let held = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("first acquisition: {other:?}"),
        };
        let wait = match registry.acquire("account-a", &permits) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("waiter: {other:?}"),
        };
        assert!(matches!(wait.wait().await, CapacityWaitOutcome::TimedOut));
        assert_eq!(registry.queued_count(&provider()), 0);
        assert_eq!(registry.active_count(&provider()), 1);
        let metrics = key_metrics(&registry, &provider());
        assert_eq!(metrics.overflow_count, 1);
        assert_eq!(metrics.wait_count(), 1);
        assert_eq!(metrics.max_observed, 1);
        held.release();
        assert_eq!(registry.active_count(&provider()), 0);
    }

    #[tokio::test]
    async fn opposite_input_orders_share_one_canonical_order_and_complete() {
        let registry = CapacityRegistry::new();
        let first_order = vec![
            permit(account("account-a"), 1, 1, 500),
            permit(provider(), 1, 1, 500),
        ];
        let second_order = vec![
            permit(provider(), 1, 1, 500),
            permit(account("account-a"), 1, 1, 500),
        ];
        let held = match registry.acquire("account-a", &first_order) {
            CapacityAcquire::Acquired(lease) => lease,
            other => panic!("first acquisition: {other:?}"),
        };
        assert_eq!(held.keys(), &[provider(), account("account-a")]);
        let wait = match registry.acquire("account-a", &second_order) {
            CapacityAcquire::Queued(wait) => wait,
            other => panic!("opposite order queues without partial acquisition: {other:?}"),
        };
        assert_eq!(registry.active_count(&provider()), 1);
        assert_eq!(registry.active_count(&account("account-a")), 1);
        assert_eq!(wait.blocked_key(), &provider());

        held.release();
        assert_eq!(registry.active_count(&provider()), 1);
        assert_eq!(registry.active_count(&account("account-a")), 1);
        let lease = match wait.wait().await {
            CapacityWaitOutcome::Granted(lease) => lease,
            CapacityWaitOutcome::TimedOut => panic!("the opposite-order request completes"),
        };
        assert_eq!(lease.keys(), &[provider(), account("account-a")]);
        lease.release();
        assert_eq!(registry.active_count(&provider()), 0);
        assert_eq!(registry.active_count(&account("account-a")), 0);
    }
}
