//! Process-owned recurring task supervision for the native runtime.
//!
//! The supervisor deliberately owns only scheduling and lifecycle state.  A
//! callback receives either a process marker or a fresh generation lease for
//! the current tick; it never receives a generation captured by a long-lived
//! task loop.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use thiserror::Error;
use tokio::{
    sync::{Notify, watch},
    task::JoinHandle,
};

use crate::{
    db::Database,
    runtime_lifecycle::{GenerationAcquireError, GenerationLease, RuntimeManager},
};

const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);
const MAX_TASK_NAME_BYTES: usize = 128;

/// Total code-owned wall-clock allocation for the billing delivery tick.
///
/// The duties run as named sequential phases inside the single fenced
/// callback. Each phase owns a bounded share, so one duty's backlog cannot
/// starve the others and no second scheduler is introduced.
pub(crate) const BILLING_CALLBACK_DUTY_BUDGET: Duration = Duration::from_secs(60);
const BILLING_PERIOD_EXPIRY_SHARE: Duration = Duration::from_secs(5);
const BILLING_SETTLEMENT_DELIVERY_SHARE: Duration = Duration::from_secs(25);
const BILLING_TOPUP_DELIVERY_SHARE: Duration = Duration::from_secs(20);
const BILLING_DIAGNOSTIC_SUMMARY_SHARE: Duration = Duration::from_secs(10);

const _: () = assert!(
    BILLING_PERIOD_EXPIRY_SHARE.as_secs()
        + BILLING_SETTLEMENT_DELIVERY_SHARE.as_secs()
        + BILLING_TOPUP_DELIVERY_SHARE.as_secs()
        + BILLING_DIAGNOSTIC_SUMMARY_SHARE.as_secs()
        <= BILLING_CALLBACK_DUTY_BUDGET.as_secs()
);

/// Named phases of the single fenced billing delivery callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BillingDuty {
    PeriodExpiry,
    SettlementDelivery,
    TopupDelivery,
    DiagnosticSummary,
}

impl BillingDuty {
    /// The bounded turn this duty receives inside one callback tick.
    pub(crate) const fn share(self) -> Duration {
        match self {
            Self::PeriodExpiry => BILLING_PERIOD_EXPIRY_SHARE,
            Self::SettlementDelivery => BILLING_SETTLEMENT_DELIVERY_SHARE,
            Self::TopupDelivery => BILLING_TOPUP_DELIVERY_SHARE,
            Self::DiagnosticSummary => BILLING_DIAGNOSTIC_SUMMARY_SHARE,
        }
    }
}

/// Per-duty deadline shares used by one billing delivery tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BillingDutyBudgets {
    pub(crate) period_expiry: Duration,
    pub(crate) settlement_delivery: Duration,
    pub(crate) topup_delivery: Duration,
    pub(crate) diagnostic_summary: Duration,
}

impl BillingDutyBudgets {
    pub(crate) const PRODUCTION: Self = Self {
        period_expiry: BillingDuty::PeriodExpiry.share(),
        settlement_delivery: BillingDuty::SettlementDelivery.share(),
        topup_delivery: BillingDuty::TopupDelivery.share(),
        diagnostic_summary: BillingDuty::DiagnosticSummary.share(),
    };
}

/// Execute the named billing duties sequentially under their bounded shares.
///
/// Returns whether any enabled duty failed. A slow or failing duty cannot
/// prevent a later enabled duty from receiving its turn, and the leader fence
/// around the callback still aborts the whole tick on lease loss or
/// cancellation.
async fn run_billing_delivery_duties(
    database: &Database,
    accounting: bool,
    deliver_settlements: bool,
    billing: Option<&crate::billing::delivery::BillingDeliveryClient>,
    topup_payments: Option<&crate::config::PaymentsConfig>,
    budgets: BillingDutyBudgets,
    config_path: Option<&Path>,
) -> bool {
    let mut failed = false;
    if accounting {
        // The bounded 256-row expiry batch is the duty's work share and the
        // timeout keeps a stalled database call from consuming later duties.
        let expiry = crate::billing::ledger::expire_due_periods(database, 256);
        if tokio::time::timeout(budgets.period_expiry, expiry)
            .await
            .map_or(true, |result| result.is_err())
        {
            failed = true;
        }
    }
    if deliver_settlements {
        match billing {
            Some(client) => {
                let pass = crate::billing::delivery::run_pass_within(
                    database,
                    client,
                    budgets.settlement_delivery,
                );
                let bound = budgets.settlement_delivery + crate::billing::drain::RECORD_DRAIN_GRACE;
                if tokio::time::timeout(bound, pass)
                    .await
                    .map_or(true, |result| result.is_err())
                {
                    failed = true;
                }
            }
            None => failed = true,
        }
    }
    if let Some(payments) = topup_payments {
        match crate::billing::payments::TopupDeliveryClient::new_near(payments, config_path) {
            Ok(client) => {
                let pass = crate::billing::payments::run_topup_pass_within(
                    database,
                    &client,
                    budgets.topup_delivery,
                );
                let bound = budgets.topup_delivery + crate::billing::drain::RECORD_DRAIN_GRACE;
                if tokio::time::timeout(bound, pass)
                    .await
                    .map_or(true, |result| result.is_err())
                {
                    failed = true;
                }
            }
            Err(_) => failed = true,
        }
    }
    let summary = crate::billing::summary::refresh_bounded(database, budgets.diagnostic_summary);
    if tokio::time::timeout(budgets.diagnostic_summary, summary)
        .await
        .map_or(true, |result| result.is_err())
    {
        failed = true;
    }
    failed
}

/// Deployment-wide task kinds: at most one node may execute a tick.
pub const GLOBAL_TASK_NAMES: [&str; 4] = [
    "catalog_refresh",
    "retention_cleanup",
    "update_checker",
    "billing_delivery",
];

/// Node-local task kinds: every node runs its own loop.
pub const NODE_LOCAL_TASK_NAMES: [&str; 4] = [
    "checkpoint",
    "metrics_flush",
    "security_events",
    "automatic_backup",
];

/// Whether a task kind is deployment-wide and requires a leader lease in
/// multi mode.
pub fn task_is_global(name: &str) -> bool {
    GLOBAL_TASK_NAMES.contains(&name)
}
const MAX_CALLBACK_KIND_BYTES: usize = 128;

/// Process-owned checkpoint cadence. Idle ticks inspect a transaction counter
/// and touch SQLite only after durable writes; SQLite's automatic checkpoint
/// threshold remains the hard WAL-growth fallback.
pub(crate) const CHECKPOINT_POLL_INTERVAL_S: f64 = 60.0;

#[cfg(feature = "qualification-db-diagnostics")]
const QUALIFICATION_CHECKPOINT_INTERVAL_MIN_S: f64 = 1.0;
#[cfg(feature = "qualification-db-diagnostics")]
const QUALIFICATION_CHECKPOINT_INTERVAL_MAX_S: f64 = 3600.0;

/// Qualification builds may override the cadence; ordinary builds use
/// [`CHECKPOINT_POLL_INTERVAL_S`].
pub(crate) fn effective_checkpoint_interval_s() -> f64 {
    #[cfg(feature = "qualification-db-diagnostics")]
    if let Some(interval) = qualification_checkpoint_interval_override() {
        return interval;
    }
    CHECKPOINT_POLL_INTERVAL_S
}

#[cfg(feature = "qualification-db-diagnostics")]
fn qualification_checkpoint_interval_override() -> Option<f64> {
    let value = std::env::var_os("EGGPOOL_QUALIFICATION_CHECKPOINT_INTERVAL_S")?;
    // Qualification-only override: non-UTF-8 or unparseable values fall back
    // to the default cadence by design (never a startup error).
    parse_qualification_checkpoint_interval(value.to_str().unwrap_or("")).ok()
}

#[cfg(feature = "qualification-db-diagnostics")]
fn parse_qualification_checkpoint_interval(value: &str) -> Result<f64, TaskSpecError> {
    let interval: f64 = value.parse().map_err(|_| TaskSpecError::InvalidInterval {
        name: "checkpoint".to_owned(),
    })?;
    if interval.is_finite()
        && (QUALIFICATION_CHECKPOINT_INTERVAL_MIN_S..=QUALIFICATION_CHECKPOINT_INTERVAL_MAX_S)
            .contains(&interval)
    {
        Ok(interval)
    } else {
        Err(TaskSpecError::InvalidInterval {
            name: "checkpoint".to_owned(),
        })
    }
}

/// Fail fast at startup when the qualification-only checkpoint cadence is
/// present but outside its bounded range. Called from database startup so an
/// invalid qualification environment cannot silently run with defaults.
#[cfg(feature = "qualification-db-diagnostics")]
pub(crate) fn validate_qualification_checkpoint_interval() -> Result<(), crate::db::DatabaseError> {
    if let Some(raw) = std::env::var_os("EGGPOOL_QUALIFICATION_CHECKPOINT_INTERVAL_S") {
        let raw = raw
            .to_str()
            .ok_or_else(|| crate::db::DatabaseError::Integrity {
                detail: "EGGPOOL_QUALIFICATION_CHECKPOINT_INTERVAL_S must be ASCII digits"
                    .to_owned(),
            })?;
        parse_qualification_checkpoint_interval(raw).map_err(|_| {
            crate::db::DatabaseError::Integrity {
                detail: "EGGPOOL_QUALIFICATION_CHECKPOINT_INTERVAL_S must be a number of seconds in 1..=3600"
                    .to_owned(),
            }
        })?;
    }
    Ok(())
}

/// The canonical task names frozen by R001.
pub const RUNTIME_TASK_NAMES: [&str; 8] = [
    "catalog_refresh",
    "retention_cleanup",
    "checkpoint",
    "metrics_flush",
    "security_events",
    "update_checker",
    "automatic_backup",
    "billing_delivery",
];

/// Whether a task is bound to process state or leases generation state per
/// tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskOwnership {
    Process,
    ActiveGenerationLeased,
    /// Reserved only so unsupported ownership is rejected before commit.
    Unsupported,
}

impl TaskOwnership {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::ActiveGenerationLeased => "generation_leased",
            Self::Unsupported => "unsupported",
        }
    }
}

/// Immutable, secret-free description of one recurring task.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeTaskSpec {
    pub name: String,
    pub interval_s: f64,
    pub initial_delay_s: Option<f64>,
    pub run_immediately: bool,
    pub timeout_s: Option<f64>,
    pub ownership: TaskOwnership,
    pub enabled: bool,
    pub description: String,
    pub reloadable_fields: Vec<String>,
    pub generation_dependencies: Vec<String>,
    pub process_dependencies: Vec<String>,
    pub callback_kind: String,
}

/// Explicit capability status for every inventory row.  A deferred row is
/// diagnostic metadata only and is never allowed to create a running loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeTaskCapability {
    pub name: String,
    pub callback_kind: String,
    pub ownership: TaskOwnership,
    pub registered: bool,
    pub future_owner: Option<String>,
    pub reason: Option<String>,
}

impl RuntimeTaskSpec {
    fn validate(&self) -> Result<(), TaskSpecError> {
        if self.name.is_empty() || self.name.len() > MAX_TASK_NAME_BYTES {
            return Err(TaskSpecError::InvalidName {
                name: self.name.clone(),
            });
        }
        if !valid_seconds(self.interval_s) || self.interval_s < 0.0 {
            return Err(TaskSpecError::InvalidInterval {
                name: self.name.clone(),
            });
        }
        // Disabled inventory rows may carry zero as their resolved interval
        // (catalog_refresh is the R001 example).  A task that owns a loop
        // must always have a positive interval.
        if self.enabled && self.interval_s <= 0.0 {
            return Err(TaskSpecError::InvalidInterval {
                name: self.name.clone(),
            });
        }
        if let Some(delay) = self.initial_delay_s
            && (!valid_seconds(delay) || delay < 0.0)
        {
            return Err(TaskSpecError::InvalidInitialDelay {
                name: self.name.clone(),
            });
        }
        if self.run_immediately && self.initial_delay_s.is_some() {
            return Err(TaskSpecError::ConflictingFirstRunSchedule {
                name: self.name.clone(),
            });
        }
        if let Some(timeout) = self.timeout_s
            && (!valid_seconds(timeout) || timeout <= 0.0)
        {
            return Err(TaskSpecError::InvalidTimeout {
                name: self.name.clone(),
            });
        }
        if self.callback_kind.is_empty() || self.callback_kind.len() > MAX_CALLBACK_KIND_BYTES {
            return Err(TaskSpecError::InvalidCallbackKind {
                name: self.name.clone(),
            });
        }
        Ok(())
    }

    fn first_delay(&self) -> Duration {
        if self.run_immediately {
            Duration::ZERO
        } else {
            duration_from_secs_f64_saturating(self.initial_delay_s.unwrap_or(self.interval_s))
        }
    }
}

/// Saturating `Duration::from_secs_f64`: NaN/inf/negative become ZERO instead
/// of panicking (test-injected specs bypass `validate_specs`).
fn duration_from_secs_f64_saturating(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::ZERO)
}

