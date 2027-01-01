//! The member surface on an operator-public instance.
//!
//! A member of a public instance is served the public product: the
//! operator's brand, the projected public palette, the public navigation,
//! the public design language, and a route back to the public site. The
//! surface is server-rendered and script-free, so it is served under the
//! public content security policy, and the browser refuses to run a script
//! on it even if one were introduced by mistake.
//!
//! Two gates hold the treatment in place. The deployment profile decides
//! whether a public surface exists at all, so a closed instance keeps the
//! console member surface unchanged. The principal's role decides whose
//! page this is, so an administrator keeps the console: the console is the
//! operator's tool and the operator must not lose it.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use eggpool::{
    Config,
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    db::{Database, DatabaseConfig, MigrationRunner},
    identity,
    model_policy::{ModelPolicyService, ProfileRateTier},
    registration::{RegisterOutcome, RegistrationService, RegistrationThrottle},
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ServerRuntimeHandle, ShutdownReason},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

const ADMIN_PASSWORD: &str = "M054 strong admin password passphrase";
const MEMBER_PASSWORD: &str = "M054 member surface password";
const BRAND: &str = "Acme Gateway";
const MEMBER: &str = "member1";

/// The content security policy the public member surface is served under.
const PUBLIC_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// The member's own pages. Each one belongs to the public product.
const MEMBER_PAGES: [&str; 5] = [
    "/account/landing",
    "/my-account",
    "/my-account/models",
    "/usage",
    "/account",
];

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary member surface directory");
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

async fn bootstrap_admin(database: &Database) -> identity::UserSummary {
    identity::mark_fresh_uninitialized(database)
        .await
        .expect("identity state initializes");
    let (admin, _) = identity::bootstrap_admin(database, "admin", ADMIN_PASSWORD)
        .await
        .expect("test administrator bootstraps");
    identity::enable_managed(database, &admin.id)
        .await
        .expect("managed access enables");
    admin
}

/// The default member profile, so the member's model page has a policy.
async fn seed_member_profile(database: &Database, admin_id: &str) {
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "default-members",
            "Default members",
            "deny",
            ProfileRateTier::default(),
            admin_id,
        )
        .await
        .expect("default profile is created");
    policy
        .set_default_member_profile(Some("default-members"), admin_id)
        .await
        .expect("default member profile is selected");
}

/// Register one member through the real self-service path.
///
/// The registration path is what the public product uses, and it settles the
/// member's password, so the member is not forced onto the password page.
async fn register_member(database: &Database) -> identity::UserSummary {
    let service = RegistrationService::new(
        database.clone(),
        None,
        "https://member.example.test",
        false,
        Arc::new(RegistrationThrottle::new()),
    );
    match service
        .register(MEMBER, "member1@example.test", MEMBER_PASSWORD)
        .await
        .expect("the member registers")
    {
        RegisterOutcome::Created(user) => user,
        RegisterOutcome::Pending => panic!("verification is disabled for this service"),
    }
}

fn public_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    config.registration.enabled = true;
    config.registration.verification_required = false;
    config.registration.base_url = "https://member.example.test".to_owned();
    config.public_site.brand_name = BRAND.to_owned();
    config.public_site.tagline = "A gateway for a small team".to_owned();

    let mut provider = ProviderConfig {
        id: "provider-a".to_owned(),
        base_url: "https://provider-a.invalid/v1".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..ProviderAuthConfig::default()
        },
        ..ProviderConfig::default()
    };
    provider.accounts.push(AccountConfig {
        name: "account-a".to_owned(),
        ..AccountConfig::default()
    });
    config.providers.insert("provider-a".to_owned(), provider);
    config
}

async fn seed_runtime_account(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("runtime account fixture is inserted");
}

async fn start_server(
    database: &Database,
    config: Config,
) -> (SocketAddr, ServerRuntimeHandle, JoinHandle<()>) {
    start_server_with_config_path(database, config, None).await
}

