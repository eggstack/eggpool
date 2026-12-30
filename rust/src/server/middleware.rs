use super::inference::{
    endpoint_error_response_with_detail, error_body_response, surface_for_path,
};
use super::*;
use crate::coordinator::{endpoint_error_body, endpoint_error_body_for};

struct InferenceAdmissionSeed {
    lease: std::sync::Arc<crate::runtime_lifecycle::GenerationLease>,
    generation_id: u64,
    facts: Option<crate::request::admission_facts::AdmissionFacts>,
}

impl InferenceAdmissionSeed {
    fn for_request(
        lease: std::sync::Arc<crate::runtime_lifecycle::GenerationLease>,
        facts: Option<crate::request::admission_facts::AdmissionFacts>,
    ) -> Self {
        let generation_id = lease.generation_id();
        Self {
            lease,
            generation_id,
            facts,
        }
    }

    fn matches_active_generation(&self, active_generation_id: u64) -> bool {
        generation_seed_matches(
            self.generation_id,
            self.lease.generation_id(),
            active_generation_id,
        )
    }
}

fn generation_seed_matches(
    seed_generation_id: u64,
    lease_generation_id: u64,
    active_generation_id: u64,
) -> bool {
    seed_generation_id == lease_generation_id && seed_generation_id == active_generation_id
}

fn attach_inference_admission_seed(
    request: &mut axum::http::Request<Body>,
    lease: Option<std::sync::Arc<crate::runtime_lifecycle::GenerationLease>>,
    facts: Option<crate::request::admission_facts::AdmissionFacts>,
) {
    if let Some(lease) = lease {
        request
            .extensions_mut()
            .insert(std::sync::Arc::new(InferenceAdmissionSeed::for_request(
                lease, facts,
            )));
    }
}

