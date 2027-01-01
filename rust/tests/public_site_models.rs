//! Public-deployment M049 and M050: the model directory, the model pages,
//! and the visitor-selected comparison.
//!
//! The published set is the operator's declaration intersected with the
//! models this instance can serve. It is never derived from the catalog, from
//! discovery, or from traffic. These tests cover the empty directory, the
//! declared rows and their order, the page of a published model, the uniform
//! unknown-model response, the comparison default and its fallback rule, and
//! the sitemap.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::body::Body;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::ModelCatalogCache,
    config::{AccountConfig, ModelInfoOverrideConfig, ProviderConfig, ProviderStaticModelConfig},
    coordinator::{
        AttemptBuilder, DurableFinalizer, FinalizationSupervisor, FiniteCoordinator,
        InferenceState, PublicationService, RetryPolicy, StreamingCoordinator, WireResolver,
        WireResolverConfig,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    providers::ProviderClientPool,
    public_offering,
    quota::QuotaEstimator,
    routing::{EligibilityPolicy, RoutingRouter},
    runtime_lifecycle::{RuntimeGeneration, RuntimeManager},
    server::{AppState, build_router},
    wire::WireRuntime,
};
use serde_json::json;
use tempfile::tempdir;
use tokio_rusqlite::rusqlite::params;
use tower::ServiceExt;

const MODEL_A: &str = "model-a";
const MODEL_B: &str = "model-b";
const PROVIDER: &str = "vendor";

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

/// A configuration whose deployment profile selects the public surface and
/// whose provider serves two static models.
fn public_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.api_key = Some("test-server-key-12345678".into());
    config.dashboard.enabled = true;
    config.public_site.brand_name = "Acme Gateway".to_owned();
    config.public_site.tagline = "One gateway, many upstreams.".to_owned();
    config.public_site.intro = "A single endpoint in front of several upstreams.".to_owned();
    config.registration.base_url = "https://gateway.example.test".to_owned();

    let account = AccountConfig {
        name: "test-account".to_owned(),
        api_key: Some("test-account-key-12345678".into()),
        enabled: true,
        weight: 1.0,
        ..AccountConfig::default()
    };

    let provider = ProviderConfig {
        id: PROVIDER.to_owned(),
        base_url: "http://127.0.0.1:11999/v1".to_owned(),
        protocols: vec!["openai".to_owned()],
        accounts: vec![account],
        static_models: vec![
            ProviderStaticModelConfig {
                id: MODEL_A.to_owned(),
                display_name: Some("Model A".to_owned()),
                protocol: Some("openai".to_owned()),
                max_context_tokens: Some(1_000_000),
                max_output_tokens: Some(64_000),
                ..ProviderStaticModelConfig::default()
            },
            ProviderStaticModelConfig {
                id: MODEL_B.to_owned(),
                display_name: Some("Model B".to_owned()),
                protocol: Some("openai".to_owned()),
                max_context_tokens: Some(524_288),
                max_output_tokens: Some(32_000),
                ..ProviderStaticModelConfig::default()
            },
        ],
        ..ProviderConfig::default()
    };
    config.providers.insert(PROVIDER.to_owned(), provider);
    config
}

/// An inference state whose catalog holds the two static models.
fn build_inference_state(database: &Database, config: &Config) -> InferenceState {
    build_inference_state_with_catalog(database, config, |_, _| {})
}

/// An inference state whose seeded catalog can be adjusted by the test.
fn build_inference_state_with_catalog(
    database: &Database,
    config: &Config,
    configure: impl FnOnce(&Config, &mut ModelCatalogCache),
) -> InferenceState {
    let registry = AccountRegistry::from_config(
        config,
        &[Account {
            id: 1,
            name: "test-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: PROVIDER.to_owned(),
        }],
        &CredentialStore::from_config(config),
    )
    .expect("registry");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_config(config);
    catalog
        .seed_static_models(config)
        .expect("static models seed");
    configure(config, &mut catalog);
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
    InferenceState::from_parts(
        finite,
        streaming,
        config
            .compile_model_router_registry()
            .expect("router registry"),
        Arc::new(eggpool::model_router::ModelRouterAffinity::new()),
        BTreeSet::from([PROVIDER.to_owned()]),
        10 * 1024 * 1024,
        router,
    )
}

fn inference_state(database: &Database, config: &Config) -> Arc<InferenceState> {
    Arc::new(build_inference_state(database, config))
}

fn policy_inference_state(database: &Database, config: &Config) -> Arc<InferenceState> {
    Arc::new(build_inference_state(database, config).with_routing_policy(
        eggpool::routing_policy::RoutingPolicyService::new(database.clone()),
    ))
}

/// Build the application state around a generation carrying the branding.
async fn app_state(config: Config, database: Database) -> AppState {
    let inference = inference_state(&database, &config);
    app_state_with_inference(config, database, inference).await
}

async fn app_state_with_routing_policy(config: Config, database: Database) -> AppState {
    let inference = policy_inference_state(&database, &config);
    app_state_with_inference(config, database, inference).await
}

