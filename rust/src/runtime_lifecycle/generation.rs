use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::Notify;

use crate::{
    Config,
    coordinator::{
        FinalizationDrainError, FinalizationSupervisor, InferenceState, TerminalReferenceOwner,
        WireResolver, WireResolverConfigError, build_inference_state_with_shared,
        build_inference_state_with_shared_and_accounts, compile_provider_profiles,
    },
    db::{Account, DatabaseError},
    deployment::DeploymentProfile,
    providers::{ProviderClientPool, ProviderClientPoolCloseReport, ProviderClientPoolError},
    wire::WireSurface,
};

use super::{
    DEFAULT_GENERATION_CLOSE_TIMEOUT, GenerationFinalizationGuard, GenerationSlot, ProcessRuntime,
    digest_prefix,
};

/// Errors raised before a candidate can be published.  Messages contain only
/// bounded structural/configuration diagnostics; credentials and proxy URLs
/// are never retained here.
#[derive(Debug, thiserror::Error)]
pub enum GenerationBuildError {
    #[error("generation configuration validation failed: {0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("generation id must be greater than zero")]
    InvalidGenerationId,
    #[error("generation digest must not be empty")]
    EmptyDigest,
    #[error("generation provider client pool construction failed: {0}")]
    ProviderPool(#[from] ProviderClientPoolError),
    #[error("generation billing delivery client construction failed")]
    BillingDeliveryClient,
    #[error("generation wire/model-router compilation failed: {detail}")]
    Compilation { detail: String },
    #[error("generation wire resolver policy construction failed: {0}")]
    WirePolicy(#[from] WireResolverConfigError),
    #[error("generation inference graph construction failed: {detail}")]
    Graph {
        detail: String,
        provider_clients: ProviderClientPoolCloseReport,
    },
    #[error("generation database precondition failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("generation public site branding resolution failed: {0}")]
    PublicSite(#[from] crate::public_site::PublicSiteError),
    #[error("process update service construction failed: {0}")]
    Update(#[from] crate::operations::update::UpdateError),
}
pub struct RuntimeGeneration {
    generation_id: u64,
    config: Config,
    /// Resolved once from the candidate configuration. Server adapters read
    /// this instead of re-reading raw config, so request-time posture cannot
    /// diverge from the published candidate.
    deployment_profile: DeploymentProfile,
    /// Resolved once from the candidate configuration, beside the deployment
    /// profile. The request path reads this projection instead of re-resolving
    /// the capacity posture per request, so a request cannot observe a
    /// posture the published generation does not carry.
    capacity: crate::deployment::ResolvedCapacity,
    /// Resolved once from the candidate configuration. The public surface
    /// renders from this snapshot, so a request never reads configuration or
    /// the operator's filesystem.
    public_site: Arc<crate::public_site::PublicSiteBranding>,
    billing_delivery: Option<crate::billing::delivery::BillingDeliveryClient>,
    content_digest: String,
    /// The configuration path this generation was built from, retained so
    /// leased duties and status projections resolve environment-backed secrets
    /// from the same adjacent env file the candidate validation used.
    config_path: Option<PathBuf>,
    inference: Arc<InferenceState>,
    resources: Arc<GenerationResources>,
}

impl std::fmt::Debug for RuntimeGeneration {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RuntimeGeneration")
            .field("generation_id", &self.generation_id)
            .field("content_digest", &digest_prefix(&self.content_digest))
            .field("provider_count", &self.config.providers.len())
            .field("account_count", &self.config.all_accounts().len())
            .field("virtual_model_count", &self.inference.registry().len())
            .field("provider_pool", &self.resources.provider_clients.snapshot())
            .finish()
    }
}

impl RuntimeGeneration {
    // A generation is assembled from exactly these process-fixed parts, and
    // each one is a distinct authority the constructor must not read from a
    // global. Bundling them into a struct would only move the same list one
    // call site away from the values it supplies.
    #[allow(clippy::too_many_arguments)]
    fn new(
        generation_id: u64,
        config: Config,
        content_digest: String,
        inference: InferenceState,
        provider_clients: ProviderClientPool,
        finalization: FinalizationSupervisor,
        public_site: Arc<crate::public_site::PublicSiteBranding>,
        billing_delivery: Option<crate::billing::delivery::BillingDeliveryClient>,
        capacity: crate::deployment::ResolvedCapacity,
        config_path: Option<PathBuf>,
    ) -> Self {
        let deployment_profile = config.deployment_profile();
        Self {
            generation_id,
            config,
            deployment_profile,
            capacity,
            public_site,
            billing_delivery,
            content_digest,
            config_path,
            inference: Arc::new(inference),
            resources: Arc::new(GenerationResources::new(provider_clients, finalization)),
        }
    }

    /// Wrap an already-built M7 graph for compatibility callers that provide
    /// the graph directly. Production startup and reload use the factory.
    pub fn from_inference(
        generation_id: u64,
        config: Config,
        content_digest: String,
        inference: Arc<InferenceState>,
        provider_clients: ProviderClientPool,
        public_site: Arc<crate::public_site::PublicSiteBranding>,
    ) -> Arc<Self> {
        let finalization = inference.finalization_supervisor();
        let deployment_profile = config.deployment_profile();
        // A compatibility constructor does not run the factory's fail-closed
        // gate, so an unresolvable posture resolves to no declared posture
        // here: the code-owned public defaults never apply to a generation
        // whose posture was never checked.
        let capacity = config
            .capacity()
            .unwrap_or(crate::deployment::ResolvedCapacity {
                posture: crate::deployment::CapacityPosture::Local,
                declaration: crate::deployment::CapacityDeclaration::Inherited,
            });
        let billing_delivery = if deployment_profile == DeploymentProfile::PublicPaid {
            crate::billing::delivery::BillingDeliveryClient::new(&config.billing).ok()
        } else {
            None
        };
        Arc::new(Self {
            generation_id,
            config,
            deployment_profile,
            capacity,
            public_site,
            billing_delivery,
            content_digest,
            config_path: None,
            inference,
            resources: Arc::new(GenerationResources::new(provider_clients, finalization)),
        })
    }

    pub fn generation_id(&self) -> u64 {
        self.generation_id
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The configuration path this generation was built from, when known.
    pub fn config_path(&self) -> Option<&Path> {
        self.config_path.as_deref()
    }

    /// The profile this generation was published under.
    pub fn deployment_profile(&self) -> DeploymentProfile {
        self.deployment_profile
    }

    /// The capacity posture this generation was published under.
    ///
    /// The posture and its declaration are carried as two facts, so a
    /// consumer can ask whether the posture is a declared public one without
    /// re-deriving it from the configuration.
    pub fn capacity(&self) -> crate::deployment::ResolvedCapacity {
        self.capacity
    }

    /// The public-site branding this generation was published with.
    pub fn public_site(&self) -> &Arc<crate::public_site::PublicSiteBranding> {
        &self.public_site
    }

    pub fn billing_delivery_client(
        &self,
    ) -> Option<&crate::billing::delivery::BillingDeliveryClient> {
        self.billing_delivery.as_ref()
    }

    pub fn content_digest(&self) -> &str {
        &self.content_digest
    }

    pub fn inference(&self) -> &Arc<InferenceState> {
        &self.inference
    }

    pub fn finalization_supervisor(&self) -> FinalizationSupervisor {
        self.resources.finalization.clone()
    }

    pub(crate) fn install_terminal_owner(&self, owner: Arc<dyn TerminalReferenceOwner>) {
        self.resources.finalization.set_terminal_owner(owner);
    }

    pub fn try_retain_finalization(
        self: &Arc<Self>,
        slot: &Arc<GenerationSlot>,
    ) -> Option<GenerationFinalizationGuard> {
        if !Arc::ptr_eq(self, slot.generation()) {
            return None;
        }
        slot.try_retain_finalization()
    }

    pub fn provider_client_pool(&self) -> &ProviderClientPool {
        &self.resources.provider_clients
    }

    pub async fn drain_finalization(&self) {
        self.resources.finalization.drain().await;
    }

    pub fn close_provider_clients(&self) -> ProviderClientPoolCloseReport {
        self.resources.provider_clients.close()
    }

    pub async fn shutdown_generation_tasks(&self) {
        // R002 has no generation-local recurring tasks.  Keeping this explicit
        // operation makes the R004/R008 close ordering a stable interface.
    }

    pub async fn close(&self) -> GenerationCloseReport {
        self.close_with_timeout(DEFAULT_GENERATION_CLOSE_TIMEOUT)
            .await
    }

    pub async fn close_with_timeout(&self, timeout: Duration) -> GenerationCloseReport {
        self.shutdown_generation_tasks().await;
        self.resources.close(self.generation_id, timeout).await
    }

    /// Close process-exit resources after the graceful window has expired.
    ///
    /// A live rehash must leave a failed generation open so accepted work can
    /// finish.  Process shutdown is the one exception: the process is
    /// exiting, so the provider handles are closed even when retained
    /// finalization could not converge in its last bounded window.
    pub async fn force_close_with_timeout(&self, timeout: Duration) -> GenerationCloseReport {
        self.shutdown_generation_tasks().await;
        self.resources
            .force_close(self.generation_id, timeout)
            .await
    }
}

struct GenerationResources {
    provider_clients: ProviderClientPool,
    finalization: FinalizationSupervisor,
    closed: AtomicBool,
    close_report: Mutex<Option<GenerationCloseReport>>,
    close_notify: Notify,
}

impl GenerationResources {
    fn new(provider_clients: ProviderClientPool, finalization: FinalizationSupervisor) -> Self {
        Self {
            provider_clients,
            finalization,
            closed: AtomicBool::new(false),
            close_report: Mutex::new(None),
            close_notify: Notify::new(),
        }
    }

    async fn close(&self, generation_id: u64, timeout: Duration) -> GenerationCloseReport {
        if !self.closed.swap(true, Ordering::AcqRel) {
            let finalization_before = self.finalization.snapshot();
            let mut close_order = vec![GenerationCloseStep::GenerationTasksClosed];
            let finalization_result = self.finalization.drain_with_timeout(timeout).await;
            let finalization_after = match finalization_result {
                Ok(snapshot) => {
                    close_order.push(GenerationCloseStep::FinalizationDrained);
                    snapshot
                }
                Err(error) => {
                    let snapshot = self.finalization.snapshot();
                    return self.finish_close(
                        generation_id,
                        finalization_before,
                        snapshot,
                        close_order,
                        ProviderClientPoolCloseReport {
                            closed_now: false,
                            close_count: 0,
                        },
                        Some(GenerationCloseFailure::Finalization(error)),
                    );
                }
            };
            let provider_clients = self.provider_clients.close();
            close_order.push(GenerationCloseStep::ProviderClientsClosed);
            close_order.push(GenerationCloseStep::GenerationHandlesReleased);
            self.finish_close(
                generation_id,
                finalization_before,
                finalization_after,
                close_order,
                provider_clients,
                None,
            )
        } else {
            loop {
                // Register interest *before* re-reading the report:
                // `notify_waiters` only wakes waiters that already exist, so a
                // caller preempted between the check and the first poll of
                // `notified()` would otherwise park forever.
                let notified = self.close_notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if let Some(report) = self
                    .close_report
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                {
                    return report;
                }
                notified.await;
            }
        }
    }

    async fn force_close(&self, generation_id: u64, timeout: Duration) -> GenerationCloseReport {
        let report = self.close(generation_id, timeout).await;
        if report.provider_clients.closed_now || report.provider_clients.close_count > 0 {
            return report;
        }

        // `close` records a failed finalization drain and intentionally keeps
        // transports open for live retirement.  A process exit is allowed to
        // finish that close boundary deterministically.
        let provider_clients = self.provider_clients.close();
        let mut forced = report;
        forced.provider_clients = provider_clients;
        if !forced
            .close_order
            .contains(&GenerationCloseStep::ProviderClientsClosed)
        {
            forced
                .close_order
                .push(GenerationCloseStep::ProviderClientsClosed);
        }
        *self.close_report.lock().unwrap_or_else(|e| e.into_inner()) = Some(forced.clone());
        self.close_notify.notify_waiters();
        forced
    }

    fn finish_close(
        &self,
        generation_id: u64,
        finalization_before: crate::coordinator::SupervisorSnapshot,
        finalization_after: crate::coordinator::SupervisorSnapshot,
        close_order: Vec<GenerationCloseStep>,
        provider_clients: ProviderClientPoolCloseReport,
        failure: Option<GenerationCloseFailure>,
    ) -> GenerationCloseReport {
        let report = GenerationCloseReport {
            generation_id,
            finalization_before,
            finalization_after,
            provider_clients,
            generation_tasks_closed: true,
            close_order,
            failure,
        };
        *self.close_report.lock().unwrap_or_else(|e| e.into_inner()) = Some(report.clone());
        self.close_notify.notify_waiters();
        report
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationCloseStep {
    GenerationTasksClosed,
    FinalizationDrained,
    ProviderClientsClosed,
    GenerationHandlesReleased,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenerationCloseFailure {
    Finalization(FinalizationDrainError),
}

/// Secret-free evidence from the explicit generation close surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationCloseReport {
    pub generation_id: u64,
    pub finalization_before: crate::coordinator::SupervisorSnapshot,
    pub finalization_after: crate::coordinator::SupervisorSnapshot,
    pub provider_clients: ProviderClientPoolCloseReport,
    pub generation_tasks_closed: bool,
    pub close_order: Vec<GenerationCloseStep>,
    pub failure: Option<GenerationCloseFailure>,
}

/// Candidate ownership state.  Only the future manager may transition a
/// prepared candidate to `Transferred`; R002 does not implement that manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateOwnership {
    Prepared,
    Transferred,
    Accepted,
    Aborting,
    Aborted,
}

type WirePreferenceRollback = Option<(WireResolver, Vec<(String, String, WireSurface, bool)>)>;

/// Owns the pre-candidate wire preferences while a candidate is being built.
///
/// Installing replaces the process-wide configured preferences and keeps the
/// previous set; dropping the guard restores them unless ownership was handed
/// to a [`PreparedGeneration`] through [`WirePreferenceGuard::into_rollback`].
struct WirePreferenceGuard {
    resolver: WireResolver,
    previous: Vec<(String, String, WireSurface, bool)>,
    armed: bool,
}

impl WirePreferenceGuard {
    fn install(
        resolver: WireResolver,
        preferences: impl IntoIterator<Item = (String, String, WireSurface, bool)>,
    ) -> Self {
        let previous = resolver.get_configured_preferences();
        resolver.set_configured_preferences(preferences);
        Self {
            resolver,
            previous,
            armed: true,
        }
    }

    fn into_rollback(mut self) -> WirePreferenceRollback {
        self.armed = false;
        Some((self.resolver.clone(), std::mem::take(&mut self.previous)))
    }
}

impl Drop for WirePreferenceGuard {
    fn drop(&mut self) {
        if self.armed {
            self.resolver
                .set_configured_preferences(std::mem::take(&mut self.previous));
        }
    }
}

#[derive(Debug, Clone)]
struct CandidateInner {
    state: CandidateOwnership,
    generation: Option<Arc<RuntimeGeneration>>,
    close_report: Option<GenerationCloseReport>,
    wire_rollback: WirePreferenceRollback,
}

/// Explicit owner for an unpublished generation candidate.
pub struct PreparedGeneration {
    inner: Arc<Mutex<CandidateInner>>,
    abort_notify: Arc<Notify>,
}

impl std::fmt::Debug for PreparedGeneration {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        formatter
            .debug_struct("PreparedGeneration")
            .field("state", &inner.state)
            .field(
                "generation_id",
                &inner
                    .generation
                    .as_ref()
                    .map(|generation| generation.generation_id()),
            )
            .finish()
    }
}

impl PreparedGeneration {
    fn new(generation: Arc<RuntimeGeneration>, wire_rollback: WirePreferenceRollback) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CandidateInner {
                state: CandidateOwnership::Prepared,
                generation: Some(generation),
                close_report: None,
                wire_rollback,
            })),
            abort_notify: Arc::new(Notify::new()),
        }
    }

