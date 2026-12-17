//! EggPool-owned bounded semantic affinity around the neutral routing crate.
//!
//! Policy compilation, registry semantics, and session identity primitives
//! live in `eggpool-model-routing`. This module retains only the application
//! cache because its Tokio single-flight behavior is an EggPool runtime
//! concern and is not yet required by downstream consumers.

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
    time::Instant,
};

use eggpool_model_routing::SessionIdentity;
use tokio::sync::watch;

pub use eggpool_model_routing::{
    AFFINITY_SESSION_HEADER_MAX_BYTES, AUTOMATIC_FIRST_USER_MIN_BYTES, AUTOMATIC_PREFIX_MAX_BYTES,
    AffinityIdentityInput, COMPILED_POLICY_MAX_BYTES, CompiledModelRoute, CompiledModelRouter,
    ConversationPrefix, ConversationTextFragment, ModelRoutePolicy, ModelRouterPolicy,
    ModelRouterRegistry, SELECTOR_PROTOCOL_VERSION, SessionSource, automatic_session_identity,
    session_identity_from_header,
};

pub fn compile_model_router(
    virtual_model: &str,
    router: &crate::config::ModelRouterConfig,
) -> Result<CompiledModelRouter, crate::config::ConfigError> {
    eggpool_model_routing::compile_model_router(
        virtual_model,
        &crate::config::model_router_policy(router),
    )
    .map_err(|error| crate::config::ConfigError::validation(error.to_string()))
}