async fn app_state_with_inference(
    config: Config,
    database: Database,
    inference: Arc<InferenceState>,
) -> AppState {
    let branding = eggpool::public_site::resolve(&config, config.deployment_profile())
        .expect("branding resolves");
    let clients = ProviderClientPool::from_config(&config).expect("client pool");
    let generation = RuntimeGeneration::from_inference(
        1,
        config.clone(),
        "public-site-models-test".to_owned(),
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

/// Record the durable catalog rows the offering validates against.
async fn insert_catalog_rows(database: &Database, model_ids: &[&str]) {
    let model_ids = model_ids
        .iter()
        .map(|model_id| (*model_id).to_owned())
        .collect::<Vec<String>>();
    database
        .call(move |connection| {
            for model_id in &model_ids {
                connection.execute(
                    "INSERT INTO models (model_id, display_name) VALUES (?1, ?1)",
                    [model_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("catalog rows insert");
}

/// Publish the public statistics, so the model pages show their windows.
///
/// The operator's statistics switch governs the traffic figures, not the
/// offering: a published model has a page either way.
async fn publish_statistics(database: &Database) {
    eggpool::public_site_content::write_state(
        database,
        "operator",
        &eggpool::public_site_content::StateUpdate {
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
        },
    )
    .await
    .expect("public statistics are published");
}

/// Store one third-party benchmark row for a model.
///
/// The row is what the model-info store holds; the public surface reads it
/// with its attribution and its observation age.
async fn insert_benchmark(database: &Database, model_id: &str, name: &str, score: f64) {
    let model_id = model_id.to_owned();
    let detail = json!({
        "benchmarks": [
            {
                "name": name,
                "score": score,
                "source": "Benchmark Lab",
                "observed_at": "2026-01-01T00:00:00Z",
            }
        ]
    })
    .to_string();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO model_info_canonical (model_id, status, detail_json)
                 VALUES (?1, 'known', ?2)",
                params![model_id, detail],
            )?;
            Ok(())
        })
        .await
        .expect("benchmark fixture inserts");
}

/// Hide a model's benchmark sources, as the operator's hide flag does.
async fn hide_benchmark_sources(database: &Database, model_id: &str) {
    let model_id = model_id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO model_info_overrides (model_id, hide_benchmark_sources)
                 VALUES (?1, 1)",
                params![model_id],
            )?;
            Ok(())
        })
        .await
        .expect("hide flag inserts");
}

/// The value cell of one fact row.
fn fact_value<'a>(body: &'a str, label: &str) -> &'a str {
    let row = format!("<tr><th scope=\"row\">{label}</th><td>");
    let start = body
        .find(&row)
        .unwrap_or_else(|| panic!("the {label} fact row is rendered"))
        + row.len();
    body[start..]
        .split("</td>")
        .next()
        .unwrap_or_else(|| panic!("the {label} fact value ends"))
}

/// The complete table row of one fact, including its kind cell.
fn fact_row<'a>(body: &'a str, label: &str) -> &'a str {
    let marker = format!("<tr><th scope=\"row\">{label}</th>");
    let start = body
        .find(&marker)
        .unwrap_or_else(|| panic!("the {label} fact row is rendered"));
    body[start..]
        .split("</tr>")
        .next()
        .unwrap_or_else(|| panic!("the {label} fact row ends"))
}

#[tokio::test]
async fn the_directory_publishes_nothing_before_the_operator_declares() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    let app = build_router(app_state(public_config(), database).await);
    let (status, body) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("publishes no models yet"), "{body}");
    assert!(!body.contains(MODEL_A), "{body}");
}

#[tokio::test]
async fn a_declared_model_is_listed_and_has_a_page() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    publish_statistics(&database).await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(MODEL_A), "{body}");
    assert!(!body.contains(MODEL_B), "{body}");

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("Model facts"), "{body}");
    assert!(body.contains("1M"), "{body}");
    assert!(body.contains("carried no traffic in this window"), "{body}");
}

#[tokio::test]
async fn an_unpublished_model_answers_with_the_unknown_model_response() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-b").await;
    assert_eq!(status, 404, "{body}");
    assert!(!body.contains(MODEL_B), "{body}");
}

#[tokio::test]
async fn the_comparison_defaults_to_the_first_two_published_models() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(MODEL_A), "{body}");
    assert!(body.contains(MODEL_B), "{body}");
    assert!(body.contains("name=\"model_a\""), "{body}");
    assert!(body.contains("name=\"model_b\""), "{body}");
}

#[tokio::test]
async fn an_unknown_pair_falls_back_to_the_default_and_is_not_reflected() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/compare?model_a=probe").await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("probe"), "{body}");
    assert!(body.contains(MODEL_A), "{body}");
    assert!(body.contains(MODEL_B), "{body}");
}

#[tokio::test]
async fn a_repeated_comparison_identifier_falls_back_to_the_default_pair() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    for model_id in [MODEL_A, MODEL_B] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let app = build_router(app_state(public_config(), database).await);

    // Without duplicate detection the last model_a (model-b) wins and the
    // resolved pair becomes (model-b, model-a); the documented fallback keeps
    // the default order (model-a, model-b).
    let (status, body) = get(
        &app,
        "/site/models/compare?model_a=model-a&model_a=model-b&model_b=model-b",
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(&format!(
            r#"<th scope="col">{MODEL_A}</th><th scope="col">{MODEL_B}</th>"#
        )),
        "a repeated identifier falls back to the default pair: {body}"
    );
}

#[tokio::test]
async fn the_fact_sheet_and_the_benchmark_table_read_the_same_rows() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    insert_benchmark(&database, MODEL_A, "Leaderboard", 42.5).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let value = fact_value(&body, "Benchmarks");
    assert!(
        value.starts_with("Leaderboard 42.5"),
        "the benchmark fact is {value}"
    );
    assert!(
        value.contains("Benchmark Lab"),
        "the benchmark fact carries its attribution: {value}"
    );
    assert!(
        body.contains("Leaderboard"),
        "the benchmark table carries the same row: {body}"
    );
}

#[tokio::test]
async fn a_hidden_model_publishes_no_score_and_states_the_empty_state() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    insert_benchmark(&database, MODEL_A, "Leaderboard", 42.5).await;
    hide_benchmark_sources(&database, MODEL_A).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("Benchmark sources are hidden by the operator"),
        "{body}"
    );
    assert!(
        !body.contains("Benchmark Lab"),
        "no score is published: {body}"
    );
}

#[tokio::test]
async fn the_comparison_names_the_model_of_each_benchmark_row() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    insert_benchmark(&database, MODEL_A, "Leaderboard", 42.5).await;
    insert_benchmark(&database, MODEL_B, "Leaderboard", 71.25).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{body}");
    // The two models publish the same benchmark, so every row names the
    // model it belongs to.
    assert!(body.contains("<td>model-a</td>"), "{body}");
    assert!(body.contains("<td>model-b</td>"), "{body}");
    assert!(body.contains("<td>42.5</td>"), "{body}");
    assert!(body.contains("<td>71.25</td>"), "{body}");
}

