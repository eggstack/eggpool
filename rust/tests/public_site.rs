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
    public_site_content::{
        MarkdownPageUpdate, PageUpdate, StateUpdate, set_plan_listed, write_markdown_page,
        write_page, write_state,
    },
    public_stats::PUBLIC_STATS_READ_LIMIT,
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
/// by default and names only the inline stylesheet and the instance's own
/// images. A browser therefore refuses to run a script on this surface even
/// if one were introduced by mistake.
const PUBLIC_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// The documentation paths, each of which must render unauthenticated.
const DOC_PATHS: [&str; 7] = [
    "/site/docs",
    "/site/docs/quickstart",
    "/site/docs/api",
    "/site/docs/clients",
    "/site/docs/models",
    "/site/docs/limits",
    "/site/docs/troubleshooting",
];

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
    send(app, path, None, None).await
}

/// The same request with a session cookie and a loopback peer, so a signed-in
/// operator or member can be observed at the front door. The peer is a
/// loopback address because a browser session over a plaintext transport from
/// anywhere else is refused.
async fn get_as_session(
    app: &axum::Router,
    path: &str,
    cookie: &str,
) -> (u16, Vec<(String, String)>, String) {
    send(
        app,
        path,
        Some(cookie),
        Some("127.0.0.1:40000".parse().expect("loopback peer")),
    )
    .await
}

async fn send(
    app: &axum::Router,
    path: &str,
    cookie: Option<&str>,
    peer: Option<std::net::SocketAddr>,
) -> (u16, Vec<(String, String)>, String) {
    let mut builder = axum::http::Request::builder().uri(path);
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    let mut request = builder.body(Body::empty()).expect("request builds");
    if let Some(peer) = peer {
        request
            .extensions_mut()
            .insert(eggserve_server::interop::ConnectionInfoExt(
                eggserve_primitives::connection_info::ConnectionInfo::new(
                    None,
                    Some(peer),
                    eggserve_primitives::connection_info::Scheme::Http,
                    None,
                ),
            ));
    }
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
        // The discovery documents describe a surface a closed profile does
        // not mount, so it advertises nothing.
        "/site/robots.txt",
        "/site/sitemap.xml",
        "/site/static/favicon/brand",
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
            Some(PUBLIC_CSP),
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
    // The early return is path-scoped: the console surface is still refused.
    let (status, _headers, _body) = get(&app, "/accounts").await;
    assert_ne!(status, 200);
}

#[tokio::test]
async fn the_front_door_serves_the_console_to_an_operator_and_the_site_to_a_visitor() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M016 strong admin password")
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let app = build_router(app_state(public_config(), database.clone()).await);

    // A visitor with no session is served the public site at the front door:
    // no sign-in handoff, no refusal, the same page the site serves.
    let (status, headers, body) = get(&app, "/").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        header(&headers, "content-type"),
        Some("text/html; charset=utf-8")
    );
    assert!(body.contains("Acme Gateway"), "{body}");
    assert!(body.contains(r#"class="site-nav""#), "{body}");
    assert!(!body.contains(r#"id="dashboard-content""#), "{body}");

    // A signed-in operator keeps the console at the same path.
    let session = eggpool::web_session::issue(&database, &admin.id)
        .await
        .unwrap();
    let cookie = format!("eggpool_session={}", session.session_token);
    let (status, _headers, body) = get_as_session(&app, "/", &cookie).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#"id="dashboard-content""#), "{body}");
    assert!(!body.contains("Acme Gateway"), "{body}");
}

#[tokio::test]
async fn a_member_session_reaches_the_public_front_door() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M016 strong admin password")
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let member = identity::create_member_without_profile(
        &database,
        &admin.id,
        "member",
        "M016 strong member temporary password",
    )
    .await
    .unwrap();
    // The temporary password is replaced so the member session is not held
    // at the password-change fence.
    identity::reset_password(&database, "member", "M016 strong member password")
        .await
        .unwrap();
    let app = build_router(app_state(public_config(), database.clone()).await);

    let session = eggpool::web_session::issue(&database, &member.id)
        .await
        .unwrap();
    let cookie = format!("eggpool_session={}", session.session_token);
    let (status, _headers, body) = get_as_session(&app, "/", &cookie).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("Acme Gateway"), "{body}");
    assert!(!body.contains(r#"id="dashboard-content""#), "{body}");

    // The member is still refused the console the front door also serves.
    let (status, _headers, _body) = get_as_session(&app, "/accounts", &cookie).await;
    assert_ne!(status, 200);
}

#[tokio::test]
async fn a_closed_profile_keeps_the_console_at_the_front_door() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M016 strong admin password")
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let app = build_router(app_state(config, database.clone()).await);

    // A closed profile has no public front door: the console keeps the apex
    // and an anonymous browser is handed to the sign-in page.
    let (status, headers, _body) = get(&app, "/").await;
    assert_eq!(status, 303, "{headers:?}");
    assert_eq!(header(&headers, "location"), Some("/login"));

    // The console is still there for a signed-in operator.
    let session = eggpool::web_session::issue(&database, &admin.id)
        .await
        .unwrap();
    let cookie = format!("eggpool_session={}", session.session_token);
    let (status, _headers, body) = get_as_session(&app, "/", &cookie).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#"id="dashboard-content""#), "{body}");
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
    assert_eq!(
        disposition_for("registration.invitations_enabled"),
        ReloadDisposition::RestartRequired
    );
    assert_eq!(field_dispositions().len(), 200);
    assert_eq!(
        disposition_for("public_stats.model_authors"),
        ReloadDisposition::Live
    );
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

// ---------------------------------------------------------------------------
// M015: console-editable public site content, the public stats disclosure, and
// the plan listing flag.
//
// These assertions are deliberately about DATA rather than about wording. A
// public page may phrase itself however the renderer likes; what must not
// change is which facts reach an anonymous reader. Each probe row therefore
// carries a distinctive sentinel for every fact, and each assertion says
// which side of the disclosure line that fact sits on: the model id and the
// aggregate token totals are published, while the provider id, the account
// name, the cost, the error text, and both request identities are not.
// ---------------------------------------------------------------------------

const PUBLIC_PAGE_PATHS: [&str; 8] = [
    "/site",
    "/site/stats",
    "/site/pricing",
    "/site/about",
    "/site/faq",
    "/site/terms",
    "/site/privacy",
    "/site/quickstart",
];

/// A sentinelled request row, with the parent rows its foreign keys require.
async fn insert_probe_request(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('m015-account-name', 'M015_PROBE_KEY', 'm015-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm015-account-name'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            connection.execute(
                "INSERT INTO models(model_id, display_name, provider_id)
                 VALUES ('m015-probe-model', 'M015 probe model', 'm015-secret-provider')",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm015-probe-model', 'error', 13571113, 24680246, 987654321,
                    42.5, 'm015-secret-provider', datetime('now', '-26 hours'), 1, 17,
                    'm015-secret-error-text', 'm015-secret-upstream-request',
                    'm015-secret-proxy-request')",
                params![account_id],
            )?;
            // The week rollup tracks this probe while its request row is
            // intentionally outside the fixed 24-hour day window.
            connection.execute(
                "INSERT INTO usage_rollups(
                    bucket_start, bucket_size_s, provider_id, model_id, account_id,
                    protocol, streamed, status, request_count, error_count,
                    input_tokens, output_tokens, cache_read_tokens,
                    cache_write_tokens, latency_ms_sum, first_byte_ms_sum,
                    first_byte_ms_count)
                 VALUES (datetime('now', '-2 days'), 300, 'm015-secret-provider',
                    'm015-probe-model', ?1, 'openai', 1, 'completed', 4, 1,
                    100, 200, 300, 50, 1000, 68, 4)",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("the probe request is inserted");
}

#[tokio::test]
async fn a_database_failure_still_renders_the_unavailable_note() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m024-admin", &update)
        .await
        .expect("the stats switch is enabled");
    database
        .call(|connection| {
            connection.execute_batch("DROP TABLE requests")?;
            Ok(())
        })
        .await
        .expect("the request table is removed to inject a database failure");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("Statistics are temporarily unavailable; figures are not shown."),
        "a genuine database failure still produces the unavailable note: {body}"
    );
    assert!(
        !body.contains("<h2>Last 7 days</h2>"),
        "the database failure does not render statistics: {body}"
    );
}

#[tokio::test]
async fn a_request_outside_the_day_window_populates_the_week_and_leaves_day_totals_zero() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m024-admin", &update)
        .await
        .expect("the stats switch is enabled");

    let app = build_router(app_state(public_config(), database).await);
    let (week_status, _headers, week_body) = get(&app, "/site/stats").await;
    assert_eq!(week_status, 200, "{week_body}");
    assert!(
        week_body.contains("By model, last 7 days") && week_body.contains("m015-probe-model"),
        "the default week publishes the probe model: {week_body}"
    );
    let week_totals = week_body
        .split("<h2>Traffic totals for the last 7 days</h2>")
        .nth(1)
        .and_then(|after_heading| after_heading.split("</section>").next())
        .expect("the week totals section renders");
    assert!(
        week_totals.contains("<dt>Requests</dt><dd>4</dd>")
            && week_totals.contains("<dt>Input tokens</dt><dd>100</dd>")
            && week_totals.contains("<dt>Output tokens</dt><dd>200</dd>"),
        "the week totals include the probe rollup: {week_totals}"
    );
    assert!(
        week_body.contains("Traffic by day"),
        "the week series chart renders: {week_body}"
    );
    assert!(
        week_body.contains(r#"<rect class="site-chart-seg-"#),
        "the week chart carries the rollup data: {week_body}"
    );

    let (day_status, _headers, day_body) = get(&app, "/site/stats?period=24h").await;
    assert_eq!(day_status, 200, "{day_body}");
    let day_metrics = day_body
        .split("<h2>Traffic totals for the last 24 hours</h2>")
        .nth(1)
        .and_then(|after_heading| after_heading.split("</section>").next())
        .expect("the selected day totals section renders");
    assert!(
        day_metrics.contains("<dt>Requests</dt><dd>0</dd>")
            && day_metrics.contains("<dt>Input tokens</dt><dd>0</dd>")
            && day_metrics.contains("<dt>Output tokens</dt><dd>0</dd>")
            && day_metrics.contains("<dt>Exact p50 time to first token (ms)</dt><dd>0</dd>")
            && day_metrics.contains("<dt>Exact p99 time to first token (ms)</dt><dd>0</dd>"),
        "the request outside the 24-hour window leaves day totals empty: {day_metrics}"
    );
    assert!(
        !day_body.contains("Statistics are temporarily unavailable"),
        "empty day totals are not a database failure: {day_body}"
    );
}

#[tokio::test]
async fn a_stats_page_renders_the_week_when_the_day_window_is_empty() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m024-admin", &update)
        .await
        .expect("the stats switch is enabled");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains(r#"<p class="site-summary">Over the trailing 7 days this instance served "#),
        "the week summary renders: {body}"
    );
    assert!(body.contains("Last 7 days"), "the week is labeled: {body}");
    assert!(
        body.contains("By model, last 7 days"),
        "the week rows render: {body}"
    );
    assert!(
        !body.contains("Statistics are temporarily unavailable"),
        "an empty day is not presented as an unavailable projection: {body}"
    );
}