    pub fn ownership(&self) -> CandidateOwnership {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).state
    }

    pub fn generation_id(&self) -> Option<u64> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .generation
            .as_ref()
            .map(|generation| generation.generation_id())
    }

    pub fn generation(&self) -> Option<Arc<RuntimeGeneration>> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .generation
            .clone()
    }

    /// Transfer cleanup ownership to the future manager exactly once.
    pub fn transfer(&self) -> Result<Arc<RuntimeGeneration>, CandidateTransferError> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.state != CandidateOwnership::Prepared {
            return Err(CandidateTransferError { state: inner.state });
        }
        inner.state = CandidateOwnership::Transferred;
        // The rollback snapshot is deliberately retained across the transfer.
        // `accept_wire_preferences` discards it once the candidate is
        // published; until then, dropping the prepared handle must restore the
        // live preferences, so a post-stage abort cannot leave the active
        // generation serving never-published wire behavior.
        inner.generation.take().ok_or(CandidateTransferError {
            state: CandidateOwnership::Transferred,
        })
    }

    /// Publish the candidate's wire preferences by discarding the rollback.
    ///
    /// Only the accepting swap calls this. Every other exit leaves the
    /// snapshot in place so [`Drop`] restores the live preferences.
    pub fn accept_wire_preferences(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.state == CandidateOwnership::Accepted {
            return;
        }
        inner.wire_rollback = None;
        inner.state = CandidateOwnership::Accepted;
    }

    /// Abort candidate-owned resources.  Concurrent and repeated callers
    /// observe one completed close report; transferred candidates are a
    /// no-op because ownership has already moved to the manager boundary.
    pub async fn abort(&self) -> CandidateAbortReport {
        loop {
            let notified = self.abort_notify.notified();
            let generation = {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                match inner.state {
                    CandidateOwnership::Prepared => {
                        inner.state = CandidateOwnership::Aborting;
                        // Restore live wire prefs: the aborted candidate never
                        // publishes, so its prefs must not leak into traffic.
                        if let Some((resolver, previous)) = inner.wire_rollback.take() {
                            resolver.set_configured_preferences(previous);
                        }
                        inner.generation.take()
                    }
                    CandidateOwnership::Aborting => None,
                    CandidateOwnership::Aborted => {
                        return CandidateAbortReport {
                            ownership: CandidateOwnership::Aborted,
                            close_report: inner.close_report.clone(),
                            transferred: false,
                        };
                    }
                    CandidateOwnership::Accepted => {
                        return CandidateAbortReport {
                            ownership: CandidateOwnership::Accepted,
                            close_report: None,
                            transferred: true,
                        };
                    }
                    CandidateOwnership::Transferred => {
                        // Ownership already moved to the manager, but the
                        // candidate was never accepted: its preferences never
                        // published, so restore the live snapshot before
                        // reporting the transfer.
                        if let Some((resolver, previous)) = inner.wire_rollback.take() {
                            resolver.set_configured_preferences(previous);
                        }
                        return CandidateAbortReport {
                            ownership: CandidateOwnership::Transferred,
                            close_report: None,
                            transferred: true,
                        };
                    }
                }
            };

            if let Some(generation) = generation {
                let report = generation.close().await;
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.state = CandidateOwnership::Aborted;
                inner.close_report = Some(report.clone());
                self.abort_notify.notify_waiters();
                return CandidateAbortReport {
                    ownership: CandidateOwnership::Aborted,
                    close_report: Some(report),
                    transferred: false,
                };
            }

            notified.await;
        }
    }
}

