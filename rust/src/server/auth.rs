//! Browser login, sessions, CSRF forms, and forwarded-HTTPS validation.

use super::*;
use axum::{
    Extension, Form,
    http::{HeaderMap, HeaderValue, header},
    response::{Html, Redirect},
};
use serde::Deserialize;
use std::net::IpAddr;

#[path = "../public_geo.rs"]
pub(super) mod public_geo;

/// The member landing page. A member who signs in lands here rather than on a
/// bare password form, so the member surface is reachable without knowing a
/// URL. The path is registered next to the other `/account` routes.
pub(super) const MEMBER_LANDING_PATH: &str = "/account/landing";

#[derive(Deserialize)]
pub(super) struct LoginForm {
    username: String,
    password: String,
}

#[derive(Deserialize)]
pub(super) struct CsrfForm {
    csrf: String,
}

#[derive(Deserialize)]
pub(super) struct PasswordChangeForm {
    current_password: String,
    new_password: String,
    csrf: String,
}

pub(super) async fn login_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    if !web_auth_transport_allowed(connection, &headers, &state.server) {
        state.record_security_event(
            crate::security_events::SecurityEventCode::TransportRejected,
            crate::security_events::SecurityEventOutcome::Refused,
            crate::security_events::SecurityPrincipalKind::Anonymous,
            None,
        );
        let html = if public_member_surface(&state.server) {
            member_surface::sign_in_document(
                &state,
                "Secure sign-in required",
                &member_surface::transport_refusal_body(),
            )
            .await
        } else {
            unsafe_login_transport_html()
        };
        return sign_in_response(&state.server, StatusCode::FORBIDDEN, html);
    }
    let html = if public_member_surface(&state.server) {
        member_surface::sign_in_document(&state, "Sign in", &member_surface::sign_in_body(None))
            .await
    } else {
        login_html(None)
    };
    sign_in_response(&state.server, StatusCode::OK, html)
}

/// Whether this instance serves its member surface as part of the public
/// product.
///
/// The deployment profile decides. An operator-public instance has a public
/// surface, and a member's pages belong to it; a closed instance mounts no
/// public surface at all, so its member pages keep the console shell.
fn public_member_surface(server: &ServerState) -> bool {
    server.deployment_profile.is_operator_public()
}

/// The refusal shown when the connection is neither local nor fronted by a
/// trusted HTTPS proxy.
///
/// It names the SSH port forward and the reverse-proxy path because that text
/// is operator-facing documentation of the supported ways to reach the console,
/// not a generic error, and it never asks for a credential.
fn unsafe_login_transport_body() -> String {
    format!(
        "<p class=\"status\" role=\"alert\">{}</p>\
         <p>This connection is not local and is not protected by a trusted HTTPS proxy. EggPool did not request a username or password.</p>\
         <p>For a solo headless device, use an SSH port forward such as <code>ssh -L 11300:127.0.0.1:11300 operator@device</code> and open <code>http://127.0.0.1:11300/login</code>.</p>\
         <p>For a team server, use an operator-managed HTTPS reverse proxy or VPN.</p>",
        html_escape("Browser sign-in requires HTTPS or loopback.")
    )
}

fn unsafe_login_transport_html() -> String {
    session_document("Secure sign-in required", &unsafe_login_transport_body())
}

/// The outcome of one browser password verification.
#[derive(Debug)]
enum PasswordVerification {
    Verified(crate::identity::UserSummary),
    Rejected,
    Unavailable,
}

/// Classify a password verification result so a backend failure is not
/// reported as a wrong password and does not consume a sign-in failure.
fn classify_password_verification(
    result: Result<Option<crate::identity::UserSummary>, crate::identity::IdentityError>,
) -> PasswordVerification {
    match result {
        Ok(Some(user)) => PasswordVerification::Verified(user),
        Ok(None) | Err(crate::identity::IdentityError::InvalidUsername) => {
            PasswordVerification::Rejected
        }
        Err(_) => PasswordVerification::Unavailable,
    }
}

pub(super) async fn login_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<LoginForm>,
) -> Response {
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let secure = request_is_secure(connection, &headers, &state.server);
    if !web_auth_transport_allowed(connection, &headers, &state.server) {
        state.record_security_event(
            crate::security_events::SecurityEventCode::TransportRejected,
            crate::security_events::SecurityEventOutcome::Refused,
            crate::security_events::SecurityPrincipalKind::Anonymous,
            None,
        );
        let html = if public_member_surface(&state.server) {
            member_surface::sign_in_document(
                &state,
                "Secure sign-in required",
                &member_surface::transport_refusal_body(),
            )
            .await
        } else {
            unsafe_login_transport_html()
        };
        return sign_in_response(&state.server, StatusCode::FORBIDDEN, html);
    }
    if !same_origin(&headers, secure) {
        state.record_security_event(
            crate::security_events::SecurityEventCode::OriginRejected,
            crate::security_events::SecurityEventOutcome::Denied,
            crate::security_events::SecurityPrincipalKind::Anonymous,
            None,
        );
        return sign_in_failure(
            &state,
            StatusCode::FORBIDDEN,
            "Cross-origin sign-in is not allowed.",
        )
        .await;
    }
    let peer_ip = throttle_peer_ip(connection, &headers, &state.server);
    // The account bucket is a hard refusal consulted before the credential
    // check, so an exhausted account budget is not broken by a correct
    // password.
    let login_allowed = match state.coordination.as_ref() {
        Some(coordination) => match coordination.login_allowed(&form.username, peer_ip).await {
            Ok(allowed) => allowed,
            Err(_) => return sign_in_unavailable(&state).await,
        },
        None => crate::web_session::login_allowed(&form.username, peer_ip),
    };
    if !login_allowed {
        state.record_security_event(
            crate::security_events::SecurityEventCode::SignInThrottled,
            crate::security_events::SecurityEventOutcome::Throttled,
            crate::security_events::SecurityPrincipalKind::Anonymous,
            None,
        );
        return sign_in_failure(
            &state,
            StatusCode::TOO_MANY_REQUESTS,
            "Sign-in failed. Try again later.",
        )
        .await;
    }
    let access_state = match crate::identity::access_state(&state.database).await {
        Ok(access_state) => access_state,
        Err(_) => return sign_in_unavailable(&state).await,
    };
    if !matches!(access_state.as_str(), "admin_initialized" | "managed") {
        return no_store(
            (StatusCode::NOT_FOUND, "Browser sign-in is not enabled.").into_response(),
        );
    }

    let user = match classify_password_verification(
        crate::identity::verify_password(&state.database, &form.username, &form.password).await,
    ) {
        PasswordVerification::Verified(user) => user,
        PasswordVerification::Unavailable => return sign_in_unavailable(&state).await,
        PasswordVerification::Rejected => {
            if let Some(coordination) = state.coordination.as_ref() {
                if coordination
                    .record_login_failure(&form.username, peer_ip)
                    .await
                    .is_err()
                {
                    return sign_in_unavailable(&state).await;
                }
            } else {
                crate::web_session::record_login_failure(&form.username, peer_ip);
            }
            state.record_security_event(
                crate::security_events::SecurityEventCode::SignInFailed,
                crate::security_events::SecurityEventOutcome::Refused,
                crate::security_events::SecurityPrincipalKind::Anonymous,
                None,
            );
            return sign_in_failure(
                &state,
                StatusCode::UNAUTHORIZED,
                "Invalid username or password.",
            )
            .await;
        }
    };
    // A successful credential check clears the account's failure bucket, so a
    // run of failures that does not end in a successful sign-in is what
    // consumes the account's budget. The per-peer bucket is deliberately left
    // alone: clearing it would let any valid account reset an address's
    // cross-account failure budget and multiply that address's brute-force
    // throughput without bound.
    if let Some(coordination) = state.coordination.as_ref() {
        if coordination
            .clear_login_failures(&form.username)
            .await
            .is_err()
        {
            return sign_in_unavailable(&state).await;
        }
    } else {
        crate::web_session::clear_login_failures(&form.username);
    }
    let session = match crate::web_session::issue(&state.database, &user.id).await {
        Ok(session) => session,
        Err(_) => return sign_in_unavailable(&state).await,
    };
    state.record_security_event(
        crate::security_events::SecurityEventCode::SignInSucceeded,
        crate::security_events::SecurityEventOutcome::Success,
        crate::security_events::SecurityPrincipalKind::BrowserSession,
        Some(&user.id),
    );
    let mut response = no_store(
        Redirect::to(if user.must_change_password {
            "/account?password=required"
        } else if user.role == "admin" {
            "/account"
        } else {
            MEMBER_LANDING_PATH
        })
        .into_response(),
    );
    set_cookie(
        &mut response,
        crate::web_session::session_set_cookie(&session.session_token, secure),
    );
    set_cookie(
        &mut response,
        crate::web_session::csrf_set_cookie(&session.csrf_token, secure),
    );
    response
}