pub const AFFINITY_CACHE_MAX_ENTRIES: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffinityDecisionSource {
    Selector,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AffinitySelection {
    pub virtual_model: String,
    pub route_id: String,
    pub route_label: String,
    pub concrete_model: String,
    pub source: AffinityDecisionSource,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AffinityDecision {
    pub virtual_model: String,
    pub router_fingerprint: String,
    pub session_digest: [u8; 32],
    pub route_id: String,
    pub route_label: String,
    pub concrete_model: String,
    pub source: AffinityDecisionSource,
    pub expires_at_monotonic: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AffinityResolution {
    pub decision: AffinityDecision,
    pub cache_hit: bool,
    pub single_flight_join: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffinityStats {
    pub hits: u64,
    pub misses: u64,
    pub expirations: u64,
    pub evictions: u64,
    pub single_flight_leaders: u64,
    pub single_flight_joins: u64,
    pub entry_count: usize,
    pub inflight_key_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffinityError {
    InvalidSelection,
    SelectorFailed,
}

impl fmt::Display for AffinityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSelection => {
                formatter.write_str("model-router selection is not in the compiled route map")
            }
            Self::SelectorFailed => formatter.write_str("model-router selector failed"),
        }
    }
}

impl std::error::Error for AffinityError {}

#[derive(Clone, Hash, PartialEq, Eq)]
struct AffinityKey {
    virtual_model: String,
    fingerprint: String,
    session_digest: [u8; 32],
}

#[derive(Clone)]
enum FlightResult {
    Succeeded(AffinityDecision),
    Failed(AffinityError),
    Aborted,
}

struct Flight {
    result: watch::Sender<Option<FlightResult>>,
}

struct CachedDecision {
    decision: AffinityDecision,
    lru_slot: usize,
}

struct LruNode {
    key: AffinityKey,
    previous: Option<usize>,
    next: Option<usize>,
}

struct AffinityState {
    entries: HashMap<AffinityKey, CachedDecision>,
    lru_nodes: Vec<Option<LruNode>>,
    free_lru_slots: Vec<usize>,
    lru_head: Option<usize>,
    lru_tail: Option<usize>,
    flights: HashMap<AffinityKey, Arc<Flight>>,
    stats: AffinityStats,
}

impl AffinityState {
    fn lru_node_mut(&mut self, slot: usize) -> Option<&mut LruNode> {
        self.lru_nodes.get_mut(slot)?.as_mut()
    }

    fn append_mru(&mut self, key: AffinityKey) -> usize {
        // A recycled slot must be inside storage and currently empty; a
        // stale free-list entry falls back to a fresh slot so a live node is
        // never aliased.
        let slot = match self.free_lru_slots.pop() {
            Some(slot) if slot < self.lru_nodes.len() && self.lru_nodes[slot].is_none() => slot,
            Some(_) => {
                debug_assert!(false, "affinity LRU free list holds a live slot");
                self.lru_nodes.len()
            }
            None => self.lru_nodes.len(),
        };
        if slot == self.lru_nodes.len() {
            self.lru_nodes.push(None);
        }
        self.lru_nodes[slot] = Some(LruNode {
            key,
            previous: self.lru_tail,
            next: None,
        });
        if let Some(tail) = self.lru_tail {
            if let Some(node) = self.lru_node_mut(tail) {
                node.next = Some(slot);
            } else {
                // Corrupt tail link: restart the list from this slot rather
                // than panicking the holder of the affinity lock.
                debug_assert!(false, "affinity LRU tail link is missing");
                self.lru_head = Some(slot);
            }
        } else {
            self.lru_head = Some(slot);
        }
        self.lru_tail = Some(slot);
        slot
    }

    fn unlink(&mut self, slot: usize) -> Option<LruNode> {
        let node = self.lru_nodes.get_mut(slot)?.take()?;
        if let Some(previous) = node.previous {
            if let Some(previous) = self.lru_node_mut(previous) {
                previous.next = node.next;
            } else {
                debug_assert!(false, "affinity LRU previous link is missing");
            }
        } else {
            self.lru_head = node.next;
        }
        if let Some(next) = node.next {
            if let Some(next) = self.lru_node_mut(next) {
                next.previous = node.previous;
            } else {
                debug_assert!(false, "affinity LRU next link is missing");
            }
        } else {
            self.lru_tail = node.previous;
        }
        Some(node)
    }

    fn move_to_mru(&mut self, slot: usize) {
        if self.lru_tail == Some(slot) {
            return;
        }
        let Some(node) = self.unlink(slot) else {
            // Missing slot: the cached entry still counts as a hit, it just
            // loses this promotion. Fail closed without panicking.
            debug_assert!(false, "affinity LRU promotion missed its slot");
            return;
        };
        self.lru_nodes[slot] = Some(LruNode {
            key: node.key,
            previous: self.lru_tail,
            next: None,
        });
        if let Some(tail) = self.lru_tail {
            if let Some(tail_node) = self.lru_nodes[tail].as_mut() {
                tail_node.next = Some(slot);
            } else {
                // Dangling tail: the promoted entry is already linked as the
                // new tail, it just loses the predecessor link. Fail closed
                // without panicking.
                debug_assert!(false, "affinity LRU tail link is missing");
            }
        } else {
            self.lru_head = Some(slot);
        }
        self.lru_tail = Some(slot);
    }

    fn remove_entry(&mut self, key: &AffinityKey) -> Option<CachedDecision> {
        let entry = self.entries.remove(key)?;
        // The map removal already happened: a missing slot only skips link
        // repair, and the slot is recycled only when it was occupied so the
        // free list never aliases a live slot.
        if self.unlink(entry.lru_slot).is_some() {
            self.free_lru_slots.push(entry.lru_slot);
        } else {
            debug_assert!(false, "affinity LRU removal missed its slot");
        }
        Some(entry)
    }
}

struct FlightGuard {
    owner: Arc<Mutex<AffinityState>>,
    key: AffinityKey,
    flight: Arc<Flight>,
    armed: bool,
}

impl Drop for FlightGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut state = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if state
            .flights
            .get(&self.key)
            .is_some_and(|flight| Arc::ptr_eq(flight, &self.flight))
        {
            state.flights.remove(&self.key);
            self.flight.result.send_replace(Some(FlightResult::Aborted));
        }
        self.armed = false;
    }
}

pub struct ModelRouterAffinity {
    max_entries: usize,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    state: Arc<Mutex<AffinityState>>,
}

impl fmt::Debug for ModelRouterAffinity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModelRouterAffinity")
            .field("max_entries", &self.max_entries)
            .field("stats", &self.stats())
            .finish()
    }
}

impl ModelRouterAffinity {
    pub fn new() -> Self {
        let origin = Instant::now();
        Self::with_clock(AFFINITY_CACHE_MAX_ENTRIES, move || {
            origin.elapsed().as_secs_f64()
        })
    }

    pub fn with_capacity(max_entries: usize) -> Self {
        let origin = Instant::now();
        Self::with_clock(max_entries, move || origin.elapsed().as_secs_f64())
    }

