use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use tokio::sync::Mutex as AsyncMutex;

use crate::{
    Config,
    coordinator::{
        WireResolver, WireResolverConfig, WireResolverConfigError, WireResolverPolicyStage,
    },
    db::Database,
    model_router::ModelRouterAffinity,
};

use super::{
    ActiveGenerationDiagnostics, FinalizationSupervisorDiagnostics, GenerationBuildError,
    PublicationDiagnostics, ReloadDiagnosticRecord, ReloadDiagnostics, RetentionStatusStore,
    RuntimeDiagnosticsSnapshot, RuntimeManager, RuntimeTaskCapability, RuntimeTaskSupervisor,
    ShutdownDiagnostics, StartupRecoveryError, StartupRecoveryReport, TaskSpecError,
    TaskTransition,
};
use super::{
    RuntimeDiagnosticState, bounded_strings, bounded_text, digest_prefix, format_reload_category,
    retiring_diagnostic, task_diagnostic,
};

/// Process-owned state that is intentionally independent of one configuration
/// generation.  The database is cloned as a shared handle, while the affinity
/// and wire resolver are the one process-lifetime instances used by every
/// candidate built from this context.
pub struct ProcessRuntime {
    database: Database,
    model_router_affinity: Arc<ModelRouterAffinity>,
    capacity_registry: crate::routing::CapacityRegistry,
    wire_profile_resolver: WireResolver,
    config_path: Option<PathBuf>,
    task_supervisor: RuntimeTaskSupervisor,
    metrics_coalescer: Arc<crate::operations::metrics::MetricsWriteCoalescer>,
    security_event_sink: crate::security_events::SecurityEventSink,
    security_event_writer: Arc<AsyncMutex<crate::security_events::SecurityEventWriter>>,
    update_checker: Arc<crate::operations::update::UpdateCheckerState>,
    reload_lock: Arc<AsyncMutex<()>>,
    next_reload_owner: Arc<AtomicU64>,
    startup_recovery_report: Arc<Mutex<Option<StartupRecoveryReport>>>,
    retention_status: Arc<RetentionStatusStore>,
    diagnostics: Arc<Mutex<RuntimeDiagnosticState>>,
    coordination: Arc<Mutex<Option<Arc<crate::coordination::SharedCoordination>>>>,
}

impl Clone for ProcessRuntime {
    fn clone(&self) -> Self {
        Self {
            database: self.database.clone(),
            model_router_affinity: Arc::clone(&self.model_router_affinity),
            capacity_registry: self.capacity_registry.clone(),
            wire_profile_resolver: self.wire_profile_resolver.clone(),
            config_path: self.config_path.clone(),
            task_supervisor: self.task_supervisor.clone(),
            metrics_coalescer: Arc::clone(&self.metrics_coalescer),
            security_event_sink: self.security_event_sink.clone(),
            security_event_writer: Arc::clone(&self.security_event_writer),
            update_checker: Arc::clone(&self.update_checker),
            reload_lock: Arc::clone(&self.reload_lock),
            next_reload_owner: Arc::clone(&self.next_reload_owner),
            startup_recovery_report: Arc::clone(&self.startup_recovery_report),
            retention_status: Arc::clone(&self.retention_status),
            diagnostics: Arc::clone(&self.diagnostics),
            coordination: Arc::clone(&self.coordination),
        }
    }
}

impl std::fmt::Debug for ProcessRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProcessRuntime")
            .field("has_database", &true)
            .field(
                "affinity_entries",
                &self.model_router_affinity.stats().entry_count,
            )
            .field("wire_state", &self.wire_profile_resolver.snapshot())
            .field(
                "config_path",
                &self
                    .config_path
                    .as_ref()
                    .map(|path| path.display().to_string()),
            )
            .finish()
    }
}

