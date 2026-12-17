//! Public-deployment M029: the interactive public statistics page.
//!
//! The interaction is script-free. A native radio group chooses the metric,
//! the stylesheet switches the panels, a per-bucket group carries a spoken
//! description, and every published figure is also readable as text in a
//! table aligned with the chart. These tests cover the control, the panels,
//! the aligned table, the bucket description, the share bar, and the
//! boundary the interaction must not cross: no program, no parameter, and
//! no figure outside the published projection.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::body::Body;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::ModelCatalogCache,
    coordinator::{
        AttemptBuilder, DurableFinalizer, FinalizationSupervisor, FiniteCoordinator,
        InferenceState, PublicationService, RetryPolicy, StreamingCoordinator, WireResolver,
        WireResolverConfig,
    },
    db::{Database, DatabaseConfig, MigrationRunner},
    providers::ProviderClientPool,
    public_site,
    public_site_content::{StateUpdate, write_state},
    quota::QuotaEstimator,
    routing::{EligibilityPolicy, RoutingRouter},
    runtime_lifecycle::{RuntimeGeneration, RuntimeManager},
    server::{AppState, build_router},
    wire::WireRuntime,
};
use tempfile::tempdir;
use tokio_rusqlite::rusqlite::params;
use tower::ServiceExt;

/// The public content security policy.
///
/// The public surface is server-rendered, so its policy refuses every source
/// by default. The interaction added in M029 must not weaken it.
const PUBLIC_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// The four metrics the control offers.
const METRICS: [&str; 4] = ["requests", "errors", "input", "output"];

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    (directory, database)
}

/// A configuration whose deployment profile selects the public surface.
fn public_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.api_key = Some("test-server-key-12345678".into());
    config.dashboard.enabled = true;
    config.public_site.brand_name = "Acme Gateway".to_owned();
    config
}

/// An inference state with no providers, enough to build a router.
fn inference_state(database: &Database, config: &Config) -> Arc<InferenceState> {
    let registry =
        AccountRegistry::from_config(config, &[], &CredentialStore::default()).expect("registry");
    let router = RoutingRouter::new(
        registry,
        ModelCatalogCache::default(),
        QuotaEstimator::new(Vec::<eggpool::quota::AccountQuota>::new()),
        None,
        EligibilityPolicy::default(),
    );
    let clients = ProviderClientPool::from_config(config).expect("client pool");
    let wire = WireRuntime::embedded().expect("wire runtime");
    let attempts = AttemptBuilder::new(clients, wire.clone());
    let publication = PublicationService::new(database.clone());
    let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(database.clone()));
    let providers = config.providers.clone();
    let retry_policy = RetryPolicy::default();
    let finite = FiniteCoordinator::new(
        router.clone(),
        publication.clone(),
        attempts.clone(),
        wire.clone(),
        WireResolver::new(WireResolverConfig::default()),
        BTreeMap::new(),
        providers.clone(),
        CredentialStore::default(),
        supervisor.clone(),
        retry_policy,
    );
    let streaming = StreamingCoordinator::new(
        router.clone(),
        publication,
        attempts,
        wire,
        WireResolver::new(WireResolverConfig::default()),
        BTreeMap::new(),
        providers,
        CredentialStore::default(),
        supervisor,
        retry_policy,
    );
    Arc::new(InferenceState::from_parts(
        finite,
        streaming,
        config
            .compile_model_router_registry()
            .expect("router registry"),
        Arc::new(eggpool::model_router::ModelRouterAffinity::new()),
        BTreeSet::new(),
        10 * 1024 * 1024,
        router,
    ))
}

/// Build the application state around a generation carrying the branding.
async fn app_state(config: Config, database: Database) -> AppState {
    let inference = inference_state(&database, &config);
    let branding =
        public_site::resolve(&config, config.deployment_profile()).expect("branding resolves");
    let clients = ProviderClientPool::from_config(&config).expect("client pool");
    let generation = RuntimeGeneration::from_inference(
        1,
        config.clone(),
        "public-stats-interaction-test".to_owned(),
        inference,
        clients,
        Arc::new(branding),
    );
    let manager = Arc::new(RuntimeManager::new(generation));
    AppState::from_runtime(config, database, manager)
}