    pub fn with_clock<F>(max_entries: usize, clock: F) -> Self
    where
        F: Fn() -> f64 + Send + Sync + 'static,
    {
        let max_entries = max_entries.max(1);
        Self {
            max_entries,
            clock: Arc::new(clock),
            state: Arc::new(Mutex::new(AffinityState {
                entries: HashMap::new(),
                lru_nodes: Vec::new(),
                free_lru_slots: Vec::new(),
                lru_head: None,
                lru_tail: None,
                flights: HashMap::new(),
                stats: AffinityStats {
                    hits: 0,
                    misses: 0,
                    expirations: 0,
                    evictions: 0,
                    single_flight_leaders: 0,
                    single_flight_joins: 0,
                    entry_count: 0,
                    inflight_key_count: 0,
                },
            })),
        }
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// Read a still-valid decision without invoking selection. The current
    /// compiled route map is checked before a hit is returned.
    pub fn get(
        &self,
        router: &CompiledModelRouter,
        identity: &SessionIdentity,
    ) -> Option<AffinityDecision> {
        self.lookup(&Self::key(router, identity), router)
    }

    pub fn stats(&self) -> AffinityStats {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.stats.entry_count = state.entries.len();
        state.stats.inflight_key_count = state.flights.len();
        state.stats
    }

    fn key(router: &CompiledModelRouter, identity: &SessionIdentity) -> AffinityKey {
        AffinityKey {
            virtual_model: router.virtual_model.clone(),
            fingerprint: router.config_fingerprint.clone(),
            session_digest: identity.digest,
        }
    }

    fn valid_cached_target(router: &CompiledModelRouter, decision: &AffinityDecision) -> bool {
        router
            .route_by_id
            .get(&decision.route_id)
            .is_some_and(|route| {
                route.label == decision.route_label
                    && route.model == decision.concrete_model
                    && decision.virtual_model == router.virtual_model
            })
    }

    fn lookup(&self, key: &AffinityKey, router: &CompiledModelRouter) -> Option<AffinityDecision> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let now = (self.clock)();
        let Some(entry) = state.entries.get(key) else {
            state.stats.misses += 1;
            return None;
        };
        let slot = entry.lru_slot;
        let decision = entry.decision.clone();
        // Non-finite expiry never satisfies `<= now` (NaN is unordered), which
        // would make the entry immortal: treat it as an immediate miss.
        if !decision.expires_at_monotonic.is_finite() || decision.expires_at_monotonic <= now {
            state.remove_entry(key);
            state.stats.expirations += 1;
            state.stats.misses += 1;
            return None;
        }
        if !Self::valid_cached_target(router, &decision) {
            state.remove_entry(key);
            state.stats.misses += 1;
            return None;
        }
        state.move_to_mru(slot);
        state.stats.hits += 1;
        Some(decision)
    }

    fn cleanup_expired(&self, state: &mut AffinityState, limit: usize) {
        let now = (self.clock)();
        let mut checked = 0;
        let mut cursor = state.lru_head;
        while let Some(slot) = cursor {
            if checked >= limit {
                break;
            }
            checked += 1;
            let Some(node) = state.lru_nodes.get(slot).and_then(|node| node.as_ref()) else {
                // Corrupt cursor: this scan is opportunistic and reruns on the
                // next store, so stop here instead of panicking.
                debug_assert!(false, "affinity LRU expiry scan missed its slot");
                break;
            };
            let key = node.key.clone();
            let next = node.next;
            if state.entries.get(&key).is_some_and(|entry| {
                !entry.decision.expires_at_monotonic.is_finite()
                    || entry.decision.expires_at_monotonic <= now
            }) {
                state.remove_entry(&key);
                state.stats.expirations += 1;
            }
            cursor = next;
        }
    }