/// Build the authoritative R001 inventory in canonical order.
pub fn runtime_task_inventory() -> Vec<RuntimeTaskSpec> {
    vec![
        spec(
            "catalog_refresh",
            300.0,
            None,
            false,
            TaskOwnership::ActiveGenerationLeased,
            "Periodically refresh the model catalog from enabled accounts",
            &["models.refresh_interval_s"],
            &["catalog", "model_info", "registry", "health_manager"],
            &["db"],
        ),
        spec(
            "retention_cleanup",
            86_400.0,
            None,
            false,
            TaskOwnership::ActiveGenerationLeased,
            "Clean up old requests, events, pings, and expired reservations",
            &[
                "dashboard.retain_request_stats_days",
                "dashboard.retain_event_days",
                "metrics.operational_event_retain_days",
                "metrics.routing_decision_retain_days",
                "models.ping_retain_days",
            ],
            &["router"],
            &["db"],
        ),
        spec(
            "checkpoint",
            effective_checkpoint_interval_s(),
            None,
            true,
            TaskOwnership::Process,
            "Periodic SQLite WAL checkpoint",
            &[],
            &[],
            &["db"],
        ),
        spec(
            "metrics_flush",
            30.0,
            Some(5.0),
            false,
            TaskOwnership::Process,
            "Flush buffered metrics analytics to SQLite",
            &["metrics.write_mode", "metrics.flush_interval_s"],
            &[],
            &["metrics_coalescer"],
        ),
        spec(
            "security_events",
            1.0,
            None,
            true,
            TaskOwnership::Process,
            "Drain bounded authentication event records to SQLite",
            &[],
            &[],
            &["db"],
        ),
        spec(
            "update_checker",
            86_400.0,
            None,
            true,
            TaskOwnership::Process,
            "Periodically check PyPI for new EggPool releases",
            &[],
            &[],
            &["outbound_manager"],
        ),
        spec(
            "automatic_backup",
            86_400.0,
            Some(300.0),
            false,
            TaskOwnership::Process,
            "Create periodic backup archives of config and database",
            &[
                "backup.enabled",
                "backup.interval_s",
                "backup.startup_delay_s",
                "backup.retain_count",
            ],
            &[],
            &["db"],
        ),
        spec(
            "billing_delivery",
            15.0,
            None,
            false,
            TaskOwnership::ActiveGenerationLeased,
            "Deliver due settlements, expire plan periods, and request top-ups",
            &[],
            &["billing", "payments"],
            &["db"],
        ),
    ]
}

/// The billing duties one generation's leased delivery loop owns.
///
/// The schedule gate and the callback both derive from this one plan, so a
/// configured duty is never scheduled with its delivery input withheld.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BillingDutyPlan {
    pub(crate) expire_periods: bool,
    pub(crate) deliver_settlements: bool,
    pub(crate) deliver_topups: bool,
}

impl BillingDutyPlan {
    pub(crate) fn from_config_near(config: &crate::Config, config_path: Option<&Path>) -> Self {
        let paid = config.deployment_profile() == crate::deployment::DeploymentProfile::PublicPaid;
        Self {
            expire_periods: config.billing.allowance_accounting,
            deliver_settlements: paid && config.billing.is_deliverable_near(config_path),
            deliver_topups: config.payments.topup_configured(),
        }
    }

    pub(crate) const fn enabled(self) -> bool {
        self.expire_periods || self.deliver_settlements || self.deliver_topups
    }
}

/// Resolve the inventory against the config values that R001 identifies as
/// task schedule gates.  Disabled rows remain in the inventory so a staged
/// diff can report the transition deterministically, but own no loop.
pub fn runtime_task_specs_for_config(
    config: &crate::Config,
    include_update_checker: bool,
) -> Vec<RuntimeTaskSpec> {
    runtime_task_specs_for_config_near(config, include_update_checker, None)
}

/// Resolve the task inventory against the config values that R001 identifies as
/// schedule gates, resolving environment-backed secret references from the
/// process environment and the config-adjacent env file.
pub fn runtime_task_specs_for_config_near(
    config: &crate::Config,
    include_update_checker: bool,
    config_path: Option<&Path>,
) -> Vec<RuntimeTaskSpec> {
    let mut specs = runtime_task_inventory();
    for task in &mut specs {
        match task.name.as_str() {
            "catalog_refresh" => {
                task.interval_s = config.models.refresh_interval_s as f64;
                task.enabled = task.interval_s > 0.0;
            }
            "retention_cleanup" => {
                task.interval_s = config.metrics.cleanup_interval_s as f64;
            }
            "metrics_flush" => {
                task.interval_s = config.metrics.flush_interval_s as f64;
                task.enabled = config.metrics.write_mode != "immediate";
            }
            "update_checker" => {
                task.enabled = include_update_checker && config.update_checker.enabled;
            }
            "checkpoint" => {
                // SQLite WAL checkpoint maintenance has no PostgreSQL
                // equivalent; the row stays in the inventory but is disabled.
                task.enabled = config.database.backend != crate::config::DatabaseBackend::Postgres;
            }
            "automatic_backup" => {
                task.interval_s = config.backup.interval_s as f64;
                task.initial_delay_s = Some(config.backup.startup_delay_s as f64);
                task.enabled = config.database.backend != crate::config::DatabaseBackend::Postgres
                    && config.backup.enabled
                    && task.interval_s > 0.0;
            }
            "billing_delivery" => {
                // The same leased loop expires plan periods and delivers
                // top-up requests, so it is enabled by any of the three
                // duties rather than by the paid profile alone.
                task.enabled = BillingDutyPlan::from_config_near(config, config_path).enabled();
            }
            _ => {}
        }
    }
    specs
}

#[allow(clippy::too_many_arguments)]
fn spec(
    name: &str,
    interval_s: f64,
    initial_delay_s: Option<f64>,
    run_immediately: bool,
    ownership: TaskOwnership,
    description: &str,
    reloadable_fields: &[&str],
    generation_dependencies: &[&str],
    process_dependencies: &[&str],
) -> RuntimeTaskSpec {
    RuntimeTaskSpec {
        name: name.to_owned(),
        interval_s,
        initial_delay_s,
        run_immediately,
        timeout_s: None,
        ownership,
        enabled: true,
        description: description.to_owned(),
        reloadable_fields: reloadable_fields.iter().map(|v| (*v).to_owned()).collect(),
        generation_dependencies: generation_dependencies
            .iter()
            .map(|v| (*v).to_owned())
            .collect(),
        process_dependencies: process_dependencies
            .iter()
            .map(|v| (*v).to_owned())
            .collect(),
        callback_kind: name.to_owned(),
    }
}

/// The context supplied to one callback invocation. A generation callback
/// owns the lease for the duration of that invocation and drops it before the
/// next sleep; a global callback also carries the leader fence its durable
/// effects must prove.
#[derive(Debug)]
pub struct TaskTickContext {
    generation: Option<GenerationLease>,
    leader: Option<crate::db::domains::coordination::LeaderFence>,
}

impl TaskTickContext {
    fn process(leader: Option<crate::db::domains::coordination::LeaderFence>) -> Self {
        Self {
            generation: None,
            leader,
        }
    }

    fn generation(
        lease: GenerationLease,
        leader: Option<crate::db::domains::coordination::LeaderFence>,
    ) -> Self {
        Self {
            generation: Some(lease),
            leader,
        }
    }

    /// Whether this tick receives process state rather than generation state.
    pub fn is_process(&self) -> bool {
        self.generation.is_none()
    }

    /// Consume the generation lease in this tick, when one was supplied.
    pub fn into_generation(self) -> Option<GenerationLease> {
        self.generation
    }

    /// The leader epoch fencing this tick's durable effects, when global.
    pub fn leader_epoch(&self) -> Option<i64> {
        self.leader.as_ref().map(|fence| fence.epoch())
    }

    /// The global task kind whose leader epoch fences this tick.
    pub fn leader_task_kind(&self) -> Option<&str> {
        self.leader.as_ref().map(|fence| fence.task_kind())
    }

    pub(crate) fn leader_fence(&self) -> Option<&crate::db::domains::coordination::LeaderFence> {
        self.leader.as_ref()
    }
}

pub type TaskCallbackFuture = Pin<Box<dyn Future<Output = Result<(), TaskCallbackError>> + Send>>;
pub type TaskCallback = Arc<dyn Fn(TaskTickContext) -> TaskCallbackFuture + Send + Sync>;

/// Create a callback from an async closure without requiring an async-trait
/// dependency.
pub fn task_callback<F, Fut>(callback: F) -> TaskCallback
where
    F: Fn(TaskTickContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), TaskCallbackError>> + Send + 'static,
{
    Arc::new(move |context| Box::pin(callback(context)))
}

#[derive(Debug, Error, Clone)]
pub enum TaskCallbackError {
    #[error("task callback failed")]
    Failed,
    #[error("task callback failed: {0}")]
    FailedWithDetail(String),
}

/// Callback capabilities are prepared before publication.  Missing entries
/// are a typed error, making deferred business callbacks visible instead
/// of silently registering a no-op.
#[derive(Clone, Default)]
pub struct TaskCallbackRegistry {
    callbacks: BTreeMap<String, TaskCallback>,
    event_notifications: BTreeMap<String, Arc<Notify>>,
}

impl std::fmt::Debug for TaskCallbackRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TaskCallbackRegistry")
            .field("callback_kinds", &self.callbacks.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Run one retention tick and record its bounded projection.
///
/// The supervised task calls this, and a test calls it directly so the
/// projection can be observed without waiting for the cadence. The tick
/// retires eligible history under the policy's row target and time budget,
/// retires the durable health rows on the same schedule, and then reads the
/// oldest retained request through the started index.
///
/// The tick holds the gate only inside a batch, so another request gets the
/// connection between batches.
pub async fn run_retention_cleanup(
    database: &crate::db::Database,
    policy: crate::db::RetentionCleanupPolicy,
    status: &crate::runtime_lifecycle::RetentionStatusStore,
) -> Result<(), TaskCallbackError> {
    let report = crate::db::domains::retention::cleanup_retention(database, policy)
        .await
        .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))?;
    // Expired durable health rows are retired on the same bounded maintenance
    // schedule as the rest of the database, so a stale backoff or quarantine
    // cannot suppress routing indefinitely.
    let now = crate::routing::epoch_seconds() as f64;
    crate::health::AccountBackoffRepository::new(database)
        .expire_old(now)
        .await
        .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))?;
    crate::health::ModelQuarantineRepository::new(database)
        .expire_old(now)
        .await
        .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))?;
    let oldest_retained_request_at = database
        .oldest_retained_request_at()
        .await
        .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))?;
    status.record(crate::runtime_lifecycle::RetentionStatus {
        rows_deleted_last_tick: report.rows_changed,
        oldest_retained_request_at,
        // The tick is behind when it stopped on a bound rather than on an
        // empty eligible set: it reached its target, or it ran out of budget
        // with eligible rows left.
        behind: report.target_reached || report.budget_exhausted,
    });
    Ok(())
}

