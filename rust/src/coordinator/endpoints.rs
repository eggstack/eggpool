//! Public inference endpoint adapter.
//!
//! Thin boundary between Axum handlers and the request coordinators. Handlers
//! must not contain routing, retry, or finalization loops: they build/admit
//! the request, derive routing facts, invoke one coordinator entry point, and
//! hand back the finite/stream response object.
//!
//! This module owns:
//!
//! - client-surface mapping for the three production inference routes;
//! - protocol-shaped error envelopes (OpenAI vs Anthropic);
//! - Responses stateless validation (compatibility parity);
//! - provider-qualified model parsing (`model/provider`);
//! - exact virtual-alias resolution before concrete parsing;
//! - semantic-selector dispatch with recursion guard, bounded budgets,
//!   deterministic fallback, and affinity commit per D007;
//! - single finite/stream coordinator invocation.
//!
//! Authentication, request-body ceilings, content-type handling, and SSE
//! framing remain the handler/server boundary. No secret, prompt, response
//! body, or session identity enters diagnostics or `Debug` beyond lengths
//! and counts.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use bytes::Bytes;
use http::{HeaderMap, HeaderValue, StatusCode};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::{
    accounts::{AccountRegistry, CredentialStore},
    catalog::{CatalogService, ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{Config, ProviderConfig},
    coordination::SharedCoordination,
    db::{Account, Database, domains::usage::UsageWindowRepository},
    health::{AccountBackoffRepository, HealthManager, ModelQuarantine, ModelQuarantineRepository},
    model_router::{
        AffinitySelection, CompiledModelRouter, ModelRouterAffinity, ModelRouterRegistry,
    },
    providers::ProviderClientPool,
    quota::{AccountQuota, QuotaEstimator},
    request::{
        AdmissionError, ParsedRequestBody, StaticRoutingFacts, admit_compact_parsed_request,
        admit_parsed_request, canonical_request_from_object, parse_request_body_off_thread,
        validate_responses_stateless_policy,
    },
    routing::{
        DurableHealth, EligibilityPolicy, RoutingRequestFacts, RoutingRouter, SharedVisibility,
    },
    wire::{
        ConfiguredWireProfile, WireCodecId, WireProfileDefinition, WireProfileRegistry,
        WireRuntime, WireSurface, configured_profiles, ir::ClientSurface,
    },
};

use super::{
    AttemptBuilder, DurableFinalizer, FinalizationError, FinalizationSupervisor, FiniteCoordinator,
    FiniteExecution, FiniteRequest, PublicationService, RetryPolicy, StreamRequest,
    StreamingCoordinator, StreamingExecution, WireResolver,
    semantic::{SelectionSource, SemanticSelector},
};

/// Maximum client error body (matches finite/streaming coordinator bound).
const MAX_CLIENT_ERROR_BYTES: usize = 512;

/// Distinct model-facing operation for one inference request.
///
/// `Generate` is an ordinary assistant completion; `Compact` is a
/// remote-compaction operation whose output replaces retained history. The
/// distinction drives admission, wire preparation, upstream path selection,
/// and result validation while reusing the normal provider selection,
/// failure isolation, health effects, quota/accounting, bounded-body, and
/// cancellation ownership. It carries no prompt, history, or summary content
/// and never implies stored conversations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InferenceOperation {
    #[default]
    Generate,
    Compact,
    Embedding,
}

impl InferenceOperation {
    /// Bounded, secret-free operation label for diagnostics and metrics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Generate => "generate",
            Self::Compact => "compact",
            Self::Embedding => "embedding",
        }
    }
}

/// Thin endpoint error mapped to a protocol-shaped HTTP response.
#[derive(Debug, Error)]
pub enum EndpointError {
    #[error("Invalid JSON")]
    InvalidJson,
    #[error("Missing model field")]
    MissingModel,
    #[error("{0}")]
    StatelessViolation(String),
    #[error("Invalid stream value: must be a boolean")]
    InvalidStream,
    #[error("Request could not be admitted")]
    Admission,
    #[error("No eligible account was available")]
    NoEligibleRoute,
    #[error(
        "Remote compaction is not supported by any eligible provider surface; set supports_remote_compaction_v1 and compact_path_template on the provider wire surface"
    )]
    RemoteCompactionUnsupported,
    #[error("no provider explicitly qualifies for embeddings on this model")]
    EmbeddingsUnsupported,
    #[error("Unknown provider {provider_id:?}")]
    MissingProvider { provider_id: String },
    #[error("No configured wire profile for provider {provider_id:?}")]
    MissingWireProfile { provider_id: String },
    #[error("Request body too large")]
    BodyTooLarge,
    #[error("Duplicate request identity")]
    PublicationConflict,
    #[error("Authentication changed")]
    PrincipalChanged,
    #[error("Model is not authorized")]
    ModelForbidden,
    #[error("embedding model aliases are not supported")]
    EmbeddingAliasUnsupported,
    #[error("invalid embedding request encoding")]
    InvalidEmbeddingRequest,
    #[error("User budget limit reached")]
    BudgetExceeded,
    #[error(
        "Hard budget cannot be enforced: include a positive output cap supported by this API, and configure an operator tariff when a hard USD limit applies"
    )]
    BudgetNotEnforceable,
    #[error("Insufficient prepaid balance or plan allowance")]
    InsufficientFunds {
        /// The account's default top-up amount, when one is configured.
        topup_hint_microdollars: Option<i64>,
    },
    #[error("Model pricing is not configured")]
    ModelNotPriced,
    #[error("Routing claim failed")]
    Claim,
    #[error("Provider attempt failed")]
    Attempt,
    #[error("Finalization failed")]
    Finalization,
    #[error("Service temporarily busy")]
    BackendBusy,
    #[error("Internal effect application failed")]
    Internal,
    #[error("Routing policy is unavailable")]
    RoutingPolicyUnavailable,
}

impl From<AdmissionError> for EndpointError {
    fn from(error: AdmissionError) -> Self {
        match error {
            AdmissionError::BodyTooLarge { .. } => Self::BodyTooLarge,
            AdmissionError::InvalidJson(_) | AdmissionError::TopLevelNotObject => Self::InvalidJson,
            AdmissionError::StatefulResponsesFeature { field: "previous_response_id" } => {
                Self::StatelessViolation(
                    "EggPool's /v1/responses is stateless only; previous_response_id is not supported."
                        .into(),
                )
            }
            AdmissionError::StatefulResponsesFeature { field: "conversation" } => {
                Self::StatelessViolation(
                    "EggPool's /v1/responses is stateless only; conversation references are not supported."
                        .into(),
                )
            }
            AdmissionError::StatefulResponsesFeature { field: "store" } => {
                Self::StatelessViolation(
                    "EggPool's /v1/responses is stateless only; store=true is not supported."
                        .into(),
                )
            }
            AdmissionError::StatefulResponsesFeature { field: "background" } => {
                Self::StatelessViolation(
                    "EggPool's /v1/responses is stateless only; background=true is not supported."
                        .into(),
                )
            }
            AdmissionError::InvalidField { field: "stream" } => Self::InvalidStream,
            _ => Self::Admission,
        }
    }
}

impl From<crate::model_router::AffinityError> for EndpointError {
    // Both affinity failures are static (no dynamic context beyond the
    // variant), so they share the thin `Attempt` mapping.
    fn from(_: crate::model_router::AffinityError) -> Self {
        Self::Attempt
    }
}

impl EndpointError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::InvalidJson
            | Self::MissingModel
            | Self::StatelessViolation(_)
            | Self::InvalidStream
            | Self::InvalidEmbeddingRequest
            | Self::Admission
            | Self::EmbeddingAliasUnsupported => StatusCode::BAD_REQUEST,
            Self::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::PrincipalChanged => StatusCode::UNAUTHORIZED,
            Self::ModelForbidden => StatusCode::FORBIDDEN,
            Self::BudgetExceeded | Self::BudgetNotEnforceable => StatusCode::TOO_MANY_REQUESTS,
            // Funded accounting is a payment condition, not a rate limit: the
            // client can resolve it by adding balance and retrying.
            Self::InsufficientFunds { .. } => StatusCode::PAYMENT_REQUIRED,
            Self::NoEligibleRoute
            | Self::Attempt
            | Self::RoutingPolicyUnavailable
            | Self::BackendBusy => StatusCode::SERVICE_UNAVAILABLE,
            // The endpoint exists and is implemented, but no eligible provider
            // surface advertises the capability it needs. That is a missing
            // capability, not a temporarily unavailable route, so it carries
            // its own status instead of the generic 503.
            Self::RemoteCompactionUnsupported => StatusCode::NOT_IMPLEMENTED,
            Self::EmbeddingsUnsupported => StatusCode::NOT_IMPLEMENTED,
            Self::Claim | Self::Finalization => StatusCode::INTERNAL_SERVER_ERROR,
            Self::MissingProvider { .. } | Self::MissingWireProfile { .. } | Self::Internal => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
            Self::PublicationConflict | Self::ModelNotPriced => StatusCode::CONFLICT,
        }
    }

    /// Bounded client retry hint for an endpoint error, if the error reports
    /// one. Only the PostgreSQL overload boundary reports a hint today.
    pub fn retry_after_seconds(&self) -> Option<u64> {
        match self {
            Self::BackendBusy => Some(5),
            _ => None,
        }
    }
}

/// Render a protocol-shaped error body (Python parity).
///
/// `message` is client-visible: every new `EndpointError` variant (and every
/// new caller of this function) must be reviewed as client-visible text.
/// Keep model ids, paths, provider detail, and credentials out of it; the
/// bounded terminal data (not this body) carries diagnostic classes.
pub fn endpoint_error_body(surface: ClientSurface, message: &str) -> Vec<u8> {
    let value = if surface == ClientSurface::Messages {
        json!({
            "type": "error",
            "error": {"type": "api_error", "message": message}
        })
    } else {
        json!({
            "error": {"message": message, "type": "upstream_error"}
        })
    };
    let body = serde_json::to_vec(&value)
        .unwrap_or_else(|_| b"{\"error\":{\"type\":\"upstream_error\"}}".to_vec());
    body.into_iter().take(MAX_CLIENT_ERROR_BYTES).collect()
}

/// Render stable machine-readable codes for budget and capability decisions
/// while keeping the generic envelope used by other endpoint errors.
pub fn endpoint_error_body_for(surface: ClientSurface, error: &EndpointError) -> Vec<u8> {
    // The refusal carries one machine-readable fact the client acts on: how
    // much the account would top up by default. It is a configuration amount,
    // never an account balance, and it is omitted when nothing is configured.
    if let EndpointError::InsufficientFunds {
        topup_hint_microdollars,
    } = error
    {
        let mut error_body = serde_json::Map::new();
        error_body.insert(
            "message".to_owned(),
            json!("Insufficient prepaid balance or plan allowance"),
        );
        error_body.insert("code".to_owned(), json!("insufficient_balance"));
        if let Some(hint) = topup_hint_microdollars {
            error_body.insert("topup_hint_microdollars".to_owned(), json!(hint));
        }
        let value = if surface == ClientSurface::Messages {
            json!({
                "type": "error",
                "error": {
                    "type": "api_error",
                    "message": "Insufficient prepaid balance or plan allowance",
                    "code": "insufficient_balance",
                    "topup_hint_microdollars": topup_hint_microdollars,
                }
            })
        } else {
            json!({ "error": Value::Object(error_body) })
        };
        return serde_json::to_vec(&value)
            .unwrap_or_else(|_| b"{\"error\":{\"type\":\"upstream_error\"}}".to_vec());
    }
    let stable_code = match error {
        EndpointError::BudgetExceeded => Some(("budget_exceeded", "User budget limit reached")),
        EndpointError::BudgetNotEnforceable => Some((
            "hard_budget_not_enforceable",
            "Hard budget cannot be enforced: include a positive output cap supported by this API, and configure an operator tariff when a hard USD limit applies",
        )),
        // The capability message names only the operator-facing configuration
        // keys. It carries no account name, credential material, provider
        // secret configuration, or request body material.
        EndpointError::RemoteCompactionUnsupported => Some((
            "remote_compaction_unsupported",
            "Remote compaction is not supported by any eligible provider surface; set supports_remote_compaction_v1 and compact_path_template on the provider wire surface",
        )),
        EndpointError::EmbeddingsUnsupported => Some((
            "embeddings_unsupported",
            "No provider has an explicitly qualified embeddings model and endpoint",
        )),
        EndpointError::InvalidEmbeddingRequest => Some((
            "invalid_embedding_request",
            "The embeddings request uses an unsupported encoding format",
        )),
        EndpointError::ModelNotPriced => Some((
            "model_not_priced",
            "This model is not priced by the operator",
        )),
        EndpointError::BackendBusy => Some(("service_busy", "Service temporarily busy")),
        _ => None,
    };
    let Some((code, message)) = stable_code else {
        return endpoint_error_body(surface, &error.to_string());
    };
    let value = if surface == ClientSurface::Messages {
        json!({
            "type": "error",
            "error": {"type": "api_error", "message": message, "code": code}
        })
    } else {
        json!({
            "error": {"message": message, "type": "upstream_error", "code": code}
        })
    };
    serde_json::to_vec(&value)
        .unwrap_or_else(|_| b"{\"error\":{\"type\":\"upstream_error\"}}".to_vec())
}

