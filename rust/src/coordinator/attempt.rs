//! One provider-bound attempt: prepare once, submit once.

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use std::time::{Duration, Instant};
use thiserror::Error;

use crate::{
    config::{ProviderAuthConfig, ProviderConfig, ProviderStaticHeaderConfig},
    providers::{ProviderClientPool, ProviderClientPoolError, ProviderResponse, TransportError},
    request::{
        AdmittedRequest,
        limits::{DEFAULT_MAX_REQUEST_BODY_BYTES, MAX_PROVIDER_REQUEST_BODY_BYTES},
    },
    wire::ir::ClientSurface,
    wire::{ConfiguredWireProfile, WireRuntime, WireRuntimeContext, WireRuntimeError},
};

use super::{
    CoordinatorFaultInjector, CrashFaultPoint, FinalizationIdentity, wire_resolver::WireCandidate,
};

#[derive(Debug, Clone)]
pub struct AttemptInput {
    pub identity: FinalizationIdentity,
    pub provider: ProviderConfig,
    pub account_api_key: Option<String>,
    /// The original incoming headers.  Local credentials, hop-by-hop, and
    /// framing headers are filtered before provider headers are overlaid.
    pub incoming_headers: HeaderMap,
    /// Caller request identity forwarded only through the canonical request
    /// ID header when present; generated IDs stay bounded and secret-free.
    pub request_id: Option<String>,
    pub correlation_id: Option<String>,
    pub raw_body: Bytes,
    pub client_surface: ClientSurface,
    pub profile: ConfiguredWireProfile,
    pub stream: bool,
    pub candidate_fingerprint: String,
}

/// Borrowed request data used only during synchronous preparation.  Nothing
/// in this value may cross the `submit_once` await boundary.
pub struct AttemptPreparation<'a> {
    pub(crate) identity: &'a FinalizationIdentity,
    pub(crate) provider: &'a ProviderConfig,
    pub(crate) account_api_key: Option<&'a str>,
    pub(crate) incoming_headers: &'a HeaderMap,
    pub(crate) request_id: Option<&'a str>,
    pub(crate) correlation_id: Option<&'a str>,
    pub(crate) raw_body: &'a Bytes,
    pub(crate) client_surface: ClientSurface,
    pub(crate) profile: &'a ConfiguredWireProfile,
    pub(crate) stream: bool,
    pub(crate) candidate_fingerprint: &'a str,
}

#[derive(Clone)]
pub struct PreparedUpstreamAttempt {
    pub identity: FinalizationIdentity,
    pub provider_id: String,
    pub account_name: String,
    pub upstream_model_id: String,
    pub profile: ConfiguredWireProfile,
    pub candidate_fingerprint: String,
    pub method: Method,
    pub path: String,
    pub headers: HeaderMap,
    pub body: Bytes,
    pub stream: bool,
}

impl std::fmt::Debug for PreparedUpstreamAttempt {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedUpstreamAttempt")
            .field("identity", &self.identity)
            .field("provider_id", &self.provider_id)
            .field("account_name", &self.account_name)
            .field("upstream_model_id", &self.upstream_model_id)
            .field("profile", &self.profile.definition.surface)
            .field("candidate_fingerprint", &self.candidate_fingerprint)
            .field("method", &self.method)
            .field("path", &self.path)
            .field(
                "header_names",
                &self
                    .headers
                    .keys()
                    .map(HeaderName::as_str)
                    .collect::<Vec<_>>(),
            )
            .field("body_bytes", &self.body.len())
            .field("stream", &self.stream)
            .finish()
    }
}

