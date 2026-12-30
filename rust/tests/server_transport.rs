//! Real-socket qualification for EggPool's downstream HTTP transport.

use std::{sync::Arc, time::Duration};

use eggpool::{
    Config,
    config::{
        AccountConfig, ModelWirePreference, ProviderAuthConfig, ProviderConfig,
        ProviderStaticModelConfig, ProviderWireSurfaceConfig,
    },
    db::{
        AccountConfig as DbAccountConfig, AccountRepository, Database, DatabaseConfig,
        MigrationRunner,
    },
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ShutdownReason},
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpSocket, TcpStream},
};

async fn runtime_fixture() -> (tempfile::TempDir, Database, ServerRuntime) {
    runtime_fixture_with_body_limit(10 * 1024 * 1024).await
}

async fn runtime_fixture_with_body_limit(
    max_request_body_bytes: u64,
) -> (tempfile::TempDir, Database, ServerRuntime) {
    let (directory, database, runtime, _, _, _) =
        runtime_fixture_with_generation_components(max_request_body_bytes).await;
    (directory, database, runtime)
}

async fn runtime_fixture_with_metering_identity(
    profile: eggpool::deployment::DeploymentProfile,
) -> (
    tempfile::TempDir,
    Database,
    ServerRuntime,
    String,
    String,
    String,
) {
    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let (admin, admin_credential) =
        eggpool::identity::bootstrap_admin(&database, "metering-admin", "temporary-admin-password")
            .await
            .expect("administrator bootstraps");
    let member = eggpool::identity::create_member_without_profile(
        &database,
        &admin.id,
        "metering-member",
        "temporary-member-password",
    )
    .await
    .expect("unprofiled member is created");
    let member_credential = eggpool::identity::issue_personal_api_token(
        &database,
        &admin.id,
        &member.id,
        "metering member",
    )
    .await
    .expect("member credential is issued");

    let mut config = Config::default();
    config.deployment.profile = profile.as_str().to_owned();
    config.server.api_key = Some("test-key-transport".into());
    config.models.startup_refresh = false;
    config.admission_fairness.requests_per_minute_per_principal = None;
    config.admission_fairness.global_requests_per_minute = None;
    if profile.is_operator_public() {
        config.registration.enabled = true;
        config.registration.verification_required = false;
        config.registration.base_url = "https://gateway.example.test".to_owned();
    }
    let provider_id = "m025-fixture";
    let provider = ProviderConfig {
        id: provider_id.to_owned(),
        base_url: "https://upstream.example.invalid/v1".to_owned(),
        accounts: vec![AccountConfig {
            name: "m025-fixture-account".to_owned(),
            api_key: Some("m025-fixture-key".into()),
            redistribution_approved: profile.is_operator_public(),
            ..AccountConfig::default()
        }],
        ..ProviderConfig::default()
    };
    config.providers.insert(provider_id.to_owned(), provider);
    AccountRepository::new(&database)
        .sync_from_config(vec![DbAccountConfig {
            name: "m025-fixture-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: provider_id.to_owned(),
        }])
        .await
        .expect("fixture account synchronizes");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "server-transport-metering".to_owned(),
        1,
    )
    .await
    .expect("initial generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process, Arc::clone(&manager), config);
    (
        directory,
        database,
        runtime,
        member.id,
        member_credential.token,
        admin_credential.token,
    )
}

fn metering_inference_request(token: &str, include_body: bool) -> String {
    let body = r#"{"model":"missing-model","messages":[]}"#;
    format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        if include_body { body } else { "" },
    )
}
async fn runtime_fixture_with_short_window_limit(
    requests_per_minute_per_principal: Option<u32>,
    global_requests_per_minute: Option<u32>,
) -> (tempfile::TempDir, Database, ServerRuntime) {
    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.admission_fairness.requests_per_minute_per_principal = requests_per_minute_per_principal;
    config.admission_fairness.global_requests_per_minute = global_requests_per_minute;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "server-transport-fairness".to_owned(),
        1,
    )
    .await
    .expect("initial generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process, Arc::clone(&manager), config);
    (directory, database, runtime)
}

async fn runtime_fixture_with_generation_components(
    max_request_body_bytes: u64,
) -> (
    tempfile::TempDir,
    Database,
    ServerRuntime,
    ProcessRuntime,
    Arc<RuntimeManager>,
    Config,
) {
    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.server.max_request_body_bytes = max_request_body_bytes;
    config.dashboard.enabled = true;
    config.dashboard.public = false;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "server-transport".to_owned(),
        1,
    )
    .await
    .expect("initial generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process.clone(), Arc::clone(&manager), config.clone());
    (directory, database, runtime, process, manager, config)
}

async fn publish_body_limit(
    process: &ProcessRuntime,
    manager: &Arc<RuntimeManager>,
    mut config: Config,
    max_request_body_bytes: u64,
    generation_id: u64,
) -> Config {
    config.server.max_request_body_bytes = max_request_body_bytes;
    let expected_generation = manager.active_generation().generation_id();
    let candidate = RuntimeGenerationFactory::prepare(
        process,
        config.clone(),
        format!("body-limit-{generation_id}"),
        generation_id,
    )
    .await
    .expect("body-limit generation prepares");
    let mut staged = manager
        .stage(expected_generation, &candidate)
        .expect("body-limit generation stages");
    staged
        .commit_pointer()
        .expect("body-limit generation pointer commits");
    staged.accept().expect("body-limit generation is accepted");
    config
}

async fn runtime_fixture_with_public_body_provider(
    provider_address: std::net::SocketAddr,
    max_request_body_bytes: u64,
    max_tracked_principals: usize,
) -> (
    tempfile::TempDir,
    Database,
    ServerRuntime,
    ProcessRuntime,
    Arc<RuntimeManager>,
    Config,
    String,
    String,
    String,
) {
    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let (admin, admin_credential) =
        eggpool::identity::bootstrap_admin(&database, "body-admin", "temporary-admin-password")
            .await
            .expect("administrator bootstraps");
    let member_a = eggpool::identity::create_member_without_profile(
        &database,
        &admin.id,
        "body-member-a",
        "temporary-member-password",
    )
    .await
    .expect("first member is created");
    let member_a_credential = eggpool::identity::issue_personal_api_token(
        &database,
        &admin.id,
        &member_a.id,
        "body member a",
    )
    .await
    .expect("first member credential is issued");
    let member_b = eggpool::identity::create_member_without_profile(
        &database,
        &admin.id,
        "body-member-b",
        "temporary-member-password",
    )
    .await
    .expect("second member is created");
    let model_policy = eggpool::model_policy::ModelPolicyService::new(database.clone());
    model_policy
        .create_profile(
            "body-fixture-members",
            "Body fixture members",
            "deny",
            eggpool::model_policy::ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .expect("restricted member profile is created");
    model_policy
        .set_profile_rule("body-fixture-members", "body-fixture", "allow", &admin.id)
        .await
        .expect("fixture model is allowed");
    for member_id in [&member_a.id, &member_b.id] {
        model_policy
            .assign_profile(member_id, "body-fixture-members", &admin.id)
            .await
            .expect("member profile is assigned");
    }
    let member_b_credential = eggpool::identity::issue_personal_api_token(
        &database,
        &admin.id,
        &member_b.id,
        "body member b",
    )
    .await
    .expect("second member credential is issued");

    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.server.max_request_body_bytes = max_request_body_bytes;
    config.deployment.capacity = "public".to_owned();
    config.admission_fairness.requests_per_minute_per_principal = Some(60_000);
    config.admission_fairness.global_requests_per_minute = Some(180_000);
    config.admission_fairness.max_tracked_principals = max_tracked_principals;
    config.models.startup_refresh = false;
    let provider_id = "body-fixture";
    let account_names = ["body-fixture-a", "body-fixture-b"];
    let provider = ProviderConfig {
        id: provider_id.to_owned(),
        base_url: format!("http://{provider_address}"),
        protocols: vec!["openai".to_owned()],
        max_connections: 64,
        pool_timeout_s: 1.0,
        accounts: account_names
            .iter()
            .map(|name| AccountConfig {
                name: (*name).to_owned(),
                api_key: Some("body-fixture-key".into()),
                ..AccountConfig::default()
            })
            .collect(),
        static_models: vec![ProviderStaticModelConfig {
            id: "body-fixture".to_owned(),
            protocol: Some("openai".to_owned()),
            ..ProviderStaticModelConfig::default()
        }],
        ..ProviderConfig::default()
    };
    config.providers.insert(provider_id.to_owned(), provider);
    AccountRepository::new(&database)
        .sync_from_config(
            account_names
                .iter()
                .map(|name| DbAccountConfig {
                    name: (*name).to_owned(),
                    api_key_env: String::new(),
                    enabled: true,
                    weight: 1.0,
                    provider_id: provider_id.to_owned(),
                })
                .collect(),
        )
        .await
        .expect("fixture accounts synchronize");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) VALUES ('body-fixture', 'openai', 'body-fixture', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fixture model is catalogued");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "server-transport-body-budget".to_owned(),
        1,
    )
    .await
    .expect("initial generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process.clone(), Arc::clone(&manager), config.clone());
    (
        directory,
        database,
        runtime,
        process,
        manager,
        config,
        admin_credential.token,
        member_a_credential.token,
        member_b_credential.token,
    )
}

async fn held_finite_fixture_provider(
    listener: TcpListener,
    expected_requests: usize,
    arrived: mpsc::UnboundedSender<()>,
    release: watch::Receiver<bool>,
) -> std::io::Result<()> {
    let mut workers = Vec::with_capacity(expected_requests);
    for _ in 0..expected_requests {
        let (mut stream, _) = listener.accept().await?;
        let arrived = arrived.clone();
        let mut release = release.clone();
        workers.push(tokio::spawn(async move {
            let mut request = Vec::new();
            let mut header_end = None;
            while header_end.is_none() {
                let mut buffer = [0_u8; 8192];
                let read = stream.read(&mut buffer).await?;
                if read == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "provider request ended before headers",
                    ));
                }
                request.extend_from_slice(&buffer[..read]);
                header_end = request.windows(4).position(|window| window == b"\r\n\r\n");
            }
            let header_end = header_end.expect("header terminator was observed") + 4;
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
                let mut buffer = [0_u8; 8192];
                let read = stream.read(&mut buffer).await?;
                if read == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "provider request body ended early",
                    ));
                }
                request.extend_from_slice(&buffer[..read]);
            }
            arrived.send(()).map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::BrokenPipe, "test stopped observing provider")
            })?;
            while !*release.borrow() {
                if release.changed().await.is_err() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "test dropped provider release signal",
                    ));
                }
            }
            let payload = br#"{"id":"chatcmpl-body-fixture","object":"chat.completion","model":"body-fixture","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#;
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                payload.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(payload).await?;
            Ok::<(), std::io::Error>(())
        }));
    }
    for worker in workers {
        worker
            .await
            .map_err(|error| std::io::Error::other(error.to_string()))??;
    }
    Ok(())
}