/// The member landing page: where a member lands after a successful sign-in.
///
/// It links only the member destinations and exposes no administrative route
/// and no administrative datum.
pub(super) async fn member_landing_page(
    State(state): State<AppState>,
    Extension(principal): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !member_surface::public_member_page(&state, &principal.role) {
        return session_html_response(StatusCode::OK, member_landing_html(&principal.username));
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&principal, token))
        .unwrap_or_default();
    let models = member_model_count(&state, &principal.user_id).await;
    let credentials =
        match crate::identity::list_user_credentials(&state.database, &principal.user_id).await {
            Ok(credentials) => credentials,
            Err(_) => {
                return member_error_response(
                    &state,
                    &principal,
                    &csrf,
                    "Account details unavailable.",
                )
                .await;
            }
        };
    let budgets = crate::user_budget::UserBudgetService::new(state.database.clone());
    let usage = match budgets
        .usage(
            &principal.user_id,
            "0000-01-01",
            crate::user_budget::USAGE_ROW_CAP as u16,
        )
        .await
    {
        Ok(usage) => usage,
        Err(_) => {
            return member_error_response(&state, &principal, &csrf, "Usage unavailable.").await;
        }
    };
    let allowance = match budgets.current_allowance(&principal.user_id).await {
        Ok(allowance) => allowance,
        Err(_) => {
            return member_error_response(&state, &principal, &csrf, "Usage unavailable.").await;
        }
    };
    let body = member_surface::overview_body(
        &principal.username,
        models,
        credentials.len(),
        &usage,
        &allowance,
    );
    let page = member_surface::MemberPage {
        title: "Your account",
        description: "Your own models, credentials, usage, and remaining allowance.",
        body,
        active: "overview",
        csrf: &csrf,
        username: &principal.username,
    };
    public_session_html_response(
        StatusCode::OK,
        member_surface::member_document(&state, &page).await,
    )
}

/// How many models the member's own profile permits.
///
/// A member whose instance runs no model policy has no figure rather than a
/// zero: the models page is where the instance's reason is stated.
async fn member_model_count(state: &AppState, user_id: &str) -> Option<usize> {
    let lease = state.runtime.acquire().await.ok()?;
    let inference = lease.generation().inference();
    let policy = inference.model_policy_service()?;
    let snapshot = policy.snapshot(user_id).await.ok()?;
    let routing_policy = inference.routing_policy_snapshot().await.ok()?;
    Some(
        inference
            .authorized_discovery_model_ids_with(&routing_policy, &snapshot)
            .len(),
    )
}

/// The member surface's error document.
///
/// A read that fails fails the page. It never renders a page that states a
/// figure the instance could not read.
async fn member_error_response(
    state: &AppState,
    principal: &crate::web_session::Principal,
    csrf: &str,
    message: &str,
) -> Response {
    let page = member_surface::MemberPage {
        title: "Unavailable",
        description: "This page could not be read.",
        body: member_surface::member_error_body(message),
        active: "",
        csrf,
        username: &principal.username,
    };
    public_session_html_response(
        StatusCode::SERVICE_UNAVAILABLE,
        member_surface::member_document(state, &page).await,
    )
}

pub(super) fn member_landing_html(username: &str) -> String {
    let username = html_escape(username);
    session_document(
        "Your account",
        &format!(
            "<p>Signed in as {username}.</p>\
             <div class=\"cards\">\
             <div class=\"card\"><h3>My account</h3><p class=\"sub\">Your personal details and personal credentials. Budget is on <a href=\"/usage\">Usage</a>.</p><p><a href=\"/my-account\">Open my account</a></p></div>\
             <div class=\"card\"><h3>My models</h3><p class=\"sub\">The models your profile permits.</p><p><a href=\"/my-account/models\">Open my models</a></p></div>\
             <div class=\"card\"><h3>Usage</h3><p class=\"sub\">Your own request and token usage.</p><p><a href=\"/usage\">Open usage</a></p></div>\
             </div>"
        ),
    )
}

/// The refusal a non-administrator receives for an administrative path.
///
/// It keeps the status code and the message, and it points at the member
/// surface the principal does have instead of leaving a bare text body.
pub(super) fn member_refusal_html() -> String {
    session_document(
        "Administrator access required",
        &format!(
            "<p class=\"status\" role=\"alert\">{}</p>\
             <p>Your account does not have access to the administrator console.</p>\
             <p><a href=\"{MEMBER_LANDING_PATH}\">Continue to your account</a></p>",
            html_escape("Administrator access required.")
        ),
    )
}

/// The refusal a non-administrator receives for an administrative path.
///
/// On an operator-public instance the refusal is part of the public product,
/// so it carries the brand and a route back to the member's own surface.
pub(super) async fn member_refusal_response(
    state: &AppState,
    principal: &crate::web_session::Principal,
    headers: &HeaderMap,
) -> Response {
    if !member_surface::public_member_page(state, &principal.role) {
        return session_html_response(StatusCode::FORBIDDEN, member_refusal_html());
    }
    let csrf = crate::web_session::csrf_cookie_value(headers)
        .filter(|token| crate::web_session::verify_csrf(principal, token))
        .unwrap_or_default();
    let page = member_surface::MemberPage {
        title: "Administrator access required",
        description: "Your account does not have access to the administrator console.",
        body: member_surface::admin_refusal_body(),
        active: "",
        csrf: &csrf,
        username: &principal.username,
    };
    public_session_html_response(
        StatusCode::FORBIDDEN,
        member_surface::member_document(state, &page).await,
    )
}

