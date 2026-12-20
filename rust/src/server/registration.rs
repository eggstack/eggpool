//! The unauthenticated registration surface.
//!
//! Every handler here is mounted only under an operator-public profile with
//! registration enabled, and every handler is reachable without a session. The
//! gate is therefore explicit at each step: a sessionless double-submit token
//! for writes, a bounded per-peer budget checked before any expensive work, and
//! a response that never distinguishes a known address from an unknown one on
//! the resend and recovery paths.

use super::{
    AppState, StatusCode,
    auth::throttle_peer_ip,
    dashboard::{html_escape, public_html_response},
};
use axum::{
    Extension, Form,
    extract::{Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;

use crate::registration::{RegisterOutcome, RegistrationError, ThrottleAction, ThrottleVerdict};
use crate::security_events::{SecurityEventCode, SecurityEventOutcome, SecurityPrincipalKind};

/// The sessionless double-submit cookie.
const PUBLIC_CSRF_COOKIE: &str = "eggpool_public_csrf";
/// Longest accepted password, matching the identity module's own bound.
const MAX_PASSWORD_BYTES: usize = 512;
/// Longest accepted username or address this layer passes on.
const MAX_FIELD_BYTES: usize = 320;

#[derive(Deserialize)]
pub(in crate::server) struct RegisterForm {
    username: String,
    email: String,
    password: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ResendForm {
    email: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RecoverForm {
    email: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ResetForm {
    token: String,
    password: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct InvitationForm {
    username: String,
    address: String,
    password: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct TokenQuery {
    token: Option<String>,
}

/// Read one cookie from the request headers.
fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies.split(';').find_map(|pair| {
        let pair = pair.trim();
        let (key, value) = pair.split_once('=')?;
        (key == name && !value.is_empty()).then(|| value.to_owned())
    })
}

/// Compare two byte slices without an early exit.
fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in left.iter().zip(right) {
        difference |= left ^ right;
    }
    difference == 0
}

/// Issue a fresh CSRF token for a page render.
///
/// The token is always minted here and always written back as a cookie, so a
/// client-presented value never becomes the token the form will accept. A
/// planted cookie therefore cannot fix a value an attacker already knows.
fn page_csrf() -> String {
    random_token()
}

fn random_token() -> String {
    let mut bytes = [0_u8; 32];
    if getrandom::fill(&mut bytes).is_err() {
        // A page without entropy cannot be rendered safely; the empty token
        // fails the comparison on the next write rather than admitting one.
        return String::new();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The double-submit check for a sessionless write.
fn public_csrf_valid(headers: &HeaderMap, supplied: &str) -> bool {
    let Some(cookie) = cookie_value(headers, PUBLIC_CSRF_COOKIE) else {
        return false;
    };
    !supplied.is_empty() && constant_time_equal(cookie.as_bytes(), supplied.as_bytes())
}

fn csrf_cookie(token: &str, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{PUBLIC_CSRF_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=1800{secure}")
}

/// Attach the double-submit cookie that matches the form token.
fn with_csrf_cookie(mut response: Response, token: &str, secure: bool) -> Response {
    if let Ok(value) = header::HeaderValue::from_str(&csrf_cookie(token, secure)) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

fn hidden_csrf(token: &str) -> String {
    format!(
        "<input type=\"hidden\" name=\"csrf\" value=\"{}\">",
        html_escape(token)
    )
}

/// The one document shell every public form uses.
async fn public_document(state: &AppState, title: &str, body: &str) -> String {
    match super::public_site::registration_document(state, title, body).await {
        Some(document) => document,
        None => {
            tracing::warn!(
                "public site branding unavailable for registration page; using the public fallback shell"
            );
            // The fallback shell carries the theme's palette too, so the
            // one page that renders without a branding snapshot is not the
            // one page that keeps the old colours.
            let palette = crate::theme::public_palette_css(&crate::theme::public_palette(
                &state.server.dashboard_theme,
                &crate::theme::PublicPaletteOverrides::default(),
            ));
            format!(
                "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><style>{}{}</style></head><body><a class=\"site-skip\" href=\"#main\">Skip to content</a><div class=\"site-shell\"><header class=\"site-header\"><a class=\"site-brand\" href=\"/site\">EggPool</a></header><nav class=\"site-nav site-back\" aria-label=\"Site navigation\"><a href=\"/site\">Back to site</a></nav><main class=\"site-main\" id=\"main\">{}</main><footer class=\"site-footer\">EggPool</footer></div></body></html>",
                html_escape(title),
                crate::public_site::SITE_CSS,
                palette,
                body
            )
        }
    }
}

async fn page(state: &AppState, status: StatusCode, title: &str, body: &str) -> Response {
    (
        status,
        public_html_response(public_document(state, title, body).await),
    )
        .into_response()
}

async fn too_many_requests(state: &AppState) -> Response {
    let mut response = page(
        state,
        StatusCode::TOO_MANY_REQUESTS,
        "Too many requests",
        "<p class=\"status\" role=\"alert\">Too many attempts from this address. Try again later.</p>\
         <p><a href=\"/site\">Return to the site</a></p>",
    )
    .await;
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("900"));
    response
}

fn field_too_long(value: &str, max: usize) -> bool {
    value.len() > max
}

/// Refuse and record before any expensive work.
/// Check one sessionless action against the selected throttle: process-local
/// in single mode, shared per-peer in multi mode using database time. `None`
/// means the coordination store failed closed.
async fn check_registration_throttle(
    state: &AppState,
    registration: &crate::registration::RegistrationService,
    action: ThrottleAction,
    peer: Option<std::net::IpAddr>,
) -> Option<ThrottleVerdict> {
    match state.coordination.as_ref() {
        Some(coordination) => coordination
            .check_registration_throttle(
                action.as_str(),
                peer,
                action.limit(),
                crate::registration::REGISTRATION_WINDOW.as_secs_f64(),
                crate::registration::REGISTRATION_BUCKET_LIMIT,
            )
            .await
            .ok(),
        None => Some(registration.throttle().check(action, peer)),
    }
}

async fn registration_unavailable(state: &AppState) -> Response {
    page(
        state,
        StatusCode::SERVICE_UNAVAILABLE,
        "Registration is unavailable",
        "<p class=\"status\" role=\"alert\">Registration is temporarily unavailable. Try again later.</p>\
         <p><a href=\"/site\">Return to the site</a></p>",
    )
    .await
}

async fn refuse_throttled(state: &AppState, code: SecurityEventCode) -> Response {
    state.record_security_event(
        code,
        SecurityEventOutcome::Throttled,
        SecurityPrincipalKind::Anonymous,
        None,
    );
    too_many_requests(state).await
}

/// GET /site/register
pub(in crate::server) async fn site_register_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let secure = super::auth::request_is_secure(connection, &headers, &state.server);
    let token = page_csrf();
    let verification = registration.effective_verification().await;
    let note = if verification {
        "<p>We will email you a link to confirm the address before the account is created.</p>"
    } else {
        "<p>Your account is created immediately and you can sign in with the password you choose.</p>"
    };
    let body = format!(
        "<h1>Create an account</h1>\
         <p><a class=\"site-block-link\" href=\"/login\">Already have an account? Sign in.</a></p>{note}\
         <form method=\"post\" action=\"/site/register\">\
         <p><label>Username<br><input name=\"username\" autocomplete=\"username\" required maxlength=\"64\"></label></p>\
         <p><label>Email<br><input name=\"email\" type=\"email\" autocomplete=\"email\" required maxlength=\"{MAX_FIELD_BYTES}\"></label></p>\
         <p><label>Password<br><input name=\"password\" type=\"password\" autocomplete=\"new-password\" required minlength=\"12\"></label></p>\
         {}\
         <p><button type=\"submit\">Create account</button></p></form>",
        hidden_csrf(&token)
    );
    with_csrf_cookie(
        page(&state, StatusCode::OK, "Create an account", &body).await,
        &token,
        secure,
    )
}

/// POST /site/register
pub(in crate::server) async fn site_register_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<RegisterForm>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    if !public_csrf_valid(&headers, &form.csrf) {
        state.record_security_event(
            SecurityEventCode::CsrfRejected,
            SecurityEventOutcome::Denied,
            SecurityPrincipalKind::Anonymous,
            None,
        );
        return page(&state,
            StatusCode::FORBIDDEN,
            "Request refused",
            "<p class=\"status\" role=\"alert\">The form token did not match. Reload the page and try again.</p>",
        ).await;
    }
    if field_too_long(&form.username, MAX_FIELD_BYTES)
        || field_too_long(&form.email, MAX_FIELD_BYTES)
        || field_too_long(&form.password, MAX_PASSWORD_BYTES)
    {
        return register_failure(&state, "One of the values is too long.").await;
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let peer_ip = throttle_peer_ip(connection, &headers, &state.server);
    let verdict =
        match check_registration_throttle(&state, registration, ThrottleAction::Register, peer_ip)
            .await
        {
            Some(verdict) => verdict,
            None => return registration_unavailable(&state).await,
        };
    match verdict {
        ThrottleVerdict::Admitted => {}
        ThrottleVerdict::Exceeded | ThrottleVerdict::AtCapacity => {
            return refuse_throttled(&state, SecurityEventCode::RegistrationThrottled).await;
        }
    }
    match registration
        .register(&form.username, &form.email, &form.password)
        .await
    {
        Ok(RegisterOutcome::Pending) => page(&state,
            StatusCode::OK,
            "Check your email",
            "<p>If that address can be registered, a confirmation link is on its way. The link expires in 24 hours.</p>\
             <p>Nothing arrived? <a href=\"/site/register/resend\">Send the confirmation link again</a>.</p>",
        ).await,
        Ok(RegisterOutcome::Created(_)) => Redirect::to("/login").into_response(),
        Err(RegistrationError::VerificationUnavailable) => page(&state,
            StatusCode::SERVICE_UNAVAILABLE,
            "Registration is unavailable",
            "<p class=\"status\" role=\"alert\">Registration is temporarily unavailable. Try again later.</p>\
             <p><a href=\"/site\">Return to the site</a></p>",
        ).await,
        Err(error) => register_failure(&state, &describe(&error)).await,
    }
}

async fn register_failure(state: &AppState, message: &str) -> Response {
    page(
        state,
        StatusCode::BAD_REQUEST,
        "Registration not accepted",
        &format!(
            "<p class=\"status\" role=\"alert\">{}</p><p><a href=\"/site/register\">Try again</a></p>",
            html_escape(message)
        ),
    )
    .await
}

/// GET /site/verify
pub(in crate::server) async fn site_verify(
    State(state): State<AppState>,
    Query(query): Query<TokenQuery>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    let Some(token) = query.token.as_deref() else {
        return verification_failure(&state).await;
    };
    match registration.verify(token).await {
        Ok(_user) => page(&state,
            StatusCode::OK,
            "Account confirmed",
            "<p>Your account is ready.</p><p><a href=\"/login\">Sign in</a></p>",
        ).await,
        Err(RegistrationError::UsernameTaken) => page(&state,
            StatusCode::CONFLICT,
            "That username is taken",
            "<p class=\"status\" role=\"alert\">Someone else claimed that username before this link was used.</p>\
             <p>Ask the operator for help, or start again with a different username.</p>",
        ).await,
        Err(_) => verification_failure(&state).await,
    }
}

async fn verification_failure(state: &AppState) -> Response {
    state.record_security_event(
        SecurityEventCode::VerificationRejected,
        SecurityEventOutcome::Refused,
        SecurityPrincipalKind::Anonymous,
        None,
    );
    page(
        state,
        StatusCode::BAD_REQUEST,
        "Link not valid",
        "<p class=\"status\" role=\"alert\">That link is not valid, has already been used, or has expired.</p>\
         <p><a href=\"/site/recover\">Request a new link</a></p>",
    )
    .await
}

/// GET /site/register/resend
pub(in crate::server) async fn site_resend_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    if state.server.registration().is_none() {
        return not_found();
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let secure = super::auth::request_is_secure(connection, &headers, &state.server);
    let token = page_csrf();
    let body = format!(
        "<h1>Send the confirmation link again</h1>\
         <p>Enter the address you registered with and we will send a new confirmation link. \
         It expires in 24 hours.</p>\
         <form method=\"post\" action=\"/site/register/resend\">\
         <p><label>Email<br><input name=\"email\" type=\"email\" autocomplete=\"email\" required maxlength=\"{MAX_FIELD_BYTES}\"></label></p>\
         {}\
         <p><button type=\"submit\">Send a new link</button></p></form>\
         <p><a href=\"/site/register\">Create an account</a> &middot; <a href=\"/site/recover\">Forgot your password?</a></p>",
        hidden_csrf(&token)
    );
    with_csrf_cookie(
        page(
            &state,
            StatusCode::OK,
            "Send the confirmation link again",
            &body,
        )
        .await,
        &token,
        secure,
    )
}

/// POST /site/register/resend
pub(in crate::server) async fn site_resend_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<ResendForm>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    if !public_csrf_valid(&headers, &form.csrf) {
        state.record_security_event(
            SecurityEventCode::CsrfRejected,
            SecurityEventOutcome::Denied,
            SecurityPrincipalKind::Anonymous,
            None,
        );
        return page(&state,
            StatusCode::FORBIDDEN,
            "Request refused",
            "<p class=\"status\" role=\"alert\">The form token did not match. Reload the page and try again.</p>",
        ).await;
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let peer_ip = throttle_peer_ip(connection, &headers, &state.server);
    let verdict =
        match check_registration_throttle(&state, registration, ThrottleAction::Resend, peer_ip)
            .await
        {
            Some(verdict) => verdict,
            None => return registration_unavailable(&state).await,
        };
    match verdict {
        ThrottleVerdict::Admitted => {}
        ThrottleVerdict::Exceeded | ThrottleVerdict::AtCapacity => {
            return refuse_throttled(&state, SecurityEventCode::RegistrationThrottled).await;
        }
    }
    // The answer is identical for a known and an unknown address, and a
    // malformed address is answered the same way.
    if !field_too_long(&form.email, MAX_FIELD_BYTES) {
        let _ = registration.resend(&form.email).await;
    }
    same_answer_page(&state).await
}

async fn recovery_unavailable(state: &AppState) -> Response {
    page(
        state,
        StatusCode::SERVICE_UNAVAILABLE,
        "Password recovery is unavailable",
        "<p class=\"status\" role=\"alert\">Password recovery is unavailable on this instance. \
         Ask the operator to reset your password.</p>\
         <p><a href=\"/site\">Return to the site</a></p>",
    )
    .await
}

async fn same_answer_page(state: &AppState) -> Response {
    page(
        state,
        StatusCode::OK,
        "Check your email",
        "<p>If that address has a registration waiting, a new confirmation link has been sent. The link expires in 24 hours.</p>\
         <p><a href=\"/site\">Return to the site</a></p>",
    )
    .await
}

/// GET /site/recover
pub(in crate::server) async fn site_recover_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    if !registration.mail_configured() {
        return recovery_unavailable(&state).await;
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let secure = super::auth::request_is_secure(connection, &headers, &state.server);
    let token = page_csrf();
    let body = format!(
        "<h1>Password recovery</h1>\
         <p>Enter the address on your account. If it matches, we will send a reset link that expires in 60 minutes.</p>\
         <form method=\"post\" action=\"/site/recover\">\
         <p><label>Email<br><input name=\"email\" type=\"email\" autocomplete=\"email\" required maxlength=\"{MAX_FIELD_BYTES}\"></label></p>\
         {}\
         <p><button type=\"submit\">Send reset link</button></p></form>\
         <p><a href=\"/site/register\">Create an account</a> &middot; <a href=\"/login\">Sign in</a></p>",
        hidden_csrf(&token)
    );
    with_csrf_cookie(
        page(&state, StatusCode::OK, "Password recovery", &body).await,
        &token,
        secure,
    )
}

/// POST /site/recover
pub(in crate::server) async fn site_recover_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<RecoverForm>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    if !registration.mail_configured() {
        // Without a mailer a reset link can never arrive, so the honest answer
        // is that recovery is unavailable rather than "a link has been sent".
        return recovery_unavailable(&state).await;
    }
    if !public_csrf_valid(&headers, &form.csrf) {
        state.record_security_event(
            SecurityEventCode::CsrfRejected,
            SecurityEventOutcome::Denied,
            SecurityPrincipalKind::Anonymous,
            None,
        );
        return page(&state,
            StatusCode::FORBIDDEN,
            "Request refused",
            "<p class=\"status\" role=\"alert\">The form token did not match. Reload the page and try again.</p>",
        ).await;
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let peer_ip = throttle_peer_ip(connection, &headers, &state.server);
    let verdict =
        match check_registration_throttle(&state, registration, ThrottleAction::Recover, peer_ip)
            .await
        {
            Some(verdict) => verdict,
            None => return registration_unavailable(&state).await,
        };
    match verdict {
        ThrottleVerdict::Admitted => {}
        ThrottleVerdict::Exceeded | ThrottleVerdict::AtCapacity => {
            return refuse_throttled(&state, SecurityEventCode::RecoveryThrottled).await;
        }
    }
    if !field_too_long(&form.email, MAX_FIELD_BYTES) {
        let _ = registration.recover(&form.email).await;
    }
    page(&state,
        StatusCode::OK,
        "Check your email",
        "<p>If that address belongs to an active account, a password reset link has been sent. It expires in 60 minutes.</p>\
         <p><a href=\"/site\">Return to the site</a></p>",
    ).await
}

/// GET /site/reset
pub(in crate::server) async fn site_reset_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Query(query): Query<TokenQuery>,
) -> Response {
    if state.server.registration().is_none() {
        return not_found();
    }
    let Some(token) = query.token.as_deref().filter(|token| !token.is_empty()) else {
        return page(
            &state,
            StatusCode::BAD_REQUEST,
            "Link not valid",
            "<p class=\"status\" role=\"alert\">This page needs a reset link.</p>\
             <p><a href=\"/site/recover\">Request a new link</a></p>",
        )
        .await;
    };
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let secure = super::auth::request_is_secure(connection, &headers, &state.server);
    let csrf = page_csrf();
    let body = format!(
        "<h1>Choose a new password</h1>\
         <form method=\"post\" action=\"/site/reset\">\
         <input type=\"hidden\" name=\"token\" value=\"{}\">\
         <p><label>New password<br><input name=\"password\" type=\"password\" autocomplete=\"new-password\" required minlength=\"12\"></label></p>\
         {}\
         <p><button type=\"submit\">Set password</button></p></form>",
        html_escape(token),
        hidden_csrf(&csrf)
    );
    with_csrf_cookie(
        page(&state, StatusCode::OK, "Choose a new password", &body).await,
        &csrf,
        secure,
    )
}

/// POST /site/reset
pub(in crate::server) async fn site_reset_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<ResetForm>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    if !public_csrf_valid(&headers, &form.csrf) {
        state.record_security_event(
            SecurityEventCode::CsrfRejected,
            SecurityEventOutcome::Denied,
            SecurityPrincipalKind::Anonymous,
            None,
        );
        return page(&state,
            StatusCode::FORBIDDEN,
            "Request refused",
            "<p class=\"status\" role=\"alert\">The form token did not match. Reload the page and try again.</p>",
        ).await;
    }
    if field_too_long(&form.password, MAX_PASSWORD_BYTES) || field_too_long(&form.token, 128) {
        return page(
            &state,
            StatusCode::BAD_REQUEST,
            "Password not accepted",
            "<p class=\"status\" role=\"alert\">One of the values is not acceptable.</p>",
        )
        .await;
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let peer_ip = throttle_peer_ip(connection, &headers, &state.server);
    let verdict =
        match check_registration_throttle(&state, registration, ThrottleAction::Reset, peer_ip)
            .await
        {
            Some(verdict) => verdict,
            None => return registration_unavailable(&state).await,
        };
    match verdict {
        ThrottleVerdict::Admitted => {}
        ThrottleVerdict::Exceeded | ThrottleVerdict::AtCapacity => {
            return refuse_throttled(&state, SecurityEventCode::RecoveryThrottled).await;
        }
    }
    match registration
        .complete_recovery(&form.token, &form.password)
        .await
    {
        Ok(()) => page(&state,
            StatusCode::OK,
            "Password updated",
            "<p>Your password has been changed and every existing session was signed out.</p>\
             <p><a href=\"/login\">Sign in</a></p>",
        ).await,
        Err(_) => page(&state,
            StatusCode::BAD_REQUEST,
            "Link not valid",
            "<p class=\"status\" role=\"alert\">That link is not valid, has already been used, or has expired.</p>\
             <p><a href=\"/site/recover\">Request a new link</a></p>",
        ).await,
    }
}

/// GET /site/invite: inspect a link without exposing token state in the response.
pub(in crate::server) async fn site_invite_page(
    State(state): State<AppState>,
    Query(query): Query<TokenQuery>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    let Some(token) = query.token.as_deref() else {
        return invitation_refusal(&state).await;
    };
    let preview = match registration.invitation_preview(token).await {
        Ok(preview) => preview,
        Err(_) => return invitation_refusal(&state).await,
    };
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let secure = super::auth::request_is_secure(connection, &headers, &state.server);
    let csrf = page_csrf();
    let grant = preview
        .profile_name
        .as_deref()
        .map(|name| {
            format!(
                "<p>This invitation grants the <strong>{}</strong> profile.</p>",
                html_escape(name)
            )
        })
        .unwrap_or_default();
    let body = format!(
        "<h1>Accept your invitation</h1><p>Choose a username and password to create your member account.</p>{grant}<form method=\"post\" action=\"/site/invite?token={}\"><p><label>Email address<br><input type=\"email\" name=\"address\" value=\"{}\" readonly required></label></p><p><label>Username<br><input name=\"username\" autocomplete=\"username\" required maxlength=\"64\"></label></p><p><label>Password<br><input name=\"password\" type=\"password\" autocomplete=\"new-password\" required minlength=\"12\"></label></p>{}<p><button type=\"submit\">Create account</button></p></form>",
        html_escape(token),
        html_escape(&preview.address),
        hidden_csrf(&csrf)
    );
    with_csrf_cookie(
        page(&state, StatusCode::OK, "Accept your invitation", &body).await,
        &csrf,
        secure,
    )
}

/// POST /site/invite: spend one per-peer budget only after sessionless CSRF.
pub(in crate::server) async fn site_invite_submit(
    State(state): State<AppState>,
    Query(query): Query<TokenQuery>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    Form(form): Form<InvitationForm>,
) -> Response {
    let Some(registration) = state.server.registration() else {
        return not_found();
    };
    if !public_csrf_valid(&headers, &form.csrf) {
        state.record_security_event(
            SecurityEventCode::CsrfRejected,
            SecurityEventOutcome::Denied,
            SecurityPrincipalKind::Anonymous,
            None,
        );
        return page(&state, StatusCode::FORBIDDEN, "Request refused", "<p class=\"status\" role=\"alert\">The form token did not match. Reload the invitation and try again.</p>").await;
    }
    if form.username.len() > 64
        || form.address.len() > MAX_FIELD_BYTES
        || form.password.len() > MAX_PASSWORD_BYTES
    {
        return page(
            &state,
            StatusCode::BAD_REQUEST,
            "Invitation not accepted",
            "<p class=\"status\" role=\"alert\">One of the values is not acceptable.</p>",
        )
        .await;
    }
    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let peer_ip = throttle_peer_ip(connection, &headers, &state.server);
    let verdict =
        match check_registration_throttle(&state, registration, ThrottleAction::Invite, peer_ip)
            .await
        {
            Some(verdict) => verdict,
            None => return registration_unavailable(&state).await,
        };
    match verdict {
        ThrottleVerdict::Admitted => {}
        ThrottleVerdict::Exceeded | ThrottleVerdict::AtCapacity => {
            return refuse_throttled(&state, SecurityEventCode::RegistrationThrottled).await;
        }
    }
    match registration.accept_with_address(
        query.token.as_deref().unwrap_or_default(),
        &form.username,
        &form.password,
        &form.address,
    ).await {
        Ok(_) => page(&state, StatusCode::OK, "Invitation accepted", "<p>Your member account is ready. You can now sign in.</p><p><a href=\"/login\">Sign in</a></p>").await,
        Err(RegistrationError::TokenInvalid | RegistrationError::InvalidEmail) => invitation_refusal(&state).await,
        Err(error) => page(&state, StatusCode::BAD_REQUEST, "Invitation not accepted", &format!("<p class=\"status\" role=\"alert\">{}</p>", html_escape(describe(&error)))).await,
    }
}

async fn invitation_refusal(state: &AppState) -> Response {
    page(
        state,
        StatusCode::BAD_REQUEST,
        "Invitation unavailable",
        "<p class=\"status\" role=\"alert\">This invitation is not available. Ask the operator for a current invitation.</p>",
    ).await
}

/// A caller-facing message for a typed refusal.
///
/// The variants are fixed and carry no value, so a public response can never
/// echo an address, a username, or a database detail.
fn describe(error: &RegistrationError) -> String {
    match error {
        RegistrationError::InvalidUsername => {
            "Usernames are 1-64 characters: letters, digits, dot, underscore, or hyphen."
        }
        RegistrationError::InvalidEmail => "Enter a valid email address.",
        RegistrationError::InvalidPassword => "Passwords must be at least 12 bytes.",
        RegistrationError::UsernameTaken => "That username is already taken.",
        RegistrationError::EmailTaken => "That email address is already registered.",
        RegistrationError::TokenInvalid => "That link is no longer valid.",
        RegistrationError::AlreadyComplete => "That registration is already complete.",
        RegistrationError::RecoveryUnavailable => "Password recovery is unavailable.",
        RegistrationError::Database
        | RegistrationError::Unavailable
        | RegistrationError::VerificationUnavailable => {
            "Registration is temporarily unavailable. Try again later."
        }
        RegistrationError::InvalidInvitationTtl
        | RegistrationError::InvitationAlreadyActive
        | RegistrationError::InvitationProfileUnavailable
        | RegistrationError::InvitationDeliveryUnavailable
        | RegistrationError::InvitationDeliveryFailed => {
            "Invitation processing is temporarily unavailable. Try again later."
        }
    }
    .to_owned()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found.").into_response()
}