async fn insert_probe_plan(database: &Database, id: &str, name: &str) {
    let id = id.to_owned();
    let name = name.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO commercial_plans(
                    id, name, description, price_microdollars, interval, version)
                 VALUES (?1, ?2, 'A plan the operator published', 1500000, 'month', 1)",
                params![id.as_str(), name.as_str()],
            )?;
            Ok(())
        })
        .await
        .expect("the probe plan is inserted");
}

/// A state write that changes nothing, so a test can set exactly one field.
fn empty_state() -> StateUpdate {
    StateUpdate {
        support_contact: None,
        stats_enabled: false,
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

#[tokio::test]
async fn a_closed_profile_serves_no_public_page() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let app = build_router(app_state(config, database).await);
    for path in PUBLIC_PAGE_PATHS {
        let (status, _headers, _body) = get(&app, path).await;
        assert_eq!(status, 404, "{path}");
    }
}

#[tokio::test]
async fn an_operator_public_profile_serves_every_public_page() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    for path in PUBLIC_PAGE_PATHS {
        let (status, headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            header(&headers, "content-type"),
            Some("text/html; charset=utf-8"),
            "{path}"
        );
        assert_eq!(
            header(&headers, "content-security-policy"),
            Some(PUBLIC_CSP),
            "{path}"
        );
        assert!(header(&headers, "set-cookie").is_none(), "{path}");
        for forbidden in ["/admin/", "/api/stats", "/api/user-budget", SENTINEL_SECRET] {
            assert!(!body.contains(forbidden), "{path} carries {forbidden}");
        }
    }
}

#[tokio::test]
async fn a_stored_page_edit_is_visible_on_the_next_public_request() {
    let (_directory, database) = database().await;
    write_page(
        &database,
        "m015-admin",
        &PageUpdate {
            slug: "about".to_owned(),
            title: "About this service".to_owned(),
            subtitle: "A stored subtitle".to_owned(),
            body: "A stored body the operator wrote.".to_owned(),
            enabled: true,
        },
    )
    .await
    .expect("the page writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/about").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("A stored subtitle"), "{body}");
    assert!(body.contains("A stored body the operator wrote."), "{body}");
}

#[tokio::test]
async fn a_stored_brand_override_is_visible_on_the_next_public_request() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.brand_name = Some("The Stored Brand".to_owned());
    write_state(&database, "m015-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("The Stored Brand"), "{body}");
    assert!(
        !body.contains("Acme Gateway"),
        "the stored override wins over the configured baseline: {body}"
    );
}

#[tokio::test]
async fn a_disabled_page_is_not_served() {
    let (_directory, database) = database().await;
    write_page(
        &database,
        "m015-admin",
        &PageUpdate {
            slug: "faq".to_owned(),
            title: "A stored question".to_owned(),
            subtitle: String::new(),
            body: String::new(),
            enabled: false,
        },
    )
    .await
    .expect("the page writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/faq").await;
    assert_eq!(status, 404, "{body}");
}

#[tokio::test]
async fn a_stored_body_is_escaped_in_the_rendered_page() {
    let (_directory, database) = database().await;
    write_page(
        &database,
        "m015-admin",
        &PageUpdate {
            slug: "about".to_owned(),
            title: "<script>alert(1)</script>".to_owned(),
            subtitle: "quote \" and <b>bold</b>".to_owned(),
            body: "<img src=x onerror=alert(2)>".to_owned(),
            enabled: true,
        },
    )
    .await
    .expect("the page writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/about").await;
    assert_eq!(status, 200);
    assert!(!body.contains("<script>alert(1)</script>"), "{body}");
    assert!(!body.contains("<img src=x onerror=alert(2)>"), "{body}");
    assert!(body.contains("&lt;script&gt;"), "{body}");
    assert!(
        body.contains("&lt;img src=x onerror=alert(2)&gt;"),
        "{body}"
    );
    assert!(body.contains("&quot;"), "{body}");
}

#[tokio::test]
async fn the_stats_page_publishes_nothing_while_the_switch_is_off() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        !body.contains("m015-probe-model"),
        "the switch is off, so no model reaches the page: {body}"
    );
    assert!(
        !body.contains("13571113") && !body.contains("24680246"),
        "the switch is off, so no token figure reaches the page: {body}"
    );
}

#[tokio::test]
async fn the_stats_page_publishes_the_model_and_no_operator_identifying_fact() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m015-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    // The selected week publishes the model and its aggregate counters. The
    // provider id is public only as an aggregate share, not as request detail.
    assert!(
        body.contains("m015-probe-model"),
        "the weekly model is public information: {body}"
    );
    assert!(
        body.contains("<dt>Input tokens</dt><dd>100</dd>")
            && body.contains("<dt>Output tokens</dt><dd>200</dd>"),
        "the rollup token totals are published: {body}"
    );
    let provider_shares = body
        .split("<h2>Provider share, the last 7 days</h2>")
        .nth(1)
        .and_then(|after_heading| after_heading.split("</section>").next())
        .expect("the provider-share section renders");
    assert!(
        provider_shares.contains(r#"<th scope="row">m015-secret-provider</th><td>4</td>"#)
            && provider_shares.contains(r#"<span class="site-share-value">100.0%</span>"#),
        "the provider id is published only as its aggregate share: {provider_shares}"
    );
    // Everything else the probe row carries is operator-identifying or
    // private, and none of it may reach an anonymous reader.
    for forbidden in [
        "m015-account-name",
        "m015-secret-error-text",
        "m015-secret-upstream-request",
        "m015-secret-proxy-request",
        "987654321",
        "13571113",
        "24680246",
        "M015_PROBE_KEY",
    ] {
        assert!(
            !body.contains(forbidden),
            "the public page discloses {forbidden}: {body}"
        );
    }
}

#[tokio::test]
async fn a_listed_plan_appears_publicly_and_an_unlisted_one_does_not() {
    let (_directory, database) = database().await;
    insert_probe_plan(&database, "m015-listed", "M015 Listed Plan").await;
    insert_probe_plan(&database, "m015-unlisted", "M015 Unlisted Plan").await;
    set_plan_listed(&database, "m015-admin", "m015-listed", true)
        .await
        .expect("the plan is listed");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("M015 Listed Plan"), "{body}");
    assert!(
        !body.contains("M015 Unlisted Plan"),
        "an unlisted plan is not published: {body}"
    );
}