#[tokio::test]
async fn the_sitemap_lists_the_directory_and_the_published_pages() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    // The default statistics switch is off. The model family is the offering,
    // not the statistics page, so the sitemap still lists the published page.
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("/site/models"), "{body}");
    assert!(body.contains("/site/models/model-a"), "{body}");
    assert!(!body.contains("/site/models/model-b"), "{body}");
    assert!(
        !body.contains("/site/models/compare"),
        "one published model has no comparison page: {body}"
    );
}

#[tokio::test]
async fn the_sitemap_lists_the_comparison_when_two_models_are_published_without_statistics() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    for model_id in [MODEL_A, MODEL_B] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("/site/models/model-a"), "{body}");
    assert!(body.contains("/site/models/model-b"), "{body}");
    assert!(body.contains("/site/models/compare"), "{body}");
}

#[tokio::test]
async fn a_published_model_named_compare_keeps_its_page_beside_the_comparison() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &["compare", MODEL_A]).await;
    for model_id in ["compare", MODEL_A] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let mut config = public_config();
    config
        .providers
        .get_mut(PROVIDER)
        .expect("provider exists")
        .static_models
        .push(ProviderStaticModelConfig {
            id: "compare".to_owned(),
            display_name: Some("Compare Model".to_owned()),
            protocol: Some("openai".to_owned()),
            max_context_tokens: Some(131_072),
            max_output_tokens: Some(16_000),
            ..ProviderStaticModelConfig::default()
        });
    let app = build_router(app_state(config, database).await);

    let (status, directory) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{directory}");
    assert!(
        directory.contains("/site/models/%63ompare"),
        "the directory links the model's own encoded page: {directory}"
    );

    let (status, model) = get(&app, "/site/models/%63ompare").await;
    assert_eq!(status, 200, "{model}");
    assert!(
        model.contains("compare — model statistics"),
        "the encoded segment resolves the model page: {model}"
    );

    let (status, comparison) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{comparison}");
    assert!(
        comparison.contains("<title>Model comparison</title>"),
        "the fixed comparison route stays the comparison page: {comparison}"
    );

    let (status, sitemap) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{sitemap}");
    assert!(sitemap.contains("/site/models/%63ompare"), "{sitemap}");
    assert!(sitemap.contains("/site/models/compare"), "{sitemap}");
}

#[tokio::test]
async fn the_model_page_leads_with_its_name_and_the_way_back() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    // The reference guide leads with the model's name and says where the
    // reader came from; the published identifier stays on the page as the
    // crumb, because it is the identifier an API caller uses.
    assert!(body.contains(r#"<nav class="site-crumbs""#), "{body}");
    assert!(body.contains(MODEL_A), "{body}");
    assert!(body.contains(r#"<h1 class="site-display">"#), "{body}");
    assert!(
        body.contains(r#"<div class="site-table-wrap site-facts site-fact-table">"#),
        "{body}"
    );
}

#[tokio::test]
async fn an_unknown_fact_reads_as_an_unknown_value() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    // The author map holds no author for this model, so the fact is unknown
    // rather than empty, and the type says so as well as the word does.
    assert!(
        body.contains(r#"<em class="site-unknown">Unknown</em>"#),
        "{body}"
    );
}

/// Record a model's own daily traffic in the aggregate store.
///
/// The rows are the daily series the public month projection reads, so the
/// model page's own chart has figures to draw. Each row is a day offset, a
/// request count, an input-token count, and an output-token count.
async fn insert_daily_traffic(database: &Database, model_id: &str, days: &[(&str, i64, i64, i64)]) {
    let model_id = model_id.to_owned();
    let rows = days
        .iter()
        .map(|(offset, requests, input, output)| ((*offset).to_owned(), *requests, *input, *output))
        .collect::<Vec<(String, i64, i64, i64)>>();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT OR IGNORE INTO accounts(name, api_key_env, provider_id)
                 VALUES ('test-account', 'TEST_ACCOUNT_KEY', ?1)",
                params![PROVIDER],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'test-account'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            for (offset, requests, input, output) in &rows {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens,
                        cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                        first_byte_ms_count)
                     VALUES (datetime('now', ?1), 300, ?5, ?2, ?3, 'openai', 1,
                        'completed', ?4, 0, ?6, ?7, 0, 0, 1000, 0, 0)",
                    params![
                        offset, model_id, account_id, requests, PROVIDER, input, output
                    ],
                )?;
            }
            Ok(())
        })
        .await
        .expect("daily traffic inserts");
}