pub(super) async fn account_page(
    State(state): State<AppState>,
    Extension(principal): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&principal, token));
    let csrf = csrf.unwrap_or_default();
    if !member_surface::public_member_page(&state, &principal.role) {
        return session_html_response(
            StatusCode::OK,
            account_document(
                &state.server,
                &principal.username,
                principal.must_change_password,
                &csrf,
                principal.role == "admin",
            ),
        );
    }
    let body = member_surface::password_body(&csrf, principal.must_change_password);
    let page = member_surface::MemberPage {
        title: "Password",
        description: "Change the password you use to sign in to this instance.",
        body,
        active: "password",
        csrf: &csrf,
        username: &principal.username,
    };
    public_session_html_response(
        StatusCode::OK,
        member_surface::member_document(&state, &page).await,
    )
}

/// The account document for the signed-in principal.
///
/// An administrator gets the console shell with the configured dashboard
/// theme, so the account page carries the same topbar and navigation as the
/// rest of the console. A non-administrator keeps the bare session document;
/// the public member surface is a separate branch and never reaches here.
fn account_document(
    server: &ServerState,
    username: &str,
    forced: bool,
    csrf: &str,
    admin: bool,
) -> String {
    let body = account_html(username, forced, csrf, admin);
    if admin {
        super::dashboard::dashboard_standalone_page("Account", "", &server.dashboard_theme, &body)
    } else {
        session_document("Account", &body)
    }
}

/// The account page body.
///
/// An administrator is pointed back at the dashboard overview; a member is
/// pointed at the member surface, so a signed-in member always has a way
/// onward that does not require knowing a URL. The password form states the
/// existing 12-character minimum beside the new-password field, and the two
/// forms share the console's form-field and form-stack layout.
fn account_html(username: &str, forced: bool, csrf: &str, admin: bool) -> String {
    let username = html_escape(username);
    let notice = if forced {
        "<p>Change your password to continue.</p>"
    } else {
        ""
    };
    let navigation = if admin {
        "<p><a href=\"/\">Dashboard overview</a></p>"
    } else {
        "<p><a href=\"/my-account\">My account</a> &middot; <a href=\"/my-account/models\">My models</a> &middot; <a href=\"/usage\">Usage</a></p>"
    };
    format!(
        r#"<p>Signed in as {username}.</p>{notice}{navigation}<div class="form-stack"><form method="post" action="/account/password"><div class="form-field"><label for="current_password">Current password</label><input type="password" id="current_password" name="current_password" autocomplete="current-password" required></div><div class="form-field"><label for="new_password">New password</label><input type="password" id="new_password" name="new_password" autocomplete="new-password" minlength="12" maxlength="1024" required aria-describedby="new_password_help"><p class="field-help" id="new_password_help">Use at least 12 characters.</p></div><input type="hidden" name="csrf" value="{csrf}"><button type="submit">Change password</button></form><form method="post" action="/logout"><input type="hidden" name="csrf" value="{csrf}"><button type="submit">Log out</button></form></div>"#
    )
}