fn padded_chat_body(target_bytes: usize) -> Vec<u8> {
    let prefix = b"{\"model\":\"body-fixture\",\"messages\":[{\"role\":\"user\",\"content\":\"";
    let suffix = b"\"}],\"max_tokens\":1}";
    let filler_bytes = target_bytes
        .checked_sub(prefix.len() + suffix.len())
        .expect("target body fits the fixed chat envelope");
    let mut body = Vec::with_capacity(target_bytes);
    body.extend_from_slice(prefix);
    body.extend(std::iter::repeat_n(b'x', filler_bytes));
    body.extend_from_slice(suffix);
    assert_eq!(body.len(), target_bytes);
    body
}

async fn request_with_body(address: std::net::SocketAddr, token: &str, body: &[u8]) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to listener");
    let head = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .expect("write HTTP headers");
    stream.write_all(body).await.expect("write HTTP body");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(60), stream.read_to_end(&mut response))
        .await
        .expect("response completes within the test deadline")
        .expect("read response");
    String::from_utf8_lossy(&response).into_owned()
}

async fn request(address: std::net::SocketAddr, raw: &[u8]) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to listener");
    stream.write_all(raw).await.expect("write HTTP request");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut response))
        .await
        .expect("response completes")
        .expect("read response");
    String::from_utf8_lossy(&response).into_owned()
}

async fn request_with_write_eof(address: std::net::SocketAddr, raw: &[u8]) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to listener");
    stream
        .write_all(raw)
        .await
        .expect("write malformed request");
    stream
        .shutdown()
        .await
        .expect("signal incomplete request body");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut response))
        .await
        .expect("malformed request closes promptly")
        .expect("read malformed response");
    String::from_utf8_lossy(&response).into_owned()
}

