//! Public-deployment M005: the public site surface and operator branding.
//!
//! The public surface is mounted only under an operator-public deployment
//! profile and renders from the published generation's immutable branding
//! snapshot. These tests cover the mount gating, the unauthenticated path,
//! the payload contract, the operator-asset rules, the configuration
//! grammar, and the reload classification.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
};

use axum::body::Body;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::ModelCatalogCache,
    config_reload_policy::{ReloadDisposition, disposition_for, field_dispositions},
    coordinator::{
        AttemptBuilder, DurableFinalizer, FinalizationSupervisor, FiniteCoordinator,
        InferenceState, PublicationService, RetryPolicy, StreamingCoordinator, WireResolver,
        WireResolverConfig,
    },
    db::{Database, DatabaseConfig, MigrationRunner},
    deployment::DeploymentProfile,
    identity,
    providers::ProviderClientPool,
    public_site::{self, AssetRefusal},
    quota::QuotaEstimator,
    routing::{EligibilityPolicy, RoutingRouter},
    runtime_lifecycle::{RuntimeGeneration, RuntimeManager},
    server::{AppState, build_router},
    wire::WireRuntime,
};
use tempfile::tempdir;
use tower::ServiceExt;

const SENTINEL_SECRET: &str = "sentinel-operator-secret-value";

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
    config.public_site.tagline = "One gateway, many upstreams.".to_owned();
    config.public_site.intro = "A single endpoint in front of several upstreams.".to_owned();
    config.public_site.pricing_copy = "Ask the operator for the plans.".to_owned();
    config.public_site.primary_color = "#112233".to_owned();
    config.public_site.accent_color = "#445566".to_owned();
    config.public_site.terms_url = "https://example.test/terms".to_owned();
    config.public_site.privacy_url = "https://example.test/privacy".to_owned();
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
        "public-site-test".to_owned(),
        inference,
        clients,
        Arc::new(branding),
    );
    let manager = Arc::new(RuntimeManager::new(generation));
    AppState::from_runtime(config, database, manager)
}

async fn get(app: &axum::Router, path: &str) -> (u16, Vec<(String, String)>, String) {
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("router responds");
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
async fn a_closed_profile_serves_no_public_path() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let app = build_router(app_state(config, database).await);
    for path in [
        "/site",
        "/site/pricing",
        "/site/static/logo/00000000",
        "/site/static/favicon/00000000",
    ] {
        let (status, _headers, _body) = get(&app, path).await;
        assert_eq!(status, 404, "{path}");
    }
}

#[tokio::test]
async fn an_operator_public_profile_serves_the_landing_and_pricing_pages() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    for path in ["/site", "/site/pricing"] {
        let (status, headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            header(&headers, "content-type"),
            Some("text/html; charset=utf-8"),
            "{path}"
        );
        assert_eq!(
            header(&headers, "content-security-policy"),
            Some("frame-ancestors 'none'; base-uri 'none'; form-action 'self'"),
            "{path}"
        );
        assert!(header(&headers, "set-cookie").is_none(), "{path}");
        assert!(body.contains("Acme Gateway"), "{path}: {body}");
        assert!(body.contains("/login"), "{path}: {body}");
    }
    let (_status, _headers, pricing) = get(&app, "/site/pricing").await;
    assert!(
        pricing.contains("Ask the operator for the plans."),
        "{pricing}"
    );
}

#[tokio::test]
async fn the_public_page_carries_no_admin_data() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    let (_status, _headers, body) = get(&app, "/site").await;
    for forbidden in ["/api/stats", "/admin/", "/api/user-budget", SENTINEL_SECRET] {
        assert!(
            !body.contains(forbidden),
            "the public page carries {forbidden}"
        );
    }
}

#[tokio::test]
async fn the_public_page_is_unauthenticated_but_the_early_return_is_path_scoped() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M005 strong admin password")
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let app = build_router(app_state(public_config(), database).await);
    // Managed mode with no cookie: the public page must still be served,
    // which proves the early return happens before the access-state read.
    let (status, _headers, _body) = get(&app, "/site").await;
    assert_eq!(status, 200);
    // The early return is path-scoped: the admin surface is still refused.
    let (status, _headers, _body) = get(&app, "/").await;
    assert_ne!(status, 200);
}