pub(super) async fn password_change(
    State(state): State<AppState>,
    Extension(principal): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<PasswordChangeForm>,
) -> Response {
    if !crate::web_session::verify_csrf(&principal, &form.csrf)
        || !crate::web_session::csrf_cookie_value(&headers)
            .is_some_and(|cookie| crate::web_session::verify_csrf(&principal, &cookie))
    {
        state.record_security_event(
            crate::security_events::SecurityEventCode::CsrfRejected,
            crate::security_events::SecurityEventOutcome::Denied,
            crate::security_events::SecurityPrincipalKind::BrowserSession,
            Some(&principal.user_id),
        );
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    match classify_password_verification(
        crate::identity::verify_password(
            &state.database,
            &principal.username,
            &form.current_password,
        )
        .await,
    ) {
        PasswordVerification::Verified(user) if user.id == principal.user_id => {}
        PasswordVerification::Verified(_) | PasswordVerification::Rejected => {
            return session_html_response(
                StatusCode::BAD_REQUEST,
                account_error_html("Current password is incorrect."),
            );
        }
        PasswordVerification::Unavailable => return unavailable(),
    }
    match crate::identity::reset_password_from_browser(
        &state.database,
        &principal,
        &form.new_password,
    )
    .await
    {
        Ok(()) => {
            let mut response = Redirect::to("/login").into_response();
            clear_auth_cookies(
                &mut response,
                request_is_secure(
                    peer.as_ref().map(|extension| &extension.0.0),
                    &headers,
                    &state.server,
                ),
            );
            response
        }
        Err(crate::identity::IdentityError::InvalidPassword) => session_html_response(
            StatusCode::BAD_REQUEST,
            account_error_html("New password must be 12 to 1024 bytes."),
        ),
        Err(_) => unavailable(),
    }
}

pub(super) async fn logout_submit(
    State(state): State<AppState>,
    Extension(principal): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<CsrfForm>,
) -> Response {
    if !crate::web_session::verify_csrf(&principal, &form.csrf)
        || !crate::web_session::csrf_cookie_value(&headers)
            .is_some_and(|cookie| crate::web_session::verify_csrf(&principal, &cookie))
    {
        state.record_security_event(
            crate::security_events::SecurityEventCode::CsrfRejected,
            crate::security_events::SecurityEventOutcome::Denied,
            crate::security_events::SecurityPrincipalKind::BrowserSession,
            Some(&principal.user_id),
        );
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if let Some(token) = crate::web_session::session_cookie_value(&headers)
        && crate::web_session::revoke(&state.database, &token)
            .await
            .is_err()
    {
        return unavailable();
    }
    let secure = request_is_secure(
        peer.as_ref().map(|extension| &extension.0.0),
        &headers,
        &state.server,
    );
    let mut response = Redirect::to("/login").into_response();
    clear_auth_cookies(&mut response, secure);
    response
}

pub(super) fn request_is_secure(
    connection: Option<&eggserve_primitives::connection_info::ConnectionInfo>,
    headers: &HeaderMap,
    server: &ServerState,
) -> bool {
    connection.is_some_and(|connection| {
        connection.scheme == eggserve_primitives::connection_info::Scheme::Https
    }) || forwarded_https(connection, headers, server)
}

pub(super) fn web_auth_transport_allowed(
    connection: Option<&eggserve_primitives::connection_info::ConnectionInfo>,
    headers: &HeaderMap,
    server: &ServerState,
) -> bool {
    if request_is_secure(connection, headers, server) || server.allow_insecure_web_auth {
        return true;
    }
    connection
        .and_then(|connection| connection.remote_addr)
        .is_some_and(|address| public_geo::canonical_ip(address.ip()).is_loopback())
}

fn forwarded_https(
    connection: Option<&eggserve_primitives::connection_info::ConnectionInfo>,
    headers: &HeaderMap,
    server: &ServerState,
) -> bool {
    let Some(peer) = connection
        .and_then(|connection| connection.remote_addr)
        .map(|address| address.ip())
    else {
        return false;
    };
    if !trusted_proxy(peer, server) {
        return false;
    }
    let mut values = headers.get_all("x-forwarded-proto").iter();
    let Some(value) = values.next().and_then(|value| value.to_str().ok()) else {
        return false;
    };
    values.next().is_none() && value.trim().eq_ignore_ascii_case("https")
}

pub(super) fn throttle_peer_ip(
    connection: Option<&eggserve_primitives::connection_info::ConnectionInfo>,
    headers: &HeaderMap,
    server: &ServerState,
) -> Option<IpAddr> {
    trusted_client_ip(connection, headers, server)
}

/// Resolve the client address using the throttle's trusted-proxy rule.
///
/// A forwarded address is considered only for a socket peer that is one of
/// the configured literal trusted proxies. Ambiguous or invalid forwarding
/// falls back to the peer, matching the existing throttle behavior.
pub(super) fn trusted_client_ip(
    connection: Option<&eggserve_primitives::connection_info::ConnectionInfo>,
    headers: &HeaderMap,
    server: &ServerState,
) -> Option<IpAddr> {
    let peer = public_geo::canonical_ip(
        connection
            .and_then(|connection| connection.remote_addr)
            .map(|address| address.ip())?,
    );
    if !trusted_proxy(peer, server) {
        return Some(peer);
    }
    let mut values = headers.get_all("x-forwarded-for").iter();
    let Some(value) = values.next().and_then(|value| value.to_str().ok()) else {
        return Some(peer);
    };
    if values.next().is_some() {
        return Some(peer);
    }
    Some(
        value
            .trim()
            .parse::<IpAddr>()
            .map(public_geo::canonical_ip)
            .unwrap_or(peer),
    )
}

pub(super) fn request_country(
    connection: Option<&eggserve_primitives::connection_info::ConnectionInfo>,
    headers: &HeaderMap,
    server: &ServerState,
) -> Option<&'static str> {
    trusted_client_ip(connection, headers, server).and_then(public_geo::country_for)
}

fn trusted_proxy(peer: IpAddr, server: &ServerState) -> bool {
    let peer = public_geo::canonical_ip(peer);
    server.trusted_proxy_ips.iter().any(|proxy| {
        proxy
            .parse::<IpAddr>()
            .ok()
            .is_some_and(|proxy| public_geo::canonical_ip(proxy) == peer)
    })
}

pub(super) fn same_origin(headers: &HeaderMap, secure: bool) -> bool {
    let mut host_values = headers.get_all(header::HOST).iter();
    let Some(host) = host_values.next().and_then(|value| value.to_str().ok()) else {
        return false;
    };
    if host_values.next().is_some() {
        return false;
    }
    let expected_scheme = if secure { "https" } else { "http" };
    let Ok(expected_authority) = host.parse::<http::uri::Authority>() else {
        return false;
    };
    // A same-origin browser form POST carries `Origin` and `Referer` together, so
    // every provenance header that is present has to agree. Requiring exactly one
    // of them rejected real browsers while still accepting a bare `Referer`.
    let mut seen = false;
    for name in [header::ORIGIN, header::REFERER] {
        let referer = name == header::REFERER;
        let mut values = headers.get_all(&name).iter();
        let Some(first) = values.next() else { continue };
        seen = true;
        // A duplicated header is ambiguous provenance; fail closed rather than
        // silently preferring one of the values.
        if values.next().is_some() {
            return false;
        }
        let Ok(value) = first.to_str() else {
            return false;
        };
        let allowed = if referer {
            referer_authority(value)
        } else {
            origin_authority(value)
        };
        let Some((scheme, authority)) = allowed else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case(expected_scheme) {
            return false;
        }
        let Ok(provenance_authority) = authority.parse::<http::uri::Authority>() else {
            return false;
        };
        if !expected_authority
            .host()
            .eq_ignore_ascii_case(provenance_authority.host())
            || effective_port(expected_authority.port_u16(), expected_scheme)
                != effective_port(provenance_authority.port_u16(), expected_scheme)
        {
            return false;
        }
    }
    seen
}

fn origin_authority(value: &str) -> Option<(&str, &str)> {
    let (scheme, remainder) = value.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let authority = remainder.split(['/', '?', '#']).next()?;
    if authority.is_empty()
        || authority.contains('@')
        || remainder[authority.len()..].contains(['?', '#'])
    {
        return None;
    }
    Some((scheme, authority))
}

/// Split a `Referer`, which unlike `Origin` may carry an ordinary path, query,
/// or fragment, into the scheme and authority that matter for the same-origin
/// comparison.
fn referer_authority(value: &str) -> Option<(&str, &str)> {
    let (scheme, remainder) = value.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let authority = remainder.split(['/', '?', '#']).next()?;
    // Userinfo would let `https://expected.test@attacker.test` read as the
    // expected host, so ambiguous provenance is rejected outright.
    if authority.is_empty() || authority.contains('@') || remainder.contains("://") {
        return None;
    }
    Some((scheme, authority))
}

fn effective_port(port: Option<u16>, scheme: &str) -> Option<u16> {
    port.or(match scheme {
        "https" => Some(443),
        "http" => Some(80),
        _ => None,
    })
}

fn set_cookie(response: &mut Response, value: String) {
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

fn clear_auth_cookies(response: &mut Response, secure: bool) {
    for value in crate::web_session::clear_cookies(secure) {
        set_cookie(response, value);
    }
}

/// The one document shell for the browser-session surfaces.
///
/// The sign-in page, the account page, the account-error page, the transport
/// refusal, the member landing page, and the member refusal all render
/// through it, so an operator meets one product surface instead of an
/// unstyled fragment.
///
/// `dashboard.css` declares no custom properties of its own, so the complete
/// variable set comes from `/static/theme.css`. The theme link carries no
/// query parameter and the route's default theme applies; the sign-in surface
/// has no operator-selected theme because the theme travels in the query
/// string of the dashboard navigation rather than being stored. Both static
/// routes are registered unconditionally, so the stylesheets resolve whether
/// or not the dashboard is enabled.
///
/// The document references no custom property of its own, so it never depends
/// on an unresolved `var(`.
pub(super) fn session_document(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title}</title><link rel=\"stylesheet\" href=\"/static/dashboard.css\"><link rel=\"stylesheet\" href=\"/static/theme.css\"></head><body><main class=\"panel\"><div class=\"panel-header\"><h2>{title}</h2></div>{body}</main></body></html>",
        title = html_escape(title)
    )
}

/// The sign-in document, with an optional operator-facing alert.
fn login_html(message: Option<&str>) -> String {
    let message = message.map_or(String::new(), |message| {
        format!(
            "<p class=\"status\" role=\"alert\">{}</p>",
            html_escape(message)
        )
    });
    session_document(
        "Sign in",
        &format!(
            "{message}\
             <form class=\"signin-form\" method=\"post\" action=\"/login\">\
             <label>Username <input name=\"username\" autocomplete=\"username\" required></label>\
             <label>Password <input type=\"password\" name=\"password\" autocomplete=\"current-password\" required></label>\
             <button type=\"submit\">Sign in</button></form>"
        ),
    )
}

