use super::*;

use axum::{
    Extension, Form,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

#[derive(Deserialize)]
pub(in crate::server) struct PublicSiteStateForm {
    stats_enabled: Option<String>,
    currency_label: Option<String>,
    brand_name: Option<String>,
    tagline: Option<String>,
    intro: Option<String>,
    pricing_copy: Option<String>,
    primary_color: Option<String>,
    accent_color: Option<String>,
    terms_url: Option<String>,
    privacy_url: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct PublicSitePageForm {
    slug: String,
    title: Option<String>,
    subtitle: Option<String>,
    body: Option<String>,
    enabled: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct PlanPublicListingForm {
    plan_id: String,
    listed: Option<String>,
    csrf: String,
}

fn state_override(value: Option<String>, stored: Option<String>) -> Option<String> {
    match value {
        Some(value) if value.is_empty() => None,
        Some(value) => Some(value),
        None => stored,
    }
}

/// Read a switch the editor always submits as `1` or `0`.
///
/// An absent field leaves the stored value unchanged, so a partial form can
/// never flip a switch the operator did not touch.
fn switch_is_enabled(value: Option<&str>) -> Option<bool> {
    match value {
        None => None,
        Some("1") => Some(true),
        Some(_) => Some(false),
    }
}

fn page_value(value: Option<String>, stored: String) -> String {
    value.unwrap_or(stored)
}

/// GET /admin/site
pub(in crate::server) async fn site_editor_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let site_state = match crate::public_site_content::read_state(&state.database).await {
        Ok(value) => value,
        Err(_) => return degraded("public site administration unavailable"),
    };
    let pages = match crate::public_site_content::read_pages(&state.database).await {
        Ok(value) => value,
        Err(_) => return degraded("public site administration unavailable"),
    };
    let lease = match state.runtime.acquire().await {
        Ok(lease) => lease,
        Err(_) => return degraded("public site administration unavailable"),
    };
    let branding = lease.generation().public_site().clone();
    let body = render_site_admin(&site_state, &pages, branding.as_ref(), &csrf);
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Public site",
        "site",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

/// POST /admin/site/state
pub(in crate::server) async fn set_public_site_state(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<PublicSiteStateForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let stored = match crate::public_site_content::read_state(&state.database).await {
        Ok(value) => value,
        Err(error) => {
            return super::admin::mutation_error(error, "Could not read the public site settings.");
        }
    };
    let update = crate::public_site_content::StateUpdate {
        stats_enabled: switch_is_enabled(form.stats_enabled.as_deref())
            .unwrap_or(stored.stats_enabled),
        currency_label: state_override(form.currency_label, stored.currency_label),
        brand_name: state_override(form.brand_name, stored.brand_name),
        tagline: state_override(form.tagline, stored.tagline),
        intro: state_override(form.intro, stored.intro),
        pricing_copy: state_override(form.pricing_copy, stored.pricing_copy),
        primary_color: state_override(form.primary_color, stored.primary_color),
        accent_color: state_override(form.accent_color, stored.accent_color),
        terms_url: state_override(form.terms_url, stored.terms_url),
        privacy_url: state_override(form.privacy_url, stored.privacy_url),
    };
    match crate::public_site_content::write_state(&state.database, &session.user_id, &update).await
    {
        Ok(()) => super::admin::mutation_redirect("/admin/site"),
        Err(error) => {
            super::admin::mutation_error(error, "Could not save the public site settings.")
        }
    }
}

/// POST /admin/site/page
pub(in crate::server) async fn set_public_site_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<PublicSitePageForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    if !crate::public_site_content::is_known_slug(&form.slug) {
        return super::admin::bad_request("Unknown public site page.");
    }
    let pages = match crate::public_site_content::read_pages(&state.database).await {
        Ok(value) => value,
        Err(error) => {
            return super::admin::mutation_error(error, "Could not read the public site page.");
        }
    };
    let Some(stored) = pages.iter().find(|page| page.slug == form.slug) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Public site page unavailable.",
        )
            .into_response();
    };
    let update = crate::public_site_content::PageUpdate {
        slug: form.slug,
        title: page_value(form.title, stored.title.clone()),
        subtitle: page_value(form.subtitle, stored.subtitle.clone()),
        body: page_value(form.body, stored.body.clone()),
        enabled: switch_is_enabled(form.enabled.as_deref()).unwrap_or(stored.enabled),
    };
    match crate::public_site_content::write_page(&state.database, &session.user_id, &update).await {
        Ok(()) => super::admin::mutation_redirect("/admin/site"),
        Err(error) => super::admin::mutation_error(error, "Could not save the public site page."),
    }
}

/// POST /admin/plans/listing
pub(in crate::server) async fn set_plan_public_listing(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<PlanPublicListingForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(listed) = switch_is_enabled(form.listed.as_deref()) else {
        return super::admin::mutation_redirect("/admin/plans");
    };
    match crate::public_site_content::set_plan_listed(
        &state.database,
        &session.user_id,
        &form.plan_id,
        listed,
    )
    .await
    {
        Ok(_) => super::admin::mutation_redirect("/admin/plans"),
        Err(error) => {
            super::admin::mutation_error(error, "Could not update the plan's public listing.")
        }
    }
}