#[tokio::test]
async fn the_pricing_page_publishes_the_plan_offer_and_the_active_rates() {
    let (_directory, database) = database().await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans(
                    id, name, description, price_microdollars, interval, version,
                    listed_publicly)
                 VALUES ('m021-plan', 'M021 Starter', 'A plan with an offer',
                    15000000, 'month', 1, 1)",
                [],
            )?;
            connection.execute(
                "INSERT INTO commercial_plan_limits(
                    plan_id, model_id, window, max_requests, max_tokens,
                    max_concurrent, enforcement)
                 VALUES ('m021-plan', 'm021-model', 'day', 100, 5000000, 4, 'hard')",
                [],
            )?;
            connection.execute(
                "INSERT INTO commercial_plan_limits(
                    plan_id, model_id, window, max_microdollars, enforcement)
                 VALUES ('m021-plan', NULL, 'month', 60000000, 'estimated')",
                [],
            )?;
            connection.execute(
                "INSERT INTO billing_tariff_revisions(
                    revision, provider_id, model_id, input_price, output_price,
                    cache_read_price, cache_write_price, free, created_at)
                 VALUES (1, 'm021-provider-a', 'm021-model', 3000000, 12000000,
                    300000, 3750000, 0, CURRENT_TIMESTAMP)",
                [],
            )?;
            connection.execute(
                "INSERT INTO billing_tariff_revisions(
                    revision, provider_id, model_id, input_price, output_price,
                    cache_read_price, cache_write_price, free, created_at)
                 VALUES (1, 'm021-provider-b', 'm021-model', 1000000, 20000000,
                    300000, 3750000, 0, CURRENT_TIMESTAMP)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the pricing fixture is inserted");

    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, _headers, body) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("M021 Starter"), "{body}");
    assert!(body.contains("site-plan-amount"), "{body}");
    assert!(body.contains("100 requests"), "{body}");
    assert!(body.contains("5,000,000 tokens"), "{body}");
    assert!(body.contains("4 concurrent requests"), "{body}");
    assert!(body.contains("a usage cap of 60"), "{body}");
    assert!(!body.contains("a usage cap of 60 USD"), "{body}");
    assert!(body.contains("per day"), "{body}");
    assert!(body.contains("Metered rates"), "{body}");
    assert!(body.contains("m021-model"), "{body}");
    assert!(body.contains("upper bound"), "{body}");
    assert!(
        body.contains(">20<"),
        "the highest provider output rate is published: {body}"
    );
    // The rate is provider-free and the offer is policy-free.
    for forbidden in [
        "m021-provider-a",
        "m021-provider-b",
        "enforcement",
        "estimated",
    ] {
        assert!(
            !body.contains(forbidden),
            "the pricing page discloses {forbidden}: {body}"
        );
    }

    database
        .call(|connection| {
            connection.execute(
                "UPDATE public_site_state SET currency_label = 'USD' WHERE singleton = 1",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the currency label is configured");
    let (status, _headers, body) = get(&app, "/site/pricing").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("a usage cap of 60 USD"), "{body}");
    assert!(
        body.contains(r#"<span class="site-plan-currency">USD</span>"#),
        "{body}"
    );
}

// ---------------------------------------------------------------------------
// The public stats cache and the public read budget are both process-wide, so
// every test in this binary that reads the public statistics uses the same
// probe fixture. Whichever test populates the cache first, the cached
// snapshot carries the same week model and empty day window, and no test can
// observe another test's request rows. Failed refreshes are not cached.
// ---------------------------------------------------------------------------

/// A second model and request, written after the first public read.
///
/// The cached snapshot cannot contain it, so a later read that still omits it
/// proves the page was served from the cache rather than from a fresh
/// aggregate over the request table.
async fn insert_late_probe_request(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models(model_id, display_name, provider_id)
                 VALUES ('m015-late-probe-model', 'M015 late probe model', 'm015-secret-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'm015-account-name'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cost_microdollars, upstream_latency_ms, provider_id, started_at,
                    streamed, first_byte_ms, error_message, upstream_request_id,
                    proxy_request_id)
                 VALUES (?1, 'm015-late-probe-model', 'error', 13571113, 24680246, 987654321,
                    42.5, 'm015-secret-provider', datetime('now', '-1 hour'), 1, 17,
                    'm015-secret-error-text', 'm015-secret-upstream-request',
                    'm015-late-secret-proxy-request')",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("the late probe request is inserted");
}

/// A request that carries a peer address, so the public read budget has a
/// bucket to count.
async fn get_from_peer(
    app: &axum::Router,
    path: &str,
    peer: std::net::SocketAddr,
) -> (u16, Vec<(String, String)>, String) {
    let mut request = axum::http::Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request builds");
    request
        .extensions_mut()
        .insert(eggserve_server::interop::ConnectionInfoExt(
            eggserve_primitives::connection_info::ConnectionInfo::new(
                None,
                Some(peer),
                eggserve_primitives::connection_info::Scheme::Http,
                None,
            ),
        ));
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

#[tokio::test]
async fn the_public_stats_read_is_served_from_the_cached_snapshot() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m015-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, _headers, first) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{first}");
    assert!(
        first.contains("m015-probe-model"),
        "the first read publishes the probe model: {first}"
    );

    // A row written after the first read is invisible while the cached
    // snapshot is live: the page is served from the cache, not from a fresh
    // aggregate over the request table. The two renders are byte-identical,
    // which is true only when the same cached snapshot answered both reads.
    insert_late_probe_request(&database).await;
    let (status, _headers, second) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{second}");
    assert!(
        !second.contains("m015-late-probe-model"),
        "the cached snapshot is served: {second}"
    );
    assert_eq!(
        first, second,
        "a live cache answers both reads with the same snapshot"
    );
}

#[tokio::test]
async fn the_public_stats_read_budget_refuses_a_peer_that_exhausts_its_window() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m015-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let peer: std::net::SocketAddr = "203.0.113.7:40000".parse().expect("a peer address");
    for index in 0..PUBLIC_STATS_READ_LIMIT {
        let (status, _headers, body) = get_from_peer(&app, "/site/stats", peer).await;
        assert_eq!(status, 200, "read {index} is admitted: {body}");
    }
    let (status, _headers, body) = get_from_peer(&app, "/site/stats", peer).await;
    assert_eq!(status, 429, "the exhausted peer is refused: {body}");
    assert!(
        !body.contains("m015-probe-model"),
        "a refused read publishes nothing: {body}"
    );
}

// ---------------------------------------------------------------------------
// The code-owned documentation section, the statistics chart, and the public
// content security policy.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_documentation_index_and_every_topic_render_unauthenticated() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, headers, index) = get(&app, "/site/docs").await;
    assert_eq!(status, 200, "{index}");
    assert_eq!(
        header(&headers, "content-security-policy"),
        Some(PUBLIC_CSP),
        "/site/docs"
    );
    // The index lists exactly the fixed topic vocabulary.
    for title in [
        "Endpoint quickstart",
        "API reference",
        "Client setup",
        "Models and routing",
        "Plans and limits",
        "Troubleshooting",
    ] {
        assert!(index.contains(title), "the index lists {title}: {index}");
    }
    for path in DOC_PATHS.iter().skip(1) {
        assert!(index.contains(path), "the index links {path}: {index}");
    }

    for path in DOC_PATHS.iter().skip(1) {
        let (status, headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            header(&headers, "content-security-policy"),
            Some(PUBLIC_CSP),
            "{path}"
        );
        assert!(body.contains("site-docs-body"), "{path}: {body}");
        assert!(body.contains("site-doc-section"), "{path}: {body}");
    }
}

#[tokio::test]
async fn documentation_facts_are_variant_scoped_to_documentation_pages() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, _headers, docs) = get(&app, "/site/docs/api").await;
    assert_eq!(status, 200, "{docs}");
    assert!(
        docs.contains(r#"<div class="site-table-wrap site-facts site-doc-facts"><table>"#),
        "documentation facts use the narrow-width variant: {docs}"
    );

    let (status, _headers, landing) = get(&app, "/site").await;
    assert_eq!(status, 200, "{landing}");
    assert!(
        landing.contains(r#"<div class="site-table-wrap site-facts"><table>"#),
        "the transparency table keeps its original facts class: {landing}"
    );
    assert!(
        !landing.contains(r#"class=\"site-table-wrap site-facts site-doc-facts\""#),
        "the landing transparency table does not receive the documentation variant"
    );
}

#[tokio::test]
async fn the_documentation_topics_describe_the_public_contract() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);

    let (_status, _headers, quickstart) = get(&app, "/site/docs/quickstart").await;
    assert!(
        quickstart.contains("/v1/chat/completions"),
        "the quickstart names the endpoint: {quickstart}"
    );
    assert!(
        quickstart.contains("x-api-key"),
        "the quickstart names the credential form: {quickstart}"
    );
    assert!(
        quickstart.contains("site-code"),
        "the quickstart renders its command verbatim: {quickstart}"
    );

    let (_status, _headers, api) = get(&app, "/site/docs/api").await;
    assert!(
        api.contains("/v1/responses"),
        "the api reference names the responses endpoint: {api}"
    );
    assert!(
        api.contains("429"),
        "the api reference explains a status code: {api}"
    );
}

