//! Durable terminal convergence and supervisor-owned retained handoff.
//!
//! Finite and streaming drop paths transfer terminal commands into one keyed
//! supervisor queue. The queue owns unadmitted commands across capacity waits,
//! runtime-handle re-drive, and bounded reconciliation; startup crash recovery
//! remains the durable authority when the process itself has stopped.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
};

use crate::{
    db::domains::coordinator_finalization::FinalizationTxnResult,
    db::{Database, DatabaseError},
    routing::{ClaimError, SelectionClaim},
};

use super::{
    CoordinatorFaultInjector, CrashFaultPoint, FinalizationIdentity, PostCommitInterruption,
};

const MAX_ERROR_DETAIL: usize = 512;
/// Terminal jobs the supervisor admits before a completion waits for a slot.
///
/// The capacity bounds job bookkeeping, not terminal work: a completion
/// above it waits for a slot and then finalizes, so the value is never a
/// completion budget and never drops a completion the coordinator accepted.
/// The retained 256 keeps the job map and its spawned workers bounded; the
/// observed 1,024 in-flight ceiling on one paced-stream instance means at
/// most 768 completions could wait at once, and the above-capacity burst
/// fixture proves every one of them still converges.
const DEFAULT_SUPERVISOR_CAPACITY: usize = 256;

/// Placeholder substituted for removed credential material.
///
/// The marker never contains any part of the value it replaces, so a
/// redacted detail cannot leak a truncated prefix of the removed secret.
const REDACTED: &str = "[redacted]";

/// Shortest standalone credential that follows a scheme word such as
/// `Bearer` and is treated as credential material. The bound keeps ordinary
/// prose such as "bearer token missing" intact.
const MIN_STANDALONE_CREDENTIAL_LENGTH: usize = 16;

/// Shortest opaque run that is treated as a high-entropy credential.
const MIN_OPAQUE_TOKEN_LENGTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FinalizationOutcome {
    Completed,
    ClientError,
    UpstreamError,
    MidstreamError,
    ClientCancelled,
    Timeout,
    #[default]
    Interrupted,
}

