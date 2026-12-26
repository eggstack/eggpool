//! Request coordinator boundaries.
//!
//! Durable publication follows local account selection. Provider dispatch,
//! wire negotiation, retries, and terminal finalization remain explicit
//! coordinator responsibilities with separate ownership boundaries.

mod attempt;
mod endpoints;
mod failure;
mod finalization;
mod finite;
mod publication;
mod reconciliation;
mod semantic;
mod streaming;
mod wire_resolver;

// The routing owner exposes its servable projection so the operator
// surfaces read the same set the public pages read, rather than a second
// definition of what this instance can serve.
pub(crate) use endpoints::servable_model_ids_from_pairs;

pub use attempt::{
    AttemptBuilder, AttemptError, AttemptInput, AttemptPreparation, PreparedUpstreamAttempt,
    UpstreamResponseEvidence,
};
pub use failure::{
    EffectLedger, EffectLedgerError, FailureCategory, FailureDecisionEngine, FailureEffects,
    FailureObservation, FailureSource, NextAction, ProviderModelPresence, RetryPolicy, RetryScope,
    classify, is_wire_rejection_signal, parse_retry_after, retry_after_from_headers,
};
#[cfg(test)]
pub(crate) use finalization::TestForcedFailure;
pub use finalization::{
    DurableFinalizer, FinalizationCommand, FinalizationData, FinalizationDrainError,
    FinalizationError, FinalizationHandle, FinalizationOutcome, FinalizationProgress,
    FinalizationResult, FinalizationSupervisor, SupervisorSnapshot, TerminalReference,
    TerminalReferenceOwner,
};
pub use finite::{
    ClientResponseHeaders, DownstreamResult, FiniteClientResponse, FiniteCoordinator,
    FiniteCoordinatorError, FiniteExecution, FiniteRequest, ResponseHandoffState,
    filter_response_headers, remote_compaction_capable,
};

pub(crate) use publication::PublishedAttemptGuard;
pub use publication::{
    FinalizationIdentity, PostCommitInterruption, PublicationError, PublicationFaultInjector,
    PublicationInput, PublicationOutcome, PublicationService, PublicationStage, PublishedAttempt,
    RuntimePublicationReceipt, budget_proof_for_claim, spend_source_disagreements,
};

pub use reconciliation::{
    CoordinatorFaultInjector, CrashFaultPoint, CrashReconciler, DEFAULT_RECONCILIATION_BATCH_LIMIT,
    MAX_RECONCILIATION_BATCH_LIMIT, ReconciliationClassification, ReconciliationConfig,
    ReconciliationError, ReconciliationReport,
};

pub use streaming::{
    OUTCOME_CLIENT_CANCELLED, OUTCOME_COMPLETED_CANONICAL, OUTCOME_COMPLETED_COMPATIBILITY,
    OUTCOME_EMPTY_EOF, OUTCOME_FIRST_BYTE_TIMEOUT, OUTCOME_IDLE_TIMEOUT, OUTCOME_MALFORMED_EOF,
    OUTCOME_PREMATURE_EOF_BEFORE_BODY, OUTCOME_PREMATURE_EOF_MIDSTREAM,
    OUTCOME_RESPONSE_HEADER_TIMEOUT, OUTCOME_TERMINAL_FAILURE, OUTCOME_TERMINAL_INCOMPLETE,
    OUTCOME_UPSTREAM_MIDSTREAM_ERROR, StreamChunkError, StreamClientHeaders, StreamDiagnosticEvent,
    StreamDiagnostics, StreamDiagnosticsSnapshot, StreamPhase, StreamRequest, StreamTimeoutPolicy,
    StreamingCoordinator, StreamingCoordinatorError, StreamingExecution,
};

pub(crate) use endpoints::{
    AdmissionContext, build_inference_state_with_shared,
    build_inference_state_with_shared_and_accounts, compile_provider_profiles,
    execute_compact_finite_attributed_with_context, execute_embeddings_attributed_with_context,
    execute_endpoint_attributed_with_context,
};
pub use endpoints::{
    EndpointError, EndpointExecution, InferenceOperation, InferenceOutcome, InferenceState,
    ResolvedInference, VirtualResolution, build_stream_response_headers, endpoint_error_body,
    endpoint_error_body_for, execute_compact_finite, execute_endpoint, execute_finite,
    execute_stream, new_proxy_request_id, parse_provider_qualified_model,
    validate_responses_stateless,
};
pub use semantic::{
    ModelSelection, SELECTOR_MAX_RESPONSE_BYTES, SelectionSource, SelectorDiagnostics,
    SelectorFallback, SelectorPrompt, SemanticSelector, build_semantic_view, compile_repair_prompt,
    compile_selector_prompt, normalize_selector_text, parse_route_id, truncate_utf8,
};

pub use wire_resolver::{
    NegotiationLease, NegotiationResult, NegotiationRole, WireCandidate, WireResolution,
    WireResolver, WireResolverConfig, WireResolverConfigError, WireResolverPolicyStage,
    WireResolverSnapshot,
};