impl Drop for PreparedGeneration {
    fn drop(&mut self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        // An accepted candidate published its preferences and discarded the
        // snapshot, so only unaccepted states need restoration here.
        if matches!(
            inner.state,
            CandidateOwnership::Prepared
                | CandidateOwnership::Transferred
                | CandidateOwnership::Aborting
        ) {
            if let Some((resolver, previous)) = inner.wire_rollback.take() {
                resolver.set_configured_preferences(previous);
            }
            if inner.state == CandidateOwnership::Transferred {
                tracing::warn!(
                    "staged candidate dropped without acceptance; restored live wire preferences"
                );
            } else {
                tracing::error!(
                    state = ?inner.state,
                    "prepared generation dropped before explicit ownership transfer or abort"
                );
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateTransferError {
    pub state: CandidateOwnership,
}

impl std::fmt::Display for CandidateTransferError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "candidate ownership is {:?}", self.state)
    }
}

impl std::error::Error for CandidateTransferError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateAbortReport {
    pub ownership: CandidateOwnership,
    pub close_report: Option<GenerationCloseReport>,
    pub transferred: bool,
}

/// The one construction path used by startup and future reload candidates.
pub struct RuntimeGenerationFactory;

impl RuntimeGenerationFactory {
    pub async fn prepare(
        process: &ProcessRuntime,
        config: Config,
        digest: String,
        generation_id: u64,
    ) -> Result<PreparedGeneration, GenerationBuildError> {
        Self::prepare_with_durable_accounts_inner(process, config, digest, generation_id, None)
            .await
    }