impl ProcessRuntime {
    pub fn new(database: Database) -> Result<Self, GenerationBuildError> {
        let checkpoint_database = database.clone();
        let metrics_coalescer = Arc::new(crate::operations::metrics::MetricsWriteCoalescer::new(
            &crate::config::MetricsConfig::default(),
            database.clone(),
        ));
        let update_checker = Arc::new(crate::operations::update::UpdateCheckerState::new(
            crate::operations::update::UpdateService::new()?,
        ));
        let (security_event_sink, security_event_writer) =
            crate::security_events::pipeline(database.clone());
        let retention_status = Arc::new(RetentionStatusStore::default());
        let mut callbacks =
            crate::task_supervisor::TaskCallbackRegistry::with_generation_maintenance(
                checkpoint_database,
                Arc::clone(&retention_status),
            );
        callbacks.register_security_events(Arc::clone(&security_event_writer));
        callbacks.register_update_checker(Arc::clone(&update_checker));
        Ok(Self {
            database,
            model_router_affinity: Arc::new(ModelRouterAffinity::new()),
            capacity_registry: crate::routing::CapacityRegistry::new(),
            wire_profile_resolver: WireResolver::new(WireResolverConfig::default()),
            config_path: None,
            task_supervisor: RuntimeTaskSupervisor::with_callbacks(callbacks),
            metrics_coalescer,
            security_event_sink,
            security_event_writer,
            update_checker,
            reload_lock: Arc::new(AsyncMutex::new(())),
            next_reload_owner: Arc::new(AtomicU64::new(1)),
            startup_recovery_report: Arc::new(Mutex::new(None)),
            retention_status,
            diagnostics: Arc::new(Mutex::new(RuntimeDiagnosticState::default())),
            coordination: Arc::new(Mutex::new(None)),
        })
    }

    /// Production startup authority: the process-owned resolver is created
    /// with the validated wire-negotiation policy before the first generation
    /// can serve a request.
    pub fn new_with_config(
        database: Database,
        config: &Config,
    ) -> Result<Self, GenerationBuildError> {
        let wire_policy = WireResolverConfig::from_config(&config.routing.wire_negotiation)?;
        let mut runtime = Self::new(database)?;
        runtime.wire_profile_resolver = WireResolver::new(wire_policy);
        runtime.metrics_coalescer =
            Arc::new(crate::operations::metrics::MetricsWriteCoalescer::new(
                &config.metrics,
                runtime.database.clone(),
            ));
        runtime
            .task_supervisor
            .register_metrics_flush(Arc::clone(&runtime.metrics_coalescer));
        Ok(runtime)
    }

    pub fn with_config_path(
        database: Database,
        config_path: impl Into<PathBuf>,
    ) -> Result<Self, GenerationBuildError> {
        let mut runtime = Self::new(database)?;
        runtime.config_path = Some(config_path.into());
        Ok(runtime)
    }

    /// Build a process runtime that resolves config-adjacent secrets without
    /// installing the long-lived automatic-backup callback. Short-lived
    /// operator commands use this so a generation can read the adjacent
    /// `.env` file without registering a task-supervisor callback.
    pub fn with_config_path_and_config_without_backup(
        database: Database,
        config_path: impl Into<PathBuf>,
        config: &Config,
    ) -> Result<Self, GenerationBuildError> {
        let mut runtime = Self::new_with_config(database, config)?;
        runtime.config_path = Some(config_path.into());
        Ok(runtime)
    }

    pub fn with_config_path_and_config(
        database: Database,
        config_path: impl Into<PathBuf>,
        config: &Config,
    ) -> Result<Self, GenerationBuildError> {
        let mut runtime = Self::new_with_config(database, config)?;
        let config_path = config_path.into();
        runtime.config_path = Some(config_path.clone());
        runtime
            .task_supervisor
            .register_automatic_backup(runtime.database.clone(), config_path);
        Ok(runtime)
    }

    pub fn database(&self) -> Database {
        self.database.clone()
    }

