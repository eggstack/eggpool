use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn chat_completions(
    State(state): State<AppState>,
    Extension(lease): Extension<Arc<GenerationLease>>,
    Extension(_raw_body_reservation): Extension<
        Arc<crate::request::resource_budget::RawBodyReservation>,
    >,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    Extension(admission): Extension<crate::coordinator::AdmissionContext>,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle_inference(
        state,
        ClientSurface::ChatCompletions,
        headers,
        body,
        lease,
        principal,
        admission,
        peer,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn messages(
    State(state): State<AppState>,
    Extension(lease): Extension<Arc<GenerationLease>>,
    Extension(_raw_body_reservation): Extension<
        Arc<crate::request::resource_budget::RawBodyReservation>,
    >,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    Extension(admission): Extension<crate::coordinator::AdmissionContext>,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle_inference(
        state,
        ClientSurface::Messages,
        headers,
        body,
        lease,
        principal,
        admission,
        peer,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn responses(
    State(state): State<AppState>,
    Extension(lease): Extension<Arc<GenerationLease>>,
    Extension(_raw_body_reservation): Extension<
        Arc<crate::request::resource_budget::RawBodyReservation>,
    >,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    Extension(admission): Extension<crate::coordinator::AdmissionContext>,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle_inference(
        state,
        ClientSurface::Responses,
        headers,
        body,
        lease,
        principal,
        admission,
        peer,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn embeddings(
    State(state): State<AppState>,
    Extension(lease): Extension<Arc<GenerationLease>>,
    Extension(_raw_body_reservation): Extension<
        Arc<crate::request::resource_budget::RawBodyReservation>,
    >,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    Extension(admission): Extension<crate::coordinator::AdmissionContext>,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let proxy_request_id = crate::coordinator::new_proxy_request_id();
    let response_request_id = proxy_request_id.clone();
    if let Some(response) = content_encoding_refusal(
        &headers,
        ClientSurface::ChatCompletions,
        &response_request_id,
    ) {
        return response;
    }
    let country = request_country(peer.as_ref(), &headers, &state.server);
    let execution = crate::coordinator::PublicationInput::with_client_country(country, async {
        crate::coordinator::execute_embeddings_attributed_with_context(
            lease.generation().inference(),
            body,
            filtered_incoming_headers(&headers),
            proxy_request_id,
            Some(principal.request_attribution()),
            admission,
        )
        .await
    })
    .await;
    match execution {
        Ok(execution) => {
            finish_finite_execution(
                state,
                ClientSurface::ChatCompletions,
                execution,
                &response_request_id,
            )
            .await
        }
        Err(error) => endpoint_error_response(
            ClientSurface::ChatCompletions,
            &error,
            Some(&response_request_id),
        ),
    }
}

/// Historical remote-compaction endpoint (`POST /v1/responses/compact`).
///
/// A thin adapter only: bounded compact admission, one compact coordinator
/// operation, bounded compact result. No provider selection, summarization,
/// retry, or JSON shape reconstruction happens here. The endpoint is
/// finite-only and shares the stateless Responses contract; stateful
/// continuation remains rejected.
#[allow(clippy::too_many_arguments)]
pub(super) async fn responses_compact(
    State(state): State<AppState>,
    Extension(lease): Extension<Arc<GenerationLease>>,
    Extension(_raw_body_reservation): Extension<
        Arc<crate::request::resource_budget::RawBodyReservation>,
    >,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    Extension(admission): Extension<crate::coordinator::AdmissionContext>,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    handle_finite_compact(state, headers, body, lease, principal, admission, peer).await
}

fn request_country(
    peer: Option<&Extension<eggserve_server::interop::ConnectionInfoExt>>,
    headers: &HeaderMap,
    server: &ServerState,
) -> Option<&'static str> {
    if !server.deployment_profile.is_operator_public() {
        return None;
    }
    let connection = peer.map(|extension| &extension.0.0);
    super::auth::request_country(connection, headers, server)
}

pub(super) async fn handle_finite_compact(
    state: AppState,
    headers: HeaderMap,
    body: Bytes,
    lease: Arc<GenerationLease>,
    principal: crate::identity::AuthenticatedPrincipal,
    admission: crate::coordinator::AdmissionContext,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let surface = ClientSurface::Responses;
    let session = headers
        .get("x-eggpool-route-session")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let proxy_request_id = crate::coordinator::new_proxy_request_id();
    let response_request_id = proxy_request_id.clone();
    if let Some(response) = content_encoding_refusal(&headers, surface, &response_request_id) {
        return response;
    }
    let incoming = filtered_incoming_headers(&headers);
    let country = request_country(peer.as_ref(), &headers, &state.server);
    let execution = crate::coordinator::PublicationInput::with_client_country(country, async {
        crate::coordinator::execute_compact_finite_attributed_with_context(
            lease.generation().inference(),
            body,
            incoming,
            session,
            proxy_request_id.clone(),
            Some(principal.request_attribution()),
            admission,
        )
        .await
    })
    .await;
    match execution {
        Ok((execution, _virtual)) => {
            execution.mark_started();
            let status = execution.response.status;
            let mut outgoing = HeaderMap::new();
            for (name, value) in &execution.response.headers {
                outgoing.append(name.clone(), value.clone());
            }
            insert_proxy_request_id_header(&mut outgoing, &response_request_id);
            let body = execution.response.body.clone();
            // Best-effort: usage metrics must not fail the already-admitted
            // response; failures are coalesced and retried by the metrics task.
            if let Some(metrics) = state
                .process
                .as_ref()
                .map(ProcessRuntime::metrics_coalescer)
                && let Some(event) = execution.usage_metric_event()
                && metrics.record_usage_async(event).await.is_err()
            {
                // Coalescer drops only on queue-full/shutdown: rare enough to
                // warn, and usage loss would otherwise be fully silent.
                tracing::warn!("usage metrics coalescer dropped a finite usage event");
            }
            match execution
                .complete(crate::coordinator::DownstreamResult::Delivered)
                .await
            {
                Ok(_) => (status, outgoing, body).into_response(),
                Err(error) => {
                    // The accepted terminal completion did not converge on
                    // the live instance; the explicit failure surface stays
                    // and the durable request remains reconcilable.
                    finalization_failure_response(
                        surface,
                        &error,
                        &response_request_id,
                        "compact finalization did not converge on the live instance",
                    )
                }
            }
        }
        Err(error) => endpoint_error_response(surface, &error, Some(&response_request_id)),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn handle_inference(
    state: AppState,
    surface: ClientSurface,
    headers: HeaderMap,
    body: Bytes,
    lease: Arc<GenerationLease>,
    principal: crate::identity::AuthenticatedPrincipal,
    admission: crate::coordinator::AdmissionContext,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let session = headers
        .get("x-eggpool-route-session")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let proxy_request_id = crate::coordinator::new_proxy_request_id();
    let response_request_id = proxy_request_id.clone();
    if let Some(response) = content_encoding_refusal(&headers, surface, &response_request_id) {
        return response;
    }
    let incoming = filtered_incoming_headers(&headers);
    let country = request_country(peer.as_ref(), &headers, &state.server);
    let execution = crate::coordinator::PublicationInput::with_client_country(country, async {
        crate::coordinator::execute_endpoint_attributed_with_context(
            lease.generation().inference(),
            surface,
            body,
            incoming,
            session,
            proxy_request_id,
            Some(principal.request_attribution()),
            admission,
        )
        .await
    })
    .await;
    match execution {
        Ok(crate::coordinator::EndpointExecution::Finite(execution, _)) => {
            finish_finite_execution(state, surface, *execution, &response_request_id).await
        }
        Ok(crate::coordinator::EndpointExecution::Stream(execution, _)) => {
            finish_stream_execution(state, *execution, lease, &response_request_id).await
        }
        Err(error) => endpoint_error_response(surface, &error, Some(&response_request_id)),
    }
}

async fn finish_finite_execution(
    state: AppState,
    surface: ClientSurface,
    execution: crate::coordinator::FiniteExecution,
    proxy_request_id: &str,
) -> Response {
    execution.mark_started();
    let status = execution.response.status;
    let mut outgoing = HeaderMap::new();
    for (name, value) in &execution.response.headers {
        outgoing.append(name.clone(), value.clone());
    }
    insert_proxy_request_id_header(&mut outgoing, proxy_request_id);
    let body = execution.response.body.clone();
    // Best-effort: usage metrics must not fail the already-admitted response.
    if let Some(metrics) = state
        .process
        .as_ref()
        .map(ProcessRuntime::metrics_coalescer)
        && let Some(event) = execution.usage_metric_event()
        && metrics.record_usage_async(event).await.is_err()
    {
        tracing::warn!("usage metrics coalescer dropped a finite usage event");
    }
    match execution
        .complete(crate::coordinator::DownstreamResult::Delivered)
        .await
    {
        Ok(_) => (status, outgoing, body).into_response(),
        Err(error) => {
            // The accepted terminal completion did not converge on the live
            // instance; the explicit failure surface stays and the durable
            // request remains reconcilable.
            finalization_failure_response(
                surface,
                &error,
                proxy_request_id,
                "finite finalization did not converge on the live instance",
            )
        }
    }
}

async fn finish_stream_execution(
    state: AppState,
    execution: crate::coordinator::StreamingExecution,
    lease: Arc<GenerationLease>,
    proxy_request_id: &str,
) -> Response {
    if let Some(error_body) = execution.error_body.clone() {
        let status = execution.headers.status;
        let mut outgoing = HeaderMap::new();
        for (name, value) in &execution.headers.headers {
            outgoing.append(name.clone(), value.clone());
        }
        insert_proxy_request_id_header(&mut outgoing, proxy_request_id);
        execution.mark_started();
        // Best-effort: usage metrics must not fail the pre-built error response.
        if let Some(metrics) = state
            .process
            .as_ref()
            .map(ProcessRuntime::metrics_coalescer)
            && let Some(event) = execution.usage_metric_event()
            && metrics.record_usage_async(event).await.is_err()
        {
            tracing::warn!("usage metrics coalescer dropped a stream error usage event");
        }
        // Best-effort: terminal convergence for the already-returned error
        // envelope; the client response is fixed above.
        if let Err(error) = execution
            .complete(crate::coordinator::DownstreamResult::Delivered)
            .await
        {
            // The error envelope is already fixed; the durable request is
            // not lost, only deferred to reconciliation.
            tracing::error!(
                class = error.class(),
                "stream error-envelope finalization did not converge on the live \
                 instance; the durable request remains for reconciliation"
            );
        }
        return (status, outgoing, error_body).into_response();
    }
    let status = execution.headers.status;
    let mut outgoing = HeaderMap::new();
    for (name, value) in &execution.headers.headers {
        outgoing.append(name.clone(), value.clone());
    }
    insert_proxy_request_id_header(&mut outgoing, proxy_request_id);
    let (sender, receiver) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(32);
    let metrics = state
        .process
        .as_ref()
        .map(ProcessRuntime::metrics_coalescer);
    state.body_tasks.spawn(async move {
        let _lease = lease;
        let mut execution = execution;
        execution.mark_started();
        let terminal = loop {
            tokio::select! {
                _ = sender.closed() => {
                    // Client disconnected while awaiting upstream: stop
                    // pulling and finalize as cancelled.
                    break crate::coordinator::DownstreamResult::Cancelled;
                }
                chunk = execution.next_chunk() => match chunk {
                Some(Ok(chunk)) => {
                    if sender.send(Ok(chunk)).await.is_err() {
                        if let Some(metrics) = &metrics
                            && let Some(event) = execution.usage_metric_event()
                            && metrics.record_usage_async(event).await.is_err()
                        {
                            tracing::warn!(
                                "usage metrics coalescer dropped a cancelled-stream usage event"
                            );
                        }
                        break crate::coordinator::DownstreamResult::Cancelled;
                    }
                }
                None => {
                    // Best-effort: terminal usage after the stream ends; the
                    // downstream body is already fixed, and finalization runs
                    // once the body is closed below.
                    if let Some(metrics) = &metrics
                        && let Some(event) = execution.usage_metric_event()
                        && metrics.record_usage_async(event).await.is_err()
                    {
                        tracing::warn!(
                            "usage metrics coalescer dropped a delivered-stream usage event"
                        );
                    }
                    break crate::coordinator::DownstreamResult::Delivered;
                }
                Some(Err(_)) => {
                    // Midstream decode/transport failure after partial bytes is
                    // not a clean delivery: record it as cancelled so
                    // finalization/usage accounting does not count it as
                    // success.
                    if let Some(metrics) = &metrics
                        && let Some(event) = execution.usage_metric_event()
                        && metrics.record_usage_async(event).await.is_err()
                    {
                        tracing::warn!(
                            "usage metrics coalescer dropped a failed-stream usage event"
                        );
                    }
                    break crate::coordinator::DownstreamResult::Cancelled;
                }
                }
            }
        };
        // End the downstream body before waiting for a finalization slot, so
        // capacity backpressure never holds the client's stream open. The
        // generation lease stays held until finalization returns.
        drop(sender);
        if let Err(error) = execution.complete(terminal).await {
            // A completion the supervisor accepted is never described as
            // lost: the durable request stays reconcilable, and the failure
            // is classified without identifiers or raw detail.
            tracing::error!(
                class = error.class(),
                "stream finalization did not converge on the live instance; the \
                 durable request remains for reconciliation"
            );
        }
    });
    let stream = tokio_stream::wrappers::ReceiverStream::new(receiver);
    (status, outgoing, axum::body::Body::from_stream(stream)).into_response()
}

const PROXY_REQUEST_ID_HEADER: &str = "x-eggpool-request-id";
/// The compatibility alias the coordinator has always written on a response.
///
/// It carries the same identifier as `PROXY_REQUEST_ID_HEADER`, so a client
/// that reads either name reads the identifier the call was recorded under.
const PROXY_REQUEST_ID_ALIAS_HEADER: &str = "x-proxy-request-id";
const MAX_PROXY_REQUEST_ID_CHARS: usize = 128;

/// Write the response's request identifier under both names it is read by.
///
/// The server layer assembles the client's response, so this is the one place
/// that decides which names carry the identifier. Both names are written from
/// the one bounded value, and `insert` replaces any earlier copy of a name,
/// so the coordinator's own copy of the alias cannot drift from this one.
fn insert_proxy_request_id_header(headers: &mut HeaderMap, proxy_request_id: &str) {
    let bounded = proxy_request_id
        .chars()
        .take(MAX_PROXY_REQUEST_ID_CHARS)
        .collect::<String>();
    if let Ok(value) = HeaderValue::from_bytes(bounded.as_bytes()) {
        headers.insert(PROXY_REQUEST_ID_HEADER, value.clone());
        headers.insert(PROXY_REQUEST_ID_ALIAS_HEADER, value);
    }
}

/// Build an endpoint error response from one owner: status, protocol-shaped
/// body, content type, request-id headers, and the optional retry hint.
pub(super) fn endpoint_error_response(
    surface: ClientSurface,
    error: &crate::coordinator::EndpointError,
    proxy_request_id: Option<&str>,
) -> Response {
    let detail = crate::coordinator::endpoint_error_body_for(surface, error);
    endpoint_error_response_with_detail(surface, error, detail, proxy_request_id)
}

/// Build an endpoint error response when the caller owns a fixed detail body.
pub(super) fn endpoint_error_response_with_detail(
    surface: ClientSurface,
    error: &crate::coordinator::EndpointError,
    detail: Vec<u8>,
    proxy_request_id: Option<&str>,
) -> Response {
    endpoint_response_inner(
        error.status(),
        surface,
        detail,
        proxy_request_id,
        error.retry_after_seconds(),
    )
}

/// Map a pre-response finalization failure. A PostgreSQL pool-saturation
/// failure keeps its typed overload mapping; every other failure keeps the
/// existing fixed 503 body and gains no retry hint.
pub(super) fn finalization_failure_response(
    surface: ClientSurface,
    error: &crate::coordinator::FinalizationError,
    proxy_request_id: &str,
    log_message: &'static str,
) -> Response {
    tracing::error!(class = error.class(), "{log_message}");
    if matches!(error, crate::coordinator::FinalizationError::BackendBusy) {
        return endpoint_error_response(
            surface,
            &crate::coordinator::EndpointError::BackendBusy,
            Some(proxy_request_id),
        );
    }
    let detail = endpoint_error_body(surface, "Finalization failed");
    error_body_response_with_proxy_request_id(
        StatusCode::SERVICE_UNAVAILABLE,
        surface,
        detail,
        proxy_request_id,
    )
}

pub(super) fn error_body_response(
    status: StatusCode,
    surface: ClientSurface,
    detail: Vec<u8>,
) -> Response {
    endpoint_response_inner(status, surface, detail, None, None)
}

pub(super) fn error_body_response_with_proxy_request_id(
    status: StatusCode,
    surface: ClientSurface,
    detail: Vec<u8>,
    proxy_request_id: &str,
) -> Response {
    endpoint_response_inner(status, surface, detail, Some(proxy_request_id), None)
}

fn endpoint_response_inner(
    status: StatusCode,
    _surface: ClientSurface,
    detail: Vec<u8>,
    proxy_request_id: Option<&str>,
    retry_after_seconds: Option<u64>,
) -> Response {
    // `detail` is already shaped by `endpoint_error_body` for `_surface`
    // (Messages uses `{"type":"error",...}`, others use OpenAI shape).
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    if let Some(proxy_request_id) = proxy_request_id {
        insert_proxy_request_id_header(&mut headers, proxy_request_id);
    }
    if let Some(seconds) = retry_after_seconds
        && let Ok(value) = HeaderValue::from_str(&seconds.to_string())
    {
        headers.insert(header::RETRY_AFTER, value);
    }
    (status, headers, Bytes::from(detail)).into_response()
}

pub(super) fn surface_for_path(path: &str) -> ClientSurface {
    match path {
        "/v1/messages" => ClientSurface::Messages,
        "/v1/responses" | "/v1/responses/compact" => ClientSurface::Responses,
        _ => ClientSurface::ChatCompletions,
    }
}

fn content_encoding_refusal(
    headers: &HeaderMap,
    surface: ClientSurface,
    request_id: &str,
) -> Option<Response> {
    let admission_error = crate::request::admission::validate_content_encoding(headers).err()?;
    let error = crate::coordinator::EndpointError::from(admission_error);
    Some(endpoint_error_response(surface, &error, Some(request_id)))
}
/// Incoming headers forwarded toward provider selection, minus credentials,
/// coding declarations, and hop-by-hop framing. The session header is hashed, never forwarded.
pub(crate) fn filtered_incoming_headers(headers: &HeaderMap) -> HeaderMap {
    const BLOCKED: [&str; 15] = [
        "authorization",
        "proxy-authorization",
        "x-api-key",
        "cookie",
        "cookie2",
        "host",
        "content-length",
        "content-encoding",
        "x-eggpool-route-session",
        "x-eggpool-request-id",
        "x-proxy-request-id",
        "connection",
        "transfer-encoding",
        "upgrade",
        "keep-alive",
    ];
    let mut outgoing = HeaderMap::new();
    for (name, value) in headers {
        if BLOCKED.contains(&name.as_str()) {
            continue;
        }
        outgoing.append(name.clone(), value.clone());
    }
    outgoing
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_PROXY_REQUEST_ID_CHARS, PROXY_REQUEST_ID_ALIAS_HEADER, PROXY_REQUEST_ID_HEADER,
        filtered_incoming_headers, insert_proxy_request_id_header,
    };

    #[test]
    fn prefilter_drops_browser_credentials_and_preserves_existing_exclusions() {
        let mut incoming = http::HeaderMap::new();
        incoming.append("cookie", http::HeaderValue::from_static("first=fixture"));
        incoming.append("cookie", http::HeaderValue::from_static("second=fixture"));
        incoming.append("cookie2", http::HeaderValue::from_static("first=fixture"));
        incoming.append("cookie2", http::HeaderValue::from_static("second=fixture"));
        for name in [
            "authorization",
            "proxy-authorization",
            "x-api-key",
            "host",
            "content-length",
            "x-eggpool-route-session",
            "connection",
            "transfer-encoding",
            "upgrade",
            "keep-alive",
        ] {
            incoming.insert(name, http::HeaderValue::from_static("blocked"));
        }
        incoming.insert("x-allowed", http::HeaderValue::from_static("forwarded"));

        let outgoing = filtered_incoming_headers(&incoming);

        for name in [
            "cookie",
            "cookie2",
            "authorization",
            "proxy-authorization",
            "x-api-key",
            "host",
            "content-length",
            "x-eggpool-route-session",
            "x-proxy-request-id",
            "connection",
            "transfer-encoding",
            "upgrade",
            "keep-alive",
        ] {
            assert!(outgoing.get_all(name).iter().next().is_none());
        }
        assert_eq!(
            outgoing.get("x-allowed").expect("allowed header"),
            "forwarded"
        );
    }

    #[test]
    fn prefilter_preserves_repeated_forwarded_header_values() {
        let mut incoming = http::HeaderMap::new();
        incoming.append("anthropic-beta", http::HeaderValue::from_static("first"));
        incoming.append("anthropic-beta", http::HeaderValue::from_static("second"));

        let outgoing = filtered_incoming_headers(&incoming);

        let values: Vec<&str> = outgoing
            .get_all("anthropic-beta")
            .iter()
            .map(|value| value.to_str().expect("header text"))
            .collect();
        assert_eq!(values, vec!["first", "second"]);
    }

    #[test]
    fn prefilter_drops_content_encoding_claim() {
        let mut incoming = http::HeaderMap::new();
        incoming.insert(
            "content-encoding",
            http::HeaderValue::from_static("identity"),
        );

        let outgoing = filtered_incoming_headers(&incoming);

        assert!(
            outgoing.get("content-encoding").is_none(),
            "content encoding is request-local"
        );
    }

    #[test]
    fn response_request_id_header_name_is_eggpool_specific() {
        assert_eq!(PROXY_REQUEST_ID_HEADER, "x-eggpool-request-id");
    }

    #[test]
    fn client_eggpool_request_id_is_blocked_but_x_request_id_is_forwarded() {
        let mut incoming = http::HeaderMap::new();
        incoming.insert(
            "x-eggpool-request-id",
            http::HeaderValue::from_static("client-supplied-id"),
        );
        incoming.insert(
            "x-request-id",
            http::HeaderValue::from_static("client-request-id"),
        );

        let outgoing = filtered_incoming_headers(&incoming);

        assert!(outgoing.get("x-eggpool-request-id").is_none());
        assert_eq!(outgoing.get("x-request-id").unwrap(), "client-request-id");
    }

    #[test]
    fn response_request_id_header_is_bounded_to_128_characters() {
        let mut headers = http::HeaderMap::new();
        headers.insert(
            "x-upstream-meta",
            http::HeaderValue::from_static("preserved"),
        );
        let request_id = "a".repeat(MAX_PROXY_REQUEST_ID_CHARS + 1);

        insert_proxy_request_id_header(&mut headers, &request_id);

        let value = headers
            .get(PROXY_REQUEST_ID_HEADER)
            .expect("request ID header");
        assert_eq!(value.as_bytes().len(), MAX_PROXY_REQUEST_ID_CHARS);
        assert_eq!(headers.get("x-upstream-meta").unwrap(), "preserved");
    }

    #[test]
    fn post_admission_error_response_contains_request_id() {
        let response = super::error_body_response_with_proxy_request_id(
            http::StatusCode::BAD_REQUEST,
            super::ClientSurface::ChatCompletions,
            Vec::new(),
            "recorded-request-id",
        );
        assert_eq!(
            response.headers().get(PROXY_REQUEST_ID_HEADER).unwrap(),
            "recorded-request-id"
        );
    }

    /// The names the response identifier is read by.
    #[test]
    fn the_response_request_id_names_are_the_member_facing_one_and_its_alias() {
        assert_eq!(PROXY_REQUEST_ID_HEADER, "x-eggpool-request-id");
        assert_eq!(PROXY_REQUEST_ID_ALIAS_HEADER, "x-proxy-request-id");
    }

    /// A finite success carries the coordinator's alias and the server's own
    /// name, and the server's write replaces the coordinator's copy with the
    /// same value.
    #[test]
    fn a_finite_success_carries_one_value_under_each_request_id_name() {
        let mut headers = http::HeaderMap::new();
        headers.append(
            http::header::HeaderName::from_static("x-proxy-request-id"),
            http::HeaderValue::from_static("recorded-request-id"),
        );
        insert_proxy_request_id_header(&mut headers, "recorded-request-id");

        assert_eq!(
            headers.get_all(PROXY_REQUEST_ID_HEADER).iter().count(),
            1,
            "the member-facing name carries one value"
        );
        assert_eq!(
            headers
                .get_all(PROXY_REQUEST_ID_ALIAS_HEADER)
                .iter()
                .count(),
            1,
            "the alias carries one value"
        );
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            headers.get(PROXY_REQUEST_ID_ALIAS_HEADER).unwrap(),
            "the two names carry the same identifier"
        );
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            "recorded-request-id"
        );
    }

    /// A streamed response carries the same pair, through the same merge.
    #[test]
    fn a_streamed_response_carries_one_value_under_each_request_id_name() {
        let mut headers = http::HeaderMap::new();
        headers.append(
            http::header::HeaderName::from_static("x-proxy-request-id"),
            http::HeaderValue::from_static("streamed-request-id"),
        );
        insert_proxy_request_id_header(&mut headers, "streamed-request-id");

        assert_eq!(headers.get_all(PROXY_REQUEST_ID_HEADER).iter().count(), 1);
        assert_eq!(
            headers
                .get_all(PROXY_REQUEST_ID_ALIAS_HEADER)
                .iter()
                .count(),
            1
        );
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            headers.get(PROXY_REQUEST_ID_ALIAS_HEADER).unwrap()
        );
    }

    /// A refusal after admission carries the same pair a success carries.
    #[test]
    fn a_refusal_after_admission_carries_both_request_id_names() {
        let response = super::error_body_response_with_proxy_request_id(
            http::StatusCode::BAD_REQUEST,
            super::ClientSurface::ChatCompletions,
            Vec::new(),
            "recorded-request-id",
        );
        let member = response
            .headers()
            .get(PROXY_REQUEST_ID_HEADER)
            .expect("the member-facing name");
        let alias = response
            .headers()
            .get(PROXY_REQUEST_ID_ALIAS_HEADER)
            .expect("the alias");
        assert_eq!(member, alias, "the two names carry the same identifier");
        assert_eq!(member, "recorded-request-id");
    }

    /// A refusal produced before the handler has no identifier to carry.
    #[test]
    fn a_refusal_before_the_handler_carries_neither_request_id_name() {
        let response = super::error_body_response(
            http::StatusCode::UNAUTHORIZED,
            super::ClientSurface::ChatCompletions,
            Vec::new(),
        );
        assert!(response.headers().get(PROXY_REQUEST_ID_HEADER).is_none());
        assert!(
            response
                .headers()
                .get(PROXY_REQUEST_ID_ALIAS_HEADER)
                .is_none()
        );
    }

    /// The bound applies to every name that carries the identifier.
    #[test]
    fn the_response_request_id_is_bounded_in_both_names() {
        let mut headers = http::HeaderMap::new();
        let request_id = "a".repeat(MAX_PROXY_REQUEST_ID_CHARS + 1);

        insert_proxy_request_id_header(&mut headers, &request_id);

        for name in [PROXY_REQUEST_ID_HEADER, PROXY_REQUEST_ID_ALIAS_HEADER] {
            let value = headers.get(name).expect("the request ID header");
            assert_eq!(value.as_bytes().len(), MAX_PROXY_REQUEST_ID_CHARS);
        }
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            headers.get(PROXY_REQUEST_ID_ALIAS_HEADER).unwrap()
        );
    }

    /// A client-supplied copy of either name never reaches a provider.
    #[test]
    fn a_client_supplied_request_id_of_either_name_never_reaches_a_provider() {
        let mut incoming = http::HeaderMap::new();
        incoming.insert(
            "x-eggpool-request-id",
            http::HeaderValue::from_static("client-supplied-id"),
        );
        incoming.insert(
            "x-proxy-request-id",
            http::HeaderValue::from_static("client-supplied-id"),
        );
        incoming.insert(
            "x-request-id",
            http::HeaderValue::from_static("client-request-id"),
        );

        let outgoing = filtered_incoming_headers(&incoming);

        assert!(outgoing.get("x-eggpool-request-id").is_none());
        assert!(outgoing.get("x-proxy-request-id").is_none());
        assert_eq!(outgoing.get("x-request-id").unwrap(), "client-request-id");
    }
}

#[cfg(test)]
mod overload_response_tests {
    use super::{
        PROXY_REQUEST_ID_ALIAS_HEADER, PROXY_REQUEST_ID_HEADER, endpoint_error_response,
        finalization_failure_response,
    };
    use crate::coordinator::{
        DurableFinalizer, EndpointError, FinalizationCommand, FinalizationData, FinalizationError,
        FinalizationIdentity, FinalizationSupervisor, TestForcedFailure,
    };
    use crate::db::{Database, DatabaseConfig};
    use crate::identity::{AttributedRequestKind, PrincipalKind};
    use crate::wire::ir::ClientSurface;
    use axum::http::{HeaderMap, StatusCode, header::RETRY_AFTER};
    use serde_json::Value;
    use std::time::Duration;

    async fn inspect(response: axum::response::Response) -> (StatusCode, HeaderMap, String, Value) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("response body reads");
        let text = String::from_utf8(bytes.to_vec()).expect("response body is UTF-8");
        let value: Value = serde_json::from_slice(&bytes).expect("response body is JSON");
        (status, headers, text, value)
    }

    fn command(proxy_request_id: &str) -> FinalizationCommand {
        FinalizationCommand::Request {
            identity: FinalizationIdentity {
                proxy_request_id: proxy_request_id.to_owned(),
                db_request_id: 26,
                attempt_id: 26,
                reservation_id: 26,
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

    #[tokio::test]
    async fn busy_endpoint_error_is_503_with_retry_after_and_stable_code() {
        for surface in [ClientSurface::ChatCompletions, ClientSurface::Messages] {
            let response =
                endpoint_error_response(surface, &EndpointError::BackendBusy, Some("req-busy"));
            let (status, headers, text, value) = inspect(response).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                headers
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok()),
                Some("5")
            );
            assert_eq!(headers.get(PROXY_REQUEST_ID_HEADER).unwrap(), "req-busy");
            assert_eq!(
                headers.get(PROXY_REQUEST_ID_ALIAS_HEADER).unwrap(),
                "req-busy"
            );
            assert_eq!(value["error"]["code"], "service_busy");
            assert_eq!(value["error"]["message"], "Service temporarily busy");
            for forbidden in [
                "PostgreSQL",
                "connection pool",
                "saturated",
                "busy_timeout",
                "publication",
                "finalization",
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

    #[tokio::test]
    async fn generic_endpoint_error_has_no_retry_after_and_keeps_request_id() {
        let response = endpoint_error_response(
            ClientSurface::ChatCompletions,
            &EndpointError::Internal,
            Some("req-internal"),
        );
        let (status, headers, text, value) = inspect(response).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(headers.get(RETRY_AFTER).is_none());
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            "req-internal"
        );
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_ALIAS_HEADER).unwrap(),
            "req-internal"
        );
        assert!(value["error"].get("code").is_none());
        assert!(!text.contains("service_busy"));
    }

    #[tokio::test]
    async fn pre_response_finalization_busy_returns_overload_with_retry_after() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("test database opens");
        let supervisor = FinalizationSupervisor::with_capacity(
            DurableFinalizer::new(database.clone())
                .with_forced_failure(TestForcedFailure::BackendBusy),
            1,
        )
        .with_retry_delay(Duration::ZERO);
        let handle = supervisor
            .register(command("req-finalization-busy"))
            .await
            .expect("busy finalization registers");
        let error = handle.wait().await.expect_err("busy finalization fails");
        let response = finalization_failure_response(
            ClientSurface::ChatCompletions,
            &error,
            "req-finalization-busy",
            "finite finalization did not converge on the live instance",
        );
        let (status, headers, text, value) = inspect(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            headers
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("5")
        );
        assert_eq!(value["error"]["code"], "service_busy");
        assert_eq!(value["error"]["message"], "Service temporarily busy");
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            "req-finalization-busy"
        );
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_ALIAS_HEADER).unwrap(),
            "req-finalization-busy"
        );
        assert!(!text.contains("PostgreSQL"));
        assert!(!text.contains("saturated"));
        database.close().await.expect("test database closes");
    }

    #[tokio::test]
    async fn pre_response_finalization_non_busy_keeps_fixed_503_and_no_retry_after() {
        let error = FinalizationError::RetryExhausted("sanitized failure".to_owned());
        let response = finalization_failure_response(
            ClientSurface::ChatCompletions,
            &error,
            "req-finalization-failed",
            "finite finalization did not converge on the live instance",
        );
        let (status, headers, _text, value) = inspect(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(headers.get(RETRY_AFTER).is_none());
        assert_eq!(value["error"]["message"], "Finalization failed");
        assert!(value["error"].get("code").is_none());
        assert_eq!(
            headers.get(PROXY_REQUEST_ID_HEADER).unwrap(),
            "req-finalization-failed"
        );
    }
}