impl FinalizationOutcome {
    pub(crate) fn request_status(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::ClientError => "client_error",
            Self::ClientCancelled => "cancelled",
            Self::UpstreamError | Self::MidstreamError | Self::Timeout | Self::Interrupted => {
                "error"
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FinalizationData {
    pub outcome: FinalizationOutcome,
    pub status_code: Option<u16>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub reasoning_tokens: i64,
    pub thinking_characters: i64,
    pub cost_microdollars: i64,
    pub provider_cost_microdollars: Option<i64>,
    pub provider_cost_source: Option<String>,
    pub local_cost_microdollars: Option<i64>,
    pub local_cost_exactness: Option<String>,
    pub cache_counter_status: Option<String>,
    pub cached_input_tokens: Option<i64>,
    pub cache_read_input_tokens: Option<i64>,
    pub cache_creation_input_tokens: Option<i64>,
    pub cache_write_input_tokens: Option<i64>,
    pub cache_write_input_reported: Option<i64>,
    pub input_tokens_reported: Option<i64>,
    pub output_tokens_reported: Option<i64>,
    pub total_tokens_reported: Option<i64>,
    pub transcoded: bool,
    pub upstream_protocol: Option<String>,
    pub upstream_connect_ms: Option<i64>,
    pub upstream_read_ms: Option<i64>,
    pub coordinator_overhead_ms: Option<i64>,
    pub latency_ms: i64,
    pub first_byte_ms: Option<i64>,
    pub bytes_received: i64,
    pub bytes_emitted: i64,
    pub downstream_started: bool,
    pub upstream_request_id: Option<String>,
    pub error_class: Option<String>,
    pub error_detail: Option<String>,
    pub release_reason: Option<String>,
    pub retry_category: Option<String>,
    pub is_retry_outcome: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FinalizationResult {
    pub request_terminal: bool,
    pub request_transitioned: bool,
    pub attempt_terminal: bool,
    pub attempt_transitioned: bool,
    pub reservation_converged: bool,
    pub reservation_transitioned: bool,
    pub runtime_released: bool,
    pub progress: FinalizationProgress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub struct FinalizationProgress {
    pub durable_transition_checked: bool,
    pub durable_attempt_transitioned: bool,
    pub durable_reservation_converged: bool,
    pub runtime_cleanup_required: bool,
    pub quota_released: bool,
    pub active_count_released: bool,
    pub probe_released: bool,
    pub effect_progress: bool,
    pub completed: bool,
}

#[derive(Debug, Error)]
pub enum FinalizationError {
    #[error("durable finalization database operation failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("durable finalization paused by database pool saturation")]
    BackendBusy,
    #[error("request terminal outcome conflicts with durable status {status:?}")]
    TerminalConflict { status: String },
    #[error("runtime ownership release failed: {0}")]
    Claim(#[from] ClaimError),
    /// The supervisor's job map was full.
    ///
    /// Retained as a typed outcome for compatibility. A terminal
    /// completion registered through `FinalizationSupervisor::register`
    /// waits for a job slot instead, so this variant is no longer produced
    /// on that path and no accepted completion ends here.
    #[error("finalization supervisor is at capacity")]
    Capacity,
    #[error("durable finalization invariant failed for {entity} {id}: {reason}")]
    Invariant {
        entity: &'static str,
        id: i64,
        reason: String,
    },
    #[error("retained finalization command conflicts with an active command")]
    IncompatibleCommand,
    #[error("finalization worker exhausted bounded retries: {0}")]
    RetryExhausted(String),
    #[error("finalization already completed; terminal ownership was consumed")]
    AlreadyTransitioned,
    #[error("injected crash fault at {point:?}")]
    Injected { point: CrashFaultPoint },
}

impl FinalizationError {
    /// Whether re-running the same command can never succeed.
    ///
    /// These are deterministic local outcomes, not transient database or
    /// ownership contention, so the bounded retry loop must surface them
    /// directly instead of collapsing them into `RetryExhausted`.
    pub fn is_permanent(&self) -> bool {
        matches!(
            self,
            Self::TerminalConflict { .. }
                | Self::Capacity
                | Self::Invariant { .. }
                | Self::IncompatibleCommand
                | Self::AlreadyTransitioned
        )
    }

    /// Secret-free classification for bounded diagnostics.
    ///
    /// A supervisor or server log names the failing kind instead of the raw
    /// error string, which can carry a database path or raw error text.
    pub fn class(&self) -> &'static str {
        match self {
            Self::Database(_) => "database",
            Self::BackendBusy => "backend_busy",
            Self::TerminalConflict { .. } => "terminal_conflict",
            Self::Claim(_) => "claim",
            Self::Capacity => "capacity",
            Self::Invariant { .. } => "invariant",
            Self::IncompatibleCommand => "incompatible_command",
            Self::RetryExhausted(_) => "retry_exhausted",
            Self::AlreadyTransitioned => "already_transitioned",
            Self::Injected { .. } => "injected",
        }
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) enum TestForcedFailure {
    BackendBusy,
    DatabaseUnavailable,
}

#[cfg(test)]
impl TestForcedFailure {
    fn error(self) -> FinalizationError {
        FinalizationError::Database(match self {
            Self::BackendBusy => DatabaseError::BackendBusy {
                operation: "finalization".to_owned(),
                busy_timeout_ms: 5_000,
                detail: "PostgreSQL connection pool is saturated".to_owned(),
            },
            Self::DatabaseUnavailable => DatabaseError::Unavailable {
                operation: "finalization".to_owned(),
                detail: "test database backend unavailable".to_owned(),
            },
        })
    }
}

#[derive(Debug, Clone)]
pub struct DurableFinalizer {
    database: Database,
    fault_injector: Option<CoordinatorFaultInjector>,
    #[cfg(test)]
    test_failure: Option<TestForcedFailure>,
    /// Whether a completed billable request writes a settlement record. This is
    /// the paid profile, and it stays exactly as closed in ADR-0014.
    settlement_enabled: bool,
    /// Whether the ledger is authoritative: a completed request debits the
    /// split captured at admission.
    accounting_enabled: bool,
    /// Auto top-up defaults, present only when the payment boundary is
    /// configured to deliver a request.
    topup_defaults: Option<(i64, i64)>,
}

impl DurableFinalizer {
    pub fn new(database: Database) -> Self {
        Self {
            database,
            fault_injector: None,
            settlement_enabled: false,
            accounting_enabled: false,
            topup_defaults: None,
            #[cfg(test)]
            test_failure: None,
        }
    }

    pub fn with_settlement_enabled(mut self, enabled: bool) -> Self {
        self.settlement_enabled = enabled;
        self
    }

    pub fn with_accounting(mut self, enabled: bool, topup_defaults: Option<(i64, i64)>) -> Self {
        self.accounting_enabled = enabled;
        self.topup_defaults = topup_defaults;
        self
    }

    /// Attach a test-only crash fault injector. `None` (the default) keeps
    /// the normal finalization path unchanged.
    pub fn with_fault_injector(mut self, injector: CoordinatorFaultInjector) -> Self {
        self.fault_injector = Some(injector);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_forced_failure(mut self, failure: TestForcedFailure) -> Self {
        self.test_failure = Some(failure);
        self
    }

    #[cfg(test)]
    fn forced_failure(&self) -> Option<FinalizationError> {
        self.test_failure.map(TestForcedFailure::error)
    }

    fn fail_at(&self, point: CrashFaultPoint) -> Option<FinalizationError> {
        if self
            .fault_injector
            .as_ref()
            .is_some_and(|injector| injector.should_fail(point))
        {
            Some(FinalizationError::Injected { point })
        } else {
            None
        }
    }

    fn pause_at(&self, point: CrashFaultPoint) {
        if let Some(injector) = self.fault_injector.as_ref() {
            injector.pause_at(point);
        }
    }

    pub async fn finalize_request(
        &self,
        identity: &FinalizationIdentity,
        data: FinalizationData,
        claim: Option<SelectionClaim>,
    ) -> Result<FinalizationResult, FinalizationError> {
        #[cfg(test)]
        if let Some(error) = self.forced_failure() {
            return Err(error);
        }
        self.pause_at(CrashFaultPoint::DurableFinalizerWriteBefore);
        if let Some(error) = self.fail_at(CrashFaultPoint::DurableFinalizerWriteBefore) {
            return Err(error);
        }
        let durable = self
            .finalize_durable(identity, &data, true)
            .await
            .map_err(|error| release_claim_after_durable_error(claim.as_ref(), error))?;
        self.pause_at(CrashFaultPoint::DurableFinalizerWriteAfter);
        if let Some(error) = self.fail_at(CrashFaultPoint::DurableFinalizerWriteAfter) {
            return Err(error);
        }
        let runtime_cleanup_required = claim.is_some();
        self.pause_at(CrashFaultPoint::RuntimeComponentReleaseBefore);
        if let Some(error) = self.fail_at(CrashFaultPoint::RuntimeComponentReleaseBefore) {
            return Err(error);
        }
        let runtime_released = release_claim(claim.as_ref())?;
        self.pause_at(CrashFaultPoint::RuntimeComponentReleaseAfter);
        if let Some(error) = self.fail_at(CrashFaultPoint::RuntimeComponentReleaseAfter) {
            return Err(error);
        }
        let durable_converged = durable_converged(&durable.progress);
        Ok(FinalizationResult {
            runtime_released,
            progress: FinalizationProgress {
                runtime_cleanup_required,
                quota_released: runtime_released,
                active_count_released: runtime_released,
                probe_released: runtime_released,
                completed: durable_converged && (!runtime_cleanup_required || runtime_released),
                ..durable.progress
            },
            ..durable
        })
    }

    pub async fn finalize_failed_attempt(
        &self,
        identity: &FinalizationIdentity,
        data: FinalizationData,
        claim: Option<SelectionClaim>,
    ) -> Result<FinalizationResult, FinalizationError> {
        #[cfg(test)]
        if let Some(error) = self.forced_failure() {
            return Err(error);
        }
        self.pause_at(CrashFaultPoint::FailedAttemptTerminalizationBefore);
        if let Some(error) = self.fail_at(CrashFaultPoint::FailedAttemptTerminalizationBefore) {
            return Err(error);
        }
        self.pause_at(CrashFaultPoint::DurableFinalizerWriteBefore);
        if let Some(error) = self.fail_at(CrashFaultPoint::DurableFinalizerWriteBefore) {
            return Err(error);
        }
        let durable = self
            .finalize_durable(identity, &data, false)
            .await
            .map_err(|error| release_claim_after_durable_error(claim.as_ref(), error))?;
        self.pause_at(CrashFaultPoint::DurableFinalizerWriteAfter);
        if let Some(error) = self.fail_at(CrashFaultPoint::DurableFinalizerWriteAfter) {
            return Err(error);
        }
        self.pause_at(CrashFaultPoint::FailedAttemptTerminalizationAfter);
        if let Some(error) = self.fail_at(CrashFaultPoint::FailedAttemptTerminalizationAfter) {
            return Err(error);
        }
        let runtime_cleanup_required = claim.is_some();
        self.pause_at(CrashFaultPoint::RuntimeComponentReleaseBefore);
        if let Some(error) = self.fail_at(CrashFaultPoint::RuntimeComponentReleaseBefore) {
            return Err(error);
        }
        let runtime_released = release_claim(claim.as_ref())?;
        self.pause_at(CrashFaultPoint::RuntimeComponentReleaseAfter);
        if let Some(error) = self.fail_at(CrashFaultPoint::RuntimeComponentReleaseAfter) {
            return Err(error);
        }
        let durable_converged = durable_converged(&durable.progress);
        Ok(FinalizationResult {
            runtime_released,
            progress: FinalizationProgress {
                runtime_cleanup_required,
                quota_released: runtime_released,
                active_count_released: runtime_released,
                probe_released: runtime_released,
                completed: durable_converged && (!runtime_cleanup_required || runtime_released),
                ..durable.progress
            },
            request_terminal: false,
            request_transitioned: false,
            ..durable
        })
    }

    pub async fn compensate_post_commit(
        &self,
        interruption: PostCommitInterruption,
    ) -> Result<FinalizationResult, FinalizationError> {
        let identity = interruption.identity;
        let claim = interruption.claim;
        self.finalize_failed_attempt(
            &identity,
            FinalizationData {
                outcome: FinalizationOutcome::Interrupted,
                error_class: Some("PublicationInterrupted".into()),
                release_reason: Some("post_commit_interrupted".into()),
                ..FinalizationData::default()
            },
            Some(claim),
        )
        .await
    }

    async fn finalize_durable(
        &self,
        identity: &FinalizationIdentity,
        data: &FinalizationData,
        terminalize_request: bool,
    ) -> Result<FinalizationResult, FinalizationError> {
        let detail = data.error_detail.as_deref().map(sanitize_detail);
        let result = crate::db::domains::coordinator_finalization::finalize_durable(
            &self.database,
            crate::db::domains::coordinator_finalization::FinalizationPersistenceInput {
                identity,
                data,
                terminalize_request,
                settlement_enabled: self.settlement_enabled,
                accounting_enabled: self.accounting_enabled,
                topup_defaults: self.topup_defaults,
                detail,
            },
        )
        .await?;
        match result {
            FinalizationTxnResult::Conflict(status) => {
                Err(FinalizationError::TerminalConflict { status })
            }
            FinalizationTxnResult::Invariant { entity, id, reason } => {
                Err(FinalizationError::Invariant { entity, id, reason })
            }
            FinalizationTxnResult::Success {
                request_terminal,
                request_transitioned,
                attempt_transitioned,
                reservation_transitioned,
            } => Ok(FinalizationResult {
                request_terminal,
                request_transitioned,
                attempt_terminal: true,
                attempt_transitioned,
                reservation_converged: true,
                reservation_transitioned,
                runtime_released: false,
                progress: FinalizationProgress {
                    durable_transition_checked: true,
                    durable_attempt_transitioned: true,
                    durable_reservation_converged: true,
                    effect_progress: true,
                    ..FinalizationProgress::default()
                },
            }),
        }
    }
}

/// Compensate ownership when the durable terminal write fails.
///
/// `SelectionClaim` has no `Drop` side effects, so an error propagated past
/// this point would strand the account's active-request count — and any
/// converted quota reservation — for the life of the process, permanently
/// shrinking the concurrency slots routing can select. Release before
/// propagating; the caller keeps the original failure.
fn release_claim_after_durable_error(
    claim: Option<&SelectionClaim>,
    error: FinalizationError,
) -> FinalizationError {
    if let Err(release_error) = release_claim(claim) {
        tracing::error!(
            "durable finalization failed and its selection claim could not be released: \
             {release_error}"
        );
    }
    error
}

fn release_claim(claim: Option<&SelectionClaim>) -> Result<bool, FinalizationError> {
    let Some(claim) = claim else { return Ok(false) };
    // Active-count ownership is released first, matching `release_all` and
    // the post-commit compensation path. The active decrement is what gates
    // routing, so a fallible quota release must never be able to skip it.
    claim.release_active_claim()?;
    claim.release_quota_reservation()?;
    Ok(true)
}

/// Compensate ownership for a command the supervisor will never run.
///
/// `register` takes the command by value, so a refusal used to drop its claim
/// on the floor. `SelectionClaim` has no `Drop` side effects, so the
/// account's active-request count — and any converted quota reservation —
/// would stay consumed for the life of the process, permanently shrinking the
/// concurrency slots routing can select. Compensate exactly as terminal
/// convergence does, then surface the original refusal.
fn refuse_command(mut command: FinalizationCommand, error: FinalizationError) -> FinalizationError {
    if let Err(release_error) = release_claim(command.take_claim().as_ref()) {
        // Ownership compensation itself failed; the refusal must not be
        // reported as a clean capacity/incompatibility outcome.
        tracing::error!(
            "refused finalization command could not release its selection claim: {release_error}"
        );
    }
    error
}

fn durable_converged(progress: &FinalizationProgress) -> bool {
    progress.durable_transition_checked
        && progress.durable_attempt_transitioned
        && progress.durable_reservation_converged
        && progress.effect_progress
}

/// Bound a terminal detail and remove credential-shaped material from it.
///
/// The persisted diagnostic column is operator-facing, so ordinary prose,
/// URLs, and model identifiers must survive substantially intact. The rule is
/// therefore conservative and deterministic:
///
/// - labeled credential fields (`authorization`, `x-api-key`, `api_key`,
///   `password`, `token`, …) lose their value, in the plain, the quoted, and
///   the JSON spelling of the field;
/// - known vendor token prefixes (`sk-`, `ghp_`, `xoxb-`, `AKIA`, `AIza`, …)
///   lose the whole token, whatever the case of the prefix;
/// - a standalone `Bearer`/`Basic`/`Token`/`Digest` credential and a JSON web
///   token lose the credential, not the scheme word;
/// - a URL authority that carries userinfo credentials loses the userinfo and
///   keeps the host;
/// - a long (32+ character) opaque run that mixes letters and digits is
///   treated as high-entropy credential material.
///
/// Everything else is copied verbatim. Removed material is replaced with
/// [`REDACTED`], which contains no part of the removed value. Control
/// characters other than newline and tab are dropped and the result is capped
/// at [`MAX_ERROR_DETAIL`] characters, exactly as before redaction existed.
fn sanitize_detail(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = String::new();
    let mut emitted = 0usize;
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        if let Some((consumed, rendered)) = redact_at(value, bytes, cursor) {
            let rendered_chars = rendered.chars().count();
            if emitted + rendered_chars > MAX_ERROR_DETAIL {
                break;
            }
            emitted += rendered_chars;
            output.push_str(&rendered);
            cursor += consumed;
            continue;
        }
        let Some(character) = value.get(cursor..).and_then(|rest| rest.chars().next()) else {
            break;
        };
        let width = character.len_utf8();
        if character.is_control() && !matches!(character, '\n' | '\t') {
            cursor += width;
            continue;
        }
        if emitted + 1 > MAX_ERROR_DETAIL {
            break;
        }
        emitted += 1;
        output.push(character);
        cursor += width;
    }
    output
}

/// Field labels whose value is credential material.
///
/// Matching is case-insensitive and only applies when the label is followed by
/// a `:` or `=` separator, so usage counters such as `input_tokens` and
/// ordinary prose are not touched. The JSON spelling of a field puts the
/// closing quote of the key between the label and the separator, so that
/// quote is skipped before the separator is required.
const CREDENTIAL_LABELS: [&str; 34] = [
    "access-token",
    "access_token",
    "anthropic-api-key",
    "api-key",
    "api-secret",
    "api_key",
    "api_secret",
    "authorization",
    "client-secret",
    "client_secret",
    "credential",
    "credentials",
    "id-token",
    "id_token",
    "openai-api-key",
    "passwd",
    "password",
    "private-key",
    "private_key",
    "proxy-authorization",
    "refresh-token",
    "refresh_token",
    "secret",
    "secret-key",
    "secret_key",
    "session-token",
    "session_token",
    "token",
    "x-access-token",
    "x-api-key",
    "x-api-token",
    "x-auth-token",
    "x-goog-api-key",
    "x-secret-key",
];

/// Scheme words that name the credential which follows them.
const CREDENTIAL_SCHEMES: [&str; 4] = ["bearer", "basic", "token", "digest"];

/// Vendor token prefixes and the shortest total token length that is treated
/// as credential material.
const VENDOR_TOKEN_PREFIXES: [(&str, usize); 11] = [
    ("sk-", 16),
    ("sk_", 16),
    ("ghp_", 24),
    ("gho_", 24),
    ("ghs_", 24),
    ("ghu_", 24),
    ("github_pat_", 30),
    ("xoxb-", 16),
    ("xoxp-", 16),
    ("AKIA", 20),
    ("AIza", 30),
];

/// Remove the first credential-shaped value at `cursor`, if any.
///
/// Returns the number of bytes consumed and the text to emit in their place.
fn redact_at(value: &str, bytes: &[u8], cursor: usize) -> Option<(usize, String)> {
    match_labeled_credential(value, bytes, cursor)
        .or_else(|| match_url_userinfo(value, bytes, cursor))
        .or_else(|| match_vendor_token(bytes, cursor))
        .or_else(|| match_standalone_credential(value, bytes, cursor))
        .or_else(|| match_json_web_token(bytes, cursor))
        .or_else(|| match_long_opaque_token(bytes, cursor))
}

/// A labeled credential field, such as `Authorization: Bearer <token>` or
/// `api_key=<value>`.
fn match_labeled_credential(value: &str, bytes: &[u8], cursor: usize) -> Option<(usize, String)> {
    if cursor > 0 && is_word_byte(bytes[cursor - 1]) {
        return None;
    }
    for label in CREDENTIAL_LABELS {
        let label_bytes = label.as_bytes();
        let label_end = cursor + label_bytes.len();
        if label_end > bytes.len() || !bytes[cursor..label_end].eq_ignore_ascii_case(label_bytes) {
            continue;
        }
        let mut position = skip_whitespace(bytes, label_end);
        // The JSON spelling of a field puts the closing quote of the key
        // between the label and the separator (`"api_key":"…"`), so the quote
        // is skipped before the separator is required. The opening quote of
        // the key is the byte before the label, so the word-boundary guard
        // above already admits that spelling.
        if matches!(bytes.get(position), Some(&b'"') | Some(&b'\'')) {
            position = skip_whitespace(bytes, position + 1);
        }
        let Some(separator) = bytes.get(position).copied() else {
            continue;
        };
        if separator != b':' && separator != b'=' {
            continue;
        }
        position += 1;
        position = skip_whitespace(bytes, position);
        if matches!(bytes.get(position), Some(&b'"') | Some(&b'\'')) {
            position += 1;
        }
        let value_start = position;
        let value_end = scan_credential_run(bytes, value_start);
        if value_end == value_start {
            continue;
        }
        let (secret_start, secret_end) = match scheme_credential(bytes, value_start, value_end) {
            Some(credential) => credential,
            None => (value_start, value_end),
        };
        return Some((
            secret_end - cursor,
            render_redaction(value, cursor, secret_start),
        ));
    }
    None
}

/// A vendor-prefixed token, such as `sk-…` or an AWS access key id.
///
/// The prefix is matched case-insensitively, like the field label, so an
/// upper-case spelling of a prefix is redacted as well. `AKIA` and `AIza` are
/// exact-case in the real world, so the wider match only over-redacts.
fn match_vendor_token(bytes: &[u8], cursor: usize) -> Option<(usize, String)> {
    for (prefix, minimum_length) in VENDOR_TOKEN_PREFIXES {
        let prefix_bytes = prefix.as_bytes();
        let prefix_end = cursor + prefix_bytes.len();
        if prefix_end > bytes.len() || !bytes[cursor..prefix_end].eq_ignore_ascii_case(prefix_bytes)
        {
            continue;
        }
        let token_end = scan_credential_run(bytes, prefix_end);
        if token_end - cursor < minimum_length {
            continue;
        }
        return Some((token_end - cursor, REDACTED.to_owned()));
    }
    None
}

/// A standalone credential scheme word (`Bearer`, `Basic`, `Token`, `Digest`)
/// that carries no field label.
///
/// The scheme word and the whitespace that follows it stay visible; only the
/// credential that follows is removed.
fn match_standalone_credential(
    value: &str,
    bytes: &[u8],
    cursor: usize,
) -> Option<(usize, String)> {
    if cursor > 0 && is_word_byte(bytes[cursor - 1]) {
        return None;
    }
    for scheme in CREDENTIAL_SCHEMES {
        let scheme_bytes = scheme.as_bytes();
        let scheme_end = cursor + scheme_bytes.len();
        if scheme_end > bytes.len() || !bytes[cursor..scheme_end].eq_ignore_ascii_case(scheme_bytes)
        {
            continue;
        }
        if !matches!(bytes.get(scheme_end), Some(&b' ') | Some(&b'\t')) {
            continue;
        }
        let value_start = skip_whitespace(bytes, scheme_end);
        let value_end = scan_credential_run(bytes, value_start);
        if value_end - value_start < MIN_STANDALONE_CREDENTIAL_LENGTH {
            continue;
        }
        return Some((
            value_end - cursor,
            render_redaction(value, cursor, value_start),
        ));
    }
    None
}

/// A URL authority that carries userinfo credentials.
///
/// The userinfo section of the authority (`user:secret@host`) is credential
/// material and is removed; the host is not, so the host survives and the
/// diagnostic still shows which upstream was contacted. This matches the
/// authority rule the status projection already applies. A URL without
/// userinfo, and a `mailto:`-style or bare `word@word` fragment that is not
/// an authority, is left untouched.
fn match_url_userinfo(value: &str, bytes: &[u8], cursor: usize) -> Option<(usize, String)> {
    if cursor > 0 && is_word_byte(bytes[cursor - 1]) {
        return None;
    }
    let scheme_end = scan_url_scheme(bytes, cursor);
    if scheme_end == cursor || scheme_end + 3 > bytes.len() {
        return None;
    }
    if bytes[scheme_end..scheme_end + 3] != *b"://" {
        return None;
    }
    let authority_start = scheme_end + 3;
    let authority_end = scan_authority(bytes, authority_start);
    let authority = &bytes[authority_start..authority_end];
    // The userinfo section ends at the last `@` of the authority.
    let userinfo_len = authority.iter().rposition(|byte| *byte == b'@')?;
    if userinfo_len == 0 {
        return None;
    }
    let host_start = authority_start + userinfo_len + 1;
    let mut rendered = String::new();
    rendered.push_str(&value[cursor..authority_start]);
    rendered.push_str(REDACTED);
    rendered.push('@');
    rendered.push_str(&value[host_start..authority_end]);
    Some((authority_end - cursor, rendered))
}

/// A JSON web token: three base64url segments separated by dots.
fn match_json_web_token(bytes: &[u8], cursor: usize) -> Option<(usize, String)> {
    const JWT_PREFIX: &[u8] = b"eyJ";
    let prefix_end = cursor + JWT_PREFIX.len();
    if prefix_end > bytes.len() || &bytes[cursor..prefix_end] != JWT_PREFIX {
        return None;
    }
    let first_end = scan_jwt_segment(bytes, prefix_end);
    if first_end == prefix_end || bytes.get(first_end) != Some(&b'.') {
        return None;
    }
    let second_start = first_end + 1;
    let second_end = scan_jwt_segment(bytes, second_start);
    if second_end == second_start || bytes.get(second_end) != Some(&b'.') {
        return None;
    }
    let third_start = second_end + 1;
    let third_end = scan_jwt_segment(bytes, third_start);
    if third_end == third_start {
        return None;
    }
    Some((third_end - cursor, REDACTED.to_owned()))
}

/// A long opaque run that mixes letters and digits: the shape of a
/// high-entropy credential that carries no recognizable label or prefix.
fn match_long_opaque_token(bytes: &[u8], cursor: usize) -> Option<(usize, String)> {
    if cursor > 0 && is_opaque_byte(bytes[cursor - 1]) {
        return None;
    }
    let end = scan_opaque_run(bytes, cursor);
    if end - cursor < MIN_OPAQUE_TOKEN_LENGTH {
        return None;
    }
    let run = &bytes[cursor..end];
    if !run.iter().any(|byte| byte.is_ascii_digit())
        || !run.iter().any(|byte| byte.is_ascii_alphabetic())
    {
        return None;
    }
    Some((end - cursor, REDACTED.to_owned()))
}

/// The credential that follows a scheme word, when the scheme word names one.
fn scheme_credential(bytes: &[u8], value_start: usize, value_end: usize) -> Option<(usize, usize)> {
    let word = &bytes[value_start..value_end];
    let names_credential = CREDENTIAL_SCHEMES
        .iter()
        .any(|scheme| word.eq_ignore_ascii_case(scheme.as_bytes()));
    if !names_credential {
        return None;
    }
    let credential_start = skip_whitespace(bytes, value_end);
    let credential_end = scan_credential_run(bytes, credential_start);
    (credential_end > credential_start).then_some((credential_start, credential_end))
}

/// Keep the label, separator, and scheme word so the diagnostic still shows
/// which credential field was present, and mark the value as removed.
fn render_redaction(value: &str, cursor: usize, secret_start: usize) -> String {
    let mut rendered = String::new();
    for character in value[cursor..secret_start].chars() {
        if character.is_control() && !matches!(character, '\n' | '\t') {
            continue;
        }
        rendered.push(character);
    }
    rendered.push_str(REDACTED);
    rendered
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Characters that can be part of a credential value.
///
/// Line breaks and tabs end a value because they end a header or a field;
/// other control characters stay inside it so an embedded control byte cannot
/// split a credential into a redactable prefix and a surviving suffix.
fn is_credential_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'_' | b'-' | b'.' | b'~' | b'+' | b'/' | b'=' | b':' | b'%'
        )
        || (byte.is_ascii_control() && !matches!(byte, b'\n' | b'\r' | b'\t'))
}

/// Characters that can be part of an opaque high-entropy token.
fn is_opaque_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'_' | b'-' | b'+' | b'/' | b'=')
        || (byte.is_ascii_control() && !matches!(byte, b'\n' | b'\r' | b'\t'))
}

fn skip_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn scan_credential_run(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && is_credential_byte(bytes[index]) {
        index += 1;
    }
    index
}

fn scan_opaque_run(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && is_opaque_byte(bytes[index]) {
        index += 1;
    }
    index
}

/// Scan a URL scheme token that starts at `index`.
///
/// A scheme starts with an ASCII letter and continues with letters, digits,
/// `+`, `-`, or `.`. The scan stops at the first byte that cannot continue a
/// scheme, so the caller can require the `://` that follows it.
fn scan_url_scheme(bytes: &[u8], index: usize) -> usize {
    if index >= bytes.len() || !bytes[index].is_ascii_alphabetic() {
        return index;
    }
    let mut cursor = index + 1;
    while cursor < bytes.len()
        && (bytes[cursor].is_ascii_alphanumeric() || matches!(bytes[cursor], b'+' | b'-' | b'.'))
    {
        cursor += 1;
    }
    cursor
}

/// Scan the authority of a URL that starts at `index`.
///
/// The authority ends at the first path, query, fragment, or whitespace byte,
/// so a prose fragment that follows the URL is never swallowed.
fn scan_authority(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && is_authority_byte(bytes[index]) {
        index += 1;
    }
    index
}

/// Bytes that can appear in a URL authority.
fn is_authority_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'.' | b'_' | b'~' | b'%' | b'+' | b':' | b'@' | b'[' | b']'
        )
}

fn scan_jwt_segment(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len()
        && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_' || bytes[index] == b'-')
    {
        index += 1;
    }
    index
}

#[derive(Debug, Clone)]
pub enum FinalizationCommand {
    Request {
        identity: FinalizationIdentity,
        data: FinalizationData,
        claim: Option<SelectionClaim>,
    },
    FailedAttempt {
        identity: FinalizationIdentity,
        data: FinalizationData,
        claim: Option<SelectionClaim>,
    },
}

impl FinalizationCommand {
    fn key(&self) -> (i64, i64) {
        match self {
            Self::Request { identity, .. } | Self::FailedAttempt { identity, .. } => {
                (identity.db_request_id, identity.attempt_id)
            }
        }
    }

