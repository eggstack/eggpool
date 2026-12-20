//! Pure inbound request admission, sizing, and body preparation.
//!
//! This module deliberately stops before routing or provider submission.  It
//! owns the bounded parse and the values that later layers may safely reuse.

pub mod admission;
pub(crate) mod admission_facts;
pub(crate) mod admission_fairness;
pub mod body;
pub mod embeddings;
pub mod limits;
pub(crate) mod resource_budget;
pub(crate) mod token_rate;

pub use admission::{
    AdmissionError, AdmissionOptions, AdmittedRequest, BudgetAdmissionFacts,
    CompactAdmittedRequest, NativeFeatureSummary, NativeRequestPreservation, StaticRoutingFacts,
    admit_compact_request, admit_request, affinity_identity_input, budget_admission_facts,
    has_compaction_trigger, routing_request_facts, thinking_requirement_from_intent,
    validate_responses_stateless_policy,
};
pub(crate) use admission_fairness::{
    AdmissionFairnessDecision, AdmissionFairnessLimiter, resolve_effective_policy,
};
pub(crate) use token_rate::{TokenRateAdmission, TokenRateDecision, TokenRateLimiter};

pub(crate) use admission::{
    ParsedRequestBody, admit_compact_parsed_request, admit_parsed_request,
    canonical_request_from_object, parse_request_body_off_thread,
};
pub use body::{
    BodyEncodingError, EncodedJsonBody, encode_compact_json, encode_compact_json_bounded,
};
pub use limits::{
    CONTEXT_ESTIMATE_MIN_TOKENS, DEFAULT_MAX_REQUEST_BODY_BYTES, LimitError, MAX_AUDIO_BYTES,
    MAX_CACHE_MARKER_BYTES, MAX_ESTIMATED_INPUT_TOKENS, MAX_IMAGE_BYTES, MAX_MEDIA_AGGREGATE_BYTES,
    MAX_MEDIA_ITEMS, MAX_MEDIA_TYPE_BYTES, MAX_MEDIA_URI_BYTES, MAX_PDF_BYTES,
    MAX_PROVIDER_REQUEST_BODY_BYTES, MAX_SSE_FRAME_BYTES, base64_definitely_exceeds,
    estimate_context_input_tokens, estimate_input_tokens, estimate_json_value_tokens,
    estimate_reservation_tokens, provider_request_body_limit, requested_output_tokens,
    valid_reference, validate_base64, validate_media_type,
};