#[tokio::test]
async fn the_model_page_draws_its_own_daily_traffic() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    publish_statistics(&database).await;
    insert_daily_traffic(
        &database,
        MODEL_A,
        &[("-2 days", 100, 1_200, 300), ("-3 days", 50, 600, 100)],
    )
    .await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    // The reference draws a single series as an area over the daily values,
    // with the raw values repeated beneath it, and the days along the
    // bottom. The chart is server-rendered and the surface still runs no
    // program.
    assert!(
        body.contains(r#"<section class="site-card site-model-traffic">"#),
        "{body}"
    );
    assert!(body.contains("<h2>Traffic by day</h2>"), "{body}");
    assert!(
        body.contains(r#"<linearGradient id="site-area-model-a""#),
        "{body}"
    );
    assert!(body.contains(r#"class="site-chart-series""#), "{body}");
    assert!(body.contains(r#"class="site-chart-bar""#), "{body}");
    assert!(body.contains(r#"class="site-chart-series-dot""#), "{body}");
    // Every figure the chart draws is also readable as text, so the chart is
    // never the only copy of a number.
    assert!(
        body.contains(r#"<div class="site-table-wrap site-aligned">"#),
        "{body}"
    );
    assert!(body.contains("<td>1,500</td>"), "{body}");
    assert!(body.contains("<td>700</td>"), "{body}");
    // The methodology states what the daily figures are.
    assert!(
        body.contains("<th scope=\"row\">Traffic by day</th>"),
        "{body}"
    );
}

#[tokio::test]
async fn a_model_with_one_published_day_still_draws_a_valid_chart() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    publish_statistics(&database).await;
    insert_daily_traffic(&database, MODEL_A, &[("-2 days", 100, 1_200, 300)]).await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    // A model the window holds for one day only is one point. The chart
    // still draws a path, and the path data is never empty, so the drawing
    // is a valid path rather than a broken one.
    let chart = body
        .split(r#"class="site-chart site-model-chart""#)
        .nth(1)
        .and_then(|rest| rest.split("</svg>").next())
        .expect("the model page carries its daily chart");
    assert!(
        !chart.contains(r#"d="""#),
        "no path in the chart may carry empty path data: {chart}"
    );
    assert!(
        chart.contains(r#"class="site-chart-series" d="M"#),
        "the series path starts with a move: {chart}"
    );
    assert!(
        chart.contains(r#"class="site-chart-series-dot""#),
        "the single published day is marked: {chart}"
    );
}

#[tokio::test]
async fn a_model_without_published_daily_traffic_states_the_empty_state() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    publish_statistics(&database).await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    // An absent row is not a zero: the section states the empty state
    // instead of drawing an empty chart.
    assert!(
        body.contains("This instance publishes no daily traffic for this model."),
        "{body}"
    );
    assert!(!body.contains(r#"class="site-chart-series""#), "{body}");
}

#[tokio::test]
async fn the_model_pages_carry_flat_sections_and_a_head_row() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    // The reference separates its sections with a hairline instead of
    // nesting each one in a card, and heads each section with its title
    // and one sentence over a dotted rule.
    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#"<div class="site-sections">"#), "{body}");
    assert!(
        body.contains(r#"<div class="site-section-head"><h2>Model facts</h2></div>"#),
        "{body}"
    );

    let (status, body) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#"<div class="site-sections">"#), "{body}");

    let (status, body) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#"<div class="site-sections">"#), "{body}");
}

// ---------------------------------------------------------------------------
// Read consolidation and validators. The shell's stored content, the published
// set, the catalog rows, the tariff rates, and the benchmark rows are each
// read inside one gate acquisition, and a page's validator is derived from
// exactly the rows it renders.
// ---------------------------------------------------------------------------

/// One request, with a validator the client already holds.
async fn send(
    app: &axum::Router,
    path: &str,
    validator: Option<&str>,
) -> (u16, Vec<(String, String)>, String) {
    let mut builder = axum::http::Request::builder().uri(path);
    if let Some(validator) = validator {
        builder = builder.header("if-none-match", validator);
    }
    let request = builder.body(Body::empty()).expect("request builds");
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

fn response_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn validator_of(headers: &[(String, String)]) -> String {
    response_header(headers, "etag")
        .unwrap_or_else(|| panic!("the page carries a validator"))
        .to_owned()
}

/// Store one tariff revision, so the pricing page has rates to publish.
async fn insert_tariff(database: &Database, revision: i64, input_price: i64) {
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO billing_tariff_revisions(
                    revision, provider_id, model_id, input_price, output_price,
                    cache_read_price, cache_write_price, free, created_at)
                 VALUES (?1, 'vendor', ?2, ?3, 8000000, 300000, 3750000, 0,
                    CURRENT_TIMESTAMP)",
                params![revision, MODEL_A, input_price],
            )?;
            Ok(())
        })
        .await
        .expect("the tariff revision inserts");
}

/// One listed plan and one tariff revision, so the pricing page has an
/// offer and a rate to publish.
async fn insert_probe_plan_rows(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans(
                    id, name, description, price_microdollars, interval, version)
                 VALUES ('m060-plan', 'M060 Listed Plan', 'A plan the operator published',
                    1500000, 'month', 1)",
                [],
            )?;
            connection.execute(
                "UPDATE commercial_plans SET listed_publicly = 1 WHERE id = 'm060-plan'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the plan fixture inserts");
    insert_tariff(database, 1, 3000000).await;
}

#[tokio::test]
async fn a_public_page_read_takes_one_acquisition_for_the_stored_shell() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database.clone()).await);
    // The first request warms the generation's own in-memory snapshots, so
    // the counts below are what a warm render takes.
    let (status, body) = get(&app, "/site/docs").await;
    assert_eq!(status, 200, "{body}");

    let before = database.stats().calls;
    let (status, body) = get(&app, "/site/docs").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        database.stats().calls - before,
        1,
        "the documentation index reads the stored site content once"
    );

    let before = database.stats().calls;
    let (status, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        database.stats().calls - before,
        1,
        "the landing page reads the stored site content once"
    );
}

#[tokio::test]
async fn the_directory_reads_the_shell_and_the_published_set_once_each() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, body) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{body}");

    let before = database.stats().calls;
    let (status, body) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        database.stats().calls - before,
        2,
        "the directory reads the shell once and the published set once"
    );
}

#[tokio::test]
async fn the_model_page_reads_each_input_once() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    // The statistics switch stays off, so the page reads no figures and the
    // counts below cover the page itself rather than the shared cache.
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");

    let before = database.stats().calls;
    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        database.stats().calls - before,
        2,
        "the model page reads the shell and the published set with its benchmark rows once each"
    );
}

#[tokio::test]
async fn the_comparison_page_takes_at_most_two_acquisitions() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    // The statistics switch stays off, so the count covers the page's own
    // reads and not the statistics cache.
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, body) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{body}");

    let before = database.stats().calls;
    let (status, body) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        database.stats().calls - before,
        2,
        "the comparison page reads the shell and the published set with its benchmark rows once each"
    );
}

#[tokio::test]
async fn the_pricing_page_reads_both_projections_on_every_request() {
    let (_directory, database) = database().await;
    insert_probe_plan_rows(&database).await;
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, body) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(">3<"), "the first revision is priced: {body}");

    let before = database.stats().calls;
    let (status, body) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        database.stats().calls - before,
        3,
        "the pricing page reads the shell, the offer, and the rates once each"
    );

    // A tariff edit is live on the next request: neither projection is
    // cached, precomputed, or reused across requests.
    insert_tariff(&database, 2, 5000000).await;
    let (status, body) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(">5<"), "the new revision is priced: {body}");
}

