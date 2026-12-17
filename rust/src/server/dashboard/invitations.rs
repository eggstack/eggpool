use super::admin::{admin_only, bad_request, csrf_valid, mutation_error, mutation_redirect};
use super::*;
use axum::{Extension, Form, extract::State, http::HeaderMap, response::IntoResponse};
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
pub(in crate::server) struct InvitationCreateForm {
    address: String,
    profile_id: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct InvitationRevokeForm {
    invitation_id: String,
    csrf: String,
}

pub(in crate::server) async fn invitations_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let Some(service) = state.server.registration() else {
        let body = "<h2>Invitations</h2><p>Invitation provisioning is not enabled. It requires an operator-public deployment and <code>[registration].invitations_enabled = true</code>.</p>".to_owned();
        return dashboard_page_with_body(
            &state.server.dashboard_theme,
            "Invitations",
            "invitations",
            Some("24h".to_owned()),
            None,
            state.server.dashboard_refresh_interval_s,
            body,
            "",
        );
    };
    let invitations = match service.list_invitations().await {
        Ok(rows) => rows,
        Err(_) => return degraded("invitation data unavailable"),
    };
    let profiles = match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .list_profiles()
        .await
    {
        Ok(profiles) => profiles,
        Err(_) => return degraded("invitation data unavailable"),
    };
    let body = render_invitations_admin(&invitations, &profiles, &csrf);
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Invitations",
        "invitations",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn create_invitation(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<InvitationCreateForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    if form.address.len() > 320 {
        return bad_request("Enter a valid email address.");
    }
    let Some(service) = state.server.registration() else {
        return bad_request("Invitation provisioning is not enabled on this instance.");
    };
    match service
        .issue(
            &session.user_id,
            &form.address,
            form.profile_id.as_deref(),
            Duration::from_secs(7 * 24 * 60 * 60),
        )
        .await
    {
        Ok(_) => mutation_redirect("/admin/invitations"),
        Err(crate::registration::RegistrationError::InvitationDeliveryFailed) => (
            StatusCode::BAD_GATEWAY,
            "Invitation delivery failed; the undelivered invitation was removed.",
        )
            .into_response(),
        Err(crate::registration::RegistrationError::EmailTaken) => {
            bad_request("That address is already associated with an account or registration.")
        }
        Err(crate::registration::RegistrationError::InvitationAlreadyActive) => {
            bad_request("An active invitation already exists for that address.")
        }
        Err(crate::registration::RegistrationError::InvitationProfileUnavailable) => {
            bad_request("The selected profile is unavailable.")
        }
        Err(error) => mutation_error(error, "Could not issue the invitation."),
    }
}

pub(in crate::server) async fn revoke_invitation(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<InvitationRevokeForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(service) = state.server.registration() else {
        return bad_request("Invitation provisioning is not enabled on this instance.");
    };
    match service.revoke(&session.user_id, &form.invitation_id).await {
        Ok(()) => mutation_redirect("/admin/invitations"),
        Err(crate::registration::RegistrationError::TokenInvalid) => {
            bad_request("That invitation is unavailable or is no longer revocable.")
        }
        Err(error) => mutation_error(error, "Could not revoke the invitation."),
    }
}