#[tokio::test]
async fn a_closed_profile_serves_no_documentation_path() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let app = build_router(app_state(config, database).await);
    for path in DOC_PATHS {
        let (status, _headers, _body) = get(&app, path).await;
        assert_eq!(status, 404, "{path}");
    }
}

#[tokio::test]
async fn an_unknown_documentation_topic_is_not_a_public_path() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    // The vocabulary is fixed, so an unknown slug is not a public path. The
    // normal gate refuses it, and the refusal is indistinguishable from the
    // answer for any other path that does not exist: no public shell, no
    // branding, no documentation, and no public policy.
    let (status, headers, body) = get(&app, "/site/docs/unknown").await;
    assert_ne!(status, 200, "an unknown topic is never served");
    assert!(!body.contains("site-shell"), "no public shell: {body}");
    assert!(!body.contains("site-docs"), "no documentation: {body}");
    assert!(
        !headers
            .iter()
            .any(|(name, _)| name == "content-security-policy"),
        "an unmounted path carries no policy: {headers:?}"
    );
    // It answers exactly like another path that does not exist, so the
    // refusal reveals nothing about the instance or the vocabulary.
    let (other_status, _other_headers, other_body) = get(&app, "/site/unknown").await;
    assert_eq!(status, other_status, "the same answer as an unmounted path");
    assert_eq!(body, other_body, "the same body as an unmounted path");
}

#[tokio::test]
async fn an_unknown_documentation_topic_is_refused_at_the_gate_on_a_managed_instance() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database)
        .await
        .expect("the fresh state is marked");
    let (admin, _) =
        identity::bootstrap_admin(&database, "admin", "M017 strong admin password passphrase")
            .await
            .expect("the administrator bootstraps");
    identity::enable_managed(&database, &admin.id)
        .await
        .expect("the instance reaches managed access");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/docs/unknown").await;

    // The vocabulary is fixed, so an unknown slug is not a public path. On a
    // managed instance the gate refuses it before the router is reached, so
    // the visitor is never served a page.
    assert_ne!(status, 200, "an unknown topic is never served");
    assert!(!body.contains("site-shell"), "no public shell: {body}");
    assert!(!body.contains("site-docs"), "no documentation: {body}");
    assert_eq!(status, 401, "the managed gate refuses it: {body}");
    // It is the same refusal any other path that does not exist receives.
    let (other_status, _other_headers, other_body) = get(&app, "/site/unknown").await;
    assert_eq!(status, other_status, "the same answer as an unmounted path");
    assert_eq!(body, other_body, "the same body as an unmounted path");
}

#[tokio::test]
async fn the_stats_page_leads_with_a_display_title_and_a_freshness_stamp() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m024-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    // The reference guide dates its figures and gives the page a display
    // title; the statistics page does the same, and its sections sit beside
    // the title rather than inside a card that would nest them.
    assert!(body.contains(r#"<h1 class="site-display">"#), "{body}");
    assert!(body.contains(r#"class="site-page-lead""#), "{body}");
    assert!(body.contains("<time datetime="), "{body}");
    assert!(body.contains("site-freshness"), "{body}");
}

#[tokio::test]
async fn the_stats_page_publishes_the_summary_the_freshness_line_and_the_chart() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    let mut update = empty_state();
    update.stats_enabled = true;
    write_state(&database, "m017-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/stats").await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body.contains("site-summary"),
        "the summary is published: {body}"
    );
    assert!(
        body.contains("site-freshness"),
        "the freshness line is published: {body}"
    );
    assert!(
        body.contains("24 hours"),
        "the page states the window length: {body}"
    );
    // The page publishes two labelled windows and never blends them: the
    // rollup-backed week beside the request-backed day.
    assert!(body.contains("Last 7 days"), "the week is labelled: {body}");
    assert!(
        body.contains("Traffic by day"),
        "the week chart is published: {body}"
    );
    assert!(
        body.contains("Cache read share"),
        "the cache share is published: {body}"
    );
    // 300 cache-read tokens against 100 input tokens plus those reads.
    assert!(
        body.contains("75.0%"),
        "the cache share is the defined ratio: {body}"
    );
    assert!(
        body.contains("By model, last 7 days"),
        "the week leaderboard is published: {body}"
    );
    // The chart is server-rendered markup, not a script and not an asset.
    assert!(
        body.contains("<svg class=\"site-chart\""),
        "the chart is inline markup: {body}"
    );
    assert!(
        body.contains("site-chart-axis"),
        "the chart carries an hour axis: {body}"
    );
    assert!(
        body.contains("site-legend"),
        "the chart carries a legend: {body}"
    );
    assert!(
        body.contains("site-chart-seg-"),
        "the chart stacks the busiest models: {body}"
    );
}

#[tokio::test]
async fn no_public_page_carries_a_script_or_an_external_resource() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    for path in [
        "/site",
        "/site/stats",
        "/site/pricing",
        "/site/about",
        "/site/docs",
        "/site/docs/quickstart",
        "/site/docs/api",
        "/site/docs/clients",
        "/site/docs/models",
        "/site/docs/limits",
        "/site/docs/troubleshooting",
    ] {
        let (status, headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            header(&headers, "content-security-policy"),
            Some(PUBLIC_CSP),
            "{path}"
        );
        assert!(!body.contains("<script"), "{path} carries a script: {body}");
        assert!(
            !body.contains(" src=\"http"),
            "{path} loads an external resource: {body}"
        );
        assert!(
            !body.contains("rel=\"stylesheet\""),
            "{path} links an external stylesheet: {body}"
        );
        assert!(!body.contains("<iframe"), "{path} frames: {body}");
    }
}

/// WCAG AA for normal text on a public reading surface.
const PUBLIC_TEXT_CONTRAST_FLOOR: f64 = 4.5;

/// WCAG 1.4.11 for a boundary that carries meaning.
const PUBLIC_CONTROL_CONTRAST_FLOOR: f64 = 3.0;

/// The palette block the served page carries.
///
/// The page embeds the stylesheet's own defaults first and the theme's block
/// second, so the theme's block is the last `:root` in the document.
fn served_palette_block(body: &str) -> String {
    let index = body
        .rfind(":root{")
        .expect("the served page carries a palette block");
    body[index..].to_owned()
}

/// One declaration from the served palette block.
fn palette_variable(block: &str, name: &str) -> String {
    let prefix = format!("--{name}:");
    let start = block
        .find(&prefix)
        .unwrap_or_else(|| panic!("the palette declares {prefix}"))
        + prefix.len();
    let rest = &block[start..];
    let value_start = rest
        .find(|character: char| !character.is_whitespace())
        .unwrap_or(0);
    let rest = &rest[value_start..];
    let end = rest
        .find(';')
        .unwrap_or_else(|| panic!("the {name} declaration is terminated"));
    rest[..end].trim().to_owned()
}