pub(super) async fn authenticate(
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    if is_unconditionally_public(&path) {
        return next.run(request).await;
    }
    // The public site is unauthenticated under an operator-public profile.
    // The check is state-aware and happens before the access-state read, so
    // a public page never performs a SQLite lookup. The profile-blind
    // unconditional-public list cannot express "this path exists only under
    // a public profile", so the gate cannot live there.
    if state.server.deployment_profile.is_operator_public() && is_public_site_path(&path) {
        return next.run(request).await;
    }
    // The operator's billing service is a machine caller: not a browser
    // session, not an agent credential, and not the shared inference key. The
    // route compares the configured operator credential in constant time, and
    // that comparison is the authorization, so the middleware steps aside. The
    // exemption is state-aware for the same reason the public site is: the
    // profile-blind unconditional-public list cannot express "this path exists
    // only when a credential is configured", and listing it there would expose
    // it on every instance.
    if state.server.grants_mounted() && path == super::payments::GRANT_PATH {
        return next.run(request).await;
    }
    let supplied_key = provided_api_key(request.headers());
    let token_candidate = supplied_key
        .filter(|_| personal_credential_allowed(&path))
        .filter(|_| {
            !state
                .server
                .api_key
                .as_deref()
                .is_some_and(|server_key| verify_api_key(request.headers(), server_key))
        });
    let connection = request
        .extensions()
        .get::<eggserve_server::interop::ConnectionInfoExt>()
        .map(|extension| &extension.0);
    let token_peer = super::auth::throttle_peer_ip(connection, request.headers(), &state.server);
    if personal_credential_allowed(&path)
        && path != "/api/user-budget"
        && state.server.api_key.is_some()
        && supplied_key.is_none()
    {
        // With the configured shared key present, an absent key cannot be
        // valid in either legacy-key or managed mode. Reject before the
        // access-state SQLite lookup.
        state.record_security_event(
            crate::security_events::SecurityEventCode::AgentTokenRejected,
            crate::security_events::SecurityEventOutcome::Refused,
            crate::security_events::SecurityPrincipalKind::AgentToken,
            None,
        );
        return unauthorized("Invalid or missing API key");
    }
    let personal_token_allowed = if token_candidate.is_some() {
        match state.coordination.as_ref() {
            Some(coordination) => match coordination.personal_token_allowed(token_peer).await {
                Ok(allowed) => allowed,
                Err(_) => return auth_unavailable(),
            },
            None => crate::web_session::personal_token_attempt_allowed(token_peer),
        }
    } else {
        true
    };
    if token_candidate.is_some() && !personal_token_allowed {
        state.record_security_event(
            crate::security_events::SecurityEventCode::AgentTokenThrottled,
            crate::security_events::SecurityEventOutcome::Throttled,
            crate::security_events::SecurityPrincipalKind::AgentToken,
            None,
        );
        return unauthorized("Invalid or missing personal API credential");
    }
    // Inference authentication tries to pin the generation before reading
    // admission facts. If the lease is unavailable, fall back to the original
    // credential-only read so an authentication refusal still precedes the
    // later generation-unavailable response.
    let mut inference_lease = if is_inference_path(&path) {
        state.runtime.acquire().await.ok().map(std::sync::Arc::new)
    } else {
        None
    };
    let mut prepublication_facts = None;
    let (access_state, verified_principal) = if let Some(lease) = inference_lease.as_ref() {
        let model_policy_service = lease.generation().inference().model_policy_service();
        let routing_policy_service = lease.generation().inference().routing_policy_service();
        let fairness_policy = crate::request::resolve_effective_policy(
            &lease.generation().config().admission_fairness,
            None,
            lease.generation().capacity().is_declared_public(),
        );
        let limiter = state
            .coordination
            .is_none()
            .then(|| state.admission_fairness.clone());
        let token = token_candidate.map(str::to_owned);
        let required_scope = crate::identity::required_agent_scope(&path);
        let accounting = state.server.accounting_enabled();
        let read = crate::db::domains::admission::credential_admission(
            &state.database,
            token,
            required_scope,
            model_policy_service,
            routing_policy_service,
            fairness_policy,
            limiter,
            accounting,
            |access_state| !legacy_server_key_allowed(Some(access_state)),
        )
        .await;
        match read {
            Ok(read) => {
                prepublication_facts = read.admission_facts;
                if read.admission_read_failed {
                    return policy_snapshot_error_response(
                        surface_for_path(&path),
                        crate::coordinator::EndpointError::Internal,
                    );
                }
                (read.access_state, read.principal)
            }
            Err(_) => return auth_unavailable(),
        }
    } else {
        match crate::identity::access_state_and_principal(
            &state.database,
            token_candidate,
            |access_state| !legacy_server_key_allowed(Some(access_state)),
        )
        .await
        {
            Ok(facts) => facts,
            Err(_) => return auth_unavailable(),
        }
    };
    if legacy_server_key_allowed(Some(&access_state)) {
        if requires_browser_session(&path) {
            state.record_security_event(
                crate::security_events::SecurityEventCode::SessionRejected,
                crate::security_events::SecurityEventOutcome::Refused,
                crate::security_events::SecurityPrincipalKind::BrowserSession,
                None,
            );
            return unauthorized("Browser session required");
        }
        if !requires_auth(&path, request.method(), &state.server)
            || state.server.api_key.is_none()
            || state
                .server
                .api_key
                .as_deref()
                .is_some_and(|key| verify_api_key(request.headers(), key))
        {
            let mut request = request;
            if personal_credential_allowed(&path) {
                request
                    .extensions_mut()
                    .insert(crate::identity::AuthenticatedPrincipal::legacy_shared_key());
            }
            attach_inference_admission_seed(
                &mut request,
                inference_lease.take(),
                prepublication_facts.take(),
            );
            return next.run(request).await;
        }
        state.record_security_event(
            crate::security_events::SecurityEventCode::LegacySharedKeyRejected,
            crate::security_events::SecurityEventOutcome::Refused,
            crate::security_events::SecurityPrincipalKind::LegacySharedKey,
            None,
        );
        return unauthorized("Invalid or missing API key");
    }
    if personal_credential_allowed(&path)
        && let Some(principal) = verified_principal
    {
        if principal.kind == crate::identity::PrincipalKind::AgentToken
            && let Some(required_scope) = crate::identity::required_agent_scope(&path)
            && !principal.has_scope(required_scope)
        {
            state.record_security_event(
                crate::security_events::SecurityEventCode::ScopeDenied,
                crate::security_events::SecurityEventOutcome::Denied,
                crate::security_events::SecurityPrincipalKind::AgentToken,
                principal.user_id.as_deref(),
            );
            return (
                StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({
                    "detail": { "code": "required_scope_missing" }
                })),
            )
                .into_response();
        }
        let mut request = request;
        request.extensions_mut().insert(principal);
        attach_inference_admission_seed(
            &mut request,
            inference_lease.take(),
            prepublication_facts.take(),
        );
        return next.run(request).await;
    }
    if personal_credential_allowed(&path) && token_candidate.is_some() {
        // The credential was presented and did not verify.
        state.record_security_event(
            crate::security_events::SecurityEventCode::AgentTokenRejected,
            crate::security_events::SecurityEventOutcome::Refused,
            crate::security_events::SecurityPrincipalKind::AgentToken,
            None,
        );
        if let Some(coordination) = state.coordination.as_ref() {
            if coordination
                .record_personal_token_failure(token_peer)
                .await
                .is_err()
            {
                return auth_unavailable();
            }
        } else {
            crate::web_session::record_personal_token_failure(token_peer);
        }
    }
    if personal_credential_allowed(&path) && path != "/api/user-budget" {
        if token_candidate.is_none() {
            state.record_security_event(
                crate::security_events::SecurityEventCode::AgentTokenRejected,
                crate::security_events::SecurityEventOutcome::Refused,
                crate::security_events::SecurityPrincipalKind::AgentToken,
                None,
            );
        }
        return unauthorized("Invalid or missing personal API credential");
    }

    let Some(session_token) = crate::web_session::session_cookie_value(request.headers()) else {
        // The front door of a public instance needs no credential: it
        // answers with the public site. The console it also serves is
        // reached through a session, so an operator still signs in.
        if is_public_front_door(&path, request.method(), &state.server) {
            return next.run(request).await;
        }
        // A presented credential is a machine client. Keep the JSON refusal
        // so a personal token cannot be turned into a browser sign-in.
        if supplied_key.is_none() && sign_in_handoff_applies(&path, request.method(), &access_state)
        {
            return super::auth::sign_in_handoff_response();
        }
        if token_candidate.is_none() {
            state.record_security_event(
                crate::security_events::SecurityEventCode::SessionRejected,
                crate::security_events::SecurityEventOutcome::Refused,
                crate::security_events::SecurityPrincipalKind::BrowserSession,
                None,
            );
        }
        return unauthorized("Sign in required");
    };
    let principal = match crate::web_session::authenticate(&state.database, &session_token).await {
        Ok(Some(principal)) => principal,
        Ok(None) => {
            state.record_security_event(
                crate::security_events::SecurityEventCode::SessionRejected,
                crate::security_events::SecurityEventOutcome::Refused,
                crate::security_events::SecurityPrincipalKind::BrowserSession,
                None,
            );
            // The credential was rejected, but the front door is a public
            // surface: the visitor still gets the public site instead of a
            // refusal.
            if is_public_front_door(&path, request.method(), &state.server) {
                return next.run(request).await;
            }
            return unauthorized("Sign in required");
        }
        Err(_) => return auth_unavailable(),
    };
    let account_surface = matches!(
        path.as_str(),
        "/account"
            | "/account/landing"
            | "/account/password"
            | "/logout"
            | "/api/user-budget"
            | "/my-account"
            | "/my-account/models"
            | "/my-account/support"
            | "/my-account/requests"
            | "/usage"
    );
    let account_surface = account_surface
        || member_client_path(&path)
        || path.starts_with("/account/tokens")
        // The member money surfaces are member self-service writes: every one
        // takes the account from the session and none is administrative, so a
        // member must reach them. Without this arm the mounted member billing
        // routes answer 403 before their handler runs.
        || path.starts_with("/account/billing/")
        || personal_upstream_member_path(&path);
    // The front door is a public surface, so a member who is not an
    // operator is a visitor there rather than an intruder: the front door
    // answers with the public site instead of refusing the session.
    if principal.role != "admin"
        && !account_surface
        && !is_public_front_door(&path, request.method(), &state.server)
    {
        // A member is refused an administrative path with a page that names
        // the refusal and points at the member surface the member does have,
        // rather than a bare text body.
        state.record_security_event(
            crate::security_events::SecurityEventCode::AdminAccessDenied,
            crate::security_events::SecurityEventOutcome::Denied,
            crate::security_events::SecurityPrincipalKind::BrowserSession,
            Some(&principal.user_id),
        );
        return super::auth::member_refusal_response(&state, &principal, request.headers()).await;
    }
    if principal.must_change_password
        && !matches!(path.as_str(), "/account" | "/account/password" | "/logout")
    {
        return axum::response::Redirect::to("/account?password=required").into_response();
    }
    let connection = request
        .extensions()
        .get::<eggserve_server::interop::ConnectionInfoExt>();
    let secure = super::auth::request_is_secure(
        connection.map(|extension| &extension.0),
        request.headers(),
        &state.server,
    );
    let transport_allowed = super::auth::web_auth_transport_allowed(
        connection.map(|extension| &extension.0),
        request.headers(),
        &state.server,
    );
    let origin_allowed =
        !is_unsafe_method(request.method()) || super::auth::same_origin(request.headers(), secure);
    if !transport_allowed || !origin_allowed {
        let (code, outcome) = if !transport_allowed {
            (
                crate::security_events::SecurityEventCode::TransportRejected,
                crate::security_events::SecurityEventOutcome::Refused,
            )
        } else {
            (
                crate::security_events::SecurityEventCode::OriginRejected,
                crate::security_events::SecurityEventOutcome::Denied,
            )
        };
        state.record_security_event(
            code,
            outcome,
            crate::security_events::SecurityPrincipalKind::BrowserSession,
            Some(&principal.user_id),
        );
        return (
            StatusCode::FORBIDDEN,
            "Cross-origin or insecure request rejected.",
        )
            .into_response();
    }
    let mut request = request;
    request
        .extensions_mut()
        .insert(crate::identity::AuthenticatedPrincipal {
            user_id: Some(principal.user_id.clone()),
            credential_id: Some(principal.session_id.clone()),
            role: Some(principal.role.clone()),
            scopes: vec!["inference".to_owned(), "discovery".to_owned()],
            auth_epoch: Some(principal.auth_epoch),
            kind: crate::identity::PrincipalKind::BrowserSession,
        });
    request.extensions_mut().insert(principal);
    attach_inference_admission_seed(
        &mut request,
        inference_lease.take(),
        prepublication_facts.take(),
    );
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, max-age=0"),
    );
    response
}

