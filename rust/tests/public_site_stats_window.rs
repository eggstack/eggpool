//! Public-deployment M033: the trailing thirty-day window behind one control.
//!
//! The public statistics projection is cached per process and period, so a
//! served page in one test binary always shows the first projection read for
//! that period. This target uses unique M033 model ids and values; it proves
//! the native period control, month-specific figures and aligned chart text,
//! and privacy across the 24-hour, seven-day, and thirty-day periods.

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
        Arc::new(eggpool::model_router::ModelRouterAffinity::default()),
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
        "public-stats-window-test".to_owned(),
        inference,
        clients,
        Arc::new(branding),
    );
    let manager = Arc::new(RuntimeManager::new(generation));
    AppState::from_runtime(config, database, manager)
}

async fn get(app: &axum::Router, path: &str) -> (u16, String) {
    let request = axum::http::Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request builds");
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body reads");
    (status, String::from_utf8_lossy(&body).into_owned())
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

/// Three models whose traffic spreads over four days of the month.
///
/// The traffic is written to the aggregate store only, so the two
/// rollup-backed windows carry their figures while the day carries none.
/// The provider and the account carry names that must never reach the page.
async fn insert_model_traffic(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('m033-account-name', 'M033_PROBE_KEY', 'm033-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm033-account-name'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            for model in ["m033-probe-alpha", "m033-probe-beta", "m033-probe-gamma"] {
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES (?1, ?1, 'm033-secret-provider')",
                    params![model],
                )?;
            }
            // The busiest model carries traffic on four days of the month,
            // the second on two, and the third on one, so the month has
            // four daily buckets and every model has a known share.
            let rows = [
                (
                    "m033-probe-alpha",
                    "-2 days",
                    400,
                    20,
                    1000,
                    500,
                    300,
                    100,
                    40_000,
                ),
                (
                    "m033-probe-alpha",
                    "-9 days",
                    300,
                    15,
                    800,
                    400,
                    0,
                    0,
                    30_000,
                ),
                (
                    "m033-probe-alpha",
                    "-16 days",
                    200,
                    10,
                    400,
                    200,
                    0,
                    0,
                    20_000,
                ),
                (
                    "m033-probe-alpha",
                    "-23 days",
                    100,
                    5,
                    200,
                    100,
                    0,
                    0,
                    10_000,
                ),
                ("m033-probe-beta", "-2 days", 200, 0, 400, 200, 0, 0, 20_000),
                ("m033-probe-beta", "-9 days", 150, 0, 300, 150, 0, 0, 15_000),
                ("m033-probe-gamma", "-2 days", 100, 5, 100, 50, 90, 0, 5_000),
            ];
            for (model, day, requests, errors, input, output, cache_read, cache_write, latency) in
                rows
            {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens,
                        cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                        first_byte_ms_count)
                     VALUES (datetime('now', ?2), 300, 'm033-secret-provider',
                        ?1, ?3, 'openai', 1, 'completed', ?4, ?5, ?6, ?7, ?8, ?9,
                        ?10, 0, 4)",
                    params![
                        model,
                        day,
                        account_id,
                        requests,
                        errors,
                        input,
                        output,
                        cache_read,
                        cache_write,
                        latency
                    ],
                )?;
            }
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm033-probe-alpha', 'error', 77, 0, 876543210987,
                    44.0, 'm033-secret-provider', datetime('now', '-2 hours'), 1, 19,
                    'm033-secret-error-text', 'm033-secret-upstream-request-id',
                    'm033-secret-proxy-request-id')",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("the model traffic is inserted");
}