/// The relative luminance of a six-digit hex colour (WCAG 2.x).
fn palette_luminance(color: &str) -> f64 {
    let trimmed = color.strip_prefix('#').unwrap_or(color);
    assert_eq!(trimmed.len(), 6, "{color} is not a six-digit hex colour");
    let channel = |value: u8| {
        let value = f64::from(value) / 255.0;
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let red = channel(u8::from_str_radix(&trimmed[0..2], 16).expect("red channel"));
    let green = channel(u8::from_str_radix(&trimmed[2..4], 16).expect("green channel"));
    let blue = channel(u8::from_str_radix(&trimmed[4..6], 16).expect("blue channel"));
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// The contrast ratio between two hex colours (WCAG 2.x).
fn palette_contrast(first: &str, second: &str) -> f64 {
    let first = palette_luminance(first);
    let second = palette_luminance(second);
    let (high, low) = if first > second {
        (first, second)
    } else {
        (second, first)
    };
    (high + 0.05) / (low + 0.05)
}

#[tokio::test]
async fn the_served_public_page_carries_a_readable_theme_palette() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    for path in ["/site", "/site/pricing", "/site/about"] {
        let (status, _headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        let block = served_palette_block(&body);
        let page = palette_variable(&block, "site-page");
        let surface = palette_variable(&block, "site-surface");
        let surface_alt = palette_variable(&block, "site-surface-2");
        let text = palette_variable(&block, "site-text");
        let muted = palette_variable(&block, "site-muted");
        let accent = palette_variable(&block, "site-accent");

        // The theme is the palette source, so the page declares the colour
        // scheme rather than deferring to the operating system.
        assert!(
            block.contains("color-scheme:"),
            "{path} declares the theme's colour scheme: {block}"
        );

        for (role, colour) in [
            ("text", text.as_str()),
            ("muted", muted.as_str()),
            ("accent", accent.as_str()),
        ] {
            for background in [&page, &surface, &surface_alt] {
                let ratio = palette_contrast(colour, background);
                assert!(
                    ratio >= PUBLIC_TEXT_CONTRAST_FLOOR,
                    "{path}: the {role} colour {colour} on {background} is {ratio:.2}:1"
                );
            }
        }

        // The text on a filled button reads against that button's fill.
        let primary = palette_variable(&block, "site-primary");
        let primary_text = palette_variable(&block, "site-primary-text");
        let ratio = palette_contrast(&primary_text, &primary);
        assert!(
            ratio >= PUBLIC_TEXT_CONTRAST_FLOOR,
            "{path}: the primary text {primary_text} on {primary} is {ratio:.2}:1"
        );

        // The control boundary carries meaning, so it clears the non-text
        // floor against the page.
        let control_border = palette_variable(&block, "site-border-strong");
        let ratio = palette_contrast(&control_border, &page);
        assert!(
            ratio >= PUBLIC_CONTROL_CONTRAST_FLOOR,
            "{path}: the control boundary {control_border} on {page} is {ratio:.2}:1"
        );
    }
}

#[tokio::test]
async fn a_readable_operator_branding_colour_wins_over_the_theme() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.public_site.primary_color = "#7cc4ff".to_owned();
    config.public_site.accent_color = "#ffd166".to_owned();
    let app = build_router(app_state(config, database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let block = served_palette_block(&body);
    assert_eq!(
        palette_variable(&block, "site-primary"),
        "#7cc4ff",
        "the operator's readable primary wins over the theme's: {block}"
    );
    assert_eq!(
        palette_variable(&block, "site-accent"),
        "#ffd166",
        "the operator's readable accent wins over the theme's: {block}"
    );
}

#[tokio::test]
async fn an_unreadable_operator_branding_colour_is_moved_rather_than_shipped() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.public_site.accent_color = "#112233".to_owned();
    let app = build_router(app_state(config, database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let block = served_palette_block(&body);
    let accent = palette_variable(&block, "site-accent");
    let page = palette_variable(&block, "site-page");
    assert_ne!(
        accent, "#112233",
        "an accent that would ship unreadable must be moved: {block}"
    );
    let ratio = palette_contrast(&accent, &page);
    assert!(
        ratio >= PUBLIC_TEXT_CONTRAST_FLOOR,
        "the moved accent {accent} on {page} is {ratio:.2}:1"
    );
}

/// The public site's theme is the operator's own stored fact, and its three
/// stored states are three different palettes.
#[tokio::test]
async fn the_three_stored_theme_states_render_three_palettes() {
    let (_first, default_database) = database().await;
    let app = build_router(app_state(public_config(), default_database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let default_page = palette_variable(&served_palette_block(&body), "site-page");

    let (_second, stored_database) = database().await;
    let mut update = empty_state();
    update.theme = Some("Nord".to_owned());
    write_state(&stored_database, "m020-admin", &update)
        .await
        .expect("the state writes");
    let app = build_router(app_state(public_config(), stored_database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let nord_page = palette_variable(&served_palette_block(&body), "site-page");
    assert_ne!(
        nord_page, default_page,
        "a bundled theme must not render the public default"
    );

    // The console match is a choice, and it renders the console's theme.
    let (_third, console_database) = database().await;
    let mut update = empty_state();
    update.theme = Some("console".to_owned());
    write_state(&console_database, "m020-admin", &update)
        .await
        .expect("the state writes");
    let mut config = public_config();
    config.dashboard.theme = "Nord".to_owned();
    let app = build_router(app_state(config, console_database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        palette_variable(&served_palette_block(&body), "site-page"),
        nord_page,
        "the console match renders the console theme's palette"
    );
}

/// A stored theme name that names nothing is normalised to the public
/// default rather than breaking the page, because a hand-edited row cannot be
/// allowed to take the public surface down or to serve a palette nobody
/// designed.
#[tokio::test]
async fn an_unknown_stored_theme_falls_back_to_the_public_default() {
    let (_clean_directory, clean_database) = database().await;
    let app = build_router(app_state(public_config(), clean_database).await);
    let (status, _headers, clean_body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{clean_body}");
    let default_page = palette_variable(&served_palette_block(&clean_body), "site-page");

    let (_directory, database) = database().await;
    database
        .call(|connection| {
            connection.execute(
                "UPDATE public_site_state SET theme = ?1 WHERE singleton = 1",
                ["not-a-bundled-theme"],
            )?;
            Ok(())
        })
        .await
        .expect("the theme is written");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        palette_variable(&served_palette_block(&body), "site-page"),
        default_page,
        "an unknown name normalises to the public default"
    );
}

/// The operator's stored colour roles win over the theme's projection.
#[tokio::test]
async fn a_stored_appearance_colour_wins_over_the_theme() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.page_color = Some("#101820".to_owned());
    update.text_color = Some("#f2f2f2".to_owned());
    update.surface_color = Some("#1b2530".to_owned());
    write_state(&database, "m019-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let block = served_palette_block(&body);
    assert_eq!(
        palette_variable(&block, "site-page"),
        "#101820",
        "the operator's canvas wins over the theme's: {block}"
    );
    assert_eq!(
        palette_variable(&block, "site-text"),
        "#f2f2f2",
        "the operator's text wins over the theme's: {block}"
    );
    assert_eq!(
        palette_variable(&block, "site-surface"),
        "#1b2530",
        "the operator's surface wins over the theme's: {block}"
    );
}

/// A stored colour that would ship unreadable is moved rather than served.
#[tokio::test]
async fn an_unreadable_stored_appearance_colour_is_moved_rather_than_shipped() {
    let (_directory, database) = database().await;
    let mut update = empty_state();
    update.page_color = Some("#ffffff".to_owned());
    update.surface_color = Some("#ffffff".to_owned());
    update.text_color = Some("#fffffe".to_owned());
    write_state(&database, "m019-admin", &update)
        .await
        .expect("the state writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let block = served_palette_block(&body);
    let text = palette_variable(&block, "site-text");
    assert_ne!(
        text, "#fffffe",
        "a text colour that cannot be read must be moved: {block}"
    );
    let page = palette_variable(&block, "site-page");
    let ratio = palette_contrast(&text, &page);
    assert!(
        ratio >= PUBLIC_TEXT_CONTRAST_FLOOR,
        "the moved text {text} on {page} is {ratio:.2}:1"
    );
}

/// The registration surface renders its body directly inside the page's
/// main element, not inside a card, so the themed control rules have to
/// reach that element rather than the card the marketing pages use.
#[tokio::test]
async fn the_registration_surface_shares_the_themed_control_rules() {
    let (_directory, database) = database().await;
    let mut config = public_config();
    config.registration.enabled = true;
    config.registration.base_url = "https://acme.test".to_owned();
    let app = build_router(app_state(config, database).await);
    let (status, _headers, body) = get(&app, "/site/register").await;
    assert_eq!(status, 200, "{body}");

    // The form is present, so the rules below are not vacuous.
    assert!(
        body.contains("<form method=\"post\" action=\"/site/register\">"),
        "the registration page serves its form: {body}"
    );
    assert!(
        body.contains("<main class=\"site-main\" id=\"main\">"),
        "the registration body renders inside the page's main element: {body}"
    );

    for selector in [
        ".site-main form p{",
        ".site-main label{",
        ".site-main input{",
        ".site-main button{",
        ".site-main .status{",
    ] {
        assert!(
            body.contains(selector),
            "the served stylesheet themes {selector}: {body}"
        );
    }
    for retired in [
        ".site-card form p{",
        ".site-card label{",
        ".site-card input{",
        ".site-card button{",
        ".site-card .status{",
    ] {
        assert!(
            !body.contains(retired),
            "the card-scoped rule {retired} does not reach the registration surface"
        );
    }
}

/// A configuration whose instance declared one public origin.
///
/// Registration stays closed on purpose: the origin is a separate fact, and
/// an instance that declared it gains every absolute artefact without
/// opening the registration surface.
fn public_config_with_origin() -> Config {
    let mut config = public_config();
    config.registration.base_url = "https://gateway.example.test".to_owned();
    config
}

/// The value of one attribute that follows a fixed prefix.
fn attribute_after(body: &str, prefix: &str) -> Option<String> {
    let start = body.find(prefix)? + prefix.len();
    let rest = &body[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

#[tokio::test]
async fn a_public_page_describes_itself_from_the_one_declared_origin() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config_with_origin(), database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let description = attribute_after(&body, r#"<meta name="description" content=""#)
        .expect("the page states a description");
    assert!(
        !description.trim().is_empty(),
        "the description is not empty: {body}"
    );
    // The page names itself, not the request that fetched it.
    assert_eq!(
        attribute_after(&body, r#"<link rel="canonical" href=""#).as_deref(),
        Some("https://gateway.example.test/site"),
        "{body}"
    );
    assert_eq!(
        attribute_after(&body, r#"<meta property="og:url" content=""#).as_deref(),
        Some("https://gateway.example.test/site"),
        "{body}"
    );
    assert!(
        body.contains(r#"<meta property="og:site_name" content="Acme Gateway">"#),
        "the social card names the instance: {body}"
    );
    assert!(
        body.contains(r#"<meta name="twitter:card" content="summary">"#),
        "the social card declares its shape: {body}"
    );
    // No operator icon is configured, so the code-owned fallback is linked
    // and it is same-origin, which is the only source the policy admits.
    assert_eq!(
        attribute_after(&body, r#"<link rel="icon" href=""#).as_deref(),
        Some("/site/static/favicon/brand"),
        "{body}"
    );

    // Documentation examples name the declared origin rather than a
    // stand-in, so a reader can copy one and run it.
    let (status, _headers, docs) = get(&app, "/site/docs/quickstart").await;
    assert_eq!(status, 200, "{docs}");
    assert!(
        docs.contains("https://gateway.example.test/v1/chat/completions"),
        "the quickstart names the declared origin: {docs}"
    );
    assert!(
        !docs.contains("{origin}"),
        "no unresolved stand-in survives: {docs}"
    );
    assert_eq!(
        attribute_after(&docs, r#"<link rel="canonical" href=""#).as_deref(),
        Some("https://gateway.example.test/site/docs/quickstart"),
        "{docs}"
    );
}

#[tokio::test]
async fn a_page_without_a_declared_origin_publishes_no_absolute_url() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    // The description needs no origin and is always stated.
    assert!(
        attribute_after(&body, r#"<meta name="description" content=""#)
            .is_some_and(|description| !description.trim().is_empty()),
        "the page states a description: {body}"
    );
    for absent in [r#"rel="canonical""#, "og:", "twitter:"] {
        assert!(
            !body.contains(absent),
            "the page publishes no {absent} without a declared origin: {body}"
        );
    }

    // The documentation keeps the visible stand-in rather than inventing a
    // host that belongs to nobody.
    let (status, _headers, docs) = get(&app, "/site/docs/quickstart").await;
    assert_eq!(status, 200, "{docs}");
    assert!(
        docs.contains("{origin}/v1/chat/completions"),
        "the quickstart keeps its stand-in: {docs}"
    );
    assert!(!docs.contains("gateway.example.test"), "{docs}");

    // A sitemap of relative URLs is invalid, so an instance with no origin
    // serves none, and robots advertises none.
    let (status, _headers, _body) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 404);
    let (status, _headers, robots) = get(&app, "/site/robots.txt").await;
    assert_eq!(status, 200, "{robots}");
    assert_eq!(
        robots, "User-agent: *\nAllow: /site\nDisallow: /\n",
        "{robots}"
    );
}

#[tokio::test]
async fn the_discovery_documents_name_only_what_the_instance_publishes() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config_with_origin(), database).await);

    let (status, headers, robots) = get(&app, "/site/robots.txt").await;
    assert_eq!(status, 200, "{robots}");
    assert_eq!(
        header(&headers, "content-type"),
        Some("text/plain; charset=utf-8")
    );
    // Each directive is its own line: a single line would leave a crawler
    // with one unparsable record and no policy at all.
    assert_eq!(
        robots,
        "User-agent: *\nAllow: /site\nDisallow: /\n\nSitemap: https://gateway.example.test/site/sitemap.xml\n",
        "{robots}"
    );
    // The console, the API, and the asset routes are excluded by the root
    // rather than named, so a future route is private by default.
    for absent in ["/admin", "/v1/", "/static/", "/login"] {
        assert!(!robots.contains(absent), "robots names {absent}: {robots}");
    }

    let (status, headers, sitemap) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{sitemap}");
    assert_eq!(
        header(&headers, "content-type"),
        Some("application/xml; charset=utf-8")
    );
    let locations: Vec<&str> = sitemap
        .split("<loc>")
        .skip(1)
        .filter_map(|rest| rest.split("</loc>").next())
        .collect();
    assert_eq!(
        locations,
        vec![
            "https://gateway.example.test/site",
            "https://gateway.example.test/site/stats",
            "https://gateway.example.test/site/pricing",
            "https://gateway.example.test/site/about",
            "https://gateway.example.test/site/faq",
            "https://gateway.example.test/site/terms",
            "https://gateway.example.test/site/privacy",
            "https://gateway.example.test/site/quickstart",
            "https://gateway.example.test/site/docs",
            "https://gateway.example.test/site/docs/quickstart",
            "https://gateway.example.test/site/docs/api",
            "https://gateway.example.test/site/docs/clients",
            "https://gateway.example.test/site/docs/models",
            "https://gateway.example.test/site/docs/limits",
            "https://gateway.example.test/site/docs/troubleshooting",
            "https://gateway.example.test/site/models",
        ],
        "{sitemap}"
    );
    // The operator's own legal documents live on another origin, so the
    // sitemap names this instance's page for them and never that origin.
    assert!(!sitemap.contains("https://example.test"), "{sitemap}");
    // Nothing the console or the API serves is advertised.
    for absent in ["/admin", "/v1/", "/login", "/api/"] {
        assert!(
            !sitemap.contains(absent),
            "the sitemap names {absent}: {sitemap}"
        );
    }
}

#[tokio::test]
async fn a_withdrawn_page_leaves_the_sitemap() {
    let (_directory, database) = database().await;
    write_page(
        &database,
        "m015-admin",
        &PageUpdate {
            slug: "faq".to_owned(),
            title: "A stored question".to_owned(),
            subtitle: String::new(),
            body: String::new(),
            enabled: false,
        },
    )
    .await
    .expect("the page writes");
    let app = build_router(app_state(public_config_with_origin(), database.clone()).await);
    let (status, _headers, sitemap) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{sitemap}");
    // The page is not served, so advertising it would invite a crawler to a
    // 404.
    assert!(!sitemap.contains("/site/faq"), "{sitemap}");
    // The rest of the vocabulary is untouched.
    assert!(sitemap.contains("/site/docs/models"), "{sitemap}");
}

/// An operator-authored Markdown page, as the console writes it.
fn markdown_page(slug: &str) -> MarkdownPageUpdate {
    MarkdownPageUpdate {
        slug: slug.to_owned(),
        title: "A migration guide".to_owned(),
        summary: "How to move to the new endpoint".to_owned(),
        body: "## Before you start\n\nRead the [quickstart](/site/docs/quickstart) first."
            .to_owned(),
        enabled: true,
        in_nav: true,
        nav_position: 5,
    }
}

#[tokio::test]
async fn an_enabled_operator_page_is_served_unauthenticated() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, "m028-admin", &markdown_page("migration-guide"))
        .await
        .expect("the page writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, headers, body) = get(&app, "/site/pages/migration-guide").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("A migration guide"), "{body}");
    assert!(body.contains("How to move to the new endpoint"), "{body}");
    // The body is parsed by the closed subset: a heading renders one level
    // below the page's own title, and a link renders as an anchor.
    assert!(
        body.contains("<h2 id=\"before-you-start\">Before you start</h2>"),
        "{body}"
    );
    assert!(
        body.contains("<a href=\"/site/docs/quickstart\">quickstart</a>"),
        "{body}"
    );
    // The operator asked for the page in the navigation, so the navigation
    // carries it and marks it as the page the reader is on.
    assert!(body.contains("aria-current=\"page\""), "{body}");
    assert_eq!(
        header(&headers, "content-security-policy"),
        Some(PUBLIC_CSP),
        "{headers:?}"
    );
}

#[tokio::test]
async fn a_withdrawn_operator_page_is_not_served() {
    let (_directory, database) = database().await;
    let mut page = markdown_page("internal-note");
    page.enabled = false;
    write_markdown_page(&database, "m028-admin", &page)
        .await
        .expect("the page writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/pages/internal-note").await;
    assert_eq!(status, 404, "{body}");
    assert!(!body.contains("A migration guide"), "{body}");
}

#[tokio::test]
async fn an_unknown_operator_page_answers_not_found() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/pages/no-such-page").await;
    assert_eq!(status, 404, "{body}");
    assert!(!body.contains("site-shell"), "{body}");
}

#[tokio::test]
async fn a_malformed_operator_page_path_is_not_a_public_path() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    // The namespace is bounded to one slug-shaped segment, so a path that
    // names no page is refused rather than answered.
    for path in [
        "/site/pages/",
        "/site/pages/a/b",
        "/site/pages/Bad",
        "/site/pages/under_score",
        "/site/pages/-lead",
    ] {
        let (status, _headers, body) = get(&app, path).await;
        assert_ne!(status, 200, "{path} is never served");
        assert!(!body.contains("site-shell"), "{path}: {body}");
    }
}

#[tokio::test]
async fn a_closed_profile_serves_no_operator_page() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, "m028-admin", &markdown_page("migration-guide"))
        .await
        .expect("the page writes");
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let app = build_router(app_state(config, database).await);
    let (status, _headers, body) = get(&app, "/site/pages/migration-guide").await;
    assert_eq!(status, 404, "{body}");
}

#[tokio::test]
async fn an_operator_page_body_carries_no_markup() {
    let (_directory, database) = database().await;
    let mut page = markdown_page("unsafe-page");
    page.body =
        "<script>alert(1)</script>\n\n[click](javascript:alert(1))\n\n![x](/site/static/logo/00000000)"
            .to_owned();
    write_markdown_page(&database, "m028-admin", &page)
        .await
        .expect("the page writes");

    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/pages/unsafe-page").await;
    assert_eq!(status, 200, "{body}");
    // Raw HTML is escaped rather than rendered, a refused URL renders as
    // text with no anchor, and the page carries no script at all.
    assert!(!body.contains("<script"), "{body}");
    assert!(!body.contains("javascript:"), "{body}");
    assert!(body.contains("&lt;script&gt;"), "{body}");
    assert!(body.contains("click"), "{body}");
}

#[tokio::test]
async fn an_enabled_operator_page_appears_in_the_footer_and_the_sitemap() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, "m028-admin", &markdown_page("migration-guide"))
        .await
        .expect("the page writes");
    let app = build_router(app_state(public_config_with_origin(), database).await);

    let (status, _headers, sitemap) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{sitemap}");
    assert!(
        sitemap.contains("https://gateway.example.test/site/pages/migration-guide"),
        "{sitemap}"
    );
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("/site/pages/migration-guide"), "{body}");
}

#[tokio::test]
async fn a_withdrawn_operator_page_leaves_the_footer_and_the_sitemap() {
    let (_directory, database) = database().await;
    let mut page = markdown_page("internal-note");
    page.enabled = false;
    write_markdown_page(&database, "m028-admin", &page)
        .await
        .expect("the page writes");
    let app = build_router(app_state(public_config_with_origin(), database).await);

    let (status, _headers, sitemap) = get(&app, "/site/sitemap.xml").await;
    assert_eq!(status, 200, "{sitemap}");
    assert!(!sitemap.contains("/site/pages/internal-note"), "{sitemap}");
    let (status, _headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("/site/pages/internal-note"), "{body}");
}

#[tokio::test]
async fn an_operator_page_never_appears_in_the_documentation_index() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, "m028-admin", &markdown_page("migration-guide"))
        .await
        .expect("the page writes");
    let app = build_router(app_state(public_config(), database).await);
    let (status, _headers, body) = get(&app, "/site/docs").await;
    assert_eq!(status, 200, "{body}");
    // The documentation index lists the code-owned topics. An operator page
    // is the operator's own content, so it is never one of them.
    assert!(
        !body.contains("<li><a href=\"/site/pages/migration-guide\">"),
        "{body}"
    );
}

#[tokio::test]
async fn the_fallback_icon_is_same_origin_and_carries_no_execution_context() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    let (status, headers, icon) = get(&app, "/site/static/favicon/brand").await;
    assert_eq!(status, 200, "{icon}");
    assert_eq!(header(&headers, "content-type"), Some("image/svg+xml"));
    assert_eq!(header(&headers, "x-content-type-options"), Some("nosniff"));
    assert!(icon.starts_with("<svg "), "{icon}");
    // The fallback is an icon, not a document: no script and no reference to
    // a source the policy would have to admit.
    for absent in ["<script", "href", "<image", "url("] {
        assert!(!icon.contains(absent), "the icon carries {absent}: {icon}");
    }
    // A digest that is neither the operator's nor the fallback is a 404.
    let (status, _headers, _body) = get(&app, "/site/static/favicon/00000000").await;
    assert_eq!(status, 404);
}

// ---------------------------------------------------------------------------
// Conditional responses. An eligible public page carries a validator derived
// fresh from the inputs it renders, so an edit is live on the next request;
// a matching \`If-None-Match\` answers \`304\` with no body. Every excluded
// surface carries none, because it carries session or CSRF material, or
// because its own cache rule owns its freshness.
// ---------------------------------------------------------------------------

/// One request that already holds a validator.
async fn send_with_validator(
    app: &axum::Router,
    path: &str,
    validator: &str,
) -> (u16, Vec<(String, String)>, String) {
    let request = axum::http::Request::builder()
        .uri(path)
        .header("if-none-match", validator)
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

/// The value a rendered page declares for one palette variable.
fn palette_value(body: &str, name: &str) -> Option<String> {
    // The stylesheet declares the embedded defaults first, and the page's
    // palette is declared after it, so the last declaration is the one the
    // page serves.
    let start = body.rfind(name)? + name.len();
    let rest = &body[start..];
    let end = rest.find(';')?;
    Some(rest[..end].trim().to_owned())
}

/// The validator one page carries.
fn validator_of(headers: &[(String, String)]) -> String {
    header(headers, "etag")
        .unwrap_or_else(|| panic!("the page carries a validator"))
        .to_owned()
}

#[tokio::test]
async fn the_landing_page_carries_a_fresh_validator_and_answers_304() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);

    let (status, headers, body) = get(&app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let validator = validator_of(&headers);
    assert!(
        validator.len() > 2 && validator.starts_with('"') && validator.ends_with('"'),
        "the validator is one quoted tag"
    );
    // The stored copy is reusable only after a successful revalidation.
    assert_eq!(header(&headers, "cache-control"), Some("no-cache"));

    let (status, conditional, not_modified) = send_with_validator(&app, "/site", &validator).await;
    assert_eq!(status, 304, "{not_modified}");
    assert_eq!(not_modified, "", "a 304 carries no body");
    assert_eq!(header(&conditional, "etag"), Some(validator.as_str()));
    assert_eq!(header(&conditional, "cache-control"), Some("no-cache"));
    for name in [
        "content-security-policy",
        "x-content-type-options",
        "referrer-policy",
        "x-frame-options",
    ] {
        assert_eq!(
            header(&conditional, name),
            header(&headers, name),
            "the {name} header is the same on both answers"
        );
    }
}

#[tokio::test]
async fn a_weak_listed_or_wildcard_validator_matches_and_a_malformed_one_does_not() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    let (_, headers, _) = get(&app, "/site").await;
    let validator = validator_of(&headers);

    for candidate in [
        format!("W/{validator}"),
        format!("\"other\", {validator}"),
        "*".to_owned(),
    ] {
        let (status, _headers, _body) = send_with_validator(&app, "/site", &candidate).await;
        assert_eq!(status, 304, "{candidate} is a matching validator");
    }
    for candidate in [
        validator.trim_matches('"').to_owned(),
        "\"other\"".to_owned(),
        "not a tag".to_owned(),
    ] {
        let (status, _headers, body) = send_with_validator(&app, "/site", &candidate).await;
        assert_eq!(status, 200, "{candidate} is not a matching validator");
        assert!(body.contains("site-shell"), "{candidate}");
    }
}

#[tokio::test]
async fn a_site_state_edit_changes_the_validator_on_the_next_request() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (_, headers, _) = get(&app, "/site").await;
    let before = validator_of(&headers);

    let mut update = empty_state();
    update.brand_name = Some("Edited Gateway".to_owned());
    write_state(&database, "m060-admin", &update)
        .await
        .expect("the state writes");

    let (_, headers, body) = get(&app, "/site").await;
    assert_ne!(
        before,
        validator_of(&headers),
        "an operator edit changes it"
    );
    assert!(body.contains("Edited Gateway"), "{body}");
    let (status, _headers, _body) = send_with_validator(&app, "/site", &before).await;
    assert_eq!(
        status, 200,
        "a stored copy that holds the old validator is not reused"
    );
}

#[tokio::test]
async fn an_operator_asset_change_changes_the_shell_validator() {
    let (directory, database) = database().await;
    let assets = directory.path().join("assets");
    let empty_assets = directory.path().join("empty-assets");
    fs::create_dir_all(&assets).expect("asset directory");
    fs::create_dir_all(&empty_assets).expect("empty asset directory");
    fs::write(
        assets.join("logo.svg"),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\"/></svg>",
    )
    .expect("logo written");
    fs::write(assets.join("favicon.png"), b"\x89PNG\r\n\x1a\nfirst-icon").expect("favicon written");
    let mut config = public_config();
    config.public_site.assets_dir = Some(assets.to_string_lossy().into_owned());
    let branding =
        public_site::resolve(&config, DeploymentProfile::PublicInvited).expect("branding resolves");
    let logo_digest = branding.logo.as_ref().expect("logo applied").digest.clone();
    let favicon_digest = branding
        .favicon
        .as_ref()
        .expect("favicon applied")
        .digest
        .clone();
    let first_app = build_router(app_state(config.clone(), database.clone()).await);
    let (status, headers, body) = get(&first_app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let first = validator_of(&headers);
    assert!(
        body.contains(&format!("/site/static/logo/{logo_digest}")),
        "{body}"
    );
    assert!(
        body.contains(&format!("/site/static/favicon/{favicon_digest}")),
        "{body}"
    );

    fs::write(
        assets.join("logo.svg"),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"2\"/></svg>",
    )
    .expect("logo replaced");
    fs::write(assets.join("favicon.png"), b"\x89PNG\r\n\x1a\nsecond-icon")
        .expect("favicon replaced");
    let second_app = build_router(app_state(config, database.clone()).await);
    let (status, headers, body) = get(&second_app, "/site").await;
    assert_eq!(status, 200, "{body}");
    let second = validator_of(&headers);
    assert_ne!(
        first, second,
        "an operator asset change changes the shell validator"
    );
    assert!(
        !body.contains(&format!("/site/static/logo/{logo_digest}")),
        "{body}"
    );
    let (status, _headers, _body) = send_with_validator(&second_app, "/site", &first).await;
    assert_eq!(
        status, 200,
        "an old validator is not reused after an asset change"
    );

    let mut absent_config = public_config();
    absent_config.public_site.assets_dir = Some(empty_assets.to_string_lossy().into_owned());
    let absent_app = build_router(app_state(absent_config, database).await);
    let (status, headers, body) = get(&absent_app, "/site").await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        second,
        validator_of(&headers),
        "removing operator assets changes the shell validator"
    );
    assert!(body.contains("/site/static/favicon/brand"), "{body}");
    let (status, _headers, _body) = send_with_validator(&absent_app, "/site", &second).await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn a_fixed_page_edit_changes_the_page_validator() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (_, headers, _) = get(&app, "/site/about").await;
    let before = validator_of(&headers);

    write_page(
        &database,
        "m060-admin",
        &PageUpdate {
            slug: "about".to_owned(),
            title: "About this gateway".to_owned(),
            subtitle: "A stored subtitle".to_owned(),
            body: "A stored body the operator wrote.".to_owned(),
            enabled: true,
        },
    )
    .await
    .expect("the page writes");

    let (status, headers, body) = get(&app, "/site/about").await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        before,
        validator_of(&headers),
        "a page edit changes the validator"
    );
    assert!(body.contains("A stored body the operator wrote."), "{body}");
    let (status, _headers, _body) = send_with_validator(&app, "/site/about", &before).await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn an_appearance_edit_changes_the_validator() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (_, headers, body) = get(&app, "/site").await;
    let before = validator_of(&headers);
    let served_before = palette_value(&body, "--site-primary:")
        .expect("the page declares the filled action's role");

    let mut update = empty_state();
    update.primary_color = Some("#123456".to_owned());
    write_state(&database, "m060-admin", &update)
        .await
        .expect("the appearance writes");

    let (_, headers, body) = get(&app, "/site").await;
    let after = validator_of(&headers);
    assert_ne!(
        before, after,
        "an appearance edit changes the validator: {before} then {after}"
    );
    // A stored colour is a seed for the same readability derivation the
    // theme's own colours use, so the served value is the derived one and
    // never the stored hex. The seed reaching the palette is what changes
    // the served value.
    let served_after = palette_value(&body, "--site-primary:")
        .expect("the page declares the filled action's role");
    assert_ne!(
        served_before, served_after,
        "the stored colour is the served palette's seed"
    );
}