fn legacy_server_key_allowed(access_state: Option<&str>) -> bool {
    access_state == Some("legacy_unmigrated")
}

fn personal_credential_allowed(path: &str) -> bool {
    (path.starts_with("/v1/") && path != "/v1/healthz" && path != "/v1/readyz")
        || path == "/api/integrations/v1/profile"
        || path == "/api/user-budget"
}

fn requires_browser_session(path: &str) -> bool {
    matches!(
        path,
        "/account"
            | "/account/landing"
            | "/account/password"
            | "/logout"
            | "/my-account"
            | "/my-account/models"
            | "/my-account/support"
            | "/my-account/requests"
            | "/usage"
            | "/users"
            | "/profiles"
            | "/routing/policy"
    ) || member_client_path(path)
        || path.starts_with("/account/tokens")
        // Member money surfaces are session paths for the same reason the
        // token controls are: the account they act on comes from the session,
        // never from the form, so an agent credential must not stand in.
        || path.starts_with("/account/billing/")
        || personal_upstream_member_path(path)
        || path.starts_with("/admin/")
        || path == "/api/admin/audit/export"
}

fn personal_upstream_member_path(path: &str) -> bool {
    path == "/my-account/upstreams" || path == "/my-account/upstreams/remove"
}

/// The member's own client-configuration paths.
///
/// The index and one page per target share a prefix, so a prefix arm covers
/// both without naming every target the vocabulary holds.
fn member_client_path(path: &str) -> bool {
    path == "/my-account/clients" || path.starts_with("/my-account/clients/")
}

fn sign_in_handoff_applies(path: &str, method: &http::Method, access_state: &str) -> bool {
    *method == http::Method::GET
        && matches!(access_state, "admin_initialized" | "managed")
        && !path.starts_with("/v1/")
        && !path.starts_with("/api/")
        && !encoded_api_path(path)
        && html_navigation_page(path)
}

fn html_navigation_page(path: &str) -> bool {
    path == "/"
        || matches!(
            path,
            "/accounts"
                | "/models"
                | "/latency"
                | "/events"
                | "/timeseries"
                | "/bandwidth"
                | "/pings"
                | "/reliability"
                | "/routing"
                | "/traces"
                | "/runtime"
                | "/cache"
                | "/account"
                | "/account/landing"
                | "/account/password"
                | "/my-account"
                | "/my-account/models"
                | "/my-account/support"
                | "/my-account/requests"
                | "/usage"
                | "/users"
                | "/profiles"
                | "/routing/policy"
        )
        || member_client_path(path)
        || path.starts_with("/models/")
        || path.starts_with("/account/tokens")
        || path.starts_with("/admin/")
}

fn is_unconditionally_public(path: &str) -> bool {
    path == "/v1/healthz"
        || path == "/v1/readyz"
        || path.starts_with("/static/")
        || path == "/login"
}

/// Whether a path belongs to the public site surface.
///
/// The public site is deliberately absent from `is_unconditionally_public`,
/// which takes no state and therefore cannot express the profile gate.
fn is_public_site_path(path: &str) -> bool {
    // The public pages are listed exactly. The vocabulary is fixed, so a
    // prefix rule would make every future /site route public by accident.
    path == "/site"
        || path == "/site/stats"
        || path == "/site/pricing"
        || path == "/site/about"
        || path == "/site/faq"
        || path == "/site/terms"
        || path == "/site/privacy"
        || path == "/site/quickstart"
        // The code-owned documentation section. The seven paths are
        // listed exactly, so an unknown topic slug is not a public path
        // and is refused by the normal gate instead of being answered.
        || path == "/site/docs"
        || path == "/site/docs/quickstart"
        || path == "/site/docs/api"
        || path == "/site/docs/clients"
        || path == "/site/docs/models"
        || path == "/site/docs/limits"
        || path == "/site/docs/troubleshooting"
        // The two discovery documents. They describe the pages above and are
        // listed exactly for the same reason: they exist only while the
        // surface they describe is mounted.
        || path == "/site/robots.txt"
        || path == "/site/sitemap.xml"
        || path.starts_with("/site/static/logo/")
        || path.starts_with("/site/static/favicon/")
        // Self-service registration and invitation acceptance. The six paths
        // are listed exactly: a prefix rule would make every future /site route
        // public by accident.
        || path == "/site/register"
        || path == "/site/register/resend"
        || path == "/site/verify"
        || path == "/site/recover"
        || path == "/site/reset"
        || path == "/site/invite"
        // The operator's own Markdown pages. This is the one bounded rule
        // the predicate carries: the path begins with /site/pages/, the
        // remainder is exactly one segment with no slash in it, and that
        // segment matches the slug grammar. A prefix rule would make every
        // future /site route public by accident, which is what ADR-0019
        // decision 8 refused.
        || path == "/site/models"
        || path == "/site/models/compare"
        || is_public_model_page_path(path)
        || is_public_markdown_page_path(path)
}

/// Whether a path names one bounded public model page.
///
/// The remainder is exactly one encoded path segment. The fixed `compare`
/// route is reserved above and is not a per-model identifier.
fn is_public_model_page_path(path: &str) -> bool {
    let Some(model_id) = path.strip_prefix("/site/models/") else {
        return false;
    };
    !model_id.is_empty() && !model_id.contains('/') && model_id != "compare"
}

/// Whether a path names one operator-authored Markdown page.
///
/// The namespace is bounded on purpose: the remainder after the prefix is
/// exactly one segment, so /site/pages/ and /site/pages/a/b are not public
/// paths, and the segment must match the slug grammar, so a malformed slug
/// is refused by the same gate as any other unauthenticated path.
fn is_public_markdown_page_path(path: &str) -> bool {
    let Some(slug) = path.strip_prefix("/site/pages/") else {
        return false;
    };
    !slug.is_empty()
        && !slug.contains('/')
        && crate::public_site_content::is_valid_markdown_slug(slug)
}

/// Whether a request addresses the front door of an operator-public instance.
///
/// The front door is a public surface: it answers with the public site for a
/// visitor who is not a signed-in operator, and the console stays at the
/// same path for one who is. The gate is state-aware for the same reason the
/// public site is: the profile-blind unconditional-public list cannot express
/// "this path is public only under a public profile", and a closed profile
/// keeps the console at the apex.
fn is_public_front_door(path: &str, method: &http::Method, server: &ServerState) -> bool {
    server.deployment_profile.is_operator_public()
        && path == "/"
        && matches!(*method, http::Method::GET | http::Method::HEAD)
}

fn is_unsafe_method(method: &http::Method) -> bool {
    matches!(
        *method,
        http::Method::POST | http::Method::PUT | http::Method::PATCH | http::Method::DELETE
    )
}

fn unauthorized(detail: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({ "detail": detail })),
    )
        .into_response()
}

fn auth_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "Authentication service unavailable.",
    )
        .into_response()
}