/// Build the statistics application around the three-model fixture.
async fn stats_app() -> (tempfile::TempDir, axum::Router) {
    let (directory, database) = database().await;
    insert_model_traffic(&database).await;
    write_state(&database, "m033-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    (directory, app)
}

/// The selected-period statistics page.
async fn stats_page(path: &str) -> String {
    let (_directory, app) = stats_app().await;
    let (status, body) = get(&app, path).await;
    assert_eq!(status, 200, "{body}");
    body
}

#[tokio::test]
async fn the_control_offers_the_three_windows_and_checks_the_week() {
    let body = stats_page("/site/stats").await;

    let start = body
        .find(r#"<form class="site-period-control"#)
        .expect("the native period form is present");
    let (form, _) = body[start..]
        .split_once("</form>")
        .expect("the period form closes");
    let control = format!("{form}</form>");
    assert_eq!(
        control,
        r#"<form class="site-period-control site-period-control-single" method="get" action="/site/stats"><div class="form-field site-period-field"><label for="site-stats-period">Period</label><select id="site-stats-period" name="period"><option value="1h">Last 1 hour</option><option value="6h">Last 6 hours</option><option value="12h">Last 12 hours</option><option value="24h">Last 24 hours</option><option value="2d">Last 2 days</option><option value="7d" selected>Last 7 days</option><option value="14d">Last 14 days</option><option value="30d">Last 30 days</option></select></div><button class="site-period-submit" type="submit">Show period</button></form>"#,
        "the GET control offers only the eight period tokens, selects the default week, and keeps its label paired with its select in a field wrapper"
    );
}

#[tokio::test]
async fn the_month_publishes_its_own_figures_under_its_own_window() {
    let month = stats_page("/site/stats?period=30d").await;

    assert!(
        month.contains(
            "Traffic covers the last 30 days from flushed usage aggregates and is grouped by day."
        ),
        "the month states its own aggregate source and daily grouping: {month}"
    );
    assert!(
        month.contains("Over the trailing 30 days this instance served 1,450 requests across 3 models, with 55 errors."),
        "the month states its own totals: {month}"
    );
    assert!(
        month.contains(r#"<h2>Traffic totals for the last 30 days</h2>"#),
        "the totals are headed as the selected month: {month}"
    );
    assert!(
        month.contains(r#"<div class="site-metric"><dt>Input tokens</dt><dd>3,200</dd></div>"#)
            && month
                .contains(r#"<div class="site-metric"><dt>Output tokens</dt><dd>1,600</dd></div>"#),
        "the month publishes its own token totals: {month}"
    );
    assert!(
        month.contains(r#"<h2>By model, last 30 days</h2>"#),
        "the model rows carry the selected month: {month}"
    );
    for model in ["m033-probe-alpha", "m033-probe-beta", "m033-probe-gamma"] {
        assert!(
            month.contains(model),
            "the month's own model rows include {model}: {month}"
        );
    }
    assert!(
        month.contains(r#"<h2>Traffic by day</h2>"#),
        "the month carries its own daily traffic section: {month}"
    );
    assert!(
        month.contains(r#"<td>3,600</td>"#),
        "the busiest model publishes its month-only tokens: {month}"
    );
    assert!(
        !month.contains("Over the trailing 7 days this instance served")
            && !month.contains("Traffic covers the last 7 days")
            && !month.contains("Traffic covers the last 24 hours")
            && !month.contains(r#"<h2>Traffic totals for the last 7 days</h2>"#),
        "other periods are not blended into the selected month: {month}"
    );
    assert!(
        month.contains("<th scope=\"col\">Token change</th>"),
        "the monthly model table carries its token-change field: {month}"
    );
}

#[tokio::test]
async fn the_months_chart_and_table_agree_and_carry_the_figures_as_text() {
    let body = stats_page("/site/stats?period=30d").await;
    let traffic = body
        .split(r#"<section class="site-card site-traffic site-period-panel">"#)
        .nth(1)
        .and_then(|section| section.split("</section>").next())
        .expect("the selected period's traffic section is present");
    assert!(
        traffic.contains(r#"<h2>Traffic by day</h2>"#),
        "the month uses daily traffic buckets: {traffic}"
    );

    let metrics = [
        (
            "requests",
            "Requests",
            [
                ["100", "0", "0", "100"],
                ["200", "0", "0", "200"],
                ["300", "150", "0", "450"],
                ["400", "200", "100", "700"],
            ],
        ),
        (
            "errors",
            "Errors",
            [
                ["5", "0", "0", "5"],
                ["10", "0", "0", "10"],
                ["15", "0", "0", "15"],
                ["20", "0", "5", "25"],
            ],
        ),
        (
            "input",
            "Input tokens",
            [
                ["200", "0", "0", "200"],
                ["400", "0", "0", "400"],
                ["800", "300", "0", "1,100"],
                ["1,000", "400", "100", "1,500"],
            ],
        ),
        (
            "output",
            "Output tokens",
            [
                ["100", "0", "0", "100"],
                ["200", "0", "0", "200"],
                ["400", "150", "0", "550"],
                ["500", "200", "50", "750"],
            ],
        ),
    ];
    for (metric_index, (metric, label, buckets)) in metrics.iter().enumerate() {
        let marker = format!(
            r#"<div class="site-panel site-panel-{metric}" id="site-stats-panel-{metric}">"#
        );
        let start = traffic
            .find(&marker)
            .unwrap_or_else(|| panic!("the {metric} panel is present: {traffic}"));
        let remainder = &traffic[start..];
        let end = if let Some((next_metric, _, _)) = metrics.get(metric_index + 1) {
            let next = format!(
                r#"<div class="site-panel site-panel-{next_metric}" id="site-stats-panel-{next_metric}">"#
            );
            remainder
                .find(&next)
                .expect("the next metric panel follows")
        } else {
            remainder.len()
        };
        let panel = &remainder[..end];
        assert!(panel.contains("<svg class=\"site-chart\""));
        assert!(
            panel.contains(&format!(
                r#"<caption class="site-caption">{label} by day and model."#
            )),
            "the {metric} chart has an aligned text table: {panel}"
        );
        for (index, values) in buckets.iter().enumerate() {
            assert!(
                panel.contains(&format!(r#"class="site-chart-col site-chart-col-{index}""#)),
                "the {metric} chart carries bucket {index}: {panel}"
            );
            let row_marker = format!(r#"<tr class="site-aligned-row-{index}">"#);
            let row_start = panel
                .find(&row_marker)
                .unwrap_or_else(|| panic!("the {metric} table carries bucket {index}: {panel}"));
            let row_tail = &panel[row_start..];
            let row_end = row_tail.find("</tr>").expect("the aligned row closes") + "</tr>".len();
            let row = &row_tail[..row_end];
            for value in &values[..3] {
                assert!(
                    row.contains(&format!("<td>{value}</td>")),
                    "the {metric} table carries model value {value} for bucket {index}: {row}"
                );
            }
            assert!(
                row.contains(&format!(
                    r#"<td class="site-aligned-total">{}</td>"#,
                    values[3]
                )),
                "the {metric} table carries the plotted total for bucket {index}: {row}"
            );
        }
    }
}

#[tokio::test]
async fn the_cross_highlight_covers_every_bucket_the_month_can_produce() {
    let body = stats_page("/site/stats").await;

    // The bound is derived from the month window constant: a thirty-day
    // window that begins late in a date and ends early in another touches
    // one more date than its own length, so thirty-one buckets are the most
    // it can produce.
    assert!(
        body.contains(
            ".site-window-panel-month:has(.site-chart-col-30:hover) .site-aligned-row-30"
        ),
        "the stylesheet maps the month's newest column to the newest row: {body}"
    );
    assert!(
        !body.contains(".site-window-panel-month:has(.site-chart-col-31:hover)"),
        "the bound is the one the window can produce: {body}"
    );
}

#[tokio::test]
async fn the_three_windows_publish_no_operator_identifying_fact() {
    let (_directory, app) = stats_app().await;
    let day = get(&app, "/site/stats?period=24h").await;
    let week = get(&app, "/site/stats?period=7d").await;
    let month = get(&app, "/site/stats?period=30d").await;

    for (period, (status, body)) in [("24h", &day), ("7d", &week), ("30d", &month)] {
        assert_eq!(*status, 200, "period {period}: {body}");
    }
    let private_facts = [
        "m033-account-name",
        "M033_PROBE_KEY",
        "m033-secret-error-text",
        "m033-secret-upstream-request-id",
        "m033-secret-proxy-request-id",
        "876543210987",
        "cost",
    ];
    for (period, (_, body)) in [("24h", &day), ("7d", &week), ("30d", &month)] {
        for secret in private_facts {
            assert!(
                !body
                    .to_ascii_lowercase()
                    .contains(&secret.to_ascii_lowercase()),
                "period {period} must not publish {secret}: {body}"
            );
        }
    }
    assert!(
        !day.1.contains("m033-secret-provider"),
        "the request-backed day has no provider-share section: {}",
        day.1
    );
    for (period, body, heading) in [
        ("7d", &week.1, "Provider share, the last 7 days"),
        ("30d", &month.1, "Provider share, the last 30 days"),
    ] {
        assert!(
            body.contains(heading),
            "period {period} publishes provider shares: {body}"
        );
        assert!(
            body.contains(r#"<th scope="row">m033-secret-provider</th>"#),
            "period {period} publishes the provider id only as a share: {body}"
        );
    }
}