impl TaskCallbackRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, callback_kind: impl Into<String>, callback: TaskCallback) {
        self.callbacks.insert(callback_kind.into(), callback);
    }

    pub fn with_callback(
        mut self,
        callback_kind: impl Into<String>,
        callback: TaskCallback,
    ) -> Self {
        self.register(callback_kind, callback);
        self
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    fn register_event_notification(
        &mut self,
        callback_kind: impl Into<String>,
        notification: Arc<Notify>,
    ) {
        self.event_notifications
            .insert(callback_kind.into(), notification);
    }

    fn get(&self, callback_kind: &str) -> Option<TaskCallback> {
        self.callbacks.get(callback_kind).cloned()
    }

    fn event_notification(&self, callback_kind: &str) -> Option<Arc<Notify>> {
        self.event_notifications.get(callback_kind).cloned()
    }

    /// Builds a checkpoint callback that skips idle ticks and defers when
    /// foreground work owns the database gate. Diagnostics retain only
    /// scalar outcome categories.
    pub fn with_checkpoint(database: Database) -> Self {
        if database.backend() == crate::db::BackendKind::PostgreSql {
            tracing::warn!(
                "SQLite checkpoint maintenance is disabled under the PostgreSQL backend"
            );
            return Self::new();
        }
        let observed = Arc::new(AtomicU64::new(database.transaction_count()));
        let policy = crate::db::CheckpointMaintenancePolicy::effective();
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        let event_notification = database.checkpoint_event_notification();
        let registry = Self::new().with_callback(
            "checkpoint",
            task_callback(move |_| {
                let database = database.clone();
                let observed = Arc::clone(&observed);
                async move {
                    match database.checkpoint_maintenance(policy, &observed).await {
                        Ok(outcome) => {
                            tracing::debug!(
                                outcome = outcome.as_str(),
                                "checkpoint maintenance tick completed"
                            );
                            Ok(())
                        }
                        Err(error) => {
                            tracing::debug!(
                                error = %error,
                                "checkpoint maintenance tick failed"
                            );
                            Err(TaskCallbackError::Failed)
                        }
                    }
                }
            }),
        );
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        let mut registry = registry;
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        if let Some(notification) = event_notification {
            registry.register_event_notification("checkpoint", notification);
        }
        registry
    }

    /// Register the M5 catalog refresh and bounded historical retention
    /// callbacks. Both callbacks receive a fresh generation lease for each
    /// tick; no generation service is retained by the process supervisor.
    pub fn with_generation_maintenance(
        database: Database,
        retention_status: std::sync::Arc<crate::runtime_lifecycle::RetentionStatusStore>,
    ) -> Self {
        let mut registry = Self::with_checkpoint(database.clone());
        registry.register(
            "billing_delivery",
            task_callback({
                let database = database.clone();
                move |context| {
                    let database = database.clone();
                    async move {
                        let Some(lease) = context.into_generation() else {
                            return Err(TaskCallbackError::Failed);
                        };
                        // One leased loop, three duties. Settlement delivery is
                        // still paid-profile-only; plan-period expiry follows
                        // accounting; top-up requests follow the payment
                        // boundary independently of accounting. The plan is
                        // shared with the schedule gate above. No second
                        // scheduler exists for money.
                        let config = lease.generation().config();
                        let config_path = lease.generation().config_path();
                        let payments = config.payments.clone();
                        let plan = BillingDutyPlan::from_config_near(config, config_path);
                        let billing = if plan.deliver_settlements {
                            lease.generation().billing_delivery_client()
                        } else {
                            None
                        };
                        let topup_payments = plan.deliver_topups.then_some(&payments);
                        if run_billing_delivery_duties(
                            &database,
                            plan.expire_periods,
                            plan.deliver_settlements,
                            billing,
                            topup_payments,
                            BillingDutyBudgets::PRODUCTION,
                            config_path,
                        )
                        .await
                        {
                            Err(TaskCallbackError::Failed)
                        } else {
                            Ok(())
                        }
                    }
                }
            }),
        );
        registry.register(
            "catalog_refresh",
            task_callback({
                let database = database.clone();
                move |context| {
                    let database = database.clone();
                    async move {
                        let Some(lease) = context.into_generation() else {
                            return Err(TaskCallbackError::Failed);
                        };
                        let Some(service) = lease.generation().inference().catalog_service() else {
                            return Err(TaskCallbackError::Failed);
                        };
                        service.refresh().await.map_err(|error| {
                            TaskCallbackError::FailedWithDetail(error.to_string())
                        })?;
                        // Materialization failure is isolated from the refreshed
                        // catalog result: the catalog remains published and the
                        // next tick retries due rows.
                        if let Err(error) =
                            crate::operations::operator::run_automatic_model_info_lifecycle(
                                lease.generation().config(),
                                &database,
                            )
                            .await
                        {
                            tracing::warn!(
                                error = %error,
                                "automatic model-info pass failed after catalog refresh"
                            );
                        }
                        Ok(())
                    }
                }
            }),
        );
        registry.register(
            "retention_cleanup",
            task_callback(move |context| {
                let database = database.clone();
                let retention_status = std::sync::Arc::clone(&retention_status);
                async move {
                    let Some(lease) = context.into_generation() else {
                        return Err(TaskCallbackError::Failed);
                    };
                    let config = lease.generation().config();
                    let policy = crate::db::RetentionCleanupPolicy {
                        request_days: config.dashboard.retain_request_stats_days,
                        event_days: config.dashboard.retain_event_days,
                        ping_days: config.models.ping_retain_days,
                        operational_event_days: config.metrics.operational_event_retain_days,
                        routing_decision_days: config.metrics.routing_decision_retain_days,
                        rollup_days: config.metrics.rollup_retain_days,
                        price_snapshot_days: 180,
                        model_info_observation_seconds: config.model_info.known_ttl_s,
                        max_rows_per_batch: config.maintenance.max_rows_per_batch,
                        max_batches: config.maintenance.max_batches_per_tick,
                        // `Duration::from_secs_f64` panics on a non-finite or
                        // negative argument. `Config::validate` already rejects
                        // those, and the clamps below keep the retention task
                        // fail-safe if an unvalidated candidate ever reaches it.
                        max_tick_duration: Duration::from_secs_f64(
                            config
                                .maintenance
                                .max_tick_duration_ms
                                .clamp(1.0, 86_400_000.0)
                                / 1000.0,
                        ),
                        // The configured row target is what one tick
                        // retires. The maintenance budget stays the inner
                        // bound that keeps one batch small.
                        target_rows_per_tick: config.metrics.cleanup_max_rows_per_pass,
                    };
                    run_retention_cleanup(&database, policy, &retention_status).await
                }
            }),
        );
        registry
    }

    /// Register the process-owned authentication-event writer callback.
    pub(crate) fn register_security_events(
        &mut self,
        writer: std::sync::Arc<tokio::sync::Mutex<crate::security_events::SecurityEventWriter>>,
    ) {
        self.register(
            "security_events",
            task_callback(move |context| {
                let writer = std::sync::Arc::clone(&writer);
                async move {
                    if !context.is_process() {
                        return Err(TaskCallbackError::Failed);
                    }
                    writer
                        .lock()
                        .await
                        .flush_available()
                        .await
                        .map(|_| ())
                        .map_err(|_| TaskCallbackError::Failed)
                }
            }),
        );
    }

    /// Register the process-owned, check-only release callback. The state is
    /// process-owned so it survives generation swaps and remains the single
    /// source for the dashboard update-status projection.
    pub fn register_update_checker(
        &mut self,
        checker: std::sync::Arc<crate::operations::update::UpdateCheckerState>,
    ) {
        self.register(
            "update_checker",
            task_callback(move |context| {
                let checker = std::sync::Arc::clone(&checker);
                async move {
                    if !context.is_process() {
                        return Err(TaskCallbackError::Failed);
                    }
                    checker.check_once().await;
                    Ok(())
                }
            }),
        );
    }

    /// Add the process-owned O006 callback. The callback resolves the current
    /// config on each tick so a successful reload changes backup directory,
    /// env inclusion, and retention without capturing a retiring generation.
    pub fn register_automatic_backup(
        &mut self,
        database: Database,
        config_path: std::path::PathBuf,
    ) {
        if database.backend() == crate::db::BackendKind::PostgreSql {
            tracing::warn!(
                "automatic SQLite backup is disabled under the PostgreSQL backend; use PostgreSQL backup/PITR"
            );
            return;
        }
        self.register(
            "automatic_backup",
            task_callback(move |context| {
                let database = database.clone();
                let config_path = config_path.clone();
                async move {
                    if !context.is_process() {
                        return Err(TaskCallbackError::Failed);
                    }
                    let config = crate::Config::from_toml(&config_path)
                        .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))?;
                    let retain_count = config.backup.retain_count;
                    let service = crate::operations::backup::BackupService::from_config(
                        &config_path,
                        &config,
                    );
                    service
                        .create(&database)
                        .await
                        .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))?;
                    let _ = service.prune_async(retain_count).await;
                    Ok(())
                }
            }),
        );
    }

    pub fn available_kinds(&self) -> Vec<String> {
        self.callbacks.keys().cloned().collect()
    }

    pub fn capability_inventory(&self) -> Vec<RuntimeTaskCapability> {
        let registered = self.available_kinds().into_iter().collect::<BTreeSet<_>>();
        runtime_task_inventory()
            .into_iter()
            .map(|spec| {
                let is_registered = registered.contains(&spec.callback_kind);
                let (future_owner, reason) = if is_registered {
                    (None, None)
                } else {
                    let owner = match spec.name.as_str() {
                        "metrics_flush" => "metrics/background integration",
                        "security_events" => "authentication event audit",
                        "update_checker" => "operational update capability",
                        "automatic_backup" => "backup/recovery capability",
                        "billing_delivery" => {
                            "billing settlement delivery, ledger expiry, and top-up delivery"
                        }
                        _ => "future runtime maintenance plan",
                    };
                    (
                        Some(owner.to_owned()),
                        Some("Rust business capability is not implemented".to_owned()),
                    )
                };
                RuntimeTaskCapability {
                    name: spec.name,
                    callback_kind: spec.callback_kind,
                    ownership: spec.ownership,
                    registered: is_registered,
                    future_owner,
                    reason,
                }
            })
            .collect()
    }
}

/// Stable result of comparing two inventory snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskSpecDiff {
    pub added: Vec<RuntimeTaskSpec>,
    pub removed: Vec<RuntimeTaskSpec>,
    pub rescheduled: Vec<(RuntimeTaskSpec, RuntimeTaskSpec)>,
    pub unchanged: Vec<RuntimeTaskSpec>,
}

impl TaskSpecDiff {
    fn names(specs: &[RuntimeTaskSpec]) -> BTreeMap<String, RuntimeTaskSpec> {
        specs
            .iter()
            .cloned()
            .map(|spec| (spec.name.clone(), spec))
            .collect()
    }

    fn compute(
        current: &[RuntimeTaskSpec],
        candidate: &[RuntimeTaskSpec],
    ) -> Result<Self, TaskSpecError> {
        let current = validate_specs(current)?;
        let candidate = validate_specs(candidate)?;
        let current = Self::names(&current);
        let candidate = Self::names(&candidate);
        let names = current
            .keys()
            .chain(candidate.keys())
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut diff = Self {
            added: Vec::new(),
            removed: Vec::new(),
            rescheduled: Vec::new(),
            unchanged: Vec::new(),
        };
        for name in names {
            match (current.get(&name), candidate.get(&name)) {
                (None, Some(next)) if next.enabled => diff.added.push(next.clone()),
                (Some(previous), None) if previous.enabled => diff.removed.push(previous.clone()),
                (Some(previous), Some(next)) if !previous.enabled && next.enabled => {
                    diff.added.push(next.clone())
                }
                (Some(previous), Some(next)) if previous.enabled && !next.enabled => {
                    diff.removed.push(previous.clone())
                }
                (Some(previous), Some(next)) if previous.enabled && next.enabled => {
                    if previous != next {
                        diff.rescheduled.push((previous.clone(), next.clone()));
                    } else {
                        diff.unchanged.push(previous.clone());
                    }
                }
                (Some(previous), Some(_next)) => diff.unchanged.push(previous.clone()),
                _ => {}
            }
        }
        Ok(diff)
    }

    pub fn added_names(&self) -> Vec<String> {
        self.added.iter().map(|spec| spec.name.clone()).collect()
    }

    pub fn removed_names(&self) -> Vec<String> {
        self.removed.iter().map(|spec| spec.name.clone()).collect()
    }

    pub fn rescheduled_names(&self) -> Vec<String> {
        self.rescheduled
            .iter()
            .map(|(_, spec)| spec.name.clone())
            .collect()
    }
}