pub(super) fn requires_auth(path: &str, method: &http::Method, server: &ServerState) -> bool {
    if is_unconditionally_public(path) {
        return false;
    }
    // The front door of an operator-public instance answers with the public
    // site, so it needs no credential. The console it also serves is reached
    // through a session, which this predicate does not model.
    if server.deployment_profile.is_operator_public() && path == "/" {
        return false;
    }
    // A machine credential authenticates this path, not a session or a key, so
    // no key is required when the route is mounted. An instance without a
    // configured operator credential keeps demanding authentication here and
    // answers 404 from the router, which fails closed in both directions.
    if path == super::payments::GRANT_PATH {
        return !server.grants_mounted();
    }
    if matches!(
        path,
        "/account"
            | "/account/landing"
            | "/account/password"
            | "/logout"
            | "/my-account"
            | "/my-account/models"
            | "/my-account/support"
            | "/my-account/requests"
            | "/usage"
    ) || member_client_path(path)
        || path.starts_with("/account/tokens")
        || path.starts_with("/account/billing/")
        || personal_upstream_member_path(path)
        || path.starts_with("/admin/")
        || path == "/api/admin/audit/export"
        || matches!(path, "/users" | "/profiles" | "/routing/policy")
    {
        return true;
    }
    // EggPool-specific integration profile is always authenticated. It must
    // never inherit a dashboard/public exemption even when the dashboard is
    // public; the returned object is sanitized but the endpoint is not public.
    if path.starts_with("/api/integrations/") {
        return true;
    }
    if path == "/api/stats/runtime" {
        return true;
    }
    if path == "/api/stats/update" {
        return true;
    }
    if path == "/api/status" {
        return true;
    }
    if path == "/api/user-budget" {
        return true;
    }
    if path.starts_with("/api/") || encoded_api_path(path) {
        return !(server.dashboard_enabled
            && server.dashboard_public
            && *method == http::Method::GET
            && public_dashboard_api_path(path));
    }
    if path.starts_with("/v1/") {
        return true;
    }
    let dashboard_page = path == "/"
        || matches!(
            path,
            "/accounts"
                | "/models"
                | "/latency"
                | "/events"
                | "/timeseries"
                | "/bandwidth"
                | "/pings"
                | "/reliability"
                | "/routing"
                | "/traces"
                | "/runtime"
                | "/cache"
        )
        || path.starts_with("/models/");
    server.dashboard_enabled
        && !server.dashboard_public
        && *method == http::Method::GET
        && dashboard_page
}

fn public_dashboard_api_path(path: &str) -> bool {
    matches!(
        path,
        "/api/stats/summary"
            | "/api/stats/transcoding"
            | "/api/stats/cache-observability"
            | "/api/stats/canonical-request-segmentation"
            | "/api/stats/cache-stability"
            | "/api/stats/request-shaping"
            | "/api/timeseries"
            | "/api/timeseries/grouped"
    )
}

fn encoded_api_path(path: &str) -> bool {
    let Some(first_segment) = path.strip_prefix('/') else {
        return false;
    };
    let first_segment = first_segment.split('/').next().unwrap_or_default();
    let bytes = first_segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let Some(pair) = bytes.get(index + 1..index + 3) else {
                return false;
            };
            let high = (pair[0] as char).to_digit(16);
            let low = (pair[1] as char).to_digit(16);
            let (Some(high), Some(low)) = (high, low) else {
                return false;
            };
            decoded.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let Ok(decoded) = std::str::from_utf8(&decoded) else {
        return false;
    };
    decoded == "api" || decoded.starts_with("api/")
}

