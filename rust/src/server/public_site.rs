//! The public site surface.
//!
//! These pages exist only under an operator-public deployment profile. They
//! are rendered from the published generation's branding snapshot plus the
//! bounded live content store. Operator assets remain generation-bound and
//! are never read from the filesystem per request.
//!
//! The surface is gated twice on purpose. The router mounts it only under an
//! operator-public profile, and `authenticate` returns early for a public
//! path before the access-state read. The second gate is state-aware on
//! purpose: the profile-blind public list cannot express "this path exists
//! only under a public profile".

use std::sync::Arc;

use axum::{
    Extension,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};

use super::{
    AppState,
    dashboard::{PeriodQuery, html_escape, public_html_response},
};
use crate::{
    public_site::{BrandAsset, PublicSiteBranding, SITE_CSS},
    public_site_content::{
        EffectiveBranding, EffectivePage, PAGE_SLUGS, PublicSitePage, PublicSiteState,
        body_paragraphs, default_page, effective_branding, effective_page, listed_plans, read_page,
        read_pages, read_state,
    },
    public_site_docs::{DOC_INDEX_SUMMARY, DOC_INDEX_TITLE, DOC_TOPICS, DocBlock, DocTopic},
};

static PUBLIC_STATS_READ_BUDGET: std::sync::OnceLock<crate::public_stats::PublicStatsReadBudget> =
    std::sync::OnceLock::new();

/// Which operator asset a request addresses.
#[derive(Clone, Copy)]
enum AssetSlot {
    Logo,
    Favicon,
}

/// The branding snapshot of the currently published generation.
async fn branding(state: &AppState) -> Option<Arc<PublicSiteBranding>> {
    let lease = state.runtime.acquire().await.ok()?;
    Some(lease.generation().public_site().clone())
}

/// The front door of an operator-public instance.
///
/// The apex is a public surface. A visitor who is not a signed-in operator is
/// served the public landing page, and the console stays at the same path for
/// an operator who is, so the front door is where an operator expects the
/// console and where a visitor expects the site. A closed profile mounts no
/// front door: the console owns the apex there.
pub(in crate::server) async fn site_front_door(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
    session: Option<Extension<crate::web_session::Principal>>,
) -> Response {
    let operator = session
        .as_ref()
        .is_some_and(|extension| extension.0.role == "admin");
    if operator && state.server.dashboard_enabled {
        return super::dashboard::overview_page(state, query).await;
    }
    site_landing(State(state)).await
}

/// The landing page.
pub(in crate::server) async fn site_landing(State(state): State<AppState>) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some(page) = page_copy(&state.database, "home").await else {
        return not_found();
    };
    let navigation = navigation_markup(&site);
    let content = render_home(&page, &site.branding, site.pages.as_deref());
    public_html_response(render_shell(
        &page.title,
        &content,
        &site,
        &navigation,
        state.server.registration().is_some(),
        false,
    ))
}

/// The public statistics page.
pub(in crate::server) async fn site_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some(page) = page_copy(&state.database, "stats").await else {
        return not_found();
    };
    let navigation = navigation_markup(&site);
    let registration_available = state.server.registration().is_some();
    let page_copy = render_paragraphs(&page.body);

    if !site
        .state
        .as_ref()
        .is_some_and(|stored| stored.stats_enabled)
    {
        let content =
            format!("{page_copy}<p class=\"site-note\">Statistics are not published.</p>");
        let body = render_page_content(&page, &content);
        return public_html_response(render_shell(
            &page.title,
            &body,
            &site,
            &navigation,
            registration_available,
            false,
        ));
    }

    let connection = peer.as_ref().map(|extension| &extension.0.0);
    let peer_ip = super::auth::throttle_peer_ip(connection, &headers, &state.server);
    if !matches!(
        PUBLIC_STATS_READ_BUDGET
            .get_or_init(crate::public_stats::PublicStatsReadBudget::new)
            .check(peer_ip),
        crate::public_stats::PublicStatsReadVerdict::Admitted
    ) {
        let content = format!(
            "{page_copy}<p class=\"site-note\" role=\"alert\">Public statistics are temporarily limited. Try again later.</p>"
        );
        let body = render_page_content(&page, &content);
        let html = render_shell(
            &page.title,
            &body,
            &site,
            &navigation,
            registration_available,
            false,
        );
        return html_status_response(StatusCode::TOO_MANY_REQUESTS, html);
    }

    let content = match crate::public_stats::cached(&state.database).await {
        Ok(stats) => format!("{page_copy}{}", render_stats(&stats)),
        Err(_) => {
            tracing::warn!("public statistics read failed; figures are omitted");
            format!(
                "{page_copy}<p class=\"site-note\">Statistics are temporarily unavailable; figures are not shown.</p>"
            )
        }
    };
    let body = render_page_content(&page, &content);
    public_html_response(render_shell(
        &page.title,
        &body,
        &site,
        &navigation,
        registration_available,
        false,
    ))
}