#[tokio::test]
async fn an_offering_change_changes_the_directory_validator() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, headers, body) = send(&app, "/site/models", None).await;
    assert_eq!(status, 200, "{body}");
    let before = validator_of(&headers);
    assert!(!body.contains(MODEL_B), "{body}");

    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");

    let (status, headers, body) = send(&app, "/site/models", None).await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        before,
        validator_of(&headers),
        "an offering edit changes the directory's validator"
    );
    assert!(body.contains(MODEL_B), "{body}");
    let (status, _headers, _body) = send(&app, "/site/models", Some(&before)).await;
    assert_eq!(status, 200, "the old validator is not reused");
}

#[tokio::test]
async fn directory_validator_tracks_display_name_author_and_limits_edits() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, headers, body) = send(&app, "/site/models", None).await;
    assert_eq!(status, 200, "{body}");
    let base = validator_of(&headers);
    let (status, _conditional, not_modified) = send(&app, "/site/models", Some(&base)).await;
    assert_eq!(status, 304, "{not_modified}");
    assert_eq!(not_modified, "", "a 304 carries no body");

    database
        .call(|connection| {
            connection.execute(
                "UPDATE models SET display_name = 'Renamed directory model' WHERE model_id = ?1",
                [MODEL_A],
            )?;
            Ok(())
        })
        .await
        .expect("the catalog display name updates");
    let (status, headers, body) = send(&app, "/site/models", None).await;
    assert_eq!(status, 200, "{body}");
    let renamed = validator_of(&headers);
    assert_ne!(
        base, renamed,
        "a display-name edit changes the directory validator"
    );
    assert!(body.contains("Renamed directory model"), "{body}");
    let (status, _headers, _body) = send(&app, "/site/models", Some(&base)).await;
    assert_eq!(status, 200, "the old validator is not reused");

    let mut authored = public_config();
    authored
        .public_stats
        .model_authors
        .insert(MODEL_A.to_owned(), "Author Studio".to_owned());
    let authored_app = build_router(app_state(authored, database.clone()).await);
    let (status, headers, body) = send(&authored_app, "/site/models", None).await;
    assert_eq!(status, 200, "{body}");
    let author_validator = validator_of(&headers);
    assert_ne!(
        renamed, author_validator,
        "an author map edit changes the directory validator"
    );
    assert!(body.contains("Author Studio"), "{body}");

    let mut relimited = public_config();
    relimited
        .providers
        .get_mut(PROVIDER)
        .expect("provider exists")
        .static_models
        .iter_mut()
        .find(|model| model.id == MODEL_A)
        .expect("model exists")
        .max_context_tokens = Some(2_000_000);
    let relimited_app = build_router(app_state(relimited, database).await);
    let (status, headers, _body) = send(&relimited_app, "/site/models", None).await;
    assert_eq!(status, 200);
    assert_ne!(
        renamed,
        validator_of(&headers),
        "a limits edit changes the directory validator"
    );
}

#[tokio::test]
async fn a_catalog_change_changes_the_model_page_validator() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, headers, body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{body}");
    let before = validator_of(&headers);

    database
        .call(|connection| {
            connection.execute(
                "UPDATE models SET display_name = 'Renamed model' WHERE model_id = ?1",
                [MODEL_A],
            )?;
            Ok(())
        })
        .await
        .expect("the catalog row updates");

    let (status, headers, body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        before,
        validator_of(&headers),
        "a catalog edit changes the model page's validator"
    );
    assert!(body.contains("Renamed model"), "{body}");
}

#[tokio::test]
async fn a_tariff_change_changes_the_model_page_validator() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    insert_tariff(&database, 1, 3000000).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, headers, body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{body}");
    let before = validator_of(&headers);

    insert_tariff(&database, 2, 5000000).await;

    let (status, headers, body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        before,
        validator_of(&headers),
        "a tariff edit changes the model page's validator"
    );
    assert!(
        !body.is_empty(),
        "the page still renders its facts after the edit"
    );
}

#[tokio::test]
async fn same_value_operator_metadata_override_changes_the_model_validator() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state_with_routing_policy(public_config(), database.clone()).await);

    let (status, headers, body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{body}");
    let before = validator_of(&headers);
    let name_before = fact_row(&body, "Name");
    assert!(name_before.contains("<td>model-a</td>"), "{name_before}");
    assert!(
        name_before.contains("The upstream catalog"),
        "the catalog value starts in the upstream-catalog class: {name_before}"
    );
    assert!(
        !name_before.contains("The operator&#x27;s declaration"),
        "{name_before}"
    );

    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO model_metadata_override(model_id, provider_id, display_name) \
                 VALUES (?1, NULL, ?2)",
                params![MODEL_A, MODEL_A],
            )?;
            Ok(())
        })
        .await
        .expect("the operator metadata override inserts");

    let (status, headers, body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{body}");
    let after = validator_of(&headers);
    assert_ne!(
        before, after,
        "a provenance-only override changes the model-page validator"
    );
    let name_after = fact_row(&body, "Name");
    assert!(name_after.contains("<td>model-a</td>"), "{name_after}");
    assert!(
        name_after.contains("The operator&#x27;s declaration"),
        "the same value now declares operator provenance: {name_after}"
    );
    let (status, _conditional, _not_modified) =
        send(&app, "/site/models/model-a", Some(&before)).await;
    assert_eq!(status, 200, "the old validator is not reused");
}