/// Acquire the active generation before collecting an inference body. Axum's
/// `Bytes` extractor is intentionally downstream of this middleware, so a
/// live per-generation limit is enforced while the body is still streaming.
/// The lease is moved into request extensions and consumed by the handler,
/// keeping body admission and routing on one generation.
pub(super) async fn admit_inference_body(
    State(state): State<AppState>,
    mut request: axum::http::Request<Body>,
    next: Next,
) -> Response {
    if !is_inference_path(request.uri().path()) {
        return next.run(request).await;
    }
    let surface = surface_for_path(request.uri().path());
    let seed = request
        .extensions_mut()
        .remove::<std::sync::Arc<InferenceAdmissionSeed>>();
    let active_generation_id = state.runtime.active_slot().generation_id();
    let (lease, mut prepublication_facts) = match seed {
        Some(seed) if seed.matches_active_generation(active_generation_id) => {
            (std::sync::Arc::clone(&seed.lease), seed.facts.clone())
        }
        Some(_) | None => match state.runtime.acquire().await {
            Ok(lease) => (std::sync::Arc::new(lease), None),
            Err(error) => {
                return error_body_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    surface,
                    endpoint_error_body(surface, &error.to_string()),
                );
            }
        },
    };
    if let Err(error) = lease
        .generation()
        .inference()
        .router_handle()
        .refresh_shared_visibility()
        .await
    {
        tracing::warn!(%error, "shared visibility refresh failed");
        return coordination_unavailable_response(surface);
    }
    let Ok(limit) = usize::try_from(lease.generation().config().server.max_request_body_bytes)
    else {
        return error_body_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            surface,
            endpoint_error_body(surface, "Invalid body limit"),
        );
    };
    let active_fairness = &lease.generation().config().admission_fairness;
    let principal_id = request
        .extensions()
        .get::<crate::identity::AuthenticatedPrincipal>()
        .and_then(|principal| principal.user_id.clone());
    let body_budget_policy = crate::request::resource_budget::RawBodyBudgetPolicy::resolve(
        lease.generation().capacity().is_declared_public(),
        limit,
        active_fairness.max_tracked_principals,
    );
    let body_budget_context =
        crate::request::resource_budget::RawBodyBudgetContext::new(body_budget_policy, None)
            .for_user_id(principal_id.as_deref());
    // Resolve the member policy and deployment-specific defaults once, before
    // the body is read. The minute bucket and the coordinator reuse the same
    // immutable snapshot for all three rate-limit dimensions.
    let mut admission = crate::coordinator::AdmissionContext {
        raw_body_budget: Some(body_budget_context.clone()),
        ..crate::coordinator::AdmissionContext::default()
    };
    if let Some(user_id) = principal_id.as_deref() {
        let Some(service) = lease.generation().inference().model_policy_service() else {
            return policy_snapshot_error_response(
                surface,
                crate::coordinator::EndpointError::Internal,
            );
        };
        let routing_policy_service = lease.generation().inference().routing_policy_service();
        let facts = if let Some(facts) = prepublication_facts.take() {
            facts
        } else {
            // A browser session, or a request whose authentication lease was
            // unavailable, reaches this point without pre-read facts. Certify
            // only now, after authentication, and before issuing any admission
            // fact statement.
            let global_policy = crate::request::resolve_effective_policy(
                active_fairness,
                None,
                lease.generation().capacity().is_declared_public(),
            );
            let certified = match state.coordination.as_ref() {
                Some(coordination) => {
                    match coordination
                        .certify_fairness_global_refusal(global_policy)
                        .await
                    {
                        Ok(certified) => certified,
                        Err(_) => return coordination_unavailable_response(surface),
                    }
                }
                None => state
                    .admission_fairness
                    .certify_global_refusal(global_policy, Instant::now()),
            };
            if let Some(crate::request::AdmissionFairnessDecision::Limited {
                retry_after_seconds,
                scope,
            }) = certified
            {
                return fairness_limited_response(surface, retry_after_seconds, scope);
            }
            match crate::request::admission_facts::read(
                &service,
                routing_policy_service.as_ref(),
                user_id,
                state.server.accounting_enabled(),
            )
            .await
            {
                Ok(facts) => facts,
                Err(_) => {
                    return policy_snapshot_error_response(
                        surface,
                        crate::coordinator::EndpointError::Internal,
                    );
                }
            }
        };
        // A cached member policy that carries the probed revision is served
        // from the cache. A revision that moved leaves the owner to rebuild
        // it on its own path, which is where a policy error is reported.
        let policy = match facts.model_policy {
            Some(policy) => policy,
            None => match service.rebuild(user_id).await {
                Ok(policy) => policy,
                Err(error) => {
                    let endpoint_error = match error {
                        crate::model_policy::ModelPolicyError::UserUnavailable => {
                            crate::coordinator::EndpointError::PrincipalChanged
                        }
                        crate::model_policy::ModelPolicyError::InvalidPolicyInput
                        | crate::model_policy::ModelPolicyError::PreferredModelDenied
                        | crate::model_policy::ModelPolicyError::DefaultProfileNotFound
                        | crate::model_policy::ModelPolicyError::Database(_) => {
                            crate::coordinator::EndpointError::Internal
                        }
                    };
                    return policy_snapshot_error_response(surface, endpoint_error);
                }
            },
        };
        admission.policy = Some(std::sync::Arc::new(
            policy.with_operator_public_member_rate_defaults(
                lease.generation().config().deployment_profile(),
            ),
        ));
        admission.token_rate = Some(match state.coordination.as_ref() {
            Some(coordination) => crate::request::TokenRateAdmission::Shared {
                max_tracked_principals: active_fairness.max_tracked_principals,
                node_id: coordination.node_id().to_owned(),
            },
            None => crate::request::TokenRateAdmission::Local(
                state
                    .token_rate
                    .with_max_tracked_principals(active_fairness.max_tracked_principals),
            ),
        });
        admission.routing_policy = facts.routing_policy;
        // The rate buckets follow the source that will most likely fund the
        // request. It is a prediction only: money and concurrency are decided by
        // the split inside the admission transaction. With accounting disabled, or
        // for an unattributable caller, the member's own assignment set applies and
        // no extra read is issued.
        admission.predicted_source = facts.predicted_source;
    } else {
        let global_policy = crate::request::resolve_effective_policy(
            active_fairness,
            None,
            lease.generation().capacity().is_declared_public(),
        );
        let certified = match state.coordination.as_ref() {
            Some(coordination) => {
                match coordination
                    .certify_fairness_global_refusal(global_policy)
                    .await
                {
                    Ok(certified) => certified,
                    Err(_) => return coordination_unavailable_response(surface),
                }
            }
            None => state
                .admission_fairness
                .certify_global_refusal(global_policy, Instant::now()),
        };
        if let Some(crate::request::AdmissionFairnessDecision::Limited {
            retry_after_seconds,
            scope,
        }) = certified
        {
            return fairness_limited_response(surface, retry_after_seconds, scope);
        }
    }
    let profile_minute_rate = match admission.policy.as_ref() {
        Some(policy) => {
            crate::model_policy::resolve_rate_tier(
                policy.rate_tier(),
                policy.prepaid_rate_tier(),
                admission
                    .predicted_source
                    .unwrap_or(crate::model_policy::RateFundingSource::Plan),
            )
            .max_requests_per_minute
        }
        None => None,
    };
    // The capacity posture is projected onto the generation, so the request
    // path reads a resolved value instead of re-resolving the posture. The
    // precedence between the operator's rate, the member's tier, and the
    // code-owned public default is stated once, in the resolver.
    let fairness_policy = crate::request::resolve_effective_policy(
        active_fairness,
        profile_minute_rate,
        lease.generation().capacity().is_declared_public(),
    );
    let fairness_decision = match state.coordination.as_ref() {
        Some(coordination) => match coordination
            .admit_fairness(fairness_policy, principal_id.as_deref())
            .await
        {
            Ok(decision) => decision,
            Err(_) => return coordination_unavailable_response(surface),
        },
        None => state.admission_fairness.admit_at(
            fairness_policy,
            principal_id.as_deref(),
            Instant::now(),
        ),
    };
    let fairness_headers = match fairness_decision {
        crate::request::AdmissionFairnessDecision::Disabled => None,
        crate::request::AdmissionFairnessDecision::Allowed { remaining, scope } => {
            Some((remaining, scope))
        }
        crate::request::AdmissionFairnessDecision::Limited {
            retry_after_seconds,
            scope,
        } => {
            return fairness_limited_response(surface, retry_after_seconds, scope);
        }
    };
    // Malformed Content-Length is a client error, not an absent value: fail
    // closed with 400 instead of granting the cheap 32 KiB reservation path.
    let declared_length = match request.headers().get(header::CONTENT_LENGTH) {
        None => None,
        Some(value) => match value.to_str().ok().and_then(|v| v.parse::<usize>().ok()) {
            Some(length) => Some(length),
            None => {
                return error_body_response(
                    StatusCode::BAD_REQUEST,
                    surface,
                    endpoint_error_body(surface, "Invalid Content-Length"),
                );
            }
        },
    };
    if declared_length.is_some_and(|length| length > limit) {
        return error_body_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            surface,
            endpoint_error_body(surface, "Request body too large"),
        );
    }
    // Small initial reservation avoids exhausting the process budget on
    // missing/large declarations; the actual byte count is accounted after
    // collection so lying declarations cannot under-reserve.
    const INITIAL_RESERVATION_BYTES: usize = 32 * 1024;
    let initial_reservation = declared_length
        .map(|length| length.min(INITIAL_RESERVATION_BYTES))
        .unwrap_or(INITIAL_RESERVATION_BYTES);
    let mut reservation =
        match crate::request::resource_budget::RawBodyReservation::acquire_for_request(
            initial_reservation,
            &body_budget_context,
            state.coordination.as_ref(),
        )
        .await
        {
            Ok(reservation) => reservation,
            Err(crate::request::resource_budget::RawBodyAdmissionError::Refused(refusal)) => {
                return backpressure_response(surface, refusal);
            }
            Err(crate::request::resource_budget::RawBodyAdmissionError::Coordination(error)) => {
                tracing::warn!(%error, "shared raw-body admission coordination failed");
                return coordination_unavailable_response(surface);
            }
        };
    let body = std::mem::replace(request.body_mut(), Body::empty());
    // Stream the body in frames, growing the process budget incrementally so
    // a lying Content-Length cannot allocate up to `limit` before the 429.
    let mut limited = Limited::new(body, limit);
    let mut collected = Vec::new();
    let mut accounted = initial_reservation;
    loop {
        match limited.frame().await {
            None => break,
            Some(Ok(frame)) => {
                let Some(data) = frame.data_ref() else {
                    continue;
                };
                let chunk_len = data.len();
                let total = collected.len().saturating_add(chunk_len);
                if total > limit {
                    return error_body_response(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        surface,
                        endpoint_error_body(surface, "Request body too large"),
                    );
                }
                if total > accounted {
                    let need = total - accounted;
                    if let Err(error) = reservation.try_grow_for_request_async(need).await {
                        return match error {
                            crate::request::resource_budget::RawBodyGrowthError::Refused(
                                refusal,
                            ) => backpressure_response(surface, refusal),
                            crate::request::resource_budget::RawBodyGrowthError::Coordination(
                                error,
                            ) => {
                                tracing::warn!(%error, "shared raw-body growth coordination failed");
                                coordination_unavailable_response(surface)
                            }
                        };
                    }
                    accounted = total;
                }
                collected.extend_from_slice(data);
            }
            Some(Err(_)) => {
                return error_body_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    surface,
                    endpoint_error_body(surface, "Request body too large"),
                );
            }
        }
    }
    let collected = Bytes::from(collected);
    request
        .extensions_mut()
        .insert(std::sync::Arc::clone(&lease));
    request.extensions_mut().insert(Arc::new(reservation));
    request.extensions_mut().insert(admission);
    *request.body_mut() = Body::from(collected);
    // The handler extracts `Bytes`, whose Axum default body limit is 2 MiB
    // independently of this generation's live limit. The body above already
    // passed that live limit, so raise the extractor ceiling to the same
    // value instead of letting a second, unrelated limit reject it.
    axum::extract::DefaultBodyLimit::max(limit).apply(&mut request);
    let mut response = next.run(request).await;
    if let Some((remaining, scope)) = fairness_headers {
        let headers = response.headers_mut();
        headers.insert(
            "x-eggpool-admission-remaining",
            HeaderValue::from_str(&remaining.to_string())
                .unwrap_or_else(|_| HeaderValue::from_static("0")),
        );
        headers.insert("x-eggpool-admission-scope", HeaderValue::from_static(scope));
        headers.insert(
            "x-eggpool-admission-window-seconds",
            HeaderValue::from_static("60"),
        );
    }
    response
}