    /// The shared coordination handle selected for this process, or `None` in
    /// single mode (and before multi-mode startup installs it).
    pub(crate) fn coordination(&self) -> Option<Arc<crate::coordination::SharedCoordination>> {
        self.coordination
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// Install shared coordination in multi mode. Single mode retains the
    /// process-local limiters and performs no coordination startup.
    pub(crate) async fn start_coordination(
        &self,
        config: &Config,
    ) -> Result<(), crate::coordination::CoordinationError> {
        if config.resolved_cluster_mode() != crate::config::ClusterMode::Multi {
            tracing::info!(
                cluster_mode = "single",
                backend = ?self.database.backend(),
                coordination = false,
                "cluster coordination mode selected"
            );
            return Ok(());
        }
        let coordination =
            crate::coordination::SharedCoordination::start(self.database.clone()).await?;
        let schema_version = crate::db::MigrationRunner::postgres_migrations()
            .last()
            .map_or(0, |migration| migration.version);
        tracing::info!(
            cluster_mode = "multi",
            node_id = coordination.node_id(),
            backend = "postgres",
            schema_version,
            coordination = true,
            "shared cluster coordination started"
        );
        *self
            .coordination
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Arc::clone(&coordination));
        self.task_supervisor.set_coordination(Some(coordination));
        Ok(())
    }

    pub fn model_router_affinity(&self) -> Arc<ModelRouterAffinity> {
        Arc::clone(&self.model_router_affinity)
    }

    pub fn wire_profile_resolver(&self) -> WireResolver {
        self.wire_profile_resolver.clone()
    }

    pub fn stage_wire_resolver_policy(
        &self,
        config: &Config,
    ) -> Result<WireResolverPolicyStage, WireResolverConfigError> {
        Ok(self
            .wire_profile_resolver
            .stage_config(WireResolverConfig::from_config(
                &config.routing.wire_negotiation,
            )?))
    }

    pub fn config_path(&self) -> Option<&Path> {
        self.config_path.as_deref()
    }

    /// The process-lifetime capacity registry. Every generation shares this
    /// handle so a reload never duplicates counters or strands waiters.
    pub fn capacity_registry(&self) -> crate::routing::CapacityRegistry {
        self.capacity_registry.clone()
    }

    pub fn task_supervisor(&self) -> RuntimeTaskSupervisor {
        self.task_supervisor.clone()
    }

    /// The process-owned retention projection store.
    ///
    /// The supervised tick writes it and the runtime diagnostics project it.
    /// It is exposed so a caller that runs a tick directly can record its
    /// result in the same place the supervised tick records it.
    pub fn retention_status_store(&self) -> Arc<RetentionStatusStore> {
        Arc::clone(&self.retention_status)
    }

    pub fn metrics_coalescer(&self) -> Arc<crate::operations::metrics::MetricsWriteCoalescer> {
        Arc::clone(&self.metrics_coalescer)
    }

    pub(crate) fn security_event_sink(&self) -> &crate::security_events::SecurityEventSink {
        &self.security_event_sink
    }

    pub fn update_checker(&self) -> Arc<crate::operations::update::UpdateCheckerState> {
        Arc::clone(&self.update_checker)
    }

    pub async fn flush_metrics(
        &self,
    ) -> Result<usize, crate::operations::metrics::MetricsFlushError> {
        self.metrics_coalescer.flush().await
    }

    pub(crate) async fn flush_security_events(
        &self,
    ) -> Result<usize, crate::security_events::SecurityEventError> {
        self.security_event_writer
            .lock()
            .await
            .flush_available()
            .await
    }

    pub fn task_capability_inventory(&self) -> Vec<RuntimeTaskCapability> {
        self.task_supervisor.capability_inventory()
    }