/// Validate the stateless Responses contract (Python parity).
///
/// Returns a rejection message when stateful fields are present; `None`
/// means the payload is stateless and may continue.
pub fn validate_responses_stateless(payload: &Map<String, Value>) -> Option<String> {
    match validate_responses_stateless_policy(payload) {
        Ok(()) => None,
        Err(AdmissionError::StatefulResponsesFeature {
            field: "previous_response_id",
        }) => Some(
            "EggPool's /v1/responses is stateless only; previous_response_id is not supported."
                .into(),
        ),
        Err(AdmissionError::StatefulResponsesFeature {
            field: "conversation",
        }) => Some(
            "EggPool's /v1/responses is stateless only; conversation references are not supported."
                .into(),
        ),
        Err(AdmissionError::StatefulResponsesFeature { field: "store" }) => {
            Some("EggPool's /v1/responses is stateless only; store=true is not supported.".into())
        }
        Err(AdmissionError::StatefulResponsesFeature {
            field: "background",
        }) => Some(
            "EggPool's /v1/responses is stateless only; background=true is not supported.".into(),
        ),
        Err(AdmissionError::InvalidField { field: "store" }) => {
            Some("EggPool's /v1/responses is stateless only; store must be a boolean.".into())
        }
        Err(_) => Some("EggPool's /v1/responses stateless policy rejected the request.".into()),
    }
}

/// Parse `model/provider` into `(model_id, provider_id)`.
///
/// Legacy qualifier-only helper retained for callers and tests. Production
/// request resolution uses `RoutingRouter::resolve_model_reference`, which
/// gives an exact catalog id precedence over this final-slash qualifier rule.
pub fn parse_provider_qualified_model(
    model: &str,
    known_providers: &BTreeSet<String>,
) -> (String, Option<String>) {
    ModelCatalogCache::parse_model_provider(model, known_providers)
}

/// Shared inference dependencies for one immutable generation.
///
/// Cloned into Axum state; all interior coordination state (router claims,
/// wire resolver, affinity, finalization supervisor) is already shared and
/// bounded by its owning module.
#[derive(Clone)]
pub struct InferenceState {
    finite: FiniteCoordinator,
    streaming: StreamingCoordinator,
    registry: ModelRouterRegistry,
    affinity: Arc<ModelRouterAffinity>,
    known_providers: BTreeSet<String>,
    routing_inputs: [StaticRoutingFacts; 3],
    max_body_bytes: usize,
    router: RoutingRouter,
    catalog_service: Option<Arc<CatalogService>>,
    model_policy: Option<crate::model_policy::ModelPolicyService>,
    routing_policy: Option<crate::routing_policy::RoutingPolicyService>,
}

impl std::fmt::Debug for InferenceState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InferenceState")
            .field("known_providers", &self.known_providers)
            .field("max_body_bytes", &self.max_body_bytes)
            .field("virtual_models", &self.registry.len())
            .finish()
    }
}