fn validate_specs(specs: &[RuntimeTaskSpec]) -> Result<Vec<RuntimeTaskSpec>, TaskSpecError> {
    let mut names = BTreeSet::new();
    for spec in specs {
        spec.validate()?;
        if !names.insert(spec.name.clone()) {
            return Err(TaskSpecError::DuplicateName {
                name: spec.name.clone(),
            });
        }
    }
    Ok(specs.to_vec())
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum TaskSpecError {
    #[error("task name is invalid: {name}")]
    InvalidName { name: String },
    #[error("task {name} has an invalid interval")]
    InvalidInterval { name: String },
    #[error("task {name} has an invalid initial delay")]
    InvalidInitialDelay { name: String },
    #[error("task {name} has both immediate and explicit first-run scheduling")]
    ConflictingFirstRunSchedule { name: String },
    #[error("task {name} has an invalid timeout")]
    InvalidTimeout { name: String },
    #[error("task {name} has an invalid callback kind")]
    InvalidCallbackKind { name: String },
    #[error("duplicate task name: {name}")]
    DuplicateName { name: String },
    #[error("task {name} has no registered callback capability ({callback_kind})")]
    MissingCallbackCapability { name: String, callback_kind: String },
    #[error("task ownership is unsupported for {name}")]
    UnsupportedOwnership { name: String },
    #[error("task supervisor is shutting down")]
    ShuttingDown,
    #[error("task diff has already been finalized")]
    AlreadyFinalized,
    #[error("prepared task state does not match the computed diff")]
    InconsistentPreparedState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskControl {
    Running,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutcome {
    Success,
    Error,
    TimedOut,
    Panicked,
    GenerationUnavailable,
    LeaderUnavailable,
    Cancelled,
}

impl TaskOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Error => "error",
            Self::TimedOut => "timeout",
            Self::Panicked => "panic_or_join_failure",
            Self::GenerationUnavailable => "generation_unavailable",
            Self::LeaderUnavailable => "leader_unavailable",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeTaskSnapshot {
    pub name: String,
    pub ownership: TaskOwnership,
    pub enabled: bool,
    pub running: bool,
    pub interval_s: f64,
    pub initial_delay_s: Option<f64>,
    pub initial_delay_class: &'static str,
    pub tick_count: u64,
    pub last_outcome: Option<TaskOutcome>,
    pub last_elapsed_ms: Option<u64>,
    pub in_tick: bool,
    pub reschedule_count: u64,
}

struct TaskState {
    spec: RuntimeTaskSpec,
    callback: TaskCallback,
    event_notification: Option<Arc<Notify>>,
    cancel: watch::Sender<TaskControl>,
    cancel_notify: Notify,
    cancelled: AtomicBool,
    join: Mutex<Option<JoinHandle<()>>>,
    running: AtomicBool,
    in_tick: AtomicBool,
    tick_count: AtomicU64,
    flush_sequence: AtomicU64,
    reschedule_count: AtomicU64,
    last_outcome: Mutex<Option<TaskOutcome>>,
    last_elapsed_ms: Mutex<Option<u64>>,
}

impl TaskState {
    fn new(
        spec: RuntimeTaskSpec,
        callback: TaskCallback,
        event_notification: Option<Arc<Notify>>,
    ) -> Arc<Self> {
        let (cancel, _) = watch::channel(TaskControl::Running);
        Arc::new(Self {
            spec,
            callback,
            event_notification,
            cancel,
            cancel_notify: Notify::new(),
            cancelled: AtomicBool::new(false),
            join: Mutex::new(None),
            running: AtomicBool::new(false),
            in_tick: AtomicBool::new(false),
            tick_count: AtomicU64::new(0),
            flush_sequence: AtomicU64::new(0),
            reschedule_count: AtomicU64::new(0),
            last_outcome: Mutex::new(None),
            last_elapsed_ms: Mutex::new(None),
        })
    }

    fn start(self: &Arc<Self>, supervisor: Arc<SupervisorInner>) {
        if self.running.swap(true, Ordering::AcqRel) {
            // Already running: spawning again would detach the prior
            // JoinHandle (it keeps running untracked). Fail closed and stay
            // loud in release (debug_assert is compiled out).
            tracing::error!(
                task = self.spec.name.as_str(),
                "task started while already running"
            );
            debug_assert!(false, "task started while already running");
            return;
        }
        let state = Arc::clone(self);
        let join = tokio::spawn(async move { run_task(state, supervisor).await });
        *self.join.lock().unwrap_or_else(|e| e.into_inner()) = Some(join);
    }

    fn record(&self, outcome: TaskOutcome, elapsed: Duration) {
        self.tick_count.fetch_add(1, Ordering::Relaxed);
        *self.last_outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
        *self
            .last_elapsed_ms
            .lock()
            .unwrap_or_else(|e| e.into_inner()) =
            Some(elapsed.as_millis().min(u64::MAX as u128) as u64);
    }

    fn snapshot(&self) -> RuntimeTaskSnapshot {
        let initial_delay_class = if self.spec.run_immediately {
            "immediate"
        } else if self.spec.initial_delay_s.is_some() {
            "explicit"
        } else {
            "interval"
        };
        RuntimeTaskSnapshot {
            name: self.spec.name.clone(),
            ownership: self.spec.ownership,
            enabled: self.spec.enabled,
            running: self.running.load(Ordering::Acquire),
            interval_s: self.spec.interval_s,
            initial_delay_s: self.spec.initial_delay_s,
            initial_delay_class,
            tick_count: self.tick_count.load(Ordering::Relaxed),
            last_outcome: *self.last_outcome.lock().unwrap_or_else(|e| e.into_inner()),
            last_elapsed_ms: *self
                .last_elapsed_ms
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
            in_tick: self.in_tick.load(Ordering::Acquire),
            reschedule_count: self.reschedule_count.load(Ordering::Relaxed),
        }
    }
}

struct SupervisorInner {
    tasks: Mutex<BTreeMap<String, Arc<TaskState>>>,
    callbacks: Mutex<TaskCallbackRegistry>,
    generation_manager: Mutex<Option<RuntimeManager>>,
    coordination: Mutex<Option<Arc<crate::coordination::SharedCoordination>>>,
    shutting_down: AtomicBool,
    transition_count: AtomicUsize,
}

/// The single process-owned recurring task supervisor.
#[derive(Clone)]
pub struct RuntimeTaskSupervisor {
    inner: Arc<SupervisorInner>,
}

impl std::fmt::Debug for RuntimeTaskSupervisor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RuntimeTaskSupervisor")
            .field("task_count", &self.task_count())
            .field("running_count", &self.running_count())
            .field("shutting_down", &self.is_shutting_down())
            .finish()
    }
}

impl Default for RuntimeTaskSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl RuntimeTaskSupervisor {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(SupervisorInner {
                tasks: Mutex::new(BTreeMap::new()),
                callbacks: Mutex::new(TaskCallbackRegistry::new()),
                generation_manager: Mutex::new(None),
                coordination: Mutex::new(None),
                shutting_down: AtomicBool::new(false),
                transition_count: AtomicUsize::new(0),
            }),
        }
    }

    pub fn with_callbacks(callbacks: TaskCallbackRegistry) -> Self {
        let supervisor = Self::new();
        *supervisor
            .inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = callbacks;
        supervisor
    }

    /// Attach the process's active-generation authority.  The manager is
    /// cloned as a handle; no generation is captured by a task loop.
    pub fn set_generation_manager(&self, manager: RuntimeManager) {
        *self
            .inner
            .generation_manager
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(manager);
    }

    /// Attach shared coordination for multi-mode leader leases. `None` keeps
    /// single mode unchanged.
    pub(crate) fn set_coordination(
        &self,
        coordination: Option<Arc<crate::coordination::SharedCoordination>>,
    ) {
        *self
            .inner
            .coordination
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = coordination;
    }

    pub fn register_callback(&self, callback_kind: impl Into<String>, callback: TaskCallback) {
        self.inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register(callback_kind, callback);
    }

    /// Register the process-owned O006 callback in the supervisor's shared
    /// callback registry before a task diff is committed.
    pub fn register_automatic_backup(&self, database: Database, config_path: std::path::PathBuf) {
        self.inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register_automatic_backup(database, config_path);
    }

    pub fn register_metrics_flush(
        &self,
        coalescer: std::sync::Arc<crate::operations::metrics::MetricsWriteCoalescer>,
    ) {
        self.inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register(
                "metrics_flush",
                task_callback(move |context| {
                    let coalescer = std::sync::Arc::clone(&coalescer);
                    async move {
                        if !context.is_process() {
                            return Err(TaskCallbackError::Failed);
                        }
                        coalescer
                            .flush()
                            .await
                            .map(|_| ())
                            .map_err(|error| TaskCallbackError::FailedWithDetail(error.to_string()))
                    }
                }),
            );
    }

    /// Return callback capabilities available to the current process. Reload
    /// preflight uses this to keep deferred business callbacks explicit
    /// rather than silently installing no-op loops.
    pub fn available_callback_kinds(&self) -> Vec<String> {
        self.inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .available_kinds()
    }

    pub fn capability_inventory(&self) -> Vec<RuntimeTaskCapability> {
        self.inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .capability_inventory()
    }

    pub fn task_count(&self) -> usize {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    pub fn running_count(&self) -> usize {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|task| task.running.load(Ordering::Acquire))
            .count()
    }

    pub fn join_handle_count(&self) -> usize {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|task| {
                task.join
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_some()
            })
            .count()
    }

    pub fn transition_count(&self) -> usize {
        self.inner.transition_count.load(Ordering::Relaxed)
    }

    pub fn is_shutting_down(&self) -> bool {
        self.inner.shutting_down.load(Ordering::Acquire)
    }

    /// Quiesce scheduling synchronously.  The lifecycle owner calls this at
    /// the shutdown admission point; [`Self::shutdown_with_timeout`] later
    /// joins the already-cancelled callbacks during the drain phase.
    pub fn begin_shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::Release);
        let tasks = self
            .inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect::<Vec<_>>();
        for task in tasks {
            cancel_task(&task);
        }
    }

    pub fn task_snapshot(&self, name: &str) -> Option<RuntimeTaskSnapshot> {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .map(|task| task.snapshot())
    }

    pub fn snapshot(&self) -> Vec<RuntimeTaskSnapshot> {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|task| task.snapshot())
            .collect()
    }

    pub fn active_specs(&self) -> Vec<RuntimeTaskSpec> {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|task| task.spec.clone())
            .collect()
    }

    /// Resolve the authoritative inventory to the capabilities that can
    /// actually run in this process. Deferred inventory rows remain visible
    /// through [`Self::capability_inventory`] but own no loop.
    pub fn available_specs_for_config(
        &self,
        config: &crate::Config,
        include_update_checker: bool,
    ) -> Vec<RuntimeTaskSpec> {
        self.available_specs_for_config_near(config, include_update_checker, None)
    }

    /// Resolve the runnable task inventory, resolving environment-backed
    /// secret references from the process environment and the config-adjacent
    /// env file.
    pub fn available_specs_for_config_near(
        &self,
        config: &crate::Config,
        include_update_checker: bool,
        config_path: Option<&Path>,
    ) -> Vec<RuntimeTaskSpec> {
        let available = self
            .available_callback_kinds()
            .into_iter()
            .collect::<BTreeSet<_>>();
        runtime_task_specs_for_config_near(config, include_update_checker, config_path)
            .into_iter()
            .filter(|spec| available.contains(&spec.callback_kind))
            .collect()
    }

    pub fn prepare_diff(
        &self,
        current_specs: &[RuntimeTaskSpec],
        candidate_specs: &[RuntimeTaskSpec],
    ) -> Result<PreparedTaskDiff, TaskSpecError> {
        let callbacks = self
            .inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.prepare_diff_with_callbacks(current_specs, candidate_specs, &callbacks)
    }

    pub fn prepare_diff_with_callbacks(
        &self,
        current_specs: &[RuntimeTaskSpec],
        candidate_specs: &[RuntimeTaskSpec],
        callbacks: &TaskCallbackRegistry,
    ) -> Result<PreparedTaskDiff, TaskSpecError> {
        if self.is_shutting_down() {
            return Err(TaskSpecError::ShuttingDown);
        }
        let diff = TaskSpecDiff::compute(current_specs, candidate_specs)?;
        for spec in diff
            .added
            .iter()
            .chain(diff.rescheduled.iter().map(|(_, next)| next))
        {
            if spec.ownership != TaskOwnership::Process
                && spec.ownership != TaskOwnership::ActiveGenerationLeased
            {
                return Err(TaskSpecError::UnsupportedOwnership {
                    name: spec.name.clone(),
                });
            }
            if callbacks.get(&spec.callback_kind).is_none() {
                return Err(TaskSpecError::MissingCallbackCapability {
                    name: spec.name.clone(),
                    callback_kind: spec.callback_kind.clone(),
                });
            }
        }

        // Allocate callback/channel state during preflight.  Commit only
        // inserts these prepared states and starts their loops.
        let mut prepared = Vec::new();
        for spec in diff
            .rescheduled
            .iter()
            .map(|(_, next)| next)
            .chain(diff.added.iter())
        {
            let Some(callback) = callbacks.get(&spec.callback_kind) else {
                return Err(TaskSpecError::MissingCallbackCapability {
                    name: spec.name.clone(),
                    callback_kind: spec.callback_kind.clone(),
                });
            };
            prepared.push(TaskState::new(
                spec.clone(),
                callback,
                callbacks.event_notification(&spec.callback_kind),
            ));
        }
        Ok(PreparedTaskDiff {
            supervisor: self.clone(),
            diff,
            prepared,
            state: PreparedDiffState::Prepared,
            previous_specs: current_specs.to_vec(),
        })
    }

    pub async fn shutdown(&self) -> TaskShutdownReport {
        self.shutdown_with_timeout(DEFAULT_SHUTDOWN_TIMEOUT).await
    }

    pub async fn shutdown_with_timeout(&self, timeout: Duration) -> TaskShutdownReport {
        self.begin_shutdown();
        let tasks = {
            let mut map = self.inner.tasks.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *map).into_values().collect::<Vec<_>>()
        };
        let started = tasks.len();
        // A shutdown deadline that is not representable fails closed into the
        // existing timed-out outcome instead of panicking on the instant
        // arithmetic.
        let deadline_result = crate::operations::process::checked_deadline(timeout);
        let mut timed_out = deadline_result.is_err();
        let deadline = deadline_result.unwrap_or_else(|_| tokio::time::Instant::now());
        let mut joined = 0;
        for task in tasks {
            cancel_task(&task);
            let join = task.join.lock().unwrap_or_else(|e| e.into_inner()).take();
            let Some(mut join) = join else { continue };
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if tokio::time::timeout(remaining, &mut join).await.is_err() {
                timed_out = true;
                join.abort();
                let _ = join.await;
            }
            task.running.store(false, Ordering::Release);
            joined += 1;
        }
        TaskShutdownReport {
            started,
            joined,
            remaining: self.task_count(),
            timed_out,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreparedDiffState {
    Prepared,
    Committed,
    Discarded,
}

/// Side-effect-free task changes staged for a later accepted publication.
pub struct PreparedTaskDiff {
    supervisor: RuntimeTaskSupervisor,
    diff: TaskSpecDiff,
    prepared: Vec<Arc<TaskState>>,
    state: PreparedDiffState,
    previous_specs: Vec<RuntimeTaskSpec>,
}

impl std::fmt::Debug for PreparedTaskDiff {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedTaskDiff")
            .field("added", &self.diff.added_names())
            .field("removed", &self.diff.removed_names())
            .field("rescheduled", &self.diff.rescheduled_names())
            .field("state", &self.state)
            .finish()
    }
}

impl PreparedTaskDiff {
    pub fn diff(&self) -> &TaskSpecDiff {
        &self.diff
    }

    pub fn preflight(&self) -> Result<(), TaskSpecError> {
        if self.state != PreparedDiffState::Prepared {
            return Err(TaskSpecError::AlreadyFinalized);
        }
        Ok(())
    }

    /// Apply exactly the affected operations.  The caller invokes this only
    /// after the runtime publication acceptance point; no callback can run
    /// while this diff is merely staged.
    ///
    /// The apply is all-or-nothing: the shutdown state is sampled before the
    /// first mutation and the prepared set is length-checked up front, so this
    /// never returns an error after a task has already been started. A
    /// mid-apply error would leave started tasks in the registry under the new
    /// spec while the caller's `rollback` only clears the prepared set, so the
    /// reload would report `Aborted` with half the diff live.
    pub async fn commit(&mut self) -> Result<TaskTransition, TaskSpecError> {
        self.preflight()?;
        if self.supervisor.is_shutting_down() {
            return Err(TaskSpecError::ShuttingDown);
        }

        let prepared: Vec<Arc<TaskState>> = std::mem::take(&mut self.prepared);
        if prepared.len() != self.diff.rescheduled.len() + self.diff.added.len() {
            return Err(TaskSpecError::InconsistentPreparedState);
        }
        let mut prepared = prepared.into_iter();
        for spec in &self.diff.removed {
            if let Some(task) = self.remove_task(&spec.name) {
                stop_task(task).await;
            }
        }
        for spec in &self.diff.rescheduled {
            if let Some(task) = self.remove_task(&spec.0.name) {
                stop_task(task).await;
            }
            let task = prepared
                .next()
                .ok_or(TaskSpecError::InconsistentPreparedState)?;
            task.reschedule_count.fetch_add(1, Ordering::Relaxed);
            self.insert_and_start(task).await;
        }
        for spec in &self.diff.added {
            let task = prepared
                .next()
                .ok_or(TaskSpecError::InconsistentPreparedState)?;
            debug_assert_eq!(task.spec.name, spec.name);
            self.insert_and_start(task).await;
        }
        self.state = PreparedDiffState::Committed;
        self.supervisor
            .inner
            .transition_count
            .fetch_add(1, Ordering::Relaxed);
        Ok(TaskTransition {
            added: self.diff.added_names(),
            removed: self.diff.removed_names(),
            rescheduled: self.diff.rescheduled_names(),
            unchanged: self
                .diff
                .unchanged
                .iter()
                .map(|spec| spec.name.clone())
                .collect(),
        })
    }

    /// Restore the pre-commit spec set after a later acceptance step fails.
    /// The normal commit path is fail-fast before mutation; this inverse path
    /// is retained for the rare SQLite commit/compensation boundary.
    pub async fn rollback_committed(&mut self) -> Result<(), TaskSpecError> {
        if self.state != PreparedDiffState::Committed {
            return Err(TaskSpecError::AlreadyFinalized);
        }
        let current = self.supervisor.active_specs();
        let mut inverse = self
            .supervisor
            .prepare_diff(&current, &self.previous_specs)?;
        inverse.commit().await?;
        self.state = PreparedDiffState::Discarded;
        Ok(())
    }

    fn remove_task(&self, name: &str) -> Option<Arc<TaskState>> {
        self.supervisor
            .inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(name)
    }

    async fn insert_and_start(&self, task: Arc<TaskState>) {
        let old = self
            .supervisor
            .inner
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(task.spec.name.clone(), Arc::clone(&task));
        // Never orphan a running task under a reused name: stop the previous
        // handle before starting the replacement.
        if let Some(old) = old {
            stop_task(old).await;
        }
        task.start(Arc::clone(&self.supervisor.inner));
    }

    /// Discarding a prepared diff is synchronous and idempotent.  Prepared
    /// channels have no running task, so dropping them is sufficient cleanup.
    pub fn rollback(&mut self) {
        if self.state == PreparedDiffState::Prepared {
            self.prepared.clear();
            self.state = PreparedDiffState::Discarded;
        }
    }