/// A failed member-policy snapshot is terminal before the request body is read.
/// The status comes from the endpoint's typed error mapping; the client-visible
/// detail is fixed and contains no store or principal data.
fn policy_snapshot_error_response(
    surface: crate::wire::ir::ClientSurface,
    error: crate::coordinator::EndpointError,
) -> Response {
    let detail = if error.retry_after_seconds().is_some() {
        endpoint_error_body_for(surface, &error)
    } else {
        endpoint_error_body(surface, "Member policy unavailable")
    };
    endpoint_error_response_with_detail(surface, &error, detail, None)
}

pub(super) fn is_inference_path(path: &str) -> bool {
    matches!(
        path,
        "/v1/chat/completions"
            | "/v1/embeddings"
            | "/v1/messages"
            | "/v1/responses"
            | "/v1/responses/compact"
    )
}

/// Shared coordination storage is required in multi mode. A database failure
/// fails closed with the existing service-unavailable mapping; no in-memory
/// limiter fallback is permitted.
fn coordination_unavailable_response(surface: crate::wire::ir::ClientSurface) -> Response {
    error_body_response(
        StatusCode::SERVICE_UNAVAILABLE,
        surface,
        endpoint_error_body(surface, "Coordination service unavailable"),
    )
}

/// Backpressure (body-budget exhaustion) is retryable client backoff, not an
/// outage: 429 with `Retry-After` so clients back off instead of treating it
/// as a 503 outage.
fn backpressure_response(
    surface: crate::wire::ir::ClientSurface,
    refusal: crate::request::resource_budget::RawBodyBudgetRefusal,
) -> Response {
    let (scope, message) = match refusal {
        crate::request::resource_budget::RawBodyBudgetRefusal::Global => {
            ("body_global", "Service busy: global body budget exhausted")
        }
        crate::request::resource_budget::RawBodyBudgetRefusal::Principal => (
            "body_principal",
            "Service busy: principal body budget exhausted",
        ),
        crate::request::resource_budget::RawBodyBudgetRefusal::PrincipalKeyCapacity => (
            "body_principal_state_capacity",
            "Service busy: principal state capacity exhausted",
        ),
    };
    let detail = endpoint_error_body(surface, message);
    let mut response = error_body_response(StatusCode::TOO_MANY_REQUESTS, surface, detail);
    let headers = response.headers_mut();
    headers.insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    headers.insert("x-eggpool-admission-scope", HeaderValue::from_static(scope));
    response
}

fn fairness_limited_response(
    surface: crate::wire::ir::ClientSurface,
    retry_after_seconds: u64,
    scope: &'static str,
) -> Response {
    let message = "Short-window inference admission limit reached";
    let body = if surface == crate::wire::ir::ClientSurface::Messages {
        serde_json::json!({
            "type": "error",
            "error": {
                "type": "api_error",
                "message": message,
                "code": "short_window_rate_limited"
            }
        })
    } else {
        serde_json::json!({
            "error": {
                "type": "rate_limit_error",
                "message": message,
                "code": "short_window_rate_limited"
            }
        })
    };
    let bytes = serde_json::to_vec(&body)
        .unwrap_or_else(|_| br#"{"error":{"code":"short_window_rate_limited"}}"#.to_vec());
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&retry_after_seconds.to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("1")),
    );
    headers.insert("x-eggpool-admission-scope", HeaderValue::from_static(scope));
    (StatusCode::TOO_MANY_REQUESTS, headers, Bytes::from(bytes)).into_response()
}

pub(super) fn validate_server_key(config: &Config) -> Result<(), ServerError> {
    validate_server_key_near(config, None)
}

pub(super) fn validate_server_key_near(
    config: &Config,
    config_path: Option<&std::path::Path>,
) -> Result<(), ServerError> {
    let key = config.resolved_server_api_key_near(config_path);
    if key.as_deref().is_some_and(|value| !valid_key_shape(value)) {
        return Err(ServerError::InvalidApiKey);
    }
    Ok(())
}

pub(super) fn validate_server_access(
    config: &Config,
    access_state: &str,
) -> Result<(), ServerError> {
    validate_server_access_near(config, access_state, None)
}

pub(super) fn validate_server_access_near(
    config: &Config,
    access_state: &str,
    config_path: Option<&std::path::Path>,
) -> Result<(), ServerError> {
    validate_server_key_near(config, config_path)?;
    if access_state == "fresh_uninitialized"
        && config.resolved_server_api_key_near(config_path).is_none()
    {
        return Err(ServerError::StartupConflict {
            detail: "fresh database requires local administrator bootstrap before serving"
                .to_owned(),
        });
    }
    if access_state == "legacy_unmigrated"
        && !is_loopback_host(&config.server.host)
        && config.resolved_server_api_key_near(config_path).is_none()
    {
        return Err(ServerError::InvalidApiKey);
    }
    Ok(())
}