#[tokio::test]
async fn dashboard_timeseries_routes_preserve_auth_and_validate_periods() {
    let (_directory, database, runtime) = runtime_fixture().await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let private = request(
        address,
        b"GET /api/timeseries HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(private.starts_with("HTTP/1.1 401"), "{private}");
    let timeseries = request(address, b"GET /api/timeseries?period=24h HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n").await;
    assert!(timeseries.starts_with("HTTP/1.1 200"), "{timeseries}");
    assert!(
        timeseries.contains("content-type: application/json"),
        "{timeseries}"
    );
    assert!(timeseries.contains("[]"), "{timeseries}");
    let grouped = request(address, b"GET /api/timeseries/grouped?period=24h HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n").await;
    assert!(grouped.starts_with("HTTP/1.1 200"), "{grouped}");
    assert!(grouped.contains("rollup_empty"), "{grouped}");
    let invalid = request(address, b"GET /api/timeseries?period=forever HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n").await;
    assert!(invalid.starts_with("HTTP/1.1 400"), "{invalid}");
    let bounded = request(address, b"GET /api/timeseries/grouped?period=30d&bucket=unknown&group_by=unknown&metric=unknown&limit=999 HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n").await;
    assert!(bounded.starts_with("HTTP/1.1 200"), "{bounded}");
    assert!(bounded.contains("\"bucket\":\"day\""), "{bounded}");
    assert!(
        bounded.contains("\"group_by\":\"provider_model\""),
        "{bounded}"
    );
    assert!(bounded.contains("\"metric\":\"requests\""), "{bounded}");
    assert!(bounded.contains("\"limit\":25"), "{bounded}");

    let accounts = request(address, b"GET /accounts?period=1h&show_disabled=1&theme=Nord HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n").await;
    assert!(accounts.starts_with("HTTP/1.1 200"), "{accounts}");
    assert!(accounts.contains("name=\"show_disabled\""), "{accounts}");
    assert!(accounts.contains("value=\"Nord\""), "{accounts}");
    assert!(accounts.contains("value=\"1h\" selected"), "{accounts}");

    let models = request(address, b"GET /models?availability=available&used=unused&period=7d HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n").await;
    assert!(models.starts_with("HTTP/1.1 200"), "{models}");
    assert!(models.contains("name=\"availability\""), "{models}");
    assert!(models.contains("name=\"used\""), "{models}");
    assert!(models.contains("value=\"available\" selected"), "{models}");
    assert!(models.contains("value=\"7d\" selected"), "{models}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("dashboard server shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn operator_public_member_default_enforces_rate_while_local_and_admin_are_unchanged() {
    let (_directory, database, runtime, member_id, member_token, admin_token) =
        runtime_fixture_with_metering_identity(
            eggpool::deployment::DeploymentProfile::PublicInvited,
        )
        .await;
    let policy = eggpool::model_policy::ModelPolicyService::new(database.clone())
        .snapshot(&member_id)
        .await
        .expect("member policy snapshot loads");
    assert!(!policy.has_profile(), "fixture member has no profile");
    assert!(policy.rate_tier().is_empty(), "member plan tier is empty");
    assert!(
        policy.prepaid_rate_tier().is_empty(),
        "member prepaid tier is empty"
    );
    assert!(
        eggpool::user_budget::UserBudgetService::new(database.clone())
            .rules(&member_id)
            .await
            .expect("member budget rules load")
            .is_empty(),
        "fixture member has no user budget rules"
    );
    assert!(
        eggpool::instance_budget::InstanceBudgetService::new(database.clone())
            .rules()
            .await
            .expect("instance budget rules load")
            .is_empty(),
        "fixture has no instance budget rules"
    );
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    for request_number in 1..=30 {
        let raw = metering_inference_request(&member_token, true);
        let response = request(address, raw.as_bytes()).await;
        assert!(
            !response.starts_with("HTTP/1.1 429"),
            "member request {request_number} is within the public default: {response}"
        );
    }
    let limited_without_body = metering_inference_request(&member_token, false);
    let limited = request(address, limited_without_body.as_bytes()).await;
    assert!(limited.starts_with("HTTP/1.1 429"), "{limited}");
    let retry_after = limited
        .lines()
        .find_map(|line| line.strip_prefix("retry-after:"))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .expect("rate-limit response includes a valid Retry-After");
    assert!(retry_after > 0, "Retry-After is positive: {limited}");
    assert!(limited.contains("short_window_rate_limited"), "{limited}");
    assert!(
        limited.contains("x-eggpool-admission-scope: principal"),
        "{limited}"
    );

    for request_number in 1..=31 {
        let raw = metering_inference_request(&admin_token, true);
        let response = request(address, raw.as_bytes()).await;
        assert!(
            !response.starts_with("HTTP/1.1 429"),
            "public administrator request {request_number} is not subject to the member default: {response}"
        );
    }

    let unchanged = eggpool::model_policy::ModelPolicyService::new(database.clone())
        .snapshot(&member_id)
        .await
        .expect("member policy remains readable");
    assert!(unchanged.rate_tier().is_empty());
    assert!(unchanged.prepaid_rate_tier().is_empty());
    assert!(
        eggpool::user_budget::UserBudgetService::new(database.clone())
            .rules(&member_id)
            .await
            .expect("member budget rules remain readable")
            .is_empty(),
        "requests do not provision member budget rules"
    );
    assert!(
        eggpool::instance_budget::InstanceBudgetService::new(database.clone())
            .rules()
            .await
            .expect("instance budget rules remain readable")
            .is_empty(),
        "requests do not provision instance budget rules"
    );
    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let _ = task.await;
    database.close().await.expect("database closes");

    let (_directory, database, runtime, _member_id, member_token, _admin_token) =
        runtime_fixture_with_metering_identity(eggpool::deployment::DeploymentProfile::Local).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind local listener");
    let address = listener.local_addr().expect("local listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    for request_number in 1..=31 {
        let raw = metering_inference_request(&member_token, true);
        let response = request(address, raw.as_bytes()).await;
        assert!(
            !response.starts_with("HTTP/1.1 429"),
            "local member request {request_number} retains existing behavior: {response}"
        );
    }
    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let _ = task.await;
    database.close().await.expect("local database closes");
}
#[tokio::test]
async fn short_window_fairness_rejects_before_dispatch_and_reports_retry_scope() {
    let (_directory, database, runtime) =
        runtime_fixture_with_short_window_limit(Some(1), None).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let body = br#"{"model":"missing-model","messages":[]}"#;
    let raw = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        std::str::from_utf8(body).expect("fixture JSON")
    );
    let admitted = request(address, raw.as_bytes()).await;
    assert!(admitted.starts_with("HTTP/1.1 503"), "{admitted}");
    assert!(
        admitted.contains("x-eggpool-admission-scope: principal"),
        "{admitted}"
    );
    assert!(
        admitted.contains("x-eggpool-admission-remaining: 0"),
        "{admitted}"
    );

    let limited_without_body = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let limited = request(address, limited_without_body.as_bytes()).await;
    assert!(limited.starts_with("HTTP/1.1 429"), "{limited}");
    assert!(limited.contains("retry-after: 60"), "{limited}");
    assert!(
        limited.contains("x-eggpool-admission-scope: principal"),
        "{limited}"
    );
    assert!(limited.contains("short_window_rate_limited"), "{limited}");
    assert!(
        !limited.contains("x-eggpool-admission-scope: body_"),
        "rate refusal must not use a raw-body scope: {limited}"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    let _ = task.await;
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn public_byte_budget_refuses_one_user_but_admits_another_with_body_scope() {
    const BODY_LIMIT: usize = 2 * 1024 * 1024;
    const HELD_REQUESTS: usize = 32;
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let (arrived_tx, mut arrived_rx) = mpsc::unbounded_channel();
    let (release_tx, release_rx) = watch::channel(false);
    let provider = tokio::spawn(held_finite_fixture_provider(
        provider_listener,
        HELD_REQUESTS + 2,
        arrived_tx,
        release_rx,
    ));
    let (
        _directory,
        database,
        runtime,
        _process,
        _manager,
        _config,
        admin_token,
        member_a_token,
        _member_b_token,
    ) = runtime_fixture_with_public_body_provider(provider_address, BODY_LIMIT as u64, 4).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("HTTP listener address");
    let server = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let large_body = Arc::new(padded_chat_body(BODY_LIMIT));
    let mut held_requests = Vec::with_capacity(HELD_REQUESTS);
    for _ in 0..HELD_REQUESTS {
        let token = admin_token.clone();
        let body = Arc::clone(&large_body);
        held_requests.push(tokio::spawn(async move {
            request_with_body(address, &token, body.as_slice()).await
        }));
    }
    for index in 0..HELD_REQUESTS {
        tokio::time::timeout(Duration::from_secs(30), arrived_rx.recv())
            .await
            .expect("each large request reaches the held upstream")
            .expect("provider arrival channel remains open");
        assert!(index < HELD_REQUESTS);
    }

    // Thirty-two fully retained 2 MiB request bodies fill this authenticated
    // administrator's 64 MiB share while leaving most of the 512 MiB process
    // ceiling unused. The tiny next body is refused by the byte ledger before
    // JSON parsing or provider work.
    let refused = request_with_body(address, &admin_token, b"x").await;
    assert!(refused.starts_with("HTTP/1.1 429"), "{refused}");
    assert!(refused.contains("retry-after: 1"), "{refused}");
    assert!(
        refused.contains("x-eggpool-admission-scope: body_principal"),
        "{refused}"
    );
    assert!(
        refused.contains("principal body budget exhausted")
            && !refused.contains("short_window_rate_limited"),
        "byte refusal is distinct from rate limiting: {refused}"
    );

    // A different authenticated user still has a full share and proceeds while
    // the same user's held upstream requests remain live.
    let small_body =
        br#"{"model":"body-fixture","messages":[{"role":"user","content":"ok"}],"max_tokens":1}"#;
    let other_token = member_a_token.clone();
    let other_request =
        tokio::spawn(async move { request_with_body(address, &other_token, small_body).await });
    tokio::time::timeout(Duration::from_secs(10), arrived_rx.recv())
        .await
        .expect("other principal reaches provider with global headroom")
        .expect("provider arrival channel remains open");

    release_tx
        .send(true)
        .expect("release held finite responses");
    for held in held_requests {
        let response = tokio::time::timeout(Duration::from_secs(60), held)
            .await
            .expect("large request completes after provider release")
            .expect("large request task joins");
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    }
    assert!(
        tokio::time::timeout(Duration::from_secs(60), other_request)
            .await
            .expect("other principal request completes")
            .expect("other principal task joins")
            .starts_with("HTTP/1.1 200"),
        "other user's request succeeds after its body reservation"
    );

    let recovery = request_with_body(address, &admin_token, small_body).await;
    assert!(recovery.starts_with("HTTP/1.1 200"), "{recovery}");
    tokio::time::timeout(Duration::from_secs(30), provider)
        .await
        .expect("held provider completes after all responses")
        .expect("provider task joins")
        .expect("provider requests finish cleanly");
    assert!(handle.request_shutdown(ShutdownReason::Requested));
    tokio::time::timeout(Duration::from_secs(11), server)
        .await
        .expect("HTTP server shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn public_body_key_capacity_refusal_recovers_after_old_reservations_release() {
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let (arrived_tx, mut arrived_rx) = mpsc::unbounded_channel();
    let (release_tx, release_rx) = watch::channel(false);
    let provider = tokio::spawn(held_finite_fixture_provider(
        provider_listener,
        3,
        arrived_tx,
        release_rx,
    ));
    let (
        _directory,
        database,
        runtime,
        process,
        manager,
        mut config,
        admin_token,
        member_a_token,
        member_b_token,
    ) = runtime_fixture_with_public_body_provider(provider_address, 2 * 1024 * 1024, 3).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("HTTP listener address");
    let server = tokio::spawn(async move { runtime.serve_listener(listener).await });

    // Populate all three rate-limit keys, then let each ingress body guard drop.
    let missing_model = br#"{"model":"missing-body-fixture","messages":[]}"#;
    for token in [&admin_token, &member_a_token, &member_b_token] {
        let response = request_with_body(address, token, missing_model).await;
        assert!(
            !response.starts_with("HTTP/1.1 429"),
            "rate admission passes: {response}"
        );
    }

    let small_body =
        br#"{"model":"body-fixture","messages":[{"role":"user","content":"held"}],"max_tokens":1}"#;
    let admin_hold_token = admin_token.clone();
    let held_admin =
        tokio::spawn(
            async move { request_with_body(address, &admin_hold_token, small_body).await },
        );
    let member_hold_token = member_a_token.clone();
    let held_member =
        tokio::spawn(
            async move { request_with_body(address, &member_hold_token, small_body).await },
        );
    for _ in 0..2 {
        tokio::time::timeout(Duration::from_secs(10), arrived_rx.recv())
            .await
            .expect("both other principals hold active body reservations")
            .expect("provider arrival channel remains open");
    }

    // The rate key for member B already exists, so it passes rate admission.
    // The body ledger has two active keys and this new generation captures a
    // cap of two, so only the body-key-capacity guard refuses the request.
    config.admission_fairness.max_tracked_principals = 2;
    let expected_generation = manager.active_generation().generation_id();
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "body-key-capacity-decrease".to_owned(),
        2,
    )
    .await
    .expect("lower body key cap generation prepares");
    let mut staged = manager
        .stage(expected_generation, &candidate)
        .expect("lower body key cap generation stages");
    staged
        .commit_pointer()
        .expect("lower body key cap pointer commits");
    staged
        .accept()
        .expect("lower body key cap generation is accepted");

    let refusal = request_with_body(address, &member_b_token, small_body).await;
    assert!(refusal.starts_with("HTTP/1.1 429"), "{refusal}");
    assert!(refusal.contains("retry-after: 1"), "{refusal}");
    assert!(
        refusal.contains("x-eggpool-admission-scope: body_principal_state_capacity"),
        "{refusal}"
    );
    assert!(
        !refusal.contains("short_window_rate_limited"),
        "the pre-existing rate key avoids rate refusal: {refusal}"
    );

    release_tx
        .send(true)
        .expect("release held finite responses");
    for held in [held_admin, held_member] {
        let response = tokio::time::timeout(Duration::from_secs(30), held)
            .await
            .expect("held request completes after upstream release")
            .expect("held request task joins");
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    }
    let recovery = request_with_body(address, &member_b_token, small_body).await;
    assert!(recovery.starts_with("HTTP/1.1 200"), "{recovery}");
    tokio::time::timeout(Duration::from_secs(30), provider)
        .await
        .expect("provider completes all accepted requests")
        .expect("provider task joins")
        .expect("provider requests finish cleanly");
    assert!(handle.request_shutdown(ShutdownReason::Requested));
    tokio::time::timeout(Duration::from_secs(11), server)
        .await
        .expect("HTTP server shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    database.close().await.expect("database closes");
}

async fn streaming_fixture_provider(
    listener: TcpListener,
    stopped: oneshot::Sender<()>,
) -> std::io::Result<()> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut request = Vec::new();
        let mut header_end = None;
        while header_end.is_none() {
            let mut buffer = [0_u8; 4096];
            let read = stream.read(&mut buffer).await?;
            if read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "provider request ended before headers",
                ));
            }
            request.extend_from_slice(&buffer[..read]);
            header_end = request.windows(4).position(|window| window == b"\r\n\r\n");
        }
        let header_end = header_end.expect("header terminator was observed") + 4;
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
            let mut buffer = [0_u8; 4096];
            let read = stream.read(&mut buffer).await?;
            if read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "provider request body ended early",
                ));
            }
            request.extend_from_slice(&buffer[..read]);
        }
        if String::from_utf8_lossy(&request).contains("\"stream\":false") {
            let payload = br#"{"id":"response-transport","model":"stream-fixture","status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"finite transport answer"}]}],"usage":{"input_tokens":1,"output_tokens":3,"total_tokens":4}}"#;
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                payload.len()
            );
            stream.write_all(head.as_bytes()).await?;
            stream.write_all(payload).await?;
            continue;
        }
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n",
            )
            .await?;
        let payload = format!(
            "event: response.output_text.delta\ndata: {{\"type\":\"response.output_text.delta\",\"delta\":\"{}\"}}\n\n",
            "x".repeat(16 * 1024)
        );
        let chunk_header = format!("{:X}\r\n", payload.len());
        loop {
            if stream.write_all(chunk_header.as_bytes()).await.is_err()
                || stream.write_all(payload.as_bytes()).await.is_err()
                || stream.write_all(b"\r\n").await.is_err()
            {
                let _ = stopped.send(());
                return Ok(());
            }
        }
    }
}