#[tokio::test]
async fn operator_supplied_markup_is_escaped() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.public_site.brand_name = "<script>alert(1)</script>".to_owned();
    config.public_site.intro = "quote \" and <b>bold</b>".to_owned();
    let app = build_router(app_state(config, database).await);
    let (_status, _headers, body) = get(&app, "/site").await;
    assert!(!body.contains("<script>alert(1)</script>"), "{body}");
    assert!(body.contains("&lt;script&gt;"), "{body}");
    assert!(body.contains("&lt;b&gt;bold&lt;/b&gt;"), "{body}");
    assert!(body.contains("&quot;"), "{body}");
}

#[tokio::test]
async fn an_operator_asset_is_served_with_a_bounded_immutable_response() {
    let (directory, database) = database().await;
    let assets = directory.path().join("assets");
    fs::create_dir_all(&assets).expect("asset directory");
    fs::write(
        assets.join("logo.svg"),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    )
    .expect("logo written");
    let mut config = public_config();
    config.public_site.assets_dir = Some(assets.to_string_lossy().into_owned());
    let branding =
        public_site::resolve(&config, DeploymentProfile::PublicInvited).expect("branding resolves");
    let logo = branding.logo.as_ref().expect("the logo was applied");
    assert_eq!(logo.media_type, "image/svg+xml");
    assert_eq!(logo.digest.len(), 8);

    let app = build_router(app_state(config, database).await);
    let (status, headers, _body) = get(&app, &format!("/site/static/logo/{}", logo.digest)).await;
    assert_eq!(status, 200);
    assert_eq!(header(&headers, "content-type"), Some("image/svg+xml"));
    assert_eq!(
        header(&headers, "cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(header(&headers, "x-content-type-options"), Some("nosniff"));
    assert_eq!(
        header(&headers, "content-security-policy"),
        Some("default-src 'none'")
    );

    // A stale digest never serves bytes.
    let (status, _headers, _body) = get(&app, "/site/static/logo/stale0000").await;
    assert_eq!(status, 404);
    // A slot with no asset is a 404 too.
    let (status, _headers, _body) = get(&app, "/site/static/favicon/00000000").await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_closed_profile_resolves_without_touching_the_filesystem() {
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    config.public_site.assets_dir = Some("/nonexistent/operator/assets".to_owned());
    let branding =
        public_site::resolve(&config, DeploymentProfile::Local).expect("the default path resolves");
    assert!(branding.logo.is_none());
    assert!(branding.favicon.is_none());
    assert!(branding.diagnostics.is_empty());
    assert_eq!(branding.brand_name, "Acme Gateway");
}

#[tokio::test]
async fn an_unusable_asset_directory_fails_the_resolution() {
    let mut config = public_config();
    config.public_site.assets_dir = Some("/nonexistent/operator/assets".to_owned());
    let error = public_site::resolve(&config, DeploymentProfile::PublicInvited)
        .expect_err("an unreadable directory is refused");
    let message = error.to_string();
    assert!(message.contains("public site asset directory"), "{message}");
    assert!(!message.contains(SENTINEL_SECRET), "{message}");
}

#[tokio::test]
async fn a_malformed_asset_falls_back_to_the_embedded_default_with_one_diagnostic() {
    let (directory, _database) = database().await;
    let assets = directory.path().join("assets");
    fs::create_dir_all(&assets).expect("asset directory");
    // A refused extension.
    fs::write(assets.join("logo.txt"), b"not an image").expect("logo written");
    let mut config = public_config();
    config.public_site.assets_dir = Some(assets.to_string_lossy().into_owned());
    let branding = public_site::resolve(&config, DeploymentProfile::PublicInvited)
        .expect("the fallback resolves");
    assert!(branding.logo.is_none());
    assert_eq!(branding.diagnostics.len(), 1);
    assert!(
        branding.diagnostics[0].contains("logo"),
        "{:?}",
        branding.diagnostics
    );
    assert!(
        branding.diagnostics[0].contains("media type"),
        "{:?}",
        branding.diagnostics
    );
}

#[tokio::test]
async fn an_oversized_asset_falls_back_with_one_diagnostic() {
    let (directory, _database) = database().await;
    let assets = directory.path().join("assets");
    fs::create_dir_all(&assets).expect("asset directory");
    fs::write(assets.join("logo.svg"), vec![b'x'; 600 * 1024]).expect("logo written");
    let mut config = public_config();
    config.public_site.assets_dir = Some(assets.to_string_lossy().into_owned());
    let branding = public_site::resolve(&config, DeploymentProfile::PublicInvited)
        .expect("the fallback resolves");
    assert!(branding.logo.is_none());
    assert_eq!(branding.diagnostics.len(), 1);
    assert!(
        branding.diagnostics[0].contains("logo"),
        "{:?}",
        branding.diagnostics
    );
}

#[test]
fn an_asset_name_with_a_traversal_sequence_is_refused() {
    assert_eq!(
        public_site::classify_asset_name("logo", "../logo.png"),
        Err(AssetRefusal::PathTraversal)
    );
    assert_eq!(
        public_site::classify_asset_name("logo", "nested/logo.png"),
        Err(AssetRefusal::PathSeparator)
    );
    assert_eq!(
        public_site::classify_asset_name("logo", ".logo.png"),
        Err(AssetRefusal::HiddenName)
    );
    assert_eq!(
        public_site::classify_asset_name("logo", "logo.txt"),
        Err(AssetRefusal::UnsupportedMediaType)
    );
    assert_eq!(
        public_site::classify_asset_name("logo", "favicon.png"),
        Err(AssetRefusal::ForeignName)
    );
    assert_eq!(
        public_site::classify_asset_name("logo", "logo.png"),
        Ok("image/png")
    );
}

#[test]
fn the_public_site_configuration_is_validated_purely() {
    let mut config = Config::default();
    config.public_site.primary_color = "#1a2b3c".to_owned();
    config.public_site.accent_color = String::new();
    config.public_site.terms_url = "https://example.test/terms".to_owned();
    config.public_site.privacy_url = String::new();
    assert!(config.validate().is_ok());

    for bad in ["red", "#12345", "#gggggg", "#1234567"] {
        let mut config = Config::default();
        config.public_site.primary_color = bad.to_owned();
        let error = config.validate().expect_err("a bad color is rejected");
        assert!(
            error.to_string().contains("public_site.primary_color"),
            "{bad}"
        );
    }

    for bad in [
        "javascript:alert(1)",
        "terms",
        "/terms",
        "ftp://example.test/terms",
    ] {
        let mut config = Config::default();
        config.public_site.terms_url = bad.to_owned();
        let error = config.validate().expect_err("a bad url is rejected");
        assert!(error.to_string().contains("public_site.terms_url"), "{bad}");
    }

    let mut config = Config::default();
    config.public_site.brand_name = "x".repeat(121);
    let error = config
        .validate()
        .expect_err("an overlong brand name is rejected");
    assert!(
        error.to_string().contains("public_site.brand_name"),
        "{}",
        error
    );

    let mut config = Config::default();
    config.public_site.assets_dir = Some("   ".to_owned());
    let error = config
        .validate()
        .expect_err("an empty asset directory is rejected");
    assert!(
        error.to_string().contains("public_site.assets_dir"),
        "{}",
        error
    );
}

#[test]
fn every_public_site_leaf_is_restart_required() {
    for leaf in [
        "accent_color",
        "assets_dir",
        "brand_name",
        "intro",
        "primary_color",
        "pricing_copy",
        "privacy_url",
        "tagline",
        "terms_url",
    ] {
        assert_eq!(
            disposition_for(&format!("public_site.{leaf}")),
            ReloadDisposition::RestartRequired,
            "{leaf}"
        );
    }
    assert_eq!(field_dispositions().len(), 169);
    assert_eq!(
        disposition_for("dashboard.themes_dir"),
        ReloadDisposition::Live
    );
    assert_eq!(
        disposition_for("accounts.provider-a/account-a.enabled"),
        ReloadDisposition::Live
    );
}

#[test]
fn check_config_reports_the_public_site_mode() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("config.toml");
    fs::write(
        &path,
        "[deployment]\nprofile = \"local\"\n\n[server]\nhost = \"127.0.0.1\"\nport = 11300\n\n[database]\npath = \"usage.sqlite3\"\n",
    )
    .expect("config written");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    assert!(
        output.status.success(),
        "check-config failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Public site: disabled"), "{stdout}");
}

#[test]
fn the_public_site_snapshot_is_deterministic_and_digest_bound() {
    let config = public_config();
    let first = public_site::default_for(&config);
    let second = public_site::default_for(&config);
    assert_eq!(first.digest, second.digest);
    assert_eq!(first.digest.len(), 8);
    let mut other = public_config();
    other.public_site.brand_name = "Another Gateway".to_owned();
    assert_ne!(public_site::default_for(&other).digest, first.digest);
}
