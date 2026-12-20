//! Bounded process-local requested-tokens-per-second admission bucket.
//!
//! One bucket per member, refilled continuously at the profile ceiling. The
//! charge is the conservative worst-case token proof the budget hold already
//! uses, never an estimate. State is intentionally ephemeral across process
//! restarts, matching the request-rate limiter. The active generation's
//! `max_tracked_principals` setting bounds the table.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

const STALE_AFTER: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenRateDecision {
    Allowed { remaining: u32 },
    Limited { retry_after_seconds: u64 },
}

#[derive(Clone)]
pub(crate) struct TokenRateLimiter {
    inner: Arc<Mutex<TokenRateState>>,
    max_tracked_principals: usize,
}

/// The token-rate implementation selected by the published cluster mode.
///
/// Single mode keeps the existing process-local bucket. Multi mode consumes
/// the same logical bucket inside the publication transaction through the
/// backend-neutral SQL connection, so a refusal rolls back with the money
/// and reservation rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TokenRateAdmission {
    Local(TokenRateLimiter),
    Shared {
        max_tracked_principals: usize,
        node_id: String,
    },
}

impl Default for TokenRateLimiter {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(TokenRateState::default())),
            max_tracked_principals: 1,
        }
    }
}

impl std::fmt::Debug for TokenRateLimiter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TokenRateLimiter")
            .field("tracked", &lock(&self.inner).principals.len())
            .finish()
    }
}

impl PartialEq for TokenRateLimiter {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
            && self.max_tracked_principals == other.max_tracked_principals
    }
}

impl Eq for TokenRateLimiter {}

#[derive(Default)]
struct TokenRateState {
    principals: HashMap<String, TokenBucket>,
}

#[derive(Clone, Copy)]
struct TokenBucket {
    tokens: f64,
    updated_at: Instant,
    last_seen: Instant,
}

impl TokenBucket {
    fn full(capacity: u32, now: Instant) -> Self {
        Self {
            tokens: f64::from(capacity),
            updated_at: now,
            last_seen: now,
        }
    }

    fn refill(&mut self, capacity: u32, now: Instant) {
        let elapsed = now.saturating_duration_since(self.updated_at).as_secs_f64();
        self.tokens = (self.tokens + elapsed * f64::from(capacity)).min(f64::from(capacity));
        self.updated_at = now;
        self.last_seen = now;
    }

    fn retry_after(self, capacity: u32, required: f64) -> u64 {
        let wait = ((required - self.tokens).max(0.0) / f64::from(capacity.max(1))).ceil();
        wait.max(1.0) as u64
    }
}

impl TokenRateLimiter {
    /// Attach the active generation's bound to this request-local clone while
    /// retaining the process-local bucket table shared by all clones.
    pub(crate) fn with_max_tracked_principals(&self, max_tracked_principals: usize) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
            max_tracked_principals: max_tracked_principals.max(1),
        }
    }

    pub(crate) fn max_tracked_principals(&self) -> usize {
        self.max_tracked_principals
    }

    /// Admit one request and charge its worst-case tokens. The tracked-principal
    /// bound is passed from the active generation; the clock seam keeps refill
    /// and simultaneous-slot behavior testable.
    pub(crate) fn admit_at(
        &self,
        capacity: u32,
        principal_id: &str,
        tokens: i64,
        max_tracked_principals: usize,
        now: Instant,
    ) -> TokenRateDecision {
        let required = (tokens.max(1)) as f64;
        let max_tracked_principals = max_tracked_principals.max(1);
        let mut state = lock(&self.inner);
        let principal_is_tracked = state.principals.contains_key(principal_id);
        let target_len = if principal_is_tracked {
            max_tracked_principals
        } else {
            max_tracked_principals.saturating_sub(1)
        };
        while state.principals.len() > target_len {
            let Some(evicted) = eviction_candidate(&state.principals, principal_id, now) else {
                break;
            };
            state.principals.remove(&evicted);
        }
        let mut bucket = state
            .principals
            .get(principal_id)
            .copied()
            .unwrap_or_else(|| TokenBucket::full(capacity, now));
        bucket.refill(capacity, now);
        if bucket.tokens < required {
            let retry_after_seconds = bucket.retry_after(capacity, required);
            state.principals.insert(principal_id.to_owned(), bucket);
            return TokenRateDecision::Limited {
                retry_after_seconds,
            };
        }
        bucket.tokens -= required;
        bucket.last_seen = now;
        let remaining = bucket.tokens.floor() as u32;
        state.principals.insert(principal_id.to_owned(), bucket);
        TokenRateDecision::Allowed { remaining }
    }

    #[cfg(test)]
    fn tracked(&self) -> usize {
        lock(&self.inner).principals.len()
    }

    #[cfg(test)]
    fn contains(&self, principal_id: &str) -> bool {
        lock(&self.inner).principals.contains_key(principal_id)
    }
}

fn eviction_candidate(
    principals: &HashMap<String, TokenBucket>,
    current_principal: &str,
    now: Instant,
) -> Option<String> {
    let oldest = |stale_only: bool| {
        principals
            .iter()
            .filter(|(principal_id, bucket)| {
                principal_id.as_str() != current_principal
                    && (!stale_only
                        || now.saturating_duration_since(bucket.last_seen) >= STALE_AFTER)
            })
            .min_by(|(left_id, left), (right_id, right)| {
                left.last_seen
                    .cmp(&right.last_seen)
                    .then_with(|| left_id.cmp(right_id))
            })
            .map(|(principal_id, _)| principal_id.clone())
    };
    oldest(true).or_else(|| oldest(false))
}