#[tokio::test]
async fn the_generation_configuration_changes_the_validator() {
    let (_directory, database) = database().await;
    let first = build_router(app_state(public_config(), database.clone()).await);
    let (_, headers, _) = get(&first, "/site").await;
    let before = validator_of(&headers);

    let mut config = public_config();
    config.public_site.tagline = "A configuration edit.".to_owned();
    let second = build_router(app_state(config, database).await);
    let (_, headers, body) = get(&second, "/site").await;
    assert_ne!(
        before,
        validator_of(&headers),
        "a generation configuration edit changes the validator"
    );
    assert!(body.contains("A configuration edit."), "{body}");
}

#[tokio::test]
async fn the_documentation_index_and_every_topic_answer_304() {
    let (_directory, database) = database().await;
    let app = build_router(app_state(public_config(), database).await);
    for path in DOC_PATHS {
        let (status, headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        let validator = validator_of(&headers);
        let (status, conditional, not_modified) = send_with_validator(&app, path, &validator).await;
        assert_eq!(status, 304, "{path}: {not_modified}");
        assert_eq!(not_modified, "", "{path} carries no body on a 304");
        assert_eq!(header(&conditional, "etag"), Some(validator.as_str()));
    }
}

#[tokio::test]
async fn the_operator_page_answers_304_and_an_edit_invalidates_it() {
    let (_directory, database) = database().await;
    write_markdown_page(&database, "m028-admin", &markdown_page("migration-guide"))
        .await
        .expect("the page writes");
    let app = build_router(app_state(public_config(), database.clone()).await);
    let (status, headers, body) = get(&app, "/site/pages/migration-guide").await;
    assert_eq!(status, 200, "{body}");
    let before = validator_of(&headers);
    let (status, _headers, not_modified) =
        send_with_validator(&app, "/site/pages/migration-guide", &before).await;
    assert_eq!(status, 304, "{not_modified}");

    let mut edited = markdown_page("migration-guide");
    edited.title = "Migration guide, revised".to_owned();
    write_markdown_page(&database, "m028-admin", &edited)
        .await
        .expect("the page writes");
    let (_, headers, body) = get(&app, "/site/pages/migration-guide").await;
    assert_ne!(
        before,
        validator_of(&headers),
        "an operator edit changes the validator"
    );
    assert!(body.contains("Migration guide, revised"), "{body}");
}

#[tokio::test]
async fn the_statistics_pricing_discovery_and_registration_pages_carry_no_validator() {
    let (_directory, database) = database().await;
    insert_probe_request(&database).await;
    insert_probe_plan(&database, "m060-listed", "M060 Listed Plan").await;
    set_plan_listed(&database, "m060-admin", "m060-listed", true)
        .await
        .expect("the plan is listed");
    let mut config = public_config();
    config.registration.enabled = true;
    config.registration.base_url = "https://acme.test".to_owned();
    let app = build_router(app_state(config, database).await);

    for path in [
        "/site/stats",
        "/site/pricing",
        "/site/robots.txt",
        "/site/sitemap.xml",
        "/site/register",
    ] {
        let (status, headers, body) = get(&app, path).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            header(&headers, "etag"),
            None,
            "{path} carries no shared validator"
        );
        let (status, _headers, _body) = send_with_validator(&app, path, "*").await;
        assert_eq!(status, 200, "{path} is not a conditional page");
    }
}

