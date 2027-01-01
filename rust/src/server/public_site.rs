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

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::{
    Extension,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};

use serde::Deserialize;

use super::{
    AppState,
    dashboard::{
        PeriodQuery, apply_public_html_security_headers, html_escape, public_html_response,
    },
};
use crate::{
    public_offering::PublishedRead,
    public_site::{PublicSiteBranding, SITE_CSS},
    public_site_content::{
        EffectiveBranding, EffectivePage, PublicSitePage, PublicSiteState, appearance_overrides,
        body_paragraphs, default_page, effective_branding, effective_page, listed_plans,
        read_markdown_page,
    },
    public_site_docs::{
        DOC_INDEX_SUMMARY, DOC_INDEX_TITLE, DOC_TOPICS, DocBlock, DocTopic, with_origin,
    },
    public_stats::PUBLIC_WEEK_SERIES_MODEL_LIMIT,
    theme::{PublicPalette, public_palette, public_palette_css, resolve_public_theme},
};

static PUBLIC_STATS_READ_BUDGET: std::sync::OnceLock<crate::public_stats::PublicStatsReadBudget> =
    std::sync::OnceLock::new();

/// The model family's mounted directory.
///
/// The router mounts this path, the navigation links to it, the sitemap lists
/// it, and every per-model page hangs beneath it. One named path keeps the
/// public surface from advertising a family it does not serve.
pub(crate) const MODEL_DIRECTORY_PATH: &str = "/site/models";

/// The comparison page's path, beneath the model family's directory.
pub(crate) const MODEL_COMPARISON_PATH: &str = "/site/models/compare";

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
    headers: HeaderMap,
) -> Response {
    let operator = session
        .as_ref()
        .is_some_and(|extension| extension.0.role == "admin");
    if operator && state.server.dashboard_enabled {
        return super::dashboard::overview_page(state, query).await;
    }
    site_landing(State(state), headers).await
}

/// The landing page.
pub(in crate::server) async fn site_landing(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some(page) = site.page("home") else {
        return not_found();
    };
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    stamp_page(&page, &mut validator);
    conditional_public_html_response(
        || {
            let navigation = navigation_markup(&site, "/site");
            let content = render_home(
                &page,
                &site.branding,
                site.pages.as_deref(),
                registration_available,
                site.origin.as_deref(),
            );
            render_shell(
                &PageIdentity::stored(&page, &site.branding),
                &content,
                &site,
                &navigation,
                registration_available,
                false,
            )
        },
        &validator.tag(),
        &headers,
    )
}

/// The query parameter parsed by the public statistics page.
///
/// This is deliberately separate from the console's operator-facing period
/// query. Unknown fields and duplicate period values are refused.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicStatsPeriodQuery {
    period: Option<String>,
}

/// Read the raw query once, distinguishing an absent parameter from a refused
/// value before any statistics projection is requested.
fn requested_public_stats_period(
    uri: &Uri,
) -> Result<crate::public_stats::PublicPeriod, crate::public_stats::PublicPeriodError> {
    let Some(raw_query) = uri.query() else {
        return Ok(crate::public_stats::PublicPeriod::default_period());
    };
    if raw_query.is_empty() {
        return Err(crate::public_stats::PublicPeriodError::Empty);
    }
    let Query(query) = Query::<PublicStatsPeriodQuery>::try_from_uri(uri)
        .map_err(|_| crate::public_stats::PublicPeriodError::Malformed)?;
    match query.period {
        Some(token) => crate::public_stats::PublicPeriod::from_token(&token),
        None => Ok(crate::public_stats::PublicPeriod::default_period()),
    }
}

/// The public statistics page.
pub(in crate::server) async fn site_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
    uri: Uri,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some(page) = site.page("stats") else {
        return not_found();
    };
    let navigation = navigation_markup(&site, "/site/stats");
    let registration_available = state.server.registration().is_some();
    let page_copy = render_paragraphs(&page.body);

    if !site
        .state
        .as_ref()
        .is_some_and(|stored| stored.stats_enabled)
    {
        let content =
            format!(r#"{page_copy}<p class="site-note">Statistics are not published.</p>"#);
        let body = render_stats_page(&page, &content, "");
        return public_html_response(render_shell(
            &PageIdentity::stored(&page, &site.branding),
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
            r#"{page_copy}<p class="site-note" role="alert">Public statistics are temporarily limited. Try again later.</p>"#
        );
        let body = render_stats_page(&page, &content, "");
        let html = render_shell(
            &PageIdentity::stored(&page, &site.branding),
            &body,
            &site,
            &navigation,
            registration_available,
            false,
        );
        return html_status_response(StatusCode::TOO_MANY_REQUESTS, html);
    }

    let period = match requested_public_stats_period(&uri) {
        Ok(period) => period,
        Err(_) => {
            let content = format!(
                r#"{page_copy}{}<p class="site-note" role="alert">The period was not understood; choose one of the listed periods.</p>"#,
                render_period_control(crate::public_stats::PublicPeriod::default_period())
            );
            let body = render_stats_page(&page, &content, "");
            let html = render_shell(
                &PageIdentity::stored(&page, &site.branding),
                &body,
                &site,
                &navigation,
                registration_available,
                false,
            );
            return html_status_response(StatusCode::BAD_REQUEST, html);
        }
    };

    let lease = match state.runtime.acquire().await {
        Ok(lease) => lease,
        Err(_) => {
            tracing::warn!("public statistics generation unavailable; figures are omitted");
            let content = format!(
                r#"{page_copy}{}<p class="site-note">Statistics are temporarily unavailable; figures are not shown.</p>"#,
                render_period_control(period)
            );
            let body = render_stats_page(&page, &content, "");
            return public_html_response(render_shell(
                &PageIdentity::stored(&page, &site.branding),
                &body,
                &site,
                &navigation,
                registration_available,
                false,
            ));
        }
    };
    let config = lease.generation().config();
    let stats = match crate::public_stats::cached_for_period(
        &state.database,
        period,
        &config.public_stats.model_authors,
    )
    .await
    {
        Ok(stats) => stats,
        Err(_) => {
            tracing::warn!("public statistics read failed; figures are omitted");
            let content = format!(
                r#"{page_copy}{}<p class="site-note">Statistics are temporarily unavailable; figures are not shown.</p>"#,
                render_period_control(period)
            );
            let body = render_stats_page(&page, &content, "");
            return public_html_response(render_shell(
                &PageIdentity::stored(&page, &site.branding),
                &body,
                &site,
                &navigation,
                registration_available,
                false,
            ));
        }
    };
    let model_ids = stats
        .models
        .iter()
        .map(|model| model.model_id.clone())
        .collect::<Vec<_>>();
    let hidden_sources = config
        .model_info
        .overrides
        .iter()
        .filter(|(_, override_config)| override_config.hide_benchmark_sources)
        .map(|(model_id, _)| model_id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    let benchmarks =
        crate::public_stats::public_benchmarks(&state.database, &model_ids, &hidden_sources).await;

    let published = published_models(&state, site.currency_label(), PublishedRead::Directory)
        .await
        .map(|page| page.models);
    if published.is_none() {
        tracing::warn!("public statistics model labels unavailable; identifiers are shown");
    }
    let body = render_stats_page(
        &page,
        &format!(r#"{page_copy}{}"#, render_stats_lead(&stats)),
        &render_stats_sections(&stats, &benchmarks, published.as_ref()),
    );
    public_html_response(render_shell(
        &PageIdentity::stored(&page, &site.branding),
        &body,
        &site,
        &navigation,
        registration_available,
        false,
    ))
}

/// The public directory of the models this instance publishes.
///
/// The directory is the entry point of the page family: it lists every
/// published model in the operator's order with a compact fact line, and
/// every listed model has a page of its own.
pub(in crate::server) async fn site_models(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    // The directory is the offering, not the statistics page: the operator's
    // statistics switch governs the traffic figures, not the models this
    // instance publishes.
    if !public_stats_read_admitted(&state, &headers, peer.as_ref()) {
        return public_model_message(
            &site,
            StatusCode::TOO_MANY_REQUESTS,
            "Model statistics are temporarily limited. Try again later.",
            state.server.registration().is_some(),
        );
    }
    let Some(page) =
        published_models(&state, site.currency_label(), PublishedRead::Directory).await
    else {
        return public_site_unavailable();
    };
    let published = page.models;
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    published.stamp_directory(&mut validator);
    conditional_public_html_response(
        || {
            let body = render_model_directory(&published);
            model_page_response(
                &site,
                "Models",
                "The models this instance publishes.",
                MODEL_DIRECTORY_PATH,
                &body,
                registration_available,
            )
        },
        &validator.tag(),
        &headers,
    )
}

/// A public page for one model in the published trailing-week leaderboard.
///
/// The path extractor decodes its one segment once. The resulting identifier
/// is never reflected or queried directly: it must match both the bounded
/// published week and the current generation's catalog.
pub(in crate::server) async fn site_model(
    State(state): State<AppState>,
    Path(model_id): Path<String>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    // The operator's statistics switch governs the traffic figures. A
    // published model keeps its page either way: the page says so when the
    // figures are withheld.
    let figures_published = site
        .state
        .as_ref()
        .is_some_and(|stored| stored.stats_enabled);
    if !public_stats_read_admitted(&state, &headers, peer.as_ref()) {
        return public_model_message(
            &site,
            StatusCode::TOO_MANY_REQUESTS,
            "Model statistics are temporarily limited. Try again later.",
            state.server.registration().is_some(),
        );
    }
    let stats = if figures_published {
        match crate::public_stats::cached(&state.database).await {
            Ok(stats) => Some(stats),
            Err(_) => {
                tracing::warn!("public model statistics read failed; model figures are omitted");
                return public_model_message(
                    &site,
                    StatusCode::OK,
                    "Model statistics are temporarily unavailable; figures are not shown.",
                    state.server.registration().is_some(),
                );
            }
        }
    } else {
        None
    };
    let Some(page) = published_models(
        &state,
        site.currency_label(),
        PublishedRead::Model(model_id.clone()),
    )
    .await
    else {
        return public_site_unavailable();
    };
    let published = page.models;
    // The identifier is checked against the published set and is never
    // reflected: an unpublished model answers with the uniform unknown-model
    // response.
    if !published.is_published(&model_id) {
        return not_found();
    }
    let benchmarks = page.benchmarks;
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    stamp_published_figures(stats.as_deref(), &mut validator);
    published.stamp_model(
        &model_id,
        benchmark_group(&benchmarks, &model_id),
        &mut validator,
    );
    conditional_public_html_response(
        || {
            render_model_page(
                &site,
                stats.as_deref(),
                &published,
                &model_id,
                &benchmarks,
                registration_available,
            )
        },
        &validator.tag(),
        &headers,
    )
}

/// The fixed public comparison of two published models.
///
/// The only caller-controlled input is the bounded pair drawn from the
/// published vocabulary; an absent, unknown, or repeated identifier falls
/// back to the server's default pair and the pair is never reflected.
pub(in crate::server) async fn site_model_compare(
    State(state): State<AppState>,
    uri: Uri,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let figures_published = site
        .state
        .as_ref()
        .is_some_and(|stored| stored.stats_enabled);
    if !public_stats_read_admitted(&state, &headers, peer.as_ref()) {
        return public_model_message(
            &site,
            StatusCode::TOO_MANY_REQUESTS,
            "Model statistics are temporarily limited. Try again later.",
            state.server.registration().is_some(),
        );
    }
    let requested = requested_comparison_pair(&uri);
    let Some(page) = published_models(
        &state,
        site.currency_label(),
        PublishedRead::Comparison(requested),
    )
    .await
    else {
        return public_site_unavailable();
    };
    let published = page.models;
    // Both sides resolve against the published vocabulary inside the
    // published-set acquisition; an absent, unknown, or repeated identifier
    // falls back to the server's default.
    let Some((first, second)) = page.comparison_pair else {
        return not_found();
    };
    let benchmarks = page.benchmarks;
    let stats = if figures_published {
        match crate::public_stats::cached(&state.database).await {
            Ok(stats) => Some(stats),
            Err(_) => {
                tracing::warn!("public model comparison read failed; figures are omitted");
                return public_model_message(
                    &site,
                    StatusCode::OK,
                    "Model statistics are temporarily unavailable; figures are not shown.",
                    state.server.registration().is_some(),
                );
            }
        }
    } else {
        None
    };
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    stamp_published_figures(stats.as_deref(), &mut validator);
    published.stamp_comparison(&first, &second, &benchmarks, &mut validator);
    conditional_public_html_response(
        || {
            render_model_comparison(
                &site,
                stats.as_deref(),
                &published,
                &first,
                &second,
                &benchmarks,
                registration_available,
            )
        },
        &validator.tag(),
        &headers,
    )
}

/// The public pricing page.
///
/// The page states the offer a listed plan grants and the metered rate the
/// active tariff revision charges. Both projections are provider-free: the
/// offer carries caps and the rate carries a model and a price, never the
/// account that serves it.
pub(in crate::server) async fn site_pricing(State(state): State<AppState>) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some((page, copy)) = pricing_page(&site) else {
        return not_found();
    };
    let navigation = navigation_markup(&site, "/site/pricing");
    let published = published_models(&state, site.currency_label(), PublishedRead::Directory)
        .await
        .map(|page| page.models);
    if published.is_none() {
        tracing::warn!("public pricing model read unavailable; the rate table is omitted");
    }
    let registration_available = state.server.registration().is_some();
    let mut content = render_paragraphs(&copy);
    let plan_copy = match listed_plans(&state.database).await {
        Ok(plans) if plans.is_empty() => {
            "<p class=\"site-note\">No plans are currently published.</p>".to_owned()
        }
        Ok(plans) => render_plan_cards(&plans, site.currency_label(), registration_available),
        Err(_) => {
            tracing::warn!("public plan list read failed; the offer block is omitted");
            "<p class=\"site-note\">The public plan list is unavailable.</p>".to_owned()
        }
    };
    content.push_str(&plan_copy);
    if let Some(published) = published.as_ref()
        && !published.rates.is_empty()
    {
        content.push_str(&render_rate_table(published, site.currency_label()));
    }
    content.push_str(
        "<p class=\"site-note\">A listed price is published pricing and not an invoice, and a rate is a list price per million tokens rather than a charge to any visitor.</p>",
    );
    let body = render_page_content(&page, &content);
    public_html_response(render_shell(
        &PageIdentity::stored(&page, &site.branding),
        &body,
        &site,
        &navigation,
        registration_available,
        false,
    ))
}

/// The public about page.
pub(in crate::server) async fn site_about(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    informational_page(&state, "about", &headers).await
}

/// The public FAQ page.
pub(in crate::server) async fn site_faq(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    informational_page(&state, "faq", &headers).await
}

/// The public terms page.
pub(in crate::server) async fn site_terms(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    informational_page(&state, "terms", &headers).await
}

/// The public privacy page.
pub(in crate::server) async fn site_privacy(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    informational_page(&state, "privacy", &headers).await
}

/// The public quickstart page.
pub(in crate::server) async fn site_quickstart(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    informational_page(&state, "quickstart", &headers).await
}

/// The public documentation index.
pub(in crate::server) async fn site_docs_index(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    conditional_public_html_response(
        || {
            let navigation = navigation_markup(&site, "/site/docs");
            render_shell(
                &PageIdentity::page(DOC_INDEX_TITLE, DOC_INDEX_SUMMARY, "/site/docs"),
                &render_docs_index(site.origin.as_deref()),
                &site,
                &navigation,
                registration_available,
                false,
            )
        },
        &validator.tag(),
        &headers,
    )
}

/// The public quickstart documentation topic.
pub(in crate::server) async fn site_docs_quickstart(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    documentation_page(&state, "quickstart", &headers).await
}

/// The public API reference documentation topic.
pub(in crate::server) async fn site_docs_api(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    documentation_page(&state, "api", &headers).await
}

/// The public client setup documentation topic.
pub(in crate::server) async fn site_docs_clients(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    documentation_page(&state, "clients", &headers).await
}

/// The public models and routing documentation topic.
pub(in crate::server) async fn site_docs_models(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    documentation_page(&state, "models", &headers).await
}

/// The public plans and limits documentation topic.
pub(in crate::server) async fn site_docs_limits(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    documentation_page(&state, "limits", &headers).await
}

/// The public troubleshooting documentation topic.
pub(in crate::server) async fn site_docs_troubleshooting(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    documentation_page(&state, "troubleshooting", &headers).await
}

/// Render one documentation topic.
///
/// The topic vocabulary is compiled into the binary, so an unknown slug is
/// never a public page: it answers the same not-found page as any other
/// unknown path.
async fn documentation_page(state: &AppState, slug: &str, headers: &HeaderMap) -> Response {
    let Some(site) = site_content(state).await else {
        return public_site_unavailable();
    };
    let Some(topic) = crate::public_site_docs::topic(slug) else {
        return not_found();
    };
    let registration_available = state.server.registration().is_some();
    let path = crate::public_site_docs::topic_path(topic.slug).unwrap_or("/site/docs");
    // The topic vocabulary is code-owned, so folding the topic's own fields
    // keeps a topic page's validator tied to the document it renders.
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    validator.value("docs.slug", topic.slug);
    validator.value("docs.title", topic.title);
    validator.value("docs.summary", topic.summary);
    conditional_public_html_response(
        || {
            let navigation = navigation_markup(&site, path);
            render_shell(
                &PageIdentity::page(topic.title, topic.summary, path),
                &render_docs_topic(topic, site.origin.as_deref()),
                &site,
                &navigation,
                registration_available,
                false,
            )
        },
        &validator.tag(),
        headers,
    )
}

/// `/site/robots.txt`, the crawler policy for this instance.
///
/// The document is code-owned because it must describe the surface the router
/// actually mounts: the public prefix is allowed and everything else is
/// disallowed, so the console, the API, and the asset routes are never named
/// and never invited. The sitemap line appears only when the operator declared
/// an origin, because a relative sitemap is not a sitemap.
pub(in crate::server) async fn site_robots(State(state): State<AppState>) -> Response {
    discovery_response(
        "text/plain; charset=utf-8",
        render_robots(state.server.public_origin()),
    )
}

/// `/site/sitemap.xml`, the pages this instance publishes.
///
/// An instance that declared no origin serves none: every URL in a sitemap is
/// absolute, and the only origin this surface may name is the one the operator
/// declared.
pub(in crate::server) async fn site_sitemap(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> Response {
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let Some(origin) = site.origin.as_deref() else {
        return not_found();
    };
    let mut model_ids = Vec::new();
    let mut include_comparison = false;
    if site
        .state
        .as_ref()
        .is_some_and(|stored| stored.stats_enabled)
        && !public_stats_read_admitted(&state, &headers, peer.as_ref())
    {
        let mut response = discovery_response(
            "application/xml; charset=utf-8",
            render_sitemap(&site, origin, &model_ids, include_comparison),
        );
        *response.status_mut() = StatusCode::TOO_MANY_REQUESTS;
        return response;
    }
    // The model family comes from the offering, not from the statistics
    // switch: an instance whose operator withholds traffic figures still
    // publishes its model pages, and the sitemap describes what is served.
    match published_models(&state, site.currency_label(), PublishedRead::Sitemap).await {
        Some(page) => {
            let published = page.models;
            include_comparison = published.published_model_ids.len() >= 2;
            model_ids = published.published_model_ids;
        }
        None => {
            tracing::warn!("public model offering read failed; model sitemap entries are omitted");
        }
    }
    discovery_response(
        "application/xml; charset=utf-8",
        render_sitemap(&site, origin, &model_ids, include_comparison),
    )
}

/// Apply the public statistics peer budget to another disclosure of the
/// same cached projection.
fn public_stats_read_admitted(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<&Extension<eggserve_server::interop::ConnectionInfoExt>>,
) -> bool {
    let connection = peer.map(|extension| &extension.0.0);
    let peer_ip = super::auth::throttle_peer_ip(connection, headers, &state.server);
    matches!(
        PUBLIC_STATS_READ_BUDGET
            .get_or_init(crate::public_stats::PublicStatsReadBudget::new)
            .check(peer_ip),
        crate::public_stats::PublicStatsReadVerdict::Admitted
    )
}

/// The published model set and the facts this instance holds for it.
///
/// The set is the operator's declaration intersected with the models this
/// instance can currently serve. It is never derived from the catalog, from
/// discovery, or from traffic, and an unreadable store fails the surface
/// closed rather than falling back to the catalog.
struct PublishedModels {
    /// The published model ids, in the operator's order.
    published_model_ids: Vec<String>,
    /// The durable catalog rows, keyed by model id.
    rows: BTreeMap<String, crate::db::CatalogModel>,
    /// The stored operator display names, keyed by model id.
    stored_display_names: BTreeMap<String, String>,
    /// The configured operator display names, keyed by model id.
    configured_display_names: BTreeMap<String, String>,
    /// The published rates, keyed by model id.
    rates: BTreeMap<String, crate::public_site_content::PublicRate>,
    /// The operator's author map.
    authors: BTreeMap<String, String>,
    /// The currency label, when the operator set one.
    currency_label: Option<String>,
    /// The operator's metadata overlay, keyed by model id.
    overlays: BTreeMap<String, crate::routing_policy::ModelMetadataOverride>,
    /// The catalog's effective limits, keyed by model id.
    limits: BTreeMap<String, crate::catalog::EffectiveModelLimits>,
    /// The catalog's capabilities, keyed by model id.
    capabilities: BTreeMap<String, crate::catalog::ModelCapabilities>,
    /// The provider's raw row, keyed by model id.
    source_metadata: BTreeMap<String, serde_json::Value>,
}

impl PublishedModels {
    /// Whether the operator publishes this model and this instance can serve it.
    fn is_published(&self, model_id: &str) -> bool {
        self.published_model_ids
            .iter()
            .any(|published| published == model_id)
    }

    /// The fact inputs for one published model.
    ///
    /// The benchmark rows are the model's own publishable rows: the fact
    /// sheet and the benchmark table below it must read from the same rows,
    /// so a fact never contradicts the section under it.
    fn fact_input<'a>(
        &'a self,
        model_id: &'a str,
        benchmarks: &'a [crate::public_stats::PublicBenchmark],
    ) -> crate::public_model_facts::ModelFactInput<'a> {
        let row = self.rows.get(model_id);
        crate::public_model_facts::ModelFactInput {
            model_id,
            display_name: row.and_then(|row| row.display_name.as_deref()),
            stored_display_name: self.stored_display_names.get(model_id).map(String::as_str),
            configured_display_name: self
                .configured_display_names
                .get(model_id)
                .map(String::as_str),
            overlay: self.overlays.get(model_id),
            limits: self.limits.get(model_id),
            capabilities: self.capabilities.get(model_id),
            source_metadata: self.source_metadata.get(model_id),
            author: self.authors.get(model_id).map(String::as_str),
            rate: self.rates.get(model_id),
            benchmarks,
            first_seen_at: row.map(|row| row.first_seen_at.as_str()),
            currency_label: self.currency_label.as_deref(),
        }
    }

    /// The published facts for one model.
    fn model_facts(
        &self,
        model_id: &str,
        benchmarks: &[crate::public_stats::PublicBenchmark],
    ) -> Vec<crate::public_model_facts::Fact> {
        crate::public_model_facts::model_facts(&self.fact_input(model_id, benchmarks))
    }

    /// The compact line for one model.
    ///
    /// The list form carries no benchmark row: the directory stays a bounded
    /// read and a bounded line.
    fn fact_line(&self, model_id: &str) -> crate::public_model_facts::ModelFactLine {
        crate::public_model_facts::model_fact_line(&self.fact_input(model_id, &[]))
    }

    /// The public label of a model in the current offering, or its identifier.
    fn display_name(&self, model_id: &str) -> String {
        if !self.is_published(model_id) {
            return model_id.to_owned();
        }
        let name = self.fact_line(model_id).display_name;
        if name == crate::public_model_facts::UNKNOWN || name.trim().is_empty() {
            model_id.to_owned()
        } else {
            name
        }
    }

    /// Fold the offering, the catalog facts, and the rates one page renders.
    ///
    /// The directory renders one bounded fact line per published model, so the
    /// lines it renders are the rows this validator folds. Any change to a
    /// rendered figure changes the validator on the next request.
    fn stamp_directory(&self, validator: &mut PageValidator) {
        for model_id in &self.published_model_ids {
            let line = self.fact_line(model_id);
            validator.value("directory.model_id", &line.model_id);
            validator.value("directory.display_name", &line.display_name);
            validator.value("directory.author", &line.author);
            validator.value("directory.context", &line.context);
            validator.value("directory.output", &line.output);
            validator.value("directory.price", &line.price);
        }
    }

    /// Fold one model page's facts and its benchmark group.
    fn stamp_model(
        &self,
        model_id: &str,
        group: Option<&crate::public_stats::PublicModelBenchmarks>,
        validator: &mut PageValidator,
    ) {
        validator.value("model.model_id", model_id);
        for fact in &self.model_facts(model_id, benchmark_rows(group)) {
            validator.value("fact.key", fact.key);
            validator.value("fact.label", fact.label);
            validator.value("fact.class", fact.class.label());
            validator.value("fact.value", &fact.value);
            validator.value("fact.source", fact.source.as_deref().unwrap_or(""));
            validator.flag("fact.known", fact.known);
        }
        stamp_benchmarks(group, validator);
    }

    /// Fold the pair a comparison renders, with each side's own rows.
    fn stamp_comparison(
        &self,
        first: &str,
        second: &str,
        benchmarks: &[crate::public_stats::PublicModelBenchmarks],
        validator: &mut PageValidator,
    ) {
        // Both selects render one option per published model in the operator's
        // order, so membership or order changes must invalidate the page even
        // when the selected pair is unchanged.
        for model_id in &self.published_model_ids {
            validator.value("comparison.option", model_id);
            validator.value("comparison.option_label", &self.display_name(model_id));
            validator.value("comparison.option_value", &percent_encode(model_id));
        }
        for model_id in [first, second] {
            validator.value("comparison.model_id", model_id);
            validator.value("comparison.model_label", &self.display_name(model_id));
            let group = benchmark_group(benchmarks, model_id);
            for fact in &self.model_facts(model_id, benchmark_rows(group)) {
                validator.value("fact.key", fact.key);
                validator.value("fact.label", fact.label);
                validator.value("fact.value", &fact.value);
                validator.flag("fact.known", fact.known);
            }
        }
        for group in benchmarks {
            validator.value("comparison.group", &group.model_id);
            validator.value(
                "comparison.benchmark_model",
                &self.display_name(&group.model_id),
            );
            stamp_benchmarks(Some(group), validator);
        }
    }
}

/// The configured operator display names for the published offering.
///
/// Only a non-blank configured value counts; the published precedence in
/// `public_model_facts::resolve_display_name` decides whether it wins.
fn configured_display_names(
    model_info: &crate::config::ModelInfoConfig,
    published_model_ids: &[String],
) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    for model_id in published_model_ids {
        if let Some(name) = model_info
            .overrides
            .get(model_id)
            .and_then(|override_| override_.display_name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            names.insert(model_id.clone(), name.to_owned());
        }
    }
    names
}

