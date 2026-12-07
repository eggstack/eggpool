//! Public-deployment M033: the trailing thirty-day window behind one control.
//!
//! The public statistics projection is cached per process, so a served page
//! in one test binary always shows the first projection that binary read.
//! The three windows therefore need their own test target: this file is
//! that target, and it proves the served markup carries the window control
//! with its three options, the month's own figures under their own window,
//! the month's chart and its aligned table, and no operator-identifying
//! fact.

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
            Ok(())
        })
        .await
        .expect("the model traffic is inserted");
}

/// The statistics page of a three-model month.
async fn stats_page() -> String {
    let (_directory, database) = database().await;
    insert_model_traffic(&database).await;
    write_state(&database, "m033-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    body
}

/// The markup of the month's own panel.
fn month_panel(body: &str) -> String {
    let marker = r#"class="site-window-panel site-window-panel-month""#;
    let start = body.find(marker).expect("the month panel renders");
    body[start..].to_owned()
}

#[tokio::test]
async fn the_control_offers_the_three_windows_and_checks_the_week() {
    let body = stats_page().await;

    assert!(
        body.contains(r#"type="radio" name="site-stats-window""#),
        "the control is one radio group with a real name: {body}"
    );
    for window in ["day", "week", "month"] {
        assert!(
            body.contains(&format!(r#"id="site-stats-window-{window}"#)),
            "the control offers the {window} window: {body}"
        );
        assert!(
            body.contains(&format!(
                r#"class="site-window-label" for="site-stats-window-{window}""#
            )),
            "the {window} option carries a bound label: {body}"
        );
    }
    // The week is the window on screen by default, and the control carries
    // no parameter that could move it.
    assert!(
        body.contains(r#"id="site-stats-window-week" class="site-window-choice" checked"#),
        "the week is the default view: {body}"
    );
    assert!(
        body.contains(r#"role="group" aria-labelledby="site-window-control-title""#),
        "the group carries a name: {body}"
    );
}

#[tokio::test]
async fn the_month_publishes_its_own_figures_under_its_own_window() {
    let body = stats_page().await;
    let month = month_panel(&body);

    assert!(
        month.contains(r#"<h2>Last 30 days</h2>"#),
        "the month carries its own heading: {month}"
    );
    assert!(
        month.contains(r#"<h2>By model, last 30 days</h2>"#),
        "the month's rows carry their own window: {month}"
    );
    // The month's totals are its own: one thousand four hundred and fifty
    // requests, fifty-five errors, and four thousand eight hundred tokens.
    assert!(
        month.contains(
            "Over the trailing 30 days this instance served 1,450 requests across 3 models, with 55 errors."
        ),
        "the month states its own totals: {month}"
    );
    assert!(
        month.contains(r#"<h2>Traffic by day, last 30 days</h2>"#),
        "the month carries its own traffic chart: {month}"
    );
    // The busiest model's tokens are its input plus its output tokens over
    // the month: three thousand six hundred.
    assert!(
        month.contains(r#"<td>3,600</td>"#),
        "the month publishes the model's own tokens: {month}"
    );
    // The month publishes no change against a preceding period, because
    // the change belongs to the published week.
    assert!(
        !month.contains("<th>Token change</th>"),
        "the month publishes no change column: {month}"
    );
}

#[tokio::test]
async fn the_months_chart_and_table_agree_and_carry_the_figures_as_text() {
    let body = stats_page().await;
    let month = month_panel(&body);

    // The month's series covers four daily buckets.
    for index in 0..4 {
        assert!(
            month.contains(&format!(r#"class="site-chart-col site-chart-col-{index}""#)),
            "the month's chart carries the column for bucket {index}: {month}"
        );
        assert!(
            month.contains(&format!(r#"class="site-aligned-row-{index}""#)),
            "the month's table carries the row for bucket {index}: {month}"
        );
    }
    assert!(
        month.contains(r#"<caption class="site-caption">Requests by day and model."#),
        "the month's table names its metric: {month}"
    );
}

#[tokio::test]
async fn the_cross_highlight_covers_every_bucket_the_month_can_produce() {
    let body = stats_page().await;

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
    let body = stats_page().await;
    for secret in [
        "m033-secret-provider",
        "m033-account-name",
        "M033_PROBE_KEY",
    ] {
        assert!(
            !body.contains(secret),
            "the page must not publish {secret}: {body}"
        );
    }
}