    fn take_claim(&mut self) -> Option<SelectionClaim> {
        match self {
            Self::Request { claim, .. } | Self::FailedAttempt { claim, .. } => claim.take(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SupervisorSnapshot {
    /// Jobs the supervisor is finalizing right now.
    pub active_jobs: usize,
    /// Terminal completions waiting for a job slot (capacity handoff).
    pub waiting_registrations: usize,
    pub capacity: usize,
    /// Terminal completions that had to wait for a job slot.
    pub capacity_waits: u64,
    /// Callers that stopped waiting before admission; the supervisor
    /// re-drives those commands so their durable rows still converge.
    pub abandoned_registrations: u64,
    /// Registrations refused as incompatible or injected.
    pub refused_registrations: u64,
    /// Jobs whose finalization did not converge on the live instance.
    pub failed_jobs: u64,
    pub last_failure: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FinalizationDrainError {
    #[error("retained finalization worker failed: {detail}")]
    WorkerFailure { detail: String },
    #[error("retained finalization drain timed out with {active_jobs} active jobs")]
    Timeout { active_jobs: usize },
}

#[derive(Debug, Clone)]
struct JobFailure {
    backend_busy: bool,
    detail: String,
}

type JobOutcome = Result<FinalizationResult, JobFailure>;

#[derive(Debug, Clone)]
pub struct FinalizationHandle {
    receiver: watch::Receiver<Option<JobOutcome>>,
}

pub trait TerminalReference: std::fmt::Debug + Send + Sync {}

pub trait TerminalReferenceOwner: std::fmt::Debug + Send + Sync {
    fn retain_terminal_reference(&self) -> Option<Box<dyn TerminalReference>>;
}

impl FinalizationHandle {
    pub async fn wait(mut self) -> Result<FinalizationResult, FinalizationError> {
        loop {
            if let Some(result) = self.receiver.borrow().clone() {
                return result.map_err(|failure| {
                    if failure.backend_busy {
                        FinalizationError::BackendBusy
                    } else {
                        FinalizationError::RetryExhausted(failure.detail)
                    }
                });
            }
            self.receiver
                .changed()
                .await
                .map_err(|_| FinalizationError::RetryExhausted("worker stopped".into()))?;
        }
    }
}

#[derive(Debug)]
struct JobEntry {
    receiver: watch::Receiver<Option<JobOutcome>>,
    compatibility: CommandCompatibility,
    terminal_reference: Option<Box<dyn TerminalReference>>,
}

/// Bounded, secret-free supervisor counters.
///
/// The values are scalar and aggregate-only: no request identifier, provider
/// or account name, body, or error string enters them.
#[derive(Debug, Default)]
struct SupervisorCounters {
    /// Terminal completions that had to wait for a job slot.
    capacity_waits: AtomicU64,
    /// Completions abandoned before admission; their durable rows remain.
    abandoned: AtomicU64,
    /// Registrations refused as incompatible or injected.
    refused: AtomicU64,
    /// Jobs whose finalization did not converge on the live instance.
    failed: AtomicU64,
}

#[derive(Debug, Clone)]
struct RetainedCommand {
    command: FinalizationCommand,
    compatibility: CommandCompatibility,
}

struct RetainedRegistration {
    supervisor: FinalizationSupervisor,
    command: Option<FinalizationCommand>,
    compatibility: CommandCompatibility,
    key: (i64, i64),
    waiting: bool,
    armed: bool,
    owns_pending_entry: bool,
}

impl RetainedRegistration {
    fn new(
        supervisor: FinalizationSupervisor,
        command: FinalizationCommand,
        compatibility: CommandCompatibility,
        owns_pending_entry: bool,
    ) -> Self {
        Self {
            key: command.key(),
            supervisor,
            command: Some(command),
            compatibility,
            waiting: false,
            armed: true,
            owns_pending_entry,
        }
    }

    fn command(&self) -> &FinalizationCommand {
        self.command
            .as_ref()
            .expect("registration owns its command until admission")
    }

    fn take(&mut self) -> FinalizationCommand {
        self.armed = false;
        self.command
            .take()
            .expect("registration owns its command until admission")
    }

    fn begin_waiting(&mut self) -> usize {
        if !self.waiting {
            self.waiting = true;
            self.supervisor
                .inner
                .counters
                .capacity_waits
                .fetch_add(1, Ordering::Relaxed);
        }
        self.supervisor.pending_count()
    }

    fn refuse(mut self, error: FinalizationError) -> FinalizationError {
        self.armed = false;
        let command = self
            .command
            .take()
            .expect("registration owns its command until refusal");
        self.supervisor
            .inner
            .counters
            .refused
            .fetch_add(1, Ordering::Relaxed);
        if self.owns_pending_entry {
            self.supervisor
                .remove_pending(self.key, &self.compatibility);
        } else {
            self.supervisor.schedule_retained(self.key);
        }
        refuse_command(command, error)
    }
}

impl Drop for RetainedRegistration {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if self.waiting {
            self.supervisor
                .inner
                .counters
                .abandoned
                .fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                "finalization registration caller stopped waiting; its command \
                 remains supervisor-owned for re-drive"
            );
        }
        self.supervisor.schedule_retained(self.key);
    }
}
/// One admission attempt against the job map.
enum Admission {
    Admitted {
        handle: FinalizationHandle,
        sender: watch::Sender<Option<JobOutcome>>,
    },
    Duplicate(FinalizationHandle),
    Incompatible,
    Full,
}

#[derive(Debug, Clone)]
pub struct FinalizationSupervisor {
    inner: Arc<SupervisorInner>,
}

#[derive(Debug)]
struct SupervisorInner {
    finalizer: DurableFinalizer,
    capacity: usize,
    retry_delay: Duration,
    jobs: Mutex<BTreeMap<(i64, i64), JobEntry>>,
    /// Commands retained before admission, including capacity waiters.
    pending: Mutex<BTreeMap<(i64, i64), RetainedCommand>>,
    /// Wakes terminal completions waiting for a job slot.
    slot_released: Notify,
    runtime_handle: Mutex<Option<Handle>>,
    scheduled_redrives: Mutex<BTreeSet<(i64, i64)>>,
    counters: SupervisorCounters,
    last_failure: Mutex<Option<String>>,
    terminal_owner: Mutex<Option<Arc<dyn TerminalReferenceOwner>>>,
    fault_injector: Option<CoordinatorFaultInjector>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CommandCompatibility {
    proxy_request_id: String,
    attempt_number: i64,
    account_id: i64,
    account_name: String,
    provider_id: String,
    model_id: String,
    upstream_model_id: String,
    client_protocol: String,
    upstream_protocol: String,
    reservation_id: i64,
    request_terminal: bool,
    outcome: FinalizationOutcome,
    status_code: Option<u16>,
    error_class: Option<String>,
    release_reason: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    reasoning_tokens: i64,
    thinking_characters: i64,
    cost_microdollars: i64,
    provider_cost_microdollars: Option<i64>,
    provider_cost_source: Option<String>,
    local_cost_microdollars: Option<i64>,
    local_cost_exactness: Option<String>,
    cache_counter_status: Option<String>,
    cached_input_tokens: Option<i64>,
    cache_read_input_tokens: Option<i64>,
    cache_creation_input_tokens: Option<i64>,
    cache_write_input_tokens: Option<i64>,
    cache_write_input_reported: Option<i64>,
    input_tokens_reported: Option<i64>,
    output_tokens_reported: Option<i64>,
    total_tokens_reported: Option<i64>,
    transcoded: bool,
    data_upstream_protocol: Option<String>,
    upstream_connect_ms: Option<i64>,
    upstream_read_ms: Option<i64>,
    coordinator_overhead_ms: Option<i64>,
    bytes_received: i64,
    bytes_emitted: i64,
    latency_ms: i64,
    first_byte_ms: Option<i64>,
    downstream_started: bool,
    retry_category: Option<String>,
    is_retry_outcome: bool,
    upstream_request_id: Option<String>,
}

impl FinalizationCommand {
    fn compatibility(&self) -> CommandCompatibility {
        let (identity, request_terminal, data) = match self {
            Self::Request { identity, data, .. } => (identity, true, data),
            Self::FailedAttempt { identity, data, .. } => (identity, false, data),
        };
        CommandCompatibility {
            proxy_request_id: identity.proxy_request_id.clone(),
            attempt_number: identity.attempt_number,
            account_id: identity.account_id,
            account_name: identity.account_name.clone(),
            provider_id: identity.provider_id.clone(),
            model_id: identity.model_id.clone(),
            upstream_model_id: identity.upstream_model_id.clone(),
            client_protocol: identity.client_protocol.clone(),
            upstream_protocol: identity.upstream_protocol.clone(),
            reservation_id: identity.reservation_id,
            request_terminal,
            outcome: data.outcome,
            status_code: data.status_code,
            error_class: data.error_class.clone(),
            release_reason: data.release_reason.clone(),
            input_tokens: data.input_tokens,
            output_tokens: data.output_tokens,
            cache_read_tokens: data.cache_read_tokens,
            cache_write_tokens: data.cache_write_tokens,
            reasoning_tokens: data.reasoning_tokens,
            thinking_characters: data.thinking_characters,
            cost_microdollars: data.cost_microdollars,
            provider_cost_microdollars: data.provider_cost_microdollars,
            provider_cost_source: data.provider_cost_source.clone(),
            local_cost_microdollars: data.local_cost_microdollars,
            local_cost_exactness: data.local_cost_exactness.clone(),
            cache_counter_status: data.cache_counter_status.clone(),
            cached_input_tokens: data.cached_input_tokens,
            cache_read_input_tokens: data.cache_read_input_tokens,
            cache_creation_input_tokens: data.cache_creation_input_tokens,
            cache_write_input_tokens: data.cache_write_input_tokens,
            cache_write_input_reported: data.cache_write_input_reported,
            input_tokens_reported: data.input_tokens_reported,
            output_tokens_reported: data.output_tokens_reported,
            total_tokens_reported: data.total_tokens_reported,
            transcoded: data.transcoded,
            data_upstream_protocol: data.upstream_protocol.clone(),
            upstream_connect_ms: data.upstream_connect_ms,
            upstream_read_ms: data.upstream_read_ms,
            coordinator_overhead_ms: data.coordinator_overhead_ms,
            bytes_received: data.bytes_received,
            bytes_emitted: data.bytes_emitted,
            latency_ms: data.latency_ms,
            first_byte_ms: data.first_byte_ms,
            downstream_started: data.downstream_started,
            retry_category: data.retry_category.clone(),
            is_retry_outcome: data.is_retry_outcome,
            upstream_request_id: data.upstream_request_id.clone(),
        }
    }
}

impl FinalizationSupervisor {
    pub fn new(finalizer: DurableFinalizer) -> Self {
        Self::with_capacity(finalizer, DEFAULT_SUPERVISOR_CAPACITY)
    }

    pub fn with_capacity(finalizer: DurableFinalizer, capacity: usize) -> Self {
        Self {
            inner: Arc::new(SupervisorInner {
                finalizer,
                capacity: capacity.max(1),
                retry_delay: Duration::from_millis(1),
                jobs: Mutex::new(BTreeMap::new()),
                pending: Mutex::new(BTreeMap::new()),
                slot_released: Notify::new(),
                runtime_handle: Mutex::new(Handle::try_current().ok()),
                scheduled_redrives: Mutex::new(BTreeSet::new()),
                counters: SupervisorCounters::default(),
                last_failure: Mutex::new(None),
                terminal_owner: Mutex::new(None),
                fault_injector: None,
            }),
        }
    }

    pub fn with_retry_delay(mut self, retry_delay: Duration) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.retry_delay = retry_delay;
        } else {
            debug_assert!(
                false,
                "retry delay must be configured before supervisor sharing"
            );
        }
        self
    }

    /// Attach a test-only crash fault injector for terminal-job
    /// registration and completion boundaries. Must be called before the
    /// supervisor is shared.
    pub fn with_fault_injector(mut self, injector: CoordinatorFaultInjector) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.fault_injector = Some(injector);
        } else {
            debug_assert!(
                false,
                "fault injector must be configured before supervisor sharing"
            );
        }
        self
    }