/// Start the test server, optionally with the config path the personal
/// upstream form needs to resolve its config-adjacent environment file.
async fn start_server_with_config_path(
    database: &Database,
    config: Config,
    config_path: Option<&std::path::Path>,
) -> (SocketAddr, ServerRuntimeHandle, JoinHandle<()>) {
    let process = match config_path {
        Some(path) => ProcessRuntime::with_config_path(database.clone(), path),
        None => ProcessRuntime::new(database.clone()),
    }
    .expect("process runtime");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "public-member-surface-test".to_owned(),
        1,
    )
    .await
    .expect("runtime generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate
            .transfer()
            .expect("generation ownership transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("runtime tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback listener binds");
    let address = listener
        .local_addr()
        .expect("listener address is available");
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    (address, handle, task)
}

async fn stop_server(handle: ServerRuntimeHandle, task: JoinHandle<()>) {
    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("server shutdown completes")
        .expect("server task joins");
}

async fn http_request(
    address: SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: Option<&str>,
    referer: Option<&str>,
) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("loopback request connects");
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    if !body.is_empty() {
        request.push_str(&format!(
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    if let Some(cookies) = cookies {
        request.push_str(&format!("Cookie: {cookies}\r\n"));
    }
    if let Some(origin) = origin {
        request.push_str(&format!("Origin: {origin}\r\n"));
    }
    if let Some(referer) = referer {
        request.push_str(&format!("Referer: {referer}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream
        .write_all(request.as_bytes())
        .await
        .expect("loopback request writes");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("loopback response reads");
    response
}

fn response_status(response: &str) -> u16 {
    response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .unwrap_or_default()
}

fn response_header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
    let headers = response.split_once("\r\n\r\n")?.0;
    headers.lines().find_map(|line| {
        let (header, value) = line.split_once(':')?;
        header.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn response_body(response: &str) -> &str {
    response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or_default()
}

fn set_cookie(response: &str, name: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            let (header, value) = line.split_once(':')?;
            if !header.eq_ignore_ascii_case("set-cookie") {
                return None;
            }
            value
                .trim()
                .split(';')
                .next()?
                .strip_prefix(&format!("{name}="))
                .map(str::to_owned)
        })
        .expect("response sets the requested cookie")
}

/// The session cookie and the session's request token.
fn session_pair(response: &str) -> (String, String) {
    let session = set_cookie(response, "eggpool_session");
    let csrf = set_cookie(response, "eggpool_csrf");
    (
        format!("eggpool_session={session}; eggpool_csrf={csrf}"),
        csrf,
    )
}

/// The credential the one-time page printed.
fn one_time_credential(body: &str) -> String {
    let marker = "<pre class=\"site-code\"><code>";
    let start = body
        .find(marker)
        .expect("the one-time page prints the credential")
        + marker.len();
    let end = start
        + body[start..]
            .find("</code>")
            .expect("the printed credential is terminated");
    body[start..end].to_owned()
}

/// Sign in and return the session cookies and the request token.
async fn sign_in(address: SocketAddr, username: &str, password: &str) -> (String, String, String) {
    let origin = format!("http://{address}");
    let response = http_request(
        address,
        "POST",
        "/login",
        &format!("username={username}&password={password}"),
        None,
        Some(&origin),
        Some(&format!("{origin}/login")),
    )
    .await;
    assert_eq!(response_status(&response), 303, "{response}");
    let (cookies, csrf) = session_pair(&response);
    (
        cookies,
        csrf,
        response_header(&response, "location")
            .unwrap_or_default()
            .to_owned(),
    )
}

#[tokio::test]
async fn the_sign_in_page_is_part_of_the_public_product() {
    let (_directory, database) = database().await;
    let _admin = bootstrap_admin(&database).await;
    seed_runtime_account(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;

    let page = http_request(address, "GET", "/login", "", None, None, None).await;
    assert_eq!(response_status(&page), 200);
    let body = response_body(&page);
    assert!(
        body.contains(BRAND),
        "the sign-in page names the operator's brand: {body}"
    );
    assert!(
        body.contains(r#"href="/site""#),
        "the sign-in page offers a route back to the public site: {body}"
    );
    assert!(
        body.contains(r#"href="/site/register""#),
        "the sign-in page offers registration: {body}"
    );
    assert!(
        body.contains(r#"href="/site/recover""#),
        "the sign-in page offers password recovery: {body}"
    );
    assert!(
        body.contains("--site-accent:"),
        "the sign-in page carries the public palette: {body}"
    );
    assert!(
        !body.contains("/static/dashboard.css"),
        "the sign-in page is not the console: {body}"
    );
    assert!(
        !body.contains("<script"),
        "the sign-in page carries no client program: {body}"
    );
    assert_eq!(
        response_header(&page, "content-security-policy"),
        Some(PUBLIC_CSP),
        "the script-free sign-in page is served under the public policy"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn a_member_signs_in_and_lands_on_the_public_overview() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    assert_eq!(member.role, "member");
    assert!(!member.must_change_password);

    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    assert_eq!(location, "/account/landing");

    let page = http_request(
        address,
        "GET",
        "/account/landing",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200);
    let body = response_body(&page);
    assert!(
        body.contains(BRAND),
        "the overview names the operator's brand: {body}"
    );
    assert!(
        body.contains("--site-accent:"),
        "the overview carries the public palette: {body}"
    );
    assert!(
        body.contains(r#"class="site-nav site-member-nav""#),
        "the overview carries the member navigation: {body}"
    );
    assert!(
        body.contains("Your account"),
        "the overview is titled in the public vocabulary: {body}"
    );
    assert!(
        !body.contains("/static/dashboard.css"),
        "the overview is not the console: {body}"
    );
    assert!(
        !body.contains("<script"),
        "the overview carries no client program: {body}"
    );
    assert_eq!(
        response_header(&page, "content-security-policy"),
        Some(PUBLIC_CSP)
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn every_member_page_carries_the_public_surface_and_not_the_console() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    for path in MEMBER_PAGES {
        let page = http_request(address, "GET", path, "", Some(&cookies), None, None).await;
        assert_eq!(response_status(&page), 200, "{path}");
        let body = response_body(&page);
        assert!(body.contains(BRAND), "{path} names the brand: {body}");
        assert!(
            body.contains("--site-accent:"),
            "{path} carries the public palette: {body}"
        );
        assert!(
            body.contains(r#"class="site-nav site-member-nav""#),
            "{path} carries the member navigation: {body}"
        );
        assert!(
            body.contains(r#"href="/site""#),
            "{path} offers a route back to the public site: {body}"
        );
        assert!(
            body.contains(r#"<form class="site-member-form" method="post" action="/logout""#),
            "{path} offers the way out: {body}"
        );
        assert!(
            !body.contains("/static/dashboard.css"),
            "{path} loads no console stylesheet: {body}"
        );
        assert!(
            !body.contains("/static/dashboard.js"),
            "{path} loads no console script: {body}"
        );
        assert!(
            !body.contains("<script"),
            "{path} carries no client program: {body}"
        );
        assert_eq!(
            response_header(&page, "content-security-policy"),
            Some(PUBLIC_CSP),
            "{path}"
        );
    }

    stop_server(handle, task).await;
}

#[tokio::test]
async fn an_administrator_keeps_the_console() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;

    let (admin_cookies, _csrf, location) =
        sign_in(address, "admin", &ADMIN_PASSWORD.replace(' ', "+")).await;
    assert_eq!(location, "/account");
    for path in ["/my-account", "/account", "/account/landing"] {
        let page = http_request(address, "GET", path, "", Some(&admin_cookies), None, None).await;
        assert_eq!(response_status(&page), 200, "{path}");
        let body = response_body(&page);
        assert!(
            body.contains("/static/dashboard.css"),
            "{path} keeps the console stylesheet: {body}"
        );
    }

    stop_server(handle, task).await;
}

#[tokio::test]
async fn a_closed_instance_keeps_the_console_member_surface() {
    // A closed instance mounts no public surface, so its member pages keep
    // the console shell unchanged.
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let (address, handle, task) = start_server(&database, config).await;

    let (member_cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    for path in MEMBER_PAGES {
        let page = http_request(address, "GET", path, "", Some(&member_cookies), None, None).await;
        assert_eq!(response_status(&page), 200, "{path}");
        let body = response_body(&page);
        assert!(
            body.contains("/static/dashboard.css"),
            "{path} keeps the console stylesheet on a closed instance: {body}"
        );
    }
    let sign_in_page = http_request(address, "GET", "/login", "", None, None, None).await;
    assert!(
        response_body(&sign_in_page).contains("/static/dashboard.css"),
        "a closed instance keeps the console sign-in page"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn a_credential_is_shown_once_and_the_account_page_never_shows_it_again() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let origin = format!("http://{address}");

    let created = http_request(
        address,
        "POST",
        "/account/tokens",
        &format!("label=test-credential&csrf={csrf}"),
        Some(&cookies),
        Some(&origin),
        Some(&format!("{origin}/my-account")),
    )
    .await;
    assert_eq!(response_status(&created), 200, "{created}");
    let credential = one_time_credential(response_body(&created));
    assert!(!credential.is_empty(), "the credential is printed");
    let body = response_body(&created);
    assert!(
        body.contains("It will not be shown again."),
        "the one-time page states the rule: {body}"
    );
    assert!(
        !body.contains("/static/dashboard.css"),
        "the one-time page is not the console: {body}"
    );

    let account = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    let body = response_body(&account);
    assert!(
        !body.contains(&credential),
        "the account page never shows the credential again: {body}"
    );
    assert!(
        body.contains("It is shown once, when you create it, and never again."),
        "the account page states the one-time rule as a standing note: {body}"
    );
    assert!(
        body.contains("test-credential"),
        "the account page lists the credential by its label: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn a_member_is_refused_an_administrative_path_in_the_public_voice() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let refused = http_request(
        address,
        "GET",
        "/admin/registration",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&refused), 403);
    let body = response_body(&refused);
    assert!(
        body.contains(BRAND),
        "the refusal carries the operator's brand: {body}"
    );
    assert!(
        body.contains(r#"href="/account/landing""#),
        "the refusal points at the member surface: {body}"
    );
    assert!(
        !body.contains("/static/dashboard.css"),
        "the refusal is not the console: {body}"
    );
    // The refusal carries no administrative datum.
    assert!(
        !body.contains("registration_settings"),
        "the refusal carries no administrative datum: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn a_member_signs_out_and_the_session_stops_working() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let origin = format!("http://{address}");

    let signed_out = http_request(
        address,
        "POST",
        "/logout",
        &format!("csrf={csrf}"),
        Some(&cookies),
        Some(&origin),
        Some(&format!("{origin}/my-account")),
    )
    .await;
    assert_eq!(response_status(&signed_out), 303, "{signed_out}");

    let after = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(
        response_status(&after),
        401,
        "the revoked session is refused: {after}"
    );

    stop_server(handle, task).await;
}

/// The client names the eleven supported harnesses carry.
const CLIENT_NAMES: [&str; 11] = [
    "OpenCode",
    "Claude Code",
    "Aider",
    "Codex",
    "Qwen Code",
    "Kilo Code",
    "Continue",
    "Cline",
    "Roo Code",
    "Goose",
    "OpenHands",
];

/// The pages the client, support, and request-log milestones add.
const MILESTONE_PAGES: [&str; 4] = [
    "/my-account/clients",
    "/my-account/clients/codex",
    "/my-account/requests",
    "/my-account/support",
];

/// Give the member a profile that allows the models it may call.
async fn seed_allowing_member(database: &Database, admin_id: &str, member_id: &str) {
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "allowed-members",
            "Allowed members",
            "allow",
            ProfileRateTier::default(),
            admin_id,
        )
        .await
        .expect("the allowing profile is created");
    policy
        .assign_profile(member_id, "allowed-members", admin_id)
        .await
        .expect("the allowing profile is assigned");
}

/// One catalog model, so the member has a model a configuration may name.
async fn seed_catalog_model(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) \
                 VALUES ('model-a', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the catalog model fixture is inserted");
}

/// One catalog model with a display name, without declaring it published.
async fn seed_named_catalog_model(database: &Database, model_id: &str, display_name: &str) {
    let model_id = model_id.to_owned();
    let display_name = display_name.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, provider_id, resolution_status) \
                 VALUES (?1, ?2, 'openai', 'provider-a', 'resolved')",
                (model_id, display_name),
            )?;
            Ok(())
        })
        .await
        .expect("the named catalog model fixture is inserted");
}

/// A member profile that allows exactly the named models.
async fn seed_scoped_profile(
    database: &Database,
    admin_id: &str,
    member_id: &str,
    allowed: &[&str],
) {
    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "scoped-members",
            "Scoped members",
            "deny",
            ProfileRateTier::default(),
            admin_id,
        )
        .await
        .expect("the scoped profile is created");
    for model_id in allowed {
        policy
            .set_profile_rule("scoped-members", model_id, "allow", admin_id)
            .await
            .expect("the scoped rule saves");
    }
    policy
        .assign_profile(member_id, "scoped-members", admin_id)
        .await
        .expect("the scoped profile is assigned");
}

/// One catalog model whose identifier holds a reserved character.
async fn seed_catalog_model_with_reserved_character(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) \
                 VALUES ('model-a&b', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the reserved-character catalog model fixture is inserted");
}

/// A loopback provider that answers one chat completion.
async fn provider_fixture(listener: TcpListener) {
    let (mut stream, _) = listener.accept().await.expect("provider accepts");
    let mut request = Vec::new();
    let header_end = loop {
        if let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
        let mut buffer = [0_u8; 2048];
        let read = stream.read(&mut buffer).await.expect("provider reads");
        assert_ne!(read, 0, "provider request closes before headers");
        request.extend_from_slice(&buffer[..read]);
    };
    let headers = String::from_utf8_lossy(&request[..header_end]);
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while request.len() < header_end + content_length {
        let mut buffer = [0_u8; 2048];
        let read = stream.read(&mut buffer).await.expect("provider reads");
        assert_ne!(read, 0, "provider request body ends early");
        request.extend_from_slice(&buffer[..read]);
    }
    let body = br#"{"id":"chatcmpl-member","object":"chat.completion","model":"model-a","choices":[{"index":0,"message":{"role":"assistant","content":"owned"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#;
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .expect("provider writes the head");
    stream
        .write_all(body)
        .await
        .expect("provider writes the body");
}

/// One authenticated inference request, and the response it produced.
async fn bearer_request(address: SocketAddr, path: &str, token: &str, body: &str) -> String {
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(address)
        .await
        .expect("loopback request connects");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("loopback request writes");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("loopback response reads");
    response
}

/// One logical request row, owned by the named user.
async fn seed_request_row(database: &Database, user_id: &str, proxy_request_id: &str) {
    let user_id = user_id.to_owned();
    let proxy_request_id = proxy_request_id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                r#"INSERT INTO requests
                   (account_id, model_id, provider_id, proxy_request_id, user_id,
                    request_kind, started_at, credential_id)
                   VALUES (1, 'model-a', 'provider-a', ?1, ?2, 'logical', ?3, 'removed-key')"#,
                (proxy_request_id, user_id, "2026-01-02T00:00:00Z"),
            )?;
            Ok(())
        })
        .await
        .expect("the request row is inserted");
}

/// A state write that changes nothing but the support contact.
fn state_with_contact(contact: Option<&str>) -> eggpool::public_site_content::StateUpdate {
    eggpool::public_site_content::StateUpdate {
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
        support_contact: contact.map(str::to_owned),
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
async fn every_milestone_page_carries_the_public_surface_and_not_the_console() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    for path in MILESTONE_PAGES {
        let page = http_request(address, "GET", path, "", Some(&cookies), None, None).await;
        assert_eq!(response_status(&page), 200, "{path}");
        let body = response_body(&page);
        assert!(body.contains(BRAND), "{path} names the brand: {body}");
        assert!(
            body.contains("--site-accent:"),
            "{path} carries the public palette: {body}"
        );
        assert!(
            body.contains(r#"class="site-nav site-member-nav""#),
            "{path} carries the member navigation: {body}"
        );
        assert!(
            !body.contains("/static/dashboard.css"),
            "{path} loads no console stylesheet: {body}"
        );
        assert!(
            !body.contains("<script"),
            "{path} carries no client program: {body}"
        );
        assert_eq!(
            response_header(&page, "content-security-policy"),
            Some(PUBLIC_CSP),
            "{path}"
        );
    }

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_client_configuration_names_the_public_origin_and_never_a_secret() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let origin = format!("http://{address}");

    // The member holds a real credential, so the page has something to leak.
    let created = http_request(
        address,
        "POST",
        "/account/tokens",
        &format!("label=client-check&csrf={csrf}"),
        Some(&cookies),
        Some(&origin),
        Some(&format!("{origin}/my-account")),
    )
    .await;
    assert_eq!(response_status(&created), 200, "{created}");
    let credential = one_time_credential(response_body(&created));
    assert!(!credential.is_empty(), "the credential is printed");

    let page = http_request(
        address,
        "GET",
        "/my-account/clients",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("EGGPOOL_API_KEY"),
        "the configuration names the environment variable: {body}"
    );
    assert!(
        body.contains("https://member.example.test/v1"),
        "the configuration names the declared origin: {body}"
    );
    assert!(
        !body.contains(&credential),
        "the page never shows a resolved secret: {body}"
    );
    assert!(
        !body.contains("127.0.0.1"),
        "the page names no listen address: {body}"
    );
    assert!(
        body.contains("model-a"),
        "the configuration names the member's own model: {body}"
    );
    for name in CLIENT_NAMES {
        assert!(body.contains(name), "the page names {name}: {body}");
    }
    assert_eq!(
        body.matches("<details class=\"site-card\"").count(),
        CLIENT_NAMES.len(),
        "the index exposes all eleven configurations as native disclosures"
    );
    assert_eq!(body.matches("<summary>").count(), CLIENT_NAMES.len());
    assert_eq!(
        body.matches("href=\"#client-config-").count(),
        CLIENT_NAMES.len(),
        "the index links to every disclosure"
    );
    assert_eq!(
        body.matches("Open this configuration on its own page")
            .count(),
        CLIENT_NAMES.len(),
        "each disclosure keeps its standalone target link"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_client_configuration_of_one_target_is_rendered_on_its_own_page() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let page = http_request(
        address,
        "GET",
        "/my-account/clients/codex",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(body.contains("Codex"), "the page names the target: {body}");
    assert!(
        body.contains("EGGPOOL_API_KEY"),
        "the configuration names the environment variable: {body}"
    );
    assert!(
        body.contains("https://member.example.test/v1"),
        "the configuration names the declared origin: {body}"
    );

    let unknown = http_request(
        address,
        "GET",
        "/my-account/clients/not-a-client",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&unknown), 404, "{unknown}");
    assert!(
        !response_body(&unknown).contains("not-a-client"),
        "the refusal reflects no identifier: {unknown}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_model_chooser_carries_an_encoded_query_value_that_resolves_to_the_model() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    seed_catalog_model_with_reserved_character(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let page = http_request(
        address,
        "GET",
        "/my-account/clients/codex",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains(r#"href="/my-account/clients/codex?model=model-a%26b""#),
        "the chooser carries the encoded model: {body}"
    );
    assert!(
        !body.contains("?model=model-a&b"),
        "the chooser carries no raw model in its query: {body}"
    );

    // The link the chooser carries resolves to the model it names.
    let resolved = http_request(
        address,
        "GET",
        "/my-account/clients/codex?model=model-a%26b",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&resolved), 200, "{resolved}");
    let resolved_body = response_body(&resolved);
    assert!(
        resolved_body.contains("This configuration names the model model-a&amp;b."),
        "the resolved page names the model the member chose: {resolved_body}"
    );
    assert!(
        !resolved_body.contains("model-a&amp;amp;b"),
        "the model is escaped exactly once: {resolved_body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_response_identifier_is_the_identifier_the_members_own_log_shows() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;

    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("provider listener binds");
    let provider_address = provider_listener
        .local_addr()
        .expect("provider listener address");
    let provider_task = tokio::spawn(provider_fixture(provider_listener));

    let mut config = public_config();
    config
        .providers
        .get_mut("provider-a")
        .expect("the fixture provider")
        .base_url = format!("http://{provider_address}/v1");
    let (address, handle, task) = start_server(&database, config).await;
    let (cookies, csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    // The member holds a real credential, so the request is the member's own.
    let created = http_request(
        address,
        "POST",
        "/account/tokens",
        &format!("label=identifier-check&csrf={csrf}"),
        Some(&cookies),
        Some(&format!("http://{address}")),
        Some(&format!("http://{address}/my-account")),
    )
    .await;
    assert_eq!(response_status(&created), 200, "{created}");
    let credential = one_time_credential(response_body(&created));

    let body = serde_json::json!({
        "model": "model-a",
        "messages": [{"role": "user", "content": "hello"}],
        "stream": false,
        "max_tokens": 32,
    })
    .to_string();
    let response = bearer_request(address, "/v1/chat/completions", &credential, &body).await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let member_facing = response_header(&response, "x-eggpool-request-id")
        .expect("the member-facing request identifier");
    let alias = response_header(&response, "x-proxy-request-id").expect("the compatibility alias");
    assert_eq!(
        member_facing, alias,
        "the two names carry the same identifier"
    );

    let page = http_request(
        address,
        "GET",
        "/my-account/requests",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let page_body = response_body(&page);
    assert!(
        page_body.contains(member_facing),
        "the member's own log shows the response's identifier: {page_body}"
    );

    provider_task.abort();
    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_support_page_shows_the_declared_contact_and_no_operator_fact() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    eggpool::public_site_content::write_state(
        &database,
        &admin.id,
        &state_with_contact(Some("support@example.test")),
    )
    .await
    .expect("the contact is stored");
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let page = http_request(
        address,
        "GET",
        "/my-account/support",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("mailto:support@example.test"),
        "the page names the declared contact: {body}"
    );
    assert!(
        !body.contains("provider-a"),
        "the page names no provider: {body}"
    );
    assert!(
        !body.contains("account-a"),
        "the page names no account: {body}"
    );
    assert!(
        !body.contains("model_count"),
        "the page names no model count: {body}"
    );
    assert!(
        !body.contains("routable_accounts"),
        "the page names no routable account count: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_request_log_shows_the_members_own_rows_and_no_other_members() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_catalog_model(&database).await;
    seed_request_row(&database, &member.id, "member-request").await;
    seed_request_row(&database, &admin.id, "admin-request").await;
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let page = http_request(
        address,
        "GET",
        "/my-account/requests",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("member-request"),
        "the log carries the member's own row: {body}"
    );
    assert!(
        !body.contains("admin-request"),
        "the log carries no other principal's row: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_request_log_pages_twenty_five_rows_with_the_same_cursor_at_both_ends() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_catalog_model(&database).await;
    for index in 0..26 {
        seed_request_row(&database, &member.id, &format!("member-request-{index}")).await;
    }
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let first_page = http_request(
        address,
        "GET",
        "/my-account/requests",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&first_page), 200, "{first_page}");
    let first_body = response_body(&first_page);
    assert_eq!(
        first_body.matches("<tr>").count(),
        26,
        "the first page carries one header and twenty-five request rows"
    );
    assert_eq!(first_body.matches("Older requests").count(), 2);
    let older = first_body
        .find("Older requests")
        .expect("cursor link renders");
    let href_start = first_body[..older].rfind("href=\"").expect("cursor href") + 6;
    let href_end = first_body[href_start..]
        .find('\"')
        .expect("cursor href closes")
        + href_start;
    let next_path = first_body[href_start..href_end].replace("&amp;", "&");
    let next_page = http_request(address, "GET", &next_path, "", Some(&cookies), None, None).await;
    assert_eq!(response_status(&next_page), 200, "{next_page}");
    let next_body = response_body(&next_page);
    assert_eq!(
        next_body.matches("<tr>").count(),
        2,
        "the existing cursor carries the twenty-sixth row on the next page"
    );
    assert!(
        !next_body.contains("Older requests"),
        "the final page has no cursor"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_console_request_log_reaches_older_rows_through_the_same_cursor() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    seed_catalog_model(&database).await;
    for index in 0..26 {
        seed_request_row(&database, &admin.id, &format!("admin-request-{index}")).await;
    }
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (admin_cookies, _csrf, _location) =
        sign_in(address, "admin", &ADMIN_PASSWORD.replace(' ', "+")).await;

    let first_page = http_request(
        address,
        "GET",
        "/my-account/requests",
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&first_page), 200, "{first_page}");
    let first_body = response_body(&first_page);
    assert!(
        first_body.contains("/static/dashboard.css"),
        "an administrator keeps the console: {first_body}"
    );
    assert_eq!(
        first_body.matches("<tr>").count(),
        26,
        "the console page carries one header and twenty-five request rows"
    );
    assert_eq!(first_body.matches("Older requests").count(), 2);
    assert!(
        !first_body.contains("admin-request-0"),
        "the oldest row waits on the next page: {first_body}"
    );
    let older = first_body
        .find("Older requests")
        .expect("cursor link renders");
    let href_start = first_body[..older].rfind("href=\"").expect("cursor href") + 6;
    let href_end = first_body[href_start..]
        .find('"')
        .expect("cursor href closes")
        + href_start;
    let next_path = first_body[href_start..href_end].replace("&amp;", "&");
    let next_page = http_request(
        address,
        "GET",
        &next_path,
        "",
        Some(&admin_cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&next_page), 200, "{next_page}");
    let next_body = response_body(&next_page);
    assert_eq!(
        next_body.matches("<tr>").count(),
        2,
        "the existing cursor carries the twenty-sixth row on the next page"
    );
    assert!(
        next_body.contains("admin-request-0"),
        "the oldest row is reachable from the console: {next_body}"
    );
    assert!(
        !next_body.contains("Older requests"),
        "the final page has no cursor"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn an_administrator_keeps_the_console_on_the_milestone_pages() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    let (address, handle, task) = start_server(&database, public_config()).await;

    let (admin_cookies, _csrf, _location) =
        sign_in(address, "admin", &ADMIN_PASSWORD.replace(' ', "+")).await;
    for path in MILESTONE_PAGES {
        let page = http_request(address, "GET", path, "", Some(&admin_cookies), None, None).await;
        assert_eq!(response_status(&page), 200, "{path}");
        let body = response_body(&page);
        assert!(
            body.contains("/static/dashboard.css"),
            "{path} keeps the console stylesheet: {body}"
        );
        assert!(
            !body.contains("--site-accent:"),
            "{path} is not the public member surface: {body}"
        );
    }

    stop_server(handle, task).await;
}

#[tokio::test]
async fn a_closed_instance_keeps_the_console_and_mounts_no_support_route() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    let mut config = public_config();
    config.deployment.profile = "local".to_owned();
    let (address, handle, task) = start_server(&database, config).await;

    let (member_cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    for path in [
        "/my-account/clients",
        "/my-account/clients/codex",
        "/my-account/requests",
    ] {
        let page = http_request(address, "GET", path, "", Some(&member_cookies), None, None).await;
        assert_eq!(response_status(&page), 200, "{path}");
        let body = response_body(&page);
        assert!(
            body.contains("/static/dashboard.css"),
            "{path} keeps the console stylesheet on a closed instance: {body}"
        );
    }

    let support = http_request(
        address,
        "GET",
        "/my-account/support",
        "",
        Some(&member_cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&support), 404, "{support}");

    stop_server(handle, task).await;
}

#[tokio::test]
async fn an_instance_without_a_declared_origin_refuses_the_client_configuration() {
    // A configuration that names a guessed origin is worse than none, so an
    // instance that declared no public origin refuses rather than rendering.
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    let mut config = public_config();
    // An operator-public profile requires a declared origin, so the refusal
    // is reachable on a closed instance that declared none.
    config.deployment.profile = "local".to_owned();
    config.registration.base_url = String::new();
    let (address, handle, task) = start_server(&database, config).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let page = http_request(
        address,
        "GET",
        "/my-account/clients",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("no public address"),
        "the page refuses rather than guessing an origin: {body}"
    );
    assert!(
        !body.contains("EGGPOOL_API_KEY"),
        "the refusal renders no configuration: {body}"
    );
    assert!(
        !body.contains("127.0.0.1:"),
        "the refusal names no listen address: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_member_surface_follows_separate_exposure_and_pair_policy() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_allowing_member(&database, &admin.id, &member.id).await;
    seed_catalog_model(&database).await;
    let routing = eggpool::routing_policy::RoutingPolicyService::new(database.clone());
    routing
        .set_exposure_mode(
            eggpool::db::routing_policy::ExposureMode::Separate,
            &admin.id,
        )
        .await
        .expect("separate exposure saves");
    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;

    let models_page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&models_page), 200, "{models_page}");
    let models_body = response_body(&models_page);
    assert!(
        models_body.contains("model-a/provider-a"),
        "separate exposure advertises qualified ids on the member page: {models_body}"
    );
    let clients_page = http_request(
        address,
        "GET",
        "/my-account/clients",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&clients_page), 200, "{clients_page}");
    let clients_body = response_body(&clients_page);
    assert!(
        clients_body.contains("model-a/provider-a"),
        "the copied client configuration uses the qualified id: {clients_body}"
    );
    let landing = http_request(
        address,
        "GET",
        "/account/landing",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&landing), 200, "{landing}");
    assert!(
        response_body(&landing).contains("<dt>Models</dt><dd>1</dd>"),
        "the overview counts the exposed model"
    );
    routing
        .set_model_policy("provider-a", "model-a", false, &admin.id)
        .await
        .expect("pair disable saves");
    let models_page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&models_page), 200, "{models_page}");
    let models_body = response_body(&models_page);
    assert!(
        !models_body.contains("model-a/provider-a"),
        "a disabled pair is absent from the member projection: {models_body}"
    );
    let landing = http_request(
        address,
        "GET",
        "/account/landing",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&landing), 200, "{landing}");
    assert!(
        response_body(&landing).contains("<dt>Models</dt><dd>0</dd>"),
        "the overview counts no pair after the disable"
    );
    stop_server(handle, task).await;
}

/// A member manages a personal upstream account on an operator-public
/// instance whose console is disabled: the member surface and its form
/// actions do not depend on the dashboard being enabled.
#[tokio::test]
async fn a_member_self_services_a_personal_upstream_without_the_console() {
    let (directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    eggpool::personal_upstream::set_instance_grant(
        &database,
        &admin.id,
        eggpool::personal_upstream::GrantEffect::Allow,
    )
    .await
    .expect("the instance grants personal-upstream self-service");
    let config_path = directory.path().join("config.toml");
    std::fs::write(&config_path, include_str!("../config.example.toml"))
        .expect("the config fixture is written");
    let mut config = public_config();
    config.dashboard.enabled = false;
    config.dashboard.public = false;
    let (address, handle, task) =
        start_server_with_config_path(&database, config, Some(&config_path)).await;
    let (cookies, csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let origin = format!("http://{address}");

    let page = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains(r#"action="/my-account/upstreams""#),
        "the member's account page renders the personal-upstream form: {body}"
    );

    let secret = "sk-personal-member-sentinel";
    let added = http_request(
        address,
        "POST",
        "/my-account/upstreams",
        &format!("provider=opencode-go&name=personal-member&secret={secret}&csrf={csrf}"),
        Some(&cookies),
        Some(&origin),
        Some(&format!("{origin}/my-account")),
    )
    .await;
    assert_eq!(response_status(&added), 303, "{added}");
    assert_eq!(response_header(&added, "location"), Some("/my-account"));
    assert!(!added.contains(secret));
    assert_eq!(
        eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
            .await
            .expect("bindings are readable")
            .len(),
        1
    );

    let page = http_request(
        address,
        "GET",
        "/my-account",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    let body = response_body(&page);
    assert!(
        body.contains("personal-member"),
        "the bound account is listed: {body}"
    );
    assert!(
        body.contains(r#"action="/my-account/upstreams/remove""#),
        "the bound account offers the remove action: {body}"
    );
    assert!(!body.contains(secret));

    let removed = http_request(
        address,
        "POST",
        "/my-account/upstreams/remove",
        &format!("provider=opencode-go&name=personal-member&csrf={csrf}"),
        Some(&cookies),
        Some(&origin),
        Some(&format!("{origin}/my-account")),
    )
    .await;
    assert_eq!(response_status(&removed), 303, "{removed}");
    assert_eq!(response_header(&removed, "location"), Some("/my-account"));
    assert!(
        eggpool::personal_upstream::list_bindings(&database, Some(&member.id))
            .await
            .expect("bindings are readable")
            .is_empty()
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_member_models_page_shows_published_labels_and_links_only_for_published_models() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_scoped_profile(&database, &admin.id, &member.id, &["model-a", "model-b"]).await;
    seed_named_catalog_model(&database, "model-a", "Published Model A").await;
    seed_named_catalog_model(&database, "model-b", "Unpublished Model B").await;
    seed_named_catalog_model(&database, "model-c", "Hidden Model C").await;
    eggpool::public_offering::add_model(&database, "operator", "model-a")
        .await
        .expect("the offering accepts model-a");
    eggpool::public_offering::add_model(&database, "operator", "model-c")
        .await
        .expect("the offering accepts model-c");

    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    assert_eq!(
        response_header(&page, "content-security-policy"),
        Some(PUBLIC_CSP)
    );
    let body = response_body(&page);
    assert!(
        !body.contains("<script"),
        "the model list is script-free: {body}"
    );
    assert!(
        body.contains("href=\"/site/models/model-a\""),
        "the published model links to its public page: {body}"
    );
    assert!(
        body.contains("Published Model A"),
        "the published display name is visible: {body}"
    );
    assert!(
        body.contains("<code>model-a</code>"),
        "the distinct identifier stays visible: {body}"
    );
    assert!(
        body.contains("<code>model-b</code>"),
        "the non-published authorized model is identifier-only: {body}"
    );
    assert!(
        !body.contains("href=\"/site/models/model-b\""),
        "the non-published model has no public link: {body}"
    );
    assert!(
        !body.contains("Unpublished Model B"),
        "no public fact of a non-published model is shown: {body}"
    );
    assert!(
        !body.contains("model-c") && !body.contains("Hidden Model C"),
        "an unauthorized published model and its facts are absent: {body}"
    );
    assert!(
        body.contains("This list is filtered by your current model policy."),
        "the filtered-list explanation stays: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_member_models_page_escapes_labels_and_encodes_reserved_identifiers() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_scoped_profile(&database, &admin.id, &member.id, &["model-a&b"]).await;
    seed_named_catalog_model(&database, "model-a&b", "Northstar <A&B> \"Quoted\"").await;
    eggpool::public_offering::add_model(&database, "operator", "model-a&b")
        .await
        .expect("the offering accepts the reserved-character model");

    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("href=\"/site/models/model-a%26b\""),
        "the reserved character is percent-encoded in the link: {body}"
    );
    assert!(
        body.contains("<code>model-a&amp;b</code>"),
        "the identifier is escaped once: {body}"
    );
    assert!(
        body.contains("Northstar &lt;A&amp;B&gt; &quot;Quoted&quot;"),
        "the published display name is escaped once: {body}"
    );
    assert!(
        !body.contains("<A&B>"),
        "no raw label markup survives: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_member_models_page_falls_back_to_identifiers_when_publication_read_fails() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let member = register_member(&database).await;
    seed_scoped_profile(&database, &admin.id, &member.id, &["model-a"]).await;
    seed_named_catalog_model(&database, "model-a", "Published Model A").await;
    eggpool::public_offering::add_model(&database, "operator", "model-a")
        .await
        .expect("the offering accepts model-a");

    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    database
        .call(|connection| {
            connection.execute("DROP TABLE public_model_offering", [])?;
            Ok(())
        })
        .await
        .expect("the offering table is removed");

    let page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("My models") && body.contains("<code>model-a</code>"),
        "the page still succeeds with identifier-only entries: {body}"
    );
    assert!(
        !body.contains("href=\"/site/models/model-a\""),
        "a projection read failure emits no link: {body}"
    );
    assert!(
        !body.contains("Published Model A"),
        "a projection read failure invents no display name: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_member_models_page_preserves_the_empty_state_and_explanation() {
    let (_directory, database) = database().await;
    let admin = bootstrap_admin(&database).await;
    seed_member_profile(&database, &admin.id).await;
    seed_runtime_account(&database).await;
    let _member = register_member(&database).await;
    seed_named_catalog_model(&database, "model-a", "Published Model A").await;
    eggpool::public_offering::add_model(&database, "operator", "model-a")
        .await
        .expect("the offering accepts model-a");

    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, _location) =
        sign_in(address, MEMBER, &MEMBER_PASSWORD.replace(' ', "+")).await;
    let page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("No models are available to your account right now."),
        "the existing empty-state paragraph stays: {body}"
    );
    assert!(
        body.contains("Your profile currently permits no available models; ask an admin to review the profile."),
        "the profile explanation stays: {body}"
    );
    assert!(
        !body.contains("href=\"/site/models/model-a\""),
        "an unauthorized model emits no public link: {body}"
    );

    stop_server(handle, task).await;
}

#[tokio::test]
async fn the_admin_console_models_page_uses_the_shared_published_entries_on_a_public_instance() {
    let (_directory, database) = database().await;
    let _admin = bootstrap_admin(&database).await;
    seed_runtime_account(&database).await;
    seed_named_catalog_model(&database, "model-a", "Published Model A").await;
    eggpool::public_offering::add_model(&database, "operator", "model-a")
        .await
        .expect("the offering accepts model-a");

    let (address, handle, task) = start_server(&database, public_config()).await;
    let (cookies, _csrf, location) =
        sign_in(address, "admin", &ADMIN_PASSWORD.replace(' ', "+")).await;
    assert_eq!(location, "/account");
    let page = http_request(
        address,
        "GET",
        "/my-account/models",
        "",
        Some(&cookies),
        None,
        None,
    )
    .await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(
        body.contains("href=\"/static/dashboard.css\""),
        "an administrator keeps the console shell: {body}"
    );
    assert!(
        body.contains(
            "<li><a href=\"/site/models/model-a\">Published Model A</a> <code>model-a</code></li>"
        ),
        "the console branch renders the shared published entry: {body}"
    );
    assert!(
        body.contains("This list is filtered by your current model policy."),
        "the explanation stays on the console branch: {body}"
    );

    stop_server(handle, task).await;
}
