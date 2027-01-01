//! Axum HTTP server for the native EggPool runtime.
//!
//! Health/readiness, dashboard reads, authentication, static resources, and
//! the public inference endpoints (Chat Completions, Responses,
//! Responses compact, Messages) through the thin coordinator boundary.
//! Handlers invoke one coordinator entry point; routing/retry/finalization
//! live in the coordinator, not here.

mod auth;
mod dashboard;
mod health;
mod inference;
mod member_surface;
mod middleware;
mod payments;
mod public_site;
mod registration;

use crate::server::public_site::{
    site_about, site_docs_api, site_docs_clients, site_docs_index, site_docs_limits,
    site_docs_models, site_docs_quickstart, site_docs_troubleshooting, site_faq, site_favicon,
    site_front_door, site_landing, site_logo, site_markdown_page, site_model, site_model_compare,
    site_models, site_pricing, site_privacy, site_quickstart, site_robots, site_sitemap,
    site_stats, site_terms,
};
use crate::server::registration::{
    site_invite_page, site_invite_submit, site_recover_page, site_recover_submit,
    site_register_page, site_register_submit, site_resend_page, site_resend_submit,
    site_reset_page, site_reset_submit, site_verify,
};
use auth::{
    account_page, login_page, login_submit, logout_submit, member_landing_page, password_change,
};
use dashboard::{
    accounts_page, add_member_upstream, add_upstream_account, adjust_account_balance,
    assign_user_plan, assign_user_profile, audit_export, audit_page, bandwidth_page, billing_page,
    cache_page, create_invitation, create_personal_token, create_profile, create_user,
    delete_profile, events_page, grouped_timeseries_api, invitations_page, issue_admin_token,
    latency_page, model_detail_page, models_page, my_account_page, my_models_page, overview,
    pings_page, plans_page, profiles_page, registration_page, reliability_page,
    remove_instance_budget, remove_member_upstream, remove_profile_rule, remove_routing_capacity,
    remove_routing_metadata, remove_routing_model_policy, remove_upstream_account,
    remove_user_override, reset_user_password, retry_billing_settlement, revoke_invitation,
    revoke_personal_token, revoke_user_tokens, routing_page, routing_policy_page, runtime_page,
    set_billing_tariff, set_default_member_profile, set_instance_budget, set_prepaid_profile,
    set_profile_preference, set_profile_rule, set_registration_settings, set_routing_capacity,
    set_routing_metadata, set_routing_mode, set_routing_model_policy, set_upstream_default,
    set_upstream_grant, set_user_budget, set_user_override, set_user_state, static_chart_js,
    static_css, static_favicon, static_js, stats_cache_observability, stats_cache_stability,
    stats_request_segmentation, stats_request_shaping, stats_transcoding, summary, sync_accounts,
    theme_css, timeseries_api, timeseries_page, traces_page, unassign_user_plan, update_profile,
    usage_page, users_page,
};
use dashboard::{
    create_plan, offering_page, preview_markdown_page, remove_markdown_page, save_markdown_page,
    set_model_facts, set_offering, set_plan_public_listing, set_public_site_page,
    set_public_site_state, site_editor_page, site_page_editor, site_pages_page, update_plan,
};
use dashboard::{
    grant_account_allowance, member_auto_topup, member_consent_submit, member_plan_checkout,
    member_topup_checkout, reenable_account_topup, set_member_overflow,
    set_member_spend_preference,
};
use health::{
    healthz, integration_profile, models_api, readyz, runtime_status, status_api, update_status,
    user_budget_api,
};
use inference::{chat_completions, embeddings, messages, responses, responses_compact};
use member_surface::{
    client_configuration_page, client_target_page, member_request_log_page, member_support_page,
};
use middleware::{
    admit_inference_body, authenticate, is_loopback_host, map_generation_error,
    validate_server_access, validate_server_access_near, validate_server_key,
    validate_server_key_near,
};
use payments::credit_grant;

/// Loud startup warning while a legacy loopback instance remains keyless.
fn warn_if_unauthenticated_loopback(
    config: &Config,
    access_state: &str,
    config_path: Option<&std::path::Path>,
) {
    if access_state == "legacy_unmigrated"
        && config.resolved_server_api_key_near(config_path).is_none()
        && is_loopback_host(&config.server.host)
    {
        tracing::warn!(
            host = config.server.host.as_str(),
            "server.api_key is not configured: loopback listener is UNAUTHENTICATED (dev convenience). \
             Set [server].api_key (or api_key_env) before binding a non-loopback host; \
             see docs/deployment.md"
        );
    }
}

fn warn_if_insecure_web_auth(config: &Config) {
    if config.security.allow_insecure_web_auth {
        tracing::warn!(
            "security.allow_insecure_web_auth is enabled: remote browser passwords and session cookies may travel over plaintext HTTP"
        );
    }
}

fn reserved_setting_warning_text(setting: &str) -> String {
    let guidance = match setting {
        "security.allowed_hosts" | "security.cors_origins" => {
            "Configure host/origin filtering in an operator-managed proxy, or remove the setting."
        }
        "security.redact_headers" => {
            "EggPool redaction is fixed; use an external log pipeline for configurable redaction."
        }
        "security.persist_redacted_error_detail" => {
            "This persistence option is not supported; remove the setting."
        }
        "server.access_log" => {
            "Access logging is not implemented; use an external log pipeline or remove the setting."
        }
        _ => "This setting is not implemented; remove it.",
    };
    format!("{setting} is reserved and has no runtime effect. {guidance}")
}

fn warn_if_reserved_security_settings(config: &Config) {
    for setting in config.reserved_security_settings() {
        tracing::warn!(
            setting,
            warning = %reserved_setting_warning_text(setting),
            "reserved configuration setting has no runtime effect"
        );
    }
}

#[cfg(unix)]
fn secret_file_permission_warning(path: &Path, label: &str) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;

    let metadata = std::fs::symlink_metadata(path).ok()?;
    (metadata.permissions().mode() & 0o077 != 0).then(|| {
        format!(
            "{label} file has group/other permissions; run chmod 600 to restrict access: {}",
            path.display()
        )
    })
}

#[cfg(not(unix))]
fn secret_file_permission_warning(_path: &Path, _label: &str) -> Option<String> {
    None
}

fn secret_file_permission_warnings(
    inline_secrets: bool,
    config_path: Option<&Path>,
    env_path: Option<&Path>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if inline_secrets
        && let Some(path) = config_path
        && let Some(warning) = secret_file_permission_warning(path, "configuration")
    {
        warnings.push(warning);
    }
    if let Some(path) = env_path
        && let Some(warning) = secret_file_permission_warning(path, "environment")
    {
        warnings.push(warning);
    }
    warnings
}