async fn get(app: &axum::Router, path: &str) -> (u16, Vec<(String, String)>, String) {
    let request = axum::http::Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request builds");
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                value.to_str().unwrap_or_default().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    let body = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body reads");
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// The state of the public site with its statistics switch on.
fn stats_state() -> StateUpdate {
    StateUpdate {
        support_contact: None,
        stats_enabled: true,
        currency_label: None,
        brand_name: None,
        tagline: None,
        intro: None,
        pricing_copy: None,
        primary_color: None,
        accent_color: None,
        terms_url: None,
        privacy_url: None,
        theme: None,
        page_color: None,
        surface_color: None,
        surface_alt_color: None,
        text_color: None,
        muted_color: None,
        border_color: None,
    }
}

/// A sentinelled traffic fixture for both fixed windows.
///
/// The day window is request-backed, so two requests inside it carry the
/// day. The week is rollup-backed, so one aggregate row two days old carries
/// the week: four requests, one of them an error.
async fn insert_traffic(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('m029-account-name', 'M029_PROBE_KEY', 'm029-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm029-account-name'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            connection.execute(
                "INSERT INTO models(model_id, display_name, provider_id)
                 VALUES ('m029-probe-model', 'M029 probe model', 'm029-secret-provider')",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm029-probe-model', 'ok', 1200, 340, 5000,
                    30.0, 'm029-secret-provider', datetime('now', '-2 hours'), 1, 12,
                    NULL, 'm029-secret-upstream-request-ok',
                    'm029-secret-proxy-request-ok')",
                params![account_id],
            )?;
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm029-probe-model', 'error', 800, 0, 9000,
                    44.0, 'm029-secret-provider', datetime('now', '-3 hours'), 1, 19,
                    'm029-secret-error-text', 'm029-secret-upstream-request-error',
                    'm029-secret-proxy-request-error')",
                params![account_id],
            )?;
            connection.execute(
                "INSERT INTO usage_rollups(
                    bucket_start, bucket_size_s, provider_id, model_id, account_id,
                    protocol, streamed, status, request_count, error_count,
                    input_tokens, output_tokens, cache_read_tokens,
                    cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                    first_byte_ms_count)
                 VALUES (datetime('now', '-2 days'), 300, 'm029-secret-provider',
                    'm029-probe-model', ?1, 'openai', 1, 'completed', 4, 1,
                    100, 200, 300, 50, 1000, 68, 4)",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("the probe traffic is inserted");
}