/// The account-error document.
fn account_error_html(message: &str) -> String {
    session_document(
        "Account",
        &format!(
            "<p class=\"status\" role=\"alert\">{}</p>\
             <p><a href=\"/account\">Return to account</a></p>",
            html_escape(message)
        ),
    )
}

/// One presentation for every sign-in failure.
async fn sign_in_failure(state: &AppState, status: StatusCode, message: &str) -> Response {
    let html = if public_member_surface(&state.server) {
        member_surface::sign_in_document(
            state,
            "Sign in",
            &member_surface::sign_in_body(Some(message)),
        )
        .await
    } else {
        sign_in_failure_html(message)
    };
    sign_in_response(&state.server, status, html)
}

/// The document every sign-in failure renders: the shared document with a
/// `role="alert"` message.
fn sign_in_failure_html(message: &str) -> String {
    login_html(Some(message))
}

/// A sign-in response. `/login` is an unconditionally public path, so the
/// middleware returns before it applies the `no-store` header that every
/// session-authenticated response carries. The sign-in surface must set the
/// header itself.
///
/// The sign-in page is the public product's front door on an operator-public
/// instance, and it is script-free, so it is served under the public content
/// security policy there: the browser refuses to run a script on it even if
/// one were introduced by mistake. A closed instance keeps the console's own
/// policy, because the console's document loads the console's own stylesheet
/// and script.
fn sign_in_response(server: &ServerState, status: StatusCode, html: String) -> Response {
    if public_member_surface(server) {
        return public_session_html_response(status, html);
    }
    session_html_response(status, html)
}

pub(super) fn session_html_response(status: StatusCode, html: String) -> Response {
    let mut response = (status, Html(html)).into_response();
    super::dashboard::apply_html_security_headers(&mut response);
    no_store(response)
}

/// A session page of the public member surface.
///
/// The member surface carries no client program, so it is served under the
/// public content security policy: the browser refuses to run a script on
/// it even if one were introduced by mistake.
pub(super) fn public_session_html_response(status: StatusCode, html: String) -> Response {
    let mut response = (status, Html(html)).into_response();
    super::dashboard::apply_public_html_security_headers(&mut response);
    no_store(response)
}

/// Send an unauthenticated browser to the existing sign-in page.
///
/// The redirect carries no password form. `/login` still refuses the form on
/// a connection that is neither loopback nor trusted HTTPS.
pub(super) fn sign_in_handoff_response() -> Response {
    no_store(Redirect::to("/login").into_response())
}

async fn sign_in_unavailable(state: &AppState) -> Response {
    sign_in_failure(
        state,
        StatusCode::SERVICE_UNAVAILABLE,
        "Authentication service unavailable.",
    )
    .await
}

