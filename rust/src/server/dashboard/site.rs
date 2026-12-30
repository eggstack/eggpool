use super::*;

use axum::{
    Extension, Form,
    extract::{Query, State},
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
    support_contact: Option<String>,
    theme: Option<String>,
    page_color: Option<String>,
    surface_color: Option<String>,
    surface_alt_color: Option<String>,
    text_color: Option<String>,
    muted_color: Option<String>,
    border_color: Option<String>,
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

/// The console's form for one operator-authored Markdown page.
///
/// The create form and the edit form share one shape, so the browser sends
/// the same fields either way. The slug is the page's identity: a create
/// names a new one and an edit names the one it changes.
#[derive(Deserialize)]
pub(in crate::server) struct MarkdownPageForm {
    slug: String,
    title: Option<String>,
    summary: Option<String>,
    body: Option<String>,
    enabled: Option<String>,
    in_nav: Option<String>,
    nav_position: Option<String>,
    csrf: String,
}

/// The console's query for the page it edits.
#[derive(Deserialize)]
pub(in crate::server) struct MarkdownPageQuery {
    slug: String,
}

/// The console's form that withdraws one page.
#[derive(Deserialize)]
pub(in crate::server) struct MarkdownPageDeleteForm {
    slug: String,
    csrf: String,
}

/// The navigation position a form names.
///
/// An empty field leaves the stored position unchanged, and a new page goes
/// last so it never displaces a page an operator already placed. The
/// position is bounded by the store, so the browser cannot name one the
/// store would refuse.
fn nav_position_value(value: Option<&str>, stored: Option<i64>) -> Result<i64, &'static str> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(stored.unwrap_or(1000));
    };
    let parsed = value
        .parse::<i64>()
        .map_err(|_| "The navigation position must be a whole number.")?;
    if !(0..=1000).contains(&parsed) {
        return Err("The navigation position must be between 0 and 1000.");
    }
    Ok(parsed)
}

fn state_override(value: Option<String>, stored: Option<String>) -> Option<String> {
    match value {
        Some(value) if value.is_empty() => None,
        Some(value) => Some(value),
        None => stored,
    }
}