#[tokio::test]
async fn hiding_benchmark_sources_without_rows_changes_model_and_comparison_validators() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    for model_id in [MODEL_A, MODEL_B] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let app = build_router(app_state(public_config(), database.clone()).await);

    let (status, model_headers, model_body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{model_body}");
    let model_before = validator_of(&model_headers);
    assert!(
        model_body.contains("No third-party benchmark score is published for this model."),
        "{model_body}"
    );
    let (status, comparison_headers, comparison_body) =
        send(&app, "/site/models/compare", None).await;
    assert_eq!(status, 200, "{comparison_body}");
    let comparison_before = validator_of(&comparison_headers);
    assert!(
        comparison_body
            .contains("No third-party benchmark score is published for the compared models."),
        "{comparison_body}"
    );

    hide_benchmark_sources(&database, MODEL_A).await;

    let (status, model_headers, model_body) = send(&app, "/site/models/model-a", None).await;
    assert_eq!(status, 200, "{model_body}");
    let model_after = validator_of(&model_headers);
    assert_ne!(
        model_before, model_after,
        "a row-less hidden benchmark group changes the model-page validator"
    );
    assert!(
        model_body.contains("Benchmark sources are hidden by the operator."),
        "{model_body}"
    );
    let (status, _conditional, _not_modified) =
        send(&app, "/site/models/model-a", Some(&model_before)).await;
    assert_eq!(status, 200, "the old model validator is not reused");

    let (status, comparison_headers, comparison_body) =
        send(&app, "/site/models/compare", None).await;
    assert_eq!(status, 200, "{comparison_body}");
    let comparison_after = validator_of(&comparison_headers);
    assert_ne!(
        comparison_before, comparison_after,
        "a row-less hidden benchmark group changes the comparison validator"
    );
    assert!(
        comparison_body.contains("Benchmark sources are hidden by the operator for model-a."),
        "{comparison_body}"
    );
    let (status, _conditional, _not_modified) =
        send(&app, "/site/models/compare", Some(&comparison_before)).await;
    assert_eq!(status, 200, "the old comparison validator is not reused");
}

#[tokio::test]
async fn the_comparison_pair_is_part_of_the_validator_and_answers_304() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    for model_id in [MODEL_A, MODEL_B] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let app = build_router(app_state(public_config(), database).await);

    let (status, headers, body) = send(&app, "/site/models/compare", None).await;
    assert_eq!(status, 200, "{body}");
    let default_pair = validator_of(&headers);
    let (status, conditional, not_modified) =
        send(&app, "/site/models/compare", Some(&default_pair)).await;
    assert_eq!(status, 304, "{not_modified}");
    assert_eq!(not_modified, "", "a 304 carries no body");
    assert_eq!(
        response_header(&conditional, "etag"),
        Some(default_pair.as_str())
    );

    let (status, headers, body) = send(
        &app,
        "/site/models/compare?model_a=model-b&model_b=model-a",
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        default_pair,
        validator_of(&headers),
        "the canonical pair is part of the validator"
    );
}

#[tokio::test]
async fn a_comparison_offering_change_changes_the_validator() {
    const MODEL_C: &str = "model-c";
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B, MODEL_C]).await;
    let mut config = public_config();
    config
        .providers
        .get_mut(PROVIDER)
        .expect("provider exists")
        .static_models
        .push(ProviderStaticModelConfig {
            id: MODEL_C.to_owned(),
            display_name: Some("Model C".to_owned()),
            protocol: Some("openai".to_owned()),
            max_context_tokens: Some(131_072),
            max_output_tokens: Some(16_000),
            ..ProviderStaticModelConfig::default()
        });
    for model_id in [MODEL_A, MODEL_B] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let app = build_router(app_state(config, database.clone()).await);
    let (status, headers, body) = send(&app, "/site/models/compare", None).await;
    assert_eq!(status, 200, "{body}");
    let before = validator_of(&headers);
    assert!(!body.contains(MODEL_C), "{body}");

    public_offering::add_model(&database, "operator", MODEL_C)
        .await
        .expect("the offering accepts a known model");

    let (status, headers, body) = send(&app, "/site/models/compare", None).await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        before,
        validator_of(&headers),
        "an offering membership edit changes the comparison validator"
    );
    assert!(
        body.contains(&format!(r#"value="{MODEL_C}""#)),
        "the new published model renders as an option: {body}"
    );
    let (status, _conditional, _body) = send(&app, "/site/models/compare", Some(&before)).await;
    assert_eq!(status, 200, "the old comparison validator is not reused");
}

#[tokio::test]
async fn the_directory_and_the_comparison_lead_with_a_display_title() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(r#"<h1 class="site-display">Models</h1>"#),
        "{body}"
    );

    let (status, body) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(r#"<h1 class="site-display">Model comparison</h1>"#),
        "{body}"
    );
    assert!(
        body.contains(r#"class="site-table-wrap site-facts site-compare-facts""#),
        "{body}"
    );
}

#[tokio::test]
async fn the_statistics_chart_labels_published_models_and_keeps_unpublished_identifiers() {
    const UNLISTED: &str = "m064-unlisted";
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B, UNLISTED]).await;
    database
        .call(|connection| {
            connection.execute(
                "UPDATE models SET display_name = 'Northstar Sonnet' WHERE model_id = ?1",
                params![MODEL_A],
            )?;
            connection.execute(
                "UPDATE models SET display_name = NULL WHERE model_id = ?1",
                params![MODEL_B],
            )?;
            connection.execute(
                "UPDATE models SET display_name = 'Hidden Label' WHERE model_id = ?1",
                params![UNLISTED],
            )?;
            Ok(())
        })
        .await
        .expect("the model labels update");
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    public_offering::add_model(&database, "operator", MODEL_B)
        .await
        .expect("the offering accepts a known model");
    publish_statistics(&database).await;
    insert_daily_traffic(&database, MODEL_A, &[("-2 days", 400, 1_200, 340)]).await;
    insert_daily_traffic(&database, MODEL_B, &[("-2 days", 100, 400, 100)]).await;
    insert_daily_traffic(&database, UNLISTED, &[("-2 days", 50, 200, 50)]).await;
    database
        .call(|connection| {
            connection.execute(
                "UPDATE usage_rollups SET error_count = 1 WHERE model_id = ?1",
                params![MODEL_A],
            )?;
            Ok(())
        })
        .await
        .expect("the error count sets");
    let app = build_router(app_state(public_config(), database).await);

    let (status, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    // Every metric panel resolves the published display name in its aligned
    // table headers and legend, and falls back to the identifier for a
    // published model without a name and for a non-published identifier.
    for (segment, label) in [(0, "Northstar Sonnet"), (1, MODEL_B), (2, UNLISTED)] {
        let header = format!(r#"<th scope="col" class="site-aligned-col-{segment}">{label}</th>"#);
        assert_eq!(
            body.matches(&header).count(),
            4,
            "the four aligned tables name {label} in column {segment}: {body}"
        );
        let legend = format!(r#"<span class="site-legend-name">{label}</span>"#);
        assert_eq!(
            body.matches(&legend).count(),
            4,
            "the four chart legends name {label}: {body}"
        );
    }
    // The tooltip and the spoken bucket description repeat the same
    // display names and figures as the aligned table.
    assert!(
        body.contains(">Northstar Sonnet 400</text>")
            && body.contains(">model-b 100</text>")
            && body.contains(">m064-unlisted 50</text>"),
        "the request tooltip resolves the names: {body}"
    );
    assert!(
        body.contains("requests; Northstar Sonnet 400; model-b 100; m064-unlisted 50"),
        "the spoken bucket description resolves the names: {body}"
    );
    assert!(
        !body.contains("Hidden Label"),
        "a non-published identifier never exposes a catalog display name: {body}"
    );
}

/// Set one stored operator display name directly, so a precedence tier can be
/// staged independently of the other tiers.
async fn set_stored_display_name(database: &Database, model_id: &str, display_name: &str) {
    let model_id = model_id.to_owned();
    let display_name = display_name.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO model_info_overrides (model_id, display_name) VALUES (?1, ?2)
                 ON CONFLICT(model_id) DO UPDATE SET display_name = excluded.display_name",
                params![model_id, display_name],
            )?;
            Ok(())
        })
        .await
        .expect("the stored display name writes");
}