async fn concurrent_streaming_fixture_provider(
    listener: TcpListener,
    stopped: oneshot::Sender<()>,
) -> std::io::Result<()> {
    let mut workers = Vec::new();
    // One provider stream per response held open by the handoff test.
    for _ in 0..33 {
        let (mut stream, _) = listener.accept().await?;
        workers.push(tokio::spawn(async move {
            let mut request = Vec::new();
            let mut header_end = None;
            while header_end.is_none() {
                let mut buffer = [0_u8; 4096];
                let read = stream.read(&mut buffer).await?;
                if read == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "provider request ended before headers",
                    ));
                }
                request.extend_from_slice(&buffer[..read]);
                header_end = request.windows(4).position(|window| window == b"\r\n\r\n");
            }
            let header_end = header_end.expect("header terminator was observed") + 4;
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
                let mut buffer = [0_u8; 4096];
                let read = stream.read(&mut buffer).await?;
                if read == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "provider request body ended early",
                    ));
                }
                request.extend_from_slice(&buffer[..read]);
            }
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n",
                )
                .await?;
            let payload = b"event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"x\"}\n\n";
            stream
                .write_all(format!("{:X}\r\n", payload.len()).as_bytes())
                .await?;
            stream.write_all(payload).await?;
            stream.write_all(b"\r\n").await?;
            stream.flush().await?;
            // Keep the downstream response open until the client disconnects;
            // this makes the handoff boundary observable in the caller test.
            let mut probe = [0_u8; 1];
            while stream.read(&mut probe).await? != 0 {}
            Ok::<(), std::io::Error>(())
        }));
    }
    for worker in workers {
        worker
            .await
            .map_err(|error| std::io::Error::other(error.to_string()))??;
    }
    let _ = stopped.send(());
    Ok(())
}

async fn start_unknown_length_stream_request(
    address: std::net::SocketAddr,
    token: &str,
    body_bytes: usize,
) -> TcpStream {
    let mut client = TcpStream::connect(address)
        .await
        .expect("connect stream client");
    let mut body =
        br#"{"model":"stream-fixture","input":"ping","store":false,"stream":true}"#.to_vec();
    assert!(
        body_bytes >= body.len(),
        "body fixture has the requested capacity"
    );
    body.resize(body_bytes, b' ');
    let headers = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n"
    );
    client
        .write_all(headers.as_bytes())
        .await
        .expect("write request headers");
    client
        .write_all(format!("{:X}\r\n", body.len()).as_bytes())
        .await
        .expect("write chunk header");
    client.write_all(&body).await.expect("write request body");
    client
        .write_all(b"\r\n0\r\n\r\n")
        .await
        .expect("finish chunked request body");
    client
}

async fn read_stream_start(client: &mut TcpStream) -> std::io::Result<String> {
    let mut response_head = Vec::new();
    while !response_head.ends_with(b"\r\n\r\n") {
        let mut byte = [0_u8; 1];
        client.read_exact(&mut byte).await?;
        response_head.push(byte[0]);
    }
    Ok(String::from_utf8_lossy(&response_head).into_owned())
}

async fn read_first_stream_event(client: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut first_event = Vec::new();
    let marker = b"event: response.output_text.delta";
    while !first_event
        .windows(marker.len())
        .any(|window| window == marker)
    {
        let mut byte = [0_u8; 1];
        client.read_exact(&mut byte).await?;
        first_event.push(byte[0]);
    }
    Ok(first_event)
}