/// The colours the editor names as the inherited baselines.
///
/// Each baseline is the colour the public page renders when that role's
/// override is cleared, under the theme currently in force. A configured
/// branding colour is checked against the theme's surfaces and moved when it
/// would ship unreadable, so the baseline names the colour the page actually
/// renders rather than the raw configured value.
fn appearance_baselines(
    theme: &str,
    configured_primary: &str,
    configured_accent: &str,
) -> crate::theme::PublicPalette {
    crate::theme::public_palette(
        theme,
        &crate::theme::PublicPaletteOverrides {
            primary: configured_primary.to_owned(),
            accent: configured_accent.to_owned(),
            ..crate::theme::PublicPaletteOverrides::default()
        },
    )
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
    // The editor names the colour the page renders, not the raw configured
    // one. A configured branding colour is moved when it would ship
    // unreadable on the theme's surfaces, so the raw value is not what a
    // visitor sees.
    // The theme in force is the stored one when it names a bundled theme
    // and the console's otherwise, and the baselines are computed under it
    // so the editor names what the page will actually render.
    let effective_theme = crate::theme::resolve_public_theme(
        site_state.theme.as_deref().unwrap_or_default(),
        &state.server.dashboard_theme,
    );
    let baselines = appearance_baselines(
        effective_theme,
        &branding.primary_color,
        &branding.accent_color,
    );
    let body = render_site_admin(
        &site_state,
        &pages,
        branding.as_ref(),
        &baselines,
        effective_theme,
        &csrf,
    );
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
        support_contact: state_override(form.support_contact, stored.support_contact),
        theme: state_override(form.theme, stored.theme),
        page_color: state_override(form.page_color, stored.page_color),
        surface_color: state_override(form.surface_color, stored.surface_color),
        surface_alt_color: state_override(form.surface_alt_color, stored.surface_alt_color),
        text_color: state_override(form.text_color, stored.text_color),
        muted_color: state_override(form.muted_color, stored.muted_color),
        border_color: state_override(form.border_color, stored.border_color),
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

/// GET /admin/site/pages
///
/// The list of the operator's own pages, and the form that creates one.
pub(in crate::server) async fn site_pages_page(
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
    let pages =
        match crate::public_site_content::read_markdown_page_summaries(&state.database).await {
            Ok(value) => value,
            Err(_) => return degraded("public site administration unavailable"),
        };
    let body = render_site_pages_admin(&pages, &csrf);
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Public pages",
        "site-pages",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

/// GET /admin/site/pages/edit
///
/// The editor for one page. The page is named in the query rather than in
/// the path so the console's routes stay one shape each.
pub(in crate::server) async fn site_page_editor(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Query(query): Query<MarkdownPageQuery>,
) -> Response {
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let page =
        match crate::public_site_content::read_markdown_page(&state.database, &query.slug).await {
            Ok(Some(page)) => page,
            Ok(None) => return (StatusCode::NOT_FOUND, "No such public page.").into_response(),
            Err(error) => {
                return super::admin::mutation_error(error, "Could not read the public page.");
            }
        };
    let body = render_site_page_editor(&page, &csrf);
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Public page",
        "site-pages",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

/// POST /admin/site/pages/save
///
/// A write is an upsert by slug, so the create form and the edit form share
/// one endpoint.
pub(in crate::server) async fn save_markdown_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MarkdownPageForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let slug = form.slug.trim().to_owned();
    if !crate::public_site_content::is_valid_markdown_slug(&slug) {
        return super::admin::bad_request("The page slug must be a lower-case token.");
    }
    if crate::public_site_content::is_reserved_markdown_slug(&slug) {
        return super::admin::bad_request("That page slug is reserved.");
    }
    let existing =
        match crate::public_site_content::read_markdown_page(&state.database, &slug).await {
            Ok(page) => page,
            Err(error) => {
                return super::admin::mutation_error(error, "Could not read the public page.");
            }
        };
    // The instance keeps a bounded number of pages, so a new one is refused
    // at the bound rather than written and then silently missing from the
    // public surface.
    if existing.is_none() {
        let rows =
            match crate::public_site_content::read_markdown_page_summaries(&state.database).await {
                Ok(rows) => rows,
                Err(error) => {
                    return super::admin::mutation_error(error, "Could not read the public pages.");
                }
            };
        if rows.len() >= crate::public_site_content::MARKDOWN_PAGE_LIMIT {
            return super::admin::bad_request(
                "This instance already keeps the maximum number of public pages.",
            );
        }
    }
    let nav_position = match nav_position_value(
        form.nav_position.as_deref(),
        existing.as_ref().map(|page| page.nav_position),
    ) {
        Ok(position) => position,
        Err(message) => return super::admin::bad_request(message),
    };
    let update = crate::public_site_content::MarkdownPageUpdate {
        slug: slug.clone(),
        title: page_value(
            form.title,
            existing
                .as_ref()
                .map(|page| page.title.clone())
                .unwrap_or_default(),
        ),
        summary: page_value(
            form.summary,
            existing
                .as_ref()
                .map(|page| page.summary.clone())
                .unwrap_or_default(),
        ),
        body: page_value(
            form.body,
            existing
                .as_ref()
                .map(|page| page.body.clone())
                .unwrap_or_default(),
        ),
        enabled: switch_is_enabled(form.enabled.as_deref())
            .unwrap_or(existing.as_ref().map(|page| page.enabled).unwrap_or(true)),
        in_nav: switch_is_enabled(form.in_nav.as_deref())
            .unwrap_or(existing.as_ref().map(|page| page.in_nav).unwrap_or(false)),
        nav_position,
    };
    match crate::public_site_content::write_markdown_page(
        &state.database,
        &session.user_id,
        &update,
    )
    .await
    {
        Ok(()) => super::admin::mutation_redirect("/admin/site/pages"),
        Err(error) => super::admin::mutation_error(error, "Could not save the public page."),
    }
}

/// POST /admin/site/pages/delete
///
/// A delete of an unknown slug is a no-op that writes no audit row.
pub(in crate::server) async fn remove_markdown_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MarkdownPageDeleteForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let slug = form.slug.trim();
    if !crate::public_site_content::is_valid_markdown_slug(slug) {
        return super::admin::bad_request("The page slug must be a lower-case token.");
    }
    match crate::public_site_content::delete_markdown_page(&state.database, &session.user_id, slug)
        .await
    {
        Ok(_) => super::admin::mutation_redirect("/admin/site/pages"),
        Err(error) => super::admin::mutation_error(error, "Could not delete the public page."),
    }
}

/// POST /admin/site/pages/preview
///
/// The preview is the public page itself, rendered from the body in the form
/// rather than from a stored one, and it leaves under the public content
/// security policy because it is the public page.
pub(in crate::server) async fn preview_markdown_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MarkdownPageForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let title = form.title.unwrap_or_default();
    let summary = form.summary.unwrap_or_default();
    let body = form.body.unwrap_or_default();
    let Some(document) =
        crate::server::public_site::markdown_preview_document(&state, &title, &summary, &body)
            .await
    else {
        return degraded("public site administration unavailable");
    };
    public_html_response(document)
}