#[derive(Debug, Error)]
pub enum AttemptError {
    #[error("wire request preparation failed: {0}")]
    Wire(#[from] WireRuntimeError),
    #[error("provider client lookup failed: {0}")]
    ClientPool(#[from] ProviderClientPoolError),
    #[error("provider transport failed: {0}")]
    Transport(#[from] TransportError),
    #[error("provider attempt input is invalid: {0}")]
    InvalidInput(String),
    #[error("injected crash fault at {point:?}")]
    Injected { point: CrashFaultPoint },
}

#[derive(Debug)]
pub struct UpstreamResponseEvidence {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: crate::providers::ProviderBody,
    pub upstream_request_id: Option<String>,
    pub headers_elapsed: Duration,
    pub bytes_observed: usize,
}

#[derive(Clone, Debug)]
pub struct AttemptBuilder {
    clients: ProviderClientPool,
    wire: WireRuntime,
    fault_injector: Option<CoordinatorFaultInjector>,
    request_body_limit: usize,
}

impl AttemptBuilder {
    pub fn new(clients: ProviderClientPool, wire: WireRuntime) -> Self {
        Self {
            clients,
            wire,
            fault_injector: None,
            request_body_limit: DEFAULT_MAX_REQUEST_BODY_BYTES,
        }
    }

    /// Bound the outbound request the wire context accepts and emits.
    /// The ceiling is clamped to the transport's legal range and never
    /// alters the separate provider response bound.
    pub fn with_request_body_limit(mut self, limit: usize) -> Self {
        self.request_body_limit = limit.clamp(
            DEFAULT_MAX_REQUEST_BODY_BYTES,
            MAX_PROVIDER_REQUEST_BODY_BYTES,
        );
        self
    }

    /// Attach a test-only crash fault injector for provider-send
    /// boundaries. `None` (the default) keeps submission unchanged.
    pub fn with_fault_injector(mut self, injector: CoordinatorFaultInjector) -> Self {
        self.fault_injector = Some(injector);
        self
    }

    pub fn prepare(&self, input: AttemptInput) -> Result<PreparedUpstreamAttempt, AttemptError> {
        validate_input(&input)?;
        self.prepare_with_admission(input, None)
    }

    /// Prepare an attempt from the admission result already used to build
    /// routing facts.  This keeps request decoding at the M6 boundary exactly
    /// once on the finite coordinator path.
    pub fn prepare_admitted(
        &self,
        input: AttemptInput,
        admission: AdmittedRequest,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        validate_input(&input)?;
        self.prepare_with_admission(input, Some(admission))
    }

    pub(crate) fn prepare_borrowed(
        &self,
        input: AttemptPreparation<'_>,
        admission: &AdmittedRequest,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        self.prepare_parts(input, Some(admission))
    }

    fn prepare_with_admission(
        &self,
        input: AttemptInput,
        admission: Option<AdmittedRequest>,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        let borrowed = AttemptPreparation {
            identity: &input.identity,
            provider: &input.provider,
            account_api_key: input.account_api_key.as_deref(),
            incoming_headers: &input.incoming_headers,
            request_id: input.request_id.as_deref(),
            correlation_id: input.correlation_id.as_deref(),
            raw_body: &input.raw_body,
            client_surface: input.client_surface,
            profile: &input.profile,
            stream: input.stream,
            candidate_fingerprint: &input.candidate_fingerprint,
        };
        self.prepare_parts(borrowed, admission.as_ref())
    }

    fn prepare_parts(
        &self,
        input: AttemptPreparation<'_>,
        admission: Option<&AdmittedRequest>,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        let mut context = WireRuntimeContext::new(
            input.client_surface,
            input.profile.clone(),
            input.identity.model_id.clone(),
            input.identity.upstream_model_id.clone(),
        );
        context.provider_id = Some(input.identity.provider_id.clone());
        context.provider_kind = input.provider.kind.clone();
        // Bound the outbound request exactly as the live server bounds
        // inbound admission, so any admitted body can be adapted and sent.
        // `max_provider_body_bytes` remains the separate response bound.
        context.max_request_body_bytes = self.request_body_limit;
        context.max_encoded_body_bytes = self.request_body_limit;
        if let Some(surface) = input
            .provider
            .wire_surfaces
            .get(input.profile.definition.surface.as_str())
        {
            context = context.with_compaction(
                crate::wire::compaction_capabilities_from_surface_config(surface),
            );
        }
        let body = match admission {
            Some(admission) => {
                self.wire
                    .prepare_admitted_dispatch(admission, (*input.raw_body).clone(), &context)?
                    .body
            }
            None => {
                self.wire
                    .prepare_request(input.raw_body, &context)?
                    .body
                    .bytes
            }
        };
        let path_template = if input.stream {
            input
                .profile
                .stream_path_template
                .as_deref()
                .unwrap_or(&input.profile.path_template)
        } else {
            &input.profile.path_template
        };
        let path = expand_path(path_template, &input.identity.upstream_model_id)?;
        let identity = input.identity.clone();
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::ACCEPT,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::USER_AGENT,
            HeaderValue::from_static(concat!("eggpool-rust/", env!("CARGO_PKG_VERSION"))),
        );
        add_forwarded_headers(&mut headers, input.incoming_headers)?;
        add_request_identity_headers(
            &mut headers,
            input.request_id.or_else(|| {
                (!input.identity.proxy_request_id.is_empty())
                    .then_some(input.identity.proxy_request_id.as_str())
            }),
            input.correlation_id,
        )?;
        add_static_headers(&mut headers, &input.provider.headers)?;
        if let Some(surface) = input
            .provider
            .wire_surfaces
            .get(input.profile.definition.surface.as_str())
        {
            add_static_headers(&mut headers, &surface.headers)?;
            add_auth_header(
                &mut headers,
                surface.auth.as_ref().unwrap_or(&input.provider.auth),
                input.account_api_key,
            )?;
        } else {
            add_auth_header(&mut headers, &input.provider.auth, input.account_api_key)?;
        }
        Ok(PreparedUpstreamAttempt {
            identity: identity.clone(),
            provider_id: identity.provider_id.clone(),
            account_name: identity.account_name.clone(),
            upstream_model_id: identity.upstream_model_id.clone(),
            profile: input.profile.clone(),
            candidate_fingerprint: input.candidate_fingerprint.to_owned(),
            method: Method::POST,
            path,
            headers,
            body,
            stream: input.stream,
        })
    }

    pub async fn submit_once(
        &self,
        attempt: PreparedUpstreamAttempt,
    ) -> Result<UpstreamResponseEvidence, AttemptError> {
        if let Some(injector) = self.fault_injector.as_ref() {
            injector.pause_at(CrashFaultPoint::ProviderSendStartBefore);
            if injector.should_fail(CrashFaultPoint::ProviderSendStartBefore) {
                return Err(AttemptError::Injected {
                    point: CrashFaultPoint::ProviderSendStartBefore,
                });
            }
        }
        let client = self
            .clients
            .get_client(&attempt.provider_id, Some(&attempt.account_name))?;
        let started = Instant::now();
        let response: ProviderResponse = client
            .send(attempt.method, &attempt.path, attempt.headers, attempt.body)
            .await?;
        if let Some(injector) = self.fault_injector.as_ref() {
            injector.pause_at(CrashFaultPoint::ProviderHeaderReceiptAfter);
            if injector.should_fail(CrashFaultPoint::ProviderHeaderReceiptAfter) {
                return Err(AttemptError::Injected {
                    point: CrashFaultPoint::ProviderHeaderReceiptAfter,
                });
            }
        }
        let upstream_request_id = [
            "x-request-id",
            "request-id",
            "anthropic-request-id",
            "x-amzn-requestid",
        ]
        .iter()
        .find_map(|name| response.headers.get(*name))
        .and_then(|value| value.to_str().ok())
        .map(|value| value.chars().take(128).collect());
        Ok(UpstreamResponseEvidence {
            status: response.status,
            headers: response.headers,
            body: response.body,
            upstream_request_id,
            headers_elapsed: started.elapsed(),
            bytes_observed: 0,
        })
    }

    pub fn prepare_candidates(
        &self,
        profiles: Vec<ConfiguredWireProfile>,
        fingerprint: impl Into<String>,
    ) -> Vec<WireCandidate> {
        let fingerprint = fingerprint.into();
        profiles
            .into_iter()
            .map(|profile| WireCandidate::new(profile, fingerprint.clone()))
            .collect()
    }

    pub(crate) fn prepare_candidates_borrowed(
        &self,
        profiles: &[ConfiguredWireProfile],
        fingerprint: &str,
    ) -> Vec<WireCandidate> {
        profiles
            .iter()
            .cloned()
            .map(|profile| WireCandidate::new(profile, fingerprint))
            .collect()
    }

    /// Prepare one native remote-compaction attempt.
    ///
    /// The compact operation reuses the neutral HTTP transport and
    /// dispatch-time auth/header ownership but selects the provider-owned
    /// compact path and preserves the source-native compact JSON (with only
    /// the EggPool-owned model rewrite). There is no translated fallback:
    /// missing v1 capability or compact path fails here, before provider
    /// submission, rather than risking a lossy replacement history. No
    /// prompt, summary, or history content enters the error.
    pub fn prepare_compact(
        &self,
        input: AttemptInput,
        admission: &crate::request::CompactAdmittedRequest,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        validate_input(&input)?;
        let borrowed = AttemptPreparation {
            identity: &input.identity,
            provider: &input.provider,
            account_api_key: input.account_api_key.as_deref(),
            incoming_headers: &input.incoming_headers,
            request_id: input.request_id.as_deref(),
            correlation_id: input.correlation_id.as_deref(),
            raw_body: &input.raw_body,
            client_surface: input.client_surface,
            profile: &input.profile,
            stream: input.stream,
            candidate_fingerprint: &input.candidate_fingerprint,
        };
        self.prepare_compact_borrowed(borrowed, admission)
    }

    /// Prepare compact dispatch from borrowed request/generation state. The
    /// borrow ends before the returned owned attempt is submitted.
    pub(crate) fn prepare_compact_borrowed(
        &self,
        input: AttemptPreparation<'_>,
        admission: &crate::request::CompactAdmittedRequest,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        validate_preparation(&input)?;
        if input.stream {
            return Err(AttemptError::InvalidInput(
                "compact operations are finite-only".into(),
            ));
        }
        if input.client_surface != ClientSurface::Responses {
            return Err(AttemptError::InvalidInput(
                "compact operations require the Responses surface".into(),
            ));
        }
        if input.profile.definition.surface != crate::wire::WireSurface::OpenaiResponses {
            return Err(AttemptError::Wire(
                crate::wire::WireRuntimeError::RequestAdaptation(crate::wire::CodecError {
                    reason: crate::wire::CodecReasonCode::UnsupportedSemanticFeature,
                    field: Some("compact.upstream_surface".into()),
                    source_surface: Some(crate::wire::WireSurface::OpenaiResponses),
                    target_surface: Some(input.profile.definition.surface),
                }),
            ));
        }
        let surface_key = input.profile.definition.surface.as_str();
        let capabilities = input
            .provider
            .wire_surfaces
            .get(surface_key)
            .map(crate::wire::compaction_capabilities_from_surface_config)
            .unwrap_or_default();
        if !capabilities.native_v1_supported() {
            return Err(AttemptError::Wire(
                crate::wire::WireRuntimeError::RequestAdaptation(crate::wire::CodecError {
                    reason: crate::wire::CodecReasonCode::UnsupportedSemanticFeature,
                    field: Some("compact.remote_compaction_v1".into()),
                    source_surface: Some(crate::wire::WireSurface::OpenaiResponses),
                    target_surface: Some(input.profile.definition.surface),
                }),
            ));
        }
        let mut context = WireRuntimeContext::new(
            input.client_surface,
            input.profile.clone(),
            input.identity.model_id.clone(),
            input.identity.upstream_model_id.clone(),
        );
        context.provider_id = Some(input.identity.provider_id.clone());
        context.provider_kind = input.provider.kind.clone();
        context.max_request_body_bytes = self.request_body_limit;
        context.max_encoded_body_bytes = self.request_body_limit;
        context = context.with_compaction(capabilities.clone());
        let prepared =
            self.wire
                .prepare_compact_dispatch(admission, input.raw_body.clone(), &context)?;
        let compact_template = capabilities
            .compact_path_template
            .as_deref()
            .unwrap_or(&input.profile.path_template);
        let path = expand_path(compact_template, &input.identity.upstream_model_id)?;
        let identity = input.identity.clone();
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::ACCEPT,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::USER_AGENT,
            HeaderValue::from_static(concat!("eggpool-rust/", env!("CARGO_PKG_VERSION"))),
        );
        add_forwarded_headers(&mut headers, input.incoming_headers)?;
        add_request_identity_headers(
            &mut headers,
            input.request_id.or_else(|| {
                (!input.identity.proxy_request_id.is_empty())
                    .then_some(input.identity.proxy_request_id.as_str())
            }),
            input.correlation_id,
        )?;
        add_static_headers(&mut headers, &input.provider.headers)?;
        if let Some(surface) = input
            .provider
            .wire_surfaces
            .get(input.profile.definition.surface.as_str())
        {
            add_static_headers(&mut headers, &surface.headers)?;
            add_auth_header(
                &mut headers,
                surface.auth.as_ref().unwrap_or(&input.provider.auth),
                input.account_api_key,
            )?;
        } else {
            add_auth_header(&mut headers, &input.provider.auth, input.account_api_key)?;
        }
        Ok(PreparedUpstreamAttempt {
            identity: identity.clone(),
            provider_id: identity.provider_id.clone(),
            account_name: identity.account_name.clone(),
            upstream_model_id: identity.upstream_model_id.clone(),
            profile: input.profile.clone(),
            candidate_fingerprint: input.candidate_fingerprint.to_owned(),
            method: Method::POST,
            path,
            headers,
            body: prepared.body,
            stream: false,
        })
    }

    /// Prepare one operator-qualified OpenAI embeddings request without
    /// passing its typed payload through the dialogue wire kernel.
    pub(crate) fn prepare_embedding_borrowed(
        &self,
        input: AttemptPreparation<'_>,
        embedding: &crate::request::embeddings::EmbeddingRequest,
    ) -> Result<PreparedUpstreamAttempt, AttemptError> {
        validate_preparation(&input)?;
        if input.stream || input.client_surface != ClientSurface::ChatCompletions {
            return Err(AttemptError::InvalidInput(
                "embeddings operations are finite OpenAI requests".into(),
            ));
        }
        let path = input
            .provider
            .embeddings_path
            .as_deref()
            .filter(|_| {
                input
                    .provider
                    .embedding_models
                    .contains(&input.identity.model_id)
            })
            .ok_or_else(|| {
                AttemptError::InvalidInput("embeddings provider is not qualified".into())
            })?;
        let body = embedding
            .upstream_body(&input.identity.upstream_model_id)
            .map_err(|_| AttemptError::InvalidInput("embeddings request is invalid".into()))?;
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::ACCEPT,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::USER_AGENT,
            HeaderValue::from_static(concat!("eggpool-rust/", env!("CARGO_PKG_VERSION"))),
        );
        add_forwarded_headers(&mut headers, input.incoming_headers)?;
        add_request_identity_headers(
            &mut headers,
            input.request_id.or_else(|| {
                (!input.identity.proxy_request_id.is_empty())
                    .then_some(input.identity.proxy_request_id.as_str())
            }),
            input.correlation_id,
        )?;
        add_static_headers(&mut headers, &input.provider.headers)?;
        if let Some(surface) = input
            .provider
            .wire_surfaces
            .get(input.profile.definition.surface.as_str())
        {
            add_static_headers(&mut headers, &surface.headers)?;
            add_auth_header(
                &mut headers,
                surface.auth.as_ref().unwrap_or(&input.provider.auth),
                input.account_api_key,
            )?;
        } else {
            add_auth_header(&mut headers, &input.provider.auth, input.account_api_key)?;
        }
        Ok(PreparedUpstreamAttempt {
            identity: input.identity.clone(),
            provider_id: input.identity.provider_id.clone(),
            account_name: input.identity.account_name.clone(),
            upstream_model_id: input.identity.upstream_model_id.clone(),
            profile: input.profile.clone(),
            candidate_fingerprint: input.candidate_fingerprint.to_owned(),
            method: Method::POST,
            path: path.to_owned(),
            headers,
            body,
            stream: false,
        })
    }
}