pub(super) fn valid_key_shape(value: &str) -> bool {
    (8..=512).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

pub(super) fn map_generation_error(error: GenerationBuildError) -> ServerError {
    match error {
        GenerationBuildError::ProviderPool(error) => ServerError::ProviderPool(error),
        error => ServerError::Generation(error),
    }
}

pub(super) fn verify_api_key(headers: &HeaderMap, expected: &str) -> bool {
    // Non-UTF8 header values map to `""` (fail-closed, same as absent).
    // There is deliberately no per-request log or counter here: this runs on
    // every request, and the outcome is already observable as a 401.
    let provided = provided_api_key(headers).unwrap_or("");
    let left = fixed_key(provided);
    let right = fixed_key(expected);
    // Always fold over the full 512-byte pads before combining with the
    // shape bits, so shape validity does not short-circuit the compare.
    let different = left
        .iter()
        .zip(right.iter())
        .fold(0u8, |accumulator, (a, b)| accumulator | (a ^ b));
    let provided_ok = u8::from(valid_key_shape(provided));
    let expected_ok = u8::from(valid_key_shape(expected));
    let match_ok = u8::from(different == 0);
    (provided_ok & expected_ok & match_ok) == 1
}

pub(super) fn provided_api_key(headers: &HeaderMap) -> Option<&str> {
    let authorization = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .trim();
    let provided = strip_authorization_scheme(authorization)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            headers
                .get("x-api-key")
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or("");
    (!provided.is_empty()).then_some(provided)
}

/// Strip the HTTP authentication scheme token from an `Authorization` value.
///
/// The scheme token is case-insensitive by specification, so `Bearer`,
/// `bearer`, and `BEARER` all name the same scheme. Only the scheme token is
/// matched this way: the credential itself is never inspected here, and it is
/// still compared in constant time by [`verify_api_key`].
fn strip_authorization_scheme(value: &str) -> Option<&str> {
    let (scheme, credentials) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(credentials)
}

pub(super) fn fixed_key(value: &str) -> [u8; 512] {
    let mut result = [0u8; 512];
    let bytes = value.as_bytes();
    if bytes.len() > result.len() {
        return [0xff; 512];
    }
    result[..bytes.len()].copy_from_slice(bytes);
    result
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    crate::config::is_loopback_host(host)
}

#[cfg(test)]
mod tests {
    use super::{
        DeploymentProfile, fixed_key, generation_seed_matches, is_public_model_page_path,
        is_public_site_path, is_unconditionally_public, legacy_server_key_allowed,
        personal_credential_allowed, provided_api_key, requires_auth, sign_in_handoff_applies,
        verify_api_key,
    };
    use crate::server::ServerState;
    use axum::http::{HeaderMap, HeaderValue, header};
    use std::time::Instant;

    #[test]
    fn server_access_validation_reads_the_key_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        let env_name = format!("EGGPOOL_CYCLE17_MIDDLEWARE_KEY_{}", std::process::id());
        std::fs::write(
            root.join(".env"),
            format!("{env_name}=server-key-from-file\n"),
        )
        .expect("env file writes");
        let mut config = crate::Config::default();
        config.server.api_key_env = env_name;
        assert!(
            super::validate_server_access(&config, "fresh_uninitialized").is_err(),
            "without the env file the fresh database has no server key"
        );
        assert!(
            super::validate_server_access_near(&config, "fresh_uninitialized", Some(&config_path))
                .is_ok(),
            "the adjacent env file supplies a valid server key"
        );
    }

    #[test]
    fn global_server_key_is_valid_only_before_identity_cutover() {
        assert!(legacy_server_key_allowed(Some("legacy_unmigrated")));
        assert!(!legacy_server_key_allowed(Some("fresh_uninitialized")));
        assert!(!legacy_server_key_allowed(Some("admin_initialized")));
        assert!(!legacy_server_key_allowed(Some("managed")));
        assert!(!legacy_server_key_allowed(None));
    }

    #[test]
    fn an_admission_seed_is_reused_only_for_its_still_active_generation() {
        assert!(generation_seed_matches(7, 7, 7));
        assert!(
            !generation_seed_matches(7, 7, 8),
            "a reload makes the old lease's admission facts stale for the new active generation"
        );
        assert!(
            !generation_seed_matches(7, 8, 8),
            "a seed cannot be paired with a different lease"
        );
    }

    #[test]
    fn initialized_html_navigation_offers_sign_in_and_machine_routes_stay_json() {
        for path in ["/", "/usage", "/my-account", "/accounts", "/users"] {
            assert!(
                sign_in_handoff_applies(path, &http::Method::GET, "managed"),
                "{path}"
            );
            assert!(
                sign_in_handoff_applies(path, &http::Method::GET, "admin_initialized"),
                "{path}"
            );
        }
        for path in ["/v1/models", "/api/user-budget", "/api/status"] {
            assert!(
                !sign_in_handoff_applies(path, &http::Method::GET, "managed"),
                "{path}"
            );
        }
        assert!(!sign_in_handoff_applies(
            "/",
            &http::Method::POST,
            "managed"
        ));
        assert!(!sign_in_handoff_applies(
            "/",
            &http::Method::GET,
            "legacy_unmigrated"
        ));
        assert!(!sign_in_handoff_applies(
            "/",
            &http::Method::GET,
            "fresh_uninitialized"
        ));
    }

    #[test]
    fn personal_credentials_are_limited_to_agent_surfaces() {
        for (path, required) in [
            (
                "/v1/chat/completions",
                crate::identity::RequiredAgentScope::Inference,
            ),
            (
                "/v1/messages",
                crate::identity::RequiredAgentScope::Inference,
            ),
            (
                "/v1/responses",
                crate::identity::RequiredAgentScope::Inference,
            ),
            (
                "/v1/responses/compact",
                crate::identity::RequiredAgentScope::Inference,
            ),
            (
                "/v1/embeddings",
                crate::identity::RequiredAgentScope::Inference,
            ),
            (
                "/api/user-budget",
                crate::identity::RequiredAgentScope::Inference,
            ),
            ("/v1/models", crate::identity::RequiredAgentScope::Discovery),
            (
                "/api/integrations/v1/profile",
                crate::identity::RequiredAgentScope::Integrations,
            ),
        ] {
            assert!(personal_credential_allowed(path), "{path}");
            assert_eq!(
                crate::identity::required_agent_scope(path),
                Some(required),
                "every registered agent surface has one required scope: {path}"
            );
        }
        assert!(personal_credential_allowed("/v1/unregistered"));
        assert_eq!(
            crate::identity::required_agent_scope("/v1/unregistered"),
            None
        );
        assert_eq!(crate::identity::required_agent_scope("/v1/healthz"), None);
        for path in [
            "/",
            "/api/status",
            "/api/stats/runtime",
            "/api/users",
            "/api/admin/audit/export",
            "/api/tools/v1/mcp",
            "/api/agent/v1/run",
        ] {
            assert!(!personal_credential_allowed(path), "{path}");
        }
        for path in [
            "/api/%73tats/summary",
            "/api//stats/summary",
            "/api/../admin/users",
            "/api/stats/accounts",
        ] {
            assert!(!personal_credential_allowed(path), "{path}");
        }
    }

    #[test]
    fn unknown_and_encoded_api_paths_never_inherit_public_dashboard_access() {
        let public = ServerState {
            api_key: Some("test-server-key-12345678".to_owned()),
            deployment_profile: DeploymentProfile::Local,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: true,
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
        };
        for path in [
            "/api/unknown",
            "/api/stats/accounts",
            "/api/%73tats/summary",
            "/api//stats/summary",
            "/api/../admin/users",
            "/%61pi/stats/summary",
        ] {
            assert!(
                requires_auth(path, &http::Method::GET, &public),
                "{path} must fail closed"
            );
        }
        for path in [
            "/api/stats/summary",
            "/api/stats/transcoding",
            "/api/timeseries",
        ] {
            assert!(
                !requires_auth(path, &http::Method::GET, &public),
                "{path} is an explicit public API"
            );
        }
        assert!(requires_auth(
            "/api/stats/summary",
            &http::Method::POST,
            &public
        ));
    }

    #[test]
    fn authorization_scheme_token_is_case_insensitive() {
        let expected = "test-key-transport";
        for scheme in ["Bearer", "bearer", "BEARER", "BeArEr"] {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::AUTHORIZATION,
                HeaderValue::from_str(&format!("{scheme} {expected}")).expect("header value"),
            );
            assert!(
                verify_api_key(&headers, expected),
                "{scheme} must be accepted"
            );
            assert_eq!(
                provided_api_key(&headers),
                Some(expected),
                "{scheme} must yield the credential"
            );
        }
    }

    #[test]
    fn a_wrong_credential_is_rejected_under_every_scheme_spelling() {
        let expected = "test-key-transport";
        for credential in [
            "wrong-key-transport",
            "test-key-transpor",
            "test-key-transport-extra",
        ] {
            for scheme in ["Bearer", "BEARER"] {
                let mut headers = HeaderMap::new();
                headers.insert(
                    header::AUTHORIZATION,
                    HeaderValue::from_str(&format!("{scheme} {credential}")).expect("header value"),
                );
                assert!(
                    !verify_api_key(&headers, expected),
                    "{scheme} with {credential} must be rejected"
                );
            }
        }
    }

    #[test]
    fn the_credential_comparison_keeps_its_fixed_width_padding() {
        // The constant-time comparison folds over a fixed 512-byte pad, so a
        // wrong credential is rejected on the same path whether it is
        // shorter, longer, or the same length as the expected key.
        let padded = fixed_key("abc");
        assert_eq!(&padded[..3], &b"abc"[..]);
        assert!(padded[3..].iter().all(|byte| *byte == 0));
        // An over-long value can never be truncated into a matching prefix.
        let overflow = fixed_key(&"a".repeat(600));
        assert!(overflow.iter().all(|byte| *byte == 0xff));
    }

    #[test]
    fn the_accepted_credential_headers_are_unchanged() {
        let expected = "test-key-transport";
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", HeaderValue::from_static("test-key-transport"));
        assert_eq!(provided_api_key(&headers), Some(expected));
        assert!(verify_api_key(&headers, expected));
        // A scheme other than `bearer` is not a credential source.
        let mut basic = HeaderMap::new();
        basic.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Basic test-key-transport"),
        );
        assert_eq!(provided_api_key(&basic), None);
        assert!(!verify_api_key(&basic, expected));
    }

    #[test]
    fn the_public_site_predicate_names_the_documentation_vocabulary_exactly() {
        // The code-owned documentation section is a fixed vocabulary, so the
        // predicate names each path exactly. A prefix rule would make every
        // future /site route public by accident, and the profile-blind
        // unconditional list cannot express the profile gate at all.
        for path in [
            "/site/docs",
            "/site/docs/quickstart",
            "/site/docs/api",
            "/site/docs/clients",
            "/site/docs/models",
            "/site/docs/limits",
            "/site/docs/troubleshooting",
            // The discovery documents join the same gate, so a closed
            // profile advertises nothing it does not serve.
            "/site/robots.txt",
            "/site/sitemap.xml",
        ] {
            assert!(is_public_site_path(path), "{path} is a public path");
            assert!(
                !is_unconditionally_public(path),
                "{path} is not unconditionally public"
            );
        }
        for path in [
            "/site/models/alpha",
            "/site/models/m042-probe%20alpha",
            "/site/models/compare",
        ] {
            assert!(is_public_site_path(path), "{path} is a public path");
            assert!(
                !is_unconditionally_public(path),
                "{path} is not unconditionally public"
            );
        }
        assert!(is_public_model_page_path("/site/models/alpha"));
        assert!(!is_public_model_page_path("/site/models/compare"));
        for path in [
            "/site/docs/unknown",
            "/site/models/",
            "/site/models/a/b",
            "/site/models/compare/extra",
            "/site/modelsindex",
            "/site/models-foo",
            "/site/docs/",
            "/site/docs/quickstart/extra",
            "/site/docsindex",
            "/site/docs-api",
            // The discovery documents are exact names, not a prefix: an
            // operator cannot reach a public file through one.
            "/site/robots",
            "/site/robots.txt/extra",
            "/site/sitemap",
            "/site/sitemap.xml/extra",
        ] {
            assert!(!is_public_site_path(path), "{path} is not a public path");
        }
    }
}