#[tokio::test]
async fn production_listener_serves_health_and_preserves_auth_boundary() {
    let (_directory, database, runtime) = runtime_fixture().await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let http10 = request(address, b"GET /v1/healthz HTTP/1.0\r\n\r\n").await;
    assert!(http10.starts_with("HTTP/1.0 200"), "{http10}");

    let inference = request(
        address,
        b"GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(inference.starts_with("HTTP/1.1 401"), "{inference}");

    let authenticated = request(
        address,
        b"GET /api/status HTTP/1.1\r\nHost: localhost\r\nX-API-Key: test-key-transport\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(authenticated.starts_with("HTTP/1.1 200"), "{authenticated}");
    assert!(
        authenticated
            .to_ascii_lowercase()
            .contains("content-type: application/json"),
        "{authenticated}"
    );

    let static_asset = request(
        address,
        b"GET /static/dashboard.css HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(static_asset.starts_with("HTTP/1.1 200"), "{static_asset}");
    assert!(
        static_asset
            .to_ascii_lowercase()
            .contains("content-type: text/css"),
        "{static_asset}"
    );

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport and EggPool shutdown are bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    database
        .close()
        .await
        .expect("database close is idempotent");
}

/// Read exactly one HTTP/1 response from a keep-alive stream, following the
/// response's own framing (Content-Length or chunked). EggServe 0.4 retains
/// known-length framing for exact-size bodies, so callers must not assume
/// chunked encoding.
async fn read_framed_response(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0_u8; 1];
        stream.read_exact(&mut byte).await?;
        head.push(byte[0]);
    }
    let head_text = String::from_utf8_lossy(&head).to_ascii_lowercase();
    let content_length = head_text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().ok())
            .flatten()
    });
    let mut response = head;
    if let Some(length) = content_length {
        let mut body = vec![0_u8; length];
        stream.read_exact(&mut body).await?;
        response.extend_from_slice(&body);
    } else {
        while !response.ends_with(b"\r\n0\r\n\r\n") {
            let mut byte = [0_u8; 1];
            stream.read_exact(&mut byte).await?;
            response.push(byte[0]);
        }
    }
    Ok(response)
}

#[tokio::test]
async fn production_listener_reuses_keep_alive_connection() {
    let (_directory, database, runtime) = runtime_fixture().await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to listener");
    stream
        .write_all(b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .expect("write first keep-alive request");
    let first = tokio::time::timeout(Duration::from_secs(2), read_framed_response(&mut stream))
        .await
        .expect("first response completes")
        .expect("read first response");
    assert!(
        String::from_utf8_lossy(&first).starts_with("HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&first)
    );
    stream
        .write_all(b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .expect("write second keep-alive request");
    let mut second =
        tokio::time::timeout(Duration::from_secs(2), read_framed_response(&mut stream))
            .await
            .expect("second response completes")
            .expect("read second response");
    assert!(
        String::from_utf8_lossy(&second).starts_with("HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&second)
    );

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    tokio::time::timeout(Duration::from_secs(6), stream.read_to_end(&mut second))
        .await
        .expect("idle keep-alive closes during child drain")
        .expect("read transport close");
    tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport and EggPool shutdown are bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn parser_rejections_leave_the_listener_healthy() {
    let (_directory, database, runtime) = runtime_fixture().await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let target = format!(
        "GET /{} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        "x".repeat(16 * 1024 + 1)
    );
    let response = request(address, target.as_bytes()).await;
    assert!(
        !response.starts_with("HTTP/1.1 200"),
        "oversized target accepted"
    );
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let mut many_headers =
        String::from("GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    for index in 0..260 {
        many_headers.push_str(&format!("X-Filler-{index}: x\r\n"));
    }
    many_headers.push_str("\r\n");
    let response = request(address, many_headers.as_bytes()).await;
    assert!(
        !response.starts_with("HTTP/1.1 200"),
        "excessive headers accepted"
    );
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let large_header = format!(
        "GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nX-Large: {}\r\nConnection: close\r\n\r\n",
        "x".repeat(129 * 1024)
    );
    let response = request(address, large_header.as_bytes()).await;
    assert!(
        !response.starts_with("HTTP/1.1 200"),
        "oversized headers accepted"
    );
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let malformed = request_with_write_eof(
        address,
        b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nContent-Length: 10\r\nConnection: close\r\n\r\n{}",
    )
    .await;
    assert!(
        !malformed.starts_with("HTTP/1.1 200"),
        "incomplete body accepted"
    );
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn eggpool_live_body_limit_applies_to_content_length_and_chunked_bodies() {
    let (_directory, database, runtime) = runtime_fixture_with_body_limit(64).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let body = vec![b'x'; 65];
    let content_length = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let response = request(address, content_length.as_bytes()).await;
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let mut chunked = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:X}\r\n",
        body.len()
    )
    .into_bytes();
    chunked.extend_from_slice(&body);
    chunked.extend_from_slice(b"\r\n0\r\n\r\n");
    let response = request(address, &chunked).await;
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    let mut upload = TcpStream::connect(address)
        .await
        .expect("connect incomplete upload");
    upload
        .write_all(
            b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Length: 512\r\n\r\n{\"model\":",
        )
        .await
        .expect("write incomplete upload prefix");
    drop(upload);
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert_eq!(report.body_tasks_at_deadline, 0);
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn aggregate_unknown_body_admission_uses_small_reservation_and_recovers() {
    let (_directory, database, runtime) = runtime_fixture_with_body_limit(64 * 1024 * 1024).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let mut admitted = TcpStream::connect(address)
        .await
        .expect("first upload connects");
    admitted
        .write_all(b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nTransfer-Encoding: chunked\r\n\r\n")
        .await
        .expect("send first upload headers");

    // Missing-length requests take a small initial reservation (not the full
    // limit), so a second concurrent chunked upload is admitted to body
    // reading instead of being rejected pre-read with 503. The terminated
    // empty body fails admission downstream, never with 503.
    let second = request(
        address,
        b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n\r\n",
    )
    .await;
    assert!(!second.starts_with("HTTP/1.1 503"), "{second}");
    assert!(!second.contains("67108864"), "{second}");
    drop(admitted);

    let recovery = request(
        address,
        b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
    )
    .await;
    assert!(!recovery.starts_with("HTTP/1.1 503"), "{recovery}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn body_admission_uses_each_requests_leased_generation_limit() {
    let (_directory, database, runtime, process, manager, config) =
        runtime_fixture_with_generation_components(32).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let config = publish_body_limit(&process, &manager, config, 64, 2).await;
    let increased = vec![b'x'; 40];
    let mut increased_request = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        increased.len()
    )
    .into_bytes();
    increased_request.extend_from_slice(&increased);
    let response = request(address, &increased_request).await;
    assert!(!response.starts_with("HTTP/1.1 413"), "{response}");

    let old_slot = manager.active_slot();
    // The wire-complete response can still own its lease during cleanup.
    // Establish a zero baseline before using the count to witness admission.
    tokio::time::timeout(Duration::from_secs(2), async {
        while old_slot.active_lease_count() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("previous request released its lease");
    let mut admitted = TcpStream::connect(address)
        .await
        .expect("old-generation upload connects");
    admitted
        .write_all(
            b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Length: 64\r\nConnection: close\r\n\r\n",
        )
        .await
        .expect("old-generation headers are sent");
    tokio::time::timeout(Duration::from_secs(2), async {
        while old_slot.active_lease_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("old-generation request acquired its lease before upload");

    let _config = publish_body_limit(&process, &manager, config, 32, 3).await;
    admitted
        .write_all(&[b'x'; 64])
        .await
        .expect("finish the old-generation upload");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), admitted.read_to_end(&mut response))
        .await
        .expect("old-generation request completes")
        .expect("old-generation response reads");
    let response = String::from_utf8_lossy(&response);
    assert!(!response.starts_with("HTTP/1.1 413"), "{response}");

    // The request starts after the 32-byte generation is published, so the
    // active lease enforces that generation's smaller body limit.
    let response = request(
        address,
        b"POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Length: 33\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    assert!(response.contains("Request body too large"), "{response}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn stalled_stream_reader_is_forced_closed_before_shared_resources() {
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let (provider_stopped_tx, provider_stopped_rx) = oneshot::channel();
    let provider = tokio::spawn(streaming_fixture_provider(
        provider_listener,
        provider_stopped_tx,
    ));

    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.models.startup_refresh = false;
    let mut provider_config = ProviderConfig {
        id: "fixture".to_owned(),
        base_url: format!("http://{provider_address}"),
        protocols: vec!["openai".to_owned()],
        accounts: vec![AccountConfig {
            name: "fixture-account".to_owned(),
            api_key: Some("fixture-provider-key".into()),
            ..AccountConfig::default()
        }],
        ..ProviderConfig::default()
    };
    provider_config.wire_surfaces.insert(
        "openai_responses".to_owned(),
        ProviderWireSurfaceConfig {
            path_template: "/responses".to_owned(),
            auth: Some(ProviderAuthConfig::default()),
            ..ProviderWireSurfaceConfig::default()
        },
    );
    provider_config.model_wire.insert(
        "stream-fixture".to_owned(),
        ModelWirePreference {
            preferred_surface: "openai_responses".to_owned(),
            fixed: true,
        },
    );
    provider_config
        .static_models
        .push(ProviderStaticModelConfig {
            id: "stream-fixture".to_owned(),
            protocol: Some("openai".to_owned()),
            ..ProviderStaticModelConfig::default()
        });
    config
        .providers
        .insert("fixture".to_owned(), provider_config.clone());
    AccountRepository::new(&database)
        .sync_from_config(vec![DbAccountConfig {
            name: "fixture-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: "fixture".to_owned(),
        }])
        .await
        .expect("fixture account synchronizes");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) VALUES ('stream-fixture', 'openai', 'fixture', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fixture model is catalogued");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "transport-stream-shutdown".to_owned(),
        1,
    )
    .await
    .expect("streaming generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let finite_body = br#"{"model":"stream-fixture","input":"ping","store":false,"stream":false}"#;
    let mut finite_request = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        finite_body.len()
    )
    .into_bytes();
    finite_request.extend_from_slice(finite_body);
    let finite_response = request(address, &finite_request).await;
    assert!(
        finite_response.starts_with("HTTP/1.1 200"),
        "{finite_response}"
    );
    assert!(
        finite_response.contains("finite transport answer"),
        "{finite_response}"
    );

    let socket = TcpSocket::new_v4().expect("create client socket");
    socket
        .set_recv_buffer_size(1024)
        .expect("constrain stalled client's receive window");
    let mut client = socket.connect(address).await.expect("connect client");
    let body = br#"{"model":"stream-fixture","input":"ping","store":false,"stream":true}"#;
    let request_head = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    client
        .write_all(request_head.as_bytes())
        .await
        .expect("write request headers");
    client.write_all(body).await.expect("write request body");
    let mut response_head = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !response_head.ends_with(b"\r\n\r\n") {
            let mut byte = [0_u8; 1];
            client.read_exact(&mut byte).await?;
            response_head.push(byte[0]);
        }
        std::io::Result::Ok(())
    })
    .await
    .expect("stream response starts before provider completion")
    .expect("read response headers");
    if !String::from_utf8_lossy(&response_head).starts_with("HTTP/1.1 200") {
        let mut error_body = Vec::new();
        let _ =
            tokio::time::timeout(Duration::from_secs(1), client.read_to_end(&mut error_body)).await;
        panic!(
            "{}{}",
            String::from_utf8_lossy(&response_head),
            String::from_utf8_lossy(&error_body)
        );
    }
    let mut first_stream_event = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !first_stream_event
            .windows(b"event: response.output_text.delta".len())
            .any(|window| window == b"event: response.output_text.delta")
        {
            let mut byte = [0_u8; 1];
            client.read_exact(&mut byte).await?;
            first_stream_event.push(byte[0]);
        }
        std::io::Result::Ok(())
    })
    .await
    .expect("first downstream event arrives before provider completion")
    .expect("read first downstream stream event");

    let started = tokio::time::Instant::now();
    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(11), task)
        .await
        .expect("EggServe child and EggPool resources stay within one deadline")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(started.elapsed() <= Duration::from_secs(10));
    assert!(report.database_closed);
    tokio::time::timeout(Duration::from_secs(2), provider_stopped_rx)
        .await
        .expect("stream producer observes downstream cancellation")
        .expect("provider connection closes");
    // The stop signal above already proves the producer observed cancellation;
    // this asserts the task really finished instead of discarding a timeout.
    let _ = tokio::time::timeout(Duration::from_secs(2), provider)
        .await
        .expect("stream producer stops within the deadline")
        .expect("stream producer task does not panic");
    let mut eof = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), client.read_to_end(&mut eof))
        .await
        .expect("stalled downstream socket closes")
        .expect("read client close");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

/// Compact fixture provider: accepts one finite upstream request and returns
/// deterministic remote-compaction replacement material.
struct CompactProviderObserver {
    contacts: Arc<std::sync::atomic::AtomicUsize>,
    captured: tokio::sync::mpsc::UnboundedSender<(Vec<u8>, Vec<u8>)>,
}

async fn compact_fixture_provider(
    listener: TcpListener,
    observer: Option<CompactProviderObserver>,
) -> std::io::Result<()> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        if let Some(observer) = observer.as_ref() {
            observer
                .contacts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let mut request = Vec::new();
        let mut header_end = None;
        while header_end.is_none() {
            let mut buffer = [0_u8; 4096];
            let read = stream.read(&mut buffer).await?;
            if read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "provider request ended before headers",
                ));
            }
            request.extend_from_slice(&buffer[..read]);
            header_end = request.windows(4).position(|window| window == b"\r\n\r\n");
            if request.len() > 64 * 1024 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "provider request headers too large",
                ));
            }
        }
        let header_end = header_end.expect("header terminator was observed") + 4;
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
            let mut buffer = [0_u8; 4096];
            let read = stream.read(&mut buffer).await?;
            if read == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "provider request body ended early",
                ));
            }
            request.extend_from_slice(&buffer[..read]);
        }
        if let Some(observer) = observer.as_ref() {
            let _ = observer.captured.send((
                request[..header_end].to_vec(),
                request[header_end..header_end + content_length].to_vec(),
            ));
        }
        let payload = br#"{"id":"resp-compact-1","object":"response","model":"compact-fixture","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"compact checkpoint summary"}]}],"usage":{"input_tokens":12,"output_tokens":4,"total_tokens":16}}"#;
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            payload.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(payload).await?;
    }
}

