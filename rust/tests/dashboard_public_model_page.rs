//! The console's model-detail page on an instance that still serves the
//! public read-only dashboard.
//!
//! A legacy instance answers dashboard pages without a browser session, and
//! the model-detail page is one of those pages: `requires_auth` treats
//! `/models/*` as a dashboard page the public mode covers. The handler
//! therefore reads the session optionally, because the only fact the session
//! decides is whether the operator's own facts form is offered. Extracting it
//! mandatorily answered `500 Missing request extension` on exactly the
//! requests that mode allows, so these tests pin the public, the anonymous
//! private, and the key-bearing private request.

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
    quota::QuotaEstimator,
    routing::{EligibilityPolicy, RoutingRouter},
    runtime_lifecycle::{RuntimeGeneration, RuntimeManager},
    server::{AppState, build_router},
    wire::WireRuntime,
};
use tempfile::tempdir;
use tower::ServiceExt;

/// The console with the read-only dashboard on or off.
fn config(public: bool) -> Config {
    let mut config = Config::default();
    config.dashboard.enabled = true;
    config.dashboard.public = public;
    config.server.api_key = Some("dashboard-model-page-key".into());
    config
}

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
        .expect("migrations run");
    (directory, database)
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

async fn app_state(config: Config, database: Database) -> AppState {
    let inference = inference_state(&database, &config);
    let branding =
        public_site::resolve(&config, config.deployment_profile()).expect("branding resolves");
    let clients = ProviderClientPool::from_config(&config).expect("client pool");
    let generation = RuntimeGeneration::from_inference(
        1,
        config.clone(),
        "dashboard-model-page-test".to_owned(),
        inference,
        clients,
        Arc::new(branding),
    );
    let manager = Arc::new(RuntimeManager::new(generation));
    AppState::from_runtime(config, database, manager)
}

async fn get(app: &axum::Router, path: &str) -> (u16, Vec<(String, String)>, String) {
    send(app, path, None).await
}

async fn send(
    app: &axum::Router,
    path: &str,
    bearer: Option<&str>,
) -> (u16, Vec<(String, String)>, String) {
    let mut builder = axum::http::Request::builder().uri(path);
    if let Some(token) = bearer {
        builder = builder.header("authorization", format!("Bearer {token}"));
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

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[tokio::test]
async fn a_public_dashboard_serves_the_model_page_without_a_session() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(config(true), database).await);
    let (status, headers, body) = get(&app, "/models/example-model").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        header(&headers, "content-type"),
        Some("text/html; charset=utf-8")
    );
    assert!(
        body.contains("example-model"),
        "the page names the model that was asked for"
    );
    assert!(
        !body.contains("Operator facts"),
        "a request without a session must be offered no operator form"
    );
}

#[tokio::test]
async fn a_public_dashboard_names_a_known_catalog_model_without_offering_the_operator_form() {
    let (_directory, database) = database().await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, provider_id, resolution_status) \
                 VALUES ('known-model', 'Known Model', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the catalog model inserts");
    let app = build_router(app_state(config(true), database).await);
    let (status, _headers, body) = get(&app, "/models/known-model").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("has not been materialized for this model yet"),
        "a known catalog model states it has no canonical row yet: {body}"
    );
    assert!(
        !body.contains("Model info not available."),
        "a known catalog model is not reported as unknown: {body}"
    );
    assert!(
        !body.contains("Operator facts"),
        "the public read-only dashboard offers no operator facts form: {body}"
    );
}

#[tokio::test]
async fn a_private_dashboard_refuses_the_model_page_without_the_key() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(config(false), database).await);
    let (status, _headers, _body) = get(&app, "/models/example-model").await;
    assert_eq!(status, 401);
    let (status, _headers, body) = send(
        &app,
        "/models/example-model",
        Some("dashboard-model-page-key"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        !body.contains("Operator facts"),
        "the shared key is not a session, so it is offered no operator form"
    );
}