/// The public pricing page.
pub(in crate::server) async fn site_pricing(State(state): State<AppState>) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some((page, copy)) = pricing_page(&state.database, &site.branding).await else {
        return not_found();
    };
    let navigation = navigation_markup(&site);
    let mut content = render_paragraphs(&copy);
    let plan_copy = match listed_plans(&state.database).await {
        Ok(plans) if plans.is_empty() => {
            "<p class=\"site-note\">No plans are currently published.</p>".to_owned()
        }
        Ok(plans) => render_plan_table(&plans, site.currency_label()),
        Err(_) => {
            tracing::warn!("public plan list read failed; the table is omitted");
            "<p class=\"site-note\">The public plan list is unavailable.</p>".to_owned()
        }
    };
    content.push_str(&plan_copy);
    content.push_str(
        "<p class=\"site-note\">A listed price is published pricing and not an invoice.</p>",
    );
    let body = render_page_content(&page, &content);
    public_html_response(render_shell(
        &page.title,
        &body,
        &site,
        &navigation,
        state.server.registration().is_some(),
        false,
    ))
}

/// The public about page.
pub(in crate::server) async fn site_about(State(state): State<AppState>) -> Response {
    informational_page(&state, "about").await
}

/// The public FAQ page.
pub(in crate::server) async fn site_faq(State(state): State<AppState>) -> Response {
    informational_page(&state, "faq").await
}

/// The public terms page.
pub(in crate::server) async fn site_terms(State(state): State<AppState>) -> Response {
    informational_page(&state, "terms").await
}

/// The public privacy page.
pub(in crate::server) async fn site_privacy(State(state): State<AppState>) -> Response {
    informational_page(&state, "privacy").await
}

/// The public quickstart page.
pub(in crate::server) async fn site_quickstart(State(state): State<AppState>) -> Response {
    informational_page(&state, "quickstart").await
}

/// The public documentation index.
pub(in crate::server) async fn site_docs_index(State(state): State<AppState>) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let navigation = navigation_markup(&site);
    public_html_response(render_shell(
        DOC_INDEX_TITLE,
        &render_docs_index(),
        &site,
        &navigation,
        state.server.registration().is_some(),
        false,
    ))
}

/// The public quickstart documentation topic.
pub(in crate::server) async fn site_docs_quickstart(State(state): State<AppState>) -> Response {
    documentation_page(&state, "quickstart").await
}

/// The public API reference documentation topic.
pub(in crate::server) async fn site_docs_api(State(state): State<AppState>) -> Response {
    documentation_page(&state, "api").await
}

/// The public client setup documentation topic.
pub(in crate::server) async fn site_docs_clients(State(state): State<AppState>) -> Response {
    documentation_page(&state, "clients").await
}

/// The public models and routing documentation topic.
pub(in crate::server) async fn site_docs_models(State(state): State<AppState>) -> Response {
    documentation_page(&state, "models").await
}

/// The public plans and limits documentation topic.
pub(in crate::server) async fn site_docs_limits(State(state): State<AppState>) -> Response {
    documentation_page(&state, "limits").await
}

/// The public troubleshooting documentation topic.
pub(in crate::server) async fn site_docs_troubleshooting(
    State(state): State<AppState>,
) -> Response {
    documentation_page(&state, "troubleshooting").await
}

/// Render one documentation topic.
///
/// The topic vocabulary is compiled into the binary, so an unknown slug is
/// never a public page: it answers the same not-found page as any other
/// unknown path.
async fn documentation_page(state: &AppState, slug: &str) -> Response {
    let Some(site) = site_content(state).await else {
        return public_site_unavailable();
    };
    let Some(topic) = crate::public_site_docs::topic(slug) else {
        return not_found();
    };
    let navigation = navigation_markup(&site);
    public_html_response(render_shell(
        topic.title,
        &render_docs_topic(topic),
        &site,
        &navigation,
        state.server.registration().is_some(),
        false,
    ))
}

/// The operator logo, addressed by its digest.
pub(in crate::server) async fn site_logo(
    State(state): State<AppState>,
    Path(digest): Path<String>,
) -> Response {
    asset_response(&state, &digest, AssetSlot::Logo).await
}

/// The operator favicon, addressed by its digest.
pub(in crate::server) async fn site_favicon(
    State(state): State<AppState>,
    Path(digest): Path<String>,
) -> Response {
    asset_response(&state, &digest, AssetSlot::Favicon).await
}