fn warn_if_secret_file_permissions(config: &Config, config_path: Option<&Path>) {
    let env_path = crate::config::resolve_env_path(config_path);
    for warning in secret_file_permission_warnings(
        config.has_inline_secret_values(),
        config_path,
        env_path.as_deref(),
    ) {
        tracing::warn!(warning = %warning, "secret-bearing file permissions are not owner-only");
    }
}

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{Extension, Path as AxumPath, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Body as HttpBody;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::Duration;
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::{Notify, oneshot};

use crate::{
    Config,
    coordinator::{InferenceState, endpoint_error_body},
    db,
    deployment::DeploymentProfile,
    operations::{paths::RuntimePaths, process},
    providers::ProviderClientPool,
    runtime_lifecycle::{
        GenerationBuildError, GenerationLease, ProcessRuntime, RuntimeGeneration,
        RuntimeGenerationFactory, RuntimeManager, StartupRecoveryError, TaskSpecError,
    },
    wire::ir::ClientSurface,
};
use std::{path::Path, sync::Arc, time::Instant};

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("{0}")]
    Database(#[from] db::DatabaseError),
    #[error("{0}")]
    Identity(#[from] crate::identity::IdentityError),
    #[error("cannot bind listener: {0}")]
    Bind(#[from] std::io::Error),
    #[error("invalid server API key configuration")]
    InvalidApiKey,
    #[error("provider client pool construction failed: {0}")]
    ProviderPool(#[from] crate::providers::ProviderClientPoolError),
    #[error("runtime generation construction failed: {0}")]
    Generation(#[from] GenerationBuildError),
    #[error("prepared generation transfer failed: {0}")]
    CandidateTransfer(String),
    #[error("startup crash reconciliation failed: {0}")]
    StartupRecovery(#[from] StartupRecoveryError),
    #[error("runtime task installation failed: {0}")]
    TaskSetup(#[from] TaskSpecError),
    #[error("local control listener failed: {0}")]
    Control(#[from] crate::operations::control::ControlError),
    #[error("server signal handler failed: {0}")]
    Signal(#[from] SignalError),
    #[error("server forced shutdown exceeded its graceful deadline")]
    ForcedShutdown(ShutdownReport),
    #[error("EggServe downstream HTTP runtime failed: {0}")]
    EggServe(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("database close failed during server shutdown: {detail}")]
    ShutdownDatabase { detail: String },
    #[error("inference state construction failed: {0}")]
    Inference(String),
    #[error("server lifecycle state failed: {0}")]
    Process(#[from] crate::operations::process::ProcessError),
    #[error("cannot bind listener: {detail}")]
    StartupConflict { detail: String },
    #[error("shared coordination startup failed: {detail}")]
    Cluster { detail: String },
}

const GRACEFUL_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);
const EGG_SERVE_REQUEST_BODY_LIMIT: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ShutdownPhase {
    Running = 0,
    Quiescing = 1,
    Draining = 2,
    Closing = 3,
    ForcedClosing = 4,
    Stopped = 5,
}

impl ShutdownPhase {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Quiescing,
            2 => Self::Draining,
            3 => Self::Closing,
            4 => Self::ForcedClosing,
            5 => Self::Stopped,
            _ => Self::Running,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownReason {
    CtrlC,
    Sigterm,
    ServerCompleted,
    Requested,
    SignalFailure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalError {
    CtrlC(String),
    Sigterm(String),
}

impl std::fmt::Display for SignalError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CtrlC(detail) => write!(formatter, "Ctrl-C registration failed: {detail}"),
            Self::Sigterm(detail) => write!(formatter, "SIGTERM registration failed: {detail}"),
        }
    }
}

impl std::error::Error for SignalError {}

/// Secret-free, bounded evidence for one completed process shutdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShutdownReport {
    pub phase: ShutdownPhase,
    pub reason: ShutdownReason,
    pub forced: bool,
    pub active_leases_at_deadline: usize,
    pub terminal_references_at_deadline: usize,
    pub body_tasks_at_deadline: usize,
    pub task_count_at_start: usize,
    pub task_count_joined: usize,
    pub database_closed: bool,
    pub database_error: Option<String>,
}

struct BodyTaskTrackerInner {
    next_id: AtomicU64,
    active: std::sync::Mutex<std::collections::BTreeMap<u64, tokio::task::AbortHandle>>,
    notify: Notify,
}

#[derive(Clone)]
struct BodyTaskTracker {
    inner: Arc<BodyTaskTrackerInner>,
}

/// Owns one body-task registry entry.
///
/// The entry is removed on drop rather than after `future.await`, so a panic
/// (or an abort) inside the body bridge cannot leave the id in `active`
/// forever: every later drain would then end at its timeout and report a
/// leaked body task.
struct ActiveBodyTask {
    id: u64,
    tracker: BodyTaskTracker,
}

impl Drop for ActiveBodyTask {
    fn drop(&mut self) {
        let removed = self
            .tracker
            .inner
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.id)
            .is_some();
        if removed {
            self.tracker.inner.notify.notify_waiters();
        }
    }
}

impl BodyTaskTracker {
    fn new() -> Self {
        Self {
            inner: Arc::new(BodyTaskTrackerInner {
                next_id: AtomicU64::new(1),
                active: std::sync::Mutex::new(std::collections::BTreeMap::new()),
                notify: Notify::new(),
            }),
        }
    }

    fn active_count(&self) -> usize {
        self.inner
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .len()
    }

    fn spawn<F>(&self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let tracker = self.clone();
        let (started, ready) = oneshot::channel();
        // The registry entry is owned by a guard, not by the code after
        // `future.await`: a panic (or an abort) unwinds past that code and
        // would leave the id in `active` forever, so every later shutdown
        // would drain to its timeout and report a leaked body task.
        let guard = ActiveBodyTask {
            id,
            tracker: tracker.clone(),
        };
        let handle = tokio::spawn(async move {
            let _ = ready.await;
            future.await;
            drop(guard);
        });
        self.inner
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(id, handle.abort_handle());
        let _ = started.send(());
    }

    async fn wait_empty(&self, timeout: Duration) -> bool {
        tokio::time::timeout(timeout, async {
            loop {
                let notified = self.inner.notify.notified();
                if self.active_count() == 0 {
                    return;
                }
                notified.await;
            }
        })
        .await
        .is_ok()
    }

    fn abort_all(&self) -> usize {
        let handles = {
            let mut active = self
                .inner
                .active
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let handles = active.values().cloned().collect::<Vec<_>>();
            active.clear();
            handles
        };
        for handle in &handles {
            handle.abort();
        }
        if !handles.is_empty() {
            self.inner.notify.notify_waiters();
        }
        handles.len()
    }
}

struct ServerRuntimeInner {
    process: ProcessRuntime,
    manager: Arc<RuntimeManager>,
    body_tasks: BodyTaskTracker,
    phase: AtomicU8,
    reason: std::sync::Mutex<Option<ShutdownReason>>,
    signal_failure: std::sync::Mutex<Option<SignalError>>,
    notify: Notify,
}

/// Explicit owner for the complete foreground process lifecycle.
pub struct ServerRuntime {
    inner: Arc<ServerRuntimeInner>,
    server_state: ServerState,
    shutdown_timeout: Duration,
    control_server: Option<crate::operations::control::ControlServerHandle>,
}

#[derive(Clone)]
pub struct ServerRuntimeHandle {
    inner: Arc<ServerRuntimeInner>,
}

impl ServerRuntime {
    pub fn new(process: ProcessRuntime, manager: Arc<RuntimeManager>, config: Config) -> Self {
        let server_state =
            ServerState::from_config_near(&config, process.database(), process.config_path());
        Self {
            inner: Arc::new(ServerRuntimeInner {
                process,
                manager,
                body_tasks: BodyTaskTracker::new(),
                phase: AtomicU8::new(ShutdownPhase::Running as u8),
                reason: std::sync::Mutex::new(None),
                signal_failure: std::sync::Mutex::new(None),
                notify: Notify::new(),
            }),
            server_state,
            shutdown_timeout: GRACEFUL_SHUTDOWN_TIMEOUT,
            control_server: None,
        }
    }

    /// Use a shorter bounded window for deterministic embedding/tests.
    pub fn with_shutdown_timeout(mut self, timeout: Duration) -> Self {
        self.shutdown_timeout = timeout.max(Duration::from_millis(1));
        self
    }

    /// Attach the one process-owned local control listener.  The listener is
    /// closed before M8 resources begin shutting down.
    pub fn with_control_server(
        mut self,
        control_server: crate::operations::control::ControlServerHandle,
    ) -> Self {
        self.control_server = Some(control_server);
        self
    }

    pub fn handle(&self) -> ServerRuntimeHandle {
        ServerRuntimeHandle {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn phase(&self) -> ShutdownPhase {
        ShutdownPhase::from_u8(self.inner.phase.load(Ordering::Acquire))
    }

    pub fn manager(&self) -> &Arc<RuntimeManager> {
        &self.inner.manager
    }

    /// Return one bounded process/runtime diagnostic projection. Generation
    /// metadata is read through the manager at call time; no generation graph
    /// is retained by the server state.
    pub fn diagnostics(&self) -> crate::runtime_lifecycle::RuntimeDiagnosticsSnapshot {
        self.inner.process.diagnostics(&self.inner.manager)
    }

    pub async fn serve_listener(
        &self,
        listener: TcpListener,
    ) -> Result<ShutdownReport, ServerError> {
        let app = build_router(AppState {
            server: self.server_state.clone(),
            database: self.inner.process.database(),
            runtime: Arc::clone(&self.inner.manager),
            process: Some(self.inner.process.clone()),
            body_tasks: self.inner.body_tasks.clone(),
            admission_fairness: crate::request::AdmissionFairnessLimiter::default(),
            token_rate: crate::request::TokenRateLimiter::default(),
            coordination: self.inner.process.coordination(),
        });
        let runtime_config =
            eggserve_runtime_config().map_err(|error| ServerError::EggServe(Box::new(error)))?;
        let server = eggserve_server::Server::builder()
            .runtime(runtime_config)
            .from_listener(listener)
            .build()
            .map_err(|error| ServerError::EggServe(Box::new(error)))?;
        let service = eggserve_server::TowerToEggserve::with_policy(
            app,
            eggserve_server::RequestBodyPolicy::Stream {
                max_bytes: EGG_SERVE_REQUEST_BODY_LIMIT,
            },
        );
        let eggserve_handle = server
            .start_with_service(service)
            .await
            .map_err(|error| ServerError::EggServe(Box::new(error)))?;
        let (control, mut completion) = eggserve_handle.into_parts();
        let handle = self.handle();
        let signal_handle = handle.clone();
        let signal_task = tokio::spawn(async move {
            if let Err(error) = shutdown_signal(signal_handle.clone()).await {
                signal_handle.record_signal_failure(error);
            }
        });

        let (server_result, shutdown_deadline) = tokio::select! {
            result = completion.wait() => {
                handle.request_shutdown(ShutdownReason::ServerCompleted);
                let deadline = process::checked_deadline(self.shutdown_timeout);
                let terminal = result.map_err(|error| ServerError::EggServe(Box::new(error)))
                    .and_then(|_| Err(ServerError::EggServe(Box::new(std::io::Error::other("HTTP runtime completed unexpectedly")))));
                (terminal, deadline)
            }
            _ = handle.wait_for_quiesce() => {
                let deadline = process::checked_deadline(self.shutdown_timeout);
                control.shutdown();
                (completion.wait().await.map_err(|error| ServerError::EggServe(Box::new(error))), deadline)
            }
        };
        signal_task.abort();
        let _ = signal_task.await;

        // A shutdown deadline that is not representable fails closed through
        // the existing process failure category instead of panicking.
        let shutdown_deadline = shutdown_deadline?;

        if self.phase() == ShutdownPhase::Running {
            handle.request_shutdown(ShutdownReason::ServerCompleted);
        }
        let control_error = if let Some(control_server) = &self.control_server {
            control_server.close().await.err()
        } else {
            None
        };
        let report =
            close_runtime_resources_until(Arc::clone(&self.inner), false, shutdown_deadline).await;
        if let Some(error) = control_error {
            return Err(ServerError::Control(error));
        }
        if let Some(error) = self
            .inner
            .signal_failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(ServerError::Signal(error));
        }
        server_result?;
        if let Some(detail) = report.database_error.clone() {
            return Err(ServerError::ShutdownDatabase { detail });
        }
        if report.forced {
            return Err(ServerError::ForcedShutdown(report));
        }
        Ok(report)
    }
}

fn eggserve_runtime_config()
-> Result<eggserve_server::RuntimeConfig, eggserve_server::errors::ServerError> {
    // Body-read time is a client upload policy. Handler time protects long
    // provider/model operations from an EggServe-owned transport deadline.
    // Header, keep-alive, write-progress, and parser ceilings remain explicit
    // transport defenses; application admission enforces the live body limit.
    eggserve_server::RuntimeConfig::builder()
        .bind(std::net::SocketAddr::from(([127, 0, 0, 1], 0)))
        .max_connections(1024)
        .max_in_flight_requests(1024)
        .max_request_body_bytes(EGG_SERVE_REQUEST_BODY_LIMIT)
        .max_buf_size(256 * 1024)
        .max_headers(256)
        .max_header_bytes(128 * 1024)
        .max_request_target_bytes(16 * 1024)
        .disable_connection_total_timeout()
        .handler_timeout(Duration::from_secs(24 * 60 * 60))
        .body_read_timeout(Duration::from_secs(5 * 60))
        .header_read_timeout(Duration::from_secs(15))
        .keep_alive_idle_timeout(Duration::from_secs(120))
        .response_write_timeout(Duration::from_secs(120))
        .graceful_shutdown_timeout(Duration::from_secs(5))
        .build()
}

impl Drop for ServerRuntime {
    fn drop(&mut self) {
        if self.phase() >= ShutdownPhase::Stopped {
            return;
        }
        // `Drop` must not own async cleanup: the spawned close above could
        // not be awaited and left DB/generations half-closed. Request
        // shutdown here; callers must run explicit `shutdown()` to join
        // resources and preserve the retirement report.
        tracing::error!("ServerRuntime dropped while running: call shutdown() explicitly");
        self.handle().request_shutdown(ShutdownReason::Requested);
    }
}

async fn close_runtime_resources_until(
    inner: Arc<ServerRuntimeInner>,
    initially_forced: bool,
    deadline: tokio::time::Instant,
) -> ShutdownReport {
    let handle = ServerRuntimeHandle {
        inner: Arc::clone(&inner),
    };
    handle.request_shutdown(ShutdownReason::Requested);
    handle.set_phase(if initially_forced {
        ShutdownPhase::ForcedClosing
    } else {
        ShutdownPhase::Draining
    });
    inner.process.set_shutdown_diagnostics(
        if initially_forced {
            "forced_closing"
        } else {
            "draining"
        },
        initially_forced,
    );
    let task_supervisor = inner.process.task_supervisor();
    let task_started = task_supervisor.task_count();
    let task_report = task_supervisor
        .shutdown_with_timeout(deadline.saturating_duration_since(tokio::time::Instant::now()))
        .await;
    let _ = tokio::time::timeout(
        deadline.saturating_duration_since(tokio::time::Instant::now()),
        inner.process.flush_metrics(),
    )
    .await;
    let security_flush_timed_out = match tokio::time::timeout(
        deadline.saturating_duration_since(tokio::time::Instant::now()),
        inner.process.flush_security_events(),
    )
    .await
    {
        Ok(Ok(_)) => false,
        Ok(Err(_)) => {
            tracing::warn!(
                event_code = "security_event_flush",
                outcome = "failed",
                "security event shutdown flush did not complete"
            );
            false
        }
        Err(_) => {
            tracing::warn!(
                event_code = "security_event_flush",
                outcome = "timed_out",
                "security event shutdown flush did not complete"
            );
            true
        }
    };
    let body_empty = if initially_forced {
        false
    } else {
        inner
            .body_tasks
            .wait_empty(deadline.saturating_duration_since(tokio::time::Instant::now()))
            .await
    };
    let mut forced =
        initially_forced || task_report.timed_out || security_flush_timed_out || !body_empty;
    handle.set_phase(if forced {
        ShutdownPhase::ForcedClosing
    } else {
        ShutdownPhase::Closing
    });
    inner
        .process
        .set_shutdown_diagnostics(if forced { "forced_closing" } else { "closing" }, forced);
    if forced {
        inner.body_tasks.abort_all();
    }
    // Body tasks drain after the first flush and can record late streaming
    // usage into the coalescer buffer. Flush once more within the same
    // shutdown deadline, before the runtime and database close, so that late
    // buffered usage is persisted rather than stranded in process memory.
    let _ = tokio::time::timeout(
        deadline.saturating_duration_since(tokio::time::Instant::now()),
        inner.process.flush_metrics(),
    )
    .await;
    let manager_report = inner
        .manager
        .close_for_shutdown(
            deadline.saturating_duration_since(tokio::time::Instant::now()),
            forced,
        )
        .await;
    forced |= manager_report.forced;
    let body_tasks_at_deadline = inner.body_tasks.active_count();
    let database_result = inner.process.database().close().await;
    let database_closed = database_result.is_ok();
    let database_error = database_result.err().map(|error| error.to_string());
    handle.set_phase(ShutdownPhase::Stopped);
    inner.process.set_shutdown_diagnostics("stopped", forced);
    ShutdownReport {
        phase: ShutdownPhase::Stopped,
        reason: *inner
            .reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(ShutdownReason::Requested),
        forced,
        active_leases_at_deadline: manager_report.active_leases_at_deadline,
        terminal_references_at_deadline: manager_report.terminal_references_at_deadline,
        body_tasks_at_deadline,
        task_count_at_start: task_started,
        task_count_joined: task_report.joined,
        database_closed,
        database_error,
    }
}

impl ServerRuntimeHandle {
    pub fn phase(&self) -> ShutdownPhase {
        ShutdownPhase::from_u8(self.inner.phase.load(Ordering::Acquire))
    }

    pub fn request_shutdown(&self, reason: ShutdownReason) -> bool {
        if self.inner.phase.load(Ordering::Acquire) >= ShutdownPhase::Quiescing as u8 {
            return false;
        }
        if self
            .inner
            .phase
            .compare_exchange(
                ShutdownPhase::Running as u8,
                ShutdownPhase::Quiescing as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return false;
        }
        *self.inner.reason.lock().unwrap_or_else(|e| e.into_inner()) = Some(reason);
        self.inner.manager.shutdown();
        self.inner.process.task_supervisor().begin_shutdown();
        self.inner
            .process
            .set_shutdown_diagnostics("quiescing", false);
        self.inner.notify.notify_waiters();
        true
    }

    fn set_phase(&self, phase: ShutdownPhase) {
        self.inner.phase.store(phase as u8, Ordering::Release);
        self.inner.notify.notify_waiters();
    }

    fn record_signal_failure(&self, error: SignalError) {
        *self
            .inner
            .signal_failure
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(error);
        self.request_shutdown(ShutdownReason::SignalFailure);
    }

    async fn wait_for_quiesce(&self) {
        loop {
            let notified = self.inner.notify.notified();
            if self.phase() >= ShutdownPhase::Quiescing {
                return;
            }
            notified.await;
        }
    }
}

#[derive(Clone)]
pub struct ServerState {
    api_key: Option<String>,
    /// The instance's exposure posture.
    ///
    /// This is not a second authority: the deployment profile is
    /// restart-required, so the configuration that builds the router and the
    /// published generation cannot diverge without a restart. The value is
    /// read here from the same validated configuration the generation was
    /// built from.
    deployment_profile: DeploymentProfile,
    /// Validated, process-fixed cluster mode used by mutation adapters.
    cluster_mode: crate::config::ClusterMode,
    dashboard_enabled: bool,
    dashboard_public: bool,
    dashboard_theme: String,
    dashboard_refresh_interval_s: u64,
    configured_server_threads: u32,
    database_path: String,
    trusted_proxy_ips: Vec<String>,
    allow_insecure_web_auth: bool,
    started_at: Instant,
    /// The self-service registration surface, when the profile and the
    /// configuration both declare one.
    ///
    /// It is built here because every leaf that decides it is
    /// restart-required: the mailer, the base URL, and the configured
    /// verification baseline are published-generation facts, so a request can
    /// never observe a different set than the one the router was built from.
    self_service: Option<std::sync::Arc<crate::registration::RegistrationService>>,
    /// Resolved public member-intake mount facts. These leaves are restart-required.
    registration_enabled: bool,
    invitations_enabled: bool,
    /// The one origin this instance declares for an absolute public URL.
    ///
    /// It is `[registration].base_url` projected, not duplicated: that leaf
    /// exists because a verification link must not be built from the request's
    /// `Host` header, and a canonical link has exactly the same reason. An
    /// empty leaf yields `None`, so a caller omits an absolute URL rather than
    /// guessing one, and the trailing slash is already gone because every
    /// caller joins a path onto it.
    public_origin: Option<String>,
    /// Whether admission is funded by a plan allowance and a prepaid balance.
    ///
    /// Restart-required, so the router mount, the published generation, and
    /// this projection cannot disagree under one process. The field is a
    /// projection, not a second authority: the coordinator reads the same leaf
    /// from the generation it was built with.
    accounting_enabled: bool,
    /// The payment boundary as validated at load.
    ///
    /// Held whole rather than projected because its resolvers are the only
    /// readers of its secrets, and every leaf is restart-required. The type's
    /// Debug implementation is redacted; no leaf is rendered, exported, or
    /// logged, exactly as for the settlement section.
    payments: crate::config::PaymentsConfig,
}

impl ServerState {
    /// The cluster mode projected from the process-validated configuration.
    pub(crate) fn cluster_mode(&self) -> crate::config::ClusterMode {
        self.cluster_mode
    }

    /// The registration surface, if this instance serves one.
    pub(crate) fn registration(
        &self,
    ) -> Option<&std::sync::Arc<crate::registration::RegistrationService>> {
        self.self_service.as_ref()
    }

    pub(crate) fn registration_enabled(&self) -> bool {
        self.registration_enabled
    }

    pub(crate) fn invitations_enabled(&self) -> bool {
        self.invitations_enabled
    }

    /// The declared origin for an absolute public URL, if the operator set one.
    pub(crate) fn public_origin(&self) -> Option<&str> {
        self.public_origin.as_deref()
    }

    /// Whether the prepaid ledger funds admission on this instance.
    pub(crate) fn accounting_enabled(&self) -> bool {
        self.accounting_enabled
    }

    /// The validated payment boundary.
    pub(crate) fn payments(&self) -> &crate::config::PaymentsConfig {
        &self.payments
    }

    /// Whether the operator's credit-grant route is mounted.
    ///
    /// The mount, the middleware exemption, and the handler's credential check
    /// all read this one answer, so an instance without a configured operator
    /// credential never exposes the path at all.
    pub(crate) fn grants_mounted(&self) -> bool {
        self.payments.grants_configured()
    }
}

impl ServerState {
    /// Build the process-fixed server facts.
    ///
    /// The registration surface is resolved here so the router mount and the
    /// handler share one answer. Every leaf it reads is restart-required, so
    /// the value cannot go stale under a running process.
    fn from_config(config: &Config, database: db::Database) -> Self {
        Self::from_config_near(config, database, None)
    }

    fn from_config_near(
        config: &Config,
        database: db::Database,
        config_path: Option<&std::path::Path>,
    ) -> Self {
        let public_profile = config.deployment_profile().is_operator_public();
        let registration_enabled = public_profile && config.registration.is_enabled();
        let invitations_enabled = public_profile && config.registration.is_inviting();
        let self_service = if public_profile && config.registration.has_intake() {
            let (mailer, email_error) = crate::email::build_mailer_near(&config.email, config_path);
            if let Some(error) = email_error {
                // One secret-free diagnostic: the category carries no host,
                // address, body, or credential.
                tracing::warn!(category = %error, "email configuration was not usable");
            }
            let summary = crate::email::EmailSettings::from_config_near(&config.email, config_path)
                .ok()
                .flatten()
                .map(|settings| settings.describe());
            Some(std::sync::Arc::new(
                crate::registration::RegistrationService::new(
                    database,
                    mailer,
                    config.registration.base_url.clone(),
                    config.registration.verification_required,
                    std::sync::Arc::new(crate::registration::RegistrationThrottle::new()),
                )
                .with_email_summary(summary),
            ))
        } else {
            None
        };
        // One origin, projected from the leaf that already exists. The public
        // surface may only publish an absolute URL the operator declared.
        let public_origin = {
            let declared = config.registration.base_url.trim().trim_end_matches('/');
            // A published URL is one line. A leaf carrying a whitespace or
            // control character is treated as undeclared rather than echoed
            // into a canonical, a social tag, or a one-line document.
            let usable = !declared.is_empty()
                && !declared
                    .chars()
                    .any(|character| character.is_whitespace() || character.is_control());
            usable.then(|| declared.to_owned())
        };
        Self {
            api_key: config.resolved_server_api_key_near(config_path),
            deployment_profile: config.deployment_profile(),
            cluster_mode: config.resolved_cluster_mode(),
            dashboard_enabled: config.dashboard.enabled,
            dashboard_public: config.dashboard.public,
            dashboard_theme: config.dashboard.theme.clone(),
            dashboard_refresh_interval_s: config.dashboard.refresh_interval_s,
            configured_server_threads: config.server.threads,
            database_path: Config::runtime_path(&config.database.path)
                .to_string_lossy()
                .into_owned(),
            trusted_proxy_ips: config.security.trusted_proxies.clone(),
            allow_insecure_web_auth: config.security.allow_insecure_web_auth,
            started_at: Instant::now(),
            self_service,
            registration_enabled,
            invitations_enabled,
            public_origin,
            accounting_enabled: config.billing.allowance_accounting,
            payments: config.payments.clone(),
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub server: ServerState,
    pub database: db::Database,
    pub runtime: Arc<RuntimeManager>,
    process: Option<ProcessRuntime>,
    body_tasks: BodyTaskTracker,
    admission_fairness: crate::request::AdmissionFairnessLimiter,
    token_rate: crate::request::TokenRateLimiter,
    coordination: Option<Arc<crate::coordination::SharedCoordination>>,
}

impl AppState {
    pub(crate) fn config_path(&self) -> Option<&std::path::Path> {
        self.process
            .as_ref()
            .and_then(|process| process.config_path())
    }

    pub(crate) fn record_security_event(
        &self,
        code: crate::security_events::SecurityEventCode,
        outcome: crate::security_events::SecurityEventOutcome,
        principal_kind: crate::security_events::SecurityPrincipalKind,
        user_id: Option<&str>,
    ) {
        if let Some(process) = &self.process {
            process
                .security_event_sink()
                .record(code, outcome, principal_kind, user_id);
        }
    }

    /// Construct router state around an already published manager. This is
    /// intended for embedded/test callers; production startup constructs the
    /// manager in `run_with_digest` before creating `ServerRuntime`.
    pub fn from_runtime(
        config: Config,
        database: db::Database,
        runtime: Arc<RuntimeManager>,
    ) -> Self {
        Self {
            server: ServerState::from_config(&config, database.clone()),
            database,
            runtime,
            process: None,
            body_tasks: BodyTaskTracker::new(),
            admission_fairness: crate::request::AdmissionFairnessLimiter::default(),
            token_rate: crate::request::TokenRateLimiter::default(),
            coordination: None,
        }
    }

    /// Build application state around a manager-owned generation. The direct
    /// graph arguments remain for existing test/integration callers; request
    /// handlers still acquire through the manager.
    pub fn from_inference(
        config: Config,
        database: db::Database,
        client_pool: ProviderClientPool,
        inference: Arc<InferenceState>,
    ) -> Self {
        // This constructor is infallible and exists for embedding and tests,
        // so it uses the embedded branding and never reads an operator file.
        let generation = RuntimeGeneration::from_inference(
            1,
            config.clone(),
            "runtime-config".to_owned(),
            inference,
            client_pool,
            Arc::new(crate::public_site::default_for(&config)),
        );
        Self {
            server: ServerState::from_config(&config, database.clone()),
            database,
            runtime: Arc::new(RuntimeManager::new(generation)),
            process: None,
            body_tasks: BodyTaskTracker::new(),
            admission_fairness: crate::request::AdmissionFairnessLimiter::default(),
            token_rate: crate::request::TokenRateLimiter::default(),
            coordination: None,
        }
    }
}

/// A bodyless Axum route does not poll its request body. EggServe tracks the
/// canonical body lifecycle and closes a connection when an unread body is
/// abandoned, so explicitly finish only requests with transport framing that
/// proves no body exists. Non-empty/unknown bodies remain incremental and
/// untouched.
async fn finish_empty_transport_body(
    mut request: axum::http::Request<Body>,
    next: Next,
) -> Response {
    let body = std::mem::replace(request.body_mut(), Body::empty());
    let no_transfer_encoding = !request.headers().contains_key(header::TRANSFER_ENCODING);
    let no_declared_body = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .is_none_or(|length| length.as_bytes() == b"0");
    let exact_size = HttpBody::size_hint(&body).exact();
    let transport_has_no_body = no_transfer_encoding && no_declared_body && exact_size.is_none();
    if transport_has_no_body || exact_size == Some(0) {
        let mut body = body;
        while let Some(frame) = body.frame().await {
            if frame.is_err() {
                return StatusCode::BAD_REQUEST.into_response();
            }
        }
    } else {
        *request.body_mut() = body;
    }
    next.run(request).await
}

pub async fn run(config: Config) -> Result<(), ServerError> {
    run_with_digest(config, "runtime-config".to_owned(), None).await
}

/// Apply the canonical startup schema before any entry point can construct
/// process/coordination state or begin serving. Keep fresh-database marking
/// here so every entry path uses the same migration result and rule.
async fn prepare_startup_database(database: &db::Database) -> Result<String, ServerError> {
    let migration_state = match db::MigrationRunner::new(database).run().await {
        Ok(state) => state,
        Err(error) => {
            let _ = database.close().await;
            return Err(error.into());
        }
    };
    if migration_state.applied_this_run.len() == db::MigrationRunner::migrations().len()
        && let Err(error) = crate::identity::mark_fresh_uninitialized(database).await
    {
        let _ = database.close().await;
        return Err(error.into());
    }
    match crate::identity::access_state(database).await {
        Ok(access_state) => Ok(access_state),
        Err(error) => {
            let _ = database.close().await;
            Err(error.into())
        }
    }
}

/// Build the database configuration for server startup.
///
/// SQLite needs its parent directory prepared before opening; under
/// PostgreSQL `[database].path` is inert, so startup must not create or
/// inspect it.
fn startup_database_config(
    config: &Config,
    config_path: Option<&Path>,
) -> Result<db::DatabaseConfig, ServerError> {
    let mut database_config = db::DatabaseConfig::from_config_near(&config.database, config_path);
    let database_path = Config::runtime_path(&config.database.path);
    if config.database.backend == crate::config::DatabaseBackend::Sqlite {
        crate::operations::paths::ensure_parent_dir(&database_path)
            .map_err(crate::operations::process::ProcessError::Path)?;
    }
    database_config.path = database_path.to_string_lossy().into_owned();
    Ok(database_config)
}

/// Start the server through the R002 process/generation factory.  The normal
/// CLI supplies the file digest and path; the compatibility wrapper above is
/// used by direct Rust callers that already hold an in-memory config.
pub async fn run_with_digest(
    config: Config,
    content_digest: String,
    config_path: Option<std::path::PathBuf>,
) -> Result<(), ServerError> {
    validate_server_key_near(&config, config_path.as_deref())?;
    ensure_start_state(&config).await?;
    if config.server.threads != 1 {
        tracing::warn!(
            configured_threads = config.server.threads,
            "server.threads is accepted for config compatibility; Tokio remains current-thread and the value does not select a worker pool"
        );
    }
    let address = format!("{}:{}", config.server.host, config.server.port);

    let database_config = startup_database_config(&config, config_path.as_deref())?;
    let database = db::Database::open(database_config).await?;
    let access_state = prepare_startup_database(&database).await?;
    let listener = match TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(error) => {
            let _ = database.close().await;
            return Err(error.into());
        }
    };
    if config
        .resolved_server_api_key_near(config_path.as_deref())
        .is_none()
        && access_state == "fresh_uninitialized"
    {
        let _ = database.close().await;
        return Err(ServerError::StartupConflict {
            detail: "fresh database requires `eggpool onboard` or `eggpool users bootstrap` before serving".to_owned(),
        });
    }
    validate_server_access_near(&config, &access_state, config_path.as_deref())?;
    warn_if_unauthenticated_loopback(&config, &access_state, config_path.as_deref());
    warn_if_insecure_web_auth(&config);
    warn_if_reserved_security_settings(&config);
    warn_if_secret_file_permissions(&config, config_path.as_deref());
    if let Err(error) = sync_accounts(&config, &database).await {
        let _ = database.close().await;
        return Err(error);
    }
    let process_result = match config_path.as_deref() {
        Some(path) => ProcessRuntime::with_config_path_and_config(
            database.clone(),
            path.to_path_buf(),
            &config,
        ),
        None => ProcessRuntime::new_with_config(database.clone(), &config),
    };
    let process = match process_result {
        Ok(process) => process,
        Err(error) => {
            let _ = database.close().await;
            return Err(error.into());
        }
    };
    if let Err(error) = process.start_coordination(&config).await {
        let _ = database.close().await;
        return Err(ServerError::Cluster {
            detail: error.to_string(),
        });
    }
    if let Err(error) = process.reconcile_startup().await {
        let _ = database.close().await;
        return Err(error.into());
    }
    let prepared = match RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        content_digest,
        1,
    )
    .await
    {
        Ok(candidate) => candidate,
        Err(error) => {
            let _ = database.close().await;
            return Err(map_generation_error(error));
        }
    };
    if config.models.startup_refresh
        && let Some(generation) = prepared.generation()
        && let Some(catalog) = generation.inference().catalog_service()
    {
        match catalog.refresh().await {
            Ok(_) => {
                if config.model_info.enabled
                    && config.model_info.startup_refresh
                    && let Err(error) =
                        crate::operations::operator::run_automatic_model_info_lifecycle(
                            &config, &database,
                        )
                        .await
                {
                    tracing::warn!(
                        error = %error,
                        "automatic model-info pass failed after initial catalog refresh"
                    );
                }
            }
            Err(error) => tracing::warn!(error = %error, "initial catalog refresh failed"),
        }
    }
    let generation = match prepared.transfer() {
        Ok(generation) => generation,
        Err(error) => {
            let _ = prepared.abort().await;
            let _ = database.close().await;
            return Err(ServerError::CandidateTransfer(error.to_string()));
        }
    };

    let manager = Arc::new(RuntimeManager::new(generation));
    if let Err(error) = process
        .install_initial_tasks((*manager).clone(), &config)
        .await
    {
        manager.shutdown();
        let _ = process.task_supervisor().shutdown().await;
        let _ = manager
            .close_for_shutdown(GRACEFUL_SHUTDOWN_TIMEOUT, true)
            .await;
        let _ = database.close().await;
        return Err(error.into());
    }
    let reload_service = process.reload_service((*manager).clone());
    let config_path_for_control = process.config_path().map(Path::to_path_buf);
    let control_path = crate::operations::paths::RuntimePaths::resolve().control_socket;
    let status_state = AppState {
        server: ServerState::from_config_near(&config, database.clone(), config_path.as_deref()),
        database: database.clone(),
        runtime: Arc::clone(&manager),
        process: Some(process.clone()),
        body_tasks: BodyTaskTracker::new(),
        admission_fairness: crate::request::AdmissionFairnessLimiter::default(),
        token_rate: crate::request::TokenRateLimiter::default(),
        coordination: process.coordination(),
    };
    let control_server = match crate::operations::control::start(control_path, move |request| {
        let reload_service = reload_service.clone();
        let config_path = config_path_for_control.clone();
        let status_state = status_state.clone();
        async move {
            match request.command.as_str() {
                "read_status" => {
                    let snapshot = health::build_status_snapshot(&status_state).await;
                    return match serde_json::to_value(snapshot) {
                        Ok(payload)
                            if serde_json::to_vec(&payload).is_ok_and(|bytes| {
                                bytes.len() < crate::operations::control::MAX_REQUEST_BYTES - 2048
                            }) =>
                        {
                            crate::operations::control::ControlResponse::with_payload(
                                request.request_id,
                                payload,
                            )
                        }
                        Err(_) => crate::operations::control::ControlResponse::error(
                            request.request_id,
                            "readback",
                            "local status projection failed",
                        ),
                        _ => crate::operations::control::ControlResponse::error(
                            request.request_id,
                            "readback",
                            "status projection exceeds the control-response bound",
                        ),
                    };
                }
                "read_runtime_status" => {
                    let payload = health::runtime_status_value(&status_state).await;
                    let within_bound = serde_json::to_vec(&payload).is_ok_and(|bytes| {
                        bytes.len() < crate::operations::control::MAX_REQUEST_BYTES
                    });
                    return if within_bound {
                        crate::operations::control::ControlResponse::with_payload(
                            request.request_id,
                            payload,
                        )
                    } else {
                        crate::operations::control::ControlResponse::error(
                            request.request_id,
                            "readback",
                            "runtime status projection exceeds the control-response bound",
                        )
                    };
                }
                _ => {}
            }
            let Some(config_path) = config_path else {
                return crate::operations::control::ControlResponse::error(
                    request.request_id,
                    "validation",
                    "config file path is unavailable",
                );
            };
            let result = reload_service
                .reload_path(config_path, request.validated_digest)
                .await;
            crate::operations::control::ControlResponse::from_reload(request.request_id, result)
        }
    })
    .await
    {
        Ok(control_server) => control_server,
        Err(error) => {
            manager.shutdown();
            let _ = process.task_supervisor().shutdown().await;
            let _ = manager
                .close_for_shutdown(GRACEFUL_SHUTDOWN_TIMEOUT, true)
                .await;
            let _ = database.close().await;
            return Err(ServerError::Control(error));
        }
    };
    let pid_path = RuntimePaths::resolve().pid_file;
    if let Err(error) = process::write_pid_atomic(&pid_path, std::process::id() as i32) {
        let _ = control_server.close().await;
        manager.shutdown();
        let _ = process.task_supervisor().shutdown().await;
        let _ = manager
            .close_for_shutdown(GRACEFUL_SHUTDOWN_TIMEOUT, true)
            .await;
        let _ = database.close().await;
        return Err(error.into());
    }
    tracing::info!(address, "Rust development server listening");
    if config.deployment_profile().is_operator_public() {
        let defaults = crate::model_policy::OPERATOR_PUBLIC_MEMBER_DEFAULT_RATE_TIER;
        tracing::info!(
            max_concurrent = defaults.max_concurrent.unwrap_or_default(),
            max_requests_per_minute = defaults.max_requests_per_minute.unwrap_or_default(),
            max_tokens_per_second = defaults.max_tokens_per_second.unwrap_or_default(),
            "operator-public member rate default applies"
        );
    }
    // A declared public capacity posture supplies the admission rates the
    // operator left unset. The notice names the two effective ceilings, so
    // the number is never one only the code knows. It carries no account,
    // credential, or upstream URL.
    if let Some((requests_per_minute_per_principal, global_requests_per_minute)) =
        declared_public_admission_ceilings_near(&config, config_path.as_deref())
    {
        tracing::info!(
            requests_per_minute_per_principal,
            global_requests_per_minute,
            "declared public capacity posture admission ceiling applies"
        );
    }
    let runtime = ServerRuntime::new(process, manager, config).with_control_server(control_server);
    let result = runtime.serve_listener(listener).await.map(|_| ());
    let clear_result = process::clear_pid_if_matches(&pid_path, std::process::id() as i32);
    match (result, clear_result) {
        (Err(error), _) => Err(error),
        (Ok(()), Err(error)) => Err(ServerError::Process(error)),
        (Ok(()), Ok(_)) => Ok(()),
    }
}

/// The effective admission ceilings a declared public capacity posture
/// applies.
///
/// The two integers are what the startup notice names, so the effective
/// ceiling is never a number only the code knows. The function returns
/// `None` for an instance that did not declare a public posture, and it carries
/// no account, credential, or upstream URL.
fn declared_public_admission_ceilings_near(
    config: &Config,
    config_path: Option<&std::path::Path>,
) -> Option<(u32, u32)> {
    let declared = config
        .capacity_near(config_path)
        .ok()
        .is_some_and(|capacity| capacity.is_declared_public());
    if !declared {
        return None;
    }
    let effective =
        crate::request::resolve_effective_policy(&config.admission_fairness, None, true);
    Some((
        effective
            .requests_per_minute_per_principal
            .unwrap_or_default(),
        effective.global_requests_per_minute.unwrap_or_default(),
    ))
}

async fn ensure_start_state(config: &Config) -> Result<(), ServerError> {
    let paths = RuntimePaths::prepare().map_err(process::ProcessError::Path)?;
    if let Some(pid) = process::read_pid(&paths.pid_file)? {
        if process::process_exists(pid) {
            return Err(ServerError::StartupConflict {
                detail: format!("server is already running (PID {pid})"),
            });
        }
        process::clear_stale_pid(&paths.pid_file, Some(pid))?;
    }
    if process::probe_health(&config.server.host, config.server.port).await
        == process::HealthProbe::Healthy
    {
        return Err(ServerError::StartupConflict {
            detail: format!(
                "another process is already serving {}:{}",
                config.server.host, config.server.port
            ),
        });
    }
    if process::probe_control(&paths.control_socket).await == process::ControlProbe::Reachable {
        return Err(ServerError::StartupConflict {
            detail: "the local control socket is already owned".to_owned(),
        });
    }
    Ok(())
}

/// Serve a prepared database on a caller-owned listener.
pub async fn serve_listener(
    config: Config,
    database: db::Database,
    listener: TcpListener,
) -> Result<(), ServerError> {
    validate_server_key(&config)?;
    let access_state = prepare_startup_database(&database).await?;
    if config.resolved_server_api_key().is_none() && access_state == "fresh_uninitialized" {
        let _ = database.close().await;
        return Err(ServerError::StartupConflict {
            detail: "fresh database requires local administrator bootstrap before serving"
                .to_owned(),
        });
    }
    validate_server_access(&config, &access_state)?;
    warn_if_unauthenticated_loopback(&config, &access_state, None);
    warn_if_insecure_web_auth(&config);
    warn_if_reserved_security_settings(&config);
    warn_if_secret_file_permissions(&config, None);
    if let Err(error) = sync_accounts(&config, &database).await {
        let _ = database.close().await;
        return Err(error);
    }
    let process = match ProcessRuntime::new_with_config(database.clone(), &config) {
        Ok(process) => process,
        Err(error) => {
            let _ = database.close().await;
            return Err(error.into());
        }
    };
    if let Err(error) = process.start_coordination(&config).await {
        let _ = database.close().await;
        return Err(ServerError::Cluster {
            detail: error.to_string(),
        });
    }
    if let Err(error) = process.reconcile_startup().await {
        let _ = database.close().await;
        return Err(error.into());
    }
    let prepared = match RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "runtime-config".to_owned(),
        1,
    )
    .await
    {
        Ok(prepared) => prepared,
        Err(error) => {
            let _ = database.close().await;
            return Err(map_generation_error(error));
        }
    };
    let generation = match prepared.transfer() {
        Ok(generation) => generation,
        Err(error) => {
            let _ = prepared.abort().await;
            let _ = database.close().await;
            return Err(ServerError::CandidateTransfer(error.to_string()));
        }
    };
    let manager = Arc::new(RuntimeManager::new(generation));
    if let Err(error) = process
        .install_initial_tasks((*manager).clone(), &config)
        .await
    {
        manager.shutdown();
        let _ = process.task_supervisor().shutdown().await;
        let _ = manager
            .close_for_shutdown(GRACEFUL_SHUTDOWN_TIMEOUT, true)
            .await;
        let _ = database.close().await;
        return Err(ServerError::TaskSetup(error));
    }
    let runtime = ServerRuntime::new(process, manager, config);
    runtime.serve_listener(listener).await.map(|_| ())
}

/// Serve with an explicitly built inference state (test and serve paths).
pub async fn serve_listener_with_inference(
    config: Config,
    database: db::Database,
    client_pool: ProviderClientPool,
    inference: Arc<InferenceState>,
    listener: TcpListener,
) -> Result<(), ServerError> {
    validate_server_key(&config)?;
    // The explicit-inference path is a compatibility serve path, but it must
    // still refuse the same deployment and capacity configurations the
    // generation factory refuses before any database or task effect.
    config
        .deployment
        .resolve(&config)
        .map_err(|error| ServerError::Generation(GenerationBuildError::Config(error)))?;
    config
        .capacity()
        .map_err(|error| ServerError::Generation(GenerationBuildError::Config(error)))?;
    // A paid generation must be able to deliver: every settlement it wrote
    // would otherwise be permanently pending. The factory path already fails
    // closed, so this compatibility path must not publish a degraded
    // generation.
    if config.deployment_profile() == crate::deployment::DeploymentProfile::PublicPaid {
        crate::billing::delivery::BillingDeliveryClient::new(&config.billing)
            .map_err(|_| ServerError::Generation(GenerationBuildError::BillingDeliveryClient))?;
    }
    let access_state = prepare_startup_database(&database).await?;
    validate_server_access(&config, &access_state)?;
    warn_if_unauthenticated_loopback(&config, &access_state, None);
    warn_if_insecure_web_auth(&config);
    warn_if_reserved_security_settings(&config);
    warn_if_secret_file_permissions(&config, None);
    let process = match ProcessRuntime::new_with_config(database.clone(), &config) {
        Ok(process) => process,
        Err(error) => {
            let _ = database.close().await;
            return Err(error.into());
        }
    };
    if let Err(error) = process.start_coordination(&config).await {
        let _ = database.close().await;
        return Err(ServerError::Cluster {
            detail: error.to_string(),
        });
    }
    let public_site = Arc::new(
        crate::public_site::resolve(&config, config.deployment_profile())
            .map_err(|error| ServerError::Generation(error.into()))?,
    );
    let manager = Arc::new(RuntimeManager::new(RuntimeGeneration::from_inference(
        1,
        config.clone(),
        "runtime-config".to_owned(),
        inference,
        client_pool,
        public_site,
    )));
    if let Err(error) = process
        .install_initial_tasks((*manager).clone(), &config)
        .await
    {
        manager.shutdown();
        let _ = process.task_supervisor().shutdown().await;
        let _ = manager
            .close_for_shutdown(GRACEFUL_SHUTDOWN_TIMEOUT, true)
            .await;
        let _ = database.close().await;
        return Err(ServerError::TaskSetup(error));
    }
    let runtime = ServerRuntime::new(process, manager, config);
    runtime.serve_listener(listener).await.map(|_| ())
}

/// Build the testable Axum application for an already-open database.
pub fn build_router(state: AppState) -> Router {
    let dashboard = state.server.dashboard_enabled;
    // The public surface is mounted only under an operator-public profile. A
    // closed profile serves no public path at all, exactly as any unknown
    // path is served today.
    let public_site = state.server.deployment_profile.is_operator_public();
    // Each public intake arm has a restart-resolved mount predicate. The
    // shared service is constructed for either arm, but invite-only instances
    // must not accidentally expose open registration.
    let registration = public_site && state.server.registration_enabled();
    let invitations = public_site && state.server.invitations_enabled();
    let mut router = Router::new()
        .route("/v1/healthz", get(healthz))
        .route("/v1/readyz", get(readyz))
        .route("/v1/models", get(models_api))
        .route("/api/integrations/v1/profile", get(integration_profile))
        .route("/api/stats/runtime", get(runtime_status))
        .route("/api/stats/update", get(update_status))
        .route("/api/status", get(status_api))
        .route("/api/user-budget", get(user_budget_api))
        .route("/api/admin/audit/export", get(audit_export))
        .route("/v1/chat/completions", post(chat_completions))
        .route(
            "/v1/embeddings",
            post(embeddings).layer(axum::extract::DefaultBodyLimit::max(
                crate::request::embeddings::MAX_EMBEDDING_BODY_BYTES,
            )),
        )
        .route("/v1/messages", post(messages))
        .route("/v1/responses", post(responses))
        .route("/v1/responses/compact", post(responses_compact))
        .route("/static/dashboard.css", get(static_css))
        .route("/static/dashboard.js", get(static_js))
        .route("/static/chart.js", get(static_chart_js))
        .route("/static/favicon.svg", get(static_favicon))
        .route("/static/theme.css", get(theme_css));

    // The operator's billing service is a machine caller, mounted only when a
    // credential for it is configured and bounded before the handler sees a
    // byte. It is deliberately outside every profile-conditional block: an
    // instance that pays for requests needs it whether or not it serves a
    // dashboard. An unconfigured instance never mounts the path.
    if state.server.grants_mounted() {
        // Registered as a literal because the route topology census reads this
        // call site; `payments::GRANT_PATH` is the same string and the guard in
        // `middleware.rs` uses it. The unit test beside that constant asserts the
        // two cannot drift.
        router = router.route(
            "/payments/credit",
            post(credit_grant).layer(axum::extract::DefaultBodyLimit::max(
                crate::billing::payments::GRANT_PAYLOAD_MAX,
            )),
        );
    }

    router = router
        .route("/login", get(login_page).post(login_submit))
        .route("/account", get(account_page))
        .route("/account/landing", get(member_landing_page))
        .route("/account/password", post(password_change))
        .route("/my-account", get(my_account_page))
        .route("/my-account/models", get(my_models_page))
        .route("/my-account/clients", get(client_configuration_page))
        .route("/my-account/clients/{target}", get(client_target_page))
        .route("/my-account/requests", get(member_request_log_page))
        // Personal upstream self-service belongs to the member surface, which
        // exists whether or not the operator console is enabled.
        .route("/my-account/upstreams", post(add_member_upstream))
        .route("/my-account/upstreams/remove", post(remove_member_upstream))
        .route("/account/tokens", post(create_personal_token))
        .route("/account/tokens/revoke", post(revoke_personal_token))
        .route("/usage", get(usage_page))
        .route("/logout", post(logout_submit));

    // The member money surfaces exist only where a ledger funds admission.
    // Mounting them otherwise would advertise a control that cannot do
    // anything, so an instance with accounting off answers 404 exactly as it
    // does for any path it does not serve.
    if state.server.accounting_enabled() {
        router = router
            .route("/account/billing/overflow", post(set_member_overflow))
            .route(
                "/account/billing/spend-order",
                post(set_member_spend_preference),
            )
            .route("/account/billing/topup", post(member_topup_checkout))
            .route("/account/billing/plan", post(member_plan_checkout))
            .route("/account/billing/consent", post(member_consent_submit))
            .route("/account/billing/auto-topup", post(member_auto_topup));
    }

    if public_site {
        router = router
            .route("/site", get(site_landing))
            .route("/site/stats", get(site_stats))
            .route("/site/models", get(site_models))
            .route("/site/models/compare", get(site_model_compare))
            .route("/site/models/{model_id}", get(site_model))
            .route("/site/pricing", get(site_pricing))
            .route("/site/about", get(site_about))
            .route("/site/faq", get(site_faq))
            .route("/site/terms", get(site_terms))
            .route("/site/privacy", get(site_privacy))
            .route("/site/quickstart", get(site_quickstart))
            .route("/site/docs", get(site_docs_index))
            .route("/site/docs/quickstart", get(site_docs_quickstart))
            .route("/site/docs/api", get(site_docs_api))
            .route("/site/docs/clients", get(site_docs_clients))
            .route("/site/docs/models", get(site_docs_models))
            .route("/site/docs/limits", get(site_docs_limits))
            .route("/site/docs/troubleshooting", get(site_docs_troubleshooting))
            // The operator's own Markdown pages. The namespace is bounded to
            // exactly one slug-shaped segment, so a path under it that names
            // no page answers the same not-found page as any other unknown
            // path.
            .route("/site/pages/{slug}", get(site_markdown_page))
            .route("/site/static/logo/{digest}", get(site_logo))
            .route("/site/static/favicon/{digest}", get(site_favicon))
            // The two discovery documents are code-owned and describe what
            // this instance publishes. They are mounted with the surface they
            // describe, so a closed profile serves neither.
            .route("/site/robots.txt", get(site_robots))
            .route("/site/sitemap.xml", get(site_sitemap))
            // The member's support surface belongs to the public product, so
            // it is mounted with it: a closed instance mounts no support
            // route and its console member surface stays unchanged.
            .route("/my-account/support", get(member_support_page));
    }

    if registration {
        router = router
            .route(
                "/site/register",
                get(site_register_page).post(site_register_submit),
            )
            .route(
                "/site/register/resend",
                get(site_resend_page).post(site_resend_submit),
            )
            .route("/site/verify", get(site_verify))
            .route(
                "/site/recover",
                get(site_recover_page).post(site_recover_submit),
            )
            .route("/site/reset", get(site_reset_page).post(site_reset_submit));
    }

    if invitations {
        router = router.route(
            "/site/invite",
            get(site_invite_page).post(site_invite_submit),
        );
    }

    if dashboard {
        router = router
            .route("/accounts", get(accounts_page))
            .route("/models", get(models_page))
            .route("/models/{*model_id}", get(model_detail_page))
            // The operator's own facts about a model. The write goes through
            // the same service the command line uses.
            .route("/admin/models/facts", post(set_model_facts))
            .route("/latency", get(latency_page))
            .route("/events", get(events_page))
            .route("/timeseries", get(timeseries_page))
            .route("/bandwidth", get(bandwidth_page))
            .route("/pings", get(pings_page))
            .route("/reliability", get(reliability_page))
            .route("/routing", get(routing_page))
            .route("/routing/policy", get(routing_policy_page))
            .route("/traces", get(traces_page))
            .route("/runtime", get(runtime_page))
            .route("/cache", get(cache_page))
            .route("/users", get(users_page))
            .route("/profiles", get(profiles_page))
            .route("/admin/audit", get(audit_page))
            .route("/admin/billing", get(billing_page))
            .route("/admin/billing/tariff", post(set_billing_tariff))
            .route(
                "/admin/billing/settlements/{settlement_id}/retry",
                post(retry_billing_settlement),
            )
            .route("/admin/billing/grant", post(grant_account_allowance))
            .route("/admin/billing/adjustment", post(adjust_account_balance))
            .route(
                "/admin/billing/topup/reenable",
                post(reenable_account_topup),
            )
            .route(
                "/admin/registration",
                get(registration_page).post(set_registration_settings),
            )
            .route("/admin/invitations", get(invitations_page))
            .route("/admin/invitations/create", post(create_invitation))
            .route("/admin/invitations/revoke", post(revoke_invitation))
            .route("/admin/site", get(site_editor_page))
            .route("/admin/site/state", post(set_public_site_state))
            .route("/admin/site/page", post(set_public_site_page))
            // The operator's declared public model offering: the editor and
            // its mutations. Publication is a description of what the instance
            // offers, and it grants no access.
            .route(
                "/admin/site/offering",
                get(offering_page).post(set_offering),
            )
            // The operator's own Markdown pages: a list, one editor, and the
            // three writes that create, change, and withdraw a page.
            .route("/admin/site/pages", get(site_pages_page))
            .route("/admin/site/pages/edit", get(site_page_editor))
            .route("/admin/site/pages/save", post(save_markdown_page))
            .route("/admin/site/pages/delete", post(remove_markdown_page))
            .route("/admin/site/pages/preview", post(preview_markdown_page))
            .route("/admin/plans/create", post(create_plan))
            .route("/admin/plans/update", post(update_plan))
            .route("/admin/plans/listing", post(set_plan_public_listing))
            .route("/admin/routing/mode", post(set_routing_mode))
            .route(
                "/admin/routing/model-policy",
                post(set_routing_model_policy),
            )
            .route(
                "/admin/routing/model-policy/remove",
                post(remove_routing_model_policy),
            )
            .route("/admin/routing/metadata", post(set_routing_metadata))
            .route(
                "/admin/routing/metadata/remove",
                post(remove_routing_metadata),
            )
            .route("/admin/routing/capacity", post(set_routing_capacity))
            .route(
                "/admin/routing/capacity/remove",
                post(remove_routing_capacity),
            )
            .route("/admin/users/create", post(create_user))
            .route("/admin/users/state", post(set_user_state))
            .route("/admin/users/password", post(reset_user_password))
            .route("/admin/users/token", post(issue_admin_token))
            .route("/admin/users/revoke-tokens", post(revoke_user_tokens))
            .route("/admin/users/profile", post(assign_user_profile))
            .route("/admin/users/override", post(set_user_override))
            .route("/admin/users/override/remove", post(remove_user_override))
            .route("/admin/users/budget", post(set_user_budget))
            .route("/admin/plans", get(plans_page))
            .route("/admin/users/plan", post(assign_user_plan))
            .route("/admin/users/plan/remove", post(unassign_user_plan))
            .route("/admin/users/upstream/default", post(set_upstream_default))
            .route("/admin/users/upstream/grant", post(set_upstream_grant))
            .route("/admin/users/upstream/add", post(add_upstream_account))
            .route(
                "/admin/users/upstream/remove",
                post(remove_upstream_account),
            )
            .route("/admin/budget/instance", post(set_instance_budget))
            .route(
                "/admin/budget/instance/remove",
                post(remove_instance_budget),
            )
            .route("/admin/profiles/create", post(create_profile))
            .route("/admin/profiles/default", post(set_default_member_profile))
            .route("/admin/profiles/prepaid", post(set_prepaid_profile))
            .route("/admin/profiles/update", post(update_profile))
            .route("/admin/profiles/delete", post(delete_profile))
            .route("/admin/profiles/rule", post(set_profile_rule))
            .route("/admin/profiles/rule/remove", post(remove_profile_rule))
            .route("/admin/profiles/prefer", post(set_profile_preference))
            .route("/api/stats/summary", get(summary))
            .route("/api/stats/transcoding", get(stats_transcoding))
            .route(
                "/api/stats/cache-observability",
                get(stats_cache_observability),
            )
            .route(
                "/api/stats/canonical-request-segmentation",
                get(stats_request_segmentation),
            )
            .route("/api/stats/cache-stability", get(stats_cache_stability))
            .route("/api/stats/request-shaping", get(stats_request_shaping))
            .route("/api/timeseries", get(timeseries_api))
            .route("/api/timeseries/grouped", get(grouped_timeseries_api));
    }

    // The front door. Under an operator-public profile the apex answers with
    // the public site for a visitor who is not a signed-in operator, and with
    // the console for one who is. A closed profile keeps the console at the
    // apex and mounts no public front door, so the two branches stay
    // mutually exclusive and the apex is mounted exactly once.
    if public_site {
        router = router.route("/", get(site_front_door));
    } else if dashboard {
        router = router.route("/", get(overview));
    }

    router
        .layer(from_fn_with_state(state.clone(), admit_inference_body))
        .layer(from_fn_with_state(state.clone(), authenticate))
        .layer(axum::middleware::from_fn(finish_empty_transport_body))
        .with_state(state)
}

async fn shutdown_signal(handle: ServerRuntimeHandle) -> Result<(), SignalError> {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .map_err(|error| SignalError::Sigterm(error.to_string()))?;
        tokio::select! {
            result = ctrl_c => {
                result.map_err(|error| SignalError::CtrlC(error.to_string()))?;
                handle.request_shutdown(ShutdownReason::CtrlC);
            },
            _ = terminate.recv() => {
                handle.request_shutdown(ShutdownReason::Sigterm);
            },
        }
    }
    #[cfg(not(unix))]
    {
        ctrl_c
            .await
            .map_err(|error| SignalError::CtrlC(error.to_string()))?;
        handle.request_shutdown(ShutdownReason::CtrlC);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{middleware::is_inference_path, middleware::requires_auth, *};
    /// A configuration whose capacity posture is the named value.
    ///
    /// The posture is an independent axis, so the deployment profile stays
    /// `local` and the public prerequisites are exercised without the
    /// operator-public profile's own prerequisites. Enabled direct-route
    /// accounts share one physical direct pool, so the provider's
    /// `max_connections` of sixty-four reaches the physical fan-in a declared
    /// public posture requires.
    fn capacity_config(posture: &str) -> Config {
        let mut config = Config::default();
        config.deployment.capacity = posture.to_owned();
        config.admission_fairness.global_requests_per_minute = Some(600_000);
        let mut provider = crate::config::ProviderConfig {
            id: "provider".to_owned(),
            base_url: "http://127.0.0.1:1/v1".to_owned(),
            protocols: vec!["openai".to_owned()],
            max_connections: 64,
            pool_timeout_s: 10.0,
            ..Default::default()
        };
        for name in ["account-a", "account-b"] {
            provider.accounts.push(crate::config::AccountConfig {
                name: name.to_owned(),
                enabled: true,
                ..Default::default()
            });
        }
        config.providers.insert("provider".to_owned(), provider);
        config
    }

    #[test]
    fn startup_database_config_does_not_prepare_an_inert_postgres_sqlite_path() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let blocker = directory.path().join("blocked-parent");
        std::fs::write(&blocker, b"not a directory").expect("blocker writes");
        let inert = blocker.join("inert.sqlite3");

        let mut config = Config::default();
        config.database.backend = crate::config::DatabaseBackend::Postgres;
        config.database.url_env = Some("EGGPOOL_TEST_STARTUP_URL".to_owned());
        config.database.path = inert.display().to_string();
        let database_config = startup_database_config(&config, None)
            .expect("PostgreSQL startup must not prepare the inert SQLite path");
        assert_eq!(
            database_config.url_env.as_deref(),
            Some("EGGPOOL_TEST_STARTUP_URL")
        );
        assert_eq!(database_config.path, inert.display().to_string());

        config.database.backend = crate::config::DatabaseBackend::Sqlite;
        let nested = directory.path().join("nested/usage.sqlite3");
        config.database.path = nested.display().to_string();
        let database_config =
            startup_database_config(&config, None).expect("SQLite startup prepares its parent");
        assert!(
            nested.parent().expect("parent").is_dir(),
            "SQLite startup creates the missing parent directory"
        );
        assert_eq!(database_config.path, nested.display().to_string());
    }

    #[test]
    fn a_declared_public_posture_names_both_effective_admission_ceilings() {
        assert_eq!(
            declared_public_admission_ceilings_near(&capacity_config("public"), None),
            Some((120, 600_000)),
            "the unset per-principal half is the code-owned default"
        );

        let mut configured = capacity_config("public");
        configured
            .admission_fairness
            .requests_per_minute_per_principal = Some(45);
        assert_eq!(
            declared_public_admission_ceilings_near(&configured, None),
            Some((45, 600_000)),
            "a configured rate is the one in force"
        );

        assert_eq!(
            declared_public_admission_ceilings_near(&capacity_config("local"), None),
            None,
            "an instance without a declared public posture states no ceiling"
        );
    }

    #[test]
    fn the_startup_notice_reads_the_posture_the_generation_carries() {
        // The generation resolves the posture through the same accessor the
        // notice reads, so the notice cannot name a posture the published
        // generation does not carry, and the notice and the request path
        // resolve one policy rather than two.
        let config = capacity_config("public");
        let projected = config.capacity().expect("the posture resolves");
        assert!(
            projected.is_declared_public(),
            "the generation carries the declared posture the notice names"
        );
        let effective = crate::request::resolve_effective_policy(
            &config.admission_fairness,
            None,
            projected.is_declared_public(),
        );
        assert_eq!(
            declared_public_admission_ceilings_near(&config, None),
            Some((
                effective
                    .requests_per_minute_per_principal
                    .unwrap_or_default(),
                effective.global_requests_per_minute.unwrap_or_default(),
            )),
            "the notice names the ceilings the request path enforces"
        );
    }

    #[test]
    fn eggserve_policy_defaults_remain_eggserve_owned() {
        let config = eggserve_runtime_config().expect("valid runtime config");
        assert_eq!(config.body_read_timeout, Duration::from_secs(5 * 60));
        assert_eq!(config.handler_timeout, Duration::from_secs(24 * 60 * 60));
        assert_eq!(
            config.http1_request_target_mode,
            eggserve_server::Http1RequestTargetMode::OriginOnly
        );
        assert_eq!(
            config.policy_ownership,
            eggserve_server::H1PolicyOwnership::eggserve_owned()
        );
        assert_eq!(
            config.admission_ownership,
            eggserve_server::AdmissionOwnership::eggserve_owned()
        );
    }

    fn state_with_dashboard(public: bool) -> ServerState {
        ServerState {
            api_key: Some("test-server-key-12345678".to_owned()),
            deployment_profile: DeploymentProfile::Local,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: public,
            dashboard_theme: "default".to_owned(),
            dashboard_refresh_interval_s: 60,
            configured_server_threads: 1,
            database_path: ":memory:".to_owned(),
            trusted_proxy_ips: Vec::new(),
            allow_insecure_web_auth: false,
            started_at: Instant::now(),
            self_service: None,
            registration_enabled: false,
            invitations_enabled: false,
            public_origin: None,
        }
    }

    #[test]
    fn public_dashboard_exempts_pages_and_data_but_not_sensitive_routes() {
        let public = state_with_dashboard(true);
        for path in [
            "/",
            "/accounts",
            "/models",
            "/latency",
            "/runtime",
            "/api/stats/summary",
            "/api/stats/transcoding",
            "/static/dashboard.css",
            "/v1/healthz",
            "/v1/readyz",
        ] {
            assert!(
                !requires_auth(path, &http::Method::GET, &public),
                "{path} is public"
            );
        }
        for path in [
            "/v1/models",
            "/v1/chat/completions",
            "/v1/messages",
            "/v1/responses",
            "/v1/responses/compact",
            "/api/admin/audit/export",
            "/api/integrations/v1/profile",
            "/api/user-budget",
            "/api/stats/runtime",
            "/api/stats/update",
            "/api/status",
        ] {
            assert!(
                requires_auth(path, &http::Method::GET, &public),
                "{path} stays authenticated"
            );
        }
    }

    #[test]
    fn private_dashboard_restores_auth_on_pages_and_data() {
        let private = state_with_dashboard(false);
        for path in [
            "/",
            "/accounts",
            "/models",
            "/api/stats/summary",
            "/api/stats/transcoding",
        ] {
            assert!(
                requires_auth(path, &http::Method::GET, &private),
                "{path} requires a key"
            );
        }
        for path in ["/static/dashboard.css", "/v1/healthz", "/v1/readyz"] {
            assert!(
                !requires_auth(path, &http::Method::GET, &private),
                "{path} stays exempt"
            );
        }
        for path in [
            "/v1/models",
            "/api/integrations/v1/profile",
            "/api/user-budget",
            "/api/stats/runtime",
            "/api/stats/update",
            "/api/status",
        ] {
            assert!(
                requires_auth(path, &http::Method::GET, &private),
                "{path} stays authenticated"
            );
        }
    }

    #[test]
    fn inference_path_classification_covers_all_public_inference_routes() {
        for path in [
            "/v1/chat/completions",
            "/v1/embeddings",
            "/v1/messages",
            "/v1/responses",
            "/v1/responses/compact",
        ] {
            assert!(
                is_inference_path(path),
                "{path} requires generation admission"
            );
        }
        for path in [
            "/v1/models",
            "/v1/healthz",
            "/v1/readyz",
            "/api/status",
            "/api/stats/runtime",
            "/api/integrations/v1/profile",
        ] {
            assert!(
                !is_inference_path(path),
                "{path} must not take body admission"
            );
        }
    }

    #[test]
    fn reserved_setting_warning_names_the_key_without_values() {
        let warning = reserved_setting_warning_text("security.allowed_hosts");
        assert!(warning.contains("security.allowed_hosts"));
        assert!(warning.contains("no runtime effect"));
        assert!(warning.contains("operator-managed proxy"));
        assert!(!warning.contains("example.test"));
    }

    #[cfg(unix)]
    #[test]
    fn secret_file_permission_warnings_use_symlink_metadata_and_owner_modes() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let directory = tempfile::tempdir().expect("tempdir");
        let config_path = directory.path().join("config.toml");
        std::fs::write(&config_path, "not read by permission check").expect("write config");

        for (mode, expected) in [(0o600, false), (0o640, true), (0o644, true)] {
            std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(mode))
                .expect("set mode");
            assert_eq!(
                secret_file_permission_warning(&config_path, "configuration").is_some(),
                expected,
                "mode {mode:o}"
            );
        }
        assert!(
            secret_file_permission_warning(&directory.path().join("missing"), "config").is_none()
        );

        let target = directory.path().join("private-env");
        std::fs::write(&target, "SENTINEL_DO_NOT_READ=secret").expect("write env");
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600))
            .expect("secure target");
        let link = directory.path().join("env-link");
        symlink(&target, &link).expect("create symlink");
        assert!(secret_file_permission_warning(&link, "environment").is_some());

        std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o644))
            .expect("make config broadly accessible");
        let config_warnings = secret_file_permission_warnings(true, Some(&config_path), None);
        assert_eq!(config_warnings.len(), 1);
        assert!(config_warnings[0].contains("chmod 600"));
        assert!(!config_warnings[0].contains("SENTINEL_DO_NOT_READ"));
        assert!(secret_file_permission_warnings(false, Some(&config_path), None).is_empty());

        let env_warnings = secret_file_permission_warnings(false, None, Some(&config_path));
        assert_eq!(env_warnings.len(), 1);
        assert!(env_warnings[0].contains("environment file"));
    }

    fn startup_test_config(path: &std::path::Path) -> Config {
        let mut config = Config::default();
        config.server.host = "127.0.0.1".to_owned();
        config.server.api_key_env = "EGGPOOL_STARTUP_TEST_API_KEY_ABSENT_6F1D".to_owned();
        config.database.path = path.to_string_lossy().into_owned();
        config
    }

    async fn startup_test_database(path: &std::path::Path) -> db::Database {
        db::Database::open(db::DatabaseConfig {
            path: path.to_string_lossy().into_owned(),
            ..db::DatabaseConfig::default()
        })
        .await
        .expect("test database opens")
    }

    #[tokio::test]
    async fn server_state_reads_the_api_key_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let config_path = directory.path().join("config.toml");
        let database_path = directory.path().join("state.sqlite3");
        let env_name = format!("EGGPOOL_CYCLE17_SERVER_STATE_{}", std::process::id());
        std::fs::write(
            directory.path().join(".env"),
            format!("{env_name}=server-state-file-key\n"),
        )
        .expect("env file writes");
        let database = startup_test_database(&database_path).await;
        let mut config = Config::default();
        config.server.api_key_env = env_name;
        let state = ServerState::from_config_near(&config, database.clone(), Some(&config_path));
        assert_eq!(state.api_key.as_deref(), Some("server-state-file-key"));
        let unresolved = ServerState::from_config(&config, database.clone());
        assert_eq!(unresolved.api_key, None);
        database.close().await.expect("test database closes");
    }

    async fn seed_version_ahead(path: &std::path::Path) {
        let database = startup_test_database(path).await;
        database
            .call(|connection| {
                connection.execute_batch(
                    "CREATE TABLE _migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL)",
                )?;
                connection.execute(
                    "INSERT INTO _migrations (version, name) VALUES (?1, ?2)",
                    (999_i64, "future_migration"),
                )?;
                Ok(())
            })
            .await
            .expect("future migration row is seeded");
        database.close().await.expect("seed database closes");
    }

    async fn assert_version_ahead_is_only_persisted_effect(path: &std::path::Path) {
        let database = startup_test_database(path).await;
        let (future_rows, other_tables, lease_rows) = database
            .call(|connection| {
                let future_rows = connection.query_row(
                    "SELECT COUNT(*) FROM _migrations WHERE version = 999",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                let other_tables = connection.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name <> '_migrations'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                let lease_table = connection.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'coordination_leases'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                let lease_rows = if lease_table == 0 {
                    0
                } else {
                    connection.query_row(
                        "SELECT COUNT(*) FROM coordination_leases",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?
                };
                Ok((future_rows, other_tables, lease_rows))
            })
            .await
            .expect("failed startup database remains readable");
        assert_eq!(future_rows, 1, "future-version fixture remains intact");
        assert_eq!(other_tables, 0, "no migration or task schema was applied");
        assert_eq!(lease_rows, 0, "no coordination lease row was created");
        database.close().await.expect("inspection database closes");
    }

    fn is_version_ahead(error: &ServerError) -> bool {
        matches!(
            error,
            ServerError::Database(db::DatabaseError::UnknownMigration { version: 999 })
        )
    }

    fn empty_startup_inference(
        database: &db::Database,
        config: &Config,
    ) -> (ProviderClientPool, Arc<InferenceState>) {
        use std::collections::{BTreeMap, BTreeSet};

        use crate::{
            accounts::{AccountRegistry, CredentialStore},
            catalog::ModelCatalogCache,
            coordinator::{
                AttemptBuilder, DurableFinalizer, FinalizationSupervisor, FiniteCoordinator,
                PublicationService, RetryPolicy, StreamingCoordinator, WireResolver,
                WireResolverConfig,
            },
            quota::QuotaEstimator,
            routing::{EligibilityPolicy, RoutingRouter},
            wire::WireRuntime,
        };

        let registry = AccountRegistry::from_config(config, &[], &CredentialStore::default())
            .expect("empty account registry");
        let router = RoutingRouter::new(
            registry,
            ModelCatalogCache::default(),
            QuotaEstimator::new(Vec::<crate::quota::AccountQuota>::new()),
            None,
            EligibilityPolicy::default(),
        );
        let clients = ProviderClientPool::new();
        let wire = WireRuntime::embedded().expect("embedded wire runtime");
        let attempts = AttemptBuilder::new(clients.clone(), wire.clone());
        let publication = PublicationService::new(database.clone());
        let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(database.clone()));
        let retry_policy = RetryPolicy::default();
        let finite = FiniteCoordinator::new(
            router.clone(),
            publication.clone(),
            attempts.clone(),
            wire.clone(),
            WireResolver::new(WireResolverConfig::default()),
            BTreeMap::new(),
            config.providers.clone(),
            CredentialStore::default(),
            supervisor.clone(),
            retry_policy,
        );
        let streaming = StreamingCoordinator::new(
            router.clone(),
            publication,
            attempts,
            wire,
            WireResolver::new(WireResolverConfig::default()),
            BTreeMap::new(),
            config.providers.clone(),
            CredentialStore::default(),
            supervisor,
            retry_policy,
        );
        let inference = InferenceState::from_parts(
            finite,
            streaming,
            config
                .compile_model_router_registry()
                .expect("empty model router registry"),
            Arc::new(crate::model_router::ModelRouterAffinity::default()),
            BTreeSet::new(),
            config.server.max_request_body_bytes as usize,
            router,
        );
        (clients, Arc::new(inference))
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn run_with_digest_migrates_before_attempting_listener_bind() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database_path = directory.path().join("future.sqlite3");
        seed_version_ahead(&database_path).await;

        // The health preflight reaches this non-server listener, which stays
        // bound until startup returns. A bind-before-migrate regression would
        // report a bind error instead of the migration refusal.
        let occupied = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("test listener binds");
        let address = occupied.local_addr().expect("test listener address");
        let (probe_seen_tx, probe_seen_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let occupied_task = tokio::spawn(async move {
            let (stream, _) = occupied.accept().await.expect("health probe connects");
            drop(stream);
            let _ = probe_seen_tx.send(());
            let _ = release_rx.await;
            drop(occupied);
        });

        let mut config = startup_test_config(&database_path);
        config.server.port = address.port();
        let startup = tokio::spawn(run_with_digest(
            config,
            "startup-ordering-test".to_owned(),
            None,
        ));
        tokio::time::timeout(std::time::Duration::from_secs(5), probe_seen_rx)
            .await
            .expect("start-state probe reaches the occupied port")
            .expect("probe notification arrives");
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), startup)
            .await
            .expect("startup completes")
            .expect("startup task joins");
        assert!(
            result.as_ref().is_err_and(is_version_ahead),
            "migration refusal must win over an occupied listener port: {result:?}"
        );

        let _ = release_tx.send(());
        occupied_task.await.expect("occupied listener task joins");
        let rebound = TcpListener::bind(address)
            .await
            .expect("failed startup leaves no listener bound");
        drop(rebound);
        assert_version_ahead_is_only_persisted_effect(&database_path).await;
    }

    #[tokio::test]
    async fn prepared_listener_entry_points_refuse_version_ahead_before_runtime_effects() {
        let directory = tempfile::tempdir().expect("temporary directory");

        let listener_path = directory.path().join("listener.sqlite3");
        seed_version_ahead(&listener_path).await;
        let database = startup_test_database(&listener_path).await;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener binds");
        let address = listener.local_addr().expect("listener address");
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            serve_listener(startup_test_config(&listener_path), database, listener),
        )
        .await
        .expect("listener startup completes");
        assert!(
            result.as_ref().is_err_and(is_version_ahead),
            "serve_listener returns the migration refusal: {result:?}"
        );
        let rebound = TcpListener::bind(address)
            .await
            .expect("serve_listener leaves no listener bound");
        drop(rebound);
        assert_version_ahead_is_only_persisted_effect(&listener_path).await;

        let inference_path = directory.path().join("inference.sqlite3");
        seed_version_ahead(&inference_path).await;
        let database = startup_test_database(&inference_path).await;
        let config = startup_test_config(&inference_path);
        let (client_pool, inference) = empty_startup_inference(&database, &config);
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("inference listener binds");
        let address = listener.local_addr().expect("inference listener address");
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            serve_listener_with_inference(config, database, client_pool, inference, listener),
        )
        .await
        .expect("inference startup completes");
        assert!(
            result.as_ref().is_err_and(is_version_ahead),
            "serve_listener_with_inference returns the migration refusal: {result:?}"
        );
        let rebound = TcpListener::bind(address)
            .await
            .expect("serve_listener_with_inference leaves no listener bound");
        drop(rebound);
        assert_version_ahead_is_only_persisted_effect(&inference_path).await;
    }

    #[tokio::test]
    async fn embedded_serve_refuses_deployment_and_capacity_prerequisites_before_starting() {
        let directory = tempfile::tempdir().expect("temporary directory");
        for (name, profile, capacity) in [
            (
                "deployment",
                crate::deployment::DeploymentProfile::PublicInvited.as_str(),
                "inherit",
            ),
            ("capacity", "local", "public"),
        ] {
            let path = directory.path().join(format!("{name}.sqlite3"));
            let database = startup_test_database(&path).await;
            let mut config = startup_test_config(&path);
            config.deployment.profile = profile.to_owned();
            config.deployment.capacity = capacity.to_owned();
            let (client_pool, inference) = empty_startup_inference(&database, &config);
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .expect("inference listener binds");
            let address = listener.local_addr().expect("inference listener address");
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                serve_listener_with_inference(config, database, client_pool, inference, listener),
            )
            .await
            .expect("inference startup returns");
            let error = result.expect_err("invalid deployment or capacity fails closed");
            assert!(
                matches!(
                    error,
                    ServerError::Generation(GenerationBuildError::Config(_))
                ),
                "{name}: {error:?}"
            );
            let rebound = TcpListener::bind(address)
                .await
                .expect("failed startup leaves the listener unserved");
            drop(rebound);
        }
    }

    async fn assert_fresh_database_migrated(path: &std::path::Path) {
        let database = startup_test_database(path).await;
        let state = crate::identity::access_state(&database)
            .await
            .expect("fresh access state reads");
        let applied = database
            .call(|connection| {
                connection.query_row("SELECT COUNT(*) FROM _migrations", [], |row| {
                    row.get::<_, i64>(0)
                })
            })
            .await
            .expect("migration ledger reads");
        assert_eq!(state, "fresh_uninitialized");
        assert_eq!(applied as usize, db::MigrationRunner::migrations().len());
        database.close().await.expect("fresh database closes");
    }

    #[tokio::test]
    async fn every_entry_path_migrates_before_fresh_access_refusal() {
        let directory = tempfile::tempdir().expect("temporary directory");

        let run_path = directory.path().join("run-fresh.sqlite3");
        let available = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("run test port binds");
        let address = available.local_addr().expect("run test address");
        drop(available);
        let mut config = startup_test_config(&run_path);
        config.server.port = address.port();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            run_with_digest(config, "startup-success-test".to_owned(), None),
        )
        .await
        .expect("run_with_digest reaches the fresh access gate");
        assert!(
            matches!(result, Err(ServerError::StartupConflict { .. })),
            "run_with_digest should reject only after successful migration: {result:?}"
        );
        let rebound = TcpListener::bind(address)
            .await
            .expect("run_with_digest leaves no listener after access refusal");
        drop(rebound);
        assert_fresh_database_migrated(&run_path).await;

        let listener_path = directory.path().join("listener-fresh.sqlite3");
        let database = startup_test_database(&listener_path).await;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener binds");
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            serve_listener(startup_test_config(&listener_path), database, listener),
        )
        .await
        .expect("serve_listener reaches the fresh access gate");
        assert!(
            matches!(result, Err(ServerError::StartupConflict { .. })),
            "serve_listener should reject only after successful migration: {result:?}"
        );
        assert_fresh_database_migrated(&listener_path).await;

        let inference_path = directory.path().join("inference-fresh.sqlite3");
        let database = startup_test_database(&inference_path).await;
        let config = startup_test_config(&inference_path);
        let (client_pool, inference) = empty_startup_inference(&database, &config);
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("inference listener binds");
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            serve_listener_with_inference(config, database, client_pool, inference, listener),
        )
        .await
        .expect("serve_listener_with_inference reaches the access gate");
        assert!(
            matches!(result, Err(ServerError::StartupConflict { .. })),
            "serve_listener_with_inference should reject only after successful migration: {result:?}"
        );
        assert_fresh_database_migrated(&inference_path).await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn shutdown_flushes_metrics_that_draining_body_tasks_record_late() {
        let directory = tempfile::tempdir().expect("temporary state directory");
        let path = directory.path().join("shutdown-metrics.sqlite3");
        let path_string = path.to_string_lossy().into_owned();
        let database = db::Database::open(db::DatabaseConfig {
            path: path_string.clone(),
            ..db::DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        db::MigrationRunner::new(&database)
            .run()
            .await
            .expect("migrations run");
        let mut config = Config::default();
        config.server.api_key = Some("test-key-transport".into());
        config.models.startup_refresh = false;
        let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
        let candidate = RuntimeGenerationFactory::prepare(
            &process,
            config.clone(),
            "shutdown-metrics".to_owned(),
            1,
        )
        .await
        .expect("initial generation prepares");
        let manager = Arc::new(RuntimeManager::new(
            candidate.transfer().expect("generation transfers"),
        ));
        process
            .install_initial_tasks((*manager).clone(), &config)
            .await
            .expect("initial tasks install");
        let runtime = ServerRuntime::new(process.clone(), manager, config)
            .with_shutdown_timeout(Duration::from_secs(5));
        let metrics = process.metrics_coalescer();
        // A marker buffered before shutdown makes the early shutdown flush
        // observable from outside the close path.
        assert!(
            metrics.record_usage(crate::operations::metrics::UsageMetricEvent::now(
                "shutdown-marker",
                "marker-model",
                1,
                "openai",
                "ok",
            )),
            "the marker event buffers"
        );
        let (release_tx, release_rx) = oneshot::channel::<()>();
        let late_metrics = process.metrics_coalescer();
        runtime.inner.body_tasks.spawn(async move {
            let _ = release_rx.await;
            let _ = late_metrics
                .record_usage_async(crate::operations::metrics::UsageMetricEvent::now(
                    "shutdown-late",
                    "late-model",
                    1,
                    "openai",
                    "ok",
                ))
                .await;
        });
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let close = tokio::spawn(close_runtime_resources_until(
            Arc::clone(&runtime.inner),
            false,
            deadline,
        ));
        let early_flushed = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let count = database
                    .sql_call(|connection| {
                        connection.query_row(
                            "SELECT COUNT(*) FROM usage_rollups WHERE provider_id = 'shutdown-marker'",
                            crate::db::sql::params![],
                            |row| row.get::<_, i64>(0),
                        )
                    })
                    .await
                    .unwrap_or(0);
                if count > 0 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert!(
            early_flushed.is_ok(),
            "the early shutdown flush persisted the marker before body drain"
        );
        release_tx.send(()).expect("release the draining body task");
        let report = tokio::time::timeout(Duration::from_secs(5), close)
            .await
            .expect("shutdown is bounded")
            .expect("shutdown task joins");
        assert!(!report.forced, "the body task drained within the deadline");
        assert_eq!(report.body_tasks_at_deadline, 0);
        assert!(report.database_closed);
        let reopened = db::Database::open(db::DatabaseConfig {
            path: path_string,
            ..db::DatabaseConfig::default()
        })
        .await
        .expect("database reopens");
        let late_rows = reopened
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM usage_rollups WHERE provider_id = 'shutdown-late'",
                    crate::db::sql::params![],
                    |row| row.get::<_, i64>(0),
                )
            })
            .await
            .expect("late rollup count reads");
        assert_eq!(
            late_rows, 1,
            "usage recorded by a draining body task survives shutdown"
        );
        let _ = reopened.close().await;
    }
}