fn lock(mutex: &Mutex<TokenRateState>) -> MutexGuard<'_, TokenRateState> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{TokenRateDecision as Decision, TokenRateLimiter as Limiter, *};

    fn admit(
        limiter: &Limiter,
        bound: usize,
        capacity: u32,
        principal_id: &str,
        tokens: i64,
        now: Instant,
    ) -> Decision {
        limiter.admit_at(capacity, principal_id, tokens, bound, now)
    }

    #[test]
    fn a_full_bucket_admits_a_burst_then_refills() {
        let limiter = Limiter::default();
        let start = Instant::now();
        assert!(matches!(
            admit(&limiter, 1, 10, "u1", 10, start),
            Decision::Allowed { remaining: 0 }
        ));
        assert_eq!(
            admit(&limiter, 1, 10, "u1", 1, start),
            Decision::Limited {
                retry_after_seconds: 1
            }
        );
        assert!(matches!(
            admit(&limiter, 1, 10, "u1", 1, start + Duration::from_secs(1)),
            Decision::Allowed { .. }
        ));
    }

    #[test]
    fn members_do_not_share_a_bucket() {
        let limiter = Limiter::default();
        let start = Instant::now();
        assert!(matches!(
            admit(&limiter, 2, 5, "a", 5, start),
            Decision::Allowed { .. }
        ));
        assert!(matches!(
            admit(&limiter, 2, 5, "b", 5, start),
            Decision::Allowed { .. }
        ));
    }

    #[test]
    fn a_request_above_the_ceiling_is_refused_without_negative_state() {
        let limiter = Limiter::default();
        let start = Instant::now();
        assert_eq!(
            admit(&limiter, 1, 4, "u1", 9, start),
            Decision::Limited {
                retry_after_seconds: 2
            }
        );
        assert_eq!(limiter.tracked(), 1);
    }

    #[test]
    fn bound_one_evicts_the_only_tracked_member_for_a_new_principal() {
        let limiter = Limiter::default();
        let start = Instant::now();
        let _ = admit(&limiter, 1, 2, "a", 1, start);
        let _ = admit(&limiter, 1, 2, "b", 1, start);
        assert_eq!(limiter.tracked(), 1);
        assert!(!limiter.contains("a"));
        assert!(limiter.contains("b"));
    }

    #[test]
    fn stale_members_are_evicted_before_recent_members() {
        let limiter = Limiter::default();
        let start = Instant::now();
        let _ = admit(&limiter, 2, 10, "stale", 1, start);
        let _ = admit(
            &limiter,
            2,
            10,
            "recent",
            1,
            start + Duration::from_secs(100),
        );
        let _ = admit(&limiter, 2, 10, "new", 1, start + Duration::from_secs(121));
        assert_eq!(limiter.tracked(), 2);
        assert!(!limiter.contains("stale"));
        assert!(limiter.contains("recent"));
        assert!(limiter.contains("new"));
    }

    #[test]
    fn a_small_bound_uses_lru_and_preserves_a_retained_bucket() {
        let limiter = Limiter::default();
        let start = Instant::now();
        let _ = admit(&limiter, 2, 10, "a", 5, start);
        let _ = admit(&limiter, 2, 10, "b", 1, start + Duration::from_millis(1));
        let _ = admit(&limiter, 2, 10, "a", 1, start + Duration::from_millis(2));
        let _ = admit(&limiter, 2, 10, "c", 1, start + Duration::from_millis(3));
        assert_eq!(limiter.tracked(), 2);
        assert!(limiter.contains("a"));
        assert!(!limiter.contains("b"));
        assert!(limiter.contains("c"));
        assert_eq!(
            admit(&limiter, 2, 10, "a", 5, start + Duration::from_millis(3)),
            Decision::Limited {
                retry_after_seconds: 1
            },
            "an unrelated insertion must not reset the retained bucket"
        );
    }

    #[test]
    fn a_live_bound_change_applies_to_the_next_request() {
        let process_limiter = Limiter::default();
        let start = Instant::now();
        let initial = process_limiter.with_max_tracked_principals(2);
        let _ = admit(
            &initial,
            initial.max_tracked_principals(),
            10,
            "a",
            1,
            start,
        );
        let _ = admit(
            &initial,
            initial.max_tracked_principals(),
            10,
            "b",
            1,
            start,
        );
        assert_eq!(initial.tracked(), 2);

        let raised = process_limiter.with_max_tracked_principals(3);
        let _ = admit(&raised, raised.max_tracked_principals(), 10, "c", 1, start);
        assert_eq!(raised.tracked(), 3);

        let lowered = process_limiter.with_max_tracked_principals(1);
        assert_eq!(lowered.max_tracked_principals(), 1);
        let _ = admit(
            &lowered,
            lowered.max_tracked_principals(),
            10,
            "a",
            1,
            start,
        );
        assert_eq!(lowered.tracked(), 1);
        assert!(lowered.contains("a"));
        let _ = admit(
            &lowered,
            lowered.max_tracked_principals(),
            10,
            "d",
            1,
            start,
        );
        assert_eq!(lowered.tracked(), 1);
        assert!(!lowered.contains("a"));
        assert!(lowered.contains("d"));
    }

    #[test]
    fn the_configured_bound_can_exceed_the_former_fixed_ceiling() {
        let limiter = Limiter::default();
        let bound = 4_097;
        let start = Instant::now();
        for index in 0..bound {
            let _ = admit(&limiter, bound, 2, &format!("member-{index}"), 1, start);
        }
        assert_eq!(limiter.tracked(), bound);
    }
}
