//! Public-deployment M031 and M032: the model's own figures on the public
//! statistics page.
//!
//! The public statistics projection is cached per process, so a served page
//! in one test binary always shows the first projection that binary read.
//! A leaderboard with several models therefore needs its own test target:
//! this file is that target, and it proves the served markup carries each
//! model's own token, cache, and latency figures, the change against the
//! preceding week, the statement of how they are collected, and no
//! operator-identifying fact.

use std::{collections::BTreeMap, sync::Arc};

use axum::body::Body;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::ModelCatalogCache,
    config::{AccountConfig, ProviderConfig, ProviderStaticModelConfig},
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
    let accounts = config
        .providers
        .iter()
        .flat_map(|(provider_id, provider)| {
            provider
                .accounts
                .iter()
                .enumerate()
                .map(move |(index, account)| eggpool::db::Account {
                    id: i64::try_from(index + 1).expect("account index"),
                    name: account.name.clone(),
                    api_key_env: account.api_key_env.clone(),
                    enabled: account.enabled,
                    weight: account.weight,
                    provider_id: provider_id.clone(),
                })
        })
        .collect::<Vec<_>>();
    let registry =
        AccountRegistry::from_config(config, &accounts, &CredentialStore::from_config(config))
            .expect("registry");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_config(config);
    catalog
        .seed_static_models(config)
        .expect("static models seed");
    let router = RoutingRouter::new(
        registry,
        catalog,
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
        config.providers.keys().cloned().collect(),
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
        "public-stats-leaderboard-test".to_owned(),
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

/// Three models with different volumes, cache behaviour, and latency.
///
/// The models are written to the aggregate store only, so the week carries
/// their figures while the day carries none. The provider and the account
/// carry names that must never reach the page.
async fn insert_model_traffic(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('m031-account-name', 'M031_PROBE_KEY', 'm031-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm031-account-name'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            for model in ["m031-probe-alpha", "m031-probe-beta", "m031-probe-gamma"] {
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES (?1, ?1, 'm031-secret-provider')",
                    params![model],
                )?;
            }
            // The busiest model serves four hundred requests, the second two
            // hundred, and the third one hundred, so the ranking, the
            // request share, and the token share each have a known value.
            let rows = [
                ("m031-probe-alpha", 400, 20, 1000, 500, 300, 100, 40_000),
                ("m031-probe-beta", 200, 0, 400, 200, 0, 0, 20_000),
                ("m031-probe-gamma", 100, 5, 100, 50, 90, 0, 5_000),
            ];
            for (model, requests, errors, input, output, cache_read, cache_write, latency) in rows {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens,
                        cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                        first_byte_ms_count)
                     VALUES (datetime('now', '-2 days'), 300, 'm031-secret-provider',
                        ?1, ?2, 'openai', 1, 'completed', ?3, ?4, ?5, ?6, ?7, ?8,
                        ?9, 0, 4)",
                    params![
                        model,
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
            // The period before the published week carries traffic for the
            // two busiest models and none for the third, so the change has a
            // known value, a known zero, and a known absence.
            let previous = [
                ("m031-probe-alpha", 300, 15, 800, 400),
                ("m031-probe-beta", 150, 0, 300, 150),
            ];
            for (model, requests, errors, input, output) in previous {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens,
                        cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                        first_byte_ms_count)
                     VALUES (datetime('now', '-9 days'), 300, 'm031-secret-provider',
                        ?1, ?2, 'openai', 1, 'completed', ?3, ?4, ?5, ?6, 0, 0, 0, 0, 4)",
                    params![model, account_id, requests, errors, input, output],
                )?;
            }
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm031-probe-alpha', 'error', 77, 0, 987654321,
                    44.0, 'm031-secret-provider', datetime('now', '-2 days'), 1, 19,
                    'm031-secret-error-text', 'm031-secret-upstream-request-id',
                    'm031-secret-proxy-request-id')",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("the model traffic is inserted");
}

