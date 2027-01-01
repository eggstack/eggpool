//! Public deployment M042: bounded per-model and server-selected comparison pages.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::{body::Body, http::HeaderMap};
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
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

fn public_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.api_key = Some("m042-test-server-key-123456".into());
    config.dashboard.enabled = true;
    config.public_site.brand_name = "M042 Test Gateway".to_owned();
    config.registration.base_url = "https://gateway.example.test".to_owned();
    config
}

fn inference_state(
    database: &Database,
    config: &Config,
    model_ids: &[String],
) -> Arc<InferenceState> {
    let registry =
        AccountRegistry::from_config(config, &[], &CredentialStore::default()).expect("registry");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("m042-test-account", "m042-secret-provider");
    let inputs = model_ids
        .iter()
        .map(|model_id| {
            let mut input = ModelInput::new(model_id.clone());
            input.protocol = Some("openai".to_owned());
            input.protocol_source = Some("fixture".to_owned());
            input.resolution_status = ProtocolResolutionStatus::Resolved;
            input
        })
        .collect::<Vec<_>>();
    catalog
        .seed_from_account("m042-test-account", "m042-secret-provider", &inputs)
        .expect("catalog models seed");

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
            .expect("model-router registry"),
        Arc::new(eggpool::model_router::ModelRouterAffinity::default()),
        // The provider is a known one, so the routing owner can answer
        // the servable projection the offering is published against.
        BTreeSet::from(["m042-secret-provider".to_owned()]),
        10 * 1024 * 1024,
        router,
    ))
}

async fn app_state(config: Config, database: Database, model_ids: &[String]) -> AppState {
    let inference = inference_state(&database, &config, model_ids);
    let branding =
        public_site::resolve(&config, config.deployment_profile()).expect("branding resolves");
    let clients = ProviderClientPool::from_config(&config).expect("client pool");
    let generation = RuntimeGeneration::from_inference(
        1,
        config.clone(),
        "public-model-pages-test".to_owned(),
        inference,
        clients,
        Arc::new(branding),
    );
    AppState::from_runtime(config, database, Arc::new(RuntimeManager::new(generation)))
}