impl InferenceState {
    pub fn from_parts(
        finite: FiniteCoordinator,
        streaming: StreamingCoordinator,
        registry: ModelRouterRegistry,
        affinity: Arc<ModelRouterAffinity>,
        known_providers: BTreeSet<String>,
        max_body_bytes: usize,
        router: RoutingRouter,
    ) -> Self {
        Self::from_parts_with_catalog_service(
            finite,
            streaming,
            registry,
            affinity,
            known_providers,
            max_body_bytes,
            router,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_parts_with_catalog_service(
        finite: FiniteCoordinator,
        streaming: StreamingCoordinator,
        registry: ModelRouterRegistry,
        affinity: Arc<ModelRouterAffinity>,
        known_providers: BTreeSet<String>,
        max_body_bytes: usize,
        router: RoutingRouter,
        catalog_service: Option<Arc<CatalogService>>,
    ) -> Self {
        Self::from_parts_with_model_policy(
            finite,
            streaming,
            registry,
            affinity,
            known_providers,
            max_body_bytes,
            router,
            catalog_service,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_parts_with_model_policy(
        finite: FiniteCoordinator,
        streaming: StreamingCoordinator,
        registry: ModelRouterRegistry,
        affinity: Arc<ModelRouterAffinity>,
        known_providers: BTreeSet<String>,
        max_body_bytes: usize,
        router: RoutingRouter,
        catalog_service: Option<Arc<CatalogService>>,
        model_policy: Option<crate::model_policy::ModelPolicyService>,
    ) -> Self {
        let routing_inputs = [
            static_routing_facts(&known_providers, ClientSurface::ChatCompletions),
            static_routing_facts(&known_providers, ClientSurface::Responses),
            static_routing_facts(&known_providers, ClientSurface::Messages),
        ];
        Self {
            finite,
            streaming,
            registry,
            affinity,
            known_providers,
            routing_inputs,
            max_body_bytes: max_body_bytes.max(1),
            router,
            catalog_service,
            model_policy,
            routing_policy: None,
        }
    }

    /// Attach the process-owned routing policy service. Production generation
    /// construction always attaches it; embedded callers that omit it keep the
    /// configuration baseline.
    pub fn with_routing_policy(
        mut self,
        service: crate::routing_policy::RoutingPolicyService,
    ) -> Self {
        self.routing_policy = Some(service);
        self
    }

    /// Resolve the immutable policy snapshot for one request.
    pub async fn routing_policy_snapshot(
        &self,
    ) -> Result<Arc<crate::routing_policy::RoutingPolicySnapshot>, EndpointError> {
        match self.routing_policy.as_ref() {
            Some(service) => service
                .snapshot()
                .await
                .map_err(|_| EndpointError::RoutingPolicyUnavailable),
            None => Ok(Arc::new(
                crate::routing_policy::RoutingPolicySnapshot::default(),
            )),
        }
    }

    /// Evaluate a policy snapshot against a model reference exactly as
    /// admission resolves it: an exact catalog id wins over the
    /// `model/provider` qualifier, and a final segment naming a configured
    /// provider never re-splits an exact catalog id.
    pub fn policy_allows_reference(
        &self,
        policy: &crate::model_policy::ModelPolicySnapshot,
        reference: &str,
    ) -> bool {
        let (model_id, provider_id) = self
            .router
            .resolve_model_reference(reference, &self.known_providers);
        policy.allows(&model_id, provider_id.as_deref())
    }

    pub fn registry(&self) -> &ModelRouterRegistry {
        &self.registry
    }

    pub fn affinity(&self) -> &ModelRouterAffinity {
        &self.affinity
    }

    pub fn affinity_handle(&self) -> Arc<ModelRouterAffinity> {
        Arc::clone(&self.affinity)
    }

    pub fn known_providers(&self) -> &BTreeSet<String> {
        &self.known_providers
    }

    pub fn active_request_count(&self, account: &str) -> i64 {
        self.router.active_request_count(account)
    }

    pub fn finite_coordinator(&self) -> FiniteCoordinator {
        self.finite.clone()
    }

    pub fn streaming_coordinator(&self) -> StreamingCoordinator {
        self.streaming.clone()
    }

    pub fn finalization_supervisor(&self) -> FinalizationSupervisor {
        self.finite.finalization_supervisor()
    }

    pub fn wire_resolver(&self) -> WireResolver {
        self.finite.wire_resolver()
    }

    pub fn router_handle(&self) -> RoutingRouter {
        self.router.clone()
    }

    pub fn catalog_model_ids(&self) -> Vec<String> {
        self.router.catalog_model_ids()
    }

    pub fn discovery_model_ids(&self) -> Vec<String> {
        let mut models = self.catalog_model_ids();
        models.extend(self.registry.virtual_model_ids().map(str::to_owned));
        models.sort();
        models.dedup();
        models
    }

    pub fn authorized_discovery_model_ids(
        &self,
        policy: &crate::model_policy::ModelPolicySnapshot,
    ) -> Vec<String> {
        let mut models = self
            .catalog_model_ids()
            .into_iter()
            .filter(|model_id| self.policy_allows_reference(policy, model_id))
            .collect::<Vec<_>>();
        models.extend(self.authorized_virtual_model_ids(policy));
        models.sort();
        models.dedup();
        models
    }

    pub fn authorized_virtual_model_ids(
        &self,
        policy: &crate::model_policy::ModelPolicySnapshot,
    ) -> Vec<String> {
        self.registry
            .virtual_model_ids()
            .filter(|model_id| {
                let Some(router) = self.registry.get(model_id) else {
                    return false;
                };
                policy.allows(model_id, None)
                    && self.policy_allows_reference(policy, &router.selector_model)
                    && router
                        .routes
                        .iter()
                        .any(|route| self.policy_allows_reference(policy, &route.model))
            })
            .map(str::to_owned)
            .collect()
    }

    /// Discovery ids under the requested exposure projection.
    ///
    /// Consolidated mode keeps the canonical model ids; separate mode
    /// advertises one qualified id per enabled provider-model pair plus the
    /// virtual aliases, which are not provider-owned.
    pub fn discovery_model_ids_with(
        &self,
        policy: &crate::routing_policy::RoutingPolicySnapshot,
    ) -> Vec<String> {
        match policy.exposure_mode() {
            crate::db::routing_policy::ExposureMode::Consolidated => self.discovery_model_ids(),
            crate::db::routing_policy::ExposureMode::Separate => {
                let mut models = self.qualified_model_ids(policy, None);
                models.extend(self.registry.virtual_model_ids().map(str::to_owned));
                models.sort();
                models.dedup();
                models
            }
        }
    }

    /// Authorized discovery ids under the requested exposure projection.
    pub fn authorized_discovery_model_ids_with(
        &self,
        policy: &crate::routing_policy::RoutingPolicySnapshot,
        snapshot: &crate::model_policy::ModelPolicySnapshot,
    ) -> Vec<String> {
        match policy.exposure_mode() {
            crate::db::routing_policy::ExposureMode::Consolidated => {
                self.authorized_discovery_model_ids(snapshot)
            }
            crate::db::routing_policy::ExposureMode::Separate => {
                let mut models = self.qualified_model_ids(policy, Some(snapshot));
                models.extend(self.authorized_virtual_model_ids(snapshot));
                models.sort();
                models.dedup();
                models
            }
        }
    }

    fn qualified_model_ids(
        &self,
        policy: &crate::routing_policy::RoutingPolicySnapshot,
        authorization: Option<&crate::model_policy::ModelPolicySnapshot>,
    ) -> Vec<String> {
        qualified_model_ids(
            policy,
            &self.known_providers,
            &self.router.catalog_snapshot().provider_model_keys,
            authorization,
        )
    }

    /// Distinct plain model ids with at least one enabled, known provider pair.
    ///
    /// This uses the same routing-policy and optional authorization snapshot as
    /// the qualified discovery projection, without changing discovery itself.
    pub fn servable_model_ids(
        &self,
        policy: &crate::routing_policy::RoutingPolicySnapshot,
        authorization: Option<&crate::model_policy::ModelPolicySnapshot>,
    ) -> Vec<String> {
        servable_model_ids_from_pairs(
            policy,
            &self.known_providers,
            &self.router.catalog_snapshot().provider_model_keys,
            authorization,
        )
    }

    pub fn max_body_bytes(&self) -> usize {
        self.max_body_bytes
    }

    pub fn routing_inputs(&self, surface: ClientSurface) -> &StaticRoutingFacts {
        &self.routing_inputs[match surface {
            ClientSurface::ChatCompletions => 0,
            ClientSurface::Responses => 1,
            ClientSurface::Messages => 2,
        }]
    }

    pub fn catalog_service(&self) -> Option<Arc<CatalogService>> {
        self.catalog_service.clone()
    }

    pub fn model_policy_service(&self) -> Option<crate::model_policy::ModelPolicyService> {
        self.model_policy.clone()
    }

    /// The process-owned routing policy service, when the generation
    /// attached one.
    pub fn routing_policy_service(&self) -> Option<crate::routing_policy::RoutingPolicyService> {
        self.routing_policy.clone()
    }
}

/// Virtual-router resolution facts (secret-free).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualResolution {
    pub virtual_model: String,
    pub route_id: String,
    pub route_label: String,
    pub concrete_model: String,
    pub decision_source: String,
    pub affinity_hit: bool,
}

/// One resolved inference request: concrete body plus optional virtual facts.
#[derive(Debug)]
pub struct ResolvedInference {
    pub concrete_body: Bytes,
    pub concrete_model: String,
    pub(crate) parsed: ParsedRequestBody,
    pub provider_id: Option<String>,
    pub virtual_resolution: Option<VirtualResolution>,
    pub selector_attempts: u32,
    pub selector_latency_ms: Option<f64>,
    pub(crate) plan_rate_tier: crate::model_policy::ProfileRateTier,
    pub(crate) prepaid_rate_tier: crate::model_policy::ProfileRateTier,
}

/// Admission policy facts resolved once, before the body is executed.
#[derive(Clone, Default)]
pub(crate) struct AdmissionContext {
    pub(crate) policy: Option<std::sync::Arc<crate::model_policy::ModelPolicySnapshot>>,
    pub(crate) token_rate: Option<crate::request::TokenRateAdmission>,
    pub(crate) predicted_source: Option<crate::model_policy::RateFundingSource>,
    /// The routing policy snapshot, when the fused admission read found
    /// one that carries the revision it probed.
    pub(crate) routing_policy: Option<std::sync::Arc<crate::routing_policy::RoutingPolicySnapshot>>,
    /// Captured raw-body policy for selector-owned serialized request bodies.
    pub(crate) raw_body_budget: Option<crate::request::resource_budget::RawBodyBudgetContext>,
}

/// The admission facts a coordinator forwards into durable publication.
#[derive(Debug, Clone, Default)]
pub(crate) struct AdmissionBudget {
    pub(crate) plan_rate_tier: crate::model_policy::ProfileRateTier,
    pub(crate) prepaid_rate_tier: crate::model_policy::ProfileRateTier,
    pub(crate) token_rate: Option<crate::request::TokenRateAdmission>,
    pub(crate) predicted_source: Option<crate::model_policy::RateFundingSource>,
}

/// The one production endpoint decision made after bounded admission.
/// Keeping stream classification here prevents the HTTP adapter from parsing
/// the request a second time merely to choose a coordinator.
pub enum EndpointExecution {
    Finite(Box<FiniteExecution>, Option<VirtualResolution>),
    Stream(Box<StreamingExecution>, Option<VirtualResolution>),
}

/// Client-visible inference outcome for metrics (secret-free).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InferenceOutcome {
    pub status: u16,
    pub virtual_model: bool,
    pub affinity_hit: bool,
}

/// Map a finite coordinator error to a thin endpoint error.
pub(crate) fn map_finite_error(error: super::FiniteCoordinatorError) -> EndpointError {
    use super::FiniteCoordinatorError as Finite;
    match error {
        Finite::Admission(_) | Finite::InvalidFacts => EndpointError::Admission,
        Finite::NoEligibleRoute => EndpointError::NoEligibleRoute,
        Finite::RemoteCompactionUnsupported => EndpointError::RemoteCompactionUnsupported,
        Finite::EmbeddingsUnsupported => EndpointError::EmbeddingsUnsupported,
        Finite::MissingProvider { provider_id } => EndpointError::MissingProvider { provider_id },
        Finite::MissingWireProfile { provider_id } => {
            EndpointError::MissingWireProfile { provider_id }
        }
        Finite::Publication(error) => map_publication_error(error),
        Finite::Claim(_) => EndpointError::Claim,
        Finite::Attempt(_) => EndpointError::Attempt,
        Finite::Finalization(FinalizationError::BackendBusy)
        | Finite::Finalization(FinalizationError::Database(
            crate::db::DatabaseError::BackendBusy { .. },
        )) => EndpointError::BackendBusy,
        Finite::Finalization(_) => EndpointError::Finalization,
        Finite::Effects(_) => EndpointError::Internal,
    }
}

pub(crate) fn map_stream_error(error: super::StreamingCoordinatorError) -> EndpointError {
    use super::StreamingCoordinatorError as Stream;
    match error {
        Stream::Admission(_) | Stream::InvalidFacts => EndpointError::Admission,
        Stream::NoEligibleRoute => EndpointError::NoEligibleRoute,
        Stream::MissingProvider { provider_id } => EndpointError::MissingProvider { provider_id },
        Stream::MissingWireProfile { provider_id } => {
            EndpointError::MissingWireProfile { provider_id }
        }
        Stream::Publication(error) => map_publication_error(error),
        Stream::Claim(_) => EndpointError::Claim,
        Stream::Attempt(_) => EndpointError::Attempt,
        Stream::Finalization(FinalizationError::BackendBusy)
        | Stream::Finalization(FinalizationError::Database(
            crate::db::DatabaseError::BackendBusy { .. },
        )) => EndpointError::BackendBusy,
        Stream::Finalization(_) => EndpointError::Finalization,
        Stream::Effects(_) => EndpointError::Internal,
    }
}

fn map_publication_error(error: super::PublicationError) -> EndpointError {
    match error {
        super::PublicationError::DuplicateConflict { .. } => EndpointError::PublicationConflict,
        super::PublicationError::PrincipalChanged => EndpointError::PrincipalChanged,
        super::PublicationError::BudgetExceeded => EndpointError::BudgetExceeded,
        super::PublicationError::BudgetNotEnforceable => EndpointError::BudgetNotEnforceable,
        super::PublicationError::InsufficientFunds {
            topup_hint_microdollars,
        } => EndpointError::InsufficientFunds {
            topup_hint_microdollars,
        },
        super::PublicationError::ModelNotPriced => EndpointError::ModelNotPriced,
        super::PublicationError::InvalidInput(_) => EndpointError::Admission,
        super::PublicationError::ClaimIdentity(_)
        | super::PublicationError::Claim(_)
        | super::PublicationError::Compensation { .. } => EndpointError::Claim,
        super::PublicationError::Database(crate::db::DatabaseError::BackendBusy { .. }) => {
            EndpointError::BackendBusy
        }
        super::PublicationError::Database(_)
        | super::PublicationError::PostCommit { .. }
        | super::PublicationError::Injected { .. }
        | super::PublicationError::PriorAttemptNotFinalized => EndpointError::Internal,
    }
}

/// Extract and validate the model field from a parsed payload.
fn model_field(payload: &Map<String, Value>) -> Result<String, EndpointError> {
    match payload.get("model").and_then(Value::as_str) {
        Some(model) if !model.trim().is_empty() => Ok(model.to_owned()),
        _ => Err(EndpointError::MissingModel),
    }
}

/// Validate the stream flag shape (must be a boolean when present).
fn stream_flag(payload: &Map<String, Value>) -> Result<bool, EndpointError> {
    match payload.get("stream") {
        None => Ok(false),
        Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(EndpointError::InvalidStream),
    }
}

fn static_routing_facts(
    known_providers: &BTreeSet<String>,
    surface: ClientSurface,
) -> StaticRoutingFacts {
    StaticRoutingFacts {
        known_provider_ids: known_providers.clone(),
        requested_protocol: Some(surface.protocol().to_owned()),
        // The canonical request can be adapted to any concrete protocol
        // backed by the closed wire registry.  Provider/account eligibility
        // still gates the choice to protocols that the selected provider
        // declares, and the selected model wire preference freezes the
        // actual target surface after routing.
        transcode_protocols: vec!["openai".into(), "anthropic".into(), "gemini".into()],
        catalog_stale_after_s: None,
        capability_policy: BTreeMap::new(),
        // The real clock, not a zero placeholder: quota windows, hard-cap
        // admission, and the observations the quota estimator records all
        // share this base. A zero base freezes every rolling window at the
        // moment its first observation landed.
        now: crate::routing::epoch_seconds(),
    }
}

fn encode_resolved_value(value: &Value) -> Result<Bytes, EndpointError> {
    // Serialization of an in-memory `Value` is effectively infallible; the
    // serde cause carries no offset here, so the thin `InvalidJson` mapping
    // loses nothing.
    serde_json::to_vec(value)
        .map(Bytes::from)
        .map_err(|_| EndpointError::InvalidJson)
}

fn admit_resolved(
    parsed: ParsedRequestBody,
    state: &InferenceState,
    surface: ClientSurface,
    concrete_body: Bytes,
) -> Result<crate::request::AdmittedRequest, EndpointError> {
    admit_parsed_request(
        parsed,
        crate::request::AdmissionOptions {
            max_body_bytes: state.max_body_bytes,
            client_surface: surface,
            ..Default::default()
        },
    )
    // `From<AdmissionError>` preserves the thin client classification
    // (InvalidJson/BodyTooLarge/StatelessViolation/InvalidStream) instead of
    // collapsing everything to `Admission`.
    .map_err(EndpointError::from)
    .and_then(|admitted| {
        if concrete_body.len() > state.max_body_bytes {
            return Err(EndpointError::BodyTooLarge);
        }
        Ok(admitted)
    })
}

/// Resolve virtual aliases before concrete parsing.
///
/// Returns the concrete body/model plus optional virtual facts. The selector
/// runs through the same finite lifecycle with recursion refusal; affinity
/// is committed only for validated selections per D007.
#[allow(clippy::too_many_arguments)] // Keeps the one-snapshot-per-request capture explicit.
async fn resolve_concrete(
    state: &InferenceState,
    surface: ClientSurface,
    mut parsed: ParsedRequestBody,
    session_header: Option<&str>,
    proxy_request_id: &str,
    attribution: Option<&crate::identity::RequestAttribution>,
    routing_policy: &Arc<crate::routing_policy::RoutingPolicySnapshot>,
    raw_body_budget: Option<&crate::request::resource_budget::RawBodyBudgetContext>,
    provided_policy: Option<&Arc<crate::model_policy::ModelPolicySnapshot>>,
) -> Result<ResolvedInference, EndpointError> {
    let model_value = model_field(parsed.object()?)?;
    // One snapshot per request: the middleware-resolved value wins so the
    // rate buckets and the publication facts cannot observe two revisions.
    let policy = match provided_policy {
        Some(policy) => Some(Arc::clone(policy)),
        None => match attribution.and_then(|principal| principal.user_id.as_deref()) {
            Some(user_id) => Some(
                state
                    .model_policy
                    .as_ref()
                    .ok_or(EndpointError::Internal)?
                    .snapshot(user_id)
                    .await
                    .map_err(|error| match error {
                        crate::model_policy::ModelPolicyError::UserUnavailable => {
                            EndpointError::PrincipalChanged
                        }
                        crate::model_policy::ModelPolicyError::InvalidPolicyInput
                        | crate::model_policy::ModelPolicyError::PreferredModelDenied
                        | crate::model_policy::ModelPolicyError::DefaultProfileNotFound
                        | crate::model_policy::ModelPolicyError::Database(_) => {
                            EndpointError::Internal
                        }
                    })?,
            ),
            None => None,
        },
    };
    // Exact virtual-alias match comes before concrete provider parsing. A
    // virtual alias is not provider-owned, so its rule is the exact alias,
    // matching discovery's `authorized_virtual_model_ids`.
    let Some(router) = state.registry.get(model_value.trim()) else {
        // An exact catalog id wins over the `model/provider` qualifier, so a
        // model whose own id ends in a configured provider id is not silently
        // reinterpreted as a different model on that provider.
        let (model_id, provider_id) = state
            .router
            .resolve_model_reference(&model_value, &state.known_providers);
        ensure_model_allowed(policy.as_deref(), &model_id, provider_id.as_deref())?;
        // Strip any provider qualifier for the dispatched body: the upstream
        // does not understand EggPool's namespace. The qualifier survives as
        // a routing pin, matching the Python `provider_id` context field.
        // B25 wire preservation: native no-rewrite path reuses ingress `Bytes` backing
        // via cheap refcount clone (preserves canonical allocation/order/whitespace).
        // Provider-qualified rewrite re-encodes only on actual model-id change
        // (compacts whitespace, preserves parsed `Value` key order; `Bytes::clone` is refcounted).
        let concrete_body = if model_id != model_value.trim() {
            parsed
                .object_mut()?
                .insert("model".into(), Value::String(model_id.clone()));
            let concrete_body = encode_resolved_value(&parsed.value)?;
            parsed.raw_body = concrete_body.clone();
            concrete_body
        } else {
            parsed.raw_body.clone()
        };
        return Ok(ResolvedInference {
            concrete_body,
            concrete_model: model_id,
            parsed,
            provider_id,
            virtual_resolution: None,
            selector_attempts: 0,
            selector_latency_ms: None,
            plan_rate_tier: policy
                .as_ref()
                .map(|policy| policy.rate_tier())
                .unwrap_or_default(),
            prepaid_rate_tier: policy
                .as_ref()
                .map(|policy| policy.prepaid_rate_tier())
                .unwrap_or_default(),
        });
    };
    ensure_model_allowed(policy.as_deref(), model_value.trim(), None)?;
    let mut resolved = resolve_virtual(
        state,
        surface,
        parsed,
        &router,
        session_header,
        proxy_request_id,
        attribution,
        policy.as_deref(),
        routing_policy,
        raw_body_budget,
    )
    .await?;
    resolved.plan_rate_tier = policy
        .as_ref()
        .map(|policy| policy.rate_tier())
        .unwrap_or_default();
    resolved.prepaid_rate_tier = policy
        .as_ref()
        .map(|policy| policy.prepaid_rate_tier())
        .unwrap_or_default();
    Ok(resolved)
}

fn ensure_model_allowed(
    policy: Option<&crate::model_policy::ModelPolicySnapshot>,
    model_id: &str,
    provider_id: Option<&str>,
) -> Result<(), EndpointError> {
    if policy.is_some_and(|policy| !policy.allows(model_id, provider_id)) {
        return Err(EndpointError::ModelForbidden);
    }
    Ok(())
}

fn ensure_policy_reference(
    state: &InferenceState,
    policy: Option<&crate::model_policy::ModelPolicySnapshot>,
    reference: &str,
) -> Result<(), EndpointError> {
    if policy.is_some_and(|policy| !state.policy_allows_reference(policy, reference)) {
        return Err(EndpointError::ModelForbidden);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)] // Keeps immutable request, identity, and policy facts explicit.
async fn resolve_virtual(
    state: &InferenceState,
    surface: ClientSurface,
    parsed: ParsedRequestBody,
    router: &CompiledModelRouter,
    session_header: Option<&str>,
    proxy_request_id: &str,
    attribution: Option<&crate::identity::RequestAttribution>,
    policy: Option<&crate::model_policy::ModelPolicySnapshot>,
    routing_policy: &Arc<crate::routing_policy::RoutingPolicySnapshot>,
    raw_body_budget: Option<&crate::request::resource_budget::RawBodyBudgetContext>,
) -> Result<ResolvedInference, EndpointError> {
    // Build the early canonical view for the semantic prompt and affinity
    // identity. Admission here is bounded by the same body ceiling.
    let canonical =
        canonical_request_from_object(parsed.object()?, surface).map_err(EndpointError::from)?;
    let _ = proxy_request_id;
    let identity_input = crate::request::affinity_identity_input(&canonical, session_header);
    let identity = identity_input.session_identity();
    let known = state.known_providers.clone();
    let registry_virtual = state.registry.clone();
    // The selector's internal dispatch carries the same snapshot the concrete
    // request will use: a disable applies to the selector pin without a second
    // revision read, and a virtual request can never resolve two snapshots.
    let selector = SemanticSelector::new(state.finite.clone(), known)
        .with_virtual_check(move |model| registry_virtual.is_virtual(model))
        .with_attribution(attribution.map(|principal| principal.selector_child(proxy_request_id)))
        .with_raw_body_budget_context(raw_body_budget.map(|context| {
            context.for_user_id(attribution.and_then(|principal| principal.user_id.as_deref()))
        }))
        .with_routing_policy(Arc::clone(routing_policy));
    ensure_policy_reference(state, policy, &router.selector_model)?;
    if router.sticky
        && let Some(identity) = identity
    {
        let resolution = state
            .affinity
            .resolve(router, &identity, || {
                let selector = selector.clone();
                let router = router.clone();
                let canonical = canonical.clone();
                async move {
                    Ok(selector_affinity_selection(&selector, &router, &canonical, surface).await)
                }
            })
            .await
            .map_err(EndpointError::from)?;
        let source = match resolution.decision.source {
            crate::model_router::AffinityDecisionSource::Selector => SelectionSource::Selector,
            crate::model_router::AffinityDecisionSource::Default => SelectionSource::Default,
        };
        let resolved = finish_virtual_resolution(
            state,
            surface,
            parsed,
            router,
            resolution.decision.concrete_model.clone(),
            resolution.decision.route_id.clone(),
            resolution.decision.route_label.clone(),
            source,
            resolution.cache_hit,
            resolution.decision.selector_attempts_for_metrics(),
        )?;
        ensure_model_allowed(
            policy,
            &resolved.concrete_model,
            resolved.provider_id.as_deref(),
        )?;
        return Ok(resolved);
    }
    // Non-sticky, no session identity, or sticky=false bypass: direct select.
    let selection = selector.select(router, &canonical, surface).await;
    let resolved = finish_virtual_resolution(
        state,
        surface,
        parsed,
        router,
        selection.concrete_model.clone(),
        selection.route_id.clone(),
        selection.route_label.clone(),
        selection.source,
        false,
        selection.selector_attempts,
    )?;
    ensure_model_allowed(
        policy,
        &resolved.concrete_model,
        resolved.provider_id.as_deref(),
    )?;
    let mut resolved = resolved;
    resolved.selector_latency_ms = selection.selector_latency_ms;
    Ok(resolved)
}

async fn selector_affinity_selection(
    selector: &SemanticSelector,
    router: &CompiledModelRouter,
    canonical: &crate::wire::ir::CanonicalRequest,
    surface: ClientSurface,
) -> AffinitySelection {
    let selection = selector.select(router, canonical, surface).await;
    AffinitySelection {
        virtual_model: selection.virtual_model.clone(),
        route_id: selection.route_id.clone(),
        route_label: selection.route_label.clone(),
        concrete_model: selection.concrete_model.clone(),
        source: match selection.source {
            SelectionSource::Selector => crate::model_router::AffinityDecisionSource::Selector,
            SelectionSource::Default => crate::model_router::AffinityDecisionSource::Default,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_virtual_resolution(
    state: &InferenceState,
    _surface: ClientSurface,
    mut parsed: ParsedRequestBody,
    router: &CompiledModelRouter,
    concrete_model: String,
    route_id: String,
    route_label: String,
    source: SelectionSource,
    affinity_hit: bool,
    selector_attempts: u32,
) -> Result<ResolvedInference, EndpointError> {
    // Aliases never semantic-failover after submission: the concrete target
    // must not itself be virtual.
    if state.registry.is_virtual(&concrete_model) {
        return Err(EndpointError::Admission);
    }
    let Some(route) = router.route_for_id(&route_id) else {
        return Err(EndpointError::Admission);
    };
    if route.label != route_label || route.model != concrete_model {
        return Err(EndpointError::Admission);
    }
    // Resolve the route target with the same exact-catalog precedence as
    // admission: an exact catalog id ending in a configured provider name is
    // never re-split. The provider pin survives on `provider_id`; the upstream
    // does not understand EggPool's namespace, so dispatch uses the model id.
    let (dispatch_model, provider_id) = state
        .router
        .resolve_model_reference(&concrete_model, &state.known_providers);
    parsed
        .object_mut()?
        .insert("model".into(), Value::String(dispatch_model.clone()));
    let concrete_body = encode_resolved_value(&parsed.value)?;
    parsed.raw_body = concrete_body.clone();
    Ok(ResolvedInference {
        concrete_body,
        concrete_model: dispatch_model,
        parsed,
        provider_id,
        virtual_resolution: Some(VirtualResolution {
            virtual_model: router.virtual_model.clone(),
            route_id,
            route_label,
            concrete_model,
            decision_source: source.as_str().to_owned(),
            affinity_hit,
        }),
        selector_attempts,
        selector_latency_ms: None,
        plan_rate_tier: Default::default(),
        prepaid_rate_tier: Default::default(),
    })
}

/// Execute one finite inference request through the thin endpoint path.
pub async fn execute_finite(
    state: &InferenceState,
    surface: ClientSurface,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
) -> Result<(FiniteExecution, Option<VirtualResolution>), EndpointError> {
    match execute_endpoint(
        state,
        surface,
        raw_body,
        incoming_headers,
        session_header,
        proxy_request_id,
    )
    .await?
    {
        EndpointExecution::Finite(execution, virtual_resolution) => {
            Ok((*execution, virtual_resolution))
        }
        EndpointExecution::Stream(_, _) => Err(EndpointError::Admission),
    }
}

pub(crate) async fn execute_embeddings_attributed_with_context(
    state: &InferenceState,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    proxy_request_id: String,
    attribution: Option<crate::identity::RequestAttribution>,
    context: AdmissionContext,
) -> Result<FiniteExecution, EndpointError> {
    use crate::request::embeddings::{
        EmbeddingRequest, EmbeddingRequestError, MAX_EMBEDDING_BODY_BYTES,
    };

    let body_limit = state.max_body_bytes.min(MAX_EMBEDDING_BODY_BYTES);
    let parsed = crate::request::parse_request_body_off_thread(raw_body.clone(), body_limit)
        .await
        .map_err(|error| match error {
            AdmissionError::BodyTooLarge { .. } => EndpointError::BodyTooLarge,
            AdmissionError::InvalidJson(_) | AdmissionError::TopLevelNotObject => {
                EndpointError::InvalidJson
            }
            _ => EndpointError::Admission,
        })?;
    let mut embedding = EmbeddingRequest::parse_value(&Value::Object(
        parsed.object().map_err(EndpointError::from)?.clone(),
    ))
    .map_err(|error| match error {
        EmbeddingRequestError::BodyTooLarge | EmbeddingRequestError::InputTooLarge => {
            EndpointError::BodyTooLarge
        }
        EmbeddingRequestError::InvalidJson => EndpointError::InvalidJson,
        EmbeddingRequestError::InvalidModel => EndpointError::MissingModel,
        EmbeddingRequestError::UnsupportedEncoding => EndpointError::InvalidEmbeddingRequest,
        _ => EndpointError::Admission,
    })?;
    if state.registry.get(embedding.model.trim()).is_some() {
        return Err(EndpointError::EmbeddingAliasUnsupported);
    }
    let routing_policy = state.routing_policy_snapshot().await?;
    let resolved = resolve_concrete(
        state,
        ClientSurface::ChatCompletions,
        parsed,
        None,
        &proxy_request_id,
        attribution.as_ref(),
        &routing_policy,
        context.raw_body_budget.as_ref(),
        context.policy.as_ref(),
    )
    .await?;
    if resolved.virtual_resolution.is_some() {
        return Err(EndpointError::EmbeddingAliasUnsupported);
    }
    embedding.model = resolved.concrete_model;
    let static_facts = state.routing_inputs(ClientSurface::ChatCompletions);
    let mut routing_facts =
        RoutingRequestFacts::from_model_id(&embedding.model, &state.known_providers);
    routing_facts.provider_id = resolved.provider_id;
    // Route exactly the model the resolver chose: an exact catalog id keeps
    // its full spelling even when its final segment names a provider.
    routing_facts.canonical_model_id = embedding.model.clone();
    routing_facts.requested_protocol = Some("openai".into());
    routing_facts.client_protocol = Some("openai_embeddings".into());
    // Routing still selects an OpenAI-compatible account. The operation label
    // remains separate so persisted request and usage projections distinguish
    // embeddings from chat completions.
    routing_facts.request_surface = ClientSurface::ChatCompletions.as_str().into();
    routing_facts.transcode_protocols = static_facts.transcode_protocols.clone();
    routing_facts.catalog_stale_after_s = static_facts.catalog_stale_after_s;
    routing_facts.capability_policy = static_facts.capability_policy.clone();
    routing_facts.now = crate::routing::epoch_seconds();
    let input_bytes = i64::try_from(embedding.input_bytes()).unwrap_or(i64::MAX);
    routing_facts.projected_tokens = input_bytes;
    // UTF-8 byte length conservatively bounds tokenizer output. Embeddings do
    // not generate completion tokens, but hard-budget admission requires a
    // positive output proof, so reserve one harmless token above the exact 0.
    routing_facts.budget_input_worst_case_tokens = input_bytes;
    routing_facts.budget_requested_output_tokens = Some(1);
    routing_facts.routing_policy = Some(routing_policy);
    let budget = AdmissionBudget {
        plan_rate_tier: resolved.plan_rate_tier,
        prepaid_rate_tier: resolved.prepaid_rate_tier,
        token_rate: context.token_rate.clone(),
        predicted_source: context.predicted_source,
    };
    state
        .finite
        .execute_embedding_admitted(
            proxy_request_id,
            raw_body,
            incoming_headers,
            embedding,
            routing_facts,
            attribution,
            budget,
        )
        .await
        .map_err(map_finite_error)
}

/// Parse, classify, resolve, admit, and execute one inference request.  This
/// is the only production entry point that decides finite versus streaming.
pub async fn execute_endpoint(
    state: &InferenceState,
    surface: ClientSurface,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
) -> Result<EndpointExecution, EndpointError> {
    execute_endpoint_attributed(
        state,
        surface,
        raw_body,
        incoming_headers,
        session_header,
        proxy_request_id,
        None,
    )
    .await
}

pub(crate) async fn execute_endpoint_attributed(
    state: &InferenceState,
    surface: ClientSurface,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
    attribution: Option<crate::identity::RequestAttribution>,
) -> Result<EndpointExecution, EndpointError> {
    execute_endpoint_attributed_with_context(
        state,
        surface,
        raw_body,
        incoming_headers,
        session_header,
        proxy_request_id,
        attribution,
        AdmissionContext::default(),
    )
    .await
}

/// The attributed entry point that also carries the admission context resolved
/// before the body was read. It forwards the unchanged adapter envelope, so the
/// parameter count is inherent to the two seams it joins.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_endpoint_attributed_with_context(
    state: &InferenceState,
    surface: ClientSurface,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
    attribution: Option<crate::identity::RequestAttribution>,
    context: AdmissionContext,
) -> Result<EndpointExecution, EndpointError> {
    let parsed = parse_request_body_off_thread(raw_body, state.max_body_bytes)
        .await
        .map_err(|error| match error {
            AdmissionError::BodyTooLarge { .. } => EndpointError::BodyTooLarge,
            AdmissionError::InvalidJson(_) => EndpointError::InvalidJson,
            AdmissionError::TopLevelNotObject => EndpointError::InvalidJson,
            _ => EndpointError::Admission,
        })?;
    let stream = stream_flag(parsed.object()?)?;
    // One snapshot per request: resolved before the selector so the internal
    // dispatch and the concrete facts share the same immutable Arc. The
    // admission read already probed the routing revision, so a cached
    // snapshot that carries it is served without a second probe.
    let routing_policy = match context.routing_policy.clone() {
        Some(snapshot) => snapshot,
        None => state.routing_policy_snapshot().await?,
    };
    let resolved = resolve_concrete(
        state,
        surface,
        parsed,
        session_header.as_deref(),
        &proxy_request_id,
        attribution.as_ref(),
        &routing_policy,
        context.raw_body_budget.as_ref(),
        context.policy.as_ref(),
    )
    .await?;
    let admitted = admit_resolved(
        resolved.parsed,
        state,
        surface,
        resolved.concrete_body.clone(),
    )?;
    if admitted.canonical.stream != stream {
        return Err(EndpointError::Admission);
    }
    let mut routing_facts = admitted.routing_facts(state.routing_inputs(surface));
    // Route exactly the model the resolver chose, with the provider pin it
    // chose: re-parsing the concrete id could re-split an exact catalog id
    // whose final segment names a provider.
    routing_facts.canonical_model_id = resolved.concrete_model.clone();
    routing_facts.provider_id = resolved.provider_id.clone();
    routing_facts.routing_policy = Some(routing_policy);
    let budget = AdmissionBudget {
        plan_rate_tier: resolved.plan_rate_tier,
        prepaid_rate_tier: resolved.prepaid_rate_tier,
        token_rate: context.token_rate.clone(),
        predicted_source: context.predicted_source,
    };
    if stream {
        let request = StreamRequest::from_admitted(
            proxy_request_id,
            resolved.concrete_body,
            incoming_headers,
            surface,
            admitted,
            routing_facts,
        )
        // `from_admitted` only fails with `InvalidFacts`, which the typed
        // mapper already classifies as `Admission`.
        .map_err(map_stream_error)?;
        let execution = match attribution.clone() {
            Some(attribution) => {
                state
                    .streaming
                    .execute_attributed_with_budget(request, attribution, budget)
                    .await
            }
            None => state.streaming.execute_with_budget(request, budget).await,
        }
        .map_err(map_stream_error)?;
        Ok(EndpointExecution::Stream(
            Box::new(execution),
            resolved.virtual_resolution,
        ))
    } else {
        let request = FiniteRequest::from_admitted(
            proxy_request_id,
            resolved.concrete_body,
            incoming_headers,
            surface,
            admitted,
            routing_facts,
        )
        // `from_admitted` only fails with `InvalidFacts`, which the typed
        // mapper already classifies as `Admission`.
        .map_err(map_finite_error)?;
        let execution = match attribution {
            Some(attribution) => {
                state
                    .finite
                    .execute_attributed_with_budget(request, attribution, budget)
                    .await
            }
            None => state.finite.execute_with_budget(request, budget).await,
        }
        .map_err(map_finite_error)?;
        Ok(EndpointExecution::Finite(
            Box::new(execution),
            resolved.virtual_resolution,
        ))
    }
}

/// Execute one finite remote-compaction request through the thin endpoint
/// path.
///
/// `POST /v1/responses/compact` is a bounded distinct operation, not an
/// ordinary Responses alias: the result is replacement history/checkpoint
/// material rather than a normal sampled assistant response. Admission,
/// routing, retry, health, usage, cancellation, and finalization ownership
/// are otherwise identical to normal generation. Only native compact-capable
/// upstreams are eligible; without a qualified native target the request
/// fails before upstream submission, and translated fallbacks are explicitly
/// unsupported. Stateful continuation (`previous_response_id`, `store =
/// true`, conversation references, `background = true`) remains rejected.
pub async fn execute_compact_finite(
    state: &InferenceState,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
) -> Result<(FiniteExecution, Option<VirtualResolution>), EndpointError> {
    execute_compact_finite_attributed(
        state,
        raw_body,
        incoming_headers,
        session_header,
        proxy_request_id,
        None,
    )
    .await
}

pub(crate) async fn execute_compact_finite_attributed(
    state: &InferenceState,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
    attribution: Option<crate::identity::RequestAttribution>,
) -> Result<(FiniteExecution, Option<VirtualResolution>), EndpointError> {
    execute_compact_finite_attributed_with_context(
        state,
        raw_body,
        incoming_headers,
        session_header,
        proxy_request_id,
        attribution,
        AdmissionContext::default(),
    )
    .await
}

pub(crate) async fn execute_compact_finite_attributed_with_context(
    state: &InferenceState,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
    attribution: Option<crate::identity::RequestAttribution>,
    context: AdmissionContext,
) -> Result<(FiniteExecution, Option<VirtualResolution>), EndpointError> {
    const SURFACE: ClientSurface = ClientSurface::Responses;
    let parsed = parse_request_body_off_thread(raw_body, state.max_body_bytes)
        .await
        .map_err(|error| match error {
            AdmissionError::BodyTooLarge { .. } => EndpointError::BodyTooLarge,
            AdmissionError::InvalidJson(_) => EndpointError::InvalidJson,
            AdmissionError::TopLevelNotObject => EndpointError::InvalidJson,
            _ => EndpointError::Admission,
        })?;
    let payload = parsed.object()?;
    if let Some(rejection) = validate_responses_stateless(payload) {
        return Err(EndpointError::StatelessViolation(rejection));
    }
    // The compact endpoint is finite-only; streaming compaction results are
    // not part of the current contract.
    if stream_flag(payload)? {
        return Err(EndpointError::Admission);
    }
    // Compact is an inference surface: it must honour the same disable gate
    // and fail closed on an unreadable store before anything is submitted.
    let routing_policy = state.routing_policy_snapshot().await?;
    let resolved = resolve_concrete(
        state,
        SURFACE,
        parsed,
        session_header.as_deref(),
        &proxy_request_id,
        attribution.as_ref(),
        &routing_policy,
        context.raw_body_budget.as_ref(),
        context.policy.as_ref(),
    )
    .await?;
    let compact = admit_compact_parsed_request(
        resolved.parsed,
        crate::request::AdmissionOptions {
            max_body_bytes: state.max_body_bytes,
            client_surface: SURFACE,
            ..Default::default()
        },
    )
    .map_err(EndpointError::from)?;
    if compact.canonical.model != resolved.concrete_model {
        return Err(EndpointError::Admission);
    }
    if resolved.concrete_body.len() > state.max_body_bytes {
        return Err(EndpointError::BodyTooLarge);
    }
    let mut routing_facts = compact.routing_facts(state.routing_inputs(SURFACE));
    // Same rule as the ordinary path: the resolver's own model and pin.
    routing_facts.canonical_model_id = resolved.concrete_model.clone();
    routing_facts.provider_id = resolved.provider_id.clone();
    routing_facts.routing_policy = Some(routing_policy);
    let budget = AdmissionBudget {
        plan_rate_tier: resolved.plan_rate_tier,
        prepaid_rate_tier: resolved.prepaid_rate_tier,
        token_rate: context.token_rate.clone(),
        predicted_source: context.predicted_source,
    };
    let execution = state
        .finite
        .execute_compact_admitted(
            proxy_request_id,
            resolved.concrete_body,
            incoming_headers,
            compact,
            routing_facts,
            attribution,
            budget,
        )
        .await
        .map_err(map_finite_error)?;
    Ok((execution, resolved.virtual_resolution))
}

/// Execute one streaming inference request through the thin endpoint path.
pub async fn execute_stream(
    state: &InferenceState,
    surface: ClientSurface,
    raw_body: Bytes,
    incoming_headers: HeaderMap,
    session_header: Option<String>,
    proxy_request_id: String,
) -> Result<(StreamingExecution, Option<VirtualResolution>), EndpointError> {
    match execute_endpoint(
        state,
        surface,
        raw_body,
        incoming_headers,
        session_header,
        proxy_request_id,
    )
    .await?
    {
        EndpointExecution::Stream(execution, virtual_resolution) => {
            Ok((*execution, virtual_resolution))
        }
        EndpointExecution::Finite(_, _) => Err(EndpointError::Admission),
    }
}

/// Build the generation catalog from the exact durable catalog state using
/// the durable account snapshot already resolved for this generation, then
/// seed configured static models additively. Hydration preserves per-account
/// support, provider metadata, resolution status, and freshness; durable rows
/// are never fanned out across every account of a provider.
async fn build_generation_catalog(
    config: &Config,
    database: &Database,
    durable_accounts: &[Account],
) -> Result<ModelCatalogCache, String> {
    let mut catalog = ModelCatalogCache::default();
    catalog.set_config(config);
    catalog
        .hydrate_from_db_with_accounts(database, durable_accounts)
        .await
        .map_err(|error| format!("inference catalog hydration failed: {error}"))?;
    let _ = catalog.seed_static_models(config).unwrap_or(0);
    for (provider_id, provider) in &config.providers {
        for account in &provider.accounts {
            catalog.set_account_provider(&account.name, provider_id);
        }
    }
    // Legacy directories can retain durable `models` rows written before
    // provider metadata existed. Keep those rows routable by the accounts of
    // their recorded provider, while exact provider/account support rows, when
    // present, remain authoritative and are never fanned out.
    let durable_models = crate::db::domains::coordinator_endpoints::durable_models(database)
        .await
        .map_err(|error| format!("inference durable model load failed: {error}"))?;
    let legacy_models: Vec<(String, String, String)> = durable_models
        .into_iter()
        .filter(|(model_id, _, provider_id)| {
            catalog
                .get_provider_model_entry(model_id, provider_id)
                .is_none()
        })
        .collect();
    if !legacy_models.is_empty() {
        let support_rows = crate::db::CatalogRepository::new(database)
            .list_account_model_support()
            .await
            .map_err(|error| format!("inference catalog support load failed: {error}"))?;
        let account_facts: BTreeMap<i64, (String, String, bool)> = durable_accounts
            .iter()
            .map(|account| {
                (
                    account.id,
                    (
                        account.name.clone(),
                        account.provider_id.clone(),
                        account.enabled,
                    ),
                )
            })
            .collect();
        let models_with_support: BTreeSet<String> = support_rows
            .iter()
            .map(|row| row.model_id.clone())
            .collect();
        for (model_id, protocol, provider_id) in &legacy_models {
            let Some(provider) = config.providers.get(provider_id) else {
                continue;
            };
            let exact_support: BTreeSet<String> = support_rows
                .iter()
                .filter(|row| row.enabled && row.model_id == *model_id)
                .filter_map(|row| {
                    let (name, provider, enabled) = account_facts.get(&row.account_id)?;
                    (*enabled && provider == provider_id).then(|| name.clone())
                })
                .collect();
            if exact_support.is_empty() && models_with_support.contains(model_id) {
                continue;
            }
            let mut input = ModelInput::new(model_id.clone());
            input.protocol = Some(protocol.clone());
            input.protocol_source = Some("durable".into());
            input.resolution_status = ProtocolResolutionStatus::Resolved;
            for account in &provider.accounts {
                if !exact_support.is_empty() && !exact_support.contains(&account.name) {
                    continue;
                }
                let _ = catalog.seed_from_account(
                    &account.name,
                    provider_id,
                    std::slice::from_ref(&input),
                );
            }
        }
    }
    Ok(catalog)
}

/// Build a production [`InferenceState`] from validated config and open DB.
///
/// Hydrates the catalog from durable rows, seeds static models additively,
/// builds the account registry from durable accounts, and wires the
/// finite/streaming coordinators with the configured retry budget. Failures to
/// resolve provider wire profiles are fail-closed.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_inference_state_with_shared(
    config: &Config,
    database: &Database,
    client_pool: ProviderClientPool,
    wire_resolver: WireResolver,
    affinity: Arc<ModelRouterAffinity>,
    model_registry: ModelRouterRegistry,
    provider_profiles: BTreeMap<String, Vec<ConfiguredWireProfile>>,
    config_path: Option<&std::path::Path>,
    coordination: Option<Arc<SharedCoordination>>,
    capacity_registry: crate::routing::CapacityRegistry,
) -> Result<InferenceState, String> {
    build_inference_state_with_shared_and_accounts(
        config,
        database,
        client_pool,
        wire_resolver,
        affinity,
        model_registry,
        provider_profiles,
        None,
        config_path,
        coordination,
        capacity_registry,
    )
    .await
}

/// Variant used by the reload transaction after it has preflighted the
/// durable account identities but before the SQLite acceptance transaction.
/// New account ids are therefore part of the candidate snapshot without
/// mutating the active database during candidate construction.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_inference_state_with_shared_and_accounts(
    config: &Config,
    database: &Database,
    client_pool: ProviderClientPool,
    wire_resolver: WireResolver,
    affinity: Arc<ModelRouterAffinity>,
    model_registry: ModelRouterRegistry,
    provider_profiles: BTreeMap<String, Vec<ConfiguredWireProfile>>,
    durable_accounts_override: Option<Vec<Account>>,
    config_path: Option<&std::path::Path>,
    coordination: Option<Arc<SharedCoordination>>,
    capacity_registry: crate::routing::CapacityRegistry,
) -> Result<InferenceState, String> {
    let effective_config = config.with_resolved_static_headers_near(config_path);
    let credentials = CredentialStore::from_config_near(config, config_path);
    let durable_accounts: Vec<Account> = match durable_accounts_override {
        Some(accounts) => accounts,
        None => crate::db::domains::coordinator_endpoints::durable_accounts(database)
            .await
            .map_err(|error| format!("inference account load failed: {error}"))?,
    };
    let registry = AccountRegistry::from_config(config, &durable_accounts, &credentials)
        .map_err(|error| format!("inference registry failed: {error}"))?;
    let catalog = build_generation_catalog(config, database, &durable_accounts).await?;
    let mut quotas = Vec::new();
    // The health gate resolves accounts by name and treats an unregistered
    // account as unhealthy, so every routable account is registered here. The
    // manager is handed to the router below, so cooldowns, circuit-breaker
    // transitions, and model withdrawal do run in production.
    let health = HealthManager::new();
    let mut account_names = BTreeMap::new();
    let mut account_ids = BTreeMap::new();
    for account in registry.all() {
        health.register_account(account.account_id, &account.account_name);
        account_names.insert(account.account_id, account.account_name.clone());
        account_ids.insert(account.account_name.clone(), account.account_id);
        let mut quota = AccountQuota::new(account.account_name.clone());
        // The operator-configured weight and window offsets are routing state,
        // not decoration: without them `utilization` cannot scale capacity by
        // weight, the hard-cap admission check has nothing to compare, and the
        // configured `*_offset_microdollars` surface is inert.
        quota.weight = account.weight;
        quota.policy.five_hour_offset = account.quota_offsets.five_hour;
        quota.policy.weekly_offset = account.quota_offsets.weekly;
        quota.policy.monthly_offset = account.quota_offsets.monthly;
        quotas.push(quota);
    }
    let estimator = QuotaEstimator::new(quotas);
    // Hydrate the rolling usage windows at the generation boundary so a
    // restart or reload scores accounts from durable usage instead of an
    // empty window. Database time computes the window boundaries, and a read
    // failure fails the generation closed.
    // Single mode keeps its existing generation-local snapshot; the shared
    // durable projection is part of multi-instance coordination only.
    let usage_windows = UsageWindowRepository::new(database);
    if coordination.is_some() {
        let quota_snapshots = usage_windows
            .get_all_usage_windows_now()
            .await
            .map_err(|error| format!("durable quota hydration failed: {error}"))?;
        let quota_loaded_at = crate::routing::epoch_seconds() as f64;
        estimator.hydrate_usage_windows(&quota_snapshots, &account_ids, quota_loaded_at);
    }
    let shared_catalog = Arc::new(std::sync::Mutex::new(catalog));
    let catalog_service = Arc::new(CatalogService::with_shared_cache(
        effective_config.clone(),
        registry.clone(),
        database.clone(),
        client_pool.clone(),
        credentials.clone(),
        Arc::clone(&shared_catalog),
    ));
    // A multi-instance generation seeds its configured static models in
    // memory without a refresh; persist them additively so a request admitted
    // by this generation references a durable `models` row. A database
    // failure fails the generation closed instead of publishing a catalog
    // that cannot record a request.
    if coordination.is_some() {
        catalog_service
            .persist_static_models()
            .await
            .map_err(|error| format!("static model catalog persistence failed: {error}"))?;
    }
    // Durable health state is hydrated before the generation is published, so
    // a restart observes the backoffs and quarantines the previous process
    // decided instead of routing as if nothing had happened. Hydration is
    // bounded and skips a row that names an account this generation does not
    // know; a repository failure that cannot be bounded fails the generation
    // closed rather than publishing partially hydrated health.
    let backoff_repository = match coordination.as_ref() {
        Some(coordination) => {
            AccountBackoffRepository::new(database).with_coordination(Arc::clone(coordination))
        }
        None => AccountBackoffRepository::new(database),
    };
    let quarantine_repository = match coordination.as_ref() {
        Some(coordination) => {
            ModelQuarantineRepository::new(database).with_coordination(Arc::clone(coordination))
        }
        None => ModelQuarantineRepository::new(database),
    };
    let quarantine = ModelQuarantine::default();
    let wall_now = crate::routing::epoch_seconds() as f64;
    crate::health::hydrate_generation_health(
        &backoff_repository,
        &quarantine_repository,
        &health,
        &quarantine,
        &account_names,
        wall_now,
    )
    .await
    .map_err(|error| format!("durable health hydration failed: {error}"))?;
    let personal_bindings = crate::personal_upstream::load_snapshot(database)
        .await
        .map_err(|error| format!("personal upstream snapshot failed: {error}"))?;
    let router = RoutingRouter::with_shared_catalog(
        registry,
        shared_catalog,
        estimator,
        Some(health),
        EligibilityPolicy::from_config(config),
    )
    .with_personal_bindings(personal_bindings)
    .with_quarantine(quarantine)
    .with_durable_health(DurableHealth::new(
        backoff_repository,
        quarantine_repository,
    ))
    .with_capacity_registry(capacity_registry);
    let router = match coordination {
        Some(coordination) => {
            let visibility =
                SharedVisibility::new(Arc::clone(&coordination), account_ids, account_names);
            router
                .with_shared_visibility(visibility)
                .with_shared_quota(coordination)
        }
        None => router,
    };
    let wire = WireRuntime::embedded().map_err(|error| format!("wire runtime failed: {error}"))?;
    let attempts = AttemptBuilder::new(client_pool, wire.clone()).with_request_body_limit(
        crate::request::limits::provider_request_body_limit(config.server.max_request_body_bytes),
    );
    let paid_profile =
        config.deployment_profile() == crate::deployment::DeploymentProfile::PublicPaid;
    let accounting_enabled = config.billing.allowance_accounting;
    // Settlement recording stays owned by the paid profile; accounting only
    // widens the admission price snapshot (ADR-0015 decision 5).
    let topup_defaults = config.payments.topup_configured().then_some((
        config.payments.default_amount_microdollars,
        config.payments.auto_topup_threshold_microdollars,
    ));
    let publication = PublicationService::new(database.clone())
        .with_billing_enabled(paid_profile)
        .with_accounting(
            accounting_enabled,
            config
                .payments
                .checkout_configured()
                .then_some(config.payments.default_amount_microdollars),
        );
    let supervisor = FinalizationSupervisor::new(
        DurableFinalizer::new(database.clone())
            .with_settlement_enabled(paid_profile)
            .with_accounting(accounting_enabled, topup_defaults),
    );
    let mut providers: BTreeMap<String, ProviderConfig> = BTreeMap::new();
    for (provider_id, provider) in &effective_config.providers {
        providers.insert(provider_id.clone(), provider.clone());
    }
    let retry_policy = RetryPolicy {
        max_attempts: config
            .routing
            .max_retries_before_stream
            .max(1)
            .saturating_add(1),
        ..RetryPolicy::default()
    };
    let finite = FiniteCoordinator::new(
        router.clone(),
        publication.clone(),
        attempts.clone(),
        wire.clone(),
        wire_resolver.clone(),
        provider_profiles.clone(),
        providers.clone(),
        credentials.clone(),
        supervisor.clone(),
        retry_policy,
    );
    let streaming = StreamingCoordinator::new(
        router.clone(),
        publication,
        attempts,
        wire,
        wire_resolver,
        provider_profiles,
        providers.clone(),
        credentials,
        supervisor,
        retry_policy,
    );
    let known_providers: BTreeSet<String> = config.providers.keys().cloned().collect();
    Ok(InferenceState::from_parts_with_model_policy(
        finite,
        streaming,
        model_registry,
        affinity,
        known_providers,
        config.server.max_request_body_bytes as usize,
        router,
        Some(catalog_service),
        Some(crate::model_policy::ModelPolicyService::for_generation(
            database.clone(),
            config,
        )),
    )
    .with_routing_policy(crate::routing_policy::RoutingPolicyService::new(
        database.clone(),
    )))
}

/// Provider-qualified discovery ids.
///
/// Pure so separate-mode projection is testable without a full generation:
/// unknown providers, disabled pairs, and unauthorized pairs are dropped, and
/// the id is always `model/provider` to match `parse_model_provider`.
fn qualified_model_ids(
    policy: &crate::routing_policy::RoutingPolicySnapshot,
    known_providers: &BTreeSet<String>,
    pairs: &[(String, String)],
    authorization: Option<&crate::model_policy::ModelPolicySnapshot>,
) -> Vec<String> {
    let mut models = Vec::new();
    // The catalog producer emits `(model_id, provider_id)`; see
    // `ModelCatalogCache::provider_model_key_pairs`. Keep this tuple order.
    for (model_id, provider_id) in pairs {
        if provider_model_pair_is_eligible(
            model_id,
            provider_id,
            policy,
            known_providers,
            authorization,
        ) {
            models.push(format!("{model_id}/{provider_id}"));
        }
    }
    models
}

pub(crate) fn servable_model_ids_from_pairs(
    policy: &crate::routing_policy::RoutingPolicySnapshot,
    known_providers: &BTreeSet<String>,
    pairs: &[(String, String)],
    authorization: Option<&crate::model_policy::ModelPolicySnapshot>,
) -> Vec<String> {
    pairs
        .iter()
        .filter(|(model_id, provider_id)| {
            provider_model_pair_is_eligible(
                model_id,
                provider_id,
                policy,
                known_providers,
                authorization,
            )
        })
        .map(|(model_id, _)| model_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn provider_model_pair_is_eligible(
    model_id: &str,
    provider_id: &str,
    policy: &crate::routing_policy::RoutingPolicySnapshot,
    known_providers: &BTreeSet<String>,
    authorization: Option<&crate::model_policy::ModelPolicySnapshot>,
) -> bool {
    known_providers.contains(provider_id)
        && policy.model_enabled(provider_id, model_id)
        && authorization.is_none_or(|snapshot| snapshot.allows(model_id, Some(provider_id)))
}

/// Compile all immutable provider wire candidates before allocating the
/// generation's client pool.  The fallback preserves the M7 behavior for
/// simple single-protocol fixtures that omit explicit wire surfaces.
pub(crate) fn compile_provider_profiles(
    config: &Config,
) -> Result<BTreeMap<String, Vec<ConfiguredWireProfile>>, String> {
    let wire_registry = WireProfileRegistry::embedded()
        .map_err(|error| format!("wire registry failed: {error}"))?;
    let mut provider_profiles: BTreeMap<String, Vec<ConfiguredWireProfile>> = BTreeMap::new();
    for (provider_id, provider) in &config.providers {
        let profiles = configured_profiles(&wire_registry, &provider.wire_surfaces)
            .map_err(|error| format!("wire profiles for {provider_id:?} failed: {error}"))?;
        if profiles.is_empty() {
            let fallback = fallback_profiles(provider_id, provider);
            if !fallback.is_empty() {
                provider_profiles.insert(provider_id.clone(), fallback);
            }
        } else {
            provider_profiles.insert(provider_id.clone(), profiles);
        }
    }
    Ok(provider_profiles)
}

fn fallback_profiles(provider_id: &str, provider: &ProviderConfig) -> Vec<ConfiguredWireProfile> {
    let _ = provider_id;
    let mut profiles = Vec::new();
    for protocol in &provider.protocols {
        let surface = match protocol.as_str() {
            "anthropic" => WireSurface::AnthropicMessages,
            "openai" => WireSurface::OpenaiChatCompletions,
            "gemini" => WireSurface::GeminiGenerateContent,
            _ => continue,
        };
        let (request_codec, response_codec, stream_codec) = match surface {
            WireSurface::OpenaiChatCompletions => (
                WireCodecId::OpenaiChat,
                WireCodecId::OpenaiChat,
                WireCodecId::OpenaiChatSse,
            ),
            WireSurface::AnthropicMessages => (
                WireCodecId::AnthropicMessages,
                WireCodecId::AnthropicMessages,
                WireCodecId::AnthropicMessagesSse,
            ),
            WireSurface::GeminiGenerateContent => (
                WireCodecId::GeminiGenerateContent,
                WireCodecId::GeminiGenerateContent,
                WireCodecId::GeminiGenerateContentSse,
            ),
            _ => continue,
        };
        profiles.push(ConfiguredWireProfile {
            definition: WireProfileDefinition {
                surface,
                request_codec,
                response_codec,
                stream_codec,
            },
            path_template: if surface == WireSurface::AnthropicMessages {
                provider.anthropic_path.clone()
            } else {
                provider.openai_path.clone()
            },
            stream_path_template: None,
            priority: 0,
        });
    }
    profiles
}

/// Build an Axum-ready finite response triple from an execution.
pub fn build_stream_response_headers(
    status: StatusCode,
    headers: &[(http::HeaderName, HeaderValue)],
    proxy_request_id: &str,
    attempt_count: u32,
) -> HeaderMap {
    let mut outgoing = HeaderMap::new();
    for (name, value) in headers {
        outgoing.append(name.clone(), value.clone());
    }
    if let Ok(value) = HeaderValue::try_from(proxy_request_id) {
        outgoing.insert("x-proxy-request-id", value);
    }
    if let Ok(value) = HeaderValue::try_from(attempt_count.to_string()) {
        outgoing.insert("x-proxy-attempt-count", value);
    }
    let _ = status;
    outgoing
}

static PROXY_REQUEST_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Generate one proxy request ID (unique, opaque, secret-free).
pub fn new_proxy_request_id() -> String {
    let counter = PROXY_REQUEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(counter as u128);
    format!("proxy-{nanos:x}-{counter:x}")
}

// Extend affinity decisions with selector attempt counts for metrics without
// exposing per-session history.
trait AffinityMetrics {
    fn selector_attempts_for_metrics(&self) -> u32;
}

impl AffinityMetrics for crate::model_router::AffinityDecision {
    fn selector_attempts_for_metrics(&self) -> u32 {
        // The Rust affinity cache stores only the validated decision, not the
        // selector attempt breakdown; count a sticky hit as zero new attempts
        // and a miss as one logical selection. The exact attempt/repair
        // breakdown is carried on `ModelSelection` for direct selections.
        0
    }
}
#[cfg(test)]
mod routing_policy_projection_tests {
    use super::*;
    use crate::db::routing_policy::{ExposureMode, ProviderModelPolicy, RoutingPolicyRows};
    use std::collections::BTreeMap;

    fn policy_rows(disabled: &[(&str, &str)]) -> RoutingPolicyRows {
        let mut model_policy = BTreeMap::new();
        for (provider, model) in disabled {
            model_policy.insert(
                ((*provider).to_owned(), (*model).to_owned()),
                ProviderModelPolicy { enabled: false },
            );
        }
        RoutingPolicyRows {
            revision: 7,
            exposure_mode: ExposureMode::Separate,
            model_policy,
            metadata: BTreeMap::new(),
            capacity: BTreeMap::new(),
        }
    }

    /// Build pairs exactly the way production builds them: from the catalog
    /// producer. Hand-writing this vector in the consumer's assumed order is
    /// what let an inverted destructure pass its own test.
    fn catalog_pairs(models: &[(&str, &str, &str)]) -> Vec<(String, String)> {
        let mut cache = crate::catalog::ModelCatalogCache::default();
        for (account, provider, model) in models {
            cache.set_account_provider(*account, *provider);
            let mut input = crate::catalog::ModelInput::new(*model);
            input.protocol = Some("openai".into());
            input.protocol_source = Some("fixture".into());
            input.resolution_status = crate::catalog::ProtocolResolutionStatus::Resolved;
            cache
                .seed_from_account(account, provider, std::slice::from_ref(&input))
                .expect("the fixture seeds one provider model");
        }
        cache.snapshot().provider_model_keys
    }

    #[test]
    fn servable_projection_returns_unique_plain_ids_from_enabled_known_pairs() {
        let pairs = catalog_pairs(&[
            ("account-a", "provider-a", "model-a"),
            ("account-b", "provider-b", "model-a"),
            ("account-c", "provider-a", "model-b"),
            ("account-d", "provider-c", "model-c"),
        ]);
        let policy = crate::routing_policy::RoutingPolicySnapshot::from_rows(policy_rows(&[(
            "provider-a",
            "model-b",
        )]));
        let known = BTreeSet::from(["provider-a".to_owned(), "provider-b".to_owned()]);
        assert_eq!(
            servable_model_ids_from_pairs(&policy, &known, &pairs, None),
            vec!["model-a".to_owned()],
            "multiple enabled pairs deduplicate, disabled pairs and unknown providers drop"
        );
    }

    #[test]
    fn separate_projection_formats_qualified_ids_and_drops_disabled_pairs() {
        let pairs = catalog_pairs(&[
            ("account-a", "provider-a", "model-a"),
            ("account-b", "provider-b", "model-a"),
            ("account-c", "provider-a", "model-b"),
        ]);
        assert!(
            pairs.contains(&("model-a".to_owned(), "provider-a".to_owned())),
            "the catalog producer emits (model_id, provider_id), got {pairs:?}"
        );
        let policy = crate::routing_policy::RoutingPolicySnapshot::from_rows(policy_rows(&[(
            "provider-a",
            "model-b",
        )]));
        let known = BTreeSet::from(["provider-a".to_owned(), "provider-b".to_owned()]);
        let ids = qualified_model_ids(&policy, &known, &pairs, None);
        assert_eq!(
            ids,
            vec![
                "model-a/provider-a".to_owned(),
                "model-a/provider-b".to_owned()
            ],
            "only the disabled pair is excluded; both providers of model-a survive"
        );
    }

    #[test]
    fn separate_projection_drops_pairs_whose_provider_is_unknown() {
        let pairs = catalog_pairs(&[
            ("account-a", "provider-a", "model-a"),
            ("account-b", "provider-b", "model-a"),
        ]);
        let policy = crate::routing_policy::RoutingPolicySnapshot::from_rows(policy_rows(&[]));
        let known = BTreeSet::from(["provider-a".to_owned()]);
        assert_eq!(
            qualified_model_ids(&policy, &known, &pairs, None),
            vec!["model-a/provider-a".to_owned()],
            "an unconfigured provider is dropped even though the catalog holds it"
        );
    }

    #[test]
    fn consolidated_rows_do_not_change_the_qualified_projection_helper() {
        let policy = crate::routing_policy::RoutingPolicySnapshot::from_rows(RoutingPolicyRows {
            revision: 1,
            exposure_mode: ExposureMode::Consolidated,
            ..RoutingPolicyRows::default()
        });
        let known = BTreeSet::from(["provider-a".to_owned()]);
        let pairs = catalog_pairs(&[("account-a", "provider-a", "model-a")]);
        assert_eq!(
            qualified_model_ids(&policy, &known, &pairs, None),
            vec!["model-a/provider-a".to_owned()],
            "the helper is projection-only; mode selection happens in the caller"
        );
    }

    #[test]
    fn stream_response_headers_preserve_repeated_upstream_values() {
        let headers = vec![
            (
                http::HeaderName::from_static("anthropic-beta"),
                http::HeaderValue::from_static("first"),
            ),
            (
                http::HeaderName::from_static("anthropic-beta"),
                http::HeaderValue::from_static("second"),
            ),
        ];
        let outgoing = build_stream_response_headers(http::StatusCode::OK, &headers, "req-1", 1);
        let values: Vec<&str> = outgoing
            .get_all("anthropic-beta")
            .iter()
            .map(|value| value.to_str().expect("header text"))
            .collect();
        assert_eq!(values, vec!["first", "second"]);
        assert_eq!(outgoing.get("x-proxy-request-id").expect("id"), "req-1");
    }
}

#[cfg(test)]
mod insufficient_funds_refusal_tests {
    use super::{ClientSurface, EndpointError, endpoint_error_body_for, map_publication_error};
    use axum::http::StatusCode;
    use serde_json::Value;

    fn body(surface: ClientSurface, error: &EndpointError) -> Value {
        serde_json::from_slice(&endpoint_error_body_for(surface, error))
            .expect("the refusal body is JSON")
    }

    /// An unfunded admission is a payment condition, not a rate limit and not a
    /// provider failure: it answers `402`, names one stable code, and carries
    /// the configured default top-up amount only when one exists.
    #[test]
    fn the_refusal_is_a_402_with_a_stable_code_and_an_optional_hint() {
        let funded_error = EndpointError::InsufficientFunds {
            topup_hint_microdollars: Some(20_000_000),
        };
        assert_eq!(funded_error.status(), StatusCode::PAYMENT_REQUIRED);
        let chat = body(ClientSurface::ChatCompletions, &funded_error);
        assert_eq!(chat["error"]["code"], "insufficient_balance");
        assert_eq!(chat["error"]["topup_hint_microdollars"], 20_000_000);
        assert_eq!(
            chat["error"]["message"],
            "Insufficient prepaid balance or plan allowance"
        );

        let bare = EndpointError::InsufficientFunds {
            topup_hint_microdollars: None,
        };
        assert_eq!(bare.status(), StatusCode::PAYMENT_REQUIRED);
        let bare_body = body(ClientSurface::ChatCompletions, &bare);
        assert_eq!(bare_body["error"]["code"], "insufficient_balance");
        assert!(
            bare_body["error"].get("topup_hint_microdollars").is_none(),
            "an unconfigured amount is omitted, never zero-filled: {bare_body}"
        );

        let messages = body(ClientSurface::Messages, &funded_error);
        assert_eq!(messages["type"], "error");
        assert_eq!(messages["error"]["code"], "insufficient_balance");
        assert_eq!(messages["error"]["topup_hint_microdollars"], 20_000_000);
    }

    #[test]
    fn an_unpriced_model_is_a_secret_free_conflict_with_a_stable_code() {
        let error = map_publication_error(crate::coordinator::PublicationError::ModelNotPriced);
        assert_eq!(error.status(), StatusCode::CONFLICT);
        for surface in [ClientSurface::ChatCompletions, ClientSurface::Messages] {
            let encoded = endpoint_error_body_for(surface, &error);
            let text = String::from_utf8(encoded.clone()).expect("JSON is UTF-8");
            let body: Value = serde_json::from_slice(&encoded).expect("JSON error body");
            let envelope = &body["error"];
            assert_eq!(envelope["code"], "model_not_priced");
            assert_eq!(
                envelope["message"],
                "This model is not priced by the operator"
            );
            assert!(!text.contains("model-a"));
            assert!(!text.contains("credential"));
            assert!(!text.contains("microdollars"));
        }
    }
}

#[cfg(test)]
mod backend_busy_mapping_tests {
    use super::{
        ClientSurface, EndpointError, endpoint_error_body_for, map_finite_error,
        map_publication_error, map_stream_error,
    };
    use crate::coordinator::{
        FinalizationError, FiniteCoordinatorError, PublicationError, StreamingCoordinatorError,
    };
    use crate::db::DatabaseError;
    use crate::routing::ClaimError;
    use axum::http::StatusCode;
    use serde_json::Value;

    fn busy_database(operation: &str) -> DatabaseError {
        DatabaseError::BackendBusy {
            operation: operation.to_owned(),
            busy_timeout_ms: 5_000,
            detail: "PostgreSQL connection pool is saturated".to_owned(),
        }
    }

    fn body(surface: ClientSurface, error: &EndpointError) -> (String, Value) {
        let encoded = endpoint_error_body_for(surface, error);
        let text = String::from_utf8(encoded.clone()).expect("error body is UTF-8");
        let value: Value = serde_json::from_slice(&encoded).expect("error body is JSON");
        (text, value)
    }

    #[test]
    fn direct_busy_publication_and_finalization_are_the_overload_error() {
        let publication =
            map_publication_error(PublicationError::Database(busy_database("publication")));
        assert!(matches!(publication, EndpointError::BackendBusy));
        assert_eq!(publication.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(publication.retry_after_seconds(), Some(5));
        assert_eq!(publication.to_string(), "Service temporarily busy");

        let finite = map_finite_error(FiniteCoordinatorError::Finalization(
            FinalizationError::BackendBusy,
        ));
        assert!(matches!(finite, EndpointError::BackendBusy));
        assert_eq!(finite.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(finite.retry_after_seconds(), Some(5));

        let stream = map_stream_error(StreamingCoordinatorError::Finalization(
            FinalizationError::BackendBusy,
        ));
        assert!(matches!(stream, EndpointError::BackendBusy));
        assert_eq!(stream.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(stream.retry_after_seconds(), Some(5));
    }

    #[test]
    fn wrapped_finalization_database_busy_is_the_overload_error() {
        let finite = map_finite_error(FiniteCoordinatorError::Finalization(
            FinalizationError::Database(busy_database("finalization")),
        ));
        assert!(matches!(finite, EndpointError::BackendBusy));
        assert_eq!(finite.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(finite.retry_after_seconds(), Some(5));
        let (finite_text, finite_body) = body(ClientSurface::ChatCompletions, &finite);
        assert_eq!(finite_body["error"]["code"], "service_busy");
        assert!(!finite_text.contains("PostgreSQL"));

        let stream = map_stream_error(StreamingCoordinatorError::Finalization(
            FinalizationError::Database(busy_database("finalization")),
        ));
        assert!(matches!(stream, EndpointError::BackendBusy));
        assert_eq!(stream.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(stream.retry_after_seconds(), Some(5));
        let (stream_text, stream_body) = body(ClientSurface::Messages, &stream);
        assert_eq!(stream_body["error"]["code"], "service_busy");
        assert!(!stream_text.contains("PostgreSQL"));

        let generic_query = || DatabaseError::Query {
            operation: "finalization".to_owned(),
            source: Box::new(crate::db::sql::Error::Backend {
                detail: "server unreachable".to_owned(),
            }),
        };
        let generic_finite = map_finite_error(FiniteCoordinatorError::Finalization(
            FinalizationError::Database(generic_query()),
        ));
        assert!(matches!(generic_finite, EndpointError::Finalization));
        assert_eq!(generic_finite.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(generic_finite.retry_after_seconds(), None);

        let generic_stream = map_stream_error(StreamingCoordinatorError::Finalization(
            FinalizationError::Database(generic_query()),
        ));
        assert!(matches!(generic_stream, EndpointError::Finalization));
        assert_eq!(generic_stream.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(generic_stream.retry_after_seconds(), None);
    }

    #[test]
    fn generic_database_internal_and_sqlite_busy_failures_stay_non_overload() {
        let unavailable =
            map_publication_error(PublicationError::Database(DatabaseError::Unavailable {
                operation: "publication".to_owned(),
                detail: "server unreachable".to_owned(),
            }));
        assert!(matches!(unavailable, EndpointError::Internal));
        assert_eq!(unavailable.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(unavailable.retry_after_seconds(), None);

        let sqlite_busy = map_publication_error(PublicationError::Database(DatabaseError::Busy {
            operation: "publication".to_owned(),
            busy_timeout_ms: 5_000,
            source: Box::new(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows),
        }));
        assert!(matches!(sqlite_busy, EndpointError::Internal));
        assert_eq!(sqlite_busy.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(sqlite_busy.retry_after_seconds(), None);

        let finalization_database = FinalizationError::Database(DatabaseError::Unavailable {
            operation: "finalization".to_owned(),
            detail: "server unreachable".to_owned(),
        });
        let finite = map_finite_error(FiniteCoordinatorError::Finalization(finalization_database));
        assert!(matches!(finite, EndpointError::Finalization));
        assert_eq!(finite.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(finite.retry_after_seconds(), None);

        let stream = map_stream_error(StreamingCoordinatorError::Finalization(
            FinalizationError::RetryExhausted("sanitized failure".to_owned()),
        ));
        assert!(matches!(stream, EndpointError::Finalization));
        assert_eq!(stream.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(stream.retry_after_seconds(), None);
    }

    #[test]
    fn compensation_failure_keeps_its_claim_mapping_even_with_a_busy_primary() {
        let error = map_publication_error(PublicationError::Compensation {
            primary: Box::new(PublicationError::Database(busy_database("publication"))),
            compensation: ClaimError::CapacityExhausted,
        });
        assert!(matches!(error, EndpointError::Claim));
        assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(error.retry_after_seconds(), None);
    }

    #[test]
    fn busy_body_is_stable_and_carries_no_database_detail() {
        let error = EndpointError::BackendBusy;
        for surface in [ClientSurface::ChatCompletions, ClientSurface::Messages] {
            let (text, value) = body(surface, &error);
            if surface == ClientSurface::Messages {
                assert_eq!(value["type"], "error");
                assert_eq!(value["error"]["type"], "api_error");
                assert_eq!(value["error"]["code"], "service_busy");
                assert_eq!(value["error"]["message"], "Service temporarily busy");
            } else {
                assert_eq!(value["error"]["code"], "service_busy");
                assert_eq!(value["error"]["message"], "Service temporarily busy");
            }
            for forbidden in [
                "PostgreSQL",
                "connection pool",
                "saturated",
                "busy_timeout",
                "publication",
                "finalization",
                "SELECT",
                "INSERT",
                "operation",
                "detail",
            ] {
                assert!(
                    !text.contains(forbidden),
                    "client body leaked {forbidden:?}: {text}"
                );
            }
        }
    }

    #[test]
    fn non_busy_errors_never_report_a_retry_hint() {
        for error in [
            EndpointError::Internal,
            EndpointError::Claim,
            EndpointError::Finalization,
            EndpointError::Admission,
            EndpointError::ModelNotPriced,
        ] {
            assert_eq!(error.retry_after_seconds(), None, "{error:?}");
        }
        let (text, value) = body(ClientSurface::ChatCompletions, &EndpointError::Internal);
        assert!(value["error"].get("code").is_none());
        assert!(!text.contains("service_busy"));
    }
}

#[cfg(test)]
mod catalog_hydration_tests {
    use super::build_generation_catalog;
    use crate::config::{AccountConfig, Config, ProviderConfig};
    use crate::db::sql::params;
    use crate::db::{Database, DatabaseConfig, MigrationRunner};

    #[tokio::test(flavor = "current_thread")]
    async fn generation_catalog_hydrates_exact_support_metadata_and_freshness() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("catalog.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        database
            .sql_call(|connection| {
                connection.execute(
                    "INSERT INTO accounts (id, name, api_key_env, enabled, weight, provider_id) VALUES (1, 'account-a', 'KEY_A', 1, 1.0, 'provider-p')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO accounts (id, name, api_key_env, enabled, weight, provider_id) VALUES (2, 'account-b', 'KEY_B', 1, 1.0, 'provider-p')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO models (model_id, display_name, protocol, capabilities, source_metadata, protocol_source, first_seen_at, last_seen_at, resolution_status, provider_id) VALUES ('durable-model', 'Durable Model', 'openai', '{\"supports_tools\":true}', '{}', 'refresh', datetime('now'), datetime('now'), 'resolved', 'provider-p')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO provider_model_metadata (model_id, provider_id, display_name, protocol, capabilities, source_metadata, protocol_source, first_seen_at, last_seen_at, resolution_status) VALUES ('durable-model', 'provider-p', 'Provider Model', 'openai', '{\"supports_tools\":true,\"supports_vision\":true}', '{}', 'refresh', datetime('now'), datetime('now'), 'resolved')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO account_models (account_id, model_id, enabled) VALUES (1, 'durable-model', 1)",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO catalog_refresh_state (account_id, provider_id, last_successful_refresh_at, last_outcome, model_count) VALUES (1, 'provider-p', datetime('now'), 'success_authoritative', 1)",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("catalog fixture inserts");

        let mut config = Config::default();
        let accounts = ["account-a", "account-b"]
            .into_iter()
            .map(|name| AccountConfig {
                name: name.to_owned(),
                api_key_env: "FIXTURE_KEY".to_owned(),
                ..AccountConfig::default()
            })
            .collect();
        config.providers.insert(
            "provider-p".to_owned(),
            ProviderConfig {
                id: "provider-p".to_owned(),
                base_url: "http://127.0.0.1:9000".to_owned(),
                accounts,
                ..ProviderConfig::default()
            },
        );

        let durable_accounts =
            crate::db::domains::coordinator_endpoints::durable_accounts(&database)
                .await
                .expect("durable accounts read");
        let catalog = build_generation_catalog(&config, &database, &durable_accounts)
            .await
            .expect("generation catalog hydrates");

        assert_eq!(
            catalog.supporting_accounts("durable-model"),
            vec!["account-a"],
            "only the account with durable support may route the model"
        );
        assert!(catalog.account_supports_model("account-a", "durable-model"));
        assert!(!catalog.account_supports_model("account-b", "durable-model"));
        let provider_model = catalog
            .get_provider_model_entry("durable-model", "provider-p")
            .expect("provider metadata is hydrated");
        assert_eq!(provider_model.protocol.as_deref(), Some("openai"));
        assert_eq!(provider_model.capabilities.supports_tools, Some(true));
        assert_eq!(provider_model.capabilities.supports_vision, Some(true));
        assert_eq!(
            provider_model.resolution_status,
            crate::catalog::ProtocolResolutionStatus::Resolved
        );
        let model = catalog
            .get_model("durable-model")
            .expect("model is hydrated");
        assert_eq!(model.capabilities.supports_tools, Some(true));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_secs() as i64;
        assert!(catalog.account_model_is_fresh("account-a", 86_400, now));
        assert!(!catalog.account_model_is_fresh("account-b", 86_400, now));
        let _ = database.close().await;
    }
}
