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
        Err(error) => {
            let status = error.status();
            let detail =
                crate::coordinator::endpoint_error_body_for(ClientSurface::ChatCompletions, &error);
            error_body_response_with_proxy_request_id(
                status,
                ClientSurface::ChatCompletions,
                detail,
                &response_request_id,
            )
        }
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
                outgoing.insert(name.clone(), value.clone());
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
                Err(_) => {
                    let detail = endpoint_error_body(surface, "Finalization failed");
                    error_body_response_with_proxy_request_id(
                        StatusCode::SERVICE_UNAVAILABLE,
                        surface,
                        detail,
                        &response_request_id,
                    )
                }
            }
        }
        Err(error) => {
            let status = error.status();
            let detail = crate::coordinator::endpoint_error_body_for(surface, &error);
            error_body_response_with_proxy_request_id(status, surface, detail, &response_request_id)
        }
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
        Err(error) => {
            let status = error.status();
            let detail = crate::coordinator::endpoint_error_body_for(surface, &error);
            error_body_response_with_proxy_request_id(status, surface, detail, &response_request_id)
        }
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
        Err(_) => {
            let detail = endpoint_error_body(surface, "Finalization failed");
            error_body_response_with_proxy_request_id(
                StatusCode::SERVICE_UNAVAILABLE,
                surface,
                detail,
                proxy_request_id,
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
        if execution
            .complete(crate::coordinator::DownstreamResult::Delivered)
            .await
            .is_err()
        {
            tracing::warn!("stream error envelope finalization was lost");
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
        loop {
            tokio::select! {
                _ = sender.closed() => {
                    // Client disconnected while awaiting upstream: stop
                    // pulling and finalize as cancelled.
                    if execution
                        .complete(crate::coordinator::DownstreamResult::Cancelled)
                        .await
                        .is_err()
                    {
                        tracing::warn!("cancelled-stream finalization was lost");
                    }
                    break;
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
                        if execution
                            .complete(crate::coordinator::DownstreamResult::Cancelled)
                            .await
                            .is_err()
                        {
                            tracing::warn!("cancelled-stream finalization was lost");
                        }
                        break;
                    }
                }
                None => {
                    // Best-effort: terminal usage/finalization after the stream
                    // ends; the downstream body is already fixed.
                    if let Some(metrics) = &metrics
                        && let Some(event) = execution.usage_metric_event()
                        && metrics.record_usage_async(event).await.is_err()
                    {
                        tracing::warn!(
                            "usage metrics coalescer dropped a delivered-stream usage event"
                        );
                    }
                    if execution
                        .complete(crate::coordinator::DownstreamResult::Delivered)
                        .await
                        .is_err()
                    {
                        tracing::warn!("delivered-stream finalization was lost");
                    }
                    break;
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
                    if execution
                        .complete(crate::coordinator::DownstreamResult::Cancelled)
                        .await
                        .is_err()
                    {
                        tracing::warn!("failed-stream finalization was lost");
                    }
                    break;
                }
                }
            }
        }
    });
    let stream = tokio_stream::wrappers::ReceiverStream::new(receiver);
    (status, outgoing, axum::body::Body::from_stream(stream)).into_response()
}

const PROXY_REQUEST_ID_HEADER: &str = "x-eggpool-request-id";
const MAX_PROXY_REQUEST_ID_CHARS: usize = 128;

fn insert_proxy_request_id_header(headers: &mut HeaderMap, proxy_request_id: &str) {
    let bounded = proxy_request_id
        .chars()
        .take(MAX_PROXY_REQUEST_ID_CHARS)
        .collect::<String>();
    if let Ok(value) = HeaderValue::from_bytes(bounded.as_bytes()) {
        headers.insert(PROXY_REQUEST_ID_HEADER, value);
    }
}

pub(super) fn error_body_response(
    status: StatusCode,
    surface: ClientSurface,
    detail: Vec<u8>,
) -> Response {
    error_body_response_inner(status, surface, detail, None)
}

pub(super) fn error_body_response_with_proxy_request_id(
    status: StatusCode,
    surface: ClientSurface,
    detail: Vec<u8>,
    proxy_request_id: &str,
) -> Response {
    error_body_response_inner(status, surface, detail, Some(proxy_request_id))
}

fn error_body_response_inner(
    status: StatusCode,
    _surface: ClientSurface,
    detail: Vec<u8>,
    proxy_request_id: Option<&str>,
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
    (status, headers, Bytes::from(detail)).into_response()
}

pub(super) fn surface_for_path(path: &str) -> ClientSurface {
    match path {
        "/v1/messages" => ClientSurface::Messages,
        "/v1/responses" | "/v1/responses/compact" => ClientSurface::Responses,
        _ => ClientSurface::ChatCompletions,
    }
}

/// Incoming headers forwarded toward provider selection, minus credentials
/// and hop-by-hop framing. The session header is hashed, never forwarded.
pub(crate) fn filtered_incoming_headers(headers: &HeaderMap) -> HeaderMap {
    const BLOCKED: [&str; 13] = [
        "authorization",
        "proxy-authorization",
        "x-api-key",
        "cookie",
        "cookie2",
        "host",
        "content-length",
        "x-eggpool-route-session",
        "x-eggpool-request-id",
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
        outgoing.insert(name.clone(), value.clone());
    }
    outgoing
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_PROXY_REQUEST_ID_CHARS, PROXY_REQUEST_ID_HEADER, filtered_incoming_headers,
        insert_proxy_request_id_header,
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
}