async fn request(app: &axum::Router, path: &str, host: Option<&str>) -> (u16, HeaderMap, String) {
    let mut builder = axum::http::Request::builder().uri(path);
    if let Some(host) = host {
        builder = builder.header("host", host);
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request builds"))
        .await
        .expect("router responds");
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body reads");
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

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

async fn insert_model_facts(database: &Database, model_ids: &[String]) {
    let model_ids = model_ids.to_vec();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('m042-secret-account', 'M042_PROBE_KEY', 'm042-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm042-secret-account'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            for (index, model_id) in model_ids.iter().enumerate() {
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES (?1, ?1, 'm042-secret-provider')",
                    params![model_id],
                )?;
                let requests = 500 - index as i64 * 10;
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens,
                        cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                        first_byte_ms_count)
                     VALUES (datetime('now', '-2 days'), 300, 'm042-secret-provider',
                        ?1, ?2, 'openai', 1, 'completed', ?3, 7, 1200, 300,
                        240, 80, 42000, 0, 0)",
                    params![model_id, account_id, requests],
                )?;
            }
            for model_id in model_ids.iter().take(2) {
                connection.execute(
                    "INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms)
                     VALUES (?1, ?2, 'completed', 120, 30, 42.0, 'm042-secret-provider',
                        datetime('now', '-1 hour'), 1, 12)",
                    params![account_id, model_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("model facts insert");
}

fn encode_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[tokio::test]
async fn model_pages_comparison_and_sitemap_obey_the_public_boundary() {
    let (_directory, database) = database().await;
    let mut model_ids = vec!["m042-probe alpha".to_owned(), "m042-probe-beta".to_owned()];
    model_ids.extend((2..30).map(|index| format!("m042-model-{index:02}")));
    insert_model_facts(&database, &model_ids).await;
    write_state(&database, "m042-test-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    // The published set is the operator's declaration intersected with the
    // models this instance can serve, so the page family is declared here
    // rather than derived from the traffic.
    for model_id in model_ids.iter().take(25) {
        eggpool::public_offering::add_model(&database, "m042-test-admin", model_id)
            .await
            .expect("the offering accepts a known model");
    }

    let app = build_router(app_state(public_config(), database.clone(), &model_ids).await);
    let alpha_path = format!("/site/models/{}", encode_segment(&model_ids[0]));
    let (status, headers, alpha) = request(&app, &alpha_path, Some("attacker.example")).await;
    assert_eq!(status, 200, "{alpha}");
    assert!(alpha.contains("m042-probe alpha"), "{alpha}");
    for window in ["Last 24 hours", "Last 7 days", "Last 30 days"] {
        assert!(alpha.contains(window), "the page labels {window}: {alpha}");
    }
    for definition in [
        "Cache reads divided by canonical prompt tokens: uncached input plus cache reads, where rows written before this convention keep their earlier input count so a mixed window understates the share for those rows.",
        "The median time to first token from requests in the trailing request-backed day.",
        "The model&#x27;s tokens in the published week compared with the same seven-day window one period earlier",
    ] {
        assert!(
            alpha.contains(definition),
            "the methodology defines {definition}: {alpha}"
        );
    }
    assert!(alpha.contains("https://gateway.example.test/site/models/m042-probe%20alpha"));
    assert!(!alpha.contains("attacker.example"));
    assert!(!alpha.contains("<script"));
    let csp = headers
        .get("content-security-policy")
        .expect("public HTML has its own CSP")
        .to_str()
        .expect("CSP is text");
    assert!(csp.contains("default-src 'none'"), "{csp}");
    assert!(csp.contains("style-src 'unsafe-inline'"), "{csp}");
    assert!(csp.contains("img-src 'self'"), "{csp}");
    for forbidden in [
        "m042-secret-account",
        "m042-secret-provider",
        "M042_PROBE_KEY",
    ] {
        assert!(
            !alpha.contains(forbidden),
            "the page must not publish {forbidden}"
        );
    }

    let (compare_status, _, compare) =
        request(&app, "/site/models/compare", Some("attacker.example")).await;
    let (query_status, _, query_compare) = request(
        &app,
        "/site/models/compare?first=not-the-top-model&second=also-not-the-top-model",
        Some("attacker.example"),
    )
    .await;
    assert_eq!(compare_status, 200, "{compare}");
    assert_eq!(query_status, 200, "{query_compare}");
    assert_eq!(compare, query_compare, "a query cannot select the pair");
    assert!(compare.contains(&model_ids[0]), "{compare}");
    assert!(compare.contains(&model_ids[1]), "{compare}");
    assert!(
        compare.contains(&format!("<th scope=\"col\">{}</th>", model_ids[0])),
        "the compared pair is named: {compare}"
    );
    assert!(
        compare.contains(&format!("<th scope=\"col\">{}</th>", model_ids[1])),
        "the compared pair is named: {compare}"
    );
    assert!(
        compare.contains(&model_ids[2]),
        "the control offers the published vocabulary: {compare}"
    );
    assert!(compare.contains("Combined totals for the selected models"));
    assert!(compare.contains("https://gateway.example.test/site/models/compare"));
    assert!(!compare.contains("attacker.example"));
    assert!(!compare.contains("<script"));

    let (first_unknown_status, _, first_unknown) =
        request(&app, "/site/models/m042-unknown-one", None).await;
    let (second_unknown_status, _, second_unknown) =
        request(&app, "/site/models/m042-unknown-two", None).await;
    assert_eq!(first_unknown_status, 404);
    assert_eq!(second_unknown_status, 404);
    assert_eq!(
        first_unknown, second_unknown,
        "unknown identifiers are uniform"
    );
    assert!(!first_unknown.contains("m042-unknown-one"));
    assert!(!first_unknown.contains("m042-unknown-two"));
    let (double_encoded_status, _, double_encoded) =
        request(&app, "/site/models/m042-probe%2520alpha", None).await;
    assert_eq!(double_encoded_status, 404);
    assert_eq!(
        double_encoded, first_unknown,
        "the model segment is decoded once"
    );

    let (sitemap_status, _, sitemap) = request(&app, "/site/sitemap.xml", None).await;
    assert_eq!(sitemap_status, 200, "{sitemap}");
    assert_eq!(
        sitemap
            .matches("https://gateway.example.test/site/models/")
            .count(),
        26,
        "the sitemap has at most 25 model URLs plus the fixed comparison"
    );
    for model_id in model_ids.iter().take(25) {
        let url = format!(
            "https://gateway.example.test/site/models/{}",
            encode_segment(model_id)
        );
        assert!(sitemap.contains(&url), "published model is listed: {url}");
    }
    let omitted = format!(
        "https://gateway.example.test/site/models/{}",
        encode_segment(&model_ids[25])
    );
    assert!(
        !sitemap.contains(&omitted),
        "the model set is bounded: {sitemap}"
    );
    assert!(sitemap.contains("https://gateway.example.test/site/models/compare"));

    let mut local_config = Config::default();
    local_config.deployment.profile = "local".to_owned();
    local_config.server.api_key = Some("m042-local-test-server-key".into());
    local_config.dashboard.enabled = true;
    let closed = build_router(app_state(local_config, database, &model_ids).await);
    for path in [alpha_path.as_str(), "/site/models/compare"] {
        let (closed_status, _, _) = request(&closed, path, None).await;
        assert_eq!(
            closed_status, 404,
            "the closed profile does not mount {path}"
        );
    }
}

#[tokio::test]
async fn operator_display_name_reaches_the_encoded_model_page_and_comparison() {
    let (_directory, database) = database().await;
    let model_ids = vec!["m042-probe alpha".to_owned(), "m042-probe-beta".to_owned()];
    insert_model_facts(&database, &model_ids).await;
    write_state(&database, "m042-test-admin", &stats_state())
        .await
        .expect("the stats switch is enabled");
    for model_id in &model_ids {
        eggpool::public_offering::add_model(&database, "m042-test-admin", model_id)
            .await
            .expect("the offering accepts a known model");
    }
    let stored_model = model_ids[0].clone();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO model_info_overrides(model_id, display_name) VALUES (?1, ?2)",
                params![stored_model, "Operator Alpha"],
            )?;
            Ok(())
        })
        .await
        .expect("the stored operator display name inserts");

    let app = build_router(app_state(public_config(), database.clone(), &model_ids).await);
    let alpha_path = format!("/site/models/{}", encode_segment(&model_ids[0]));
    let (status, _, alpha) = request(&app, &alpha_path, None).await;
    assert_eq!(status, 200, "{alpha}");
    assert!(
        alpha.contains(r#"<h1 class="site-display">Operator Alpha</h1>"#),
        "the encoded model page head uses the operator name: {alpha}"
    );
    assert!(
        alpha.contains(r#"<span class="site-crumb-current">m042-probe alpha</span>"#),
        "the page keeps the published identifier as the crumb: {alpha}"
    );
    assert!(
        alpha.contains("The operator&#x27;s declaration"),
        "the operator name is classed as the operator's declaration: {alpha}"
    );
    assert!(
        alpha.contains(r#"<span class="site-note">Source: unknown</span>"#),
        "the fact sheet renders existing provenance labels: {alpha}"
    );

    let (compare_status, _, compare) = request(&app, "/site/models/compare", None).await;
    assert_eq!(compare_status, 200, "{compare}");
    assert!(
        compare.contains(">Operator Alpha</option>"),
        "the comparison selector labels the operator name: {compare}"
    );
    assert!(
        compare.contains(r#"<th scope="col">Operator Alpha</th>"#),
        "the comparison fact table labels the operator name: {compare}"
    );
}