    pub fn set_terminal_owner(&self, owner: Arc<dyn TerminalReferenceOwner>) {
        *self
            .inner
            .terminal_owner
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(owner);
    }

    /// Admit a terminal completion, waiting for a job slot at capacity.
    /// The keyed supervisor queue owns a copy before the first wait, so a
    /// cancelled caller is re-driven on the live instance; only process stop
    /// leaves its durable row for startup crash reconciliation.
    pub async fn register(
        &self,
        command: FinalizationCommand,
    ) -> Result<FinalizationHandle, FinalizationError> {
        self.register_inner(command).await
    }

    /// Retain a terminal command synchronously, including from a `Drop`
    /// implementation that may run outside a Tokio task context.
    pub fn retain(&self, command: FinalizationCommand) -> Result<(), FinalizationError> {
        let key = command.key();
        match self.retain_pending(&command) {
            Ok(_) => {
                self.schedule_retained(key);
                Ok(())
            }
            Err(error) => Err(refuse_command(command, error)),
        }
    }

    async fn register_inner(
        &self,
        command: FinalizationCommand,
    ) -> Result<FinalizationHandle, FinalizationError> {
        let compatibility = command.compatibility();
        let inserted = match self.retain_pending(&command) {
            Ok(inserted) => inserted,
            Err(error) => return Err(refuse_command(command, error)),
        };
        let mut registration =
            RetainedRegistration::new(self.clone(), command, compatibility, inserted);
        if self.inner.fault_injector.as_ref().is_some_and(|injector| {
            injector.should_fail(CrashFaultPoint::TerminalJobRegistrationBefore)
        }) {
            return Err(registration.refuse(FinalizationError::Injected {
                point: CrashFaultPoint::TerminalJobRegistrationBefore,
            }));
        }
        if let Some(injector) = self.inner.fault_injector.as_ref() {
            injector.pause_at(CrashFaultPoint::TerminalJobRegistrationBefore);
        }
        let key = registration.command().key();
        let compatibility = registration.command().compatibility();
        loop {
            // Register for the slot handoff before reading the job map, so a
            // job that finishes between the check and the wait cannot be
            // missed. `Notified::enable` registers the waiter; constructing
            // the future alone does not.
            let released = self.inner.slot_released.notified();
            tokio::pin!(released);
            released.as_mut().enable();
            match self.admit(key, &compatibility) {
                Admission::Admitted { handle, sender } => {
                    if self.inner.fault_injector.as_ref().is_some_and(|injector| {
                        injector.should_fail(CrashFaultPoint::TerminalJobRegistrationAfter)
                    }) {
                        remove_job(&self.inner, key);
                        return Err(registration.refuse(FinalizationError::Injected {
                            point: CrashFaultPoint::TerminalJobRegistrationAfter,
                        }));
                    }
                    if let Some(injector) = self.inner.fault_injector.as_ref() {
                        injector.pause_at(CrashFaultPoint::TerminalJobRegistrationAfter);
                    }
                    self.remove_pending(key, &compatibility);
                    let inner = Arc::clone(&self.inner);
                    let command = registration.take();
                    tokio::spawn(run_job(inner, key, command, sender));
                    return Ok(handle);
                }
                Admission::Duplicate(handle) => {
                    // A duplicate observes the job that owns the terminal
                    // write; its copy of the claim belongs to that owner and
                    // is released when the job converges.
                    self.remove_pending(key, &compatibility);
                    let _ = registration.take();
                    return Ok(handle);
                }
                Admission::Incompatible => {
                    return Err(registration.refuse(FinalizationError::IncompatibleCommand));
                }
                Admission::Full => {
                    if registration.begin_waiting() == 1 {
                        tracing::warn!(
                            active_jobs = self.snapshot().active_jobs,
                            capacity = self.inner.capacity,
                            waiting_registrations = 1,
                            "finalization supervisor is at capacity; terminal completions \
                             wait for a job slot instead of being refused"
                        );
                    }
                    released.await;
                }
            }
        }
    }