fn no_store(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, max-age=0"),
    );
    response
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "Authentication service unavailable.",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server() -> ServerState {
        test_server_with_profile(DeploymentProfile::Local)
    }

    fn test_server_with_profile(deployment_profile: DeploymentProfile) -> ServerState {
        ServerState {
            api_key: None,
            deployment_profile,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: false,
            dashboard_theme: "default".to_owned(),
            dashboard_refresh_interval_s: 60,
            configured_server_threads: 1,
            database_path: ":memory:".to_owned(),
            trusted_proxy_ips: vec!["192.0.2.10".to_owned()],
            allow_insecure_web_auth: false,
            started_at: Instant::now(),
            self_service: None,
            registration_enabled: false,
            invitations_enabled: false,
            public_origin: None,
        }
    }

    #[test]
    fn both_browser_cookies_are_http_only_lax_and_root_scoped() {
        let session = crate::web_session::session_set_cookie("session-value", false);
        assert!(
            session.starts_with(
                "eggpool_session=session-value; Path=/; HttpOnly; SameSite=Lax; Max-Age=604800"
            ),
            "{session}"
        );
        assert!(!session.contains("Secure"), "{session}");

        let csrf = crate::web_session::csrf_set_cookie("csrf-value", false);
        assert!(
            csrf.starts_with(
                "eggpool_csrf=csrf-value; Path=/; HttpOnly; SameSite=Lax; Max-Age=604800"
            ),
            "{csrf}"
        );
        assert!(!csrf.contains("Secure"), "{csrf}");

        let secure_session = crate::web_session::session_set_cookie("session-value", true);
        assert!(secure_session.ends_with("; Secure"), "{secure_session}");
        let secure_csrf = crate::web_session::csrf_set_cookie("csrf-value", true);
        assert!(secure_csrf.ends_with("; Secure"), "{secure_csrf}");
    }

    #[test]
    fn signing_out_clears_both_cookies_with_the_attributes_they_were_set_with() {
        let cleared = crate::web_session::clear_cookies(false);
        assert!(
            cleared[0].starts_with("eggpool_session=;"),
            "{}",
            cleared[0]
        );
        assert!(cleared[1].starts_with("eggpool_csrf=;"), "{}", cleared[1]);
        for value in cleared {
            assert!(
                value.contains("Path=/; HttpOnly; SameSite=Lax; Max-Age=0"),
                "{value}"
            );
        }
    }

    #[test]
    fn every_session_document_links_both_stylesheets_and_declares_the_viewport() {
        for html in [
            login_html(None),
            login_html(Some("Invalid username or password.")),
            account_error_html("Current password is incorrect."),
            unsafe_login_transport_html(),
            member_landing_html("member"),
            member_refusal_html(),
        ] {
            assert!(html.starts_with("<!doctype html>"), "{html}");
            assert!(html.contains("<html lang=\"en\">"), "{html}");
            assert!(html.contains("<meta charset=\"utf-8\">"), "{html}");
            assert!(
                html.contains(
                    "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">"
                ),
                "{html}"
            );
            assert!(html.contains("<title>"), "{html}");
            assert!(
                html.contains("<link rel=\"stylesheet\" href=\"/static/dashboard.css\">"),
                "{html}"
            );
            assert!(
                html.contains("<link rel=\"stylesheet\" href=\"/static/theme.css\">"),
                "{html}"
            );
            assert!(html.contains("class=\"panel\""), "{html}");
            // The sign-in surface never depends on a custom property of its
            // own, so it never renders an unresolved `var(`.
            assert!(!html.contains("var("), "{html}");
        }
    }

    #[test]
    fn the_sign_in_form_keeps_its_fields_and_autocomplete_attributes() {
        let html = login_html(None);
        assert!(html.contains("action=\"/login\""), "{html}");
        assert!(html.contains("name=\"username\""), "{html}");
        assert!(html.contains("autocomplete=\"username\""), "{html}");
        assert!(html.contains("name=\"password\""), "{html}");
        assert!(html.contains("autocomplete=\"current-password\""), "{html}");
    }

    #[test]
    fn the_account_page_keeps_its_password_bounds_and_form_actions() {
        let html = account_html("member", false, "", false);
        assert!(html.contains("action=\"/account/password\""), "{html}");
        assert!(html.contains("action=\"/logout\""), "{html}");
        assert!(html.contains("autocomplete=\"current-password\""), "{html}");
        assert!(
            html.contains("autocomplete=\"new-password\" minlength=\"12\" maxlength=\"1024\""),
            "{html}"
        );
    }

    #[test]
    fn the_account_page_points_each_role_at_its_own_surface() {
        let member = account_html("member", false, "", false);
        assert!(member.contains("href=\"/my-account\""), "{member}");
        assert!(member.contains("href=\"/my-account/models\""), "{member}");
        assert!(member.contains("href=\"/usage\""), "{member}");
        assert!(!member.contains("href=\"/\""), "{member}");

        let admin = account_html("admin", false, "", true);
        assert!(admin.contains("href=\"/\""), "{admin}");
    }

    #[test]
    fn the_admin_account_page_adopts_the_console_shell() {
        let server = test_server();
        let admin = account_document(&server, "admin", false, "csrf", true);
        assert!(admin.contains("<header class=\"topbar\">"), "{admin}");
        assert!(admin.contains("<nav class=\"topnav\">"), "{admin}");
        assert!(
            admin.contains("<link rel=\"stylesheet\" href=\"/static/dashboard.css\">"),
            "{admin}"
        );
        assert!(admin.contains("/static/theme.css?theme="), "{admin}");
        assert!(admin.contains("<div class=\"form-field\">"), "{admin}");
        assert!(admin.contains("<div class=\"form-stack\">"), "{admin}");
        assert!(
            admin.contains(
                "<p class=\"field-help\" id=\"new_password_help\">Use at least 12 characters.</p>"
            ),
            "{admin}"
        );
        assert!(
            admin.contains("aria-describedby=\"new_password_help\""),
            "{admin}"
        );
        assert!(admin.contains("action=\"/account/password\""), "{admin}");
        assert!(admin.contains("action=\"/logout\""), "{admin}");
        assert!(
            admin.contains("href=\"/\">Dashboard overview</a>"),
            "{admin}"
        );
        assert!(!admin.contains("confirm_password"), "{admin}");
        assert!(
            !admin.contains("type=\"password\" name=\"confirm"),
            "{admin}"
        );
        // The account body adds no script of its own; the one script is the
        // console shell's deferred dashboard script, as on every console page.
        let body = account_html("admin", false, "csrf", true);
        assert!(!body.contains("<script"), "{body}");
        assert_eq!(admin.matches("<script").count(), 1, "{admin}");
        assert!(
            admin.contains("<script defer src=\"/static/dashboard.js\"></script>"),
            "{admin}"
        );
        // The configured theme travels into the theme stylesheet link.
        let mut nord = test_server();
        nord.dashboard_theme = "Nord".to_owned();
        let themed = account_document(&nord, "admin", false, "csrf", true);
        assert!(themed.contains("/static/theme.css?theme=Nord"), "{themed}");
    }

    #[test]
    fn the_non_admin_account_page_keeps_its_document() {
        let server = test_server();
        let member = account_document(&server, "member", false, "csrf", false);
        assert!(member.starts_with("<!doctype html>"), "{member}");
        assert!(member.contains("<main class=\"panel\">"), "{member}");
        assert!(!member.contains("class=\"topbar\""), "{member}");
        assert!(!member.contains("class=\"topnav-menu\""), "{member}");
        assert!(member.contains("href=\"/my-account\""), "{member}");
        assert!(!member.contains("href=\"/\""), "{member}");
    }

    #[test]
    fn the_transport_refusal_names_the_supported_paths() {
        let html = unsafe_login_transport_html();
        assert!(
            html.contains("ssh -L 11300:127.0.0.1:11300 operator@device"),
            "{html}"
        );
        assert!(html.contains("http://127.0.0.1:11300/login"), "{html}");
        assert!(html.contains("HTTPS reverse proxy or VPN"), "{html}");
        assert!(html.contains("role=\"alert\""), "{html}");
        // The refusal never asks for a credential.
        assert!(!html.contains("type=\"password\""), "{html}");
        assert!(!html.contains("name=\"username\""), "{html}");
    }

    #[test]
    fn every_sign_in_failure_is_an_html_alert_that_is_not_cacheable() {
        for html in [
            sign_in_failure_html("Cross-origin sign-in is not allowed."),
            sign_in_failure_html("Sign-in failed. Try again later."),
            sign_in_failure_html("Authentication service unavailable."),
            unsafe_login_transport_html(),
        ] {
            assert!(html.contains("role=\"alert\""), "{html}");
            let response = sign_in_response(&test_server(), StatusCode::FORBIDDEN, html);
            assert_eq!(
                response
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok()),
                Some("text/html; charset=utf-8")
            );
            assert_eq!(
                response
                    .headers()
                    .get(header::CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("no-store, max-age=0")
            );
            assert_html_security_headers(&response);
        }
    }

    #[test]
    fn the_public_sign_in_page_carries_the_public_content_security_policy() {
        // The public sign-in page is script-free, so it is served under the
        // public policy: the browser refuses to run a script on it even if
        // one were introduced by mistake.
        let server = test_server_with_profile(DeploymentProfile::PublicInvited);
        let response = sign_in_response(&server, StatusCode::OK, "<html></html>".to_owned());
        assert_eq!(
            response
                .headers()
                .get("content-security-policy")
                .and_then(|value| value.to_str().ok()),
            Some(
                "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
            )
        );
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store, max-age=0")
        );
    }

    #[test]
    fn every_session_html_variant_uses_shared_security_headers_and_no_store() {
        for html in [
            member_landing_html("member"),
            account_html("member", false, "csrf", false),
            account_error_html("Password update refused."),
            member_refusal_html(),
        ] {
            let response = session_html_response(StatusCode::OK, html);
            assert_html_security_headers(&response);
            assert_eq!(
                response
                    .headers()
                    .get(header::CACHE_CONTROL)
                    .and_then(|value| value.to_str().ok()),
                Some("no-store, max-age=0")
            );
        }
    }

    fn assert_html_security_headers(response: &Response) {
        for (name, expected) in [
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "same-origin"),
            ("x-frame-options", "DENY"),
            (
                "content-security-policy",
                "frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
            ),
        ] {
            assert_eq!(
                response
                    .headers()
                    .get(name)
                    .and_then(|value| value.to_str().ok()),
                Some(expected),
                "{name}"
            );
        }
    }

    #[test]
    fn the_member_landing_page_links_only_the_member_surface() {
        let html = member_landing_html("member");
        assert!(html.contains("href=\"/my-account\""), "{html}");
        assert!(html.contains("href=\"/my-account/models\""), "{html}");
        assert!(html.contains("href=\"/usage\""), "{html}");
        // No administrative route and no administrative datum.
        for administrative in [
            "href=\"/users\"",
            "href=\"/profiles\"",
            "href=\"/admin/",
            "href=\"/accounts\"",
        ] {
            assert!(!html.contains(administrative), "{administrative}: {html}");
        }
    }

    #[test]
    fn the_member_refusal_keeps_its_message_and_points_at_the_member_surface() {
        let html = member_refusal_html();
        assert!(html.contains("Administrator access required."), "{html}");
        assert!(html.contains("role=\"alert\""), "{html}");
        assert!(html.contains("href=\"/account/landing\""), "{html}");
    }

    #[test]
    fn login_get_never_solicits_credentials_on_untrusted_remote_http() {
        let server = test_server();
        let connection = eggserve_primitives::connection_info::ConnectionInfo::new(
            None,
            Some("198.51.100.20:443".parse().expect("peer address")),
            eggserve_primitives::connection_info::Scheme::Http,
            None,
        );
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("trusted.example"));
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(!web_auth_transport_allowed(
            Some(&connection),
            &headers,
            &server
        ));
        let refusal = unsafe_login_transport_body();
        assert!(!refusal.contains("type=\"password\""));
        assert!(!refusal.contains("name=\"username\""));
        assert!(refusal.contains("ssh -L 11300:127.0.0.1:11300"));
    }

    #[test]
    fn login_get_fails_closed_for_missing_peer_and_ambiguous_proxy_scheme() {
        let server = test_server();
        assert!(!web_auth_transport_allowed(
            None,
            &HeaderMap::new(),
            &server
        ));
        assert!(!unsafe_login_transport_body().contains("type=\"password\""));

        let proxy = eggserve_primitives::connection_info::ConnectionInfo::new(
            None,
            Some("192.0.2.10:443".parse().expect("proxy peer")),
            eggserve_primitives::connection_info::Scheme::Http,
            None,
        );
        let mut headers = HeaderMap::new();
        headers.append("x-forwarded-proto", HeaderValue::from_static("https"));
        headers.append("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(!web_auth_transport_allowed(Some(&proxy), &headers, &server));
        assert!(!unsafe_login_transport_body().contains("type=\"password\""));

        headers.clear();
        headers.insert(
            "x-forwarded-proto",
            HeaderValue::from_bytes(b"https\xff").expect("opaque header value"),
        );
        assert!(!web_auth_transport_allowed(Some(&proxy), &headers, &server));
        assert!(!unsafe_login_transport_body().contains("type=\"password\""));
    }

    #[test]
    fn login_get_shows_credentials_only_on_loopback_or_trusted_https_proxy() {
        let server = test_server();
        let make_connection = |peer: &str| {
            eggserve_primitives::connection_info::ConnectionInfo::new(
                None,
                Some(peer.parse().expect("peer address")),
                eggserve_primitives::connection_info::Scheme::Http,
                None,
            )
        };
        let loopback = make_connection("127.0.0.1:3000");
        assert!(web_auth_transport_allowed(
            Some(&loopback),
            &HeaderMap::new(),
            &server
        ));
        assert!(login_html(None).contains("type=\"password\""));
        let mapped_loopback = make_connection("[::ffff:127.0.0.1]:3000");
        assert!(
            web_auth_transport_allowed(Some(&mapped_loopback), &HeaderMap::new(), &server),
            "an IPv4-mapped loopback peer on a dual-stack listener is loopback"
        );
        let remote = make_connection("192.0.2.10:443");
        assert!(
            !web_auth_transport_allowed(Some(&remote), &HeaderMap::new(), &server),
            "a remote plaintext peer stays refused without a trusted proxy"
        );

        let proxy = make_connection("192.0.2.10:443");
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(web_auth_transport_allowed(Some(&proxy), &headers, &server));
        assert!(login_html(None).contains("type=\"password\""));
    }

    #[test]
    fn same_origin_requires_matching_authority_and_scheme() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("example.test"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://example.test"),
        );
        assert!(same_origin(&headers, true));
        assert!(!same_origin(&headers, false));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://attacker.test"),
        );
        assert!(!same_origin(&headers, true));
    }

    #[test]
    fn same_origin_accepts_the_header_set_a_browser_form_post_sends() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:11300"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:11300"),
        );
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("http://127.0.0.1:11300/login"),
        );
        assert!(same_origin(&headers, false));
        assert!(!same_origin(&headers, true));
        // A real browser `Referer` may carry a query or fragment.
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("http://127.0.0.1:11300/login?next=%2Fusers"),
        );
        assert!(same_origin(&headers, false));
    }

    #[test]
    fn an_opaque_origin_is_refused_and_an_origin_without_a_referer_is_accepted() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:11300"));
        // A browser derives the `Origin` header of its own same-origin post
        // from the referrer policy of the document that posted it, so a
        // document served with `no-referrer` makes that post carry
        // `Origin: null`. Such a request carries no provenance this
        // instance can read, so it is refused rather than trusted; a document
        // served with `same-origin` keeps its origin, and that request is
        // accepted on the origin alone.
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:11300"),
        );
        assert!(same_origin(&headers, false));
        headers.insert(header::ORIGIN, HeaderValue::from_static("null"));
        assert!(!same_origin(&headers, false));
    }

    #[test]
    fn same_origin_rejects_disagreeing_or_duplicated_provenance() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("example.test"));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://example.test"),
        );
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("https://attacker.test/login"),
        );
        assert!(!same_origin(&headers, true));
        headers.insert(
            header::REFERER,
            HeaderValue::from_static("https://example.test/login"),
        );
        assert!(same_origin(&headers, true));
        headers.append(
            header::ORIGIN,
            HeaderValue::from_static("https://example.test"),
        );
        assert!(!same_origin(&headers, true));
        headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("example.test"));
        assert!(!same_origin(&headers, true));
    }

    #[test]
    fn origin_parser_rejects_opaque_and_ambiguous_values() {
        assert_eq!(
            origin_authority("https://example.test/path"),
            Some(("https", "example.test"))
        );
        assert_eq!(origin_authority("null"), None);
        assert_eq!(origin_authority("https://example.test/?x=1"), None);
        assert_eq!(
            referer_authority("https://example.test/login?x=1#frag"),
            Some(("https", "example.test"))
        );
        assert_eq!(referer_authority("https://user@host.example.test/x"), None);
        assert_eq!(referer_authority("null"), None);
    }

    #[test]
    fn forwarded_https_is_accepted_only_from_the_configured_proxy_socket() {
        let mut server = ServerState {
            api_key: None,
            deployment_profile: DeploymentProfile::Local,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: false,
            dashboard_theme: "default".to_owned(),
            dashboard_refresh_interval_s: 60,
            configured_server_threads: 1,
            database_path: ":memory:".to_owned(),
            trusted_proxy_ips: vec!["192.0.2.10".to_owned()],
            allow_insecure_web_auth: false,
            started_at: Instant::now(),
            self_service: None,
            registration_enabled: false,
            invitations_enabled: false,
            public_origin: None,
        };
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        let make_connection = |remote_addr| {
            eggserve_primitives::connection_info::ConnectionInfo::new(
                None,
                Some(remote_addr),
                eggserve_primitives::connection_info::Scheme::Http,
                None,
            )
        };
        let connection = make_connection("192.0.2.10:443".parse().unwrap());
        assert!(forwarded_https(Some(&connection), &headers, &server));
        let untrusted_connection = make_connection("198.51.100.20:443".parse().unwrap());
        assert!(!forwarded_https(
            Some(&untrusted_connection),
            &headers,
            &server
        ));
        headers.append("x-forwarded-proto", HeaderValue::from_static("http"));
        assert!(!forwarded_https(Some(&connection), &headers, &server));

        server.trusted_proxy_ips.clear();
        assert!(!web_auth_transport_allowed(
            Some(&connection),
            &headers,
            &server
        ));
    }

    #[test]
    fn login_throttle_uses_forwarded_client_ip_only_from_a_trusted_proxy() {
        let server = ServerState {
            api_key: None,
            deployment_profile: DeploymentProfile::Local,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: false,
            dashboard_theme: "default".to_owned(),
            dashboard_refresh_interval_s: 60,
            configured_server_threads: 1,
            database_path: ":memory:".to_owned(),
            trusted_proxy_ips: vec!["192.0.2.10".to_owned()],
            allow_insecure_web_auth: false,
            started_at: Instant::now(),
            self_service: None,
            registration_enabled: false,
            invitations_enabled: false,
            public_origin: None,
        };
        let connection = |remote_addr| {
            eggserve_primitives::connection_info::ConnectionInfo::new(
                None,
                Some(remote_addr),
                eggserve_primitives::connection_info::Scheme::Http,
                None,
            )
        };
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("198.51.100.24"));

        let trusted_peer = connection("192.0.2.10:443".parse().unwrap());
        assert_eq!(
            throttle_peer_ip(Some(&trusted_peer), &headers, &server),
            Some("198.51.100.24".parse().unwrap())
        );

        let untrusted_peer = connection("198.51.100.30:443".parse().unwrap());
        assert_eq!(
            throttle_peer_ip(Some(&untrusted_peer), &headers, &server),
            Some("198.51.100.30".parse().unwrap())
        );
    }

    #[test]
    fn ipv4_mapped_peers_and_clients_resolve_as_ipv4() {
        let mut server = ServerState {
            api_key: None,
            deployment_profile: DeploymentProfile::Local,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: false,
            dashboard_theme: "default".to_owned(),
            dashboard_refresh_interval_s: 60,
            configured_server_threads: 1,
            database_path: ":memory:".to_owned(),
            trusted_proxy_ips: vec!["192.0.2.10".to_owned()],
            allow_insecure_web_auth: false,
            started_at: Instant::now(),
            self_service: None,
            registration_enabled: false,
            invitations_enabled: false,
            public_origin: None,
        };
        let connection = |remote_addr| {
            eggserve_primitives::connection_info::ConnectionInfo::new(
                None,
                Some(remote_addr),
                eggserve_primitives::connection_info::Scheme::Http,
                None,
            )
        };
        let mapped_peer = connection("[::ffff:192.0.2.10]:443".parse().unwrap());
        let mut proto = HeaderMap::new();
        proto.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(
            forwarded_https(Some(&mapped_peer), &proto, &server),
            "a mapped proxy peer matches its configured IPv4 literal"
        );
        let mut forwarded = HeaderMap::new();
        forwarded.insert(
            "x-forwarded-for",
            HeaderValue::from_static("::ffff:198.51.100.24"),
        );
        assert_eq!(
            throttle_peer_ip(Some(&mapped_peer), &forwarded, &server),
            Some("198.51.100.24".parse().unwrap()),
            "a mapped forwarded client is stored as IPv4"
        );
        let mut country = HeaderMap::new();
        country.insert(
            "x-forwarded-for",
            HeaderValue::from_static("::ffff:8.8.8.8"),
        );
        assert_eq!(
            request_country(Some(&mapped_peer), &country, &server),
            Some("US"),
            "a mapped forwarded client reaches the IPv4 geography table"
        );

        server.trusted_proxy_ips = vec!["::ffff:192.0.2.10".to_owned()];
        let ipv4_peer = connection("192.0.2.10:443".parse().unwrap());
        assert!(forwarded_https(Some(&ipv4_peer), &proto, &server));
        assert_eq!(
            throttle_peer_ip(Some(&ipv4_peer), &forwarded, &server),
            Some("198.51.100.24".parse().unwrap()),
            "a configured mapped literal matches its IPv4 peer"
        );
        assert!(forwarded_https(Some(&mapped_peer), &proto, &server));
    }

    #[test]
    fn login_throttle_rejects_ambiguous_forwarded_client_ip() {
        let server = ServerState {
            api_key: None,
            deployment_profile: DeploymentProfile::Local,
            cluster_mode: crate::config::ClusterMode::Single,
            accounting_enabled: false,
            payments: crate::config::PaymentsConfig::default(),
            dashboard_enabled: true,
            dashboard_public: false,
            dashboard_theme: "default".to_owned(),
            dashboard_refresh_interval_s: 60,
            configured_server_threads: 1,
            database_path: ":memory:".to_owned(),
            trusted_proxy_ips: vec!["192.0.2.10".to_owned()],
            allow_insecure_web_auth: false,
            started_at: Instant::now(),
            self_service: None,
            registration_enabled: false,
            invitations_enabled: false,
            public_origin: None,
        };
        let trusted_peer = eggserve_primitives::connection_info::ConnectionInfo::new(
            None,
            Some("192.0.2.10:443".parse().unwrap()),
            eggserve_primitives::connection_info::Scheme::Http,
            None,
        );
        let mut headers = HeaderMap::new();
        headers.append("x-forwarded-for", HeaderValue::from_static("198.51.100.24"));
        headers.append("x-forwarded-for", HeaderValue::from_static("198.51.100.25"));
        assert_eq!(
            throttle_peer_ip(Some(&trusted_peer), &headers, &server),
            Some("192.0.2.10".parse().unwrap())
        );

        headers.remove("x-forwarded-for");
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.24, 198.51.100.25"),
        );
        assert_eq!(
            throttle_peer_ip(Some(&trusted_peer), &headers, &server),
            Some("192.0.2.10".parse().unwrap())
        );
    }

    #[test]
    fn the_sign_in_form_carries_its_own_touch_target_hook() {
        // The console stylesheet grows the sign-in inputs and button to the
        // 44px touch floor at phone widths. The rule is scoped to this
        // class, so the form has to carry it: a bare <form> reaches no
        // narrow-width target rule and its controls stay under the floor.
        let document = login_html(None);
        assert!(document.contains("class=\"signin-form\""), "{document}");
        assert!(document.contains("action=\"/login\""), "{document}");
    }

    #[test]
    fn password_verification_classifies_backend_failures_as_unavailable() {
        let user = crate::identity::UserSummary {
            id: "user-1".to_owned(),
            username: "admin".to_owned(),
            role: "admin".to_owned(),
            state: "active".to_owned(),
            must_change_password: false,
        };
        assert!(matches!(
            classify_password_verification(Ok(Some(user.clone()))),
            PasswordVerification::Verified(_)
        ));
        assert!(matches!(
            classify_password_verification(Ok(None)),
            PasswordVerification::Rejected
        ));
        assert!(matches!(
            classify_password_verification(Err(crate::identity::IdentityError::InvalidUsername)),
            PasswordVerification::Rejected
        ));
        for error in [
            crate::identity::IdentityError::HashWorker,
            crate::identity::IdentityError::InvalidHash,
            crate::identity::IdentityError::Entropy,
            crate::identity::IdentityError::Database(crate::db::DatabaseError::Closed),
        ] {
            assert!(
                matches!(
                    classify_password_verification(Err(error)),
                    PasswordVerification::Unavailable
                ),
                "a backend failure is unavailable, not an invalid credential"
            );
        }
    }
}