/// Serve one operator asset.
///
/// A digest that is not the current one, or a slot with no asset, is a 404:
/// never another generation's bytes and never a fallback to a default image.
async fn asset_response(state: &AppState, digest: &str, slot: AssetSlot) -> Response {
    let Some(branding) = branding(state).await else {
        return public_site_unavailable();
    };
    let asset = match slot {
        AssetSlot::Logo => branding.logo.as_ref(),
        AssetSlot::Favicon => branding.favicon.as_ref(),
    };
    match asset {
        Some(asset) if asset.digest == digest => branded_asset_response(asset),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The asset response.
///
/// An operator asset is untrusted input: the media type comes from an
/// allowlist, the size is bounded, and the response forbids any execution
/// context so a hostile SVG cannot act as a document.
fn branded_asset_response(asset: &BrandAsset) -> Response {
    (
        [
            (header::CONTENT_TYPE, asset.media_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (
                axum::http::HeaderName::from_static("x-content-type-options"),
                "nosniff",
            ),
            (
                axum::http::HeaderName::from_static("content-security-policy"),
                "default-src 'none'",
            ),
        ],
        asset.bytes.to_vec(),
    )
        .into_response()
}

/// The response when no generation can be acquired.
fn public_site_unavailable() -> Response {
    html_status_response(
        StatusCode::SERVICE_UNAVAILABLE,
        r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Unavailable</title></head><body><h1>Public site unavailable</h1></body></html>"#.to_owned(),
    )
}

struct SiteContent {
    snapshot: Arc<PublicSiteBranding>,
    branding: EffectiveBranding,
    state: Option<PublicSiteState>,
    pages: Option<Vec<PublicSitePage>>,
}

impl SiteContent {
    fn currency_label(&self) -> Option<&str> {
        self.state
            .as_ref()
            .and_then(|state| state.currency_label.as_deref())
            .filter(|label| !label.trim().is_empty())
    }
}

/// Resolve the generation snapshot plus one complete stored override, if available.
async fn site_content(state: &AppState) -> Option<SiteContent> {
    let snapshot = branding(state).await?;
    let stored = match read_state(&state.database).await {
        Ok(stored) => Some(stored),
        Err(_) => {
            tracing::warn!("public site state read failed; using generation branding snapshot");
            None
        }
    };
    let effective = stored
        .as_ref()
        .map(|stored| effective_branding(&snapshot, stored))
        .unwrap_or_else(|| snapshot_branding(&snapshot));
    let pages = match read_pages(&state.database).await {
        Ok(pages) => Some(pages),
        Err(_) => {
            tracing::warn!("public site page list read failed; using the embedded page defaults");
            None
        }
    };
    Some(SiteContent {
        snapshot,
        branding: effective,
        state: stored,
        pages,
    })
}

fn snapshot_branding(snapshot: &PublicSiteBranding) -> EffectiveBranding {
    EffectiveBranding {
        brand_name: snapshot.brand_name.clone(),
        tagline: snapshot.tagline.clone(),
        intro: snapshot.intro.clone(),
        pricing_copy: snapshot.pricing_copy.clone(),
        primary_color: snapshot.primary_color.clone(),
        accent_color: snapshot.accent_color.clone(),
        terms_url: snapshot.terms_url.clone(),
        privacy_url: snapshot.privacy_url.clone(),
    }
}

async fn page_copy(database: &crate::db::Database, slug: &str) -> Option<EffectivePage> {
    match read_page(database, slug).await {
        Ok(Some(page)) if !page.enabled => None,
        Ok(Some(page)) => Some(effective_page(&page)),
        Ok(None) => default_page(slug),
        Err(_) => {
            tracing::warn!("public site page read failed; using embedded page defaults");
            default_page(slug)
        }
    }
}

/// Pricing body rule: use its stored page body, then effective branding copy,
/// then the embedded pricing-page default when the stored body is blank.
async fn pricing_page(
    database: &crate::db::Database,
    branding: &EffectiveBranding,
) -> Option<(EffectivePage, String)> {
    let stored = match read_page(database, "pricing").await {
        Ok(Some(page)) if !page.enabled => return None,
        Ok(page) => page,
        Err(_) => {
            tracing::warn!("public pricing page read failed; using embedded page defaults");
            None
        }
    };
    let page = stored
        .as_ref()
        .map(effective_page)
        .or_else(|| default_page("pricing"))?;
    let body = stored
        .as_ref()
        .filter(|page| !page.body.trim().is_empty())
        .map(|page| page.body.clone())
        .unwrap_or_else(|| pricing_fallback(branding));
    Some((page, body))
}

fn pricing_fallback(branding: &EffectiveBranding) -> String {
    if !branding.pricing_copy.trim().is_empty() {
        return branding.pricing_copy.clone();
    }
    default_page("pricing")
        .map(|page| page.body)
        .unwrap_or_default()
}

fn navigation_markup(site: &SiteContent) -> String {
    match site.pages.as_deref() {
        Some(pages) => render_navigation(pages, &site.branding),
        None => snapshot_navigation(&site.branding),
    }
}

fn render_navigation(pages: &[PublicSitePage], branding: &EffectiveBranding) -> String {
    let mut links = String::new();
    for slug in PAGE_SLUGS {
        let Some(page) = pages.iter().find(|page| page.slug == slug && page.enabled) else {
            continue;
        };
        links.push_str(&navigation_link(
            page_route(slug, branding),
            &effective_page(page).title,
        ));
    }
    format!(r#"<nav class="site-nav" aria-label="Public site">{links}</nav>"#)
}

fn snapshot_navigation(branding: &EffectiveBranding) -> String {
    let mut links = String::new();
    for slug in ["home", "pricing"] {
        if let Some(page) = default_page(slug) {
            links.push_str(&navigation_link(page_route(slug, branding), &page.title));
        }
    }
    format!(r#"<nav class="site-nav" aria-label="Public site">{links}</nav>"#)
}

fn navigation_link(href: &str, label: &str) -> String {
    format!(
        r#"<a href="{}">{}</a>"#,
        html_escape(href),
        html_escape(label)
    )
}

fn page_route<'a>(slug: &'a str, branding: &'a EffectiveBranding) -> &'a str {
    match slug {
        "home" => "/site",
        "stats" => "/site/stats",
        "pricing" => "/site/pricing",
        "about" => "/site/about",
        "faq" => "/site/faq",
        "terms" if !branding.terms_url.is_empty() => &branding.terms_url,
        "terms" => "/site/terms",
        "privacy" if !branding.privacy_url.is_empty() => &branding.privacy_url,
        "privacy" => "/site/privacy",
        "quickstart" => "/site/quickstart",
        _ => "/site",
    }
}

async fn informational_page(state: &AppState, slug: &str) -> Response {
    let Some(site) = site_content(state).await else {
        return public_site_unavailable();
    };
    let Some(page) = page_copy(&state.database, slug).await else {
        return not_found();
    };
    let navigation = navigation_markup(&site);
    let content = match slug {
        "terms" if !site.branding.terms_url.is_empty() => format!(
            r#"<p><a class="site-legal-link" href="{}">Read the canonical terms document</a></p>"#,
            html_escape(&site.branding.terms_url)
        ),
        "privacy" if !site.branding.privacy_url.is_empty() => format!(
            r#"<p><a class="site-legal-link" href="{}">Read the canonical privacy document</a></p>"#,
            html_escape(&site.branding.privacy_url)
        ),
        _ => render_paragraphs(&page.body),
    };
    let body = render_page_content(&page, &content);
    public_html_response(render_shell(
        &page.title,
        &body,
        &site,
        &navigation,
        state.server.registration().is_some(),
        false,
    ))
}

fn render_home(
    page: &EffectivePage,
    branding: &EffectiveBranding,
    pages: Option<&[PublicSitePage]>,
) -> String {
    let intro = render_paragraphs(&branding.intro);
    let body = render_paragraphs(&page.body);
    let subtitle = if page.subtitle.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="site-hero-subtitle">{}</p>"#,
            html_escape(&page.subtitle)
        )
    };
    let cards = render_home_cards(pages);
    format!(
        r#"<section class="site-hero"><h1>{}</h1>{subtitle}<div class="site-hero-copy site-intro">{intro}</div><div class="site-actions"><a class="site-button" href="/site/docs/quickstart">Start with the endpoint quickstart</a><a class="site-button alt" href="/site/docs">Read the documentation</a></div></section><section class="site-cards">{cards}</section><section class="site-card site-prose">{body}</section>"#,
        html_escape(&page.title)
    )
}

/// The landing-page card grid.
///
/// The documentation cards are code-owned and always present. A stored page
/// appears only while it is enabled, so the grid never links to a page the
/// operator has withdrawn.
fn render_home_cards(pages: Option<&[PublicSitePage]>) -> String {
    let mut cards: Vec<(&str, &str, &str)> = vec![(
        "/site/docs",
        "Documentation",
        "The endpoints, the credential form, the client setup, and the limits that apply.",
    )];
    for topic in &DOC_TOPICS {
        cards.push((
            crate::public_site_docs::topic_path(topic.slug).unwrap_or("/site/docs"),
            topic.title,
            topic.summary,
        ));
    }
    if page_enabled(pages, "pricing") {
        cards.push((
            "/site/pricing",
            "Pricing",
            "The prices this instance publishes for its plans.",
        ));
    }
    if page_enabled(pages, "stats") {
        cards.push((
            "/site/stats",
            "Statistics",
            "Traffic, tokens, and latency over the trailing 24 hours.",
        ));
    }
    let mut html = String::new();
    for (path, title, summary) in cards {
        html.push_str(&format!(
            r#"<a class="site-card-link" href="{}"><h3>{}</h3><p>{}</p></a>"#,
            html_escape(path),
            html_escape(title),
            html_escape(summary)
        ));
    }
    html
}

/// Whether a stored page is served.
///
/// A page with no stored row falls back to the embedded default, which is
/// served, so only a page the operator explicitly withdrew is absent.
fn page_enabled(pages: Option<&[PublicSitePage]>, slug: &str) -> bool {
    match pages {
        Some(pages) => pages
            .iter()
            .find(|page| page.slug == slug)
            .map(|page| page.enabled)
            .unwrap_or(true),
        None => true,
    }
}

/// The documentation index body.
///
/// The topic list is code-owned, so the index never drifts from the routes
/// the router mounts.
fn render_docs_index() -> String {
    let mut html = format!(
        r#"<section class="site-hero"><h1>{}</h1><p class="site-hero-copy">{}</p><div class="site-actions"><a class="site-button" href="/site/docs/quickstart">Start with the endpoint quickstart</a></div></section><section class="site-cards">"#,
        html_escape(DOC_INDEX_TITLE),
        html_escape(DOC_INDEX_SUMMARY)
    );
    for topic in &DOC_TOPICS {
        html.push_str(&format!(
            r#"<a class="site-card-link" href="{}"><h3>{}</h3><p>{}</p></a>"#,
            html_escape(crate::public_site_docs::topic_path(topic.slug).unwrap_or("/site/docs")),
            html_escape(topic.title),
            html_escape(topic.summary)
        ));
    }
    html.push_str("</section>");
    html
}

/// One documentation topic body, with the topic navigation beside it.
fn render_docs_topic(topic: &DocTopic) -> String {
    let mut html = String::from(
        r#"<div class="site-docs"><nav class="site-docs-nav" aria-label="Documentation"><p class="site-docs-nav-title">Topics</p><ul>"#,
    );
    for candidate in &DOC_TOPICS {
        let path = crate::public_site_docs::topic_path(candidate.slug).unwrap_or("/site/docs");
        let current = if candidate.slug == topic.slug {
            r#" aria-current="page""#
        } else {
            ""
        };
        html.push_str(&format!(
            r#"<li><a href="{}"{}>{}</a></li>"#,
            html_escape(path),
            current,
            html_escape(candidate.title)
        ));
    }
    html.push_str(r#"</ul></nav><article class="site-docs-body">"#);
    html.push_str(&format!(
        r#"<section class="site-hero"><h1>{}</h1><p class="site-hero-copy">{}</p></section>"#,
        html_escape(topic.title),
        html_escape(topic.summary)
    ));
    for section in topic.sections {
        html.push_str(&format!(
            r#"<section class="site-doc-section"><h2>{}</h2>"#,
            html_escape(section.heading)
        ));
        for block in section.blocks {
            html.push_str(&render_doc_block(block));
        }
        html.push_str("</section>");
    }
    html.push_str(r#"</article></div>"#);
    html
}

/// One documentation block.
///
/// The documentation text is plain text and a code block is verbatim, so
/// every value here is escaped before it reaches the page.
fn render_doc_block(block: &DocBlock) -> String {
    match block {
        DocBlock::Paragraph(text) => format!(r#"<p>{}</p>"#, html_escape(*text)),
        DocBlock::List(items) => {
            let mut html = String::from(r#"<ul class="site-list">"#);
            for item in items.iter().copied() {
                html.push_str(&format!(r#"<li>{}</li>"#, html_escape(item)));
            }
            html.push_str("</ul>");
            html
        }
        DocBlock::Code(code) => format!(
            r#"<pre class="site-code"><code>{}</code></pre>"#,
            html_escape(*code)
        ),
        DocBlock::Facts(facts) => {
            let mut html =
                String::from(r#"<div class="site-table-wrap site-facts"><table><tbody>"#);
            for &(label, value) in facts.iter() {
                html.push_str(&format!(
                    r#"<tr><th scope="row">{}</th><td>{}</td></tr>"#,
                    html_escape(label),
                    html_escape(value)
                ));
            }
            html.push_str("</tbody></table></div>");
            html
        }
    }
}

fn render_page_content(page: &EffectivePage, content: &str) -> String {
    let subtitle = if page.subtitle.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="site-subtitle">{}</p>"#,
            html_escape(&page.subtitle)
        )
    };
    format!(
        r#"<article class="site-card"><h1>{}</h1>{subtitle}{content}</article>"#,
        html_escape(&page.title)
    )
}

fn render_paragraphs(body: &str) -> String {
    body_paragraphs(body)
        .iter()
        .map(|paragraph| format!("<p>{}</p>", html_escape(paragraph)))
        .collect()
}

fn render_plan_table(
    plans: &[crate::public_site_content::PublicPlan],
    currency_label: Option<&str>,
) -> String {
    let mut rows = String::new();
    for plan in plans {
        let mut price = decimal_microdollars(plan.price_microdollars);
        if let Some(currency) = currency_label {
            price.push(' ');
            price.push_str(currency);
        }
        rows.push_str(&format!(
            r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            html_escape(&plan.name),
            html_escape(&plan.description),
            html_escape(&price),
            html_escape(&plan.interval)
        ));
    }
    format!(
        r#"<div class="site-table-wrap"><table><thead><tr><th>Plan</th><th>Description</th><th>Published price</th><th>Interval</th></tr></thead><tbody>{rows}</tbody></table></div>"#
    )
}

fn decimal_microdollars(microdollars: i64) -> String {
    let negative = microdollars.is_negative();
    let absolute = microdollars.unsigned_abs();
    let whole = absolute / 1_000_000;
    let fraction = absolute % 1_000_000;
    let amount = if fraction == 0 {
        whole.to_string()
    } else {
        let fractional = format!("{fraction:06}");
        format!("{whole}.{}", fractional.trim_end_matches('0'))
    };
    if negative {
        format!("-{amount}")
    } else {
        amount
    }
}

/// The chart's drawn geometry, in the SVG user coordinate system.
///
/// The viewBox is fixed and the element is rendered at full width, so the
/// drawing scales with the page without a script and without a bitmap.
const CHART_WIDTH: f64 = 960.0;
const CHART_HEIGHT: f64 = 300.0;
const CHART_LEFT: f64 = 58.0;
const CHART_RIGHT: f64 = 16.0;
const CHART_TOP: f64 = 18.0;
const CHART_BOTTOM: f64 = 46.0;
/// The number of named models the chart stacks before the other bucket.
const CHART_SEGMENTS: usize = 5;
/// The number of intervals the vertical axis is divided into.
const CHART_DIVISIONS: i64 = 4;

/// The published statistics body.
///
/// The page says what it shows, when the figures were made, and the shape of
/// the window before it shows the numbers.
fn render_stats(stats: &crate::public_stats::PublicStats) -> String {
    let mut html = String::new();
    html.push_str(&render_stats_summary(stats));
    html.push_str(&render_stats_freshness(stats));
    html.push_str(&render_stats_chart(stats));
    html.push_str(&render_stats_metrics(stats));
    html.push_str(&render_stats_models(stats));
    html
}

/// The one-sentence summary of the published window.
fn render_stats_summary(stats: &crate::public_stats::PublicStats) -> String {
    let totals = &stats.totals;
    format!(
        r#"<p class="site-summary">Over the trailing {} hours this instance served {} requests across {} models, with {} errors.</p>"#,
        stats.window_seconds / 3600,
        totals.requests,
        totals.distinct_models,
        totals.errors
    )
}

/// The freshness line.
///
/// The page says when the figures were made, so a stale figure is
/// distinguishable from a live one.
fn render_stats_freshness(stats: &crate::public_stats::PublicStats) -> String {
    let generated = stats.generated_at.trim();
    let machine = format!("{}Z", generated.replace(' ', "T"));
    format!(
        r#"<p class="site-freshness">Figures generated at <time datetime="{}">{}</time> UTC, over the trailing {} hours. The window is fixed and no visitor can change it.</p>"#,
        html_escape(&machine),
        html_escape(generated),
        stats.window_seconds / 3600
    )
}

/// The hourly traffic chart.
///
/// The chart is server-rendered SVG: no script, no chart library, and no
/// third-party asset. It stacks the busiest models over the fixed window and
/// folds the rest into one bucket, so the number of columns is the number of
/// hours that carry traffic.
fn render_stats_chart(stats: &crate::public_stats::PublicStats) -> String {
    let Some(chart) = build_stats_chart(stats) else {
        return String::new();
    };
    format!(r#"<h2>Traffic by hour</h2>{chart}"#)
}

/// Draw the stacked column chart, or nothing when the window carries no
/// traffic.
fn build_stats_chart(stats: &crate::public_stats::PublicStats) -> Option<String> {
    let mut hours: Vec<&str> = Vec::new();
    for point in &stats.series {
        if !hours.contains(&point.hour.as_str()) {
            hours.push(point.hour.as_str());
        }
    }
    if hours.is_empty() {
        return None;
    }
    hours.sort_unstable();

    // The busiest models are a presentational selection: every published row
    // still comes from the same disclosure-safe projection.
    let mut totals: Vec<(&str, i64)> = Vec::new();
    for point in &stats.series {
        match totals
            .iter_mut()
            .find(|(model, _)| *model == point.model_id.as_str())
        {
            Some((_, total)) => *total += point.requests,
            None => totals.push((point.model_id.as_str(), point.requests)),
        }
    }
    totals.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    let named: Vec<&str> = totals
        .iter()
        .take(CHART_SEGMENTS)
        .map(|(model, _)| *model)
        .collect();
    let other_requests: i64 = totals
        .iter()
        .skip(CHART_SEGMENTS)
        .map(|(_, total)| *total)
        .sum();

    let mut busiest = 0i64;
    for hour in &hours {
        busiest = busiest.max(hour_total(stats, hour));
    }
    if busiest <= 0 {
        return None;
    }
    let top = nice_ceiling(busiest);

    let plot_width = CHART_WIDTH - CHART_LEFT - CHART_RIGHT;
    let plot_height = CHART_HEIGHT - CHART_TOP - CHART_BOTTOM;
    let baseline = CHART_TOP + plot_height;
    let band = plot_width / hours.len() as f64;
    let bar = (band * 0.68).max(1.5);

    let mut svg = String::new();
    svg.push_str(&format!(
        r#"<svg class="site-chart" viewBox="0 0 {} {}" role="img" aria-label="{}"><g class="site-chart-grid">"#,
        CHART_WIDTH as i64,
        CHART_HEIGHT as i64,
        html_escape("Requests per hour over the trailing window")
    ));
    for division in 0..=CHART_DIVISIONS {
        let value = top * division / CHART_DIVISIONS;
        let y = baseline - (value as f64 / top as f64) * plot_height;
        svg.push_str(&format!(
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"></line><text x="{:.1}" y="{:.1}" text-anchor="end">{}</text>"#,
            CHART_LEFT,
            y,
            CHART_WIDTH - CHART_RIGHT,
            y,
            CHART_LEFT - 8.0,
            y + 4.0,
            value
        ));
    }
    svg.push_str(r#"</g><g class="site-chart-axis">"#);
    svg.push_str(&format!(
        r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"></line>"#,
        CHART_LEFT,
        baseline,
        CHART_WIDTH - CHART_RIGHT,
        baseline
    ));
    let label_step = hours.len().div_ceil(3).max(1);
    for (index, hour) in hours.iter().enumerate() {
        if index % label_step != 0 && index + 1 != hours.len() {
            continue;
        }
        svg.push_str(&format!(
            r#"<text x="{:.1}" y="{:.1}">{}</text>"#,
            CHART_LEFT + band * index as f64 + band / 2.0,
            baseline + 20.0,
            html_escape(hour_label(hour))
        ));
    }
    svg.push_str("</g><g>");
    for (index, hour) in hours.iter().enumerate() {
        let x = CHART_LEFT + band * index as f64 + (band - bar) / 2.0;
        let mut drawn = 0.0f64;
        for (segment, model) in named.iter().enumerate() {
            let value = hour_model_requests(stats, hour, model);
            if value <= 0 {
                continue;
            }
            let height = ((value as f64 / top as f64) * plot_height).max(1.0);
            svg.push_str(&format!(
                r#"<rect class="site-chart-seg-{}" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"></rect>"#,
                segment,
                x,
                baseline - drawn - height,
                bar,
                height
            ));
            drawn += height;
        }
        let named_total: i64 = named
            .iter()
            .map(|model| hour_model_requests(stats, hour, model))
            .sum();
        let other = hour_total(stats, hour) - named_total;
        if other > 0 {
            let height = ((other as f64 / top as f64) * plot_height).max(1.0);
            svg.push_str(&format!(
                r#"<rect class="site-chart-other" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"></rect>"#,
                x,
                baseline - drawn - height,
                bar,
                height
            ));
        }
    }
    svg.push_str("</g></svg>");
    svg.push_str(&render_chart_legend(&named, other_requests));
    Some(svg)
}

/// The chart legend, one swatch per named model plus the other bucket.
fn render_chart_legend(named: &[&str], other_requests: i64) -> String {
    let mut legend = String::from(r#"<ul class="site-legend">"#);
    for (segment, model) in named.iter().enumerate() {
        legend.push_str(&format!(
            r#"<li><span class="site-swatch site-swatch-{}"></span>{}</li>"#,
            segment,
            html_escape(model)
        ));
    }
    if other_requests > 0 {
        legend.push_str(
            r#"<li><span class="site-swatch site-swatch-other"></span>Other models</li>"#,
        );
    }
    legend.push_str("</ul>");
    legend
}

/// The requests of one hour of the series.
fn hour_total(stats: &crate::public_stats::PublicStats, hour: &str) -> i64 {
    stats
        .series
        .iter()
        .filter(|point| point.hour == hour)
        .map(|point| point.requests)
        .sum()
}

/// The requests of one model in one hour of the series.
fn hour_model_requests(stats: &crate::public_stats::PublicStats, hour: &str, model: &str) -> i64 {
    stats
        .series
        .iter()
        .filter(|point| point.hour == hour && point.model_id == model)
        .map(|point| point.requests)
        .sum()
}

/// The smallest round value that is not below the busiest hour.
fn nice_ceiling(value: i64) -> i64 {
    if value <= 0 {
        return 1;
    }
    let mut magnitude = 1i64;
    while magnitude <= value / 10 {
        magnitude *= 10;
    }
    let scaled = (value + magnitude - 1) / magnitude;
    let step = match scaled {
        1 => 1,
        2 => 2,
        3..=5 => 5,
        _ => 10,
    };
    step * magnitude
}

/// The hour label of a series point, as a UTC clock time.
fn hour_label(hour: &str) -> String {
    let trimmed = hour.trim();
    trimmed
        .get(11..16)
        .map(str::to_owned)
        .unwrap_or_else(|| trimmed.to_owned())
}

/// The published aggregate metrics.
fn render_stats_metrics(stats: &crate::public_stats::PublicStats) -> String {
    let totals = &stats.totals;
    let metrics = [
        ("Requests", totals.requests.to_string()),
        ("Successes", totals.successes.to_string()),
        ("Errors", totals.errors.to_string()),
        ("Input tokens", totals.input_tokens.to_string()),
        ("Output tokens", totals.output_tokens.to_string()),
        (
            "Average latency (ms)",
            rounded_milliseconds(totals.avg_latency_ms),
        ),
        (
            "p50 time to first token (ms)",
            rounded_milliseconds(totals.p50_ttft_ms),
        ),
        (
            "p99 time to first token (ms)",
            rounded_milliseconds(totals.p99_ttft_ms),
        ),
        ("Tokens per second", rounded_rate(totals.tokens_per_second)),
        ("Distinct models", totals.distinct_models.to_string()),
    ];
    let mut html = format!(
        r#"<section class="site-card"><h2>Last {} hours</h2><dl class="site-metrics">"#,
        stats.window_seconds / 3600
    );
    for (label, value) in metrics {
        html.push_str(&format!(
            r#"<div class="site-metric"><dt>{}</dt><dd>{}</dd></div>"#,
            html_escape(label),
            html_escape(&value)
        ));
    }
    html.push_str("</dl></section>");
    html
}

/// The published per-model rows.
fn render_stats_models(stats: &crate::public_stats::PublicStats) -> String {
    let mut html = String::from(r#"<section class="site-card"><h2>By model</h2>"#);
    if stats.models.is_empty() {
        html.push_str("<p>No per-model statistics are available for this window.</p>");
    } else {
        html.push_str(
            r#"<div class="site-table-wrap"><table><thead><tr><th>Model</th><th>Requests</th><th>Errors</th><th>Average latency (ms)</th><th>p50 TTFT (ms)</th><th>p99 TTFT (ms)</th></tr></thead><tbody>"#,
        );
        for model in &stats.models {
            html.push_str(&format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(&model.model_id),
                html_escape(model.requests.to_string()),
                html_escape(model.errors.to_string()),
                html_escape(rounded_milliseconds(model.avg_latency_ms)),
                html_escape(rounded_milliseconds(model.p50_ttft_ms)),
                html_escape(rounded_milliseconds(model.p99_ttft_ms))
            ));
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}

fn rounded_milliseconds(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.0}")
    } else {
        "—".to_owned()
    }
}

fn rounded_rate(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.2}")
    } else {
        "—".to_owned()
    }
}

fn html_status_response(status: StatusCode, html: String) -> Response {
    let mut response = public_html_response(html);
    *response.status_mut() = status;
    response
}

fn not_found() -> Response {
    html_status_response(
        StatusCode::NOT_FOUND,
        r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Not found</title></head><body><main><h1>Not found</h1></main></body></html>"#.to_owned(),
    )
}

/// Registration uses the same generation branding and embedded stylesheet, but
/// intentionally omits the full public navigation.
pub(super) async fn registration_document(
    state: &AppState,
    title: &str,
    body: &str,
) -> Option<String> {
    let site = site_content(state).await?;
    Some(render_shell(title, body, &site, "", false, true))
}

/// Render the page shell, never the admin dashboard shell.
fn render_shell(
    title: &str,
    body: &str,
    site: &SiteContent,
    navigation: &str,
    registration_available: bool,
    registration_page: bool,
) -> String {
    let brand = html_escape(&site.branding.brand_name);
    let tagline_text = if registration_page {
        String::new()
    } else {
        site.branding.tagline.clone()
    };
    let tagline = if registration_page {
        String::new()
    } else {
        format!(
            r#"<p class="site-tagline">{}</p>"#,
            html_escape(&tagline_text)
        )
    };
    let logo = site
        .snapshot
        .logo
        .as_ref()
        .map(|asset| {
            format!(
                r#"<img class="site-logo" src="/site/static/logo/{}" alt="{}">"#,
                html_escape(&asset.digest),
                brand
            )
        })
        .unwrap_or_default();
    let favicon = site
        .snapshot
        .favicon
        .as_ref()
        .map(|asset| {
            format!(
                r#"<link rel="icon" href="/site/static/favicon/{}">"#,
                html_escape(&asset.digest)
            )
        })
        .unwrap_or_default();
    let navigation = if registration_page {
        r#"<nav class="site-nav site-back" aria-label="Site navigation"><a href="/site">Back to site</a></nav>"#.to_owned()
    } else {
        navigation.to_owned()
    };
    let actions = if registration_page {
        String::new()
    } else {
        let register = if registration_available {
            r#"<a class="site-button alt" href="/site/register">Create an account</a>"#
        } else {
            ""
        };
        format!(
            r#"<div class="site-actions"><a class="site-button" href="/login">Sign in</a>{register}</div>"#
        )
    };
    let primary = theme_color(
        &site.branding.primary_color,
        &site.snapshot.primary_color,
        "#16202c",
    );
    let accent = theme_color(
        &site.branding.accent_color,
        &site.snapshot.accent_color,
        "#2f7d5c",
    );
    let footer = render_footer(&brand, &tagline_text, registration_page);
    let css = SITE_CSS;
    // The operator's own colors are declared after the stylesheet, so they
    // win over the embedded defaults instead of being overridden by them.
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{}</title>
{favicon}
<style>
{css}
:root{{--site-primary:{};--site-accent:{}}}
</style>
</head>
<body>
<div class="site-shell">
<header class="site-header">
<div class="site-identity">{logo}<div class="site-brand-text"><a class="site-brand" href="/site">{brand}</a>{tagline}</div></div>
{actions}
</header>
{navigation}
<main class="site-main">{body}</main>
{footer}
</div>
</body>
</html>
"#,
        html_escape(title),
        html_escape(&primary),
        html_escape(&accent),
    )
}

/// The page footer.
///
/// The footer links only to the code-owned documentation, which is always
/// mounted, so it never points at a page the operator has withdrawn.
fn render_footer(brand: &str, tagline: &str, registration_page: bool) -> String {
    let links = if registration_page {
        r#"<a href="/site">Back to site</a>"#
    } else {
        r#"<a href="/site/docs">Documentation</a><a href="/site/docs/troubleshooting">Troubleshooting</a>"#
    };
    let tagline = if tagline.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="site-footer-tagline">{}</span>"#,
            html_escape(tagline)
        )
    };
    format!(
        r#"<footer class="site-footer"><span class="site-footer-brand">{brand}</span>{tagline}<span class="site-footer-links">{links}</span></footer>"#
    )
}

fn theme_color(effective: &str, snapshot: &str, default: &str) -> String {
    if !effective.trim().is_empty() {
        effective.to_owned()
    } else if !snapshot.trim().is_empty() {
        snapshot.to_owned()
    } else {
        default.to_owned()
    }
}