/// The statistics page of a three-model week.
async fn leaderboard_page() -> String {
    let (_directory, database) = database().await;
    insert_model_traffic(&database).await;
    write_state(&database, "m031-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    let app = build_router(app_state(public_config(), database).await);
    let (status, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    body
}

#[tokio::test]
async fn the_leaderboard_ranks_the_models_by_their_traffic() {
    let body = leaderboard_page().await;

    assert!(
        body.contains(r#"<h2>Model leaderboard, last 7 days</h2>"#),
        "the page carries the leaderboard: {body}"
    );
    // The busiest model leads, and the order follows the request count.
    let alpha = body
        .find("m031-probe-alpha")
        .expect("the busiest model is listed");
    let beta = body
        .find("m031-probe-beta")
        .expect("the second model is listed");
    let gamma = body
        .find("m031-probe-gamma")
        .expect("the third model is listed");
    assert!(
        alpha < beta && beta < gamma,
        "the leaderboard ranks the models by their traffic: {body}"
    );
    assert!(
        body.contains(r#"<span class="site-leaderboard-rank">01</span>"#),
        "the first card carries its rank: {body}"
    );

    // A model's tokens are its input plus its output tokens.
    assert!(
        body.contains(r#"<span class="site-leaderboard-tokens">1,500</span>"#),
        "the busiest model publishes its tokens: {body}"
    );
    assert!(
        body.contains(r#"<span class="site-leaderboard-tokens">600</span>"#),
        "the second model publishes its tokens: {body}"
    );
}

#[tokio::test]
async fn each_model_publishes_its_own_cache_and_latency_figures() {
    let body = leaderboard_page().await;

    // The cache share is cache reads over input plus cache reads: three
    // hundred over thirteen hundred for the busiest model, and ninety over
    // one hundred and ninety for the third.
    assert!(
        body.contains("cache read share 23.1% &middot; mean latency 100 ms"),
        "the busiest model publishes its cache share and its mean latency: {body}"
    );
    assert!(
        body.contains("cache read share 47.4% &middot; mean latency 50 ms"),
        "the third model publishes its cache share and its mean latency: {body}"
    );
    assert!(
        body.contains("cache read share 0.0% &middot; mean latency 100 ms"),
        "a model without cached tokens publishes a zero share: {body}"
    );

    // The rows publish the same figures as text, beside the request share.
    for heading in [
        "<th scope=\"col\">Rank</th>",
        "<th scope=\"col\">Tokens</th>",
        "<th scope=\"col\">Token share</th>",
        "<th scope=\"col\">Cache reads</th>",
        "<th scope=\"col\">Cache writes</th>",
        "<th scope=\"col\">Cache read share</th>",
        "<th scope=\"col\">Average latency (ms)</th>",
    ] {
        assert!(
            body.contains(heading),
            "the table carries {heading}: {body}"
        );
    }
    // The token share is the model's tokens over the window's tokens: one
    // thousand five hundred over two thousand two hundred and fifty.
    assert!(
        body.contains(r#"<span class="site-share-value">66.7%</span>"#),
        "the busiest model publishes its share of the window's tokens: {body}"
    );
}

#[tokio::test]
async fn the_leaderboard_publishes_the_change_against_the_preceding_week() {
    let body = leaderboard_page().await;

    // The busiest model served one thousand five hundred tokens this week
    // and one thousand two hundred in the week before it.
    assert!(
        body.contains(r#"<span class="site-leaderboard-change">+25.0%</span>"#),
        "the busiest model publishes its change: {body}"
    );
    // The second model served six hundred tokens and four hundred and fifty
    // before it.
    assert!(
        body.contains(r#"<span class="site-leaderboard-change">+33.3%</span>"#),
        "the second model publishes its change: {body}"
    );
    // The third model had no traffic in the preceding period, so it has no
    // change to report and says so rather than claiming a zero.
    assert!(
        body.contains(r#"<span class="site-leaderboard-change">—</span>"#),
        "a model without a preceding figure publishes no change: {body}"
    );
    // The page states the period it compares against.
    assert!(
        body.contains("The change is against the same seven-day window one period earlier."),
        "the page states the period of the comparison: {body}"
    );
    assert!(
        body.contains("<th scope=\"col\">Token change</th>"),
        "the rows carry the change beside the share: {body}"
    );
}

#[tokio::test]
async fn the_page_states_how_its_figures_are_collected() {
    let body = leaderboard_page().await;

    assert!(
        body.contains(r#"<h2>Methodology</h2>"#),
        "the page carries the methodology: {body}"
    );
    let methodology = body
        .split(r#"<section class="site-card site-methodology">"#)
        .nth(1)
        .and_then(|section| section.split("</section>").next())
        .expect("the methodology block is present");
    let definitions = [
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
            "Input, output, cache-read, and cache-write tokens are the selected period&#x27;s own counters.",
        ),
        (
            "Cache read share",
            "Cache read share is cache-read tokens over canonical prompt tokens (uncached input plus cache-read tokens), and rows written before this convention keep their earlier input count, so a mixed window understates the share for those rows.",
        ),
        (
            "Average latency",
            "Average latency is the selected period&#x27;s mean upstream latency in milliseconds.",
        ),
        (
            "Tokens per second",
            "Tokens per second is the selected period&#x27;s output tokens over its summed upstream latency.",
        ),
        (
            "Exact time to first token",
            "The twenty-four-hour period publishes the exact p50 and p99 computed from the request log.",
        ),
        (
            "Estimated time to first token",
            "The thirty-day period publishes an estimated p50 and p99 read from the aggregate histogram, with the histogram&#x27;s widest finite band as its resolution and a figure read from its open-ended band published as a lower bound.",
        ),
        (
            "Token change",
            "The token change is the model&#x27;s tokens against the same window one period earlier, and a model with no earlier traffic carries no change.",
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
            "Provider share is each provider&#x27;s share of the period&#x27;s requests, and providers below one percent are grouped as other providers.",
        ),
        (
            "Author share",
            "Author share is the mapped models&#x27; share of the period&#x27;s requests, unmapped models stay in one unmapped row, and the mapping is operator-set.",
        ),
        (
            "Geography",
            "Geography is each country&#x27;s share of the period&#x27;s requests, and countries below five requests are grouped as other countries.",
        ),
        (
            "Benchmarks",
            "Benchmark observations include their recorded age and are shown in a separate model panel.",
        ),
        (
            "Coverage",
            "Charts and aligned tables cover at most the busiest models of the period, and the table&#x27;s Total is the sum of the displayed series.",
        ),
    ];
    for (figure, definition) in definitions {
        let row = format!(r#"<tr><th scope="row">{figure}</th><td>{definition}</td></tr>"#);
        assert!(
            methodology.contains(&row),
            "the methodology defines {figure} in one sentence: {methodology}"
        );
    }
    assert_eq!(
        methodology.matches(r#"<th scope="row">"#).count(),
        definitions.len(),
        "the methodology has one row for each of the sixteen published figures"
    );
}

#[tokio::test]
async fn the_model_figures_carry_no_operator_identifying_fact() {
    let body = leaderboard_page().await;
    assert!(
        body.contains("Provider share, the last 7 days"),
        "the provider-share table is published for the week: {body}"
    );
    assert!(
        body.contains(r#"<th scope="row">m031-secret-provider</th>"#),
        "the provider id is published as a share: {body}"
    );
    for secret in [
        "m031-account-name",
        "M031_PROBE_KEY",
        "m031-secret-error-text",
        "m031-secret-upstream-request-id",
        "m031-secret-proxy-request-id",
        "987654321",
        "cost",
    ] {
        assert!(
            !body
                .to_ascii_lowercase()
                .contains(&secret.to_ascii_lowercase()),
            "the page must not publish {secret}: {body}"
        );
    }
}

#[tokio::test]
async fn operator_display_name_reaches_the_leaderboard_and_chart_labels() {
    let (_directory, database) = database().await;
    insert_model_traffic(&database).await;
    write_state(&database, "m031-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    for model in ["m031-probe-alpha", "m031-probe-beta", "m031-probe-gamma"] {
        eggpool::public_offering::add_model(&database, "m031-admin", model)
            .await
            .expect("the offering accepts a known model");
    }
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO model_info_overrides(model_id, display_name) VALUES (?1, ?2)",
                params!["m031-probe-alpha", "Stored Alpha"],
            )?;
            Ok(())
        })
        .await
        .expect("the stored operator display name inserts");
    let mut config = public_config();
    config.providers.insert(
        "m031-secret-provider".to_owned(),
        ProviderConfig {
            id: "m031-secret-provider".to_owned(),
            base_url: "https://provider.invalid/v1".to_owned(),
            protocols: vec!["openai".to_owned()],
            accounts: vec![AccountConfig {
                name: "m031-traffic-account".to_owned(),
                api_key: Some("m031-traffic-account-key".into()),
                enabled: true,
                ..AccountConfig::default()
            }],
            static_models: ["m031-probe-alpha", "m031-probe-beta", "m031-probe-gamma"]
                .into_iter()
                .map(|model_id| ProviderStaticModelConfig {
                    id: model_id.to_owned(),
                    protocol: Some("openai".to_owned()),
                    ..ProviderStaticModelConfig::default()
                })
                .collect(),
            ..ProviderConfig::default()
        },
    );
    config.model_info.overrides.insert(
        "m031-probe-beta".to_owned(),
        eggpool::config::ModelInfoOverrideConfig {
            display_name: Some("Configured Beta".to_owned()),
            ..eggpool::config::ModelInfoOverrideConfig::default()
        },
    );
    let app = build_router(app_state(config, database).await);
    let (status, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");

    assert!(
        body.contains(r#"<span class="site-leaderboard-model">Stored Alpha</span>"#),
        "the leaderboard names the stored operator display name: {body}"
    );
    assert!(
        body.contains(r#"<span class="site-leaderboard-model">Configured Beta</span>"#),
        "the leaderboard names the configured operator display name: {body}"
    );
    assert!(
        body.contains(r#"<th scope="col" class="site-aligned-col-0">Stored Alpha</th>"#),
        "the chart aligned table labels the stored operator display name: {body}"
    );
    assert!(
        body.contains(r#"<th scope="col" class="site-aligned-col-1">Configured Beta</th>"#),
        "the chart aligned table labels the configured operator display name: {body}"
    );
}