/// The benchmark group of one model within a page's bounded read.
///
/// The group is the model's own entry, so a page reads one model's rows and
/// never another model's.
fn published_model_label(published: Option<&PublishedModels>, model_id: &str) -> String {
    published.map_or_else(
        || model_id.to_owned(),
        |models| models.display_name(model_id),
    )
}

fn benchmark_scalar(score: f64) -> String {
    if score.is_finite() {
        score.to_string()
    } else {
        "—".to_owned()
    }
}

fn benchmark_group<'a>(
    groups: &'a [crate::public_stats::PublicModelBenchmarks],
    model_id: &str,
) -> Option<&'a crate::public_stats::PublicModelBenchmarks> {
    groups.iter().find(|group| group.model_id == model_id)
}

/// Fold one model's third-party benchmark rows into a validator.
/// Fold the cached figures a model page or a comparison renders.
///
/// The figures come from the statistics cache's own single-flight snapshot,
/// whose timestamp says when it was generated. Folding that identity means a
/// refreshed snapshot changes the validator, and a page whose figures are
/// withheld states so instead. The statistics cache itself is untouched.
fn stamp_published_figures(
    stats: Option<&crate::public_stats::PublicStats>,
    validator: &mut PageValidator,
) {
    match stats {
        Some(stats) => {
            validator.flag("stats.published", true);
            validator.value("stats.generated_at", &stats.generated_at);
            validator.value("stats.window_seconds", &stats.window_seconds.to_string());
            validator.value("stats.totals.requests", &stats.totals.requests.to_string());
        }
        None => validator.flag("stats.published", false),
    }
}

/// Fold one model's benchmark visibility state and raw rows into a validator.
fn stamp_benchmarks(
    group: Option<&crate::public_stats::PublicModelBenchmarks>,
    validator: &mut PageValidator,
) {
    validator.flag(
        "benchmark.sources_hidden",
        group.is_some_and(|group| group.sources_hidden),
    );
    let Some(group) = group else {
        return;
    };
    for row in &group.benchmarks {
        validator.value("benchmark.name", &row.name);
        validator.value("benchmark.score", &row.score.to_bits().to_string());
        validator.value("benchmark.source", &row.source);
        validator.value("benchmark.observed_age", &row.observed_age);
    }
}

/// The publishable benchmark rows of one group.
///
/// A model with no group, or one whose sources the operator hid, publishes
/// no row.
fn benchmark_rows(
    group: Option<&crate::public_stats::PublicModelBenchmarks>,
) -> &[crate::public_stats::PublicBenchmark] {
    group.map_or(&[], |group| group.benchmarks.as_slice())
}

/// One page's published-set inputs: the model facts and the benchmark rows
/// the page renders, both from the same gate acquisition.
struct PublishedPage {
    /// The published set and the facts this instance holds for it.
    models: PublishedModels,
    /// The page's benchmark groups, in the requested order.
    benchmarks: Vec<crate::public_stats::PublicModelBenchmarks>,
    /// The resolved comparison pair, when the page asked for one.
    comparison_pair: Option<(String, String)>,
}
/// The catalog rows a page parses for its rendered facts.
///
/// The directory renders one fact line per published model, so it parses the
/// published rows. A model page parses only that model's row and a comparison
/// parses only the resolved pair; the sitemap reads no catalog fact at all.
/// Because the identifier list is page-bounded, a large catalog never causes
/// a whole-catalog parse and a single-model page never parses another row.
fn catalog_rows_to_parse(
    read: &PublishedRead,
    published_model_ids: &[String],
    comparison_pair: Option<&(String, String)>,
) -> Vec<String> {
    match read {
        PublishedRead::Directory => published_model_ids.to_vec(),
        PublishedRead::Sitemap => Vec::new(),
        PublishedRead::Model(model_id) => {
            if published_model_ids
                .iter()
                .any(|published| published == model_id)
            {
                vec![model_id.clone()]
            } else {
                Vec::new()
            }
        }
        PublishedRead::Comparison(_) => comparison_pair
            .map(|(first, second)| vec![first.clone(), second.clone()])
            .unwrap_or_default(),
    }
}

/// Read the published model set and the facts this instance holds for it.
///
/// The reads are fixed in number: one offering read, one durable catalog read,
/// one rate projection, the page's bounded benchmark read when it asked for
/// one, and the in-memory catalog and policy snapshots. They do not grow with
/// the size of the published set, and they share one gate acquisition.
async fn published_models(
    state: &AppState,
    currency_label: Option<&str>,
    read: PublishedRead,
) -> Option<PublishedPage> {
    let lease = state.runtime.acquire().await.ok()?;
    let inference = lease.generation().inference();
    let policy = inference.routing_policy_snapshot().await.ok()?;
    let servable = inference.servable_model_ids(&policy, None);
    let config = lease.generation().config();
    let authors = config.public_stats.model_authors.clone();
    let hidden_benchmark_sources = config
        .model_info
        .overrides
        .iter()
        .filter(|(_, override_config)| override_config.hide_benchmark_sources)
        .map(|(model_id, _)| model_id.clone())
        .collect::<BTreeSet<String>>();
    let read_for_parse = read.clone();
    // One typed operation preserves the shared acquisition for stored model
    // inputs and fresh rates. Benchmark JSON parsing remains after the gate.
    let inputs = crate::db::domains::public_read_models::published_page_inputs(
        &state.database,
        &servable,
        read,
        &hidden_benchmark_sources,
    )
    .await
    .ok()?;
    let declared = inputs.declared_model_ids?;
    let rows = inputs.catalog_models?;
    let rates = inputs.rates?;
    let stored_display_names = inputs.stored_display_names.unwrap_or_default();
    let offering = crate::public_offering::published_from_declared(declared, &servable).ok()?;
    let configured_display_names =
        configured_display_names(&config.model_info, &offering.published_model_ids);
    let benchmarks = inputs.benchmarks.unwrap_or_default();
    let comparison_pair = inputs.comparison_pair;
    let parse_ids = catalog_rows_to_parse(
        &read_for_parse,
        &offering.published_model_ids,
        comparison_pair.as_ref(),
    );
    let mut overlays = BTreeMap::new();
    let mut limits = BTreeMap::new();
    for model_id in &offering.published_model_ids {
        if let Some(overlay) = policy.metadata_override(model_id, None) {
            overlays.insert(model_id.clone(), overlay.clone());
        }
        if let Some(effective) = inference
            .router_handle()
            .effective_model_limits(model_id, None)
        {
            limits.insert(model_id.clone(), effective);
        }
    }
    let rows = rows
        .into_iter()
        .map(|row| (row.model_id.clone(), row))
        .collect::<BTreeMap<String, crate::db::CatalogModel>>();
    let rates = rates
        .into_iter()
        .map(|rate| (rate.model_id.clone(), rate))
        .collect::<BTreeMap<String, crate::public_site_content::PublicRate>>();
    let (capabilities, source_metadata) = parse_published_facts(&rows, &parse_ids);
    Some(PublishedPage {
        models: PublishedModels {
            published_model_ids: offering.published_model_ids,
            rows,
            stored_display_names,
            configured_display_names,
            rates,
            authors,
            currency_label: currency_label.map(str::to_owned),
            overlays,
            limits,
            capabilities,
            source_metadata,
        },
        benchmarks,
        comparison_pair,
    })
}

/// One authorized model's public label and link path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::server) struct PublishedMemberModel {
    /// The public display name resolved by the shared published projection.
    pub display_name: String,
    /// The percent-encoded path of the model's public page.
    pub path: String,
}

/// The bounded published projection of a member's authorized model ids.
///
/// Returns only the authorized ids that are in the declared public offering
/// intersected with the servable set. Each value carries the public display
/// name resolved by the same published projection the public pages render and
/// the percent-encoded model path. The read reuses the caller's generation
/// lease and routing policy snapshot so the request keeps one gate
/// acquisition, and it reads the existing one-acquisition offering/catalog
/// inputs with no benchmark query and no per-model query.
///
/// A projection read failure, or a closed deployment profile whose public
/// model surface is not mounted, returns `None`; callers then render
/// identifier-only entries with no public link or display name.
pub(in crate::server) async fn published_member_models(
    state: &AppState,
    lease: &crate::runtime_lifecycle::GenerationLease,
    routing_policy: &crate::routing_policy::RoutingPolicySnapshot,
    authorized_model_ids: &[String],
) -> Option<BTreeMap<String, PublishedMemberModel>> {
    if !state.server.deployment_profile.is_operator_public() {
        return None;
    }
    if authorized_model_ids.is_empty() {
        return Some(BTreeMap::new());
    }
    let inference = lease.generation().inference();
    let config = lease.generation().config();
    let servable = inference.servable_model_ids(routing_policy, None);
    let hidden_sources: BTreeSet<String> = BTreeSet::new();
    let inputs = crate::db::domains::public_read_models::published_page_inputs(
        &state.database,
        &servable,
        PublishedRead::Directory,
        &hidden_sources,
    )
    .await
    .ok()?;
    let declared = inputs.declared_model_ids?;
    let catalog = inputs.catalog_models?;
    let rates = inputs.rates?;
    let stored_display_names = inputs.stored_display_names.unwrap_or_default();
    let offering = crate::public_offering::published_from_declared(declared, &servable).ok()?;
    let configured_display_names =
        configured_display_names(&config.model_info, &offering.published_model_ids);
    let rows = catalog
        .into_iter()
        .map(|row| (row.model_id.clone(), row))
        .collect::<BTreeMap<String, crate::db::CatalogModel>>();
    let rates = rates
        .into_iter()
        .map(|rate| (rate.model_id.clone(), rate))
        .collect::<BTreeMap<String, crate::public_site_content::PublicRate>>();
    let mut overlays = BTreeMap::new();
    let mut limits = BTreeMap::new();
    for model_id in &offering.published_model_ids {
        if let Some(overlay) = routing_policy.metadata_override(model_id, None) {
            overlays.insert(model_id.clone(), overlay.clone());
        }
        if let Some(effective) = inference
            .router_handle()
            .effective_model_limits(model_id, None)
        {
            limits.insert(model_id.clone(), effective);
        }
    }
    let (capabilities, source_metadata) =
        parse_published_facts(&rows, &offering.published_model_ids);
    let published = PublishedModels {
        published_model_ids: offering.published_model_ids,
        rows,
        stored_display_names,
        configured_display_names,
        rates,
        authors: config.public_stats.model_authors.clone(),
        currency_label: None,
        overlays,
        limits,
        capabilities,
        source_metadata,
    };
    let authorized: BTreeSet<&str> = authorized_model_ids.iter().map(String::as_str).collect();
    let projected = published
        .published_model_ids
        .iter()
        .filter(|model_id| authorized.contains(model_id.as_str()))
        .map(|model_id| {
            (
                model_id.clone(),
                PublishedMemberModel {
                    display_name: published.display_name(model_id),
                    path: model_page_path(model_id),
                },
            )
        })
        .collect();
    Some(projected)
}

/// Parse the catalog's JSON only for the rows a rendered page reads.
///
/// A large catalog never causes a whole-catalog parse, and a page that reads
/// one row or a pair never parses the whole published set: the caller passes
/// the page-bounded row identifiers its rendered facts use. A malformed value
/// stays absent, exactly as it does when the whole catalog were parsed, and a
/// row with no durable row stays absent.
fn parse_published_facts(
    rows: &BTreeMap<String, crate::db::CatalogModel>,
    model_ids: &[String],
) -> (
    BTreeMap<String, crate::catalog::ModelCapabilities>,
    BTreeMap<String, serde_json::Value>,
) {
    let mut capabilities = BTreeMap::new();
    let mut source_metadata = BTreeMap::new();
    for model_id in model_ids {
        let Some(row) = rows.get(model_id) else {
            continue;
        };
        if let Ok(parsed) =
            serde_json::from_str::<crate::catalog::ModelCapabilities>(&row.capabilities)
        {
            capabilities.insert(row.model_id.clone(), parsed);
        }
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&row.source_metadata) {
            source_metadata.insert(row.model_id.clone(), parsed);
        }
    }
    (capabilities, source_metadata)
}

/// The two identifiers a comparison request asks for.
///
/// The values are decoded, never reflected: an identifier that is absent,
/// unknown, or repeated falls back to the server's default pair.
fn requested_comparison_pair(uri: &Uri) -> [Option<String>; 2] {
    let mut requested: [Option<String>; 2] = [None, None];
    let mut seen = [false; 2];
    let Some(query) = uri.query() else {
        return requested;
    };
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let index = match key {
            "model_a" => 0,
            "model_b" => 1,
            _ => continue,
        };
        if seen[index] {
            requested[index] = None;
        } else {
            seen[index] = true;
            requested[index] = Some(percent_decode(value));
        }
    }
    requested
}

/// Percent-encode one value for a query string or path segment.
pub(in crate::server) fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Decode one percent-encoded query value.
///
/// Operates on bytes only: a query value is caller-controlled arbitrary UTF-8,
/// so a multibyte character beside a `%` escape must never make a string slice
/// fall inside a character.
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                match (hex_nibble(bytes[index + 1]), hex_nibble(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        decoded.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Build a model route from a trusted published identifier, encoding its
/// UTF-8 bytes once as one path segment.
fn model_page_path(model_id: &str) -> String {
    let mut segment = percent_encode(model_id);
    // The fixed comparison page owns the literal `compare` segment, so a
    // published model with that identifier encodes its first byte. The router
    // matches the raw segment and `Path` decodes it once back to the
    // identifier, so the model page and the comparison page stay distinct.
    if segment == "compare" {
        segment.replace_range(..1, "%63");
    }
    let mut path = String::from(MODEL_DIRECTORY_PATH);
    path.push('/');
    path.push_str(&segment);
    path
}

/// The crawler policy, rendered.
fn render_robots(origin: Option<&str>) -> String {
    let mut document = String::from("User-agent: *\nAllow: /site\nDisallow: /\n");
    if let Some(origin) = origin {
        document.push_str(&format!("\nSitemap: {origin}/site/sitemap.xml\n"));
    }
    document
}

/// The sitemap, rendered.
///
/// The set is the mounted page set: every enabled stored page at its own
/// route, the documentation index, the six code-owned topics, and the bounded
/// model pages the instance currently publishes.
fn render_sitemap(
    site: &SiteContent,
    origin: &str,
    model_ids: &[String],
    include_comparison: bool,
) -> String {
    let mut document = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#,
    );
    for path in sitemap_paths(site, model_ids, include_comparison) {
        document.push_str(&format!(
            "<url><loc>{}</loc></url>",
            html_escape(format!("{origin}{path}"))
        ));
    }
    document.push_str("</urlset>");
    document
}

/// The paths the sitemap lists, in navigation order.
///
/// The set is the mounted page set: every enabled stored page at its own
/// route, the documentation index, the six code-owned topics, the operator's
/// own enabled pages, and the bounded model pages this instance publishes.
fn sitemap_paths(
    site: &SiteContent,
    model_ids: &[String],
    include_comparison: bool,
) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for slug in crate::public_site_content::PAGE_SLUGS {
        if !page_enabled(site.pages.as_deref(), slug) {
            continue;
        }
        let path = local_page_path(slug);
        if !paths.iter().any(|existing| existing == path) {
            paths.push(path.to_owned());
        }
    }
    let documentation = std::iter::once("/site/docs").chain(
        DOC_TOPICS
            .iter()
            .filter_map(|topic| crate::public_site_docs::topic_path(topic.slug)),
    );
    for path in documentation {
        if !paths.iter().any(|existing| existing == path) {
            paths.push(path.to_owned());
        }
    }
    // The model family is mounted under this profile, so the directory is
    // listed even when it publishes nothing.
    paths.push(MODEL_DIRECTORY_PATH.to_owned());
    if include_comparison {
        paths.push(MODEL_COMPARISON_PATH.to_owned());
    }
    for model_id in model_ids
        .iter()
        .take(crate::public_offering::PUBLIC_OFFERING_MODEL_LIMIT)
    {
        let path = model_page_path(model_id);
        if !paths.iter().any(|existing| existing == &path) {
            paths.push(path);
        }
    }
    // The operator's own pages come from the stored rows rather than from a
    // second list, so the sitemap cannot advertise a page this instance does
    // not serve, and it cannot miss one it does.
    for page in site.operator_pages.as_deref().unwrap_or_default() {
        if !page.enabled {
            continue;
        }
        let path = operator_page_path(&page.slug);
        if !paths.iter().any(|existing| existing == &path) {
            paths.push(path);
        }
    }
    paths
}

/// A discovery document response.
///
/// The document is code-owned text with no markup a visitor controls, so it
/// leaves under a policy that forbids every source and with a type stated
/// rather than sniffed.
fn discovery_response(content_type: &'static str, body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-store"),
            (
                axum::http::HeaderName::from_static("x-content-type-options"),
                "nosniff",
            ),
            (
                axum::http::HeaderName::from_static("content-security-policy"),
                "default-src 'none'; frame-ancestors 'none'",
            ),
        ],
        body,
    )
        .into_response()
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