    pub fn discard(&mut self) {
        self.rollback();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskTransition {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub rescheduled: Vec<String>,
    pub unchanged: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskShutdownReport {
    pub started: usize,
    pub joined: usize,
    pub remaining: usize,
    pub timed_out: bool,
}

async fn stop_task(task: Arc<TaskState>) {
    cancel_task(&task);
    let join = task.join.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(mut join) = join
        && tokio::time::timeout(DEFAULT_SHUTDOWN_TIMEOUT, &mut join)
            .await
            .is_err()
    {
        join.abort();
        let _ = join.await;
    }
    task.running.store(false, Ordering::Release);
}

async fn run_task(state: Arc<TaskState>, supervisor: Arc<SupervisorInner>) {
    if !wait_or_cancel(&state, state.spec.first_delay()).await {
        state.running.store(false, Ordering::Release);
        return;
    }

    loop {
        if state.cancelled.load(Ordering::Acquire) {
            state.running.store(false, Ordering::Release);
            return;
        }
        state.in_tick.store(true, Ordering::Release);
        let started = Instant::now();
        let coordination = supervisor
            .coordination
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(coordination) = coordination.as_ref() {
            // Every task tick keeps the node lease alive, so a serving node
            // needs no separate heartbeat kind. A stopped node stops ticking
            // and its lease, permits, and raw-body reservations expire in
            // database time. Expired coordination rows are cleaned on the
            // same bounded maintenance cadence.
            if let Err(error) = coordination.renew_node_lease_if_due().await {
                tracing::warn!(%error, "shared coordination node lease renewal failed");
            }
            if let Err(error) = coordination.prune_expired_if_due().await {
                tracing::warn!(%error, "shared coordination cleanup failed");
            }
        }
        let leader = if let Some(coordination) = coordination {
            if task_is_global(&state.spec.name) {
                let acquired = tokio::select! {
                    result = coordination.acquire_leader(
                        &state.spec.name,
                        crate::coordination::LEADER_LEASE_TTL_SECONDS,
                    ) => result,
                    _ = state.cancel_notify.notified() => {
                        state.in_tick.store(false, Ordering::Release);
                        state.running.store(false, Ordering::Release);
                        return;
                    }
                };
                match acquired {
                    Ok(Some(lease)) => {
                        tracing::debug!(
                            task = state.spec.name.as_str(),
                            epoch = lease.epoch(),
                            "shared task leadership acquired"
                        );
                        Some(lease)
                    }
                    Ok(None) => {
                        tracing::debug!(
                            task = state.spec.name.as_str(),
                            "shared task leadership is held by another node"
                        );
                        state.in_tick.store(false, Ordering::Release);
                        let outcome = TaskOutcome::LeaderUnavailable;
                        state.record(outcome, started.elapsed());
                        if state.cancelled.load(Ordering::Acquire)
                            || !wait_for_next_tick(
                                &state,
                                duration_from_secs_f64_saturating(state.spec.interval_s),
                            )
                            .await
                        {
                            state.running.store(false, Ordering::Release);
                            return;
                        }
                        continue;
                    }
                    Err(error) => {
                        tracing::warn!(
                            %error,
                            task = state.spec.name.as_str(),
                            "shared task leadership acquisition failed"
                        );
                        state.in_tick.store(false, Ordering::Release);
                        let outcome = TaskOutcome::LeaderUnavailable;
                        state.record(outcome, started.elapsed());
                        if state.cancelled.load(Ordering::Acquire)
                            || !wait_for_next_tick(
                                &state,
                                duration_from_secs_f64_saturating(state.spec.interval_s),
                            )
                            .await
                        {
                            state.running.store(false, Ordering::Release);
                            return;
                        }
                        continue;
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let outcome = run_owned_callback(&state, &supervisor, leader).await;
        state.in_tick.store(false, Ordering::Release);
        state.record(outcome, started.elapsed());
        // A node-local buffer flush records a unique per-node event
        // identity after its batch commits. The node id is part of the
        // durable key, so two nodes never collide on the same batch, and
        // the sequence makes a repeated flush distinct instead of silently
        // collapsing the second batch. A record failure is reported and
        // never marks the flush itself failed.
        if matches!(outcome, TaskOutcome::Success)
            && !task_is_global(&state.spec.name)
            && matches!(
                state.spec.name.as_str(),
                "metrics_flush" | "security_events"
            )
        {
            let coordination = supervisor
                .coordination
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(coordination) = coordination {
                let sequence = state.flush_sequence.fetch_add(1, Ordering::Relaxed);
                let event_key = format!("{}-{sequence}", state.spec.name);
                if let Err(error) = coordination
                    .record_flush_event(&state.spec.name, &event_key)
                    .await
                {
                    tracing::warn!(
                        %error,
                        task = state.spec.name.as_str(),
                        "node-local flush event identity was not recorded"
                    );
                }
            }
        }
        if matches!(outcome, TaskOutcome::Cancelled) || state.cancelled.load(Ordering::Acquire) {
            state.running.store(false, Ordering::Release);
            return;
        }
        if !wait_for_next_tick(
            &state,
            duration_from_secs_f64_saturating(state.spec.interval_s),
        )
        .await
        {
            state.running.store(false, Ordering::Release);
            return;
        }
    }
}

async fn run_owned_callback(
    state: &Arc<TaskState>,
    supervisor: &Arc<SupervisorInner>,
    leader: Option<crate::coordination::LeaderLease>,
) -> TaskOutcome {
    if let Some(lease) = leader.as_ref()
        && lease.verify().await.is_err()
    {
        let _ = lease.release().await;
        return TaskOutcome::LeaderUnavailable;
    }
    let fence = leader.as_ref().map(|lease| lease.fence());
    let outcome = match state.spec.ownership {
        TaskOwnership::Process => {
            run_callback(
                state,
                TaskTickContext::process(fence.clone()),
                leader.clone(),
            )
            .await
        }
        TaskOwnership::ActiveGenerationLeased => {
            let manager = supervisor
                .generation_manager
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            match manager.as_ref() {
                None => TaskOutcome::GenerationUnavailable,
                Some(manager) => {
                    let lease = tokio::select! {
                        result = manager.acquire() => result,
                        _ = state.cancel_notify.notified() => {
                            return TaskOutcome::Cancelled;
                        }
                    };
                    match lease {
                        Ok(lease) => {
                            run_callback(
                                state,
                                TaskTickContext::generation(lease, fence.clone()),
                                leader.clone(),
                            )
                            .await
                        }
                        Err(GenerationAcquireError::ShuttingDown) => TaskOutcome::Cancelled,
                        Err(GenerationAcquireError::AdmissionClosed) => {
                            TaskOutcome::GenerationUnavailable
                        }
                    }
                }
            }
        }
        TaskOwnership::Unsupported => TaskOutcome::Error,
    };
    if let Some(lease) = leader {
        let epoch = lease.epoch();
        let verified = lease.verify().await.is_ok();
        let _ = lease.release().await;
        tracing::debug!(
            task = state.spec.name.as_str(),
            epoch,
            verified,
            "shared task leadership released"
        );
        if matches!(outcome, TaskOutcome::Success) && !verified {
            return TaskOutcome::LeaderUnavailable;
        }
    }
    outcome
}

async fn wait_for_next_tick(state: &TaskState, delay: Duration) -> bool {
    if let Some(notification) = &state.event_notification {
        let notified = notification.notified();
        if state.cancelled.load(Ordering::Acquire) {
            return false;
        }
        tokio::select! {
            _ = tokio::time::sleep(delay) => true,
            _ = notified => !state.cancelled.load(Ordering::Acquire),
            _ = state.cancel_notify.notified() => false,
        }
    } else {
        wait_or_cancel(state, delay).await
    }
}

async fn wait_or_cancel(state: &TaskState, delay: Duration) -> bool {
    let notified = state.cancel_notify.notified();
    if state.cancelled.load(Ordering::Acquire) {
        return false;
    }
    if delay.is_zero() {
        return !state.cancelled.load(Ordering::Acquire);
    }
    tokio::select! {
        _ = tokio::time::sleep(delay) => true,
        _ = notified => false,
    }
}

async fn run_callback(
    state: &TaskState,
    context: TaskTickContext,
    leader: Option<crate::coordination::LeaderLease>,
) -> TaskOutcome {
    let callback = Arc::clone(&state.callback);
    let fence = context.leader_fence().cloned();
    let mut tick = tokio::spawn(async move {
        let future = (callback)(context);
        match fence {
            Some(fence) => crate::db::with_leader_fence(fence, future).await,
            None => future.await,
        }
    });
    let notified = state.cancel_notify.notified();
    let lease_lost = Arc::new(Notify::new());
    let renewal = leader.as_ref().map(|lease| {
        let lease = lease.clone();
        let lease_lost = Arc::clone(&lease_lost);
        tokio::spawn(async move {
            let cadence = lease.renewal_interval();
            let ttl_seconds = lease.ttl_seconds();
            let mut next = tokio::time::Instant::now() + cadence;
            loop {
                tokio::time::sleep_until(next).await;
                if lease.renew(ttl_seconds).await.is_err() {
                    lease_lost.notify_one();
                    return;
                }
                next = tokio::time::Instant::now() + cadence;
            }
        })
    });
    let completion = async {
        if let Some(timeout_s) = state.spec.timeout_s {
            tokio::select! {
                result = &mut tick => Some(match result {
                    Ok(Ok(())) => TaskOutcome::Success,
                    Ok(Err(_)) => TaskOutcome::Error,
                    Err(_) => TaskOutcome::Panicked,
                }),
                _ = tokio::time::sleep(duration_from_secs_f64_saturating(timeout_s)) => {
                    tick.abort();
                    let _ = tick.await;
                    Some(TaskOutcome::TimedOut)
                },
                _ = notified => {
                    tick.abort();
                    let _ = tick.await;
                    Some(TaskOutcome::Cancelled)
                },
                _ = lease_lost.notified() => {
                    tick.abort();
                    let _ = tick.await;
                    Some(TaskOutcome::LeaderUnavailable)
                },
            }
        } else {
            tokio::select! {
                result = &mut tick => Some(match result {
                    Ok(Ok(())) => TaskOutcome::Success,
                    Ok(Err(_)) => TaskOutcome::Error,
                    Err(_) => TaskOutcome::Panicked,
                }),
                _ = notified => {
                    tick.abort();
                    let _ = tick.await;
                    Some(TaskOutcome::Cancelled)
                },
                _ = lease_lost.notified() => {
                    tick.abort();
                    let _ = tick.await;
                    Some(TaskOutcome::LeaderUnavailable)
                },
            }
        }
    };
    let outcome = completion.await.unwrap_or(TaskOutcome::Cancelled);
    if let Some(renewal) = renewal {
        renewal.abort();
        let _ = renewal.await;
    }
    outcome
}

fn cancel_task(task: &TaskState) {
    task.cancelled.store(true, Ordering::Release);
    let _ = task.cancel.send(TaskControl::Stop);
    task.cancel_notify.notify_one();
}

fn valid_seconds(value: f64) -> bool {
    value.is_finite() && value <= Duration::MAX.as_secs_f64()
}

#[cfg(all(test, feature = "qualification-db-diagnostics"))]
mod qualification_checkpoint_tests {
    use super::*;

    #[test]
    fn checkpoint_interval_override_accepts_only_bounded_seconds() {
        assert_eq!(parse_qualification_checkpoint_interval("1").unwrap(), 1.0);
        assert_eq!(
            parse_qualification_checkpoint_interval("3600").unwrap(),
            3600.0
        );
        for value in ["", "0", "0.5", "3600.5", "-4", "infinite", "secret"] {
            assert!(
                parse_qualification_checkpoint_interval(value).is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn checkpoint_inventory_uses_process_maintenance_cadence() {
        let specs: std::collections::BTreeMap<_, _> = runtime_task_inventory()
            .into_iter()
            .map(|spec| (spec.name.clone(), spec))
            .collect();
        let checkpoint = specs.get("checkpoint").expect("checkpoint task exists");
        assert_eq!(checkpoint.ownership, TaskOwnership::Process);
        assert!(checkpoint.run_immediately);
        assert!(
            checkpoint.interval_s > 0.0 && checkpoint.interval_s <= 3600.0,
            "checkpoint cadence must stay bounded: {}",
            checkpoint.interval_s
        );
    }
}

#[cfg(all(test, feature = "qualification-dedicated-checkpointer"))]
mod dedicated_checkpointer_task_tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test(flavor = "current_thread")]
    async fn checkpoint_event_wakes_existing_process_task_and_shutdown_cancels_wait() {
        let (called_tx, mut called_rx) = mpsc::unbounded_channel();
        let callback = task_callback(move |_| {
            let called_tx = called_tx.clone();
            async move {
                called_tx
                    .send(())
                    .expect("test observes checkpoint callback");
                Ok(())
            }
        });
        let event = Arc::new(Notify::new());
        let spec = spec(
            "checkpoint",
            3_600.0,
            None,
            true,
            TaskOwnership::Process,
            "qualification checkpoint event fixture",
            &[],
            &[],
            &[],
        );
        let state = TaskState::new(spec, callback, Some(Arc::clone(&event)));
        let supervisor = RuntimeTaskSupervisor::new();
        let task_state = Arc::clone(&state);
        let task_supervisor = Arc::clone(&supervisor.inner);
        let task = tokio::spawn(async move { run_task(task_state, task_supervisor).await });

        tokio::time::timeout(Duration::from_secs(2), called_rx.recv())
            .await
            .expect("immediate task callback runs")
            .expect("callback event arrives");
        event.notify_one();
        tokio::time::timeout(Duration::from_secs(2), called_rx.recv())
            .await
            .expect("commit notification interrupts the fallback interval")
            .expect("event-driven callback runs");

        cancel_task(&state);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("task cancellation joins promptly")
            .expect("task does not panic");
        assert_eq!(state.tick_count.load(Ordering::Relaxed), 2);
        let checkpoint_tasks = runtime_task_inventory()
            .into_iter()
            .filter(|candidate| candidate.name == "checkpoint")
            .count();
        assert_eq!(checkpoint_tasks, 1, "maintenance adds no scheduler task");
    }
}

#[cfg(test)]
mod leader_fence_tests {
    use super::*;
    use tokio::sync::{Semaphore, mpsc};

    async fn fenced_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary leader-fence directory");
        let database = Database::open(crate::db::DatabaseConfig {
            path: directory
                .path()
                .join("task-supervisor-fence.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..crate::db::DatabaseConfig::default()
        })
        .await
        .expect("leader-fence database opens");
        database
            .sql_call(|connection| {
                connection.execute_batch(
                    "CREATE TABLE fence_effects (id INTEGER PRIMARY KEY);
                     CREATE TABLE coordination_leases (
                         lease_kind TEXT NOT NULL,
                         lease_key TEXT NOT NULL,
                         holder_id TEXT NOT NULL,
                         fencing_epoch INTEGER NOT NULL,
                         expires_at REAL NOT NULL,
                         updated_at REAL NOT NULL,
                         PRIMARY KEY (lease_kind, lease_key)
                     );
                     INSERT INTO coordination_leases
                     VALUES ('leader', 'catalog_refresh', 'node-a', 7,
                             CAST(unixepoch('now', 'subsec') AS REAL) + 60.0,
                             CAST(unixepoch('now', 'subsec') AS REAL));",
                )
            })
            .await
            .expect("leader-fence fixture is initialized");
        (directory, database)
    }

    async fn replace_leader(database: &Database) {
        database
            .sql_call(|connection| {
                connection.execute_batch(
                    "UPDATE coordination_leases
                     SET holder_id = 'node-b', fencing_epoch = 8,
                         expires_at = CAST(unixepoch('now', 'subsec') AS REAL) + 60.0,
                         updated_at = CAST(unixepoch('now', 'subsec') AS REAL)
                     WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh';",
                )
            })
            .await
            .expect("replacement leader epoch is committed");
    }

    async fn effect_count(database: &Database) -> i64 {
        database
            .sql_call(|connection| {
                connection.query_row("SELECT COUNT(*) FROM fence_effects", (), |row| {
                    row.get::<_, i64>(0)
                })
            })
            .await
            .expect("fence effect count is readable")
    }

    fn callback_state(callback: TaskCallback) -> Arc<TaskState> {
        TaskState::new(
            spec(
                "catalog_refresh",
                1.0,
                None,
                false,
                TaskOwnership::Process,
                "leader fence callback test",
                &[],
                &[],
                &[],
            ),
            callback,
            None,
        )
    }

    #[tokio::test(flavor = "current_thread")]
    async fn callback_receives_epoch_and_stale_effect_is_refused_atomically() {
        let (_directory, database) = fenced_database().await;
        let gate = Arc::new(Semaphore::new(0));
        let (observed_tx, mut observed_rx) = mpsc::unbounded_channel();
        let callback = task_callback({
            let database = database.clone();
            let gate = Arc::clone(&gate);
            move |context| {
                let database = database.clone();
                let gate = Arc::clone(&gate);
                let observed_tx = observed_tx.clone();
                async move {
                    observed_tx
                        .send((
                            context.leader_epoch(),
                            context.leader_task_kind().map(str::to_owned),
                        ))
                        .expect("test observes callback context");
                    let permit = gate
                        .acquire()
                        .await
                        .map_err(|_| TaskCallbackError::Failed)?;
                    permit.forget();
                    database
                        .sql_call(|connection| {
                            connection.execute("INSERT INTO fence_effects (id) VALUES (1)", ())
                        })
                        .await
                        .map(|_| ())
                        .map_err(|_| TaskCallbackError::Failed)
                }
            }
        });
        let state = callback_state(callback);
        let fence = crate::db::domains::coordination::LeaderFence::new(
            "node-a".to_owned(),
            "catalog_refresh".to_owned(),
            7,
        );
        let callback_task = tokio::spawn(async move {
            run_callback(&state, TaskTickContext::process(Some(fence)), None).await
        });

        let observed = tokio::time::timeout(Duration::from_secs(2), observed_rx.recv())
            .await
            .expect("callback reaches the observable provider-I/O barrier")
            .expect("callback context event arrives");
        assert_eq!(observed.0, Some(7), "callback receives the acquired epoch");
        assert_eq!(
            observed.1.as_deref(),
            Some("catalog_refresh"),
            "callback receives the leader task kind"
        );

        // This commits while the callback is suspended, so no callback-owned
        // SQL transaction or row lock spans its external-I/O boundary.
        replace_leader(&database).await;
        gate.add_permits(1);
        let outcome = tokio::time::timeout(Duration::from_secs(2), callback_task)
            .await
            .expect("stale callback completes after its response is released")
            .expect("callback task does not panic");
        assert_eq!(
            outcome,
            TaskOutcome::Error,
            "the fenced write reports lease loss"
        );
        assert_eq!(
            effect_count(&database).await,
            0,
            "stale durable effect is absent"
        );

        let node_local = callback_state(task_callback({
            let database = database.clone();
            move |context| {
                let database = database.clone();
                async move {
                    assert!(context.is_process());
                    assert_eq!(context.leader_epoch(), None);
                    database
                        .sql_call(|connection| {
                            connection.execute("INSERT INTO fence_effects (id) VALUES (2)", ())
                        })
                        .await
                        .map(|_| ())
                        .map_err(|_| TaskCallbackError::Failed)
                }
            }
        }));
        let node_local_outcome =
            run_callback(&node_local, TaskTickContext::process(None), None).await;
        assert_eq!(node_local_outcome, TaskOutcome::Success);
        assert_eq!(
            effect_count(&database).await,
            1,
            "node-local effect needs no fence"
        );
        database
            .close()
            .await
            .expect("leader-fence database closes");
    }

    #[test]
    fn leader_renewal_has_one_cadence_authority_and_aborts_on_every_exit() {
        let source = include_str!("task_supervisor.rs");
        assert!(
            !source.contains(concat!("TASK_LEADER", "_RENEW_INTERVAL_S")),
            "task supervisor must not keep a second leader-renewal cadence constant"
        );
        assert!(
            source.contains("crate::coordination::LEADER_LEASE_TTL_SECONDS"),
            "production acquisition must pass the coordination TTL authority"
        );
        let renewal_start = source
            .find("let renewal = leader.as_ref().map(|lease| {")
            .expect("leader renewal task construction exists");
        let completion_start = source
            .find("let completion = async {")
            .expect("callback completion selection exists");
        let cancel_task_start = source
            .find("\nfn cancel_task(")
            .expect("task cancellation helper exists");
        assert!(renewal_start < completion_start && completion_start < cancel_task_start);
        let renewal_section = &source[renewal_start..completion_start];
        assert!(
            renewal_section.contains("lease.renewal_interval()"),
            "renewal task consumes the derived lease cadence"
        );
        assert!(
            renewal_section.contains("lease.renew(ttl_seconds)"),
            "renewal uses the lease's own code-owned TTL"
        );
        assert!(
            renewal_section.contains("tokio::time::sleep_until(next)"),
            "the first renewal runs on the derived cadence without a skipped interval"
        );
        assert!(
            !renewal_section.contains("tokio::time::interval"),
            "the renewal loop does not use an interval with its own first-tick semantics"
        );
        let completion_section = &source[completion_start..cancel_task_start];
        assert!(
            completion_section.contains("renewal.abort();"),
            "every callback return path aborts renewal"
        );
        assert!(
            completion_section.contains("let _ = renewal.await;"),
            "every callback return path awaits renewal cancellation"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn post_callback_verification_cannot_undo_an_unfenced_effect() {
        let (_directory, database) = fenced_database().await;
        let gate = Arc::new(Semaphore::new(0));
        let (observed_tx, mut observed_rx) = mpsc::unbounded_channel();
        let callback = task_callback({
            let database = database.clone();
            let gate = Arc::clone(&gate);
            move |context| {
                let database = database.clone();
                let gate = Arc::clone(&gate);
                let observed_tx = observed_tx.clone();
                async move {
                    observed_tx
                        .send(context.leader_epoch())
                        .expect("test observes callback epoch");
                    let permit = gate
                        .acquire()
                        .await
                        .map_err(|_| TaskCallbackError::Failed)?;
                    permit.forget();
                    // Deliberately model an effect path that ignores the
                    // callback fence. run_callback's post-check cannot undo it.
                    database
                        .sql_call(|connection| {
                            connection.execute("INSERT INTO fence_effects (id) VALUES (3)", ())
                        })
                        .await
                        .map(|_| ())
                        .map_err(|_| TaskCallbackError::Failed)
                }
            }
        });
        let fence = crate::db::domains::coordination::LeaderFence::new(
            "node-a".to_owned(),
            "catalog_refresh".to_owned(),
            7,
        );
        // Invoke the callback without the supervisor's with_leader_fence scope
        // to demonstrate the failure mode of relying on post-callback checks.
        let callback_task = tokio::spawn(callback(TaskTickContext::process(Some(fence))));
        let observed = tokio::time::timeout(Duration::from_secs(2), observed_rx.recv())
            .await
            .expect("unfenced callback reaches the observable barrier")
            .expect("callback epoch event arrives");
        assert_eq!(observed, Some(7));
        replace_leader(&database).await;
        gate.add_permits(1);
        tokio::time::timeout(Duration::from_secs(2), callback_task)
            .await
            .expect("unfenced effect callback completes")
            .expect("unfenced callback does not panic")
            .expect("unfenced callback effect commits");

        let old_lease_current = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM coordination_leases
                     WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh'
                       AND holder_id = 'node-a' AND fencing_epoch = 7
                       AND expires_at > CAST(unixepoch('now', 'subsec') AS REAL)",
                    (),
                    |row| row.get::<_, i64>(0),
                )
            })
            .await
            .expect("post-callback lease state is readable");
        assert_eq!(
            old_lease_current, 0,
            "post-callback check observes lease loss"
        );
        assert_eq!(
            effect_count(&database).await,
            1,
            "a post-callback check cannot roll back an effect already committed"
        );
        database
            .close()
            .await
            .expect("leader-fence database closes");
    }
}

#[cfg(all(test, feature = "postgres"))]
mod postgres_maintenance_tests {
    use super::*;
    use std::{
        env,
        process::Command,
        sync::atomic::{AtomicUsize, Ordering},
    };

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(1);

    fn tls_connector() -> tokio_postgres_rustls::MakeRustlsConnect {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS protocol versions are supported")
            .with_root_certificates(roots)
            .with_no_client_auth();
        tokio_postgres_rustls::MakeRustlsConnect::new(tls)
    }

    fn url_for_schema(base_url: &str, schema: &str) -> String {
        let (base, query) = base_url.split_once('?').unwrap_or((base_url, ""));
        let mut parameters = query
            .split('&')
            .filter(|parameter| {
                !parameter.is_empty() && !parameter.to_ascii_lowercase().starts_with("options=")
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        parameters.push(format!("options=-c%20search_path%3D{schema}"));
        format!("{base}?{}", parameters.join("&"))
    }

    #[test]
    #[ignore = "requires EGGPOOL_MAINTENANCE_TEST_URL_ENV from the EGGPOOL_TEST_POSTGRES_URL parent"]
    fn postgres_maintenance_child_checks() {
        let url_env = env::var("EGGPOOL_MAINTENANCE_TEST_URL_ENV")
            .expect("postgres_maintenance_child_checks requires EGGPOOL_MAINTENANCE_TEST_URL_ENV");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("PostgreSQL test runtime builds");
        runtime.block_on(async move {
            let database = crate::db::Database::open(crate::db::DatabaseConfig {
                backend: crate::config::DatabaseBackend::Postgres,
                url_env: Some(url_env),
                pool_max_connections: 2,
                ..Default::default()
            })
            .await
            .expect("disposable PostgreSQL schema opens");

            let capability = database
                .capabilities()
                .require(crate::db::PersistenceCapability::SqliteMaintenance)
                .expect_err("PostgreSQL lacks SQLite maintenance capability");
            assert!(matches!(
                capability,
                crate::db::PersistenceError::UnsupportedCapability {
                    capability: crate::db::PersistenceCapability::SqliteMaintenance
                }
            ));
            assert!(matches!(
                database.vacuum().await,
                Err(crate::db::DatabaseError::UnsupportedCapability {
                    capability: "sqlite maintenance"
                })
            ));

            let directory = tempfile::tempdir().expect("temporary maintenance fixture");
            let backup_target = directory.path().join("must-not-be-created.sqlite3");
            assert!(matches!(
                database.backup_to(backup_target.clone()).await,
                Err(crate::db::DatabaseError::UnsupportedCapability {
                    capability: "sqlite maintenance"
                })
            ));
            assert!(!backup_target.exists());
            let checkpoint = database
                .checkpoint_maintenance(
                    crate::db::CheckpointMaintenancePolicy::effective(),
                    &AtomicU64::new(0),
                )
                .await;
            assert!(matches!(
                checkpoint,
                Err(crate::db::DatabaseError::UnsupportedCapability {
                    capability: "sqlite maintenance"
                })
            ));

            let mut config = crate::Config::default();
            config.database.backend = crate::config::DatabaseBackend::Postgres;
            config.database.url_env = Some("unused-in-spec-only-test".to_owned());
            let specs = runtime_task_specs_for_config(&config, false);
            for name in ["checkpoint", "automatic_backup"] {
                let task = specs
                    .iter()
                    .find(|task| task.name == name)
                    .expect("maintenance task remains in inventory");
                assert!(!task.enabled, "{name} must be disabled for PostgreSQL");
            }

            let checkpoint_callbacks = TaskCallbackRegistry::with_checkpoint(database.clone());
            assert!(
                !checkpoint_callbacks
                    .available_kinds()
                    .iter()
                    .any(|kind| kind == "checkpoint")
            );
            let config_path = directory.path().join("missing-config.toml");
            let mut backup_callbacks = TaskCallbackRegistry::new();
            backup_callbacks.register_automatic_backup(database.clone(), config_path.clone());
            assert!(
                !backup_callbacks
                    .available_kinds()
                    .iter()
                    .any(|kind| kind == "automatic_backup")
            );

            let output_dir = directory.path().join("backup-output");
            let service = crate::operations::backup::BackupService::from_config(
                &config_path,
                &crate::Config::default(),
            )
            .with_output_dir(output_dir.clone());
            assert!(matches!(
                service.create(&database).await,
                Err(crate::operations::backup::BackupError::SqliteOnlyBackend)
            ));
            assert!(!output_dir.exists());
            database.close().await.expect("PostgreSQL fixture closes");
        });
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
    async fn postgres_maintenance_fixture_uses_a_disposable_schema_and_unique_url_env() {
        let base_url = env::var("EGGPOOL_TEST_POSTGRES_URL").expect(
            "postgres_maintenance_fixture_uses_a_disposable_schema_and_unique_url_env requires EGGPOOL_TEST_POSTGRES_URL",
        );
        assert!(
            !base_url.trim().is_empty(),
            "EGGPOOL_TEST_POSTGRES_URL must not be empty"
        );

        let fixture_id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let unique = format!("{}_{}", std::process::id(), fixture_id);
        let schema = format!("eggpool_m006_test_{unique}");
        let url_env = format!("EGGPOOL_TEST_POSTGRES_URL_M006_{unique}");
        let admin_config = base_url
            .parse::<tokio_postgres::Config>()
            .expect("test PostgreSQL URL parses");
        let (admin, connection) = admin_config
            .connect(tls_connector())
            .await
            .expect("test PostgreSQL URL connects");
        let connection_task = tokio::spawn(async move {
            let _ = connection.await;
        });
        admin
            .batch_execute(&format!("CREATE SCHEMA \"{schema}\""))
            .await
            .expect("disposable PostgreSQL schema is created");

        let child_result = Command::new(std::env::current_exe().expect("test executable path"))
            .arg("task_supervisor::postgres_maintenance_tests::postgres_maintenance_child_checks")
            .arg("--ignored")
            .arg("--exact")
            .arg("--nocapture")
            .env("EGGPOOL_MAINTENANCE_TEST_URL_ENV", &url_env)
            .env(&url_env, url_for_schema(&base_url, &schema))
            .output();
        let cleanup_result = admin
            .batch_execute(&format!("DROP SCHEMA \"{schema}\" CASCADE"))
            .await;
        drop(admin);
        connection_task.abort();
        cleanup_result.expect("disposable PostgreSQL schema is dropped");

        let output = child_result.expect("PostgreSQL maintenance child process runs");
        assert!(
            output.status.success(),
            "child test failed; stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("postgres_maintenance_child_checks"),
            "{stdout}"
        );
    }
}

#[cfg(all(test, feature = "postgres"))]
mod postgres_leader_renewal_tests {
    use super::*;
    use crate::coordination::SharedCoordination;
    use crate::db::sql;
    use crate::db::{DatabaseConfig, MigrationRunner};
    use std::{env, process::Command, sync::atomic::AtomicUsize};
    use tokio::sync::mpsc;

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(1);

    const ACTIVE_CALLBACK_TTL_SECONDS: f64 = 1.2;
    const CLEANUP_CALLBACK_TTL_SECONDS: f64 = 0.9;

    struct CallbackDropFlag(Arc<AtomicBool>);

    impl Drop for CallbackDropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum CleanupCallbackMode {
        Normal,
        Error,
        Panic,
        Timeout,
        Cancel,
    }

    fn tls_connector() -> tokio_postgres_rustls::MakeRustlsConnect {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS protocol versions are supported")
            .with_root_certificates(roots)
            .with_no_client_auth();
        tokio_postgres_rustls::MakeRustlsConnect::new(tls)
    }

    fn url_for_schema(base_url: &str, schema: &str) -> String {
        let (base, query) = base_url.split_once('?').unwrap_or((base_url, ""));
        let mut parameters = query
            .split('&')
            .filter(|parameter| {
                !parameter.is_empty() && !parameter.to_ascii_lowercase().starts_with("options=")
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        parameters.push(format!("options=-c%20search_path%3D{schema}%2Cpublic"));
        format!("{base}?{}", parameters.join("&"))
    }

    async fn leader_row(database: &Database, task_kind: &str) -> (String, i64, f64, f64) {
        let task_kind = task_kind.to_owned();
        database
            .sql_call(move |connection| {
                connection.query_row(
                    "SELECT holder_id, fencing_epoch, expires_at, updated_at FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = ?1",
                    sql::params![task_kind],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
            })
            .await
            .expect("leader row is readable")
    }

    async fn wait_for_renewal_updates(
        database: &Database,
        task_kind: &str,
        initial_updated_at: f64,
        required_renewals: usize,
    ) -> Vec<f64> {
        let mut updates = vec![initial_updated_at];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            let (_, _, _, updated_at) = leader_row(database, task_kind).await;
            if updated_at > *updates.last().expect("initial update timestamp") {
                updates.push(updated_at);
                if updates.len() > required_renewals {
                    return updates;
                }
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "expected {required_renewals} renewals of {task_kind}; observed {}",
                updates.len() - 1
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn assert_lease_stable_for(
        database: &Database,
        task_kind: &str,
        expected_updated_at: f64,
        window: Duration,
    ) {
        let deadline = tokio::time::Instant::now() + window;
        loop {
            let (_, _, _, updated_at) = leader_row(database, task_kind).await;
            assert_eq!(
                updated_at, expected_updated_at,
                "a renewal task outlived its callback for {task_kind}"
            );
            if tokio::time::Instant::now() >= deadline {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn run_cleanup_case(
        database: &Database,
        coordination: &Arc<SharedCoordination>,
        task_kind: &str,
        mode: CleanupCallbackMode,
    ) -> TaskOutcome {
        let lease = coordination
            .acquire_leader(task_kind, CLEANUP_CALLBACK_TTL_SECONDS)
            .await
            .expect("cleanup-case leader acquire")
            .expect("cleanup-case leader fits");
        let (started_tx, mut started_rx) = mpsc::unbounded_channel();
        let callback = task_callback(move |_| {
            let started_tx = started_tx.clone();
            async move {
                let _ = started_tx.send(());
                match mode {
                    CleanupCallbackMode::Normal => Ok(()),
                    CleanupCallbackMode::Error => Err(TaskCallbackError::Failed),
                    CleanupCallbackMode::Panic => panic!("leader renewal cleanup fixture panic"),
                    CleanupCallbackMode::Timeout | CleanupCallbackMode::Cancel => {
                        std::future::pending::<()>().await;
                        Ok(())
                    }
                }
            }
        });
        let mut task_spec = spec(
            "catalog_refresh",
            1.0,
            None,
            false,
            TaskOwnership::Process,
            "leader renewal cleanup fixture",
            &[],
            &[],
            &[],
        );
        task_spec.timeout_s = (mode == CleanupCallbackMode::Timeout).then_some(0.02);
        let state = TaskState::new(task_spec, callback, None);
        let context = TaskTickContext::process(Some(lease.fence()));
        let state_for_task = Arc::clone(&state);
        let leader = lease.clone();
        let handle =
            tokio::spawn(async move { run_callback(&state_for_task, context, Some(leader)).await });
        if mode == CleanupCallbackMode::Cancel {
            tokio::time::timeout(Duration::from_secs(5), started_rx.recv())
                .await
                .expect("cancel fixture reaches callback start")
                .expect("cancel fixture start event arrives");
            cancel_task(&state);
        }
        let outcome = tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("cleanup callback completes within bound")
            .expect("cleanup callback task joins");
        let expected = match mode {
            CleanupCallbackMode::Normal => TaskOutcome::Success,
            CleanupCallbackMode::Error => TaskOutcome::Error,
            CleanupCallbackMode::Panic => TaskOutcome::Panicked,
            CleanupCallbackMode::Timeout => TaskOutcome::TimedOut,
            CleanupCallbackMode::Cancel => TaskOutcome::Cancelled,
        };
        assert_eq!(outcome, expected, "cleanup callback outcome for {mode:?}");
        let (_, _, _, updated_at) = leader_row(database, task_kind).await;
        assert_lease_stable_for(
            database,
            task_kind,
            updated_at,
            lease.renewal_interval() + Duration::from_millis(150),
        )
        .await;
        lease.release().await.expect("cleanup-case lease release");
        outcome
    }

    #[test]
    #[ignore = "requires EGGPOOL_TASK_LEADER_TEST_URL_ENV from the EGGPOOL_TEST_POSTGRES_URL parent"]
    fn postgres_leader_renewal_child_checks() {
        let url_env = env::var("EGGPOOL_TASK_LEADER_TEST_URL_ENV").expect(
            "postgres_leader_renewal_child_checks requires EGGPOOL_TASK_LEADER_TEST_URL_ENV",
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("PostgreSQL test runtime builds");
        runtime.block_on(async move {
            let database = Database::open(DatabaseConfig {
                backend: crate::config::DatabaseBackend::Postgres,
                url_env: Some(url_env),
                pool_max_connections: 4,
                ..Default::default()
            })
            .await
            .expect("disposable PostgreSQL schema opens");
            MigrationRunner::new(&database)
                .run()
                .await
                .expect("PostgreSQL migrations apply");
            let coordination = SharedCoordination::start(database.clone())
                .await
                .expect("first shared coordination node starts");
            let second = SharedCoordination::start(database.clone())
                .await
                .expect("second shared coordination node starts");

            // An active, blocked callback is renewed across multiple derived
            // intervals while a follower still cannot acquire the live lease.
            let active_kind = "m034_active_callback";
            let lease = coordination
                .acquire_leader(active_kind, ACTIVE_CALLBACK_TTL_SECONDS)
                .await
                .expect("active-callback leader acquire")
                .expect("active-callback leader fits");
            let (started_tx, mut started_rx) = mpsc::unbounded_channel();
            let release = Arc::new(Notify::new());
            let callback_count = Arc::new(AtomicUsize::new(0));
            let callback = task_callback({
                let release = Arc::clone(&release);
                let callback_count = Arc::clone(&callback_count);
                move |_| {
                    let release = Arc::clone(&release);
                    let callback_count = Arc::clone(&callback_count);
                    let started_tx = started_tx.clone();
                    async move {
                        let invocation = callback_count
                            .fetch_add(1, Ordering::AcqRel)
                            .saturating_add(1);
                        assert_eq!(invocation, 1, "a leader callback must not run twice");
                        let _ = started_tx.send(());
                        release.notified().await;
                        Ok(())
                    }
                }
            });
            let state = TaskState::new(
                spec(
                    "catalog_refresh",
                    1.0,
                    None,
                    false,
                    TaskOwnership::Process,
                    "leader active renewal fixture",
                    &[],
                    &[],
                    &[],
                ),
                callback,
                None,
            );
            let context = TaskTickContext::process(Some(lease.fence()));
            let state_for_task = Arc::clone(&state);
            let leader = lease.clone();
            let handle =
                tokio::spawn(
                    async move { run_callback(&state_for_task, context, Some(leader)).await },
                );
            tokio::time::timeout(Duration::from_secs(5), started_rx.recv())
                .await
                .expect("active callback reaches its barrier")
                .expect("active callback start event arrives");
            let (_, initial_epoch, _, initial_updated_at) =
                leader_row(&database, active_kind).await;
            assert_eq!(initial_epoch, lease.epoch());
            let updates =
                wait_for_renewal_updates(&database, active_kind, initial_updated_at, 2).await;
            assert!(
                updates.len() >= 3,
                "active callback observes at least two renewals"
            );
            assert!(
                second
                    .acquire_leader(active_kind, ACTIVE_CALLBACK_TTL_SECONDS)
                    .await
                    .expect("follower leader acquire")
                    .is_none(),
                "a follower cannot take over a live renewed lease"
            );
            release.notify_one();
            let outcome = tokio::time::timeout(Duration::from_secs(5), handle)
                .await
                .expect("active callback completes within bound")
                .expect("active callback task joins");
            assert_eq!(outcome, TaskOutcome::Success);
            assert_eq!(callback_count.load(Ordering::Acquire), 1);
            let (_, _, _, final_updated_at) = leader_row(&database, active_kind).await;
            assert_lease_stable_for(
                &database,
                active_kind,
                final_updated_at,
                lease.renewal_interval() + Duration::from_millis(150),
            )
            .await;
            lease.release().await.expect("active-callback release");

            // Renewal failure aborts the active callback and reports
            // LeaderUnavailable.
            let abort_kind = "m034_abort_callback";
            let abort_lease = coordination
                .acquire_leader(abort_kind, ACTIVE_CALLBACK_TTL_SECONDS)
                .await
                .expect("abort-case leader acquire")
                .expect("abort-case leader fits");
            let (started_tx, mut started_rx) = mpsc::unbounded_channel();
            let dropped = Arc::new(AtomicBool::new(false));
            let callback = task_callback({
                let dropped = Arc::clone(&dropped);
                move |_| {
                    let dropped = Arc::clone(&dropped);
                    let started_tx = started_tx.clone();
                    async move {
                        let _flag = CallbackDropFlag(dropped);
                        let _ = started_tx.send(());
                        std::future::pending::<()>().await;
                        Ok(())
                    }
                }
            });
            let state = TaskState::new(
                spec(
                    "catalog_refresh",
                    1.0,
                    None,
                    false,
                    TaskOwnership::Process,
                    "leader renewal failure fixture",
                    &[],
                    &[],
                    &[],
                ),
                callback,
                None,
            );
            let context = TaskTickContext::process(Some(abort_lease.fence()));
            let state_for_task = Arc::clone(&state);
            let leader = abort_lease.clone();
            let handle =
                tokio::spawn(
                    async move { run_callback(&state_for_task, context, Some(leader)).await },
                );
            tokio::time::timeout(Duration::from_secs(5), started_rx.recv())
                .await
                .expect("abort fixture reaches callback start")
                .expect("abort fixture start event arrives");
            crate::db::domains::coordination::expire_leader_lease_fixture(&database, abort_kind)
                .await
                .expect("abort fixture expires the lease in database time");
            let outcome = tokio::time::timeout(Duration::from_secs(5), handle)
                .await
                .expect("renewal failure aborts the callback within bound")
                .expect("abort fixture task joins");
            assert_eq!(outcome, TaskOutcome::LeaderUnavailable);
            assert!(
                dropped.load(Ordering::Acquire),
                "renewal failure drops the active callback future"
            );
            abort_lease
                .release()
                .await
                .expect("aborted lease release is harmless");

            // Renewal tasks never survive normal, error, timeout, or external
            // cancellation completion paths.
            for (kind, mode) in [
                ("m034_cleanup_normal", CleanupCallbackMode::Normal),
                ("m034_cleanup_error", CleanupCallbackMode::Error),
                ("m034_cleanup_panic", CleanupCallbackMode::Panic),
                ("m034_cleanup_timeout", CleanupCallbackMode::Timeout),
                ("m034_cleanup_cancel", CleanupCallbackMode::Cancel),
            ] {
                run_cleanup_case(&database, &coordination, kind, mode).await;
            }

            database.close().await.expect("PostgreSQL fixture closes");
        });
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
    async fn postgres_leader_renewal_fixture_uses_a_disposable_schema_and_unique_url_env() {
        let base_url = env::var("EGGPOOL_TEST_POSTGRES_URL").expect(
            "postgres_leader_renewal_fixture_uses_a_disposable_schema_and_unique_url_env requires EGGPOOL_TEST_POSTGRES_URL",
        );
        assert!(
            !base_url.trim().is_empty(),
            "EGGPOOL_TEST_POSTGRES_URL must not be empty"
        );
        let fixture_id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let unique = format!("{}_{}", std::process::id(), fixture_id);
        let schema = format!("eggpool_m034_test_{unique}");
        let url_env = format!("EGGPOOL_TEST_POSTGRES_URL_M034_{unique}");
        let admin_config = base_url
            .parse::<tokio_postgres::Config>()
            .expect("test PostgreSQL URL parses");
        let (admin, connection) = admin_config
            .connect(tls_connector())
            .await
            .expect("test PostgreSQL URL connects");
        let connection_task = tokio::spawn(async move {
            let _ = connection.await;
        });
        admin
            .batch_execute(&format!("CREATE SCHEMA \"{schema}\""))
            .await
            .expect("disposable PostgreSQL schema is created");
        let child_result = Command::new(std::env::current_exe().expect("test executable path"))
            .arg("task_supervisor::postgres_leader_renewal_tests::postgres_leader_renewal_child_checks")
            .arg("--ignored")
            .arg("--exact")
            .arg("--nocapture")
            .env("EGGPOOL_TASK_LEADER_TEST_URL_ENV", &url_env)
            .env(&url_env, url_for_schema(&base_url, &schema))
            .output();
        let cleanup_result = admin
            .batch_execute(&format!("DROP SCHEMA \"{schema}\" CASCADE"))
            .await;
        drop(admin);
        connection_task.abort();
        cleanup_result.expect("disposable PostgreSQL schema is dropped");
        let output = child_result.expect("PostgreSQL leader renewal child process runs");
        assert!(
            output.status.success(),
            "child test failed; stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("postgres_leader_renewal_child_checks"),
            "{stdout}"
        );
    }
}

#[cfg(test)]
mod billing_duty_tests {
    use super::*;
    use crate::billing::delivery::BillingDeliveryClient;
    use crate::config::{BillingConfig, PaymentsConfig};
    use crate::db::{Database, DatabaseConfig, MigrationRunner};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::{mpsc, watch},
    };

    async fn duty_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary duty directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("billing-duties.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("duty database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("duty schema migrates");
        database
            .sql_call(|connection| {
                connection.execute_batch(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash)
                     VALUES ('user-1', 'Member One', 'member one', 'member', 'hash');
                     INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars)
                     VALUES ('plan-1', 'Team', 0, 0);
                     INSERT INTO billing_plan_periods
                     (period_id, account_id, plan_id, grant_microdollars, price_microdollars,
                      period_start, period_end, state)
                     VALUES ('period-due', 'user-1', 'plan-1', 0, 0,
                             '2020-01-01 00:00:00', '2021-01-01 00:00:00', 'open');
                     INSERT INTO billing_settlements
                     (settlement_id, request_id, user_id, plan_id, plan_assignment_version,
                      tariff_revision, input_tokens, output_tokens, cache_read_tokens,
                      cache_write_tokens, reasoning_tokens, input_price, output_price,
                      cache_read_price, cache_write_price, amount_microdollars, currency, free, created_at)
                     VALUES ('duty-settlement-0000000000000000', 'request-duty', 'user-1', NULL, NULL,
                             1, 10, 20, 0, 0, 0, 1000000, 1000000, 0, 0, 30, 'USD', 0,
                             '2026-01-03 00:00:00');
                     INSERT INTO billing_settlement_delivery
                     (settlement_id, state, attempts, cycle_started_at, next_attempt_at)
                     VALUES ('duty-settlement-0000000000000000', 'pending', 2,
                             CURRENT_TIMESTAMP, CURRENT_TIMESTAMP);
                     INSERT INTO billing_topup_requests
                     (topup_request_id, account_id, posting_id, amount_microdollars,
                      idempotency_key, state, attempts, cycle_started_at, next_attempt_at)
                     VALUES ('topup-duty-1', 'user-1', 1, 20000000, 'topup-duty-1',
                             'pending', 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP);",
                )
            })
            .await
            .expect("duty fixtures insert");
        (directory, database)
    }

    async fn read_http_request(stream: &mut tokio::net::TcpStream) -> bool {
        let mut head = Vec::new();
        loop {
            let mut byte = [0_u8; 1];
            if stream.read_exact(&mut byte).await.is_err() {
                return false;
            }
            head.push(byte[0]);
            if head.len() > 16 * 1024 {
                return false;
            }
            if head.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let header = String::from_utf8_lossy(&head);
        let content_length = header
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        let mut body = vec![0_u8; content_length];
        content_length == 0 || stream.read_exact(&mut body).await.is_ok()
    }

    async fn fast_topup_receiver() -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("top-up receiver binds");
        let address = listener.local_addr().expect("top-up receiver address");
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    if !read_http_request(&mut stream).await {
                        return;
                    }
                    let response = "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                });
            }
        });
        (address, task)
    }

    async fn blocked_settlement_receiver(
        started: mpsc::UnboundedSender<()>,
    ) -> (
        std::net::SocketAddr,
        watch::Sender<bool>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("blocked settlement receiver binds");
        let address = listener.local_addr().expect("receiver address");
        let (release, _) = watch::channel(false);
        let release_loop = release.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let started = started.clone();
                let mut release_rx = release_loop.subscribe();
                tokio::spawn(async move {
                    if !read_http_request(&mut stream).await {
                        return;
                    }
                    let _ = started.send(());
                    while !*release_rx.borrow() {
                        if release_rx.changed().await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        (address, release, task)
    }

    #[test]
    fn billing_duty_shares_are_named_and_bounded_by_the_tick_budget() {
        let duties = [
            BillingDuty::PeriodExpiry,
            BillingDuty::SettlementDelivery,
            BillingDuty::TopupDelivery,
            BillingDuty::DiagnosticSummary,
        ];
        let total = duties
            .iter()
            .map(|duty| duty.share().as_secs())
            .sum::<u64>();
        assert!(duties.iter().all(|duty| !duty.share().is_zero()));
        assert!(total <= BILLING_CALLBACK_DUTY_BUDGET.as_secs());
        assert_eq!(
            BillingDutyBudgets::PRODUCTION.period_expiry,
            BillingDuty::PeriodExpiry.share()
        );
        assert_eq!(
            BillingDutyBudgets::PRODUCTION.settlement_delivery,
            BillingDuty::SettlementDelivery.share()
        );
        assert_eq!(
            BillingDutyBudgets::PRODUCTION.topup_delivery,
            BillingDuty::TopupDelivery.share()
        );
        assert_eq!(
            BillingDutyBudgets::PRODUCTION.diagnostic_summary,
            BillingDuty::DiagnosticSummary.share()
        );
        let source = include_str!("task_supervisor.rs");
        assert!(source.contains("run_billing_delivery_duties("));
        assert!(source.contains("BillingDutyBudgets::PRODUCTION"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn blocked_settlement_duty_does_not_starve_expiry_or_topup() {
        let (_directory, database) = duty_database().await;
        let (started_tx, mut started_rx) = mpsc::unbounded_channel();
        let (settlement_address, release, settlement_receiver) =
            blocked_settlement_receiver(started_tx).await;
        let (topup_address, topup_receiver) = fast_topup_receiver().await;
        let billing_config = BillingConfig {
            endpoint: format!("http://{settlement_address}/settlements"),
            token: Some("billing-duty-token".into()),
            ..BillingConfig::default()
        };
        let billing = BillingDeliveryClient::new(&billing_config).expect("billing client");
        let payments = PaymentsConfig {
            topup_url: format!("http://{topup_address}/topup"),
            signing_key: Some("duty-signing-key".into()),
            ..PaymentsConfig::default()
        };
        let budgets = BillingDutyBudgets {
            period_expiry: Duration::from_millis(500),
            settlement_delivery: Duration::from_millis(250),
            topup_delivery: Duration::from_secs(1),
            diagnostic_summary: Duration::from_millis(250),
        };
        let duty_database = database.clone();
        let duty = tokio::spawn(async move {
            run_billing_delivery_duties(
                &duty_database,
                true,
                true,
                Some(&billing),
                Some(&payments),
                budgets,
                None,
            )
            .await
        });
        tokio::time::timeout(Duration::from_secs(2), started_rx.recv())
            .await
            .expect("settlement request reaches the blocked receiver")
            .expect("started channel open");
        let failed = tokio::time::timeout(Duration::from_secs(3), duty)
            .await
            .expect("bounded duty tick completes")
            .expect("duty task does not panic");
        assert!(!failed, "a bounded deadline stop is not a duty failure");
        let period_state: String = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT state FROM billing_plan_periods WHERE period_id = 'period-due'",
                    (),
                    |row| row.get::<_, String>(0),
                )
            })
            .await
            .expect("plan period state reads");
        assert_eq!(period_state, "expired", "expiry duty received its turn");
        let topup_state: String = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT state FROM billing_topup_requests
                     WHERE topup_request_id = 'topup-duty-1'",
                    (),
                    |row| row.get::<_, String>(0),
                )
            })
            .await
            .expect("topup state reads");
        assert_eq!(topup_state, "delivered", "top-up duty received its turn");
        let settlement_state: String = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT state FROM billing_settlement_delivery
                     WHERE settlement_id = 'duty-settlement-0000000000000000'",
                    (),
                    |row| row.get::<_, String>(0),
                )
            })
            .await
            .expect("settlement state reads");
        assert_eq!(
            settlement_state, "pending",
            "the blocked settlement row stays pending for idempotent retry"
        );
        let _ = release.send(true);
        settlement_receiver.abort();
        topup_receiver.abort();
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn duty_failure_is_truthful_and_does_not_skip_later_enabled_duty() {
        let (_directory, database) = duty_database().await;
        let (topup_address, topup_receiver) = fast_topup_receiver().await;
        let payments = PaymentsConfig {
            topup_url: format!("http://{topup_address}/topup"),
            signing_key: Some("duty-signing-key".into()),
            ..PaymentsConfig::default()
        };
        let budgets = BillingDutyBudgets {
            period_expiry: Duration::from_millis(250),
            settlement_delivery: Duration::from_millis(250),
            topup_delivery: Duration::from_secs(1),
            diagnostic_summary: Duration::from_millis(250),
        };
        let failed = tokio::time::timeout(
            Duration::from_secs(2),
            run_billing_delivery_duties(
                &database,
                false,
                true,
                None,
                Some(&payments),
                budgets,
                None,
            ),
        )
        .await
        .expect("duty tick completes");
        assert!(
            failed,
            "a missing settlement client fails the duty truthfully"
        );
        let topup_state: String = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT state FROM billing_topup_requests
                     WHERE topup_request_id = 'topup-duty-1'",
                    (),
                    |row| row.get::<_, String>(0),
                )
            })
            .await
            .expect("topup state reads");
        assert_eq!(
            topup_state, "delivered",
            "the later top-up duty still receives its turn"
        );
        topup_receiver.abort();
        let _ = database.close().await;
    }

    #[test]
    fn topup_delivery_is_scheduled_and_enabled_without_allowance_accounting() {
        let mut config = crate::Config::default();
        config.billing.allowance_accounting = false;
        config.payments.topup_url = "https://payments.example.test/topup".to_owned();
        config.payments.signing_key = Some("duty-signing-key".into());
        assert!(config.payments.topup_configured());
        let plan = BillingDutyPlan::from_config_near(&config, None);
        assert!(plan.enabled(), "a configured top-up duty enables the loop");
        assert!(plan.deliver_topups);
        assert!(!plan.expire_periods);
        let specs = runtime_task_specs_for_config(&config, false);
        let task = specs
            .iter()
            .find(|task| task.name == "billing_delivery")
            .expect("billing delivery remains in the inventory");
        assert!(
            task.enabled,
            "the scheduled loop delivers top-ups with accounting off"
        );
    }

    #[test]
    fn billing_duty_plan_reads_the_billing_token_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let env_name = format!("EGGPOOL_CYCLE17_DUTY_BILLING_{}", std::process::id());
        std::fs::write(
            root.join(".env"),
            format!("{env_name}=duty-billing-token\n"),
        )
        .expect("env file writes");
        let mut config = crate::Config::default();
        config.deployment.profile = crate::deployment::DeploymentProfile::PublicPaid
            .as_str()
            .to_owned();
        config.billing.endpoint = "https://billing.example.test/settlements".to_owned();
        config.billing.token_env = env_name;
        assert!(
            BillingDutyPlan::from_config_near(&config, Some(&config_path)).deliver_settlements,
            "the env-file token enables settlement delivery"
        );
        assert!(
            !BillingDutyPlan::from_config_near(&config, None).deliver_settlements,
            "without the path the unique token stays unresolved"
        );
        let specs = runtime_task_specs_for_config_near(&config, false, Some(&config_path));
        let task = specs
            .iter()
            .find(|task| task.name == "billing_delivery")
            .expect("billing delivery remains in the inventory");
        assert!(task.enabled);
    }
}
