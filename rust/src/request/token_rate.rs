//! Bounded process-local requested-tokens-per-second admission bucket.
//!
//! One bucket per member, refilled continuously at the profile ceiling. The
//! charge is the conservative worst-case token proof the budget hold already
//! uses, never an estimate. State is intentionally ephemeral across process
//! restarts, matching the request-rate limiter.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Upper bound on tracked members. Stale entries are evicted first; a table at
/// capacity with no stale entry evicts its least recently used member.
const MAX_TRACKED_PRINCIPALS: usize = 4096;
const STALE_AFTER: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenRateDecision {
    Allowed { remaining: u32 },
    Limited { retry_after_seconds: u64 },
}

#[derive(Clone, Default)]
pub(crate) struct TokenRateLimiter {
    inner: Arc<Mutex<TokenRateState>>,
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
    /// Admit one request and charge its worst-case tokens. The clock seam
    /// keeps refill and simultaneous-slot behavior testable.
    pub(crate) fn admit_at(
        &self,
        capacity: u32,
        principal_id: &str,
        tokens: i64,
        now: Instant,
    ) -> TokenRateDecision {
        let required = (tokens.max(1)) as f64;
        let mut state = lock(&self.inner);
        if !state.principals.contains_key(principal_id)
            && state.principals.len() >= MAX_TRACKED_PRINCIPALS
        {
            let evicted = state
                .principals
                .iter()
                .filter(|(_, bucket)| {
                    now.saturating_duration_since(bucket.last_seen) >= STALE_AFTER
                })
                .min_by_key(|(_, bucket)| bucket.last_seen)
                .map(|(id, _)| id.clone())
                .or_else(|| {
                    state
                        .principals
                        .iter()
                        .min_by_key(|(_, bucket)| bucket.last_seen)
                        .map(|(id, _)| id.clone())
                });
            if let Some(id) = evicted {
                state.principals.remove(&id);
            }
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
}

fn lock(mutex: &Mutex<TokenRateState>) -> MutexGuard<'_, TokenRateState> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{TokenRateDecision as Decision, TokenRateLimiter as Limiter, *};

    #[test]
    fn a_full_bucket_admits_a_burst_then_refills() {
        let limiter = Limiter::default();
        let start = Instant::now();
        assert!(matches!(
            limiter.admit_at(10, "u1", 10, start),
            Decision::Allowed { remaining: 0 }
        ));
        assert_eq!(
            limiter.admit_at(10, "u1", 1, start),
            Decision::Limited {
                retry_after_seconds: 1
            }
        );
        assert!(matches!(
            limiter.admit_at(10, "u1", 1, start + Duration::from_secs(1)),
            Decision::Allowed { .. }
        ));
    }

    #[test]
    fn members_do_not_share_a_bucket() {
        let limiter = Limiter::default();
        let start = Instant::now();
        assert!(matches!(
            limiter.admit_at(5, "a", 5, start),
            Decision::Allowed { .. }
        ));
        assert!(matches!(
            limiter.admit_at(5, "b", 5, start),
            Decision::Allowed { .. }
        ));
    }

    #[test]
    fn a_request_above_the_ceiling_is_refused_without_negative_state() {
        let limiter = Limiter::default();
        let start = Instant::now();
        assert_eq!(
            limiter.admit_at(4, "u1", 9, start),
            Decision::Limited {
                retry_after_seconds: 2
            }
        );
        assert_eq!(limiter.tracked(), 1);
    }

    #[test]
    fn the_principal_table_stays_bounded() {
        let limiter = Limiter::default();
        let start = Instant::now();
        for index in 0..MAX_TRACKED_PRINCIPALS + 10 {
            let _ = limiter.admit_at(2, &format!("member-{index}"), 1, start);
        }
        assert_eq!(limiter.tracked(), MAX_TRACKED_PRINCIPALS);
    }
}