    fn store(&self, key: AffinityKey, decision: AffinityDecision) {
        // Non-finite or non-positive TTLs must not create sticky entries:
        // without this a NaN expiry would never compare `<= now` and live
        // forever. The caller still returns the fresh decision uncached.
        if !decision.expires_at_monotonic.is_finite() {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.cleanup_expired(&mut state, 16);
        state.remove_entry(&key);
        while state.entries.len() >= self.max_entries {
            // Every iteration must remove an entry, or this loop would spin
            // forever holding the affinity lock.
            let Some(oldest) = state.lru_head else { break };
            let Some(head_key) = state
                .lru_nodes
                .get(oldest)
                .and_then(|node| node.as_ref())
                .map(|node| node.key.clone())
            else {
                // Corrupt head with no recoverable successor: abandon the
                // list so the loop terminates. Orphaned entries stay
                // reachable by key and expire through the normal path.
                debug_assert!(false, "affinity LRU eviction missed its head");
                if oldest < state.lru_nodes.len() {
                    state.lru_nodes[oldest] = None;
                    state.free_lru_slots.push(oldest);
                }
                state.lru_head = None;
                state.lru_tail = None;
                break;
            };
            if state.remove_entry(&head_key).is_none() {
                // The head is not in `entries`: the two structures disagree.
                // Clear the head node in place so the loop still makes
                // progress. (Never `Vec::remove` here: it would shift every
                // slot index that live entries point at.)
                let next = state.lru_nodes[oldest].as_ref().and_then(|node| node.next);
                state.lru_head = next;
                state.lru_nodes[oldest] = None;
                state.free_lru_slots.push(oldest);
                continue;
            }
            state.stats.evictions += 1;
        }
        let slot = state.append_mru(key.clone());
        state.entries.insert(
            key,
            CachedDecision {
                decision,
                lru_slot: slot,
            },
        );
    }

    fn decision_from_selection(
        router: &CompiledModelRouter,
        identity: &SessionIdentity,
        selection: AffinitySelection,
        expires_at_monotonic: f64,
    ) -> Result<AffinityDecision, AffinityError> {
        let Some(route) = router.route_by_id.get(&selection.route_id) else {
            return Err(AffinityError::InvalidSelection);
        };
        if selection.virtual_model != router.virtual_model
            || route.label != selection.route_label
            || route.model != selection.concrete_model
        {
            return Err(AffinityError::InvalidSelection);
        }
        Ok(AffinityDecision {
            virtual_model: router.virtual_model.clone(),
            router_fingerprint: router.config_fingerprint.clone(),
            session_digest: identity.digest,
            route_id: route.route_id.clone(),
            route_label: route.label.clone(),
            concrete_model: route.model.clone(),
            source: selection.source,
            expires_at_monotonic,
        })
    }

    pub async fn resolve<F, Fut>(
        &self,
        router: &CompiledModelRouter,
        identity: &SessionIdentity,
        selector: F,
    ) -> Result<AffinityResolution, AffinityError>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<AffinitySelection, AffinityError>>,
    {
        if !router.sticky {
            let selection = selector().await?;
            let decision = Self::decision_from_selection(
                router,
                identity,
                selection,
                (self.clock)() + router.affinity_ttl_s,
            )?;
            return Ok(AffinityResolution {
                decision,
                cache_hit: false,
                single_flight_join: false,
            });
        }
        let key = Self::key(router, identity);
        let mut selector = Some(selector);
        loop {
            if let Some(decision) = self.lookup(&key, router) {
                return Ok(AffinityResolution {
                    decision,
                    cache_hit: true,
                    single_flight_join: false,
                });
            }

            let (flight, leader) = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(flight) = state.flights.get(&key).cloned() {
                    state.stats.single_flight_joins += 1;
                    (Some(flight), false)
                } else if state.flights.len() >= self.max_entries {
                    (None, false)
                } else {
                    let (sender, _) = watch::channel(None);
                    let flight = Arc::new(Flight { result: sender });
                    state.flights.insert(key.clone(), flight.clone());
                    state.stats.single_flight_leaders += 1;
                    (Some(flight), true)
                }
            };

            if !leader {
                if let Some(flight) = flight {
                    let mut receiver = flight.result.subscribe();
                    loop {
                        if let Some(result) = receiver.borrow().clone() {
                            match result {
                                FlightResult::Succeeded(decision) => {
                                    return Ok(AffinityResolution {
                                        decision,
                                        cache_hit: false,
                                        single_flight_join: true,
                                    });
                                }
                                FlightResult::Failed(error) => return Err(error),
                                FlightResult::Aborted => break,
                            }
                        }
                        if receiver.changed().await.is_err() {
                            break;
                        }
                    }
                    continue;
                }
                // Fail closed if the selector was already consumed; a future
                // `continue` after `take()` must not panic the request.
                let Some(selector) = selector.take() else {
                    return Err(AffinityError::SelectorFailed);
                };
                let selection = selector().await?;
                let decision = Self::decision_from_selection(
                    router,
                    identity,
                    selection,
                    (self.clock)() + router.affinity_ttl_s,
                )?;
                self.store(key.clone(), decision.clone());
                return Ok(AffinityResolution {
                    decision,
                    cache_hit: false,
                    single_flight_join: false,
                });
            }

            let Some(flight) = flight else {
                return Err(AffinityError::SelectorFailed);
            };
            let mut guard = FlightGuard {
                owner: self.state.clone(),
                key: key.clone(),
                flight: flight.clone(),
                armed: true,
            };
            let Some(selector) = selector.take() else {
                return Err(AffinityError::SelectorFailed);
            };
            let selection = selector().await;
            let decision = match selection {
                Ok(selection) => Self::decision_from_selection(
                    router,
                    identity,
                    selection,
                    (self.clock)() + router.affinity_ttl_s,
                ),
                Err(error) => Err(error),
            };
            match decision {
                Ok(decision) => {
                    self.store(key.clone(), decision.clone());
                    {
                        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        state.flights.remove(&key);
                    }
                    flight
                        .result
                        .send_replace(Some(FlightResult::Succeeded(decision.clone())));
                    guard.armed = false;
                    return Ok(AffinityResolution {
                        decision,
                        cache_hit: false,
                        single_flight_join: false,
                    });
                }
                Err(error) => {
                    {
                        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        state.flights.remove(&key);
                    }
                    flight
                        .result
                        .send_replace(Some(FlightResult::Failed(error)));
                    guard.armed = false;
                    return Err(error);
                }
            }
        }
    }
}