async fn compact_capable_runtime(
    provider_address: std::net::SocketAddr,
) -> (tempfile::TempDir, Database, ServerRuntime) {
    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.models.startup_refresh = false;
    let mut provider_config = ProviderConfig {
        id: "fixture".to_owned(),
        base_url: format!("http://{provider_address}"),
        protocols: vec!["openai".to_owned()],
        accounts: vec![AccountConfig {
            name: "fixture-account".to_owned(),
            api_key: Some("fixture-provider-key".into()),
            ..AccountConfig::default()
        }],
        ..ProviderConfig::default()
    };
    provider_config.wire_surfaces.insert(
        "openai_responses".to_owned(),
        ProviderWireSurfaceConfig {
            path_template: "/responses".to_owned(),
            auth: Some(ProviderAuthConfig::default()),
            supports_remote_compaction_v1: true,
            compact_path_template: Some("/responses/compact".to_owned()),
            ..ProviderWireSurfaceConfig::default()
        },
    );
    provider_config.model_wire.insert(
        "compact-fixture".to_owned(),
        ModelWirePreference {
            preferred_surface: "openai_responses".to_owned(),
            fixed: true,
        },
    );
    provider_config
        .static_models
        .push(ProviderStaticModelConfig {
            id: "compact-fixture".to_owned(),
            protocol: Some("openai".to_owned()),
            ..ProviderStaticModelConfig::default()
        });
    config
        .providers
        .insert("fixture".to_owned(), provider_config);
    AccountRepository::new(&database)
        .sync_from_config(vec![DbAccountConfig {
            name: "fixture-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: "fixture".to_owned(),
        }])
        .await
        .expect("fixture account synchronizes");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) VALUES ('compact-fixture', 'openai', 'fixture', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fixture model is catalogued");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "transport-compact".to_owned(),
        1,
    )
    .await
    .expect("compact generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    (
        directory,
        database,
        ServerRuntime::new(process, manager, config),
    )
}