fn validate_input(input: &AttemptInput) -> Result<(), AttemptError> {
    if input.identity.provider_id.trim().is_empty() || input.identity.model_id.trim().is_empty() {
        return Err(AttemptError::InvalidInput(
            "provider and model are required".into(),
        ));
    }
    if input.raw_body.is_empty() {
        return Err(AttemptError::InvalidInput("request body is empty".into()));
    }
    Ok(())
}

fn validate_preparation(input: &AttemptPreparation<'_>) -> Result<(), AttemptError> {
    if input.identity.provider_id.trim().is_empty() || input.identity.model_id.trim().is_empty() {
        return Err(AttemptError::InvalidInput(
            "provider and model are required".into(),
        ));
    }
    if input.raw_body.is_empty() {
        return Err(AttemptError::InvalidInput("request body is empty".into()));
    }
    Ok(())
}

const HOP_BY_HOP_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

const LOCAL_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "x-api-key",
    "host",
    "content-length",
    "cookie",
    "cookie2",
    // Content coding stays request-local: admission rejects non-identity
    // `Content-Encoding`, while `Accept-Encoding` is never forwarded to ask a
    // provider for a coding EggPool cannot decode.
    "accept-encoding",
    "content-encoding",
    "x-eggpool-route-session",
];

fn add_forwarded_headers(
    headers: &mut HeaderMap,
    incoming: &HeaderMap,
) -> Result<(), AttemptError> {
    let connection_tokens = incoming
        .get_all(http::header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(|value| value.trim().to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>();
    let mut replaced: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (name, value) in incoming {
        let lower = name.as_str().to_ascii_lowercase();
        if HOP_BY_HOP_HEADERS.contains(&lower.as_str())
            || LOCAL_HEADERS.contains(&lower.as_str())
            || connection_tokens.contains(&lower)
        {
            continue;
        }
        // The first forwarded value for a name replaces any locally seeded
        // default; later values for the same name are distinct header lines
        // and must be preserved in order.
        if replaced.insert(lower) {
            headers.insert(name.clone(), value.clone());
        } else {
            headers.append(name.clone(), value.clone());
        }
    }
    Ok(())
}

fn add_request_identity_headers(
    headers: &mut HeaderMap,
    request_id: Option<&str>,
    correlation_id: Option<&str>,
) -> Result<(), AttemptError> {
    for (name, value) in [
        ("x-request-id", request_id),
        ("x-correlation-id", correlation_id),
    ] {
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            continue;
        };
        // Truncate on a char boundary: a byte index that lands mid-character
        // would otherwise fail the whole request instead of shortening it.
        let truncated = if value.len() <= 128 {
            value
        } else {
            let mut end = 128;
            while end > 0 && !value.is_char_boundary(end) {
                end -= 1;
            }
            &value[..end]
        };
        headers.insert(
            HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| AttemptError::InvalidInput("invalid request ID header".into()))?,
            HeaderValue::try_from(truncated)
                .map_err(|_| AttemptError::InvalidInput("invalid request ID value".into()))?,
        );
    }
    Ok(())
}