async fn set_catalog_display_name(database: &Database, model_id: &str, display_name: &str) {
    let model_id = model_id.to_owned();
    let display_name = display_name.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE models SET display_name = ?1 WHERE model_id = ?2",
                params![display_name, model_id],
            )?;
            Ok(())
        })
        .await
        .expect("the catalog display name updates");
}

#[tokio::test]
async fn operator_display_name_precedence_reaches_directory_model_comparison_and_pricing() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    set_catalog_display_name(&database, MODEL_A, "Catalog A").await;
    for model_id in [MODEL_A, MODEL_B] {
        public_offering::add_model(&database, "operator", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    insert_probe_plan_rows(&database).await;

    // The catalog name stays an upstream-catalog fact when no operator tier
    // supplies a name.
    let catalog_app = build_router(app_state(public_config(), database.clone()).await);
    let (status, body) = get(&catalog_app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let name_row = fact_row(&body, "Name");
    assert!(name_row.contains("<td>Catalog A</td>"), "{name_row}");
    assert!(
        name_row.contains("The upstream catalog"),
        "the catalog name is an upstream catalog fact: {name_row}"
    );
    assert!(
        !name_row.contains("The operator&#x27;s declaration"),
        "{name_row}"
    );
    drop(catalog_app);

    // A configured model-info override beats the catalog row and carries the
    // existing operator-declaration class on the model page and directory.
    let mut configured = public_config();
    configured.model_info.overrides.insert(
        MODEL_A.to_owned(),
        ModelInfoOverrideConfig {
            display_name: Some("Configured A".to_owned()),
            ..ModelInfoOverrideConfig::default()
        },
    );
    let app = build_router(app_state_with_routing_policy(configured, database.clone()).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let name_row = fact_row(&body, "Name");
    assert!(name_row.contains("<td>Configured A</td>"), "{name_row}");
    assert!(
        name_row.contains("The operator&#x27;s declaration"),
        "{name_row}"
    );
    let (status, directory) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{directory}");
    assert!(directory.contains("Configured A"), "{directory}");
    assert!(!directory.contains("Catalog A"), "{directory}");

    // The stored model-info override wins over the configured override, and
    // the public write path is the same service the console and CLI use.
    eggpool::operations::model_info_facts::set_facts(
        &database,
        "operator",
        MODEL_A,
        &eggpool::operations::model_info_facts::ModelFactsUpdate {
            display_name: Some("Stored A".to_owned()),
            ..Default::default()
        },
    )
    .await
    .expect("the operator display name stores");

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let name_row = fact_row(&body, "Name");
    assert!(name_row.contains("<td>Stored A</td>"), "{name_row}");
    assert!(
        name_row.contains("The operator&#x27;s declaration"),
        "{name_row}"
    );

    // The routing-policy metadata overlay wins over the stored override and
    // reaches the directory, comparison labels, and pricing rate label.
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO model_metadata_override(model_id, provider_id, display_name) \
                 VALUES (?1, NULL, ?2)",
                params![MODEL_A, "Overlay A"],
            )?;
            Ok(())
        })
        .await
        .expect("the routing-policy metadata overlay inserts");

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let name_row = fact_row(&body, "Name");
    assert!(name_row.contains("<td>Overlay A</td>"), "{name_row}");
    assert!(
        name_row.contains("The operator&#x27;s declaration"),
        "{name_row}"
    );
    assert!(
        !name_row.contains("Stored A"),
        "the overlay wins over the stored name: {name_row}"
    );

    let (status, directory) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{directory}");
    assert!(directory.contains("Overlay A"), "{directory}");
    assert!(!directory.contains("Stored A"), "{directory}");

    let (status, comparison) = get(&app, "/site/models/compare").await;
    assert_eq!(status, 200, "{comparison}");
    assert!(
        comparison.contains(">Overlay A</option>"),
        "the comparison selector labels the operator name: {comparison}"
    );
    assert!(
        comparison.contains(r#"<th scope="col">Overlay A</th>"#),
        "the comparison fact table labels the operator name: {comparison}"
    );
    assert!(
        comparison.contains(r#"value="model-a""#),
        "the selector value stays the raw identifier: {comparison}"
    );

    let (status, pricing) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{pricing}");
    assert!(
        pricing.contains("Overlay A"),
        "the pricing rate table labels the operator name: {pricing}"
    );
    assert!(!pricing.contains("Stored A"), "{pricing}");
}

#[tokio::test]
async fn fact_sheet_shows_operator_and_catalog_limit_sources_and_escapes_names() {
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");

    // The static configuration's limits map to the operator source, while a
    // missing input limit stays unknown.
    let operator_app = build_router(app_state(public_config(), database.clone()).await);
    let (status, body) = get(&operator_app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let context = fact_row(&body, "Context");
    assert!(context.contains("<td>1M</td>"), "{context}");
    assert!(
        context.contains("The operator&#x27;s declaration"),
        "{context}"
    );
    assert!(
        context.contains(r#"<span class="site-note">Source: operator</span>"#),
        "the operator limit source is visible: {context}"
    );
    let input_limit = fact_row(&body, "Input limit");
    assert!(input_limit.contains("Unknown"), "{input_limit}");
    assert!(
        input_limit.contains(r#"<span class="site-note">Source: unknown</span>"#),
        "a missing source reads unknown and is visible: {input_limit}"
    );
    drop(operator_app);

    // A provider row parsed from catalog metadata maps to the catalog source;
    // the stored operator name is escaped once on the page and in its title.
    eggpool::operations::model_info_facts::set_facts(
        &database,
        "operator",
        MODEL_A,
        &eggpool::operations::model_info_facts::ModelFactsUpdate {
            display_name: Some("Ops <Team> & Co".to_owned()),
            ..Default::default()
        },
    )
    .await
    .expect("the operator display name stores");
    let config = public_config();
    let inference = build_inference_state_with_catalog(&database, &config, |_config, catalog| {
        let mut input = eggpool::catalog::ModelInput::new(MODEL_A);
        input.protocol = Some("openai".to_owned());
        input.resolution_status = eggpool::catalog::ProtocolResolutionStatus::Resolved;
        input.limits.context_tokens = Some(128_000);
        input.limits.context_source = "upstream_metadata".into();
        input.limits.output_tokens = Some(16_000);
        input.limits.output_source = "provider_catalog".into();
        catalog
            .update_from_account("test-account", PROVIDER, &[input], false, false)
            .expect("the catalog limit row updates");
    });
    let app =
        build_router(app_state_with_inference(config, database.clone(), Arc::new(inference)).await);

    let (status, body) = get(&app, "/site/models/model-a").await;
    assert_eq!(status, 200, "{body}");
    let name_row = fact_row(&body, "Name");
    assert!(
        name_row.contains("<td>Ops &lt;Team&gt; &amp; Co</td>"),
        "the operator name is escaped once: {name_row}"
    );
    assert!(
        !name_row.contains("Ops &amp;lt;"),
        "the operator name is not double escaped: {name_row}"
    );
    assert!(
        name_row.contains("The operator&#x27;s declaration"),
        "{name_row}"
    );
    assert!(
        body.contains("<h1 class=\"site-display\">Ops &lt;Team&gt; &amp; Co</h1>"),
        "the page head uses the escaped operator name: {body}"
    );
    assert!(
        body.contains("<title>Ops &lt;Team&gt; &amp; Co — model statistics</title>"),
        "the page title uses the escaped operator name: {body}"
    );
    assert!(
        !body.contains("<Team>"),
        "the raw HTML-like name never reaches the markup: {body}"
    );

    for (label, value) in [("Context", "128K"), ("Output", "16K")] {
        let row = fact_row(&body, label);
        assert!(row.contains(&format!("<td>{value}</td>")), "{row}");
        assert!(row.contains("The upstream catalog"), "{row}");
        assert!(
            row.contains(r#"<span class="site-note">Source: catalog</span>"#),
            "{label} renders its catalog source: {row}"
        );
    }
}

#[tokio::test]
async fn an_unpublished_models_operator_name_is_not_reflected() {
    const STORED_NAME: &str = "Hidden Stored Name";
    const CONFIGURED_NAME: &str = "Hidden Configured Name";
    let (_directory, database) = database().await;
    insert_catalog_rows(&database, &[MODEL_A, MODEL_B]).await;
    public_offering::add_model(&database, "operator", MODEL_A)
        .await
        .expect("the offering accepts a known model");
    set_stored_display_name(&database, MODEL_B, STORED_NAME).await;
    let mut config = public_config();
    config.model_info.overrides.insert(
        MODEL_B.to_owned(),
        ModelInfoOverrideConfig {
            display_name: Some(CONFIGURED_NAME.to_owned()),
            ..ModelInfoOverrideConfig::default()
        },
    );
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO billing_tariff_revisions(
                    revision, provider_id, model_id, input_price, output_price,
                    cache_read_price, cache_write_price, free, created_at)
                 VALUES (1, 'vendor', ?1, 1000000, 2000000, 0, 0, 0, CURRENT_TIMESTAMP)",
                [MODEL_B],
            )?;
            Ok(())
        })
        .await
        .expect("the unpublished model's tariff row inserts");
    let app = build_router(app_state(config, database.clone()).await);

    let (status, missing) = get(&app, "/site/models/model-b").await;
    assert_eq!(status, 404, "{missing}");
    assert!(!missing.contains(MODEL_B), "{missing}");
    assert!(!missing.contains(STORED_NAME), "{missing}");
    assert!(!missing.contains(CONFIGURED_NAME), "{missing}");

    let (status, directory) = get(&app, "/site/models").await;
    assert_eq!(status, 200, "{directory}");
    assert!(!directory.contains(STORED_NAME), "{directory}");
    assert!(!directory.contains(CONFIGURED_NAME), "{directory}");

    let (status, pricing) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{pricing}");
    assert!(
        pricing.contains(">model-b<"),
        "an unpublished model keeps its identifier as its pricing label: {pricing}"
    );
    assert!(!pricing.contains(STORED_NAME), "{pricing}");
    assert!(!pricing.contains(CONFIGURED_NAME), "{pricing}");
}