#[tokio::test]
async fn compact_route_shares_generation_admission_and_returns_compact_result() {
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback compact provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let provider = tokio::spawn(compact_fixture_provider(provider_listener, None));

    let (_directory, database, runtime) = compact_capable_runtime(provider_address).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let compact_body = br#"{"model":"compact-fixture","input":"history to compact"}"#;
    let mut compact_request = format!(
        "POST /v1/responses/compact HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        compact_body.len()
    )
    .into_bytes();
    compact_request.extend_from_slice(compact_body);
    let response = request(address, &compact_request).await;
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "compact request did not reach compact application logic: {response}"
    );
    assert!(
        !response.contains("Missing extension") && !response.contains("Missing request extension"),
        "compact request failed on the pre-fix missing GenerationLease path: {response}"
    );
    assert!(
        response.contains("compact checkpoint summary"),
        "compact response did not carry provider replacement material: {response}"
    );

    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    provider.abort();
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn content_encoding_is_rejected_before_provider_contact_and_identity_is_local() {
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let provider_contacts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (captured_tx, mut captured_rx) = tokio::sync::mpsc::unbounded_channel();
    let provider = tokio::spawn(compact_fixture_provider(
        provider_listener,
        Some(CompactProviderObserver {
            contacts: Arc::clone(&provider_contacts),
            captured: captured_tx,
        }),
    ));

    let (_directory, database, runtime) = compact_capable_runtime(provider_address).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let body = br#"{"model":"compact-fixture","input":"history to compact"}"#;
    let build_request = |encoding: Option<&str>| {
        let encoding_header = encoding
            .map(|value| format!("Content-Encoding: {value}\r\n"))
            .unwrap_or_default();
        let mut raw = format!(
            "POST /v1/responses/compact HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\n{encoding_header}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    };

    let response = request(address, &build_request(Some("gzip"))).await;
    assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    assert!(
        response.contains("Request could not be admitted") && response.contains("upstream_error"),
        "refusal keeps the generic admission error shape: {response}"
    );
    assert_eq!(
        provider_contacts.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "gzip is refused before any provider connection"
    );

    for encoding in [None, Some("identity")] {
        let response = request(address, &build_request(encoding)).await;
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(
            response.contains("compact checkpoint summary"),
            "{response}"
        );
        let (forwarded_headers, forwarded_body) =
            tokio::time::timeout(Duration::from_secs(2), captured_rx.recv())
                .await
                .expect("provider captures the admitted request")
                .expect("provider capture channel remains open");
        assert_eq!(
            forwarded_body, body,
            "JSON body remains byte-for-byte unchanged"
        );
        assert!(
            !String::from_utf8_lossy(&forwarded_headers)
                .to_ascii_lowercase()
                .contains("content-encoding:"),
            "content-encoding stays local"
        );
    }
    assert_eq!(
        provider_contacts.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "absent and identity requests each reach the provider"
    );

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    provider.abort();
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn eggserve_040_finite_response_framing_is_valid_without_trailers() {
    let (_directory, database, runtime) = runtime_fixture().await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    let head_end = health.find("\r\n\r\n").expect("health head terminates");
    let head = health[..head_end].to_ascii_lowercase();
    assert!(
        head.contains("content-type: application/json"),
        "health keeps JSON content type: {health}"
    );
    let has_length = head.contains("content-length:");
    let has_chunked = head.contains("transfer-encoding:") && head.contains("chunked");
    assert!(
        has_length ^ has_chunked,
        "finite response carries exactly one framing declaration: {health}"
    );
    assert!(
        !head.contains("trailer"),
        "finite response declares no H1 trailers: {health}"
    );
    let body = &health[head_end + 4..];
    assert!(
        body.contains("\"status\""),
        "finite JSON body is intact: {health}"
    );

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn eggserve_040_streaming_stays_incremental_without_trailers() {
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let (provider_stopped_tx, provider_stopped_rx) = oneshot::channel();
    let provider = tokio::spawn(streaming_fixture_provider(
        provider_listener,
        provider_stopped_tx,
    ));

    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.models.startup_refresh = false;
    let mut provider_config = ProviderConfig {
        id: "fixture".to_owned(),
        base_url: format!("http://{provider_address}"),
        protocols: vec!["openai".to_owned()],
        accounts: vec![AccountConfig {
            name: "fixture-account".to_owned(),
            api_key: Some("fixture-provider-key".into()),
            ..AccountConfig::default()
        }],
        ..ProviderConfig::default()
    };
    provider_config.wire_surfaces.insert(
        "openai_responses".to_owned(),
        ProviderWireSurfaceConfig {
            path_template: "/responses".to_owned(),
            auth: Some(ProviderAuthConfig::default()),
            ..ProviderWireSurfaceConfig::default()
        },
    );
    provider_config.model_wire.insert(
        "stream-fixture".to_owned(),
        ModelWirePreference {
            preferred_surface: "openai_responses".to_owned(),
            fixed: true,
        },
    );
    provider_config
        .static_models
        .push(ProviderStaticModelConfig {
            id: "stream-fixture".to_owned(),
            protocol: Some("openai".to_owned()),
            ..ProviderStaticModelConfig::default()
        });
    config
        .providers
        .insert("fixture".to_owned(), provider_config.clone());
    AccountRepository::new(&database)
        .sync_from_config(vec![DbAccountConfig {
            name: "fixture-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: "fixture".to_owned(),
        }])
        .await
        .expect("fixture account synchronizes");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) VALUES ('stream-fixture', 'openai', 'fixture', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fixture model is catalogued");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "transport-stream-trailer-guard".to_owned(),
        1,
    )
    .await
    .expect("streaming generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let mut client = TcpStream::connect(address).await.expect("connect client");
    let body = br#"{"model":"stream-fixture","input":"ping","store":false,"stream":true}"#;
    let request_head = format!(
        "POST /v1/responses HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    client
        .write_all(request_head.as_bytes())
        .await
        .expect("write request headers");
    client.write_all(body).await.expect("write request body");
    let mut response_head = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !response_head.ends_with(b"\r\n\r\n") {
            let mut byte = [0_u8; 1];
            client.read_exact(&mut byte).await?;
            response_head.push(byte[0]);
        }
        std::io::Result::Ok(())
    })
    .await
    .expect("stream response starts before provider completion")
    .expect("read response headers");
    let head_text = String::from_utf8_lossy(&response_head);
    assert!(head_text.starts_with("HTTP/1.1 200"), "{head_text}");
    let head_lower = head_text.to_ascii_lowercase();
    assert!(
        head_lower.contains("text/event-stream"),
        "SSE keeps event-stream content type: {head_text}"
    );
    assert!(
        head_lower.contains("transfer-encoding:") && head_lower.contains("chunked"),
        "SSE stays incremental/chunked: {head_text}"
    );
    assert!(
        !head_lower.contains("trailer"),
        "SSE declares no H1 trailers without an EggPool declaration: {head_text}"
    );
    let mut first_stream_event = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !first_stream_event
            .windows(b"event: response.output_text.delta".len())
            .any(|window| window == b"event: response.output_text.delta")
        {
            let mut byte = [0_u8; 1];
            client.read_exact(&mut byte).await?;
            first_stream_event.push(byte[0]);
        }
        std::io::Result::Ok(())
    })
    .await
    .expect("first downstream event arrives incrementally")
    .expect("read first downstream stream event");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(11), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    tokio::time::timeout(Duration::from_secs(2), provider_stopped_rx)
        .await
        .expect("stream producer observes downstream cancellation")
        .expect("provider connection closes");
    // The stop signal above already proves the producer observed cancellation;
    // this asserts the task really finished instead of discarding a timeout.
    let _ = tokio::time::timeout(Duration::from_secs(2), provider)
        .await
        .expect("stream producer stops within the deadline")
        .expect("stream producer task does not panic");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn unknown_body_reservation_releases_at_stream_handoff() {
    const BODY_LIMIT: u64 = 64 * 1024 * 1024;
    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind loopback provider");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let (provider_stopped_tx, provider_stopped_rx) = oneshot::channel();
    let provider = tokio::spawn(concurrent_streaming_fixture_provider(
        provider_listener,
        provider_stopped_tx,
    ));

    let directory = tempfile::tempdir().expect("temporary state directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.db")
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
    let (_admin, admin_credential) = eggpool::identity::bootstrap_admin(
        &database,
        "stream-body-admin",
        "temporary-admin-password",
    )
    .await
    .expect("administrator bootstraps");
    let admin_token = admin_credential.token;
    let mut config = Config::default();
    config.server.api_key = Some("test-key-transport".into());
    config.server.max_request_body_bytes = BODY_LIMIT;
    config.deployment.capacity = "public".to_owned();
    config.admission_fairness.global_requests_per_minute = Some(180_000);
    config.models.startup_refresh = false;
    let mut provider_config = ProviderConfig {
        id: "fixture".to_owned(),
        base_url: format!("http://{provider_address}"),
        protocols: vec!["openai".to_owned()],
        max_connections: 64,
        pool_timeout_s: 1.0,
        accounts: ["fixture-account-a", "fixture-account-b"]
            .into_iter()
            .map(|name| AccountConfig {
                name: name.to_owned(),
                api_key: Some("fixture-provider-key".into()),
                ..AccountConfig::default()
            })
            .collect(),
        ..ProviderConfig::default()
    };
    provider_config.wire_surfaces.insert(
        "openai_responses".to_owned(),
        ProviderWireSurfaceConfig {
            path_template: "/responses".to_owned(),
            auth: Some(ProviderAuthConfig::default()),
            ..ProviderWireSurfaceConfig::default()
        },
    );
    provider_config.model_wire.insert(
        "stream-fixture".to_owned(),
        ModelWirePreference {
            preferred_surface: "openai_responses".to_owned(),
            fixed: true,
        },
    );
    provider_config
        .static_models
        .push(ProviderStaticModelConfig {
            id: "stream-fixture".to_owned(),
            protocol: Some("openai".to_owned()),
            ..ProviderStaticModelConfig::default()
        });
    config
        .providers
        .insert("fixture".to_owned(), provider_config);
    AccountRepository::new(&database)
        .sync_from_config(
            ["fixture-account-a", "fixture-account-b"]
                .into_iter()
                .map(|name| DbAccountConfig {
                    name: name.to_owned(),
                    api_key_env: String::new(),
                    enabled: true,
                    weight: 1.0,
                    provider_id: "fixture".to_owned(),
                })
                .collect(),
        )
        .await
        .expect("fixture accounts synchronize");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) VALUES ('stream-fixture', 'openai', 'fixture', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fixture model is catalogued");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "stream-body-reservation".to_owned(),
        1,
    )
    .await
    .expect("streaming generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind HTTP listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    const RETAINED_BODY_BYTES: usize = 2 * 1024 * 1024;
    const HELD_RESPONSE_STREAMS: usize = 32;
    let mut open_streams = Vec::with_capacity(HELD_RESPONSE_STREAMS + 1);
    for stream_index in 0..HELD_RESPONSE_STREAMS {
        let mut stream =
            start_unknown_length_stream_request(address, &admin_token, RETAINED_BODY_BYTES).await;
        let head = tokio::time::timeout(Duration::from_secs(10), read_stream_start(&mut stream))
            .await
            .expect("held response headers arrive")
            .expect("read held response headers");
        assert!(
            head.starts_with("HTTP/1.1 200"),
            "stream {stream_index}: {head}"
        );
        tokio::time::timeout(
            Duration::from_secs(10),
            read_first_stream_event(&mut stream),
        )
        .await
        .expect("held stream emits an event")
        .expect("read held stream event");
        open_streams.push(stream);
    }

    // The default Axum Bytes extractor accepts 2 MiB. Thirty-two such body
    // reservations fill the authenticated admin's 64 MiB share if they were
    // incorrectly held for the lifetime of their still-open response streams.
    let mut probe =
        start_unknown_length_stream_request(address, &admin_token, RETAINED_BODY_BYTES).await;
    let probe_head = tokio::time::timeout(Duration::from_secs(10), read_stream_start(&mut probe))
        .await
        .expect("probe response headers arrive after handler handoff")
        .expect("read probe response headers");
    assert!(probe_head.starts_with("HTTP/1.1 200"), "{probe_head}");
    tokio::time::timeout(Duration::from_secs(10), read_first_stream_event(&mut probe))
        .await
        .expect("probe stream emits an event")
        .expect("read probe stream event");
    open_streams.push(probe);

    drop(open_streams);
    tokio::time::timeout(Duration::from_secs(2), provider_stopped_rx)
        .await
        .expect("provider observes downstream cancellation")
        .expect("provider task stop is signaled");
    tokio::time::timeout(Duration::from_secs(2), provider)
        .await
        .expect("provider workers stop")
        .expect("provider task joins")
        .expect("provider workers finish cleanly");
    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(11), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert!(report.database_closed);
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn body_limit_rejections_use_the_surfaces_error_envelope() {
    // The body-limit rejections answered with a bare `{"detail": …}` body on
    // every surface, so a Messages client saw a shape its SDK cannot parse
    // and no `error.type` for programmatic handling.
    let (_directory, database, runtime) = runtime_fixture_with_body_limit(64).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });
    let over_limit = vec![b'x'; 65];

    for (path, envelope) in [
        ("/v1/messages", r#""type":"error""#),
        ("/v1/chat/completions", r#""type":"upstream_error""#),
    ] {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            over_limit.len()
        )
        .into_bytes();
        raw.extend_from_slice(&over_limit);
        let response = request(address, &raw).await;
        assert!(response.starts_with("HTTP/1.1 413"), "{path}: {response}");
        assert!(
            response.contains("Request body too large"),
            "{path}: {response}"
        );
        assert!(
            response.contains(r#""error""#) && response.contains(envelope),
            "{path} rejected the body without its surface envelope: {response}"
        );
        assert!(
            !response.contains(r#""detail""#),
            "{path} still answers with the raw detail envelope: {response}"
        );
    }

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let _ = tokio::time::timeout(Duration::from_secs(11), task)
        .await
        .expect("server shutdown stays within one deadline")
        .expect("server task joins");
    database
        .close()
        .await
        .expect("database close is idempotent");
}

#[tokio::test]
async fn compact_route_enforces_live_generation_body_ceiling() {
    let (_directory, database, runtime) = runtime_fixture_with_body_limit(64).await;
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind listener");
    let address = listener.local_addr().expect("listener address");
    let task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    // Below the live generation ceiling the request reaches compact
    // application logic: no provider is configured, so the coordinator
    // returns its deterministic application error rather than the Axum
    // missing-extension rejection or a 413.
    let small_body = br#"{"model":"m","input":"h"}"#;
    assert!(small_body.len() < 64, "fixture must stay below the ceiling");
    let mut small_request = format!(
        "POST /v1/responses/compact HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        small_body.len()
    )
    .into_bytes();
    small_request.extend_from_slice(small_body);
    let response = request(address, &small_request).await;
    assert!(
        !response.starts_with("HTTP/1.1 413"),
        "below-limit compact request was body-limited: {response}"
    );
    assert!(
        !response.contains("Missing extension") && !response.contains("Missing request extension"),
        "below-limit compact request missed generation admission: {response}"
    );
    assert!(
        response.contains("No eligible account was available")
            || response.contains("upstream_error"),
        "below-limit compact request did not reach compact logic: {response}"
    );

    // An over-limit Content-Length compact request returns the existing
    // EggPool 413 JSON contract.
    let large_body = vec![b'x'; 65];
    let mut content_length = format!(
        "POST /v1/responses/compact HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        large_body.len()
    )
    .into_bytes();
    content_length.extend_from_slice(&large_body);
    let response = request(address, &content_length).await;
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    assert!(
        response.contains("Request body too large"),
        "over-limit compact request missed the 413 contract: {response}"
    );

    // A chunked compact request crossing the same live ceiling is also 413.
    let mut chunked = b"POST /v1/responses/compact HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-key-transport\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n41\r\n"
        .to_vec();
    chunked.extend_from_slice(&large_body);
    chunked.extend_from_slice(b"\r\n0\r\n\r\n");
    let response = request(address, &chunked).await;
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    assert!(
        response.contains("Request body too large"),
        "chunked over-limit compact request missed the 413 contract: {response}"
    );

    // A healthy request still reaches compact logic afterward: the rejection
    // does not poison the connection or runtime.
    let response = request(address, &small_request).await;
    assert!(
        !response.starts_with("HTTP/1.1 413"),
        "rejection poisoned later compact requests: {response}"
    );
    assert!(
        !response.contains("Missing extension") && !response.contains("Missing request extension"),
        "later compact request missed generation admission: {response}"
    );
    let health = request(
        address,
        b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");

    assert!(handle.request_shutdown(ShutdownReason::Requested));
    let report = tokio::time::timeout(Duration::from_secs(6), task)
        .await
        .expect("transport shutdown is bounded")
        .expect("server task joins")
        .expect("server shuts down cleanly");
    assert_eq!(report.body_tasks_at_deadline, 0);
    database
        .close()
        .await
        .expect("database close is idempotent");
}