impl Default for ModelRouterAffinity {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{Arc, Mutex},
    };

    use tokio::sync::watch;

    use super::{
        AffinityKey, AffinityState, Flight, FlightGuard, FlightResult, ModelRouterAffinity,
    };

    fn key(name: &str) -> AffinityKey {
        AffinityKey {
            virtual_model: name.into(),
            fingerprint: "test-fingerprint".into(),
            session_digest: [0; 32],
        }
    }

    fn flight() -> (Arc<Flight>, watch::Receiver<Option<FlightResult>>) {
        let (result, receiver) = watch::channel(None);
        (Arc::new(Flight { result }), receiver)
    }

    fn register_flight(owner: &Arc<Mutex<AffinityState>>, key: AffinityKey, flight: Arc<Flight>) {
        owner.lock().unwrap().flights.insert(key, flight);
    }

    fn assert_aborted_once(receiver: &mut watch::Receiver<Option<FlightResult>>) {
        assert!(matches!(
            receiver.borrow_and_update().as_ref(),
            Some(FlightResult::Aborted)
        ));
        assert!(!receiver.has_changed().unwrap());
    }

    fn poison_state(owner: &Arc<Mutex<AffinityState>>) {
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _state = owner.lock().unwrap();
            panic!("intentional affinity state mutex poison");
        }));
        std::panic::set_hook(previous_hook);
        assert!(result.is_err(), "the affinity state mutex must be poisoned");
    }

    #[test]
    fn flight_guard_drop_recovers_poison_and_preserves_release_ownership() {
        let owner = ModelRouterAffinity::new().state;

        let normal_key = key("normal");
        let (normal_flight, mut normal_receiver) = flight();
        register_flight(&owner, normal_key.clone(), normal_flight.clone());
        drop(FlightGuard {
            owner: owner.clone(),
            key: normal_key.clone(),
            flight: normal_flight.clone(),
            armed: true,
        });
        assert!(!owner.lock().unwrap().flights.contains_key(&normal_key));
        assert_aborted_once(&mut normal_receiver);

        let unarmed_key = key("unarmed");
        let (unarmed_flight, unarmed_receiver) = flight();
        register_flight(&owner, unarmed_key.clone(), unarmed_flight.clone());
        drop(FlightGuard {
            owner: owner.clone(),
            key: unarmed_key.clone(),
            flight: unarmed_flight.clone(),
            armed: false,
        });
        assert!(Arc::ptr_eq(
            owner.lock().unwrap().flights.get(&unarmed_key).unwrap(),
            &unarmed_flight
        ));
        assert!(unarmed_receiver.borrow().is_none());

        let identity_key = key("identity");
        let (stale_flight, stale_receiver) = flight();
        let (replacement_flight, replacement_receiver) = flight();
        register_flight(&owner, identity_key.clone(), replacement_flight.clone());
        drop(FlightGuard {
            owner: owner.clone(),
            key: identity_key.clone(),
            flight: stale_flight.clone(),
            armed: true,
        });
        assert!(Arc::ptr_eq(
            owner.lock().unwrap().flights.get(&identity_key).unwrap(),
            &replacement_flight
        ));
        assert!(stale_receiver.borrow().is_none());
        assert!(replacement_receiver.borrow().is_none());

        let poisoned_key = key("poisoned");
        let (poisoned_flight, mut poisoned_receiver) = flight();
        register_flight(&owner, poisoned_key.clone(), poisoned_flight.clone());
        poison_state(&owner);
        drop(FlightGuard {
            owner: owner.clone(),
            key: poisoned_key.clone(),
            flight: poisoned_flight.clone(),
            armed: true,
        });

        let state = owner.lock().unwrap_or_else(|error| error.into_inner());
        assert!(
            !state.flights.contains_key(&poisoned_key),
            "guard must remove its owned flight even after state mutex poisoning"
        );
        drop(state);
        assert_aborted_once(&mut poisoned_receiver);
    }
}