#[cfg(test)]
mod overload_policy_snapshot_tests {
    use super::{backpressure_response, fairness_limited_response, policy_snapshot_error_response};
    use crate::coordinator::EndpointError;
    use crate::request::resource_budget::RawBodyBudgetRefusal;
    use crate::wire::ir::ClientSurface;
    use axum::http::{StatusCode, header::RETRY_AFTER};
    use serde_json::Value;

    async fn inspect(
        response: axum::response::Response,
    ) -> (StatusCode, axum::http::HeaderMap, Value) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("response body reads");
        let value: Value = serde_json::from_slice(&bytes).expect("response body is JSON");
        (status, headers, value)
    }

    #[tokio::test]
    async fn policy_snapshot_busy_returns_overload_with_retry_after_and_code() {
        let response = policy_snapshot_error_response(
            ClientSurface::ChatCompletions,
            EndpointError::BackendBusy,
        );
        let (status, headers, value) = inspect(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            headers
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("5")
        );
        assert_eq!(value["error"]["code"], "service_busy");
        assert_eq!(value["error"]["message"], "Service temporarily busy");
    }

    #[tokio::test]
    async fn policy_snapshot_internal_error_keeps_existing_body_and_no_retry_after() {
        let response =
            policy_snapshot_error_response(ClientSurface::ChatCompletions, EndpointError::Internal);
        let (status, headers, value) = inspect(response).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(headers.get(RETRY_AFTER).is_none());
        assert_eq!(value["error"]["message"], "Member policy unavailable");
        assert!(value["error"].get("code").is_none());
    }

    #[tokio::test]
    async fn existing_429_backpressure_and_fairness_responses_are_unchanged() {
        let backpressure =
            backpressure_response(ClientSurface::ChatCompletions, RawBodyBudgetRefusal::Global);
        let (status, headers, _value) = inspect(backpressure).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("1")
        );
        assert_eq!(
            headers.get("x-eggpool-admission-scope").unwrap(),
            "body_global"
        );

        let fairness = fairness_limited_response(ClientSurface::ChatCompletions, 3, "global");
        let (status, headers, value) = inspect(fairness).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok()),
            Some("3")
        );
        assert_eq!(headers.get("x-eggpool-admission-scope").unwrap(), "global");
        assert_eq!(value["error"]["code"], "short_window_rate_limited");
    }
}