fn expand_path(template: &str, model_id: &str) -> Result<String, AttemptError> {
    if !template.starts_with('/') || template.contains("//") || template.contains("..") {
        return Err(AttemptError::InvalidInput(
            "provider path is not relative and safe".into(),
        ));
    }
    // `model_id` is client-controlled: encode it as a single path segment so
    // `a/b`, `foo?x=1`, or `foo#bar` cannot inject extra segments, query, or
    // fragment into the upstream target.
    let encoded = encode_path_segment(model_id);
    if encoded.is_empty() {
        return Err(AttemptError::InvalidInput("provider model is empty".into()));
    }
    let expanded = template
        .replace("{model}", &encoded)
        .replace("{model_id}", &encoded);
    if expanded.contains("//") || expanded.contains("..") {
        return Err(AttemptError::InvalidInput(
            "provider path is not relative and safe".into(),
        ));
    }
    Ok(expanded)
}

/// Percent-encode a single path segment (RFC 3986 unreserved set stays
/// literal; everything else — including `/ ? #` — is encoded).
fn encode_path_segment(segment: &str) -> String {
    const UNRESERVED: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.~";
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if UNRESERVED.contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn add_static_headers(
    headers: &mut HeaderMap,
    values: &[ProviderStaticHeaderConfig],
) -> Result<(), AttemptError> {
    for value in values {
        let raw = match (
            value.value.as_ref().map(|secret| secret.expose_secret()),
            value.value_env.as_deref(),
        ) {
            (Some(value), _) => Some(value.to_owned()),
            (None, Some(environment)) => std::env::var(environment).ok(),
            (None, None) => None,
        };
        let Some(raw) = raw.as_deref() else { continue };
        if raw
            .chars()
            .any(|character| matches!(character, '\r' | '\n' | '\0'))
        {
            return Err(AttemptError::InvalidInput(
                "provider header value contains a control character".into(),
            ));
        }
        let name = HeaderName::try_from(value.name.as_str())
            .map_err(|_| AttemptError::InvalidInput("invalid provider header name".into()))?;
        let header = HeaderValue::try_from(raw)
            .map_err(|_| AttemptError::InvalidInput("invalid provider header value".into()))?;
        headers.insert(name, header);
    }
    Ok(())
}

fn add_auth_header(
    headers: &mut HeaderMap,
    auth: &ProviderAuthConfig,
    key: Option<&str>,
) -> Result<(), AttemptError> {
    if auth.mode.eq_ignore_ascii_case("none") {
        if let Some(key) = key.filter(|value| !value.is_empty()) {
            for additional in &auth.additional {
                add_auth_header_value(
                    headers,
                    &additional.header,
                    &additional.mode,
                    &additional.scheme,
                    key,
                )?;
            }
        }
        return Ok(());
    }
    let key = key
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AttemptError::InvalidInput("provider credential is required".into()))?;
    let value = if matches!(auth.mode.as_str(), "api_key" | "raw_authorization") {
        key.to_owned()
    } else {
        format!("{} {key}", auth.scheme)
    };
    let name = HeaderName::try_from(auth.header.as_str())
        .map_err(|_| AttemptError::InvalidInput("invalid provider auth header".into()))?;
    let value = HeaderValue::try_from(value)
        .map_err(|_| AttemptError::InvalidInput("invalid provider auth value".into()))?;
    headers.insert(name, value);
    for additional in &auth.additional {
        add_auth_header_value(
            headers,
            &additional.header,
            &additional.mode,
            &additional.scheme,
            key,
        )?;
    }
    Ok(())
}