    /// Prepare a candidate using a preflighted durable-account projection so
    /// reload constructs the complete graph before the acceptance window.
    pub async fn prepare_with_durable_accounts(
        process: &ProcessRuntime,
        config: Config,
        digest: String,
        generation_id: u64,
        durable_accounts: Vec<Account>,
    ) -> Result<PreparedGeneration, GenerationBuildError> {
        Self::prepare_with_durable_accounts_inner(
            process,
            config,
            digest,
            generation_id,
            Some(durable_accounts),
        )
        .await
    }

    async fn prepare_with_durable_accounts_inner(
        process: &ProcessRuntime,
        config: Config,
        digest: String,
        generation_id: u64,
        durable_accounts: Option<Vec<Account>>,
    ) -> Result<PreparedGeneration, GenerationBuildError> {
        if generation_id == 0 {
            return Err(GenerationBuildError::InvalidGenerationId);
        }
        if digest.trim().is_empty() {
            return Err(GenerationBuildError::EmptyDigest);
        }
        // Fail closed before any candidate resource exists. Load-time
        // validation normally rejects an unsupported profile first; this gate
        // covers direct Rust callers that hand the factory an unvalidated
        // snapshot, so an operator-public profile can never become a
        // publishable generation without its declared prerequisites.
        let config_path = process.config_path();
        let deployment_profile = config.deployment.resolve_near(&config, config_path)?;
        // The capacity posture is resolved by the same authority that
        // validates it, so a direct Rust caller cannot publish a generation
        // whose declared posture was never checked.
        let capacity = config.capacity_near(config_path)?;
        let billing_delivery = if deployment_profile == DeploymentProfile::PublicPaid {
            Some(
                crate::billing::delivery::BillingDeliveryClient::new_near(
                    &config.billing,
                    config_path,
                )
                .map_err(|_| GenerationBuildError::BillingDeliveryClient)?,
            )
        } else {
            None
        };
        // The branding snapshot is resolved before any candidate resource
        // exists, so an operator declaration the instance cannot honour fails
        // the candidate rather than a half-built generation.
        let public_site = Arc::new(
            crate::public_site::resolve(&config, deployment_profile)
                .map_err(GenerationBuildError::PublicSite)?,
        );

        // CLI/file startup already supplies a fully validated snapshot.  The
        // factory repeats the generation-specific structural checks below so
        // direct Rust callers get the same fail-closed candidate boundary
        // without turning credential-source validation into a second pool
        // construction gate.
        let model_registry = config.compile_model_router_registry()?;
        let provider_profiles = compile_provider_profiles(&config)
            .map_err(|detail| GenerationBuildError::Compilation { detail })?;

        let configured_preferences = config.providers.iter().flat_map(|(provider_id, provider)| {
            provider
                .model_wire
                .iter()
                .filter_map(|(model_id, preference)| {
                    crate::wire::WireSurface::try_from(preference.preferred_surface.as_str())
                        .ok()
                        .map(|surface| {
                            (
                                provider_id.clone(),
                                model_id.clone(),
                                surface,
                                preference.fixed,
                            )
                        })
                })
        });
        // The guard owns the rollback snapshot so an error, panic, or
        // cancelled build restores live preferences instead of leaking
        // candidate preferences into active traffic.
        let wire_preferences =
            WirePreferenceGuard::install(process.wire_profile_resolver(), configured_preferences);

        // The process-owned handles are cloned only after structural
        // compilation succeeds.  They remain untouched by candidate abort.
        let affinity = process.model_router_affinity();
        let wire_resolver = process.wire_profile_resolver();
        let provider_clients = match ProviderClientPool::from_config_near(&config, config_path) {
            Ok(pool) => pool,
            Err(error) => return Err(error.into()),
        };
        let inference = match match durable_accounts {
            Some(accounts) => {
                build_inference_state_with_shared_and_accounts(
                    &config,
                    &process.database(),
                    provider_clients.clone(),
                    wire_resolver,
                    affinity,
                    model_registry,
                    provider_profiles,
                    Some(accounts),
                    process.config_path(),
                    process.coordination(),
                    process.capacity_registry(),
                )
                .await
            }
            None => {
                build_inference_state_with_shared(
                    &config,
                    &process.database(),
                    provider_clients.clone(),
                    wire_resolver,
                    affinity,
                    model_registry,
                    provider_profiles,
                    process.config_path(),
                    process.coordination(),
                    process.capacity_registry(),
                )
                .await
            }
        } {
            Ok(inference) => inference,
            Err(detail) => {
                return Err(GenerationBuildError::Graph {
                    detail,
                    provider_clients: provider_clients.close(),
                });
            }
        };
        let finalization = inference.finalization_supervisor();
        let generation = Arc::new(RuntimeGeneration::new(
            generation_id,
            config,
            digest,
            inference,
            provider_clients,
            finalization,
            public_site,
            billing_delivery,
            capacity,
            config_path.map(Path::to_path_buf),
        ));
        Ok(PreparedGeneration::new(
            generation,
            wire_preferences.into_rollback(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::WirePreferenceGuard;
    use crate::coordinator::{WireResolver, WireResolverConfig};
    use crate::wire::WireSurface;

    fn preference(provider: &str, model: &str, fixed: bool) -> (String, String, WireSurface, bool) {
        (
            provider.to_owned(),
            model.to_owned(),
            WireSurface::OpenaiResponses,
            fixed,
        )
    }

    #[test]
    fn dropping_the_guard_restores_the_previous_preferences() {
        let resolver = WireResolver::new(WireResolverConfig::default());
        let previous = preference("provider-a", "model-a", false);
        resolver.set_configured_preferences([previous.clone()]);
        let candidate = preference("provider-b", "model-b", true);
        let guard = WirePreferenceGuard::install(resolver.clone(), [candidate.clone()]);
        assert_eq!(resolver.get_configured_preferences(), vec![candidate]);
        drop(guard);
        assert_eq!(resolver.get_configured_preferences(), vec![previous]);
    }

    #[test]
    fn panic_unwind_restores_the_previous_preferences() {
        let resolver = WireResolver::new(WireResolverConfig::default());
        let previous = preference("provider-a", "model-a", false);
        resolver.set_configured_preferences([previous.clone()]);
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = WirePreferenceGuard::install(
                resolver.clone(),
                [preference("provider-b", "model-b", true)],
            );
            panic!("candidate construction panicked");
        }));
        assert!(panic.is_err());
        assert_eq!(resolver.get_configured_preferences(), vec![previous]);
    }

    #[test]
    fn rollback_ownership_transfer_keeps_candidate_preferences_live() {
        let resolver = WireResolver::new(WireResolverConfig::default());
        let previous = preference("provider-a", "model-a", false);
        resolver.set_configured_preferences([previous.clone()]);
        let candidate = preference("provider-b", "model-b", true);
        let guard = WirePreferenceGuard::install(resolver.clone(), [candidate.clone()]);
        let rollback = guard
            .into_rollback()
            .expect("rollback tuple is handed over");
        assert_eq!(
            resolver.get_configured_preferences(),
            vec![candidate],
            "transfer keeps the candidate preferences live for publication"
        );
        let (rollback_resolver, previous_preferences) = rollback;
        assert_eq!(previous_preferences, vec![previous.clone()]);
        rollback_resolver.set_configured_preferences(previous_preferences);
        assert_eq!(resolver.get_configured_preferences(), vec![previous]);
    }
}