/// The console's plan authoring form.
///
/// The create and edit forms share one shape. `plan_id` is the new plan's id
/// on create and the stored plan's id on update, so a rename is a new plan
/// rather than a silent identity change.
#[derive(Deserialize)]
pub(in crate::server) struct PlanAuthoringForm {
    plan_id: String,
    name: Option<String>,
    description: Option<String>,
    price_microdollars: Option<String>,
    grant_microdollars: Option<String>,
    grant_multiplier_bps: Option<String>,
    interval: Option<String>,
    policy_profile_id: Option<String>,
    limits: Option<String>,
    csrf: String,
}

/// Build a plan definition from the console form.
///
/// The limit grammar is the CLI's grammar: one comma-separated `key=value`
/// line per cap, parsed by the same function, so the browser cannot drift into
/// a second dialect. Every refusal names the field and never echoes a value.
fn plan_definition(
    form: &PlanAuthoringForm,
) -> Result<crate::commercial_plan::PlanDefinition, &'static str> {
    let id = form.plan_id.trim();
    if id.is_empty() || id.len() > 64 {
        return Err("The plan id must be between 1 and 64 characters.");
    }
    let name = form.name.as_deref().unwrap_or_default().trim();
    if name.is_empty() || name.len() > 64 {
        return Err("The plan name must be between 1 and 64 characters.");
    }
    let description = form.description.as_deref().unwrap_or_default().trim();
    if description.len() > 512 {
        return Err("The plan description must be at most 512 characters.");
    }
    let price = form
        .price_microdollars
        .as_deref()
        .unwrap_or_default()
        .trim();
    let price_microdollars = if price.is_empty() {
        0
    } else {
        price
            .parse::<i64>()
            .map_err(|_| "The price must be a whole number of microdollars.")?
    };
    if price_microdollars < 0 {
        return Err("The price must not be negative.");
    }
    let grant = form
        .grant_microdollars
        .as_deref()
        .unwrap_or_default()
        .trim();
    let grant_microdollars = if grant.is_empty() {
        0
    } else {
        grant
            .parse::<i64>()
            .map_err(|_| "The plan allowance must be a whole number of microdollars.")?
    };
    if grant_microdollars < 0 {
        return Err("The plan allowance must not be negative.");
    }
    let multiplier = form
        .grant_multiplier_bps
        .as_deref()
        .unwrap_or_default()
        .trim();
    let grant_multiplier_bps = if multiplier.is_empty() {
        None
    } else {
        Some(
            multiplier
                .parse::<i64>()
                .map_err(|_| "The allowance multiplier must be a whole number of basis points.")?,
        )
    };
    if grant_multiplier_bps.is_some_and(|bps| bps <= 0) {
        return Err("The allowance multiplier must be positive.");
    }
    let interval =
        crate::commercial_plan::parse_interval(form.interval.as_deref().unwrap_or("none").trim())
            .map_err(|_| "The interval must be one of none, day, week, or month.")?;
    let policy_profile_id = form
        .policy_profile_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let mut limits = Vec::new();
    for line in form.limits.as_deref().unwrap_or_default().lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        limits.push(
            crate::commercial_plan::parse_limit_spec(line)
                .map_err(|_| "A limit line is not valid; use window=day,max_requests=100.")?,
        );
    }
    Ok(crate::commercial_plan::PlanDefinition {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        policy_profile_id,
        price_microdollars,
        grant_microdollars,
        grant_multiplier_bps,
        interval,
        limits,
    })
}

