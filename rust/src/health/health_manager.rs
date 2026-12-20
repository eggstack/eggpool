//! Account health state and read-only versus mutating routing gates.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

use thiserror::Error;

use super::{
    AccountBackoffRecord, BackoffReason, CircuitBreaker, CircuitStats,
    MAX_NONTERMINAL_BACKOFF_SECONDS,
};

#[derive(Debug, Error)]
pub enum HealthManagerError {
    #[error("backoff record for unknown account id {0}")]
    UnknownAccount(i64),
    #[error("nonterminal backoff {reason} has no expiry")]
    MissingExpiry { reason: BackoffReason },
}

#[derive(Debug, Clone)]
pub struct AccountHealth {
    pub account_id: Option<i64>,
    pub account_name: String,
    pub is_healthy: bool,
    pub health_state: String,
    pub last_check: f64,
    pub last_success: Option<f64>,
    pub last_failure: Option<f64>,
    pub last_failure_category: Option<BackoffReason>,
    pub consecutive_failures: u32,
    pub consecutive_cooldowns: u32,
    pub disabled_until: Option<f64>,
    pub disabled_reason: String,
    pub cooldown_until: f64,
    pub disabled_models: BTreeMap<String, Option<f64>>,
    pub circuit_breaker: CircuitBreaker,
    /// Per-model consecutive-failure rung. A model-scoped failure never
    /// advances the account counter, so backoff escalation needs its own
    /// counter; it is reset by a success for the same model.
    model_failures: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccountHealthSnapshot {
    pub account_id: Option<i64>,
    pub account_name: String,
    pub is_healthy: bool,
    pub health_state: String,
    pub last_check: f64,
    pub last_success: Option<f64>,
    pub last_failure: Option<f64>,
    pub last_failure_category: Option<BackoffReason>,
    pub consecutive_failures: u32,
    pub consecutive_cooldowns: u32,
    pub disabled_until: Option<f64>,
    pub disabled_reason: String,
    pub cooldown_until: f64,
    pub disabled_models: BTreeMap<String, Option<f64>>,
    pub circuit: CircuitStats,
}

impl AccountHealth {
    fn snapshot(&self) -> AccountHealthSnapshot {
        AccountHealthSnapshot {
            account_id: self.account_id,
            account_name: self.account_name.clone(),
            is_healthy: self.is_healthy,
            health_state: self.health_state.clone(),
            last_check: self.last_check,
            last_success: self.last_success,
            last_failure: self.last_failure,
            last_failure_category: self.last_failure_category,
            consecutive_failures: self.consecutive_failures,
            consecutive_cooldowns: self.consecutive_cooldowns,
            disabled_until: self.disabled_until,
            disabled_reason: self.disabled_reason.clone(),
            cooldown_until: self.cooldown_until,
            disabled_models: self.disabled_models.clone(),
            circuit: self.circuit_breaker.stats(),
        }
    }

    fn is_disabled(&self, now: f64) -> bool {
        self.disabled_until.is_some_and(|until| now < until) || now < self.cooldown_until
    }

    fn is_model_disabled(&self, model_id: &str, now: f64) -> bool {
        if self.is_disabled(now) {
            return true;
        }
        match self.disabled_models.get(model_id) {
            None => false,
            Some(None) => true,
            Some(Some(until)) => now < *until,
        }
    }
}

/// Process-local health manager. Its map lock is synchronous and no lock is
/// held across async work; the breaker has its own short synchronous lock.
#[derive(Clone)]
pub struct HealthManager {
    accounts: Arc<Mutex<BTreeMap<String, AccountHealth>>>,
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl std::fmt::Debug for HealthManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HealthManager")
            .field(
                "account_count",
                &self
                    .accounts
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .len(),
            )
            .finish()
    }
}

impl Default for HealthManager {
    fn default() -> Self {
        let start = std::time::Instant::now();
        Self::with_clock(move || start.elapsed().as_secs_f64())
    }
}