    fn retain_pending(&self, command: &FinalizationCommand) -> Result<bool, FinalizationError> {
        let key = command.key();
        let compatibility = command.compatibility();
        let jobs = self.inner.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = jobs.get(&key) {
            return if existing.compatibility == compatibility {
                Ok(false)
            } else {
                Err(FinalizationError::IncompatibleCommand)
            };
        }
        let mut pending = self.inner.pending.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = pending.get(&key) {
            return if existing.compatibility == compatibility {
                Ok(false)
            } else {
                Err(FinalizationError::IncompatibleCommand)
            };
        }
        pending.insert(
            key,
            RetainedCommand {
                command: command.clone(),
                compatibility,
            },
        );
        Ok(true)
    }

    fn remove_pending(&self, key: (i64, i64), compatibility: &CommandCompatibility) {
        let mut pending = self.inner.pending.lock().unwrap_or_else(|e| e.into_inner());
        if pending
            .get(&key)
            .is_some_and(|entry| &entry.compatibility == compatibility)
        {
            pending.remove(&key);
        }
    }

    fn pending_count(&self) -> usize {
        self.inner
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    fn schedule_retained(&self, key: (i64, i64)) {
        let command = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .map(|entry| entry.command.clone());
        let Some(command) = command else {
            return;
        };
        let handle = {
            let mut runtime = self
                .inner
                .runtime_handle
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if runtime.is_none() {
                *runtime = Handle::try_current().ok();
            }
            runtime.clone()
        };
        let Some(handle) = handle else {
            tracing::error!(
                "retained finalization has no runtime handle; it remains queued for reconciliation"
            );
            return;
        };
        if !self
            .inner
            .scheduled_redrives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key)
        {
            return;
        }
        let supervisor = self.clone();
        let inner = Arc::clone(&self.inner);
        handle.spawn(async move {
            let result = supervisor.register_inner(command).await;
            let retry_injected = matches!(&result, Err(FinalizationError::Injected { .. }));
            match result {
                Ok(finalization) => {
                    let _ = finalization.wait().await;
                }
                Err(error) => {
                    tracing::error!(
                        class = error.class(),
                        "re-driven finalization did not register; the durable request remains for reconciliation"
                    );
                }
            }
            inner
                .scheduled_redrives
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&key);
            if retry_injected {
                supervisor.schedule_retained(key);
            }
        });
    }