fn add_auth_header_value(
    headers: &mut HeaderMap,
    header: &str,
    mode: &str,
    scheme: &str,
    key: &str,
) -> Result<(), AttemptError> {
    if mode.eq_ignore_ascii_case("none") {
        return Ok(());
    }
    let value = if matches!(mode, "api_key" | "raw_authorization") {
        key.to_owned()
    } else {
        format!("{} {key}", scheme)
    };
    let name = HeaderName::try_from(header)
        .map_err(|_| AttemptError::InvalidInput("invalid provider auth header".into()))?;
    let value = HeaderValue::try_from(value)
        .map_err(|_| AttemptError::InvalidInput("invalid provider auth value".into()))?;
    headers.insert(name, value);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{add_forwarded_headers, add_request_identity_headers};
    use http::{HeaderMap, HeaderValue};

    #[test]
    fn forwarded_headers_never_negotiate_a_content_coding_eggpool_cannot_decode() {
        // `Accept-Encoding` remains local, so EggPool never asks the provider
        // for a response coding it cannot decode.
        let mut incoming = HeaderMap::new();
        incoming.insert(
            http::header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip, deflate"),
        );
        incoming.insert("x-request-id", HeaderValue::from_static("req-1"));
        let mut headers = HeaderMap::new();
        add_forwarded_headers(&mut headers, &incoming).expect("forwarded headers");
        assert!(
            headers.get(http::header::ACCEPT_ENCODING).is_none(),
            "client content coding preference reached the provider"
        );
        assert_eq!(headers.get("x-request-id").expect("request id"), "req-1");
    }

    #[test]
    fn forwarded_headers_never_copy_content_encoding() {
        let mut incoming = HeaderMap::new();
        incoming.insert(
            http::header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
        let mut headers = HeaderMap::new();
        add_forwarded_headers(&mut headers, &incoming).expect("forwarded headers");
        assert!(
            headers.get(http::header::CONTENT_ENCODING).is_none(),
            "client content coding claim reached the provider"
        );
    }

    #[test]
    fn forwarded_headers_keep_coding_negotiation_out_of_connection_tokens() {
        // `Connection: accept-encoding` must not smuggle the header back in.
        let mut incoming = HeaderMap::new();
        incoming.insert(
            http::header::CONNECTION,
            HeaderValue::from_static("accept-encoding"),
        );
        incoming.insert(
            http::header::ACCEPT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
        let mut headers = HeaderMap::new();
        add_forwarded_headers(&mut headers, &incoming).expect("forwarded headers");
        assert!(headers.get(http::header::ACCEPT_ENCODING).is_none());
        assert!(headers.get(http::header::CONNECTION).is_none());
    }

    #[test]
    fn request_identity_headers_truncate_on_a_char_boundary() {
        let mut headers = HeaderMap::new();
        // 127 ASCII bytes plus a 3-byte character, then more ASCII: byte 128 is
        // inside that character.
        let mut request_id = "a".repeat(127);
        request_id.push('é');
        request_id.push_str("tail");
        add_request_identity_headers(&mut headers, Some(&request_id), Some("corr"))
            .expect("headers");
        let forwarded = headers
            .get("x-request-id")
            .expect("request id")
            .to_str()
            .expect("text");
        assert_eq!(forwarded, "a".repeat(127));
        assert_eq!(
            headers
                .get("x-correlation-id")
                .expect("correlation")
                .to_str()
                .expect("text"),
            "corr"
        );
    }

    #[test]
    fn request_identity_headers_pass_through_short_values() {
        let mut headers = HeaderMap::new();
        add_request_identity_headers(&mut headers, Some("short"), None).expect("headers");
        assert_eq!(
            headers
                .get("x-request-id")
                .expect("id")
                .to_str()
                .expect("text"),
            "short"
        );
        assert!(headers.get("x-correlation-id").is_none());
    }

    #[test]
    fn forwarded_headers_drop_browser_credentials_and_preserve_existing_exclusions() {
        let mut incoming = HeaderMap::new();
        incoming.append("cookie", HeaderValue::from_static("first=fixture"));
        incoming.append("cookie", HeaderValue::from_static("second=fixture"));
        incoming.append("cookie2", HeaderValue::from_static("first=fixture"));
        incoming.append("cookie2", HeaderValue::from_static("second=fixture"));
        for name in [
            "authorization",
            "proxy-authorization",
            "x-api-key",
            "host",
            "content-length",
            "accept-encoding",
            "content-encoding",
            "x-eggpool-route-session",
            "connection",
            "keep-alive",
            "proxy-connection",
            "proxy-authenticate",
            "te",
            "trailer",
            "transfer-encoding",
            "upgrade",
            "x-connection-token",
        ] {
            incoming.insert(name, HeaderValue::from_static("blocked"));
        }
        incoming.insert("connection", HeaderValue::from_static("x-connection-token"));
        incoming.insert("x-allowed", HeaderValue::from_static("forwarded"));

        let mut outgoing = HeaderMap::new();
        add_forwarded_headers(&mut outgoing, &incoming).expect("forwarded headers");

        for name in [
            "cookie",
            "cookie2",
            "authorization",
            "proxy-authorization",
            "x-api-key",
            "host",
            "content-length",
            "accept-encoding",
            "content-encoding",
            "x-eggpool-route-session",
            "connection",
            "keep-alive",
            "proxy-connection",
            "proxy-authenticate",
            "te",
            "trailer",
            "transfer-encoding",
            "upgrade",
            "x-connection-token",
        ] {
            assert!(outgoing.get(name).is_none(), "{name} reached the provider");
        }
        assert_eq!(
            outgoing.get("x-allowed").expect("allowed header"),
            "forwarded"
        );
    }

    #[test]
    fn forwarded_headers_replace_defaults_once_and_preserve_repeated_values() {
        let mut incoming = HeaderMap::new();
        incoming.append(
            http::header::ACCEPT,
            HeaderValue::from_static("application/json"),
        );
        incoming.append(
            http::header::ACCEPT,
            HeaderValue::from_static("text/event-stream"),
        );
        incoming.append("anthropic-beta", HeaderValue::from_static("first"));
        incoming.append("anthropic-beta", HeaderValue::from_static("second"));
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::ACCEPT,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );

        add_forwarded_headers(&mut headers, &incoming).expect("forwarded headers");

        let accept: Vec<&str> = headers
            .get_all(http::header::ACCEPT)
            .iter()
            .map(|value| value.to_str().expect("header text"))
            .collect();
        assert_eq!(accept, vec!["application/json", "text/event-stream"]);
        let beta: Vec<&str> = headers
            .get_all("anthropic-beta")
            .iter()
            .map(|value| value.to_str().expect("header text"))
            .collect();
        assert_eq!(beta, vec!["first", "second"]);
        assert_eq!(
            headers
                .get(http::header::CONTENT_TYPE)
                .expect("default content type"),
            "application/json"
        );
    }
}