/// POST /admin/plans/create
pub(in crate::server) async fn create_plan(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<PlanAuthoringForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let definition = match plan_definition(&form) {
        Ok(definition) => definition,
        Err(message) => return super::admin::bad_request(message),
    };
    match crate::commercial_plan::CommercialPlanService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .create(&session.user_id, &definition)
        .await
    {
        Ok(()) => super::admin::mutation_redirect("/admin/plans"),
        Err(error) => super::admin::mutation_error(error, "Could not create the plan."),
    }
}

/// POST /admin/plans/update
pub(in crate::server) async fn update_plan(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<PlanAuthoringForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let definition = match plan_definition(&form) {
        Ok(definition) => definition,
        Err(message) => return super::admin::bad_request(message),
    };
    match crate::commercial_plan::CommercialPlanService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .update(&session.user_id, definition.id.as_str(), &definition)
        .await
    {
        Ok(()) => super::admin::mutation_redirect("/admin/plans"),
        Err(error) => super::admin::mutation_error(error, "Could not save the plan."),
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

#[cfg(test)]
mod tests {
    use super::appearance_baselines;

    /// The baseline the editor names is the colour the public page renders,
    /// so an operator who reads it sees what a visitor will see.
    #[test]
    fn the_baseline_names_the_colour_the_page_renders() {
        let theme = "Cyber Red";
        let configured = "#16202c";
        let baselines = appearance_baselines(theme, configured, "");
        let palette = crate::theme::public_palette(
            theme,
            &crate::theme::PublicPaletteOverrides {
                primary: configured.to_owned(),
                ..crate::theme::PublicPaletteOverrides::default()
            },
        );
        assert_eq!(baselines.primary, palette.primary);
        // The configured navy is unreadable on this theme's dark page, so
        // the baseline names the moved colour rather than the raw one.
        assert_ne!(baselines.primary.to_lowercase(), configured);
        let ratio = crate::theme::theme_contrast_ratio(&baselines.primary, &palette.page)
            .unwrap_or_default();
        assert!(
            ratio >= crate::theme::PUBLIC_CONTROL_MINIMUM_CONTRAST,
            "{} on {} is {ratio}",
            baselines.primary,
            palette.page
        );
    }

    /// Every colour role has a baseline, so the editor never shows an empty
    /// inherited value for a role the theme supplies.
    #[test]
    fn every_colour_role_has_an_inherited_baseline() {
        let baselines = appearance_baselines("Cyber Red", "", "");
        for (role, colour) in [
            ("page", baselines.page.as_str()),
            ("surface", baselines.surface.as_str()),
            ("surface_alt", baselines.surface_alt.as_str()),
            ("text", baselines.text.as_str()),
            ("muted", baselines.muted.as_str()),
            ("border", baselines.border.as_str()),
            ("primary", baselines.primary.as_str()),
            ("accent", baselines.accent.as_str()),
        ] {
            assert!(colour.starts_with('#'), "the {role} baseline is {colour}");
        }
    }
}