/// Serve one operator asset, or the code-owned fallback icon.
///
/// A digest that is not the current one, or a slot with no asset, is a 404:
/// never another generation's bytes. The one exception is the favicon, which
/// has a code-owned fallback under a fixed name so a page is never icon-less.
/// A logo has no such default, because a stranger's logo is not a thing to
/// invent.
async fn asset_response(state: &AppState, digest: &str, slot: AssetSlot) -> Response {
    if matches!(slot, AssetSlot::Favicon) && digest == FALLBACK_FAVICON_DIGEST {
        return asset_body_response("image/svg+xml", fallback_favicon().into_bytes());
    }
    let Some(branding) = branding(state).await else {
        return public_site_unavailable();
    };
    let asset = match slot {
        AssetSlot::Logo => branding.logo.as_ref(),
        AssetSlot::Favicon => branding.favicon.as_ref(),
    };
    match asset {
        Some(asset) if asset.digest == digest => {
            asset_body_response(asset.media_type, asset.bytes.to_vec())
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The digest of the code-owned fallback icon.
///
/// An operator digest is a content hash, so this name collides with none of
/// them, and a fixed name is cacheable because the bytes behind it never
/// change.
pub(super) const FALLBACK_FAVICON_DIGEST: &str = "brand";

/// The icon response.
///
/// An operator asset is untrusted input: the media type comes from an
/// allowlist, the size is bounded, and the response forbids any execution
/// context so a hostile SVG cannot act as a document. A code-owned icon
/// leaves under the same headers, because a second policy for it would be a
/// second thing to get wrong.
fn asset_body_response(media_type: &'static str, bytes: Vec<u8>) -> Response {
    (
        [
            (header::CONTENT_TYPE, media_type),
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
        bytes,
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

/// A fresh validator for one visitor-independent public page.
///
/// The validator is a digest of the exact inputs the document renders, folded
/// here in one deterministic order. There is no TTL and no stale window, so a
/// changed input changes the validator on the next request; nothing is stored
/// across requests.
#[derive(Clone, Copy)]
pub(super) struct PageValidator {
    low: u64,
    high: u64,
}

/// The first folding prime, and the second's.
const VALIDATOR_PRIME: u64 = 0x0000_0100_0000_01b3;
const VALIDATOR_MIX_PRIME: u64 = 0xc2b2_ae3d_27d4_eb4f;

impl PageValidator {
    pub(super) fn new() -> Self {
        Self::with_presentation_revision(crate::public_site::PUBLIC_PRESENTATION_REVISION)
    }

    fn with_presentation_revision(revision: &str) -> Self {
        let mut validator = Self {
            low: 0xcbf2_9ce4_8422_2325,
            high: 0x9e37_79b9_7f4a_7c15,
        };
        validator.value("presentation_revision", revision);
        validator
    }

    /// The validator as the opaque tag a response carries.
    pub(super) fn tag(&self) -> String {
        format!("{:016x}{:016x}", self.low, self.high)
    }

    /// Fold one labelled value, length-prefixed so two fields cannot collide.
    fn value(&mut self, label: &str, value: &str) {
        self.bytes(label.as_bytes());
        self.bytes(&(value.len() as u64).to_le_bytes());
        self.bytes(value.as_bytes());
    }

    fn optional(&mut self, label: &str, value: Option<&str>) {
        self.value(
            &format!("{label}.declared"),
            if value.is_some() { "1" } else { "0" },
        );
        if let Some(value) = value {
            self.bytes(value.as_bytes());
        }
    }

    fn flag(&mut self, label: &str, value: bool) {
        self.value(label, if value { "1" } else { "0" });
    }

    fn number(&mut self, label: &str, value: i64) {
        self.value(label, &value.to_string());
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.low = fold(self.low, VALIDATOR_PRIME, bytes);
        self.high = fold(self.high, VALIDATOR_MIX_PRIME, bytes);
    }
}

fn fold(seed: u64, prime: u64, bytes: &[u8]) -> u64 {
    let mut hash = seed;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(prime);
    }
    hash
}

pub(super) struct SiteContent {
    pub(super) snapshot: Arc<PublicSiteBranding>,
    pub(super) branding: EffectiveBranding,
    state: Option<PublicSiteState>,
    pages: Option<Vec<PublicSitePage>>,
    /// The operator's own Markdown pages, as rows without their bodies.
    ///
    /// One bounded read serves the navigation, the footer, and the sitemap,
    /// and a page's body is read only for the page a visitor asked for. The
    /// rows are absent when the store cannot be read, and an absent store
    /// renders the site without operator pages rather than failing the page.
    operator_pages: Option<Vec<crate::public_site_content::MarkdownPageSummary>>,
    /// The palette the console's theme projects onto the public surface.
    pub(super) palette: PublicPalette,
    /// The origin this instance declared for absolute public URLs.
    ///
    /// Every canonical, social URL, sitemap entry, and documentation example
    /// is built from this one value, and every one of them is omitted when it
    /// is absent. A request header never supplies it.
    origin: Option<String>,
}

impl SiteContent {
    fn currency_label(&self) -> Option<&str> {
        self.state
            .as_ref()
            .and_then(|state| state.currency_label.as_deref())
            .filter(|label| !label.trim().is_empty())
    }

    /// The copy one fixed page renders, resolved from the rows already read.
    ///
    /// The shell read every stored page, so a fixed page needs no second
    /// acquisition: its row is already here. A page the operator withdrew is
    /// not served, and a slug with no row takes the embedded copy, exactly as
    /// a standalone read of that row does.
    fn page(&self, slug: &str) -> Option<EffectivePage> {
        match self.pages.as_deref() {
            Some(pages) => match pages.iter().find(|page| page.slug == slug) {
                Some(page) if !page.enabled => None,
                Some(page) => Some(effective_page(page)),
                None => default_page(slug),
            },
            // The list read failed, and its fallback is the embedded copy.
            None => default_page(slug),
        }
    }

    /// Fold every stored input this shell renders.
    ///
    /// The shell renders the branding, the appearance, the navigation, the
    /// footer, and the origin, so all of them are folded. Nothing that a
    /// request itself carries is folded, because the validator must not
    /// depend on a visitor.
    fn stamp_shell(&self, registration_available: bool, validator: &mut PageValidator) {
        validator.optional("origin", self.origin.as_deref());
        validator.flag("registration", registration_available);
        // The shell renders the snapshot's logo and favicon URLs by digest, so
        // the digest, media type, and absence of each slot are page inputs too.
        validator.flag("snapshot.logo.present", self.snapshot.logo.is_some());
        if let Some(asset) = self.snapshot.logo.as_ref() {
            validator.value("snapshot.logo.digest", &asset.digest);
            validator.value("snapshot.logo.media_type", asset.media_type);
        }
        validator.flag("snapshot.favicon.present", self.snapshot.favicon.is_some());
        if let Some(asset) = self.snapshot.favicon.as_ref() {
            validator.value("snapshot.favicon.digest", &asset.digest);
            validator.value("snapshot.favicon.media_type", asset.media_type);
        }
        let branding = &self.branding;
        for (label, value) in [
            ("brand_name", branding.brand_name.as_str()),
            ("tagline", branding.tagline.as_str()),
            ("intro", branding.intro.as_str()),
            ("pricing_copy", branding.pricing_copy.as_str()),
            ("primary_color", branding.primary_color.as_str()),
            ("accent_color", branding.accent_color.as_str()),
            ("terms_url", branding.terms_url.as_str()),
            ("privacy_url", branding.privacy_url.as_str()),
        ] {
            validator.value(label, value);
        }
        validator.flag("state.stored", self.state.is_some());
        if let Some(state) = self.state.as_ref() {
            validator.number("state.revision", state.revision);
            validator.flag("state.stats_enabled", state.stats_enabled);
            validator.optional("state.currency_label", state.currency_label.as_deref());
            validator.optional("state.brand_name", state.brand_name.as_deref());
            validator.optional("state.tagline", state.tagline.as_deref());
            validator.optional("state.intro", state.intro.as_deref());
            validator.optional("state.pricing_copy", state.pricing_copy.as_deref());
            validator.optional("state.primary_color", state.primary_color.as_deref());
            validator.optional("state.accent_color", state.accent_color.as_deref());
            validator.optional("state.terms_url", state.terms_url.as_deref());
            validator.optional("state.privacy_url", state.privacy_url.as_deref());
            validator.optional("state.support_contact", state.support_contact.as_deref());
            validator.optional("state.theme", state.theme.as_deref());
            validator.optional("state.page_color", state.page_color.as_deref());
            validator.optional("state.surface_color", state.surface_color.as_deref());
            validator.optional(
                "state.surface_alt_color",
                state.surface_alt_color.as_deref(),
            );
            validator.optional("state.text_color", state.text_color.as_deref());
            validator.optional("state.muted_color", state.muted_color.as_deref());
            validator.optional("state.border_color", state.border_color.as_deref());
            validator.value("state.updated_at", &state.updated_at);
            validator.optional("state.updated_by", state.updated_by.as_deref());
        }
        validator.flag("pages.stored", self.pages.is_some());
        for page in self.pages.as_deref().unwrap_or_default() {
            validator.value("page.slug", &page.slug);
            validator.value("page.title", &page.title);
            validator.value("page.subtitle", &page.subtitle);
            validator.value("page.body", &page.body);
            validator.flag("page.enabled", page.enabled);
            validator.value("page.updated_at", &page.updated_at);
            validator.optional("page.updated_by", page.updated_by.as_deref());
        }
        validator.flag("markdown.stored", self.operator_pages.is_some());
        for page in self.operator_pages.as_deref().unwrap_or_default() {
            validator.value("markdown.slug", &page.slug);
            validator.value("markdown.title", &page.title);
            validator.value("markdown.summary", &page.summary);
            validator.flag("markdown.enabled", page.enabled);
            validator.flag("markdown.in_nav", page.in_nav);
            validator.number("markdown.nav_position", page.nav_position);
        }
        let palette = &self.palette;
        for (label, value) in [
            ("palette.page", palette.page.as_str()),
            ("palette.surface", palette.surface.as_str()),
            ("palette.surface_alt", palette.surface_alt.as_str()),
            ("palette.text", palette.text.as_str()),
            ("palette.muted", palette.muted.as_str()),
            ("palette.border", palette.border.as_str()),
            ("palette.control_border", palette.control_border.as_str()),
            ("palette.primary", palette.primary.as_str()),
            ("palette.primary_text", palette.primary_text.as_str()),
            ("palette.accent", palette.accent.as_str()),
            ("palette.accent_text", palette.accent_text.as_str()),
        ] {
            validator.value(label, value);
        }
    }
}

/// Fold one stored page's copy into a validator.
fn stamp_page(page: &EffectivePage, validator: &mut PageValidator) {
    validator.value("page.slug", &page.slug);
    validator.value("page.title", &page.title);
    validator.value("page.subtitle", &page.subtitle);
    validator.value("page.body", &page.body);
}

/// Fold one operator page's own copy into a validator.
fn stamp_markdown_page(
    page: &crate::public_site_content::MarkdownPage,
    validator: &mut PageValidator,
) {
    validator.value("markdown.slug", &page.slug);
    validator.value("markdown.title", &page.title);
    validator.value("markdown.summary", &page.summary);
    validator.value("markdown.body", &page.body);
    validator.flag("markdown.enabled", page.enabled);
    validator.flag("markdown.in_nav", page.in_nav);
    validator.number("markdown.nav_position", page.nav_position);
    validator.value("markdown.updated_at", &page.updated_at);
    validator.optional("markdown.updated_by", page.updated_by.as_deref());
}

/// Resolve the generation snapshot plus one complete stored override, if available.
pub(super) async fn site_content(state: &AppState) -> Option<SiteContent> {
    let snapshot = branding(state).await?;
    // The three stored pieces the shell reads — the instance state, the fixed
    // page set, and the operator's page rows — are read inside one gate
    // acquisition. Each owner keeps its own statement, so no SQL moves here,
    // and each piece keeps its own fallback and its own warning.
    let (stored, pages, operator_pages) =
        match crate::db::domains::public_site_content::read_shell(&state.database).await {
            Ok(shell) => (
                shell.state.ok_or(()),
                shell.pages.ok_or(()),
                shell.markdown_pages.ok_or(()),
            ),
            Err(_) => (Err(()), Err(()), Err(())),
        };
    let stored = match stored {
        Ok(stored) => Some(stored),
        Err(()) => {
            tracing::warn!("public site state read failed; using generation branding snapshot");
            None
        }
    };
    let effective = stored
        .as_ref()
        .map(|stored| effective_branding(&snapshot, stored))
        .unwrap_or_else(|| snapshot_branding(&snapshot));
    let pages = match pages {
        Ok(pages) => Some(pages),
        Err(()) => {
            tracing::warn!("public site page list read failed; using the embedded page defaults");
            None
        }
    };
    // The palette is the theme's, projected onto the public surface, with the
    // operator's stored appearance applied to it. A stored theme wins over
    // the console's when it names a bundled theme, and an absent one
    // inherits the console's.
    let theme = resolve_public_theme(
        stored
            .as_ref()
            .and_then(|state| state.theme.as_deref())
            .unwrap_or_default(),
        &state.server.dashboard_theme,
    );
    let palette = public_palette(theme, &appearance_overrides(stored.as_ref(), &effective));
    let operator_pages = match operator_pages {
        Ok(pages) => Some(pages),
        Err(()) => {
            tracing::warn!(
                "public site markdown page list read failed; the site serves no operator pages"
            );
            None
        }
    };
    Some(SiteContent {
        snapshot,
        branding: effective,
        state: stored,
        pages,
        operator_pages,
        palette,
        origin: state.server.public_origin().map(str::to_owned),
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

/// Pricing body rule: use its stored page body, then effective branding copy,
/// then the embedded pricing-page default when the stored body is blank.
///
/// The page's row is the one the shell already read, so the pricing page
/// takes no second acquisition for it.
fn pricing_page(site: &SiteContent) -> Option<(EffectivePage, String)> {
    let stored = site
        .pages
        .as_deref()
        .and_then(|pages| pages.iter().find(|page| page.slug == "pricing"));
    if stored.is_some_and(|page| !page.enabled) {
        return None;
    }
    let page = stored
        .map(effective_page)
        .or_else(|| default_page("pricing"))?;
    let body = stored
        .filter(|page| !page.body.trim().is_empty())
        .map(|page| page.body.clone())
        .unwrap_or_else(|| pricing_fallback(&site.branding));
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

fn navigation_markup(site: &SiteContent, active: &str) -> String {
    navigation_markup_with_class(site, active, "site-nav")
}

/// The public navigation, with the row's own class.
///
/// The member shell stacks the member's destinations beneath this row, so the
/// row carries a class that lets the two read as one block.
fn navigation_markup_with_class(site: &SiteContent, active: &str, nav_class: &str) -> String {
    let operator = operator_nav_pages(site);
    match site.pages.as_deref() {
        Some(pages) => render_navigation(nav_class, pages, &operator, &site.branding, active),
        None => snapshot_navigation(nav_class, &operator, &site.branding, active),
    }
}

/// The public navigation row, for a page that stacks another row beneath it.
///
/// The member shell puts the member's own destinations under the public row,
/// so the public row carries no rule of its own and the two read as one
/// block rather than as two unrelated bars.
pub(super) fn public_navigation_row(site: &SiteContent) -> String {
    navigation_markup_with_class(site, "", "site-nav site-public-nav")
}

/// The operator's own pages the navigation shows.
///
/// A page appears in the navigation only when the operator asked for it, and
/// at most eight of them appear, so a large set of operator pages cannot
/// crowd out the fixed links. The rows come back in navigation order, so the
/// eight are the operator's first eight by their own positions.
fn operator_nav_pages(site: &SiteContent) -> Vec<&crate::public_site_content::MarkdownPageSummary> {
    site.operator_pages
        .as_deref()
        .map(|pages| {
            pages
                .iter()
                .filter(|page| page.enabled && page.in_nav)
                .take(crate::public_site_content::MARKDOWN_PAGE_NAV_LIMIT)
                .collect()
        })
        .unwrap_or_default()
}

/// The route one operator page lives at.
///
/// A slug is validated against the page grammar before a row can be written,
/// so the path is built from a known shape and needs no escaping of its own.
fn operator_page_path(slug: &str) -> String {
    format!("/site/pages/{slug}")
}

fn render_navigation(
    nav_class: &str,
    pages: &[PublicSitePage],
    operator: &[&crate::public_site_content::MarkdownPageSummary],
    branding: &EffectiveBranding,
    active: &str,
) -> String {
    // The labels are code-owned and short. A stored page title is a sentence,
    // and a sentence in a navigation row is what wrapped the old one onto two
    // lines. The legal pages are not navigation: they live in the footer.
    let mut links = String::new();
    links.push_str(&navigation_link("/site/docs", "Documentation", active));
    links.push_str(&navigation_link(MODEL_DIRECTORY_PATH, "Models", active));
    for (slug, label) in [
        ("quickstart", "Quickstart"),
        ("pricing", "Pricing"),
        ("stats", "Statistics"),
        ("about", "About"),
        ("faq", "FAQ"),
    ] {
        if page_enabled(Some(pages), slug) {
            links.push_str(&navigation_link(page_route(slug, branding), label, active));
        }
    }
    // The operator's own pages come last, so the fixed links stay where a
    // reader expects them.
    for page in operator {
        links.push_str(&navigation_link(
            &operator_page_path(&page.slug),
            &page.title,
            active,
        ));
    }
    format!(
        r#"<nav class="{nav_class}" aria-label="Public site">{links}</nav>"#,
        nav_class = html_escape(nav_class)
    )
}

fn snapshot_navigation(
    nav_class: &str,
    operator: &[&crate::public_site_content::MarkdownPageSummary],
    branding: &EffectiveBranding,
    active: &str,
) -> String {
    let mut links = String::new();
    links.push_str(&navigation_link("/site/docs", "Documentation", active));
    links.push_str(&navigation_link(MODEL_DIRECTORY_PATH, "Models", active));
    if default_page("pricing").is_some() {
        links.push_str(&navigation_link(
            page_route("pricing", branding),
            "Pricing",
            active,
        ));
    }
    for page in operator {
        links.push_str(&navigation_link(
            &operator_page_path(&page.slug),
            &page.title,
            active,
        ));
    }
    format!(
        r#"<nav class="{nav_class}" aria-label="Public site">{links}</nav>"#,
        nav_class = html_escape(nav_class)
    )
}

/// One navigation link, marked when it names the page the reader is on.
///
/// The mark is an attribute rather than a class because it is the signal the
/// accessibility tree already reads: a reader who moves by landmark hears
/// which link is the current page rather than having to infer it.
fn navigation_link(href: &str, label: &str, active: &str) -> String {
    let current = if href == active {
        r#" aria-current="page""#
    } else {
        ""
    };
    format!(
        r#"<a href="{}"{}>{}</a>"#,
        html_escape(href),
        current,
        html_escape(label)
    )
}

/// The route this instance serves for one page.
///
/// A canonical link and a sitemap entry use this function, because both name
/// a page on this origin; `page_route` layers the operator's own external
/// legal document on top for links only. The slugs are the stored vocabulary,
/// so a page cannot gain a route here without existing in `PAGE_SLUGS`.
fn local_page_path(slug: &str) -> &'static str {
    match slug {
        "stats" => "/site/stats",
        "pricing" => "/site/pricing",
        "about" => "/site/about",
        "faq" => "/site/faq",
        "terms" => "/site/terms",
        "privacy" => "/site/privacy",
        "quickstart" => "/site/quickstart",
        // The landing page, and any slug the vocabulary does not carry,
        // resolve to the one page the surface always serves.
        _ => "/site",
    }
}

fn page_route<'a>(slug: &'a str, branding: &'a EffectiveBranding) -> &'a str {
    match slug {
        "terms" if !branding.terms_url.is_empty() => &branding.terms_url,
        "privacy" if !branding.privacy_url.is_empty() => &branding.privacy_url,
        _ => local_page_path(slug),
    }
}

async fn informational_page(state: &AppState, slug: &str, headers: &HeaderMap) -> Response {
    let Some(site) = site_content(state).await else {
        return public_site_unavailable();
    };
    let Some(page) = site.page(slug) else {
        return not_found();
    };
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    stamp_page(&page, &mut validator);
    conditional_public_html_response(
        || {
            let navigation = navigation_markup(&site, local_page_path(slug));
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
            render_shell(
                &PageIdentity::stored(&page, &site.branding),
                &body,
                &site,
                &navigation,
                registration_available,
                false,
            )
        },
        &validator.tag(),
        headers,
    )
}

/// One operator-authored Markdown page.
///
/// The namespace is bounded on purpose. A slug that does not match the page
/// grammar names no page, a reserved slug names no page, and a page the
/// operator has withdrawn is not served. An unknown slug answers the same
/// not-found page as any other unknown path, so the namespace never leaks
/// whether a page exists.
pub(in crate::server) async fn site_markdown_page(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !crate::public_site_content::is_valid_markdown_slug(&slug)
        || crate::public_site_content::is_reserved_markdown_slug(&slug)
    {
        return not_found();
    }
    let Some(site) = site_content(&state).await else {
        return public_site_unavailable();
    };
    let page = match read_markdown_page(&state.database, &slug).await {
        Ok(Some(page)) if page.enabled => page,
        Ok(_) => return not_found(),
        Err(_) => {
            tracing::warn!("public site markdown page read failed");
            return public_site_unavailable();
        }
    };
    let path = operator_page_path(&page.slug);
    let registration_available = state.server.registration().is_some();
    let mut validator = PageValidator::new();
    site.stamp_shell(registration_available, &mut validator);
    stamp_markdown_page(&page, &mut validator);
    conditional_public_html_response(
        || {
            let navigation = navigation_markup(&site, &path);
            let body = render_markdown_page(&page);
            render_shell(
                &PageIdentity::page(&page.title, &page.summary, &path),
                &body,
                &site,
                &navigation,
                registration_available,
                false,
            )
        },
        &validator.tag(),
        &headers,
    )
}

/// One operator page, rendered.
///
/// The page's own title is the page's one first-level heading, so a heading
/// in the body renders one level below the level the operator wrote. The
/// body is parsed by the closed subset and rendered through the closed tag
/// set, so a stored body cannot carry markup the operator did not write.
fn render_markdown_page(page: &crate::public_site_content::MarkdownPage) -> String {
    render_operator_body(&page.title, &page.summary, &page.body)
}

/// One operator page body, rendered from its own fields.
///
/// The title and the summary are the page's own, and the body is parsed by
/// the closed subset and rendered through the closed tag set.
fn render_operator_body(title: &str, summary: &str, body: &str) -> String {
    let subtitle = if summary.trim().is_empty() {
        String::new()
    } else {
        format!(r#"<p class="site-subtitle">{}</p>"#, html_escape(summary))
    };
    format!(
        r#"<article class="site-card"><h1>{}</h1>{subtitle}<div class="site-page-body">{}</div></article>"#,
        html_escape(title),
        crate::public_site_markdown::render_markdown_body(body)
    )
}

/// The page a visitor would get for a body that is not published yet.
///
/// The preview is the public page itself: the same shell, the same
/// navigation, the same stylesheet, and the same palette. Only the body
/// differs, because the body is a draft rather than a stored one. The
/// preview publishes no canonical URL, because it is not a page anybody can
/// open.
pub(in crate::server) async fn markdown_preview_document(
    state: &AppState,
    title: &str,
    summary: &str,
    body: &str,
) -> Option<String> {
    let site = site_content(state).await?;
    let navigation = navigation_markup(&site, "");
    let content = render_operator_body(title, summary, body);
    Some(render_shell(
        &PageIdentity::without_canonical(title, summary),
        &content,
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
    registration_available: bool,
    origin: Option<&str>,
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
    let command = html_escape(with_origin(EXAMPLE_REQUEST, origin));
    let response = html_escape(EXAMPLE_RESPONSE);
    // The first action is the one a developer actually takes. Registration is
    // the only route that produces a credential, so it leads when the operator
    // has opened it; the endpoint quickstart leads when it has not.
    let (primary, secondary) = if registration_available {
        (
            r#"<a class="site-button alt" href="/site/register">Create an account</a>"#,
            r#"<a class="site-button" href="/site/docs/quickstart">Endpoint quickstart</a>"#,
        )
    } else {
        (
            r#"<a class="site-button alt" href="/site/docs/quickstart">Endpoint quickstart</a>"#,
            r#"<a class="site-button" href="/site/docs">Read the documentation</a>"#,
        )
    };
    format!(
        r#"<section class="site-hero site-hero-landing"><div class="site-hero-grid"><div class="site-hero-lead"><p class="site-eyebrow"><span class="site-pip" aria-hidden="true"></span>OpenAI-compatible inference gateway</p><h1 class="site-display">{}</h1>{subtitle}<div class="site-hero-copy site-intro">{intro}</div><div class="site-actions">{primary}{secondary}</div></div><div class="site-terminal" aria-label="An example request and its response"><div class="site-terminal-bar"><span class="site-terminal-method">POST</span><span class="site-terminal-title">/v1/chat/completions</span><span class="site-terminal-tag">curl</span></div><div class="site-terminal-block"><span class="site-terminal-label">Request</span><pre class="site-terminal-body"><code><span class="site-terminal-key">curl</span> {command}<span class="site-terminal-caret" aria-hidden="true"></span></code></pre></div><div class="site-terminal-block"><span class="site-terminal-label">Response</span><pre class="site-terminal-body"><code><span class="site-terminal-key">200 OK</span>
<span class="site-terminal-response">{response}</span></code></pre></div></div></div></section>{capabilities}<section class="site-band"><div class="site-band-head"><h2>What you actually call</h2><p>Four facts about the wire surface. Everything past them is documentation.</p></div>{spec}</section>{pipeline}{transparency}<section class="site-section"><div class="site-section-head"><h2>Where to start</h2><p>The endpoints, the credential form, the client setup, and the limits that apply.</p></div><div class="site-cards">{cards}</div></section><section class="site-section site-prose">{body}</section>"#,
        html_escape(&page.title),
        capabilities = render_capabilities(),
        spec = render_spec_strip(),
        pipeline = render_pipeline(),
        transparency = render_transparency(),
    )
}

/// The example request the landing page shows.
///
/// The model id is a placeholder and the key is a shell variable, never a
/// credential. The base URL is the same origin token the documentation uses,
/// so the example names this instance's own address when the operator
/// declared one and a visible stand-in when it did not.
const EXAMPLE_REQUEST: &str = r#"{origin}/v1/chat/completions \
  -H "Authorization: Bearer $EGGPOOL_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"model":"<model-id>","messages":[{"role":"user","content":"hello"}]}'"#;

/// The example response the landing page shows.
///
/// It is the same shape the endpoint returns, with placeholder identifiers.
const EXAMPLE_RESPONSE: &str = r#"{"object":"chat.completion","model":"<model-id>","choices":[{"message":{"role":"assistant","content":"Hello!"}}]}"#;

/// One pixel sprite, drawn as a grid of rectangles.
///
/// The sprite is a character grid the server expands into one rectangle per
/// filled cell, so the public surface carries pixel art without an image
/// asset and without a font download.
fn pixel_sprite(rows: &[&str]) -> String {
    let width = rows
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or_default();
    let height = rows.len();
    let mut svg = format!(
        "<svg class=\"site-sprite\" viewBox=\"0 0 {width} {height}\" width=\"{}\" height=\"{}\" shape-rendering=\"crispEdges\" aria-hidden=\"true\" focusable=\"false\">",
        width * 2,
        height * 2
    );
    for (y, row) in rows.iter().enumerate() {
        for (x, cell) in row.chars().enumerate() {
            if cell != '#' {
                continue;
            }
            svg.push_str(&format!(
                "<rect x=\"{x}\" y=\"{y}\" width=\"1\" height=\"1\"/>"
            ));
        }
    }
    svg.push_str("</svg>");
    svg
}

/// The brand mark, as an eight-by-eight grid of pixels.
///
/// The surface has one mark: the shell draws it inline, and the same grid
/// becomes the fallback favicon, so a page and its icon cannot disagree.
const BRAND_MARK_GRID: [&str; 8] = [
    "...##...", "..####..", ".##..##.", "##....##", "##....##", ".##..##.", "..####..", "...##...",
];

/// The brand mark, drawn as pixels.
pub(super) fn brand_sprite() -> String {
    pixel_sprite(&BRAND_MARK_GRID)
}

/// The code-owned fallback icon document.
///
/// A page whose operator supplied no favicon still gets one, and it must be
/// same-origin: the public policy is `img-src 'self'`, so a `data:` icon would
/// be refused by the very policy that keeps this surface script-free. The
/// icon is fixed rather than theme-projected, because an immutable cached
/// asset cannot follow a palette.
fn fallback_favicon() -> String {
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" width="32" height="32" shape-rendering="crispEdges"><rect width="20" height="20" rx="4" fill="#111827"/><g fill="#f9fafb">"##,
    );
    for (y, row) in BRAND_MARK_GRID.iter().enumerate() {
        for (x, cell) in row.chars().enumerate() {
            if cell != '#' {
                continue;
            }
            svg.push_str(&format!(
                r#"<rect x="{}" y="{}" width="2" height="2"/>"#,
                x * 2 + 2,
                y * 2 + 2
            ));
        }
    }
    svg.push_str("</g></svg>");
    svg
}

/// The chevron the request path uses between its steps.
///
/// It is an ordinary stroked vector rather than a pixel dart: the precision
/// design system draws its arrows as strokes, so the mark reads as movement
/// without borrowing the retired pixel register.
fn chevron_sprite() -> String {
    r#"<svg class="site-chevron" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><path d="M9 5l7 7-7 7"></path></svg>"#
        .to_owned()
}

/// The capabilities the public contract states in one line each.
///
/// The row states the properties of the public contract. It is a quiet list
/// of pills rather than a moving marquee: a marquee cuts its content at the
/// viewport edge, which reads as a broken label rather than as a
/// continuation, and it moves under a reader who is trying to read it.
fn render_capabilities() -> String {
    let items = [
        "OpenAI-compatible",
        "SSE streaming",
        "Per-account routing",
        "Quota windows",
        "Audited usage history",
        "Selectable trailing statistics",
    ];
    let mut html = String::from("<ul class=\"site-capabilities\">");
    for item in items {
        html.push_str(&format!("<li>{}</li>", html_escape(item)));
    }
    html.push_str("</ul>");
    html
}

/// The four facts a developer checks before writing any code.
///
/// They are code-owned because they describe the wire contract itself, and
/// they agree with the documentation the same page links to.
fn render_spec_strip() -> String {
    let items = [
        ("Endpoint", "POST /v1/chat/completions"),
        ("Discovery", "GET /v1/models"),
        ("Credential", "Bearer <token>"),
        ("Streaming", "text/event-stream"),
    ];
    let mut html = String::new();
    for (term, value) in items {
        html.push_str(&format!(
            r#"<div class="site-spec-item"><span class="site-spec-term">{}</span><span class="site-spec-value">{}</span></div>"#,
            html_escape(term),
            html_escape(value)
        ));
    }
    format!(r#"<div class="site-spec">{html}</div>"#)
}

/// The request path, from the caller's client to the upstream that serves it.
fn render_pipeline() -> String {
    let arrow = chevron_sprite();
    format!(
        r#"<section class="site-pipeline" aria-label="The request path"><div class="site-pipeline-node"><span class="site-pipeline-index">01</span><h3>Your client</h3><p>Any OpenAI-compatible SDK, or a plain HTTP call carrying your personal token.</p></div><div class="site-pipeline-arrow" aria-hidden="true">{arrow}</div><div class="site-pipeline-node"><span class="site-pipeline-index">02</span><h3>This gateway</h3><p>Admission, quota windows, model selection, per-account routing, and an audited usage record.</p></div><div class="site-pipeline-arrow" aria-hidden="true">{arrow}</div><div class="site-pipeline-node"><span class="site-pipeline-index">03</span><h3>The upstream</h3><p>The eligible account that serves the model, chosen by load and health rather than by price.</p></div></section>"#
    )
}

/// What the instance publishes, and what it never publishes.
///
/// The statement is code-owned because it describes the disclosure boundary
/// itself: an operator cannot publish a claim the projection does not keep.
fn render_transparency() -> String {
    r#"<section class="site-band site-transparency"><div class="site-band-head"><h2>What this instance publishes</h2><p>Aggregate traffic is published over a trailing period the visitor selects from a fixed set when the operator has enabled it, and the projection behind those figures selects aggregates only. The set of periods is fixed in code, so no visitor can widen a window or change the figures.</p></div><div class="site-table-wrap site-facts"><table><thead><tr><th scope="col">Published</th><th scope="col">Never published</th></tr></thead><tbody><tr><td>Request totals, and how many of them errored</td><td>Which upstream served a particular request</td></tr><tr><td>Input and output token totals</td><td>Any request body, prompt, or response</td></tr><tr><td>Average upstream latency, and p50 and p99 time to first token</td><td>The address a request came from</td></tr><tr><td>Per-model request counts, errors, and latency</td><td>Cost, billing, and settlement figures</td></tr><tr><td>How many models are in use</td><td>Request identifiers, and why a request failed</td></tr><tr><td>The share of requests each upstream provider served, the country each request came from, and the author of each model</td><td>Which account or credential made a request</td></tr><tr><td>How many distinct members used the service, and how many of them returned</td><td>Which member made a particular request</td></tr></tbody></table></div><p class="site-actions"><a class="site-button" href="/site/stats">Open the statistics page</a></p></section>"#
        .to_string()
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
            "Traffic, tokens, and latency over a period you choose.",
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
fn render_docs_index(origin: Option<&str>) -> String {
    let mut html = format!(
        r#"<section class="site-hero"><h1>{}</h1><p class="site-hero-copy">{}</p><div class="site-actions"><a class="site-button" href="/site/docs/quickstart">Start with the endpoint quickstart</a></div></section><section class="site-cards">"#,
        html_escape(DOC_INDEX_TITLE),
        html_escape(with_origin(DOC_INDEX_SUMMARY, origin))
    );
    for topic in &DOC_TOPICS {
        html.push_str(&format!(
            r#"<a class="site-card-link" href="{}"><h3>{}</h3><p>{}</p></a>"#,
            html_escape(crate::public_site_docs::topic_path(topic.slug).unwrap_or("/site/docs")),
            html_escape(topic.title),
            html_escape(with_origin(topic.summary, origin))
        ));
    }
    html.push_str("</section>");
    html
}

/// One documentation topic body, with the topic navigation beside it.
fn render_docs_topic(topic: &DocTopic, origin: Option<&str>) -> String {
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
        html_escape(with_origin(topic.summary, origin))
    ));
    for section in topic.sections {
        html.push_str(&format!(
            r#"<section class="site-doc-section"><h2>{}</h2>"#,
            html_escape(section.heading)
        ));
        for block in section.blocks {
            html.push_str(&render_doc_block(block, origin));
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
fn render_doc_block(block: &DocBlock, origin: Option<&str>) -> String {
    match block {
        DocBlock::Paragraph(text) => {
            format!(r#"<p>{}</p>"#, html_escape(with_origin(text, origin)))
        }
        DocBlock::List(items) => {
            let mut html = String::from(r#"<ul class="site-list">"#);
            for item in items.iter().copied() {
                html.push_str(&format!(
                    r#"<li>{}</li>"#,
                    html_escape(with_origin(item, origin))
                ));
            }
            html.push_str("</ul>");
            html
        }
        DocBlock::Code(code) => format!(
            r#"<pre class="site-code"><code>{}</code></pre>"#,
            html_escape(with_origin(code, origin))
        ),
        DocBlock::Facts(facts) => {
            let mut html = String::from(
                r#"<div class="site-table-wrap site-facts site-doc-facts"><table><tbody>"#,
            );
            for &(label, value) in facts.iter() {
                html.push_str(&format!(
                    r#"<tr><th scope="row">{}</th><td>{}</td></tr>"#,
                    html_escape(with_origin(label, origin)),
                    html_escape(with_origin(value, origin))
                ));
            }
            html.push_str("</tbody></table></div>");
            html
        }
    }
}

/// The statistics page's frame.
///
/// The statistics page is the one stored page whose body is a set of data
/// sections, so its title leads the page and its sections sit beside one
/// another as peer cards rather than inside a card that would nest them.
/// A section head: the title and, where the section has no note of its
/// own, one sentence about it.
///
/// The reference's pages head every section with its topic and one sentence,
/// over a dotted rule, so the two read as one line rather than as two
/// blocks. The title's own text never changes with the layout, so a
/// published heading stays the same string it always was.
fn section_head(title: &str, subtitle: &str) -> String {
    if subtitle.trim().is_empty() {
        return format!(
            r#"<div class="site-section-head"><h2>{}</h2></div>"#,
            html_escape(title)
        );
    }
    format!(
        r#"<div class="site-section-head"><h2>{}</h2><p class="site-note">{}</p></div>"#,
        html_escape(title),
        html_escape(subtitle)
    )
}

/// The flat stack a page carries its sections in.
///
/// The reference's pages separate their sections with a hairline instead of
/// nesting each one in a card. The container is the only thing that says
/// so: a stored page keeps its card.
fn flat_sections(sections: &str) -> String {
    format!(r#"<div class="site-sections">{}</div>"#, sections)
}

fn render_stats_page(page: &EffectivePage, lead: &str, sections: &str) -> String {
    let subtitle = if page.subtitle.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="site-subtitle">{}</p>"#,
            html_escape(&page.subtitle)
        )
    };
    format!(
        r#"<header class="site-page-head"><h1 class="site-display">{}</h1>{subtitle}</header><div class="site-page-lead">{lead}</div>{sections}"#,
        html_escape(&page.title),
    )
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

/// The published plan cards.
///
/// Each card states what the plan is quoted at and what it grants. The action
/// follows the instance's intake: a visitor who can register is offered
/// registration, and an instance with registration closed offers sign-in.
fn render_plan_cards(
    plans: &[crate::public_site_content::PublicPlan],
    currency_label: Option<&str>,
    registration_available: bool,
) -> String {
    let currency = currency_label.map(html_escape).unwrap_or_default();
    let action = if registration_available {
        r#"<a class="site-button alt" href="/site/register">Create an account</a>"#
    } else {
        r#"<a class="site-button" href="/login">Sign in</a>"#
    };
    let mut cards = String::new();
    for plan in plans {
        let price = decimal_microdollars(plan.price_microdollars);
        let currency_markup = if currency.is_empty() {
            String::new()
        } else {
            format!(r#" <span class="site-plan-currency">{currency}</span>"#)
        };
        let interval = interval_markup(&plan.interval);
        let mut limits = String::new();
        for limit in &plan.limits {
            let phrase = plan_limit_phrase(limit, currency_label);
            if phrase.is_empty() {
                continue;
            }
            limits.push_str(&format!(r#"<li>{}</li>"#, html_escape(&phrase)));
        }
        let limits = if limits.is_empty() {
            String::new()
        } else {
            format!(r#"<ul class="site-plan-limits">{limits}</ul>"#)
        };
        cards.push_str(&format!(
            r#"<article class="site-plan"><h2>{}</h2><p class="site-plan-price"><span class="site-plan-amount">{}</span>{currency_markup}{interval}</p><p class="site-plan-copy">{}</p>{limits}{action}</article>"#,
            html_escape(&plan.name),
            html_escape(&price),
            html_escape(&plan.description),
        ));
    }
    format!(r#"<section class="site-plans" aria-label="Published plans">{cards}</section>"#)
}

/// The interval a plan price is quoted on, as small print on the price line.
fn interval_markup(interval: &str) -> String {
    match interval {
        "day" => r#" <span class="site-plan-interval">per day</span>"#.to_owned(),
        "week" => r#" <span class="site-plan-interval">per week</span>"#.to_owned(),
        "month" => r#" <span class="site-plan-interval">per month</span>"#.to_owned(),
        _ => String::new(),
    }
}

/// One published cap row, in the words a buyer reads.
///
/// A spend cap keeps its unit in wording: the configured currency label is
/// appended when the operator set one, and never invented when it is absent.
fn plan_limit_phrase(
    limit: &crate::public_site_content::PublicPlanLimit,
    currency_label: Option<&str>,
) -> String {
    let mut caps: Vec<String> = Vec::new();
    if let Some(value) = limit.max_requests {
        caps.push(format!("{} requests", group_digits(value)));
    }
    if let Some(value) = limit.max_tokens {
        caps.push(format!("{} tokens", group_digits(value)));
    }
    if let Some(value) = limit.max_concurrent {
        caps.push(format!("{} concurrent requests", group_digits(value)));
    }
    if let Some(value) = limit.max_microdollars {
        let amount = decimal_microdollars(value);
        caps.push(
            match currency_label.filter(|label| !label.trim().is_empty()) {
                Some(label) => format!("a usage cap of {amount} {label}"),
                None => format!("a usage cap of {amount}"),
            },
        );
    }
    if caps.is_empty() {
        return String::new();
    }
    let mut phrase = format!("{}: {}", window_phrase(&limit.window), caps.join(" · "));
    if let Some(model) = limit.model_id.as_deref() {
        phrase.push_str(" for ");
        phrase.push_str(model);
    }
    phrase
}

/// The window a cap applies over, in words.
fn window_phrase(window: &str) -> &'static str {
    match window {
        "day" => "per day",
        "five_hour" => "per five hours",
        "week" => "per week",
        "month" => "per month",
        _ => "per window",
    }
}

/// An integer with thousands separators, so a token cap is readable.
pub(in crate::server) fn group_digits(value: i64) -> String {
    let negative = value.is_negative();
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(character);
    }
    if negative {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// The active revision's metered rates, one row per model.
///
/// The caption states the unit and the upper-bound rule, so a row that is the
/// highest of several provider rates is not read as a quote for a provider a
/// visitor could choose.
fn render_rate_table(published: &PublishedModels, currency_label: Option<&str>) -> String {
    let currency = currency_label.map(html_escape).unwrap_or_default();
    let unit = if currency.is_empty() {
        "quoted per million tokens".to_owned()
    } else {
        format!("quoted in {currency} per million tokens")
    };
    let mut rows = String::new();
    for rate in published.rates.values() {
        let model = if rate.upper_bound {
            format!(
                r#"{} <span class="site-rate-bound">upper bound</span>"#,
                html_escape(published.display_name(&rate.model_id))
            )
        } else {
            html_escape(published.display_name(&rate.model_id))
        };
        if rate.free {
            rows.push_str(&format!(
                r#"<tr><td>{model}</td><td colspan="4">Free</td></tr>"#
            ));
            continue;
        }
        rows.push_str(&format!(
            r#"<tr><td>{model}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            html_escape(decimal_microdollars(rate.input_price)),
            html_escape(decimal_microdollars(rate.output_price)),
            html_escape(decimal_microdollars(rate.cache_read_price)),
            html_escape(decimal_microdollars(rate.cache_write_price)),
        ));
    }
    format!(
        r#"<section class="site-rates"><h2>Metered rates</h2><p class="site-note">From the active tariff revision, {unit}. A model marked upper bound is served by more than one provider at different rates; this instance routes by load rather than price, so the highest component is shown. A rate is a list price, not an invoice.</p><div class="site-table-wrap"><table><thead><tr><th scope="col">Model</th><th scope="col">Input</th><th scope="col">Output</th><th scope="col">Cache read</th><th scope="col">Cache write</th></tr></thead><tbody>{rows}</tbody></table></div></section>"#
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
/// The narrowest left margin the stacked chart uses; a wider axis label grows
/// the margin from here.
const CHART_LEFT: f64 = 58.0;
const CHART_RIGHT: f64 = 16.0;
const CHART_TOP: f64 = 44.0;
const CHART_BOTTOM: f64 = 46.0;
/// The number of named models the chart stacks before the other bucket.
const CHART_SEGMENTS: usize = 5;
/// The number of intervals the vertical axis is divided into.
const CHART_DIVISIONS: i64 = 4;

/// The published statistics body.
///
/// The page says what it shows, when the figures were made, and the shape of
/// the window before it shows the numbers.
/// The published metric a traffic view measures.
///
/// Every metric here is already published per model and per bucket by the
/// two existing projections, so choosing one changes what the page shows
/// rather than what the page knows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TrafficMetric {
    /// The request count of a bucket.
    Requests,
    /// The error count of a bucket.
    Errors,
    /// The input tokens of a bucket.
    InputTokens,
    /// The output tokens of a bucket.
    OutputTokens,
}

impl TrafficMetric {
    /// Every metric the control offers, in the order it offers them.
    const ALL: [TrafficMetric; 4] = [
        TrafficMetric::Requests,
        TrafficMetric::Errors,
        TrafficMetric::InputTokens,
        TrafficMetric::OutputTokens,
    ];

    /// The identifier the control, the panel, and the stylesheet share.
    fn id(self) -> &'static str {
        match self {
            TrafficMetric::Requests => "requests",
            TrafficMetric::Errors => "errors",
            TrafficMetric::InputTokens => "input",
            TrafficMetric::OutputTokens => "output",
        }
    }

    /// The label the control, the legend, and the axis state.
    fn label(self) -> &'static str {
        match self {
            TrafficMetric::Requests => "Requests",
            TrafficMetric::Errors => "Errors",
            TrafficMetric::InputTokens => "Input tokens",
            TrafficMetric::OutputTokens => "Output tokens",
        }
    }

    /// The value of one series point under this metric.
    fn value(self, point: &crate::public_stats::PublicSeriesPoint) -> i64 {
        match self {
            TrafficMetric::Requests => point.requests,
            TrafficMetric::Errors => point.errors,
            TrafficMetric::InputTokens => point.input_tokens,
            TrafficMetric::OutputTokens => point.output_tokens,
        }
    }

    /// What a panel says when the window carries no traffic for this metric.
    fn empty_note(self) -> &'static str {
        match self {
            TrafficMetric::Requests => "No requests were recorded in this window.",
            TrafficMetric::Errors => "No errors were recorded in this window.",
            TrafficMetric::InputTokens => "No input tokens were recorded in this window.",
            TrafficMetric::OutputTokens => "No output tokens were recorded in this window.",
        }
    }
}

/// The narrowest and widest chart tooltip, in drawing units.
const TOOLTIP_MIN_WIDTH: f64 = 168.0;
const TOOLTIP_MAX_WIDTH: f64 = 320.0;

/// The height of one tooltip line, in drawing units.
const TOOLTIP_LINE: f64 = 15.0;

/// The longest model name a tooltip shows.
const TOOLTIP_NAME_MAX: usize = 28;

fn public_model_message(
    site: &SiteContent,
    status: StatusCode,
    message: &str,
    registration_available: bool,
) -> Response {
    let navigation = navigation_markup(site, "");
    let body = format!(
        r#"<article class="site-card"><h1>Model statistics</h1><p class="site-note" role="status">{}</p></article>"#,
        html_escape(message)
    );
    let page = PageIdentity::without_canonical(
        "Model statistics",
        "Published model statistics are temporarily limited.",
    );
    let html = render_shell(
        &page,
        &body,
        site,
        &navigation,
        registration_available,
        false,
    );
    html_status_response(status, html)
}

fn render_model_page(
    site: &SiteContent,
    stats: Option<&crate::public_stats::PublicStats>,
    published: &PublishedModels,
    model_id: &str,
    benchmarks: &[crate::public_stats::PublicModelBenchmarks],
    registration_available: bool,
) -> String {
    let group = benchmark_group(benchmarks, model_id);
    let facts = published.model_facts(model_id, benchmark_rows(group));
    let path = model_page_path(model_id);
    let display_name = published_fact(&facts, "display_name");
    let title_name = if display_name == crate::public_model_facts::UNKNOWN {
        model_id
    } else {
        display_name
    };
    let title = format!("{title_name} — model statistics");
    let windows = match stats {
        Some(stats) => format!(
            "{}{}{}",
            render_model_day_window(stats, model_id),
            render_model_week_window(&stats.week, model_id),
            render_model_month_window(&stats.month, model_id),
        ),
        None => render_model_window_card(
            "Traffic figures",
            "",
            &[],
            "This instance does not publish its traffic figures.",
        ),
    };
    let body = format!(
        r#"{}<div class="site-sections">{}{}{}{}{}</div>"#,
        render_model_page_head(model_id, &facts),
        render_model_facts(&facts),
        render_model_daily_traffic(stats, model_id),
        render_model_benchmarks(group),
        windows,
        render_model_methodology(),
    );
    model_page_response(
        site,
        &title,
        "Published facts and statistics for one model.",
        &path,
        &body,
        registration_available,
    )
}

/// The head of one model's page.
///
/// The way back to the directory leads, because a reader arrives from it, the
/// published identifier follows as the crumb, and the display name leads the
/// page because it is what a reader recognises. A model whose display name
/// this instance does not hold is named by its identifier instead.
fn render_model_page_head(model_id: &str, facts: &[crate::public_model_facts::Fact]) -> String {
    let name = published_fact(facts, "display_name");
    let author = published_fact(facts, "author");
    let title = if name == crate::public_model_facts::UNKNOWN {
        model_id
    } else {
        name
    };
    let subtitle = if author == crate::public_model_facts::UNKNOWN {
        "Published facts and figures for this model across three fixed windows.".to_owned()
    } else {
        format!("{author}. Published facts and figures for this model across three fixed windows.")
    };
    format!(
        r#"<header class="site-page-head"><nav class="site-crumbs" aria-label="Breadcrumb"><a href="{MODEL_DIRECTORY_PATH}">Models</a><span aria-hidden="true">/</span><span class="site-crumb-current">{}</span></nav><h1 class="site-display">{}</h1><p class="site-subtitle">{}</p></header>"#,
        html_escape(model_id),
        html_escape(title),
        html_escape(&subtitle),
    )
}

/// The published value of one fact, or the unknown text when it is absent.
fn published_fact<'a>(facts: &'a [crate::public_model_facts::Fact], key: &str) -> &'a str {
    facts
        .iter()
        .find(|fact| fact.key == key)
        .map(|fact| fact.value.as_str())
        .unwrap_or(crate::public_model_facts::UNKNOWN)
}

/// One fact value as the page renders it.
///
/// A fact this instance does not hold reads as unknown, and the type says so
/// as well as the word does. A model this instance does not price is not
/// unknown: the instance knows that it publishes no price for it, so that
/// value keeps the ordinary face.
fn published_fact_value(fact: &crate::public_model_facts::Fact) -> String {
    if fact.value == crate::public_model_facts::UNKNOWN {
        format!(
            r#"<em class="site-unknown">{}</em>"#,
            html_escape(&fact.value)
        )
    } else {
        html_escape(&fact.value)
    }
}

/// The published facts of one model, each with its class and its meaning.
fn render_model_facts(facts: &[crate::public_model_facts::Fact]) -> String {
    let mut rows = String::new();
    for fact in facts {
        let source = fact
            .source
            .as_deref()
            .map(str::trim)
            .filter(|source| !source.is_empty())
            .map(|source| {
                format!(
                    r#" <span class="site-note">Source: {}</span>"#,
                    html_escape(source)
                )
            })
            .unwrap_or_default();
        rows.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}{}</td></tr>"#,
            html_escape(fact.label),
            published_fact_value(fact),
            html_escape(fact.class.label()),
            html_escape(fact.definition()),
            source,
        ));
    }
    format!(
        r#"<section class="site-card site-model-facts">{}<p class="site-note">Each fact names the kind of fact it is: this instance's measurement, the operator's declaration, the upstream catalog, the operator's author map, or a third party's claim. A fact this instance does not hold reads as unknown, which is not the same as a zero.</p><div class="site-table-wrap site-facts site-fact-table"><table><thead><tr><th scope="col">Fact</th><th scope="col">Value</th><th scope="col">Kind</th><th scope="col">Meaning</th></tr></thead><tbody>{rows}</tbody></table></div></section>"#,
        section_head("Model facts", "")
    )
}

/// The third-party benchmark rows of one model.
///
/// A model whose sources the operator hid publishes no score, and the panel
/// states that empty state rather than a zero.
fn render_model_benchmarks(group: Option<&crate::public_stats::PublicModelBenchmarks>) -> String {
    let Some(group) = group else {
        return format!(
            r#"<section class="site-card site-model-benchmarks">{}<p class="site-note">No third-party benchmark score is published for this model.</p></section>"#,
            section_head("Benchmarks", "")
        );
    };
    if group.sources_hidden {
        return format!(
            r#"<section class="site-card site-model-benchmarks">{}<p class="site-note">Benchmark sources are hidden by the operator.</p></section>"#,
            section_head("Benchmarks", "")
        );
    }
    if group.benchmarks.is_empty() {
        return format!(
            r#"<section class="site-card site-model-benchmarks">{}<p class="site-note">No third-party benchmark score is published for this model.</p></section>"#,
            section_head("Benchmarks", "")
        );
    }
    let mut rows = String::new();
    for benchmark in &group.benchmarks {
        rows.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            html_escape(&benchmark.name),
            html_escape(benchmark_scalar(benchmark.score)),
            html_escape(&benchmark.source),
            html_escape(&benchmark.observed_age),
        ));
    }
    format!(
        r#"<section class="site-card site-model-benchmarks">{}<p class="site-note">A published score is a third party's claim, attributed to the party that produced it and dated by the age of the observation.</p><div class="site-table-wrap site-facts site-benchmark-table"><table><thead><tr><th scope="col">Benchmark</th><th scope="col">Score</th><th scope="col">Source</th><th scope="col">Observed</th></tr></thead><tbody>{rows}</tbody></table></div></section>"#,
        section_head("Benchmarks", "")
    )
}

/// The third-party benchmark rows of the compared models.
///
/// Every row names the model it belongs to: the two models may publish the
/// same benchmark, and a row without its model would be unreadable.
fn render_comparison_benchmarks(
    published: &PublishedModels,
    groups: &[crate::public_stats::PublicModelBenchmarks],
) -> String {
    let mut rows = String::new();
    let mut hidden = Vec::new();
    for group in groups {
        if group.sources_hidden {
            hidden.push(published.display_name(&group.model_id));
            continue;
        }
        for benchmark in &group.benchmarks {
            rows.push_str(&format!(
                r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(&benchmark.name),
                html_escape(published.display_name(&group.model_id)),
                html_escape(benchmark_scalar(benchmark.score)),
                html_escape(&benchmark.source),
                html_escape(&benchmark.observed_age),
            ));
        }
    }
    let mut html = String::from(r#"<section class="site-card site-model-benchmarks">"#);
    html.push_str(&section_head("Benchmarks", ""));
    html.push_str(
        r#"<p class="site-note">A published score is a third party's claim, attributed to the party that produced it and dated by the age of the observation. Each row names the model it belongs to.</p>"#,
    );
    if rows.is_empty() {
        html.push_str(
            r#"<p class="site-note">No third-party benchmark score is published for the compared models.</p>"#,
        );
    } else {
        html.push_str(r#"<div class="site-table-wrap site-facts site-compare-benchmarks"><table><thead><tr><th scope="col">Benchmark</th><th scope="col">Model</th><th scope="col">Score</th><th scope="col">Source</th><th scope="col">Observed</th></tr></thead><tbody>"#);
        html.push_str(&rows);
        html.push_str("</tbody></table></div>");
    }
    for model_label in hidden {
        html.push_str(&format!(
            r#"<p class="site-note">Benchmark sources are hidden by the operator for {}.</p>"#,
            html_escape(&model_label)
        ));
    }
    html.push_str("</section>");
    html
}

/// The model's own daily traffic, drawn the way the reference draws a
/// single series.
///
/// The chart is an area over the model's daily tokens, with the same daily
/// figures repeated as a bar strip on a dashed baseline beneath it, and the
/// days along the bottom. The series is the monthly one the page already
/// reads, bounded by the same busiest models the per-model rows publish, so
/// the chart covers exactly the model rows the windows show.
///
/// Every figure the chart draws is also readable as text in the table
/// beneath it, so the chart is never the only copy of a number.
fn render_model_daily_traffic(
    stats: Option<&crate::public_stats::PublicStats>,
    model_id: &str,
) -> String {
    let Some(stats) = stats else {
        return String::new();
    };
    let days = model_days(&stats.month.series, model_id);
    if days.is_empty() {
        return format!(
            r#"<section class="site-card site-model-traffic">{}<p class="site-note">This instance publishes no daily traffic for this model.</p></section>"#,
            section_head(
                "Traffic by day",
                "This model's own daily figures across the published thirty-day window.",
            )
        );
    }
    format!(
        r#"<section class="site-card site-model-traffic">{}{}{}</section>"#,
        section_head(
            "Traffic by day",
            "This model's own daily tokens across the published thirty-day window. Days with no published traffic are omitted.",
        ),
        build_model_day_chart(&days, model_id),
        render_model_day_table(&days),
    )
}

/// One day's figures for one model.
struct ModelDay {
    /// The UTC day, as YYYY-MM-DD.
    day: String,
    /// Requests on this day.
    requests: i64,
    /// Error requests on this day.
    errors: i64,
    /// Input tokens on this day.
    input_tokens: i64,
    /// Output tokens on this day.
    output_tokens: i64,
}

impl ModelDay {
    /// The day's tokens: its input tokens plus its output tokens.
    fn tokens(&self) -> i64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// The model's own days, in order.
///
/// The series carries one row per model and day, so the model's own rows
/// are collected here. A day the model did not serve is absent from the
/// series rather than present as a zero.
fn model_days(series: &[crate::public_stats::PublicMonthDay], model_id: &str) -> Vec<ModelDay> {
    let mut days: Vec<ModelDay> = Vec::new();
    for point in series.iter().filter(|point| point.model_id == model_id) {
        match days.iter_mut().find(|day| day.day == point.day) {
            Some(day) => {
                day.requests += point.requests;
                day.errors += point.errors;
                day.input_tokens += point.input_tokens;
                day.output_tokens += point.output_tokens;
            }
            None => days.push(ModelDay {
                day: point.day.clone(),
                requests: point.requests,
                errors: point.errors,
                input_tokens: point.input_tokens,
                output_tokens: point.output_tokens,
            }),
        }
    }
    days.sort_by(|left, right| left.day.cmp(&right.day));
    days
}

/// The geometry of the model's daily chart, in the SVG user coordinate
/// system.
///
/// The viewBox is fixed and the element renders at full width, so the
/// drawing scales with the page without a script and without a bitmap. The
/// area sits in the upper band and the raw daily values sit in the lower
/// band, which is the reference's composition.
const MODEL_CHART_WIDTH: f64 = 960.0;
const MODEL_CHART_HEIGHT: f64 = 330.0;
/// The narrowest left margin the model chart uses; a wider axis label grows
/// the margin from here.
const MODEL_CHART_LEFT: f64 = 56.0;
const MODEL_CHART_RIGHT: f64 = 18.0;
const MODEL_CHART_TOP: f64 = 20.0;
const MODEL_CHART_AREA_BOTTOM: f64 = 188.0;
const MODEL_CHART_BAR_TOP: f64 = 216.0;
const MODEL_CHART_BAR_BOTTOM: f64 = 280.0;
const MODEL_CHART_LABEL_Y: f64 = 302.0;

/// The model's daily chart: an area over the daily tokens, with the same
/// daily figures as a bar strip beneath it.
fn build_model_day_chart(days: &[ModelDay], model_id: &str) -> String {
    let busiest = days.iter().map(|day| day.tokens()).max().unwrap_or(0);
    if busiest <= 0 {
        return String::new();
    }
    let (top, divisions) = chart_scale(busiest);
    let axis_labels: Vec<String> = (0..=divisions)
        .map(|division| group_digits(top * division / divisions))
        .collect();
    let longest_label = axis_labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(0) as f64;
    let left = (longest_label * 7.5 + 18.0).max(MODEL_CHART_LEFT);
    let plot_width = MODEL_CHART_WIDTH - left - MODEL_CHART_RIGHT;
    let band = plot_width / days.len() as f64;
    let bar_width = (band * 0.5).max(1.5);
    let area_height = MODEL_CHART_AREA_BOTTOM - MODEL_CHART_TOP;
    let bar_height = MODEL_CHART_BAR_BOTTOM - MODEL_CHART_BAR_TOP;
    let gradient = format!("site-area-{}", chart_id_slug(model_id));

    let mut points: Vec<(f64, f64)> = Vec::new();
    for (index, day) in days.iter().enumerate() {
        let x = left + band * index as f64 + band / 2.0;
        let y = MODEL_CHART_AREA_BOTTOM - (day.tokens() as f64 / top as f64) * area_height;
        points.push((x, y));
    }

    let peak = days
        .iter()
        .max_by_key(|day| day.tokens())
        .map(|day| (day.tokens(), day.day.clone()))
        .unwrap_or((0, String::new()));
    let label = format!(
        "This model's daily tokens across the published thirty-day window, peaking at {} tokens on {}.",
        group_digits(peak.0),
        peak.1
    );

    let mut svg = String::new();
    svg.push_str(&format!(
        r#"<div class="site-chart-wrap"><svg class="site-chart site-model-chart" viewBox="0 0 {} {}" role="img" aria-label="{}"><defs><linearGradient id="{gradient}" x1="0" y1="0" x2="0" y2="1"><stop class="site-chart-area-stop-0" offset="0"></stop><stop class="site-chart-area-stop-1" offset="1"></stop></linearGradient></defs>"#,
        MODEL_CHART_WIDTH as i64,
        MODEL_CHART_HEIGHT as i64,
        html_escape(&label),
    ));

    // The scale: the same round ceiling the stacked chart uses, labelled
    // with grouped digits so a large token total stays readable.
    svg.push_str(r#"<g class="site-chart-grid" aria-hidden="true">"#);
    for division in 0..=divisions {
        let value = top * division / divisions;
        let y = MODEL_CHART_AREA_BOTTOM - (value as f64 / top as f64) * area_height;
        svg.push_str(&format!(
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"></line><text x="{:.1}" y="{:.1}" text-anchor="end">{}</text>"#,
            left,
            y,
            MODEL_CHART_WIDTH - MODEL_CHART_RIGHT,
            y,
            left - 8.0,
            y + 4.0,
            axis_labels[division as usize]
        ));
    }
    svg.push_str("</g>");

    // The bar strip's dashed baseline, and the days along the bottom.
    svg.push_str(r#"<g class="site-chart-axis" aria-hidden="true">"#);
    svg.push_str(&format!(
        r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"></line>"#,
        left,
        MODEL_CHART_BAR_BOTTOM,
        MODEL_CHART_WIDTH - MODEL_CHART_RIGHT,
        MODEL_CHART_BAR_BOTTOM
    ));
    for index in labelled_indices(days.len(), 8) {
        svg.push_str(&format!(
            r#"<text x="{:.1}" y="{:.1}">{}</text>"#,
            left + band * index as f64 + band / 2.0,
            MODEL_CHART_LABEL_Y,
            html_escape(day_label(&days[index].day))
        ));
    }
    svg.push_str("</g>");

    // The raw daily values, repeated beneath the smoothed area.
    for (index, day) in days.iter().enumerate() {
        let height = (day.tokens() as f64 / top as f64) * bar_height;
        if height <= 0.0 {
            continue;
        }
        svg.push_str(&format!(
            r#"<rect class="site-chart-bar" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"></rect>"#,
            left + band * index as f64 + (band - bar_width) / 2.0,
            MODEL_CHART_BAR_BOTTOM - height,
            bar_width,
            height
        ));
    }

    // The area: the same daily values, smoothed.
    let line = smooth_line(&points);
    svg.push_str(&format!(
        r#"<path d="{} L{:.1},{:.1} L{:.1},{:.1} Z" fill="url(#{gradient})" stroke="none"></path>"#,
        line,
        points
            .last()
            .map(|point| point.0)
            .unwrap_or(MODEL_CHART_LEFT),
        MODEL_CHART_AREA_BOTTOM,
        points
            .first()
            .map(|point| point.0)
            .unwrap_or(MODEL_CHART_LEFT),
        MODEL_CHART_AREA_BOTTOM,
    ));
    svg.push_str(&format!(
        r#"<path class="site-chart-series" d="{}"></path>"#,
        line
    ));
    if let Some((x, y)) = points.last() {
        svg.push_str(&format!(
            r#"<circle class="site-chart-series-dot" cx="{x:.1}" cy="{y:.1}" r="3.5"></circle>"#
        ));
    }
    svg.push_str("</svg></div>");
    svg
}

/// The buckets a chart labels, laid out from the newest one backwards.
///
/// A label is drawn for every step-th bucket, counting back from the last
/// one, so the labels are evenly spaced and the newest is always named.
/// Two labels never crowd one another.
fn labelled_indices(count: usize, wanted: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let step = count.div_ceil(wanted.max(1)).max(1);
    let mut indices = Vec::new();
    let mut index = count - 1;
    loop {
        indices.push(index);
        if index < step {
            break;
        }
        index -= step;
    }
    indices.reverse();
    indices
}

/// The table that mirrors the model's daily chart.
///
/// Its rows are the chart's days and its columns are the figures the chart
/// draws, so every figure the chart shows is also readable as text.
fn render_model_day_table(days: &[ModelDay]) -> String {
    let mut html = String::from(
        r#"<div class="site-table-wrap site-aligned"><table><caption class="site-caption">This model's daily figures across the published thirty-day window. The area and the strip above it draw the token column.</caption><thead><tr><th scope="col">Day</th><th scope="col">Requests</th><th scope="col">Errors</th><th scope="col">Input tokens</th><th scope="col">Output tokens</th><th scope="col">Tokens</th></tr></thead><tbody>"#,
    );
    for day in days {
        html.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            html_escape(&day.day),
            group_digits(day.requests),
            group_digits(day.errors),
            group_digits(day.input_tokens),
            group_digits(day.output_tokens),
            group_digits(day.tokens()),
        ));
    }
    html.push_str("</tbody></table></div>");
    html
}

/// A smooth path through a series of points.
///
/// The curve is a monotone cubic Hermite spline (PCHIP tangents) written as
/// cubic Béziers, so the line reads as the reference's trend line without
/// dipping below the baseline or overshooting a local peak. It is a
/// presentation curve: it passes through the published points and adds no
/// figure of its own.
fn smooth_line(points: &[(f64, f64)]) -> String {
    if points.is_empty() {
        return String::new();
    }
    if points.len() == 1 {
        // One published day is one point. The path is a move to it, so the
        // drawing stays a valid path and the dot marks the day.
        return format!("M{:.1},{:.1}", points[0].0, points[0].1);
    }
    let mut slopes = Vec::with_capacity(points.len() - 1);
    for pair in points.windows(2) {
        let dx = pair[1].0 - pair[0].0;
        slopes.push(if dx.abs() < f64::EPSILON {
            0.0
        } else {
            (pair[1].1 - pair[0].1) / dx
        });
    }
    let mut tangents = vec![0.0f64; points.len()];
    tangents[0] = slopes[0];
    let last = points.len() - 1;
    tangents[last] = slopes[last - 1];
    for index in 1..last {
        let previous = slopes[index - 1];
        let next = slopes[index];
        if previous == 0.0 || next == 0.0 || previous.signum() != next.signum() {
            tangents[index] = 0.0;
            continue;
        }
        let left = points[index].0 - points[index - 1].0;
        let right = points[index + 1].0 - points[index].0;
        if left <= 0.0 || right <= 0.0 {
            tangents[index] = 0.0;
            continue;
        }
        let first_weight = 2.0 * right + left;
        let second_weight = right + 2.0 * left;
        let denominator = first_weight / previous + second_weight / next;
        tangents[index] = if denominator.abs() < f64::EPSILON {
            0.0
        } else {
            (first_weight + second_weight) / denominator
        };
    }
    let mut path = format!("M{:.1},{:.1}", points[0].0, points[0].1);
    for index in 1..points.len() {
        let previous = points[index - 1];
        let current = points[index];
        let dx = current.0 - previous.0;
        let first_control_x = previous.0 + dx / 3.0;
        let second_control_x = current.0 - dx / 3.0;
        let low = previous.1.min(current.1);
        let high = previous.1.max(current.1);
        let first_control_y = (previous.1 + tangents[index - 1] * dx / 3.0).clamp(low, high);
        let second_control_y = (current.1 - tangents[index] * dx / 3.0).clamp(low, high);
        path.push_str(&format!(
            "C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
            first_control_x,
            first_control_y,
            second_control_x,
            second_control_y,
            current.0,
            current.1
        ));
    }
    path
}

/// A chart's gradient id, derived from the model it draws.
///
/// The id names one gradient on the page, so it carries the model's own
/// identifier in a form an HTML id accepts.
fn chart_id_slug(model_id: &str) -> String {
    let mut slug = String::new();
    for character in model_id.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if slug.is_empty() {
        "model".to_owned()
    } else {
        slug
    }
}

/// The directory of the published models.
///
/// The list is the operator's order, and each row carries a compact fact
/// line and a link to the model's own page.
fn render_model_directory(published: &PublishedModels) -> String {
    let rule = "This page lists the models the operator publishes, and a published model is one this instance can serve. Publishing a model grants no access: a model may be described here and still be refused to a user who is not entitled to call it.";
    if published.published_model_ids.is_empty() {
        return format!(
            r#"<header class="site-page-head"><h1 class="site-display">Models</h1></header>{}"#,
            flat_sections(&format!(
                r#"<section class="site-card"><p class="site-note">This instance publishes no models yet.</p><p class="site-note">{rule}</p></section>"#
            ))
        );
    }
    let mut rows = String::new();
    for model_id in &published.published_model_ids {
        let line = published.fact_line(model_id);
        rows.push_str(&format!(
            r#"<tr><th scope="row"><a href="{}">{}</a></th><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            html_escape(model_page_path(model_id)),
            html_escape(published.display_name(model_id)),
            html_escape(&line.author),
            html_escape(&line.context),
            html_escape(&line.output),
            html_escape(&line.price),
        ));
    }
    let section = format!(
        r#"<section class="site-card"><p class="site-note">{rule}</p><div class="site-table-wrap site-facts site-directory-table"><table><thead><tr><th scope="col">Model</th><th scope="col">Author</th><th scope="col">Context</th><th scope="col">Output</th><th scope="col">Price</th></tr></thead><tbody>{rows}</tbody></table></div></section>"#
    );
    format!(
        r#"<header class="site-page-head"><h1 class="site-display">Models</h1><p class="site-subtitle">The models this instance publishes, with the facts a reader needs to choose one.</p></header>{}"#,
        flat_sections(&section)
    )
}

fn render_model_day_window(stats: &crate::public_stats::PublicStats, model_id: &str) -> String {
    let heading = format!("Last {} hours", stats.window_seconds / 3600);
    let Some(model) = stats.models.iter().find(|model| model.model_id == model_id) else {
        return render_model_window_card(
            &heading,
            "Requests, errors, and latency, measured from the request log.",
            &[],
            "This model is not in the published per-model rows for this window; no figures are shown.",
        );
    };
    let rows = [
        ("Requests", group_digits(model.requests)),
        ("Errors", group_digits(model.errors)),
        (
            "Average latency (ms)",
            rounded_milliseconds(model.avg_latency_ms),
        ),
        (
            "p50 time to first token (ms)",
            rounded_milliseconds(model.p50_ttft_ms),
        ),
        (
            "p99 time to first token (ms)",
            rounded_milliseconds(model.p99_ttft_ms),
        ),
    ];
    render_model_window_card(
        &heading,
        "Requests, errors, and latency, measured from the request log.",
        &rows,
        "",
    )
}

fn render_model_week_window(week: &crate::public_stats::PublicWeek, model_id: &str) -> String {
    let heading = format!("Last {} days", week.window_seconds / 86_400);
    let Some(model) = week.models.iter().find(|model| model.model_id == model_id) else {
        return render_model_window_card(
            &heading,
            "Requests, tokens, shares, and latency, with the change against the preceding week.",
            &[],
            "This model carried no traffic in this window; no figures are shown.",
        );
    };
    let rows = model_week_rows(model);
    render_model_window_card(
        &heading,
        "Requests, tokens, shares, and latency, with the change against the preceding week.",
        &rows,
        "",
    )
}

fn render_model_month_window(month: &crate::public_stats::PublicMonth, model_id: &str) -> String {
    let heading = format!("Last {} days", month.window_seconds / 86_400);
    let Some(model) = month.models.iter().find(|model| model.model_id == model_id) else {
        return render_model_window_card(
            &heading,
            "Requests, tokens, shares, and latency.",
            &[],
            "This model is not in the published per-model rows for this window; no figures are shown.",
        );
    };
    let rows = [
        ("Requests", group_digits(model.requests)),
        ("Errors", group_digits(model.errors)),
        ("Input tokens", group_digits(model.input_tokens)),
        ("Output tokens", group_digits(model.output_tokens)),
        ("Tokens", group_digits(model.tokens)),
        ("Request share", published_percent(model.share_pct)),
        ("Token share", published_percent(model.token_share_pct)),
        ("Cache reads", group_digits(model.cache_read_tokens)),
        ("Cache writes", group_digits(model.cache_write_tokens)),
        (
            "Cache read share",
            published_percent(model.cache_read_share_pct),
        ),
        (
            "Average latency (ms)",
            rounded_milliseconds(model.avg_latency_ms),
        ),
    ];
    render_model_window_card(
        &heading,
        "Requests, tokens, shares, and latency.",
        &rows,
        "",
    )
}

/// Format the week-over-week token change, preserving its sign.
fn render_change(change: Option<f64>) -> String {
    match change {
        Some(value) if value > 0.0 => format!("+{value:.1}%"),
        Some(value) => format!("{value:.1}%"),
        None => "—".to_owned(),
    }
}

fn model_week_rows(model: &crate::public_stats::PublicWeekModel) -> Vec<(&'static str, String)> {
    vec![
        ("Requests", group_digits(model.requests)),
        ("Errors", group_digits(model.errors)),
        ("Input tokens", group_digits(model.input_tokens)),
        ("Output tokens", group_digits(model.output_tokens)),
        ("Tokens", group_digits(model.tokens)),
        ("Request share", published_percent(model.share_pct)),
        ("Token share", published_percent(model.token_share_pct)),
        ("Cache reads", group_digits(model.cache_read_tokens)),
        ("Cache writes", group_digits(model.cache_write_tokens)),
        (
            "Cache read share",
            published_percent(model.cache_read_share_pct),
        ),
        (
            "Average latency (ms)",
            rounded_milliseconds(model.avg_latency_ms),
        ),
        ("Token change", render_change(model.token_change_pct)),
    ]
}

fn render_model_window_card(
    heading: &str,
    subtitle: &str,
    rows: &[(&str, String)],
    empty_note: &str,
) -> String {
    let mut html = format!(
        r#"<section class="site-card">{}"#,
        section_head(heading, subtitle)
    );
    if rows.is_empty() {
        html.push_str(&format!(
            r#"<p class="site-note">{}</p>"#,
            html_escape(empty_note)
        ));
    } else {
        html.push_str(r#"<dl class="site-metrics">"#);
        for (label, value) in rows {
            html.push_str(&format!(
                r#"<div class="site-metric"><dt>{}</dt><dd>{}</dd></div>"#,
                html_escape(label),
                html_escape(value)
            ));
        }
        html.push_str("</dl>");
    }
    html.push_str("</section>");
    html
}

fn render_model_methodology() -> String {
    let definitions = [
        (
            "Windows",
            "The trailing 24 hours come from the request log; the trailing 7 and 30 days come from flushed aggregates, and each window is fixed.",
        ),
        (
            "Traffic by day",
            "This model's own requests, errors, and tokens on each day of the published thirty-day window, read from flushed aggregates.",
        ),
        (
            "Requests",
            "The count of requests attributed to this model in the window.",
        ),
        (
            "Errors",
            "The count of this model's requests that finished with an error status.",
        ),
        (
            "Input tokens",
            "The input-token count attributed to this model by the provider.",
        ),
        (
            "Output tokens",
            "The output-token count attributed to this model by the provider.",
        ),
        (
            "Tokens",
            "Input tokens plus output tokens; cache reads and writes remain separate figures.",
        ),
        (
            "Request share",
            "This model's requests divided by all requests in the window.",
        ),
        (
            "Token share",
            "This model's input plus output tokens divided by the window's input plus output tokens.",
        ),
        (
            "Cache reads",
            "The number of tokens the provider reports as served from its cache.",
        ),
        (
            "Cache writes",
            "The number of tokens the provider reports as written to its cache.",
        ),
        (
            "Cache read share",
            "Cache reads divided by canonical prompt tokens: uncached input plus cache reads, where rows written before this convention keep their earlier input count so a mixed window understates the share for those rows.",
        ),
        (
            "Average latency",
            "The summed upstream latency for this model divided by its requests.",
        ),
        (
            "p50 time to first token",
            "The median time to first token from requests in the trailing request-backed day.",
        ),
        (
            "p99 time to first token",
            "The 99th-percentile time to first token from requests in the trailing request-backed day.",
        ),
        (
            "Token change",
            "The model's tokens in the published week compared with the same seven-day window one period earlier; no change is shown when that earlier window has no traffic.",
        ),
        (
            "Combined totals",
            "Each combined figure is the sum of the two selected model rows, not a total for the whole instance.",
        ),
        (
            "Coverage",
            "A window shows a model row only when it is among that window's published per-model rows; an absent row is not treated as zero.",
        ),
    ];
    let mut html = String::from(
        r#"<section class="site-card site-methodology"><div class="site-table-wrap site-facts"><table><thead><tr><th scope="col">Figure</th><th scope="col">Definition</th></tr></thead><tbody>"#,
    );
    html.push_str(&section_head(
        "Methodology",
        "How each figure on this page is measured.",
    ));
    for (figure, definition) in definitions {
        html.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td></tr>"#,
            html_escape(figure),
            html_escape(definition)
        ));
    }
    html.push_str("</tbody></table></div></section>");
    html
}

fn render_model_comparison(
    site: &SiteContent,
    stats: Option<&crate::public_stats::PublicStats>,
    published: &PublishedModels,
    first: &str,
    second: &str,
    benchmarks: &[crate::public_stats::PublicModelBenchmarks],
    registration_available: bool,
) -> String {
    let first_group = benchmark_group(benchmarks, first);
    let second_group = benchmark_group(benchmarks, second);
    let first_facts = published.model_facts(first, benchmark_rows(first_group));
    let second_facts = published.model_facts(second, benchmark_rows(second_group));
    let first_label = published.display_name(first);
    let second_label = published.display_name(second);
    let week = match stats {
        Some(stats) => format!(
            "<section class=\"site-card\">{}<div class=\"site-table-wrap\"><table><thead><tr><th scope=\"col\">Figure</th><th scope=\"col\">{}</th><th scope=\"col\">{}</th></tr></thead><tbody>{}</tbody></table></div>{}</section>",
            section_head("Last 7 days", ""),
            html_escape(&first_label),
            html_escape(&second_label),
            comparison_week_rows(&stats.week, first, second),
            render_combined_totals(&stats.week, first, second),
        ),
        None => format!(
            "<section class=\"site-card\">{}<p class=\"site-note\">This instance does not publish its traffic figures.</p></section>",
            section_head("Last 7 days", "")
        ),
    };
    let sections = format!(
        r#"{}{}{}{}{}"#,
        render_comparison_control(published, first, second),
        render_comparison_facts(&first_label, &second_label, &first_facts, &second_facts),
        render_comparison_benchmarks(published, benchmarks),
        week,
        render_model_methodology(),
    );
    let body = format!(
        r#"<header class="site-page-head"><h1 class="site-display">Model comparison</h1><p class="site-subtitle">Two published models, side by side. The pair is drawn from the models this instance publishes; the default pair is the first two in the operator's order.</p></header>{}"#,
        flat_sections(&sections)
    );
    model_page_response(
        site,
        "Model comparison",
        "A comparison of two published models.",
        MODEL_COMPARISON_PATH,
        &body,
        registration_available,
    )
}

/// The comparison control: two bounded selects over the published models.
///
/// The control is a native form and carries no other state, so the surface
/// still runs no program.
fn render_comparison_control(published: &PublishedModels, first: &str, second: &str) -> String {
    let mut html = format!(
        r#"<form class="site-period-control" method="get" action="{MODEL_COMPARISON_PATH}"><div class="form-field site-period-field"><label for="site-compare-model-a">First model</label><select id="site-compare-model-a" name="model_a">"#,
    );
    html.push_str(&comparison_options(published, first));
    html.push_str(
        r#"</select></div><div class="form-field site-period-field"><label for="site-compare-model-b">Second model</label><select id="site-compare-model-b" name="model_b">"#,
    );
    html.push_str(&comparison_options(published, second));
    html.push_str(
        r#"</select></div><button class="site-period-submit" type="submit">Compare models</button></form>"#,
    );
    html
}

/// The options of one comparison select, in the operator's order.
fn comparison_options(published: &PublishedModels, selected: &str) -> String {
    let mut options = String::new();
    for model_id in &published.published_model_ids {
        let marker = if model_id == selected {
            " selected"
        } else {
            ""
        };
        options.push_str(&format!(
            r#"<option value="{}"{marker}>{}</option>"#,
            html_escape(percent_encode(model_id)),
            html_escape(published.display_name(model_id)),
        ));
    }
    options
}

/// The facts of two compared models, side by side.
fn render_comparison_facts(
    first_label: &str,
    second_label: &str,
    first_facts: &[crate::public_model_facts::Fact],
    second_facts: &[crate::public_model_facts::Fact],
) -> String {
    format!(
        r#"<section class="site-card site-model-facts">{}<p class="site-note">Each row names the fact and what it means; the two value columns are the compared models' own values for it.</p><div class="site-table-wrap site-facts site-compare-facts"><table><thead><tr><th scope="col">Fact</th><th scope="col">{}</th><th scope="col">{}</th><th scope="col">Meaning</th></tr></thead><tbody>{}</tbody></table></div></section>"#,
        section_head("Model facts", ""),
        html_escape(first_label),
        html_escape(second_label),
        comparison_fact_rows(first_facts, second_facts),
    )
}

/// The fact rows of two models, side by side.
fn comparison_fact_rows(
    first: &[crate::public_model_facts::Fact],
    second: &[crate::public_model_facts::Fact],
) -> String {
    let mut rows = String::new();
    for (left, right) in first.iter().zip(second.iter()) {
        rows.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            html_escape(left.label),
            published_fact_value(left),
            published_fact_value(right),
            html_escape(left.definition()),
        ));
    }
    rows
}

/// The week figures of two models, side by side.
///
/// A model that carried no traffic in the window says so; the absence is
/// never published as a zero.
fn comparison_week_rows(
    week: &crate::public_stats::PublicWeek,
    first: &str,
    second: &str,
) -> String {
    let first_rows = week_rows(week, first);
    let second_rows = week_rows(week, second);
    let labels: Vec<&'static str> = if !first_rows.is_empty() {
        first_rows.iter().map(|(label, _)| *label).collect()
    } else {
        second_rows.iter().map(|(label, _)| *label).collect()
    };
    let mut rows = String::new();
    for label in labels {
        let left = first_rows
            .iter()
            .find(|(candidate, _)| *candidate == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| "no traffic in this window".to_owned());
        let right = second_rows
            .iter()
            .find(|(candidate, _)| *candidate == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| "no traffic in this window".to_owned());
        rows.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td></tr>"#,
            html_escape(label),
            html_escape(&left),
            html_escape(&right),
        ));
    }
    rows
}

/// The week rows of one model, when it carries traffic in that window.
fn week_rows(
    week: &crate::public_stats::PublicWeek,
    model_id: &str,
) -> Vec<(&'static str, String)> {
    week.models
        .iter()
        .find(|model| model.model_id == model_id)
        .map(model_week_rows)
        .unwrap_or_default()
}

/// The combined totals card, when both models carry traffic in the window.
fn render_combined_totals(
    week: &crate::public_stats::PublicWeek,
    first: &str,
    second: &str,
) -> String {
    let (Some(first_model), Some(second_model)) = (
        week.models.iter().find(|model| model.model_id == first),
        week.models.iter().find(|model| model.model_id == second),
    ) else {
        return String::new();
    };
    let combined = [
        (
            "Requests",
            group_digits(first_model.requests.saturating_add(second_model.requests)),
        ),
        (
            "Errors",
            group_digits(first_model.errors.saturating_add(second_model.errors)),
        ),
        (
            "Input tokens",
            group_digits(
                first_model
                    .input_tokens
                    .saturating_add(second_model.input_tokens),
            ),
        ),
        (
            "Output tokens",
            group_digits(
                first_model
                    .output_tokens
                    .saturating_add(second_model.output_tokens),
            ),
        ),
        (
            "Tokens",
            group_digits(first_model.tokens.saturating_add(second_model.tokens)),
        ),
        (
            "Cache reads",
            group_digits(
                first_model
                    .cache_read_tokens
                    .saturating_add(second_model.cache_read_tokens),
            ),
        ),
        (
            "Cache writes",
            group_digits(
                first_model
                    .cache_write_tokens
                    .saturating_add(second_model.cache_write_tokens),
            ),
        ),
    ];
    render_model_window_card(
        "Combined totals for the selected models",
        "The selected window, added across the two compared models.",
        &combined,
        "",
    )
}

fn model_page_response(
    site: &SiteContent,
    title: &str,
    description: &str,
    path: &str,
    body: &str,
    registration_available: bool,
) -> String {
    let identity = PageIdentity::page(title, description, path);
    let navigation = navigation_markup(site, path);
    render_shell(
        &identity,
        body,
        site,
        &navigation,
        registration_available,
        false,
    )
}

fn published_percent(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.1}%")
    } else {
        "—".to_owned()
    }
}

/// The lead of the statistics page.
///
/// The lead carries the freshness stamp, the period control, and the
/// one-sentence summary of the selected period. It sits above the published
/// sections rather than inside the first of them.
fn render_stats_lead(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let mut html = String::new();
    html.push_str(&render_stats_freshness(stats));
    html.push_str(&render_period_control(stats.period));
    html.push_str(&render_period_summary(stats));
    html
}

/// The published sections of the statistics page.
fn render_stats_sections(
    stats: &crate::public_stats::PublicPeriodStats,
    benchmarks: &[crate::public_stats::PublicModelBenchmarks],
    published: Option<&PublishedModels>,
) -> String {
    let mut html = String::new();
    html.push_str(&render_period_totals(stats));
    html.push_str(&render_period_latency(stats));
    html.push_str(&render_period_members(stats));
    html.push_str(&render_period_author_shares(stats));
    if stats.source == crate::public_stats::PublicPeriodSource::UsageRollups {
        html.push_str(&render_period_provider_shares(stats));
    }
    if stats.source == crate::public_stats::PublicPeriodSource::Requests {
        html.push_str(&render_period_geography(stats));
    }
    html.push_str(&render_period_leaderboard(stats, published));
    html.push_str(&render_period_traffic(stats, published));
    html.push_str(&render_period_models(stats, published));
    html.push_str(&render_period_benchmarks(stats, benchmarks));
    html.push_str(&render_stats_methodology());
    flat_sections(&html)
}

fn render_period_control(period: crate::public_stats::PublicPeriod) -> String {
    let mut html = String::from(
        r#"<form class="site-period-control site-period-control-single" method="get" action="/site/stats"><div class="form-field site-period-field"><label for="site-stats-period">Period</label><select id="site-stats-period" name="period">"#,
    );
    for token in crate::public_stats::PUBLIC_PERIODS {
        let selected = if token == period.token() {
            " selected"
        } else {
            ""
        };
        let label = match token {
            "1h" => "Last 1 hour",
            "6h" => "Last 6 hours",
            "12h" => "Last 12 hours",
            "24h" => "Last 24 hours",
            "2d" => "Last 2 days",
            "7d" => "Last 7 days",
            "14d" => "Last 14 days",
            "30d" => "Last 30 days",
            _ => continue,
        };
        html.push_str(&format!(
            r#"<option value="{token}"{selected}>{label}</option>"#
        ));
    }
    html.push_str(
        r#"</select></div><button class="site-period-submit" type="submit">Show period</button></form>"#,
    );
    html
}

fn period_name(period: crate::public_stats::PublicPeriod) -> &'static str {
    match period {
        crate::public_stats::PublicPeriod::OneHour => "the last hour",
        crate::public_stats::PublicPeriod::SixHours => "the last 6 hours",
        crate::public_stats::PublicPeriod::TwelveHours => "the last 12 hours",
        crate::public_stats::PublicPeriod::Day => "the last 24 hours",
        crate::public_stats::PublicPeriod::TwoDays => "the last 2 days",
        crate::public_stats::PublicPeriod::Week => "the last 7 days",
        crate::public_stats::PublicPeriod::TwoWeeks => "the last 14 days",
        crate::public_stats::PublicPeriod::Month => "the last 30 days",
    }
}

/// The selected period's length, as the page names it.
fn period_label(period: crate::public_stats::PublicPeriod) -> &'static str {
    match period {
        crate::public_stats::PublicPeriod::OneHour => "1 hour",
        crate::public_stats::PublicPeriod::SixHours => "6 hours",
        crate::public_stats::PublicPeriod::TwelveHours => "12 hours",
        crate::public_stats::PublicPeriod::Day => "24 hours",
        crate::public_stats::PublicPeriod::TwoDays => "2 days",
        crate::public_stats::PublicPeriod::Week => "7 days",
        crate::public_stats::PublicPeriod::TwoWeeks => "14 days",
        crate::public_stats::PublicPeriod::Month => "30 days",
    }
}

/// The selected period's length, as the noun the change note uses.
fn period_window_noun(period: crate::public_stats::PublicPeriod) -> &'static str {
    match period {
        crate::public_stats::PublicPeriod::OneHour => "one-hour",
        crate::public_stats::PublicPeriod::SixHours => "six-hour",
        crate::public_stats::PublicPeriod::TwelveHours => "twelve-hour",
        crate::public_stats::PublicPeriod::Day => "twenty-four-hour",
        crate::public_stats::PublicPeriod::TwoDays => "two-day",
        crate::public_stats::PublicPeriod::Week => "seven-day",
        crate::public_stats::PublicPeriod::TwoWeeks => "fourteen-day",
        crate::public_stats::PublicPeriod::Month => "thirty-day",
    }
}

/// The timestamp and source for the selected traffic window.
fn render_stats_freshness(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let generated = stats.generated_at.trim();
    let machine = format!("{}Z", generated.replace(' ', "T"));
    let source = match stats.source {
        crate::public_stats::PublicPeriodSource::Requests => "the request log",
        crate::public_stats::PublicPeriodSource::UsageRollups => "flushed usage aggregates",
    };
    format!(
        r#"<p class="site-eyebrow"><span class="site-pip" aria-hidden="true"></span>Updated <time datetime="{}">{}</time> UTC</p><p class="site-freshness">Traffic covers {} from {} and is grouped by {}.{lag}</p>"#,
        html_escape(&machine),
        html_escape(generated),
        period_name(stats.period),
        source,
        match stats.granularity {
            crate::public_stats::PublicPeriodGranularity::Hour => "hour",
            crate::public_stats::PublicPeriodGranularity::Day => "day",
        },
        lag = if stats.source == crate::public_stats::PublicPeriodSource::UsageRollups {
            " Aggregates are flushed periodically, so the newest minutes can lag behind the request log."
        } else {
            ""
        }
    )
}

/// The one-sentence summary of the selected period.
fn render_period_summary(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let totals = &stats.totals;
    format!(
        r#"<p class="site-summary">Over the trailing {} this instance served {} requests across {} models, with {} errors.</p>"#,
        period_label(stats.period),
        group_digits(totals.requests),
        totals.distinct_models,
        group_digits(totals.errors)
    )
}

fn render_period_totals(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let totals = &stats.totals;
    let mut rows = vec![
        ("Requests", group_digits(totals.requests)),
        ("Successes", group_digits(totals.successes)),
        ("Errors", group_digits(totals.errors)),
        ("Input tokens", group_digits(totals.input_tokens)),
        ("Output tokens", group_digits(totals.output_tokens)),
        ("Cache reads", group_digits(totals.cache_read_tokens)),
        ("Cache writes", group_digits(totals.cache_write_tokens)),
        (
            "Average latency (ms)",
            rounded_milliseconds(totals.avg_latency_ms),
        ),
        ("Tokens per second", rounded_rate(totals.tokens_per_second)),
        ("Distinct models", group_digits(totals.distinct_models)),
        (
            "Cache read share",
            published_percent(totals.cache_read_share_pct),
        ),
    ];
    if stats.period == crate::public_stats::PublicPeriod::Day {
        rows.push((
            "Exact p50 time to first token (ms)",
            optional_milliseconds(totals.p50_ttft_ms),
        ));
        rows.push((
            "Exact p99 time to first token (ms)",
            optional_milliseconds(totals.p99_ttft_ms),
        ));
    }
    let mut html = format!(
        r#"<section class="site-card">{}<dl class="site-metrics">"#,
        section_head(
            &format!("Traffic totals for {}", period_name(stats.period)),
            "Every request this instance served in the window, and the tokens it moved.",
        )
    );
    for (label, value) in rows {
        html.push_str(&format!(
            r#"<div class="site-metric"><dt>{}</dt><dd>{}</dd></div>"#,
            html_escape(label),
            html_escape(&value)
        ));
    }
    html.push_str("</dl></section>");
    html
}

fn render_period_latency(stats: &crate::public_stats::PublicPeriodStats) -> String {
    if stats.period != crate::public_stats::PublicPeriod::Month {
        return String::new();
    }
    let Some(percentiles) = stats.histogram_percentiles else {
        return format!(
            r#"<section class="site-card">{}<p class="site-note">No latency histogram observations are available for this period.</p></section>"#,
            section_head(
                "Estimated time to first token, last 30 days",
                "Read from the fixed latency histogram of the thirty-day window.",
            )
        );
    };
    let estimate = |label: &str, value: crate::public_stats::PublicQuantileEstimate| {
        let bound = if value.lower_bound_only {
            ", at least"
        } else {
            ""
        };
        format!(
            r#"<div class="site-metric"><dt>{label} (ms{bound})</dt><dd>{}</dd></div>"#,
            value.ms
        )
    };
    let floor_note = if percentiles.p50.lower_bound_only || percentiles.p99.lower_bound_only {
        r#"<p class="site-note">A figure marked at least is read from the histogram's open-ended band, which has no upper bound, so the resolution does not bound that figure.</p>"#
    } else {
        ""
    };
    format!(
        r#"<section class="site-card">{}<dl class="site-metrics">{}{}<div class="site-metric"><dt>Histogram resolution (ms)</dt><dd>{resolution}</dd></div></dl>{floor_note}</section>"#,
        section_head(
            "Estimated time to first token, last 30 days",
            "Read from the fixed latency histogram of the thirty-day window.",
        ),
        estimate("Estimated p50", percentiles.p50),
        estimate("Estimated p99", percentiles.p99),
        resolution = percentiles.resolution_ms,
    )
}

fn render_period_members(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let members = &stats.distinct_members;
    let member_value = if members.withheld || members.distinct_members.is_none() {
        "Withheld — fewer than five distinct members.".to_owned()
    } else {
        group_digits(members.distinct_members.unwrap_or_default())
    };
    let retention = &stats.weekly_retention;
    let retention_value = if retention.withheld || retention.retention_pct.is_none() {
        "Withheld — the first-week cohort has fewer than five members.".to_owned()
    } else {
        format!(
            "{} ({} of {} members)",
            published_percent(retention.retention_pct.unwrap_or_default()),
            group_digits(retention.retained_members.unwrap_or_default()),
            group_digits(retention.cohort_members.unwrap_or_default())
        )
    };
    format!(
        r#"<section class="site-card">{}<dl class="site-metrics"><div class="site-metric"><dt>Unique members, {}</dt><dd>{}</dd></div><div class="site-metric"><dt>Weekly retention, {}</dt><dd>{}</dd></div></dl><p class="site-note">The member count uses its fixed trailing 24-hour request window. Retention uses its fixed trailing 30-day window and the first seven days as its cohort. Shared-key requests without a member identity are excluded from the member count.</p></section>"#,
        section_head("Member activity", ""),
        html_escape(members.window_label),
        html_escape(&member_value),
        html_escape(retention.window_label),
        html_escape(&retention_value)
    )
}

fn render_period_author_shares(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let mut html = format!(
        r#"<section class="site-card">{}"#,
        section_head(
            &format!("Author share, {}", period_name(stats.period)),
            "How the window's requests divide across the model authors this instance maps.",
        )
    );
    if stats.author_shares.is_empty() {
        html.push_str("<p class=\"site-note\">No mapped or unmapped author traffic is available for this period.</p>");
    } else {
        html.push_str(r#"<div class="site-table-wrap"><table><thead><tr><th scope="col">Author</th><th scope="col">Requests</th><th scope="col">Share</th></tr></thead><tbody>"#);
        for share in &stats.author_shares {
            let author = share.author.as_deref().unwrap_or("Unmapped models");
            html.push_str(&format!(
                r#"<tr><th scope="row">{}</th><td>{}</td><td class="site-share-cell">{}</td></tr>"#,
                html_escape(author),
                group_digits(share.requests),
                render_share_bar(share.share_pct)
            ));
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}

fn render_period_provider_shares(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let mut html = format!(
        r#"<section class="site-card">{}"#,
        section_head(
            &format!("Provider share, {}", period_name(stats.period)),
            "How the window's requests divide across the upstream providers.",
        )
    );
    if stats.provider_shares.is_empty() {
        html.push_str(
            "<p class=\"site-note\">No provider shares are available for this period.</p>",
        );
    } else {
        html.push_str(r#"<p class="site-note">Providers below one percent are grouped as Other providers.</p><div class="site-table-wrap"><table><thead><tr><th scope="col">Provider</th><th scope="col">Requests</th><th scope="col">Share</th></tr></thead><tbody>"#);
        for share in &stats.provider_shares {
            html.push_str(&format!(
                r#"<tr><th scope="row">{}</th><td>{}</td><td class="site-share-cell">{}</td></tr>"#,
                html_escape(&share.provider_id),
                group_digits(share.requests),
                render_share_bar(share.share_pct)
            ));
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}

fn render_period_geography(stats: &crate::public_stats::PublicPeriodStats) -> String {
    let mut html = format!(
        r#"<section class="site-card">{}"#,
        section_head(
            &format!("Geography, {}", period_name(stats.period)),
            "Where the window's requests came from.",
        )
    );
    if stats.geography_shares.is_empty() {
        html.push_str("<p class=\"site-note\">No country-level request geography is available for this period.</p>");
    } else {
        html.push_str(r#"<p class="site-note">Countries with fewer than five requests are grouped as Other countries.</p><div class="site-table-wrap"><table><thead><tr><th scope="col">Country</th><th scope="col">Requests</th><th scope="col">Share</th></tr></thead><tbody>"#);
        for share in &stats.geography_shares {
            html.push_str(&format!(
                r#"<tr><th scope="row">{}</th><td>{}</td><td class="site-share-cell">{}</td></tr>"#,
                html_escape(&share.country),
                group_digits(share.requests),
                render_share_bar(share.share_pct)
            ));
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}

fn render_period_traffic(
    stats: &crate::public_stats::PublicPeriodStats,
    published: Option<&PublishedModels>,
) -> String {
    let series = stats
        .series
        .iter()
        .map(|point| crate::public_stats::PublicSeriesPoint {
            hour: point.bucket.clone(),
            model_id: point.model_id.clone(),
            requests: point.requests,
            errors: point.errors,
            input_tokens: point.input_tokens,
            output_tokens: point.output_tokens,
        })
        .collect::<Vec<_>>();
    let (bucket, bucket_lower, label) = match stats.granularity {
        crate::public_stats::PublicPeriodGranularity::Hour => {
            ("Hour", "hour", hour_label as fn(&str) -> String)
        }
        crate::public_stats::PublicPeriodGranularity::Day => {
            ("Day", "day", day_label as fn(&str) -> String)
        }
    };
    let mut html = format!(
        r#"<section class="site-card site-traffic site-period-panel">{}"#,
        section_head(
            &format!("Traffic by {bucket_lower}"),
            "The window's traffic by model, with every bucket's figures beside the chart.",
        )
    );
    html.push_str(&render_metric_control());
    html.push_str(r#"<div class="site-panels">"#);
    for metric in TrafficMetric::ALL {
        html.push_str(&format!(
            r#"<div class="site-panel site-panel-{}" id="site-stats-panel-{}">"#,
            metric.id(),
            metric.id()
        ));
        let aria_label = format!(
            "{} per {} over {}",
            metric.label(),
            bucket_lower,
            period_name(stats.period)
        );
        match build_stats_chart(&series, metric, &aria_label, label, true, published) {
            Some(chart) => {
                html.push_str(&chart);
                html.push_str(&render_aligned_table(
                    &series,
                    metric,
                    bucket,
                    bucket_lower,
                    label,
                    published,
                ));
            }
            None => html.push_str(&render_empty_metric_note(metric)),
        }
        html.push_str("</div>");
    }
    html.push_str("</div></section>");
    html
}

/// One metric panel's empty-state sentence.
fn render_empty_metric_note(metric: TrafficMetric) -> String {
    format!(
        r#"<p class="site-note">{}</p>"#,
        html_escape(metric.empty_note())
    )
}

/// The models' own leaderboard: one card per model.
///
/// The cards repeat the figures the model rows publish, so a reader sees the
/// shape of the traffic before the complete rows. Every figure on a card is
/// text, and the card is decoration over the same numbers, never a second
/// source of them.
fn render_period_leaderboard(
    stats: &crate::public_stats::PublicPeriodStats,
    published: Option<&PublishedModels>,
) -> String {
    if stats.models.is_empty() {
        return String::new();
    }
    let mut html = format!(
        r#"<section class="site-card site-leaderboard-section">{}<p class="site-note">The change is against the same {} window one period earlier.</p><ol class="site-leaderboard">"#,
        section_head(
            &format!("Model leaderboard, last {}", period_label(stats.period)),
            "The models that carried the window's traffic, busiest first.",
        ),
        period_window_noun(stats.period)
    );
    for (index, model) in stats.models.iter().enumerate() {
        let tokens = model.input_tokens.saturating_add(model.output_tokens);
        html.push_str(&format!(
            r#"<li class="site-leaderboard-item"><span class="site-leaderboard-rank">{:02}</span><span class="site-leaderboard-model">{}</span><span class="site-leaderboard-tokens">{}</span><span class="site-leaderboard-change">{}</span><span class="site-leaderboard-share">{}</span><span class="site-leaderboard-facts">{} requests &middot; {} errors &middot; cache read share {:.1}% &middot; mean latency {} ms</span></li>"#,
            index + 1,
            html_escape(published_model_label(published, &model.model_id)),
            group_digits(tokens),
            html_escape(render_change(model.token_change_pct)),
            render_share_bar(model.token_share_pct),
            group_digits(model.requests),
            group_digits(model.errors),
            model.cache_read_share_pct,
            rounded_milliseconds(model.avg_latency_ms)
        ));
    }
    html.push_str("</ol></section>");
    html
}

/// The selected period's per-model rows, each with its share of the period.
///
/// The rows carry the model's own figures: its requests and their share, its
/// tokens and their share, its change against the preceding window, its
/// errors, the two token counts, its cache counters and their share, and its
/// mean latency. No provider, no account, and no member appears.
fn render_period_models(
    stats: &crate::public_stats::PublicPeriodStats,
    published: Option<&PublishedModels>,
) -> String {
    let mut html = format!(
        r#"<section class="site-card">{}"#,
        section_head(
            &format!("By model, last {}", period_label(stats.period)),
            "Every published model's own figures for the window.",
        )
    );
    if stats.models.is_empty() {
        html.push_str(
            "<p class=\"site-note\">No per-model statistics are available for this period.</p>",
        );
    } else {
        html.push_str(r#"<div class="site-table-wrap site-model-table"><table><thead><tr><th scope="col">Rank</th><th scope="col">Model</th><th scope="col">Requests</th><th scope="col">Request share</th><th scope="col">Tokens</th><th scope="col">Token share</th><th scope="col">Token change</th><th scope="col">Errors</th><th scope="col">Input tokens</th><th scope="col">Output tokens</th><th scope="col">Cache reads</th><th scope="col">Cache writes</th><th scope="col">Cache read share</th><th scope="col">Average latency (ms)</th>"#);
        if stats.period == crate::public_stats::PublicPeriod::Day {
            html.push_str(r#"<th scope="col">Exact p50 TTFT (ms)</th><th scope="col">Exact p99 TTFT (ms)</th>"#);
        }
        html.push_str("</tr></thead><tbody>");
        for (index, model) in stats.models.iter().enumerate() {
            let tokens = model.input_tokens.saturating_add(model.output_tokens);
            html.push_str(&format!(
                r#"<tr><td>{:02}</td><th scope="row">{}</th><td>{}</td><td class="site-share-cell">{}</td><td>{}</td><td class="site-share-cell">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.1}%</td><td>{}</td>"#,
                index + 1,
                html_escape(published_model_label(published, &model.model_id)),
                group_digits(model.requests),
                render_share_bar(model.request_share_pct),
                group_digits(tokens),
                render_share_bar(model.token_share_pct),
                html_escape(render_change(model.token_change_pct)),
                group_digits(model.errors),
                group_digits(model.input_tokens),
                group_digits(model.output_tokens),
                group_digits(model.cache_read_tokens),
                group_digits(model.cache_write_tokens),
                model.cache_read_share_pct,
                rounded_milliseconds(model.avg_latency_ms)
            ));
            if stats.period == crate::public_stats::PublicPeriod::Day {
                html.push_str(&format!(
                    r#"<td>{}</td><td>{}</td>"#,
                    optional_milliseconds(model.p50_ttft_ms),
                    optional_milliseconds(model.p99_ttft_ms)
                ));
            }
            html.push_str("</tr>");
        }
        html.push_str("</tbody></table></div>");
    }
    html.push_str("</section>");
    html
}

fn render_period_benchmarks(
    stats: &crate::public_stats::PublicPeriodStats,
    benchmarks: &[crate::public_stats::PublicModelBenchmarks],
) -> String {
    let mut html = String::from(r#"<section class="site-card">"#);
    html.push_str(&section_head(
        "Benchmark scores",
        "Third-party scores published for the models of this window.",
    ));
    if stats.models.is_empty() {
        html.push_str("<p class=\"site-note\">No model benchmark observations are available for this period.</p>");
    } else {
        for model in &stats.models {
            let entry = benchmarks
                .iter()
                .find(|entry| entry.model_id == model.model_id);
            html.push_str(&format!(
                r#"<section class="site-benchmark"><h3>{}</h3>"#,
                html_escape(&model.model_id)
            ));
            match entry {
                Some(entry) if entry.sources_hidden => {
                    html.push_str(
                        "<p class=\"site-note\">Benchmark sources are hidden by the operator.</p>",
                    );
                }
                Some(entry) if entry.benchmarks.is_empty() => {
                    html.push_str("<p class=\"site-note\">No benchmark scores are available for this model.</p>");
                }
                Some(entry) => {
                    html.push_str(r#"<div class="site-table-wrap"><table><thead><tr><th scope="col">Benchmark</th><th scope="col">Score</th><th scope="col">Source</th><th scope="col">Observed</th></tr></thead><tbody>"#);
                    for benchmark in &entry.benchmarks {
                        let score = benchmark_scalar(benchmark.score);
                        html.push_str(&format!(
                            r#"<tr><th scope="row">{}</th><td>{}</td><td>{}</td><td><time datetime="{}">{}</time></td></tr>"#,
                            html_escape(&benchmark.name),
                            html_escape(&score),
                            html_escape(&benchmark.source),
                            html_escape(&benchmark.observed_at),
                            html_escape(&benchmark.observed_age)
                        ));
                    }
                    html.push_str("</tbody></table></div>");
                }
                None => {
                    html.push_str("<p class=\"site-note\">No benchmark scores are available for this model.</p>");
                }
            }
            html.push_str("</section>");
        }
    }
    html.push_str("</section>");
    html
}

fn render_stats_methodology() -> String {
    let rows = [
        (
            "Selected traffic",
            "Totals, models, the traffic series, and the author shares cover the period the visitor selected and the store that period answers.",
        ),
        (
            "Request totals",
            "Requests, successes, and errors count the traffic in the selected period.",
        ),
        (
            "Token totals",
            "Input, output, cache-read, and cache-write tokens are the selected period's own counters.",
        ),
        (
            "Cache read share",
            "Cache read share is cache-read tokens over canonical prompt tokens (uncached input plus cache-read tokens), and rows written before this convention keep their earlier input count, so a mixed window understates the share for those rows.",
        ),
        (
            "Average latency",
            "Average latency is the selected period's mean upstream latency in milliseconds.",
        ),
        (
            "Tokens per second",
            "Tokens per second is the selected period's output tokens over its summed upstream latency.",
        ),
        (
            "Exact time to first token",
            "The twenty-four-hour period publishes the exact p50 and p99 computed from the request log.",
        ),
        (
            "Estimated time to first token",
            "The thirty-day period publishes an estimated p50 and p99 read from the aggregate histogram, with the histogram's widest finite band as its resolution and a figure read from its open-ended band published as a lower bound.",
        ),
        (
            "Token change",
            "The token change is the model's tokens against the same window one period earlier, and a model with no earlier traffic carries no change.",
        ),
        (
            "Distinct members",
            "Distinct members count the members in the trailing twenty-four-hour request window, and a window with fewer than five carries no number.",
        ),
        (
            "Weekly retention",
            "Weekly retention is the share of the thirty-day cohort that returned inside that same window, and a cohort below five carries no number.",
        ),
        (
            "Provider share",
            "Provider share is each provider's share of the period's requests, and providers below one percent are grouped as other providers.",
        ),
        (
            "Author share",
            "Author share is the mapped models' share of the period's requests, unmapped models stay in one unmapped row, and the mapping is operator-set.",
        ),
        (
            "Geography",
            "Geography is each country's share of the period's requests, and countries below five requests are grouped as other countries.",
        ),
        (
            "Benchmarks",
            "Benchmark observations include their recorded age and are shown in a separate model panel.",
        ),
        (
            "Coverage",
            "Charts and aligned tables cover at most the busiest models of the period, and the table's Total is the sum of the displayed series.",
        ),
    ];
    let mut html = String::from(
        r#"<section class="site-card site-methodology"><div class="site-table-wrap site-facts"><table><thead><tr><th scope="col">Figure</th><th scope="col">Definition</th></tr></thead><tbody>"#,
    );
    html.push_str(&section_head(
        "Methodology",
        "How each figure on this page is measured.",
    ));
    for (figure, definition) in rows {
        html.push_str(&format!(
            r#"<tr><th scope="row">{}</th><td>{}</td></tr>"#,
            html_escape(figure),
            html_escape(definition)
        ));
    }
    html.push_str("</tbody></table></div></section>");
    html
}

fn optional_milliseconds(value: Option<f64>) -> String {
    value
        .map(rounded_milliseconds)
        .unwrap_or_else(|| "—".to_owned())
}

/// The metric control. It is a native radio group and carries no parameter.
fn render_metric_control() -> String {
    let mut html = String::from(
        r#"<div class="site-metric-control"><span class="site-metric-control-title" id="site-metric-control-title">Metric</span><div class="site-metric-control-options" role="group" aria-labelledby="site-metric-control-title">"#,
    );
    for metric in TrafficMetric::ALL {
        let checked = if metric == TrafficMetric::Requests {
            " checked"
        } else {
            ""
        };
        html.push_str(&format!(
            r#"<input type="radio" name="site-stats-metric" id="site-stats-metric-{}" class="site-metric-choice"{}><label class="site-metric-label" for="site-stats-metric-{}">{}</label>"#,
            metric.id(),
            checked,
            metric.id(),
            html_escape(metric.label())
        ));
    }
    html.push_str("</div></div>");
    html
}

/// The table that mirrors the chart.
///
/// Its rows are the chart's buckets and its columns are the chart's series,
/// so every figure the chart draws is also readable as text.
fn render_aligned_table(
    series: &[crate::public_stats::PublicSeriesPoint],
    metric: TrafficMetric,
    bucket_noun: &str,
    bucket_noun_lower: &str,
    label: fn(&str) -> String,
    published: Option<&PublishedModels>,
) -> String {
    let mut buckets: Vec<&str> = Vec::new();
    for point in series {
        if !buckets.contains(&point.hour.as_str()) {
            buckets.push(point.hour.as_str());
        }
    }
    buckets.sort_unstable();
    let named = chart_series(series);
    let has_other = series
        .iter()
        .any(|point| !named.contains(&point.model_id.as_str()));

    let mut html = format!(
        r#"<div class="site-table-wrap site-aligned"><table><caption class="site-caption">{} by {} and model. Figures cover the {} busiest models of the window; Total is their sum, not the window total.</caption><thead><tr><th scope="col">{}</th>"#,
        html_escape(metric.label()),
        html_escape(bucket_noun_lower),
        PUBLIC_WEEK_SERIES_MODEL_LIMIT,
        html_escape(bucket_noun)
    );
    for (index, model) in named.iter().enumerate() {
        html.push_str(&format!(
            r#"<th scope="col" class="site-aligned-col-{}">{}</th>"#,
            index,
            html_escape(published_model_label(published, model))
        ));
    }
    if has_other {
        html.push_str(r#"<th scope="col">Other</th>"#);
    }
    html.push_str(r#"<th scope="col">Total</th></tr></thead><tbody>"#);
    for (index, bucket) in buckets.iter().enumerate() {
        html.push_str(&format!(
            r#"<tr class="site-aligned-row-{}"><th scope="row">{}</th>"#,
            index,
            html_escape(label(bucket))
        ));
        for model in &named {
            html.push_str(&format!(
                r#"<td>{}</td>"#,
                group_digits(bucket_model_value(series, metric, bucket, model))
            ));
        }
        if has_other {
            let named_total: i64 = named
                .iter()
                .map(|model| bucket_model_value(series, metric, bucket, model))
                .sum();
            let other = bucket_total(series, metric, bucket) - named_total;
            html.push_str(&format!(r#"<td>{}</td>"#, group_digits(other)));
        }
        html.push_str(&format!(
            r#"<td class="site-aligned-total">{}</td></tr>"#,
            group_digits(bucket_total(series, metric, bucket))
        ));
    }
    html.push_str("</tbody></table></div>");
    html
}

/// The published share, beside a bar that shows it.
///
/// The bar is decoration: the percentage beside it is the published figure,
/// and the table cell carries both.
fn render_share_bar(share_pct: f64) -> String {
    let width = share_pct.clamp(0.0, 100.0);
    format!(
        r#"<span class="site-share" aria-hidden="true"><span class="site-share-fill" style="width:{width:.1}%"></span></span><span class="site-share-value">{share:.1}%</span>"#,
        width = width,
        share = share_pct
    )
}

/// Draw the stacked column chart, or nothing when the window carries no
/// traffic for the metric.
///
/// Each bucket is its own group with a hit area and a tooltip, so a pointer
/// can interrogate one bucket without a program. The aligned table beside
/// the chart carries the same figures as text.
fn build_stats_chart(
    series: &[crate::public_stats::PublicSeriesPoint],
    metric: TrafficMetric,
    aria_label: &str,
    label: fn(&str) -> String,
    interactive: bool,
    published: Option<&PublishedModels>,
) -> Option<String> {
    let mut buckets: Vec<&str> = Vec::new();
    for point in series {
        if !buckets.contains(&point.hour.as_str()) {
            buckets.push(point.hour.as_str());
        }
    }
    if buckets.is_empty() {
        return None;
    }
    buckets.sort_unstable();

    // The busiest models are a presentational selection: every published row
    // still comes from the same disclosure-safe projection. The selection is
    // the same for every metric, so the views of a window agree about which
    // model is which.
    let named = chart_series(series);

    let mut busiest = 0i64;
    for bucket in &buckets {
        busiest = busiest.max(bucket_total(series, metric, bucket));
    }
    if busiest <= 0 {
        return None;
    }
    let (top, divisions) = chart_scale(busiest);
    let axis_labels: Vec<String> = (0..=divisions)
        .map(|division| group_digits(top * division / divisions))
        .collect();
    let longest_label = axis_labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(0) as f64;
    let left = (longest_label * 7.5 + 16.0).max(CHART_LEFT);

    let plot_width = CHART_WIDTH - left - CHART_RIGHT;
    let plot_height = CHART_HEIGHT - CHART_TOP - CHART_BOTTOM;
    let baseline = CHART_TOP + plot_height;
    let band = plot_width / buckets.len() as f64;
    let bar = (band * 0.86).max(1.5);

    let mut svg = String::new();
    svg.push_str(&format!(
        r#"<div class="site-chart-wrap"><svg class="site-chart" viewBox="0 0 {} {}" role="{}" aria-label="{}"><g class="site-chart-grid" aria-hidden="true">"#,
        CHART_WIDTH as i64,
        CHART_HEIGHT as i64,
        if interactive { "group" } else { "img" },
        html_escape(aria_label)
    ));
    for division in 0..=divisions {
        let value = top * division / divisions;
        let y = baseline - (value as f64 / top as f64) * plot_height;
        svg.push_str(&format!(
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"></line><text x="{:.1}" y="{:.1}" text-anchor="end">{}</text>"#,
            left,
            y,
            CHART_WIDTH - CHART_RIGHT,
            y,
            left - 8.0,
            y + 4.0,
            axis_labels[division as usize]
        ));
    }
    svg.push_str(r#"</g><g class="site-chart-axis" aria-hidden="true">"#);
    svg.push_str(&format!(
        r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}"></line>"#,
        left,
        baseline,
        CHART_WIDTH - CHART_RIGHT,
        baseline
    ));
    // The reference carries the period's labels across the top of the
    // plot, so the reader reads the columns against the labels above them.
    // They are laid out from the newest bucket backwards, so no two labels
    // ever crowd one another.
    for index in labelled_indices(buckets.len(), 8) {
        svg.push_str(&format!(
            r#"<text x="{:.1}" y="{:.1}">{}</text>"#,
            left + band * index as f64 + band / 2.0,
            26.0,
            html_escape(label(buckets[index]))
        ));
    }
    svg.push_str("</g>");
    for (index, bucket) in buckets.iter().enumerate() {
        let x = left + band * index as f64 + (band - bar) / 2.0;
        let mut drawn_value = 0i64;
        let mut breakdown: Vec<(String, String)> = Vec::new();
        for (segment, model) in named.iter().enumerate() {
            let value = bucket_model_value(series, metric, bucket, model);
            if value <= 0 {
                continue;
            }
            // Position the segment from the exact cumulative value, not
            // from the sum of rounded heights: a one-unit segment floors
            // to a visible pixel without pushing every segment above it
            // out of place.
            let bottom = baseline - (drawn_value as f64 / top as f64) * plot_height;
            let next_value = drawn_value.saturating_add(value);
            let top_y = baseline - (next_value as f64 / top as f64) * plot_height;
            let height = (bottom - top_y).max(1.0);
            svg.push_str(&format!(
                r#"<rect class="site-chart-seg-{} site-chart-seg" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"></rect>"#,
                segment,
                x,
                bottom - height,
                bar,
                height
            ));
            drawn_value = next_value;
            breakdown.push((published_model_label(published, model), group_digits(value)));
        }
        let named_total: i64 = named
            .iter()
            .map(|model| bucket_model_value(series, metric, bucket, model))
            .sum();
        let other = bucket_total(series, metric, bucket) - named_total;
        if other > 0 {
            let bottom = baseline - (drawn_value as f64 / top as f64) * plot_height;
            let next_value = drawn_value.saturating_add(other);
            let top_y = baseline - (next_value as f64 / top as f64) * plot_height;
            let height = (bottom - top_y).max(1.0);
            svg.push_str(&format!(
                r#"<rect class="site-chart-other site-chart-seg" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"></rect>"#,
                x,
                bottom - height,
                bar,
                height
            ));
            drawn_value = next_value;
            breakdown.push(("Other models".to_owned(), group_digits(other)));
        }
        if drawn_value <= 0 {
            continue;
        }
        let stack_top = baseline - (drawn_value as f64 / top as f64) * plot_height;
        let total = bucket_total(series, metric, bucket);
        let description = bucket_description(&label(bucket), metric, total, &breakdown);
        let attributes = if interactive {
            format!(
                r#" tabindex="0" role="img" aria-label="{}""#,
                html_escape(&description)
            )
        } else {
            String::new()
        };
        svg.push_str(&format!(
            r#"<g class="site-chart-col site-chart-col-{}"{}>"#,
            index, attributes
        ));
        svg.push_str(&format!(
            r#"<rect class="site-chart-hit" x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}"></rect>"#,
            left + band * index as f64,
            CHART_TOP,
            band,
            plot_height
        ));
        svg.push_str(&render_bucket_tooltip(
            &label(bucket),
            metric,
            total,
            &breakdown,
            x + bar / 2.0,
            stack_top,
            left,
        ));
        svg.push_str("</g>");
    }
    svg.push_str("</svg></div>");
    svg.push_str(&render_chart_legend(&named, metric, series, published));
    Some(svg)
}

/// The tooltip for one bucket of the chart.
///
/// The tooltip repeats the bucket's own figures. It is a pointer convenience,
/// not the only copy of the numbers: the aligned table carries every value it
/// can show, as text.
fn render_bucket_tooltip(
    bucket_label: &str,
    metric: TrafficMetric,
    total: i64,
    breakdown: &[(String, String)],
    center: f64,
    top: f64,
    plot_left: f64,
) -> String {
    let mut rows: Vec<String> = Vec::new();
    rows.push(html_escape(bucket_label));
    rows.push(format!(
        "{} {}",
        group_digits(total),
        html_escape(metric.label().to_lowercase())
    ));
    for (name, value) in breakdown {
        rows.push(format!(
            "{} {}",
            html_escape(truncate_label(name, TOOLTIP_NAME_MAX)),
            value
        ));
    }
    let longest_row = rows
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0) as f64;
    let width = (longest_row * 8.2 + 24.0).clamp(TOOLTIP_MIN_WIDTH, TOOLTIP_MAX_WIDTH);
    let height = 12.0 + TOOLTIP_LINE * rows.len() as f64;
    let max_x = (CHART_WIDTH - CHART_RIGHT - width).max(plot_left);
    let x = (center - width / 2.0).clamp(plot_left, max_x);
    let mut y = top - height - 8.0;
    if y < CHART_TOP {
        y = CHART_TOP + 2.0;
    }
    let mut tooltip = format!(
        r#"<g class="site-chart-tip" transform="translate({:.1},{:.1})"><rect class="site-chart-tip-bg" x="0" y="0" width="{:.1}" height="{:.1}" rx="4"></rect>"#,
        x, y, width, height
    );
    for (index, row) in rows.iter().enumerate() {
        let class = match index {
            0 => "site-chart-tip-title",
            1 => "site-chart-tip-total",
            _ => "site-chart-tip-line",
        };
        tooltip.push_str(&format!(
            r#"<text class="{}" x="10" y="{:.1}">{}</text>"#,
            class,
            16.0 + TOOLTIP_LINE * index as f64,
            row
        ));
    }
    tooltip.push_str("</g>");
    tooltip
}

/// The spoken description of one bucket.
///
/// It carries the same figures as the tooltip, so a reader who cannot use
/// the chart still hears what the bucket holds.
fn bucket_description(
    bucket_label: &str,
    metric: TrafficMetric,
    total: i64,
    breakdown: &[(String, String)],
) -> String {
    let mut description = format!(
        "{}: {} {}",
        bucket_label,
        group_digits(total),
        metric.label().to_lowercase()
    );
    for (name, value) in breakdown {
        description.push_str(&format!("; {name} {value}"));
    }
    description
}

/// A label short enough for the tooltip's fixed width.
fn truncate_label(text: &str, maximum: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= maximum {
        return trimmed.to_owned();
    }
    let kept: String = trimmed.chars().take(maximum.saturating_sub(1)).collect();
    format!("{kept}\u{2026}")
}

/// The chart legend, one swatch per named model plus the other bucket.
///
/// Each entry states the series' own total, so the legend is a summary as
/// well as a key.
fn render_chart_legend(
    named: &[&str],
    metric: TrafficMetric,
    series: &[crate::public_stats::PublicSeriesPoint],
    published: Option<&PublishedModels>,
) -> String {
    let mut legend = String::from(r#"<ul class="site-legend">"#);
    for (segment, model) in named.iter().enumerate() {
        let total: i64 = series
            .iter()
            .filter(|point| point.model_id == **model)
            .map(|point| metric.value(point))
            .sum();
        legend.push_str(&format!(
            r#"<li class="site-legend-item-{}"><span class="site-swatch site-swatch-{}"></span><span class="site-legend-name">{}</span><span class="site-legend-value">{}</span></li>"#,
            segment,
            segment,
            html_escape(published_model_label(published, model)),
            group_digits(total)
        ));
    }
    let has_other = series
        .iter()
        .any(|point| !named.contains(&point.model_id.as_str()));
    if has_other {
        let other: i64 = series
            .iter()
            .filter(|point| !named.contains(&point.model_id.as_str()))
            .map(|point| metric.value(point))
            .sum();
        legend.push_str(&format!(
            r#"<li class="site-legend-item-other"><span class="site-swatch site-swatch-other"></span><span class="site-legend-name">Other models</span><span class="site-legend-value">{}</span></li>"#,
            group_digits(other)
        ));
    }
    legend.push_str("</ul>");
    legend
}

/// The models the chart and its table name.
///
/// The selection is a presentational choice made from the published series:
/// the busiest models by request count. It is the same for every metric, so
/// the views of a window agree about which model is which.
fn chart_series(series: &[crate::public_stats::PublicSeriesPoint]) -> Vec<&str> {
    let mut totals: Vec<(&str, i64)> = Vec::new();
    for point in series {
        match totals
            .iter_mut()
            .find(|(model, _)| *model == point.model_id.as_str())
        {
            Some((_, total)) => *total += point.requests,
            None => totals.push((point.model_id.as_str(), point.requests)),
        }
    }
    totals.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    totals
        .iter()
        .take(CHART_SEGMENTS)
        .map(|(model, _)| *model)
        .collect()
}

/// The requests of one bucket of the series, under one metric.
fn bucket_total(
    series: &[crate::public_stats::PublicSeriesPoint],
    metric: TrafficMetric,
    bucket: &str,
) -> i64 {
    series
        .iter()
        .filter(|point| point.hour == bucket)
        .map(|point| metric.value(point))
        .sum()
}

/// The requests of one model in one bucket of the series, under one metric.
fn bucket_model_value(
    series: &[crate::public_stats::PublicSeriesPoint],
    metric: TrafficMetric,
    bucket: &str,
    model: &str,
) -> i64 {
    series
        .iter()
        .filter(|point| point.hour == bucket && point.model_id == model)
        .map(|point| metric.value(point))
        .sum()
}

/// The chart's vertical scale: the round ceiling and the interval count.
///
/// The scale is the tightest round one that holds the busiest bucket, so
/// the columns fill their plot the way the reference's do instead of
/// standing in the lower half of an empty one. The interval count is the
/// one whose steps stay whole numbers.
fn chart_scale(busiest: i64) -> (i64, i64) {
    if busiest <= 0 {
        return (1, CHART_DIVISIONS);
    }
    let mut scale = (i64::MAX, CHART_DIVISIONS);
    for divisions in [5i64, 4, 3] {
        let ceiling = nice_step((busiest + divisions - 1) / divisions) * divisions;
        if ceiling >= busiest && ceiling < scale.0 {
            scale = (ceiling, divisions);
        }
    }
    scale
}

/// The smallest round step that is not below a value.
///
/// The round steps are one, two, and five of each power of ten, so a scale
/// reads as a scale and not as an arbitrary number.
fn nice_step(value: i64) -> i64 {
    if value <= 1 {
        return 1;
    }
    let mut magnitude = 1i64;
    while magnitude * 10 <= value {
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

/// The day label of a week series point, as MM-DD.
fn day_label(day: &str) -> String {
    let trimmed = day.trim();
    trimmed
        .get(5..10)
        .map(str::to_owned)
        .unwrap_or_else(|| trimmed.to_owned())
}

/// The hour label of a series point, as a UTC clock time.
fn hour_label(hour: &str) -> String {
    let trimmed = hour.trim();
    trimmed
        .get(11..16)
        .map(str::to_owned)
        .unwrap_or_else(|| trimmed.to_owned())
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

/// The revalidation policy for visitor-independent public HTML.
///
/// `no-cache` lets a client keep a copy but requires it to revalidate before
/// reusing one, so an operator edit is never hidden behind a stored copy and
/// there is no TTL or stale window in which a changed input goes unseen.
const PUBLIC_REVALIDATION_CACHE_CONTROL: &str = "no-cache";

/// A public page response with a fresh validator and conditional handling.
///
/// The validator is a digest of the exact inputs the document renders, so it
/// is computed fresh on every request. A request whose `If-None-Match` already
/// holds that validator answers `304` with no body before the body is
/// rendered, and the security headers and the public content security policy
/// are the same on both answers.
fn conditional_public_html_response(
    render_body: impl FnOnce() -> String,
    validator: &str,
    request: &HeaderMap,
) -> Response {
    let Ok(etag) = HeaderValue::from_str(&format!("\"{validator}\"")) else {
        // A validator is lower-case hex between two quotes, so this is
        // unreachable. A page without one is still correct, just not
        // conditional, so the response is served whole rather than failing.
        return public_html_response(render_body());
    };
    if if_none_match_matches(request, &etag) {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        apply_public_html_security_headers(&mut response);
        insert_validator(response.headers_mut(), etag);
        return response;
    }
    let mut response = public_html_response(render_body());
    insert_validator(response.headers_mut(), etag);
    response
}

fn insert_validator(headers: &mut HeaderMap, etag: HeaderValue) {
    headers.insert(header::ETAG, etag);
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(PUBLIC_REVALIDATION_CACHE_CONTROL),
    );
}

/// Whether a conditional request already holds the current validator.
///
/// `If-None-Match` compares weakly, so a client's weak tag matches this
/// strong one, and `*` matches whichever representation is current. Anything
/// that is not one quoted tag is ignored rather than accepted, so a malformed
/// header cannot force a stale `304`.
pub(in crate::server) fn if_none_match_matches(request: &HeaderMap, etag: &HeaderValue) -> bool {
    request
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .any(|value| match value.to_str() {
            Ok(list) => list
                .split(',')
                .any(|candidate| entity_tag_matches(candidate.trim(), etag)),
            Err(_) => false,
        })
}

fn entity_tag_matches(candidate: &str, etag: &HeaderValue) -> bool {
    if candidate == "*" {
        return true;
    }
    let candidate = candidate.strip_prefix("W/").unwrap_or(candidate);
    candidate.len() >= 2
        && candidate.starts_with('"')
        && candidate.ends_with('"')
        && candidate.as_bytes() == etag.as_bytes()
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
    Some(render_shell(
        &PageIdentity::without_canonical(title, &site.branding.tagline),
        body,
        &site,
        "",
        false,
        true,
    ))
}

/// The longest meta description, in characters.
///
/// A description is read in a search result rather than in a paragraph, and a
/// search result truncates a longer one anyway.
const MAX_DESCRIPTION_CHARS: usize = 160;

/// What one public page is, for the head that describes it.
///
/// Three facts travel from a handler to the shell: what the page is called,
/// one sentence about it, and the route it lives at. The route only becomes a
/// canonical when the operator declared an origin, and a page with no route
/// of its own publishes no canonical at all.
struct PageIdentity<'a> {
    title: &'a str,
    description: String,
    path: Option<&'a str>,
}

impl<'a> PageIdentity<'a> {
    /// The identity of a page on this instance's own route.
    fn page(title: &'a str, description: &str, path: &'a str) -> Self {
        Self {
            title,
            description: summarize(description, title),
            path: Some(path),
        }
    }

    /// The identity of a stored page, at its own route.
    ///
    /// Every stored page is served by this instance, so its canonical is its
    /// own path even when the operator's legal link points off-site: what a
    /// canonical names is this page, not the document it recommends.
    fn stored(page: &'a EffectivePage, branding: &'a EffectiveBranding) -> Self {
        Self::page(
            &page.title,
            page_description(page, branding),
            local_page_path(&page.slug),
        )
    }

    /// The identity of a page whose URL must not be published.
    ///
    /// A registration page carries a one-time token in its query. A canonical
    /// that dropped the token would name a different page, and one that kept it
    /// would publish a credential, so the surface publishes neither and a form
    /// page states its description alone.
    fn without_canonical(title: &'a str, description: &str) -> Self {
        Self {
            title,
            description: summarize(description, title),
            path: None,
        }
    }
}

/// One bounded, single-line description, falling back to the title.
///
/// A stored body may span lines and a description is one attribute, so
/// whitespace collapses. The cut lands on a character boundary rather than a
/// byte, and the tail is marked, so a long page reads as summarized rather
/// than as cut off mid-word.
fn summarize(raw: &str, fallback: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let bounded = if collapsed.is_empty() {
        fallback.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        collapsed
    };
    let mut description: String = bounded.chars().take(MAX_DESCRIPTION_CHARS).collect();
    if bounded.chars().count() > MAX_DESCRIPTION_CHARS {
        description.push('…');
    }
    description
}

/// The description a page states about itself.
///
/// The operator's stored subtitle is their own sentence about the page, so it
/// wins; the branding intro is the next best statement of what the instance
/// is; an empty answer lets the shell fall back to the title.
fn page_description<'a>(page: &'a EffectivePage, branding: &'a EffectiveBranding) -> &'a str {
    if !page.subtitle.trim().is_empty() {
        return &page.subtitle;
    }
    if !branding.intro.trim().is_empty() {
        return &branding.intro;
    }
    ""
}

/// Render the page shell, never the admin dashboard shell.
fn render_shell(
    page: &PageIdentity<'_>,
    body: &str,
    site: &SiteContent,
    navigation: &str,
    registration_available: bool,
    registration_page: bool,
) -> String {
    let brand = html_escape(&site.branding.brand_name);
    let title = html_escape(page.title);
    let description = html_escape(&page.description);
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
        // An operator who supplies no logo still gets the brand mark, drawn
        // in pixels by the server rather than fetched as an image.
        .unwrap_or_else(brand_sprite);
    // A page is never icon-less. The operator's own icon wins, and the
    // code-owned fallback is same-origin because the content security policy
    // admits no other source than this instance.
    let favicon_digest = site
        .snapshot
        .favicon
        .as_ref()
        .map(|asset| asset.digest.clone())
        .unwrap_or_else(|| FALLBACK_FAVICON_DIGEST.to_owned());
    let favicon = format!(
        r#"<link rel="icon" href="/site/static/favicon/{}">"#,
        html_escape(favicon_digest)
    );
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
    let footer = render_footer(site, &brand, &tagline_text, registration_page);
    let css = SITE_CSS;
    // The theme's palette is declared after the stylesheet, so it wins over
    // the embedded defaults instead of being overridden by them. The
    // operator's own colours are already folded into it.
    let palette = public_palette_css(&site.palette);
    let description_tag = if page.description.is_empty() {
        String::new()
    } else {
        format!(r#"<meta name="description" content="{description}">"#)
    };
    // Every absolute URL in the head comes from the one origin the operator
    // declared. A request's `Host` header never reaches a page, so the
    // canonical cannot be poisoned through a proxy in front of the instance.
    // Without that origin the page states its description alone: a preview
    // without a URL describes a page nobody can open, and a guess would name
    // an instance that is not this one.
    let (canonical_tag, social) = match page.path.zip(site.origin.as_deref()) {
        Some((path, origin)) => {
            let url = html_escape(format!("{origin}{path}"));
            (
                format!(r#"<link rel="canonical" href="{url}">"#),
                format!(
                    r#"<meta property="og:type" content="website"><meta property="og:site_name" content="{brand}"><meta property="og:title" content="{title}"><meta property="og:description" content="{description}"><meta property="og:url" content="{url}"><meta name="twitter:card" content="summary"><meta name="twitter:title" content="{title}"><meta name="twitter:description" content="{description}">"#
                ),
            )
        }
        None => (String::new(), String::new()),
    };
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
{description_tag}
{canonical_tag}
{social}
{favicon}
<style>
{css}
{palette}
</style>
</head>
<body>
<a class="site-skip" href="#main">Skip to content</a>
<div class="site-shell">
<header class="site-header">
<div class="site-identity">{logo}<div class="site-brand-text"><a class="site-brand" href="/site">{brand}</a>{tagline}</div></div>
{actions}
</header>
{navigation}
<main class="site-main" id="main">{body}</main>
{footer}
</div>
</body>
</html>
"##,
    )
}

/// The page footer.
///
/// Three columns of small print: the documentation and the quickstart, the
/// pages the operator has left enabled, and the legal pages. A column never
/// links to a page the operator has withdrawn, and the legal links moved here
/// from the navigation because that is where a reader looks for them.
pub(super) fn render_footer(
    site: &SiteContent,
    brand: &str,
    tagline: &str,
    registration_page: bool,
) -> String {
    let tagline = if tagline.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<span class="site-footer-tagline">{}</span>"#,
            html_escape(tagline)
        )
    };
    if registration_page {
        return format!(
            r#"<footer class="site-footer"><div><span class="site-footer-brand">{brand}</span>{tagline}</div><div class="site-footer-col"><span class="site-footer-heading">Site</span><div class="site-footer-links"><a href="/site">Back to site</a></div></div></footer>"#
        );
    }
    let pages = site.pages.as_deref();
    let mut product = String::new();
    product.push_str(r#"<a href="/site/docs">Documentation</a><a href="/site/docs/troubleshooting">Troubleshooting</a>"#);
    if page_enabled(pages, "quickstart") {
        product.push_str(&format!(
            r#"<a href="{}">Quickstart</a>"#,
            html_escape(page_route("quickstart", &site.branding))
        ));
    }
    product.push_str(r#"<a href="/site/docs/models">Models and routing</a>"#);
    let mut service = String::new();
    for (slug, label) in [
        ("about", "About"),
        ("pricing", "Pricing"),
        ("stats", "Statistics"),
        ("faq", "FAQ"),
    ] {
        if page_enabled(pages, slug) {
            service.push_str(&format!(
                r#"<a href="{}">{}</a>"#,
                html_escape(page_route(slug, &site.branding)),
                label
            ));
        }
    }
    // The operator's own pages, when they are enabled. The column is the one
    // that lists the pages this instance publishes, so a page the operator
    // wrote belongs beside the pages the operator edited.
    for page in site.operator_pages.as_deref().unwrap_or_default() {
        if !page.enabled {
            continue;
        }
        service.push_str(&format!(
            r#"<a href="{}">{}</a>"#,
            html_escape(operator_page_path(&page.slug)),
            html_escape(&page.title)
        ));
    }
    let legal = format!(
        r#"<a href="{}">Terms of use</a><a href="{}">Privacy</a>"#,
        html_escape(page_route("terms", &site.branding)),
        html_escape(page_route("privacy", &site.branding))
    );
    format!(
        r#"<footer class="site-footer"><div><span class="site-footer-brand">{brand}</span>{tagline}</div><div class="site-footer-col"><span class="site-footer-heading">Product</span><div class="site-footer-links">{product}</div></div><div class="site-footer-col"><span class="site-footer-heading">Service</span><div class="site-footer-links">{service}</div></div><div class="site-footer-col"><span class="site-footer-heading">Legal</span><div class="site-footer-links">{legal}</div></div></footer>"#
    )
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        PageValidator, PublishedRead, TrafficMetric, benchmark_scalar, build_stats_chart,
        catalog_rows_to_parse, group_digits, parse_published_facts, percent_decode,
        plan_limit_phrase, render_empty_metric_note, render_model_methodology, render_plan_cards,
        render_stats_methodology, smooth_line,
    };

    #[test]
    fn percent_decoding_handles_arbitrary_query_values_without_panicking() {
        assert_eq!(percent_decode("model-a"), "model-a");
        assert_eq!(percent_decode("model-a%2Fprovider-a"), "model-a/provider-a");
        assert_eq!(percent_decode("%2f%2F"), "//");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("%aé"), "%aé");
        assert_eq!(percent_decode("%éa"), "%éa");
        assert_eq!(percent_decode("%41%"), "A%");
        assert_eq!(percent_decode("%"), "%");
        assert_eq!(percent_decode("%4"), "%4");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%C3%A9"), "é");
        assert_eq!(percent_decode("%FF"), "\u{fffd}");
        assert_eq!(percent_decode("a%2"), "a%2");
    }

    fn catalog_row(
        model_id: &str,
        capabilities: &str,
        source_metadata: &str,
    ) -> crate::db::CatalogModel {
        crate::db::CatalogModel {
            model_id: model_id.to_owned(),
            display_name: None,
            protocol: "openai".to_owned(),
            capabilities: capabilities.to_owned(),
            source_metadata: source_metadata.to_owned(),
            protocol_source: None,
            first_seen_at: "2026-01-01T00:00:00Z".to_owned(),
            last_seen_at: "2026-01-01T00:00:00Z".to_owned(),
            resolution_status: "resolved".to_owned(),
            provider_id: "provider".to_owned(),
        }
    }

    #[test]
    fn catalog_parsing_is_bounded_to_the_rows_the_page_reads() {
        let published = (0..100)
            .map(|index| format!("model-{index}"))
            .collect::<Vec<_>>();
        assert_eq!(
            catalog_rows_to_parse(&PublishedRead::Directory, &published, None).len(),
            100,
            "the directory renders every published fact line"
        );
        assert!(
            catalog_rows_to_parse(&PublishedRead::Sitemap, &published, None).is_empty(),
            "the sitemap reads published identifiers, not catalog facts"
        );
        assert_eq!(
            catalog_rows_to_parse(
                &PublishedRead::Model("model-42".to_owned()),
                &published,
                None
            ),
            vec!["model-42".to_owned()],
            "a model page parses only its own row out of a large catalog"
        );
        assert!(
            catalog_rows_to_parse(
                &PublishedRead::Model("not-published".to_owned()),
                &published,
                None
            )
            .is_empty(),
            "an unpublished model page parses no row"
        );
        let pair = ("model-7".to_owned(), "model-9".to_owned());
        assert_eq!(
            catalog_rows_to_parse(
                &PublishedRead::Comparison([None, None]),
                &published,
                Some(&pair)
            ),
            vec!["model-7".to_owned(), "model-9".to_owned()],
            "a comparison page parses only the resolved pair"
        );
        assert!(
            catalog_rows_to_parse(&PublishedRead::Comparison([None, None]), &published, None)
                .is_empty()
        );
    }

    #[test]
    fn published_facts_parse_only_the_rows_passed() {
        let capabilities = serde_json::to_string(&crate::catalog::ModelCapabilities::default())
            .expect("default capabilities serialize");
        let mut rows = BTreeMap::new();
        rows.insert(
            "read".to_owned(),
            catalog_row("read", &capabilities, "{\"source\":\"one\"}"),
        );
        rows.insert(
            "unread".to_owned(),
            catalog_row("unread", &capabilities, "{\"source\":\"two\"}"),
        );
        rows.insert("malformed".to_owned(), catalog_row("malformed", "{", "{"));

        let (parsed_capabilities, parsed_metadata) =
            parse_published_facts(&rows, &["read".to_owned(), "malformed".to_owned()]);
        assert!(parsed_capabilities.contains_key("read"));
        assert!(parsed_metadata.contains_key("read"));
        assert!(
            !parsed_capabilities.contains_key("unread"),
            "a row the page does not read is never parsed"
        );
        assert!(!parsed_metadata.contains_key("unread"));
        assert!(
            !parsed_capabilities.contains_key("malformed"),
            "a malformed requested row stays absent"
        );
        assert!(!parsed_metadata.contains_key("malformed"));
    }

    #[test]
    fn public_presentation_scalars_keep_their_readable_format() {
        assert_eq!(group_digits(1_234_567), "1,234,567");
        assert_eq!(group_digits(-1_234_567), "-1,234,567");
        assert_eq!(benchmark_scalar(79.2), "79.2");
    }

    #[test]
    fn the_smoothed_line_never_overshoots_a_published_day() {
        let points = [
            (0.0, 100.0),
            (10.0, 20.0),
            (20.0, 90.0),
            (30.0, 90.0),
            (40.0, 0.0),
        ];
        let path = smooth_line(&points);
        assert_eq!(path.matches('C').count(), points.len() - 1);
        let cleaned = path.replace(['M', 'C'], " ").replace(',', " ");
        let values: Vec<f64> = cleaned
            .split_whitespace()
            .map(|part| part.parse::<f64>().expect("path coordinate"))
            .collect();
        assert_eq!(values.len(), 2 + 6 * (points.len() - 1));
        assert_eq!((values[0], values[1]), (0.0, 100.0));
        for (segment, pair) in points.windows(2).enumerate() {
            let base = 2 + segment * 6;
            let low = pair[0].1.min(pair[1].1);
            let high = pair[0].1.max(pair[1].1);
            for y in [values[base + 1], values[base + 3], values[base + 5]] {
                assert!(
                    (low..=high).contains(&y),
                    "segment {segment} y={y} left [{low}, {high}]"
                );
            }
            assert_eq!(values[base + 5], pair[1].1);
        }
    }

    #[test]
    fn a_large_stats_chart_groups_labels_and_widens_the_axis_and_tooltip() {
        let series = [crate::public_stats::PublicSeriesPoint {
            hour: "2026-01-01 00:00:00".to_owned(),
            model_id: "model-with-a-name-long-enough-to-overflow-the-old-tooltip".to_owned(),
            requests: 1_234_567,
            errors: 0,
            input_tokens: 0,
            output_tokens: 0,
        }];
        let chart = build_stats_chart(
            &series,
            TrafficMetric::Requests,
            "Requests per hour",
            super::hour_label,
            true,
            None,
        )
        .expect("the busy series draws a chart");
        assert!(chart.contains(">1,500,000<"), "{chart}");
        assert!(
            !chart.contains(r#"x1="58.0""#),
            "the left margin grows for the wider label: {chart}"
        );
        assert!(
            chart.contains(r#"class="site-chart-tip-bg" x="0" y="0" width="320.0""#),
            "the tooltip widens for the long model name: {chart}"
        );
    }

    #[test]
    fn a_plan_window_scopes_every_published_cap() {
        let phrase = plan_limit_phrase(
            &crate::public_site_content::PublicPlanLimit {
                model_id: None,
                window: "day".to_owned(),
                max_requests: Some(500),
                max_tokens: Some(2_000_000),
                max_microdollars: None,
                max_concurrent: Some(4),
            },
            None,
        );
        assert_eq!(
            phrase,
            "per day: 500 requests · 2,000,000 tokens · 4 concurrent requests"
        );
    }

    #[test]
    fn a_plan_spend_cap_names_the_configured_currency_without_inventing_one() {
        let limit = crate::public_site_content::PublicPlanLimit {
            model_id: None,
            window: "month".to_owned(),
            max_requests: None,
            max_tokens: None,
            max_microdollars: Some(60_000_000),
            max_concurrent: None,
        };
        assert_eq!(
            plan_limit_phrase(&limit, Some("USD")),
            "per month: a usage cap of 60 USD"
        );
        assert_eq!(
            plan_limit_phrase(&limit, None),
            "per month: a usage cap of 60"
        );
        let plan = crate::public_site_content::PublicPlan {
            id: "starter".to_owned(),
            name: "Starter".to_owned(),
            description: "A plan".to_owned(),
            price_microdollars: 15_000_000,
            interval: "month".to_owned(),
            limits: vec![limit],
        };
        let html = render_plan_cards(&[plan], Some("USD"), false);
        assert!(html.contains("a usage cap of 60 USD"), "{html}");
    }

    #[test]
    fn an_empty_metric_panel_states_one_complete_sentence() {
        let note = render_empty_metric_note(TrafficMetric::Requests);
        assert_eq!(
            note,
            r#"<p class="site-note">No requests were recorded in this window.</p>"#
        );
        assert!(!note.contains("No no"), "{note}");
        assert!(!note.contains("for this period"), "{note}");
    }

    #[test]
    fn methodology_markup_contains_no_literal_format_placeholder() {
        let model = render_model_methodology();
        let statistics = render_stats_methodology();
        assert!(model.contains("Windows"));
        assert!(statistics.contains("Selected traffic"));
        assert!(!model.contains("{}"), "{model}");
        assert!(!statistics.contains("{}"), "{statistics}");
    }

    #[test]
    fn changing_the_public_presentation_revision_changes_the_validator() {
        let current = PageValidator::new().tag();
        let pinned = PageValidator::with_presentation_revision(
            crate::public_site::PUBLIC_PRESENTATION_REVISION,
        )
        .tag();
        let changed = PageValidator::with_presentation_revision("changed-revision").tag();
        assert_eq!(current, pinned);
        assert_ne!(current, changed);
    }
}