    /// One admission attempt against the job map.
    ///
    /// The duplicate check, capacity check, and insert happen under the one
    /// jobs lock, so a concurrent registration can never over-admit.
    fn admit(&self, key: (i64, i64), compatibility: &CommandCompatibility) -> Admission {
        let mut jobs = self.inner.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = jobs.get(&key) {
            if &existing.compatibility != compatibility {
                return Admission::Incompatible;
            }
            return Admission::Duplicate(FinalizationHandle {
                receiver: existing.receiver.clone(),
            });
        }
        if jobs.len() >= self.inner.capacity {
            return Admission::Full;
        }
        let (sender, receiver) = watch::channel(None);
        let terminal_reference = self
            .inner
            .terminal_owner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|owner| owner.retain_terminal_reference());
        jobs.insert(
            key,
            JobEntry {
                receiver: receiver.clone(),
                compatibility: compatibility.clone(),
                terminal_reference,
            },
        );
        Admission::Admitted {
            handle: FinalizationHandle { receiver },
            sender,
        }
    }

    pub fn snapshot(&self) -> SupervisorSnapshot {
        let active_jobs = self
            .inner
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len();
        let counters = &self.inner.counters;
        SupervisorSnapshot {
            active_jobs,
            waiting_registrations: self.pending_count(),
            capacity: self.inner.capacity,
            capacity_waits: counters.capacity_waits.load(Ordering::Relaxed),
            abandoned_registrations: counters.abandoned.load(Ordering::Relaxed),
            refused_registrations: counters.refused.load(Ordering::Relaxed),
            failed_jobs: counters.failed.load(Ordering::Relaxed),
            last_failure: self
                .inner
                .last_failure
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        }
    }

    /// Return whether two coordinator handles share one retained-finalization
    /// boundary.  The generation factory uses this to make the finite and
    /// streaming paths observably share one supervisor.
    pub fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    pub async fn drain(&self) {
        let _ = self.drain_with_timeout(Duration::from_secs(30)).await;
    }

    /// Drain retained terminal work within `timeout_duration` while
    /// preserving a typed worker failure.
    pub async fn drain_with_timeout(
        &self,
        timeout_duration: Duration,
    ) -> Result<SupervisorSnapshot, FinalizationDrainError> {
        let result = tokio::time::timeout(timeout_duration, async {
            loop {
                let snapshot = self.snapshot();
                if snapshot.active_jobs == 0 && snapshot.waiting_registrations == 0 {
                    // A failure recorded for any job this supervisor owned is
                    // reported once retained work reaches quiescence, so a
                    // drain never returns while a completion is still running.
                    // The record stays part of the supervisor's lifetime state:
                    // retirement close keeps a failed generation resident
                    // (R004) and only process exit force-closes its transports.
                    if snapshot.failed_jobs > 0 {
                        let detail = snapshot
                            .last_failure
                            .clone()
                            .unwrap_or_else(|| "finalization worker failed".to_owned());
                        return Err(FinalizationDrainError::WorkerFailure { detail });
                    }
                    return Ok(snapshot);
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        match result {
            Ok(result) => result,
            Err(_) => {
                let snapshot = self.snapshot();
                // Waiting completions are outstanding terminal work too, so
                // the timeout reports the whole retained set.
                Err(FinalizationDrainError::Timeout {
                    active_jobs: snapshot.active_jobs + snapshot.waiting_registrations,
                })
            }
        }
    }

    /// Re-drive every command already retained by this supervisor once, then
    /// return the current snapshot. This is not a database scan; startup
    /// reconciliation remains responsible for durable rows after a process
    /// restart.
    pub async fn reconcile_once(&self) -> SupervisorSnapshot {
        let keys = self
            .inner
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .copied()
            .collect::<Vec<_>>();
        for key in keys {
            self.schedule_retained(key);
        }
        tokio::task::yield_now().await;
        self.snapshot()
    }
}

fn remove_job(inner: &SupervisorInner, key: (i64, i64)) {
    let Some(entry) = inner
        .jobs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&key)
    else {
        return;
    };
    drop(entry.terminal_reference);
    // Wake every terminal completion waiting for a slot. Each waiter
    // re-checks the job map after waking, so a racing registration can
    // never over-admit.
    inner.slot_released.notify_waiters();
}

fn record_failure(inner: &SupervisorInner, detail: &str) {
    *inner.last_failure.lock().unwrap_or_else(|e| e.into_inner()) = Some(detail.to_owned());
    inner.counters.failed.fetch_add(1, Ordering::Relaxed);
}

async fn run_job(
    inner: Arc<SupervisorInner>,
    key: (i64, i64),
    command: FinalizationCommand,
    sender: watch::Sender<Option<JobOutcome>>,
) {
    if let Some(injector) = inner.fault_injector.as_ref() {
        injector.pause_at(CrashFaultPoint::TerminalJobCompletionBefore);
        if injector.should_fail(CrashFaultPoint::TerminalJobCompletionBefore) {
            let detail = format!(
                "injected crash fault at {:?}",
                CrashFaultPoint::TerminalJobCompletionBefore
            );
            record_failure(&inner, &detail);
            let _ = sender.send(Some(Err(JobFailure {
                backend_busy: false,
                detail,
            })));
            remove_job(&inner, key);
            return;
        }
    }
    let result = run_command(&inner.finalizer, command, inner.retry_delay).await;
    if let Some(injector) = inner.fault_injector.as_ref() {
        injector.pause_at(CrashFaultPoint::TerminalJobCompletionAfter);
        if injector.should_fail(CrashFaultPoint::TerminalJobCompletionAfter) {
            let detail = format!(
                "injected crash fault at {:?}",
                CrashFaultPoint::TerminalJobCompletionAfter
            );
            record_failure(&inner, &detail);
            let _ = sender.send(Some(Err(JobFailure {
                backend_busy: false,
                detail,
            })));
            remove_job(&inner, key);
            return;
        }
    }
    let output = match result {
        Ok(value) => Ok(value),
        Err(error) => {
            let detail = sanitize_detail(&error.to_string());
            record_failure(&inner, &detail);
            Err(JobFailure {
                backend_busy: matches!(&error, FinalizationError::BackendBusy),
                detail,
            })
        }
    };
    let _ = sender.send(Some(output));
    remove_job(&inner, key);
}

async fn run_command(
    finalizer: &DurableFinalizer,
    command: FinalizationCommand,
    retry_delay: Duration,
) -> Result<FinalizationResult, FinalizationError> {
    let mut last: Option<FinalizationError> = None;
    for _ in 0..3 {
        let result = match command.clone() {
            FinalizationCommand::Request {
                identity,
                data,
                claim,
            } => finalizer.finalize_request(&identity, data, claim).await,
            FinalizationCommand::FailedAttempt {
                identity,
                data,
                claim,
            } => {
                finalizer
                    .finalize_failed_attempt(&identity, data, claim)
                    .await
            }
        };
        match result {
            Ok(value) => return Ok(value),
            Err(error) => {
                // A permanent error cannot succeed on a retry: re-running it
                // only burns the bounded delay and hides the real variant
                // behind `RetryExhausted` at the call site.
                if error.is_permanent() {
                    return Err(error);
                }
                last = Some(error);
                tokio::time::sleep(retry_delay).await;
            }
        }
    }
    Err(match last {
        Some(FinalizationError::BackendBusy)
        | Some(FinalizationError::Database(DatabaseError::BackendBusy { .. })) => {
            FinalizationError::BackendBusy
        }
        Some(error) => FinalizationError::RetryExhausted(error.to_string()),
        None => FinalizationError::RetryExhausted("unknown finalization failure".into()),
    })
}

#[cfg(test)]
mod supervisor_busy_tests {
    use super::{
        DurableFinalizer, FinalizationCommand, FinalizationData, FinalizationDrainError,
        FinalizationError, FinalizationSupervisor, TestForcedFailure,
    };
    use crate::coordinator::endpoints::map_finite_error;
    use crate::coordinator::{
        CoordinatorFaultInjector, CrashFaultPoint, EndpointError, FinalizationIdentity,
        FiniteCoordinatorError,
    };
    use crate::db::{Database, DatabaseConfig};
    use crate::identity::{AttributedRequestKind, PrincipalKind};
    use axum::http::StatusCode;
    use std::sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    };
    use std::time::Duration;

    fn command(proxy_request_id: &str) -> FinalizationCommand {
        command_with_ids(proxy_request_id, 26)
    }

    fn command_with_ids(proxy_request_id: &str, request_id: i64) -> FinalizationCommand {
        FinalizationCommand::Request {
            identity: FinalizationIdentity {
                proxy_request_id: proxy_request_id.to_owned(),
                db_request_id: request_id,
                attempt_id: request_id,
                reservation_id: request_id,
                account_id: 26,
                account_name: "m026-account".to_owned(),
                provider_id: "m026-provider".to_owned(),
                model_id: "m026-model".to_owned(),
                upstream_model_id: "m026-model".to_owned(),
                client_protocol: "openai".to_owned(),
                upstream_protocol: "openai".to_owned(),
                attempt_number: 1,
                user_id: None,
                credential_id: None,
                auth_epoch: None,
                principal_kind: PrincipalKind::LegacySharedKey,
                request_kind: AttributedRequestKind::Logical,
                parent_proxy_request_id: None,
            },
            data: FinalizationData::default(),
            claim: None,
        }
    }

    fn supervisor_with(failure: TestForcedFailure, database: Database) -> FinalizationSupervisor {
        FinalizationSupervisor::with_capacity(
            DurableFinalizer::new(database).with_forced_failure(failure),
            1,
        )
        .with_retry_delay(Duration::ZERO)
    }

    #[tokio::test]
    async fn backend_busy_survives_register_and_wait_and_maps_to_overload() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("test database opens");
        let supervisor = supervisor_with(TestForcedFailure::BackendBusy, database.clone());
        let handle = supervisor
            .register(command("m026-busy"))
            .await
            .expect("busy completion registers");
        let error = handle.wait().await.expect_err("busy finalization fails");
        assert!(matches!(error, FinalizationError::BackendBusy));
        assert_eq!(error.class(), "backend_busy");
        assert!(!error.is_permanent());

        let endpoint = map_finite_error(FiniteCoordinatorError::Finalization(error));
        assert!(matches!(endpoint, EndpointError::BackendBusy));
        assert_eq!(endpoint.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(endpoint.retry_after_seconds(), Some(5));
        assert_eq!(endpoint.to_string(), "Service temporarily busy");

        let snapshot = supervisor.snapshot();
        assert_eq!(snapshot.failed_jobs, 1);
        assert!(
            snapshot
                .last_failure
                .as_deref()
                .is_some_and(|detail| detail.contains("database pool saturation")),
            "the bounded failure detail is retained for diagnostics"
        );
        database.close().await.expect("test database closes");
    }

    #[tokio::test]
    async fn non_busy_database_failure_stays_retry_exhausted() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("test database opens");
        let supervisor = supervisor_with(TestForcedFailure::DatabaseUnavailable, database.clone());
        let handle = supervisor
            .register(command("m026-unavailable"))
            .await
            .expect("non-busy completion registers");
        let error = handle
            .wait()
            .await
            .expect_err("non-busy finalization fails");
        let detail = match &error {
            FinalizationError::RetryExhausted(detail) => detail.clone(),
            other => panic!("expected retry exhaustion, got {other:?}"),
        };
        assert!(detail.contains("database backend unavailable"), "{detail}");
        assert_eq!(error.class(), "retry_exhausted");

        let endpoint = map_finite_error(FiniteCoordinatorError::Finalization(error));
        assert!(matches!(endpoint, EndpointError::Finalization));
        assert_eq!(endpoint.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(endpoint.retry_after_seconds(), None);
        database.close().await.expect("test database closes");
    }

    #[tokio::test]
    async fn recorded_failure_surfaces_from_an_idle_drain() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("test database opens");
        let supervisor = supervisor_with(TestForcedFailure::BackendBusy, database.clone());
        let handle = supervisor
            .register(command("m027-recorded-failure"))
            .await
            .expect("failing completion registers");
        let failure = handle.wait().await.expect_err("the completion fails");
        assert!(matches!(failure, FinalizationError::BackendBusy));

        let error = supervisor
            .drain_with_timeout(Duration::from_secs(5))
            .await
            .expect_err("a generation with a recorded failure reports it on close");
        match error {
            FinalizationDrainError::WorkerFailure { detail } => {
                assert!(
                    detail.contains("database pool saturation"),
                    "the bounded failure detail is retained: {detail}"
                );
            }
            other => panic!("unexpected drain result: {other:?}"),
        }
        let snapshot = supervisor.snapshot();
        assert_eq!(snapshot.active_jobs, 0);
        assert_eq!(snapshot.waiting_registrations, 0);
        assert_eq!(snapshot.failed_jobs, 1);
        assert!(snapshot.last_failure.is_some());
        database.close().await.expect("test database closes");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn recorded_failure_waits_for_retained_work_to_reach_quiescence() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("test database opens");
        let barrier = Arc::new(Barrier::new(2));
        let entered = Arc::new(AtomicBool::new(false));
        let supervisor = FinalizationSupervisor::with_capacity(
            DurableFinalizer::new(database.clone())
                .with_forced_failure(TestForcedFailure::BackendBusy),
            2,
        )
        .with_retry_delay(Duration::ZERO)
        .with_fault_injector(CoordinatorFaultInjector::block_once_at(
            CrashFaultPoint::TerminalJobCompletionBefore,
            Arc::clone(&barrier),
            Arc::clone(&entered),
        ));
        let paused = supervisor
            .register(command_with_ids("m027-paused-completion", 27))
            .await
            .expect("paused completion registers");
        tokio::time::timeout(Duration::from_secs(5), async {
            while !entered.load(Ordering::Acquire) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("first terminal job paused before completion bookkeeping");

        // The second job does not hit the one-shot pause; it fails and records
        // a prior failure while the first job is still active.
        let failed = supervisor
            .register(command_with_ids("m027-recorded-failure", 28))
            .await
            .expect("failing completion registers");
        let failure = failed.wait().await.expect_err("the completion fails");
        assert!(matches!(failure, FinalizationError::BackendBusy));
        let snapshot = supervisor.snapshot();
        assert_eq!(snapshot.failed_jobs, 1);
        assert_eq!(snapshot.active_jobs, 1);

        let mut drain = std::pin::pin!(supervisor.drain_with_timeout(Duration::from_secs(5)));
        tokio::select! {
            biased;
            result = drain.as_mut() => {
                panic!("drain returned while retained work was still active: {result:?}")
            }
            _ = tokio::task::yield_now() => {}
        }
        barrier.wait();
        let error = drain
            .as_mut()
            .await
            .expect_err("the recorded failure surfaces after quiescence");
        assert!(
            matches!(error, FinalizationDrainError::WorkerFailure { .. }),
            "unexpected drain result: {error:?}"
        );
        let failure = paused
            .wait()
            .await
            .expect_err("the paused completion fails as well");
        assert!(matches!(failure, FinalizationError::BackendBusy));
        let snapshot = supervisor.snapshot();
        assert_eq!(snapshot.active_jobs, 0);
        assert_eq!(snapshot.failed_jobs, 2);
        database.close().await.expect("test database closes");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn failure_during_active_drain_surfaces_worker_failure() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("test database opens");
        let barrier = Arc::new(Barrier::new(2));
        let entered = Arc::new(AtomicBool::new(false));
        let supervisor = FinalizationSupervisor::with_capacity(
            DurableFinalizer::new(database.clone())
                .with_forced_failure(TestForcedFailure::BackendBusy),
            1,
        )
        .with_retry_delay(Duration::ZERO)
        .with_fault_injector(CoordinatorFaultInjector::block_once_at(
            CrashFaultPoint::TerminalJobCompletionBefore,
            Arc::clone(&barrier),
            Arc::clone(&entered),
        ));
        let handle = supervisor
            .register(command("m027-in-flight-failure"))
            .await
            .expect("paused completion registers");
        tokio::time::timeout(Duration::from_secs(5), async {
            while !entered.load(Ordering::Acquire) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("terminal job paused before completion bookkeeping");

        let mut drain = std::pin::pin!(supervisor.drain_with_timeout(Duration::from_secs(5)));
        tokio::select! {
            biased;
            result = drain.as_mut() => {
                panic!("drain completed while the terminal job was paused: {result:?}")
            }
            _ = tokio::task::yield_now() => {}
        }
        barrier.wait();
        let error = drain
            .as_mut()
            .await
            .expect_err("in-drain finalization failure surfaces as WorkerFailure");
        assert!(
            matches!(error, FinalizationDrainError::WorkerFailure { .. }),
            "unexpected drain result: {error:?}"
        );
        let failure = handle
            .wait()
            .await
            .expect_err("the completion itself fails");
        assert!(matches!(failure, FinalizationError::BackendBusy));
        database.close().await.expect("test database closes");
    }
}