/// The statistics page with both fixed windows populated.
async fn stats_page() -> String {
    let (_directory, database) = database().await;
    insert_traffic(&database).await;
    write_state(&database, "m029-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    body
}

#[tokio::test]
async fn the_metric_control_is_a_native_radio_group_over_the_published_metrics() {
    let body = stats_page().await;
    assert!(
        body.contains(r#"name="site-stats-metric""#),
        "the control is one radio group: {body}"
    );
    for metric in METRICS {
        assert!(
            body.contains(&format!(r#"id="site-stats-metric-{metric}""#)),
            "the control offers {metric}: {body}"
        );
        assert!(
            body.contains(&format!(
                r#"class="site-metric-label" for="site-stats-metric-{metric}""#
            )),
            "every option carries a bound label: {body}"
        );
    }
    assert_eq!(
        body.matches(r#"<form class="site-period-control site-period-control-single" method="get" action="/site/stats">"#)
            .count(),
        1,
        "the period control is one plain GET form: {body}"
    );
    assert_eq!(
        body.matches(r#"<select id="site-stats-period" name="period">"#)
            .count(),
        1,
        "the form carries one native period select: {body}"
    );
    for period in ["1h", "6h", "12h", "24h", "2d", "7d", "14d", "30d"] {
        assert!(
            body.contains(&format!(r#"<option value="{period}""#)),
            "the period select offers {period}: {body}"
        );
    }
    assert!(
        body.contains(r#"<option value="7d" selected>Last 7 days</option>"#),
        "the default period is seven days: {body}"
    );
    assert_eq!(
        body.matches(r#"name="site-stats-metric""#).count(),
        4,
        "the metric group contains exactly its four native radio options: {body}"
    );
    assert_eq!(
        body.matches(r#"type="radio""#).count(),
        4,
        "the only radios are the four published metrics: {body}"
    );
    assert!(
        body.contains(r#"id="site-stats-metric-requests" class="site-metric-choice" checked"#),
        "the default view is the request count: {body}"
    );
    assert!(
        body.contains(r#"role="group" aria-labelledby="site-metric-control-title""#),
        "the group carries a name: {body}"
    );
}

#[tokio::test]
async fn the_control_switches_the_panels_without_a_parameter() {
    let body = stats_page().await;
    for metric in METRICS {
        assert!(
            body.contains(&format!(r#"class="site-panel site-panel-{metric}""#)),
            "the control has a panel for {metric}: {body}"
        );
    }
    assert!(
        body.contains(r#"id="site-stats-metric-requests" class="site-metric-choice" checked"#),
        "the default checked metric is the request count: {body}"
    );
    assert!(
        !body.contains("metric=") && !body.contains("window="),
        "the served page echoes neither metric nor window query state: {body}"
    );

    // The metric view still cannot be caller-controlled. The landing page
    // accepts only the period query field, so an unknown field is refused.
    let (_directory, database) = database().await;
    insert_traffic(&database).await;
    write_state(&database, "m029-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, refused) = get(&app, "/site/stats?metric=errors").await;
    assert_eq!(status, 400, "{refused}");
    assert!(
        refused.contains("The period was not understood; choose one of the listed periods."),
        "the refused field explains the allowed query: {refused}"
    );
    assert!(
        !refused.contains(r#"<p class="site-summary">"#)
            && !refused.contains(r#"<dl class="site-metrics">"#)
            && !refused.contains(r#"<section class="site-card site-traffic site-period-panel">"#),
        "the refused query publishes no figures: {refused}"
    );
}

#[tokio::test]
async fn every_published_figure_is_also_text_in_the_aligned_table() {
    let body = stats_page().await;
    for caption in [
        "Requests by day and model",
        "Errors by day and model",
        "Input tokens by day and model",
        "Output tokens by day and model",
    ] {
        assert!(
            body.contains(&format!(r#"<caption class="site-caption">{caption}. "#)),
            "the aligned table names its metric: {caption}"
        );
    }
    // The Total column sums the published series, whose model set is
    // bounded, so the caption states what the rows cover.
    assert!(
        body.contains(
            "Figures cover the 25 busiest models of the window; Total is their sum, not the window total.</caption>"
        ),
        "the aligned table states the coverage its figures carry: {body}"
    );
    // The week's own figures, read as text: the model's four requests and
    // the bucket total, beside one error and the two token totals.
    assert!(
        body.contains(r#"<th scope="col" class="site-aligned-col-0">m029-probe-model</th>"#),
        "the table's columns are the chart's series: {body}"
    );
    for value in ["4", "1", "100", "200"] {
        assert!(
            body.contains(&format!(r#"<td class="site-aligned-total">{value}</td>"#)),
            "the table states the bucket total {value}: {body}"
        );
    }
    assert!(
        body.contains(r#"<th scope="row">"#),
        "the table's rows are the chart's buckets: {body}"
    );
}

#[tokio::test]
async fn a_chart_bucket_carries_a_spoken_description_and_a_tooltip() {
    let body = stats_page().await;
    assert!(
        body.contains(r#"class="site-chart-col site-chart-col-0""#),
        "the chart groups its buckets: {body}"
    );
    assert!(
        body.contains(r#"tabindex="0" role="img" aria-label="#),
        "a bucket is focusable and speaks its own figures: {body}"
    );
    assert!(
        body.contains(": 4 requests; m029-probe-model 4"),
        "the spoken description repeats the bucket's figures: {body}"
    );
    assert!(
        body.contains(r#"class="site-chart-tip""#)
            && body.contains(r#"class="site-chart-tip-title""#)
            && body.contains(r#"class="site-chart-tip-total""#),
        "the bucket carries a tooltip: {body}"
    );
    assert!(
        body.contains(r#"class="site-chart-hit""#),
        "the bucket carries a hit area a pointer can find: {body}"
    );
}

#[tokio::test]
async fn a_chart_segment_carries_the_class_the_cross_highlight_negates() {
    let body = stats_page().await;
    assert!(
        body.contains(r#"class="site-chart-seg-0 site-chart-seg""#),
        "a segment carries the shared class the cross-highlight negates against: {body}"
    );
}

#[tokio::test]
async fn the_day_window_keeps_its_own_chart_and_gains_no_control() {
    let (_directory, database) = database().await;
    insert_traffic(&database).await;
    write_state(&database, "m029-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats?period=24h").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(
            r#"<section class="site-card site-traffic site-period-panel"><div class="site-section-head"><h2>Traffic by hour</h2>"#
        ),
        "the 24-hour period renders its own hourly traffic section: {body}"
    );
    assert!(
        body.contains(r#"role="group" aria-label="Requests per hour over the last 24 hours""#),
        "the hourly chart carries the selected period's own label: {body}"
    );
    assert!(
        body.contains(r#"<option value="24h" selected>Last 24 hours</option>"#),
        "the period control keeps the 24-hour selection: {body}"
    );
    assert_eq!(
        body.matches(r#"<form class="site-period-control site-period-control-single" method="get" action="/site/stats">"#)
            .count(),
        1,
        "the page carries one period control: {body}"
    );
    assert_eq!(
        body.matches(r#"<div class="site-metric-control-options" role="group" aria-labelledby="site-metric-control-title">"#).count(),
        1,
        "the page carries one metric radio group: {body}"
    );
    assert_eq!(
        body.matches(r#"type="radio""#).count(),
        4,
        "the metric group has only its four options and no second control: {body}"
    );
    assert!(
        body.contains(r#"<div class="site-metric"><dt>Exact p50 time to first token (ms)</dt><dd>16</dd></div>"#),
        "the 24-hour totals publish the exact median from the request log: {body}"
    );
    assert!(
        body.contains(r#"<div class="site-metric"><dt>Exact p99 time to first token (ms)</dt><dd>19</dd></div>"#),
        "the 24-hour totals publish the exact 99th percentile from the request log: {body}"
    );
}

#[tokio::test]
async fn the_leaderboard_carries_a_share_bar_beside_its_percentage() {
    let body = stats_page().await;
    assert!(
        body.contains(r#"<span class="site-share" aria-hidden="true">"#),
        "the share bar is decoration beside the published figure: {body}"
    );
    assert!(
        body.contains(r#"<span class="site-share-fill" style="width:100.0%"></span>"#),
        "the bar's width is the published share: {body}"
    );
    assert!(
        body.contains(r#"<span class="site-share-value">100.0%</span>"#),
        "the published share stays readable as text: {body}"
    );
}

#[tokio::test]
async fn the_interaction_still_runs_no_program() {
    let (_directory, database) = database().await;
    insert_traffic(&database).await;
    write_state(&database, "m029-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        header(&headers, "content-security-policy"),
        Some(PUBLIC_CSP),
        "the interaction does not weaken the public policy: {headers:?}"
    );
    for vector in ["<script", "javascript:", "onclick=", "onload=", "onerror="] {
        assert!(
            !body.to_lowercase().contains(vector),
            "the interaction carries no program: {vector}"
        );
    }
}

#[tokio::test]
async fn every_metric_view_is_served_so_a_bare_browser_still_reads_them_all() {
    let body = stats_page().await;
    // The stylesheet hides the unselected panels. A browser that ignores it
    // must still find every view of the figures rather than none of them.
    for metric in METRICS {
        assert!(
            body.contains(&format!(r#"id="site-stats-panel-{metric}""#)),
            "the panel for {metric} is served: {body}"
        );
    }
    assert!(
        body.contains(r#"class="site-metric-control""#),
        "the control is served: {body}"
    );
}
