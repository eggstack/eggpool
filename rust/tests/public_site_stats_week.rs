//! Public-deployment M030: the week bucket coverage of the statistics interaction.
//!
//! The public statistics projection is cached per process, so a served page
//! in one test binary always shows the first projection that binary read.
//! A week that carries eight daily buckets therefore needs its own test
//! target: this file is that target, and it proves the served markup carries
//! the eighth bucket, the eighth row, and the rule that maps the newest
//! column to the newest row.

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
        "public-stats-week-test".to_owned(),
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

/// A week whose projection produces eight daily buckets.
///
/// The week projection groups `bucket_start` by UTC date over a 168-hour
/// window, so a window that begins late in a date and ends early in another
/// touches eight distinct dates: the partial oldest date, the six whole
/// dates between, and today. The oldest row sits at the end of its date, so
/// it stays inside the window whatever the clock reads, and today carries
/// two rows, so the newest bucket is covered at every time of day.
async fn insert_eight_day_week(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('m030-account-name', 'M030_PROBE_KEY', 'm030-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm030-account-name'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            connection.execute(
                "INSERT INTO models(model_id, display_name, provider_id)
                 VALUES ('m030-probe-model', 'M030 probe model', 'm030-secret-provider')",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm030-probe-model', 'ok', 1200, 340, 5000,
                    30.0, 'm030-secret-provider', datetime('now', '-2 hours'), 1, 12,
                    NULL, 'm030-secret-upstream-request-ok',
                    'm030-secret-proxy-request-ok')",
                params![account_id],
            )?;
            for bucket in [
                "datetime(date('now', '-7 days'), '23:59:59')",
                "datetime(date('now', '-6 days'), '12:00:00')",
                "datetime(date('now', '-5 days'), '12:00:00')",
                "datetime(date('now', '-4 days'), '12:00:00')",
                "datetime(date('now', '-3 days'), '12:00:00')",
                "datetime(date('now', '-2 days'), '12:00:00')",
                "datetime(date('now', '-1 day'), '12:00:00')",
                "datetime(date('now'), '00:00:00')",
                "datetime('now', '-1 second')",
            ] {
                connection.execute(
                    &format!(
                        "INSERT INTO usage_rollups(
                            bucket_start, bucket_size_s, provider_id, model_id, account_id,
                            protocol, streamed, status, request_count, error_count,
                            input_tokens, output_tokens, cache_read_tokens,
                            cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                            first_byte_ms_count)
                         VALUES ({bucket}, 300, 'm030-secret-provider',
                            'm030-probe-model', ?1, 'openai', 1, 'completed', 4, 1,
                            100, 200, 300, 50, 1000, 68, 4)"
                    ),
                    params![account_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("the eight-day traffic is inserted");
}

/// The statistics page of an eight-day week.
async fn week_page() -> String {
    let (_directory, database) = database().await;
    insert_eight_day_week(&database).await;
    write_state(&database, "m030-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    body
}

#[tokio::test]
async fn the_cross_highlight_covers_the_newest_day_of_an_eight_day_week() {
    let body = week_page().await;

    // A 168-hour week grouped by UTC date carries eight daily buckets, and
    // the chart column and the table row of a bucket share its index.
    for index in 0..8 {
        assert!(
            body.contains(&format!(r#"class="site-aligned-row-{index}""#)),
            "the table carries the row for bucket {index}: {body}"
        );
        assert!(
            body.contains(&format!(r#"class="site-chart-col site-chart-col-{index}""#)),
            "the chart carries the column for bucket {index}: {body}"
        );
    }
    assert!(
        body.contains(r#"<option value="7d" selected>Last 7 days</option>"#),
        "the week is the default period: {body}"
    );
    // The selected period owns one traffic section, whose chart buckets and
    // aligned rows are the week checked above.
    let week_panel = body
        .split(r#"<section class="site-card site-traffic site-period-panel">"#)
        .nth(1)
        .and_then(|rest| rest.split("</section>").next())
        .expect("the default week traffic section is on the page");
    assert!(
        week_panel.contains("<h2>Traffic by day</h2>"),
        "the default week traffic section is grouped by day: {week_panel}"
    );
    assert!(
        !week_panel.contains(r#"site-aligned-row-8"#),
        "a 168-hour week cannot produce a ninth daily bucket: {week_panel}"
    );

    // The newest column is the one a visitor reaches first, and the
    // stylesheet maps it to the newest row.
    assert!(
        body.contains(".site-panel:has(.site-chart-col-7:hover) .site-aligned-row-7"),
        "the stylesheet maps the newest column to the newest row: {body}"
    );
}

#[tokio::test]
async fn the_aligned_table_states_the_coverage_its_figures_carry() {
    let body = week_page().await;
    assert!(
        body.contains(
            "Figures cover the 25 busiest models of the window; Total is their sum, not the window total.</caption>"
        ),
        "the caption states the coverage the figures carry: {body}"
    );
    // The published sentences the rest of the surface asserts keep their
    // words; only the coverage clause is added.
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
}