impl HealthManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_clock(clock: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self {
            accounts: Arc::new(Mutex::new(BTreeMap::new())),
            clock: Arc::new(clock),
        }
    }

    pub fn register_account(&self, account_id: i64, account_name: &str) {
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let clock = Arc::clone(&self.clock);
        accounts
            .entry(account_name.to_owned())
            .or_insert_with(|| AccountHealth {
                account_id: Some(account_id),
                account_name: account_name.to_owned(),
                is_healthy: true,
                health_state: "healthy".to_owned(),
                last_check: self.now(),
                last_success: None,
                last_failure: None,
                last_failure_category: None,
                consecutive_failures: 0,
                consecutive_cooldowns: 0,
                disabled_until: None,
                disabled_reason: String::new(),
                cooldown_until: 0.0,
                disabled_models: BTreeMap::new(),
                model_failures: BTreeMap::new(),
                circuit_breaker: CircuitBreaker::with_clock(move || clock(), 5, 300.0, 1),
            });
        if let Some(account) = accounts.get_mut(account_name) {
            account.account_id = Some(account_id);
        }
    }

    pub fn accounts(&self) -> Vec<AccountHealthSnapshot> {
        self.accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .values()
            .map(AccountHealth::snapshot)
            .collect()
    }

    pub fn snapshot(&self, account_name: &str) -> Option<AccountHealthSnapshot> {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let account = accounts.get_mut(account_name)?;
        // Lazily normalize expired timed disables so diagnostics agree with
        // gating instead of reporting healthy-gated accounts as unhealthy.
        if account.disabled_until.is_some_and(|until| now >= until)
            && account.health_state != "authentication_failed"
        {
            account.disabled_until = None;
            account.disabled_reason.clear();
            account.is_healthy = true;
            if account.health_state == "disabled" {
                account.health_state = "healthy".to_owned();
            }
        }
        // Lazily drop expired per-model disables for the same reason.
        let expired_models: Vec<String> = account
            .disabled_models
            .iter()
            .filter_map(|(model, until)| {
                if until.is_some_and(|expiry| now >= expiry) {
                    Some(model.clone())
                } else {
                    None
                }
            })
            .collect();
        for model in expired_models {
            account.disabled_models.remove(&model);
        }
        Some(account.snapshot())
    }

    pub fn get_account_health(&self, account_name: &str) -> Option<AccountHealthSnapshot> {
        self.snapshot(account_name)
    }

    pub fn is_account_healthy(&self, account_name: &str) -> bool {
        self.is_account_healthy_read_only(account_name)
    }

    pub fn is_model_healthy(&self, account_name: &str, model_id: &str) -> bool {
        self.is_model_healthy_read_only(account_name, model_id)
    }

    pub fn get_healthy_accounts(&self, account_names: &[String]) -> Vec<String> {
        account_names
            .iter()
            .filter(|name| self.is_account_healthy(name))
            .cloned()
            .collect()
    }

    pub fn is_account_healthy_read_only(&self, account_name: &str) -> bool {
        let accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get(account_name) else {
            return false;
        };
        let now = self.now();
        self.account_effectively_healthy(account, now) && account.circuit_breaker.can_request()
    }

    pub fn is_model_healthy_read_only(&self, account_name: &str, model_id: &str) -> bool {
        let accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get(account_name) else {
            return false;
        };
        let now = self.now();
        self.account_effectively_healthy(account, now)
            && !account.is_model_disabled(model_id, now)
            && account.circuit_breaker.can_request()
    }

    /// Acquire the breaker probe slot after the caller has completed its
    /// read-only candidate checks. This is the only health claim operation.
    pub fn try_acquire_request(&self, account_name: &str, model_id: &str) -> bool {
        let accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get(account_name) else {
            return false;
        };
        let now = self.now();
        if !self.account_effectively_healthy(account, now)
            || account.is_model_disabled(model_id, now)
        {
            return false;
        }
        account.circuit_breaker.allow_request()
    }

    pub fn release_request(&self, account_name: &str) {
        if let Some(account) = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(account_name)
        {
            account.circuit_breaker.release_probe();
        }
    }

    pub fn record_success(&self, account_name: &str, model_id: Option<&str>) {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return;
        };
        account.consecutive_failures = 0;
        account.consecutive_cooldowns = 0;
        account.last_check = now;
        account.last_success = Some(now);
        // A success clears an active account-level cooldown only when one is
        // not already serving out a rate-limit backoff. `record_success`
        // carries no model and no reason, so clearing unconditionally would
        // let an unrelated in-flight success cancel a 429 backoff and re-admit
        // the account immediately.
        let cooling_down = account.cooldown_until > now;
        if account.disabled_reason.is_empty()
            && account.health_state != "authentication_failed"
            && !cooling_down
        {
            account.is_healthy = true;
            account.health_state = "healthy".to_owned();
            account.cooldown_until = 0.0;
        }
        if let Some(model_id) = model_id {
            account.disabled_models.remove(model_id);
            account.model_failures.remove(model_id);
        }
        account.circuit_breaker.record_success();
    }

    pub fn record_failure(&self, account_name: &str, reason: BackoffReason) {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return;
        };
        account.consecutive_failures = account.consecutive_failures.saturating_add(1);
        account.last_check = now;
        account.last_failure = Some(now);
        account.last_failure_category = Some(reason);
        account.circuit_breaker.record_failure();
        if reason == BackoffReason::AuthenticationFailed {
            account.health_state = reason.to_string();
            account.is_healthy = false;
            account.disabled_reason = reason.to_string();
            account.disabled_until = None;
        }
    }

    /// Advances the per-model failure rung and returns the new count.
    /// Model-scoped effects never touch the account counters, so this is the
    /// only counter that can escalate their backoff delay.
    pub fn record_model_failure(&self, account_name: &str, model_id: &str) -> u32 {
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return 1;
        };
        let failures = account
            .model_failures
            .entry(model_id.to_owned())
            .or_default();
        *failures = failures.saturating_add(1);
        *failures
    }

    /// The model's own consecutive-failure count, without advancing it.
    ///
    /// The durable model-scoped row carries this count so a restart restores
    /// the model's own escalation rung.  Reading it must never advance it:
    /// an account-scoped failure that quarantines a model must not inflate
    /// the model ladder the model-scoped reasons escalate along.
    pub fn model_failure_count(&self, account_name: &str, model_id: &str) -> u32 {
        let accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        accounts
            .get(account_name)
            .and_then(|account| account.model_failures.get(model_id).copied())
            .unwrap_or(0)
    }

    pub fn record_cooldown(&self, account_name: &str, reason: BackoffReason, delay: f64) {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return;
        };
        let delay = if delay.is_finite() && delay >= 0.0 {
            delay.min(MAX_NONTERMINAL_BACKOFF_SECONDS)
        } else {
            0.0
        };
        account.consecutive_cooldowns = account.consecutive_cooldowns.saturating_add(1);
        account.last_check = now;
        account.last_failure = Some(now);
        account.last_failure_category = Some(reason);
        account.cooldown_until = account.cooldown_until.max(now + delay);
        account.health_state = reason.to_string();
    }

    pub fn disable_account(&self, account_name: &str, reason: &str, duration: Option<f64>) {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return;
        };
        account.is_healthy = false;
        account.disabled_reason = reason.to_owned();
        account.disabled_until = duration.map(|value| {
            let value = if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            };
            now + value.min(MAX_NONTERMINAL_BACKOFF_SECONDS)
        });
        account.health_state = reason.to_owned();
    }

    pub fn enable_account(&self, account_name: &str) {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return;
        };
        account.is_healthy = true;
        account.health_state = "healthy".to_owned();
        account.disabled_until = None;
        account.disabled_reason.clear();
        account.cooldown_until = 0.0;
        account.last_check = now;
        account.circuit_breaker.reset();
    }

    pub fn disable_model(&self, account_name: &str, model_id: &str, duration: Option<f64>) {
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return;
        };
        account.disabled_models.insert(
            model_id.to_owned(),
            duration.map(|value| {
                let value = if value.is_finite() {
                    value.max(0.0)
                } else {
                    0.0
                };
                now + value.min(MAX_NONTERMINAL_BACKOFF_SECONDS)
            }),
        );
    }

    pub fn enable_model(&self, account_name: &str, model_id: &str) {
        if let Some(account) = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get_mut(account_name)
        {
            account.disabled_models.remove(model_id);
        }
    }

    pub fn prune_disabled_models(
        &self,
        account_name: &str,
        advertised: &BTreeSet<String>,
    ) -> usize {
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let Some(account) = accounts.get_mut(account_name) else {
            return 0;
        };
        let stale: Vec<String> = account
            .disabled_models
            .keys()
            .filter(|model| !advertised.contains(*model))
            .cloned()
            .collect();
        for model in &stale {
            account.disabled_models.remove(model);
            account.model_failures.remove(model);
        }
        stale.len()
    }

    /// Hydrate restart hints using a wall-clock remaining duration and anchor
    /// every resulting deadline in the process-local monotonic domain.
    ///
    /// Returns the number of rows that became an in-memory effect and the
    /// number of legacy rows that carried no recoverable scope and were
    /// skipped. A legacy row is a model-scoped reason with no model identity:
    /// it can be attributed to no model and means nothing account-wide, so it
    /// grants neither an account-wide nor a model-wide suppression. It is
    /// skipped and counted, never fatal, because a row this runtime cannot
    /// interpret must not decide whether the process starts.
    pub fn hydrate_backoffs(
        &self,
        records: &[AccountBackoffRecord],
        account_names: &BTreeMap<i64, String>,
        wall_now: f64,
    ) -> Result<(usize, usize), HealthManagerError> {
        let mut applied = 0;
        let mut skipped_legacy = 0;
        for record in records {
            if record.reason == BackoffReason::ModelUnavailable && record.model_id.is_none() {
                // The durable contract pairs a model-unavailable reason with
                // the model it applies to. A row without one carries no scope
                // this runtime can restore, so it is skipped and counted
                // instead of failing the whole hydration batch.
                skipped_legacy += 1;
                continue;
            }
            let Some(account_name) = account_names.get(&record.account_id) else {
                // Skip-and-warn on stale rows so one unknown account does not
                // fail-closed the entire hydration batch.
                tracing::warn!(
                    "health hydrate: skipping backoff for unknown account {}",
                    record.account_id
                );
                continue;
            };
            let reason = record.reason;
            if reason == BackoffReason::AuthenticationFailed {
                self.disable_account(account_name, reason.as_str(), None);
                applied += 1;
                continue;
            }
            let Some(deadline) = record.backoff_until_epoch else {
                return Err(HealthManagerError::MissingExpiry { reason });
            };
            let remaining = (deadline - wall_now).max(0.0);
            if remaining == 0.0 {
                continue;
            }
            let remaining = remaining.min(MAX_NONTERMINAL_BACKOFF_SECONDS);
            // The scope of the row decides which effect is restored, not the
            // reason value: a model-scoped row restores the model disable and
            // the model's own escalation rung, and an account-scoped row
            // restores the account cooldown.
            match record.model_id.as_deref() {
                Some(model_id) => {
                    self.disable_model(account_name, model_id, Some(remaining));
                    // The durable rung restores the escalation the process-local
                    // counter would otherwise forget across a restart.
                    self.seed_model_failure(
                        account_name,
                        model_id,
                        record.consecutive_failures.max(1),
                    );
                }
                None => {
                    self.record_cooldown(account_name, reason, remaining);
                }
            }
            applied += 1;
        }
        Ok((applied, skipped_legacy))
    }

    /// Replace durable-backed health effects with the shared durable truth.
    ///
    /// Startup hydration only applies rows and never demotes local state.
    /// Visibility refresh must also clear an effect another node cleared or
    /// expired, otherwise a recovery committed elsewhere never re-admits the
    /// account or model on this node. Circuit-breaker statistics and the
    /// account failure counter stay node-local and are not replaced.
    pub fn sync_backoffs(
        &self,
        records: &[AccountBackoffRecord],
        account_names: &BTreeMap<i64, String>,
        wall_now: f64,
    ) -> Result<usize, HealthManagerError> {
        struct Active {
            auth_failure: bool,
            cooldown: Option<(BackoffReason, f64)>,
            models: BTreeMap<String, Option<f64>>,
            model_rungs: BTreeMap<String, u32>,
        }
        let mut active: BTreeMap<i64, Active> = BTreeMap::new();
        for record in records {
            if record.reason == BackoffReason::ModelUnavailable && record.model_id.is_none() {
                continue;
            }
            if !account_names.contains_key(&record.account_id) {
                continue;
            }
            let entry = active.entry(record.account_id).or_insert_with(|| Active {
                auth_failure: false,
                cooldown: None,
                models: BTreeMap::new(),
                model_rungs: BTreeMap::new(),
            });
            if record.reason == BackoffReason::AuthenticationFailed {
                entry.auth_failure = true;
                continue;
            }
            let Some(deadline) = record.backoff_until_epoch else {
                return Err(HealthManagerError::MissingExpiry {
                    reason: record.reason,
                });
            };
            let remaining = deadline - wall_now;
            if remaining <= 0.0 {
                continue;
            }
            let remaining = remaining.min(MAX_NONTERMINAL_BACKOFF_SECONDS);
            match record.model_id.as_deref() {
                Some(model_id) => {
                    entry.models.insert(model_id.to_owned(), Some(remaining));
                    entry
                        .model_rungs
                        .insert(model_id.to_owned(), record.consecutive_failures.max(1));
                }
                None => {
                    entry.cooldown = Some((record.reason, remaining));
                }
            }
        }
        let now = self.now();
        let mut accounts = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut applied = 0usize;
        for (account_id, account_name) in account_names {
            let Some(account) = accounts.get_mut(account_name) else {
                continue;
            };
            let durable = active.remove(account_id);
            account.disabled_models = durable
                .as_ref()
                .map(|active| {
                    active
                        .models
                        .iter()
                        .map(|(model_id, remaining)| {
                            (model_id.clone(), remaining.map(|value| now + value))
                        })
                        .collect()
                })
                .unwrap_or_default();
            account.model_failures = durable
                .as_ref()
                .map(|active| active.model_rungs.clone())
                .unwrap_or_default();
            let auth_failure = durable.as_ref().is_some_and(|active| active.auth_failure);
            let cooldown = durable.as_ref().and_then(|active| active.cooldown);
            if auth_failure {
                account.is_healthy = false;
                account.health_state = BackoffReason::AuthenticationFailed.to_string();
                account.disabled_reason = BackoffReason::AuthenticationFailed.to_string();
                account.disabled_until = None;
                account.cooldown_until = cooldown
                    .map(|(_, remaining)| now + remaining)
                    .unwrap_or(0.0);
                applied += 1;
                continue;
            }
            if account.disabled_reason == BackoffReason::AuthenticationFailed.as_str() {
                account.disabled_reason.clear();
                account.disabled_until = None;
            }
            if let Some((reason, remaining)) = cooldown {
                account.is_healthy = true;
                account.health_state = reason.to_string();
                account.cooldown_until = now + remaining;
                account.consecutive_cooldowns = account.consecutive_cooldowns.max(1);
                applied += 1;
                continue;
            }
            // No durable account effect remains: clear only states the
            // durable writer owns. A state outside the backoff vocabulary
            // (such as an operator state) is left untouched.
            if account.health_state == "healthy"
                || account.health_state == BackoffReason::AuthenticationFailed.as_str()
                || BackoffReason::try_from(account.health_state.as_str()).is_ok()
            {
                account.health_state = "healthy".to_owned();
                account.is_healthy = true;
                account.cooldown_until = 0.0;
                account.consecutive_cooldowns = 0;
            }
        }
        Ok(applied)
    }

    fn seed_model_failure(&self, account_name: &str, model_id: &str, consecutive_failures: u32) {
        if let Some(account) = self
            .accounts
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get_mut(account_name)
        {
            account
                .model_failures
                .insert(model_id.to_owned(), consecutive_failures);
        }
    }

    pub fn now(&self) -> f64 {
        (self.clock)()
    }

    fn account_effectively_healthy(&self, account: &AccountHealth, now: f64) -> bool {
        if account.disabled_until.is_some_and(|until| now < until) || now < account.cooldown_until {
            return false;
        }
        let timed_disable_expired = if account.disabled_reason.is_empty() {
            false
        } else if account.health_state == "authentication_failed"
            || account.disabled_until.is_none()
        {
            return false;
        } else {
            true
        };
        timed_disable_expired
            || account.is_healthy
            || matches!(
                account.health_state.as_str(),
                "cooldown" | "quota_exhausted" | "rate_limited" | "operator"
            )
    }
}