#[tokio::test]
async fn the_console_and_sign_in_surfaces_carry_no_validator() {
    let (_directory, database) = database().await;
    identity::mark_fresh_uninitialized(&database).await.unwrap();
    let (admin, _) = identity::bootstrap_admin(&database, "admin", "M016 strong admin password")
        .await
        .unwrap();
    identity::enable_managed(&database, &admin.id)
        .await
        .unwrap();
    let app = build_router(app_state(public_config(), database.clone()).await);

    let session = eggpool::web_session::issue(&database, &admin.id)
        .await
        .unwrap();
    let cookie = format!("eggpool_session={}", session.session_token);
    // The front door serves the console to an operator, and neither the
    // console nor the sign-in page is a visitor-independent document.
    for path in ["/", "/login"] {
        let (status, headers, body) = get_as_session(&app, path, &cookie).await;
        assert_eq!(status, 200, "{path}: {body}");
        assert_eq!(
            header(&headers, "etag"),
            None,
            "{path} carries no validator"
        );
    }
    // A visitor who is not signed in reaches the sign-in page itself. The peer
    // is loopback for the same reason the session requests use one: a browser
    // session over a plaintext transport from anywhere else is refused.
    let (status, headers, body) = send(
        &app,
        "/login",
        None,
        Some("127.0.0.1:40000".parse().expect("loopback peer")),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        header(&headers, "etag"),
        None,
        "the sign-in page carries none"
    );
}