    pub fn startup_recovery_report(&self) -> Option<StartupRecoveryReport> {
        self.startup_recovery_report
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn set_startup_recovery_report(&self, report: StartupRecoveryReport) {
        *self
            .startup_recovery_report
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(report);
    }

    /// Run C010 to convergence before candidate construction or request
    /// acceptance. Each pass is bounded per table and the aggregate report
    /// keeps only scalar, secret-free diagnostics.
    pub async fn reconcile_startup(&self) -> Result<StartupRecoveryReport, StartupRecoveryError> {
        super::recovery::reconcile(self).await
    }

    /// Install the initial capability-filtered task set after the active
    /// generation exists. Deferred inventory rows are reported but never
    /// passed to the supervisor as runnable specs.
    pub async fn install_initial_tasks(
        &self,
        manager: RuntimeManager,
        config: &Config,
    ) -> Result<TaskTransition, TaskSpecError> {
        self.task_supervisor.set_generation_manager(manager);
        let current = self.task_supervisor.active_specs();
        let candidate =
            self.task_supervisor
                .available_specs_for_config_near(config, true, self.config_path());
        let mut diff = self.task_supervisor.prepare_diff(&current, &candidate)?;
        diff.commit().await
    }

    /// Bind the process-owned reload coordinator to the active-generation
    /// authority. The returned handle is cheap to clone and remains tied to
    /// this process runtime's database, affinity, wire resolver, and task
    /// supervisor.
    pub fn reload_service(&self, manager: RuntimeManager) -> crate::reload::ReloadService {
        crate::reload::ReloadService::new(self.clone(), manager)
    }

    pub(crate) fn reload_lock(&self) -> Arc<AsyncMutex<()>> {
        Arc::clone(&self.reload_lock)
    }

    pub(crate) fn begin_reload_diagnostics(
        &self,
        manager: &RuntimeManager,
    ) -> ReloadDiagnosticGuard {
        let mut diagnostics = self.diagnostics.lock().unwrap_or_else(|e| e.into_inner());
        let owner = self.next_reload_owner.fetch_add(1, Ordering::Relaxed);
        diagnostics.reload_in_progress = true;
        diagnostics.reload_phase = "running".to_owned();
        diagnostics.reload_started_at = Some(Instant::now());
        diagnostics.reload_owner = Some(owner);
        diagnostics.counters.reload_attempts =
            diagnostics.counters.reload_attempts.saturating_add(1);
        ReloadDiagnosticGuard {
            process: self.clone(),
            manager: manager.clone(),
            owner,
            finished: false,
        }
    }

    fn record_reload_diagnostics(&self, owner: u64, result: &crate::reload::ReloadResult) {
        let mut diagnostics = self.diagnostics.lock().unwrap_or_else(|e| e.into_inner());
        if diagnostics.reload_owner != Some(owner) {
            return;
        }
        let duration_ms = diagnostics.reload_started_at.take().map_or(0, |started| {
            started.elapsed().as_millis().min(u64::MAX as u128) as u64
        });
        let accepted = result.category == crate::reload::ReloadResultCategory::Applied;
        if accepted {
            diagnostics.counters.reload_accepted =
                diagnostics.counters.reload_accepted.saturating_add(1);
        } else {
            diagnostics.counters.reload_failures =
                diagnostics.counters.reload_failures.saturating_add(1);
        }
        diagnostics.last_reload = Some(ReloadDiagnosticRecord {
            category: format_reload_category(result.category),
            active_generation_id: result.active_generation_id,
            active_digest_prefix: digest_prefix(&result.active_digest_prefix),
            changed_sections: bounded_strings(&result.changed_sections),
            restart_required_paths: bounded_strings(&result.restart_required_paths),
            duration_ms,
            reason_code: bounded_text(&result.reason_code),
        });
        diagnostics.reload_in_progress = false;
        diagnostics.reload_phase = "idle".to_owned();
        diagnostics.reload_owner = None;
    }

    fn abort_reload_diagnostics(&self, owner: u64, manager: &RuntimeManager) {
        let result = crate::reload::ReloadResult::from_active(
            manager,
            crate::reload::ReloadResultCategory::Aborted,
            "worker_aborted",
        );
        self.record_reload_diagnostics(owner, &result);
    }

    pub(crate) fn set_shutdown_diagnostics(&self, phase: &str, forced: bool) {
        let mut diagnostics = self.diagnostics.lock().unwrap_or_else(|e| e.into_inner());
        if diagnostics.shutdown.phase != phase && phase == "quiescing" {
            diagnostics.counters.shutdowns = diagnostics.counters.shutdowns.saturating_add(1);
        }
        diagnostics.shutdown = ShutdownDiagnostics {
            phase: bounded_text(phase),
            forced,
        };
    }

    /// Build one coherent diagnostics projection. The manager owns the active
    /// pointer and slot counters; this method never caches generation-owned
    /// services or configuration between calls.
    pub fn diagnostics(&self, manager: &RuntimeManager) -> RuntimeDiagnosticsSnapshot {
        let manager_snapshot = manager.publication_diagnostics();
        let active_slot = manager_snapshot.active.clone();
        let active_generation = active_slot.generation().clone();
        let finalization = active_generation.finalization_supervisor().snapshot();
        let retiring_generations = manager_snapshot
            .retiring
            .iter()
            .map(retiring_diagnostic)
            .collect();
        let task_supervisor = self.task_supervisor();
        let task_count = task_supervisor.transition_count() as u64;
        let mut diagnostics = self
            .diagnostics
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        diagnostics.counters.task_transitions = task_count;
        diagnostics.counters.retirement_completed = manager_snapshot.retirement_completed;
        diagnostics.counters.retirement_failed = manager_snapshot.retirement_failed;
        RuntimeDiagnosticsSnapshot {
            active_generation: ActiveGenerationDiagnostics {
                generation_id: active_slot.generation_id(),
                digest_prefix: active_slot.digest_prefix().to_owned(),
                published_elapsed_ms: active_slot.snapshot().published_elapsed_ms,
                active_leases: active_slot.active_lease_count(),
                provider_count: active_generation.config().providers.len(),
                account_count: active_generation.config().all_accounts().len(),
                model_count: active_generation
                    .inference()
                    .router_handle()
                    .catalog_model_count(),
                finalization_active_jobs: finalization.active_jobs,
                finalization_capacity: finalization.capacity,
            },
            finalization_supervisor: FinalizationSupervisorDiagnostics {
                active_jobs: finalization.active_jobs,
                waiting_registrations: finalization.waiting_registrations,
                capacity: finalization.capacity,
                capacity_waits: finalization.capacity_waits,
                abandoned_registrations: finalization.abandoned_registrations,
                refused_registrations: finalization.refused_registrations,
                failed_jobs: finalization.failed_jobs,
                last_failure_present: finalization.last_failure.is_some(),
            },
            publication: PublicationDiagnostics {
                publication_epoch: manager_snapshot.publication_epoch,
                admission_closed: manager_snapshot.admission_closed,
                reload_gate_closed: manager_snapshot.admission_closed,
                reload_gate_waiters: manager_snapshot.gate_waiters,
                reload_in_progress: diagnostics.reload_in_progress,
                reload_phase: diagnostics.reload_phase.clone(),
                retirement_pending: manager_snapshot.retiring.len(),
            },
            retiring_generations,
            reload: ReloadDiagnostics {
                in_progress: diagnostics.reload_in_progress,
                phase: diagnostics.reload_phase,
                last_result: diagnostics.last_reload,
            },
            tasks: task_supervisor
                .snapshot()
                .into_iter()
                .map(task_diagnostic)
                .collect(),
            startup_recovery: self.startup_recovery_report(),
            shutdown: diagnostics.shutdown,
            counters: diagnostics.counters,
            retention: self.retention_status.status(),
            metrics: self.metrics_coalescer.snapshot(),
            capacity: self
                .capacity_registry
                .metrics()
                .into_iter()
                .take(256)
                .map(|metrics| super::CapacityDiagnostics {
                    key_kind: metrics.key.kind().as_str().to_owned(),
                    key: metrics.key.canonical_id(),
                    active: metrics.active,
                    max_observed: metrics.max_observed,
                    queued: metrics.queued,
                    wait_buckets: metrics.wait_samples,
                    overflow_count: metrics.overflow_count,
                })
                .collect(),
        }
    }
}

/// Owns one reload diagnostic lifecycle for the retained reload worker. A
/// caller dropping its join future cannot clear another operation's marker;
/// dropping this guard is the final cleanup path for worker abort/panic.
pub(crate) struct ReloadDiagnosticGuard {
    process: ProcessRuntime,
    manager: RuntimeManager,
    owner: u64,
    finished: bool,
}

impl ReloadDiagnosticGuard {
    pub(crate) fn finish(mut self, result: &crate::reload::ReloadResult) {
        self.process.record_reload_diagnostics(self.owner, result);
        self.finished = true;
    }
}

impl Drop for ReloadDiagnosticGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.process
                .abort_reload_diagnostics(self.owner, &self.manager);
        }
    }
}
