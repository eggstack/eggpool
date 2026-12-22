//! Route-level HTTP tests for the operator credit-grant boundary.
//!
//! These tests drive the shipped router, middleware, body limit, and database
//! through a loopback listener. They do not call the private handler directly
//! and do not construct a parallel router. The only test values are obvious
//! synthetic credentials; no live endpoint or real secret is present.

use std::{path::Path, sync::Arc, time::Duration};

use eggpool::{
    Config,
    billing::ledger,
    config::{PaymentsConfig, SecretString},
    db::{Database, DatabaseConfig, MigrationRunner},
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ServerRuntimeHandle, ShutdownReason},
};
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Barrier,
};

const TEST_GRANT_TOKEN: &str = "test-grant-credential-m011-7f3a9c";
const TEST_WRONG_TOKEN: &str = "test-wrong-credential-m011-1b2c3d";
const TEST_SIGNING_KEY: &str = "test-signing-key-m011-4e5f6a";

async fn open_database(path: &Path) -> Database {
    Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("grant test database opens")
}

async fn open_migrated_database(path: &Path) -> Database {
    let database = open_database(path).await;
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("grant test schema migrates");
    database
}

async fn seed_account(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-1', 'Member One', 'member one', 'member', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-2', 'Member Two', 'member two', 'member', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars) VALUES ('plan-1', 'Team', 20000000, 40000000)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("grant fixture account seeds");
}

fn configured_payments(configured: bool) -> PaymentsConfig {
    PaymentsConfig {
        checkout_base_url: "https://billing.example.test/checkout".to_owned(),
        signing_key: Some(SecretString::from(TEST_SIGNING_KEY)),
        grant_token: configured.then(|| SecretString::from(TEST_GRANT_TOKEN)),
        topup_url: "https://billing.example.test/topup".to_owned(),
        max_amount_microdollars: 50_000_000,
        ..PaymentsConfig::default()
    }
}

struct GrantHttpFixture {
    directory: tempfile::TempDir,
    database: Database,
    address: std::net::SocketAddr,
    handle: ServerRuntimeHandle,
    task: tokio::task::JoinHandle<()>,
}

async fn grant_http_fixture(configured: bool) -> GrantHttpFixture {
    let directory = tempdir().expect("grant HTTP directory");
    let database = open_migrated_database(&directory.path().join("grant-http.sqlite3")).await;
    seed_account(&database).await;

    let process = ProcessRuntime::new(database.clone()).expect("grant process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.billing.allowance_accounting = true;
    config.models.startup_refresh = false;
    config.payments = configured_payments(configured);
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "grant-route".to_owned(), 1)
            .await
            .expect("grant runtime generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("grant generation transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("grant runtime tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("grant loopback listener binds");
    let address = listener.local_addr().expect("grant listener address");
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    GrantHttpFixture {
        directory,
        database,
        address,
        handle,
        task,
    }
}

async fn shutdown_server(fixture: GrantHttpFixture) -> (tempfile::TempDir, Database) {
    let GrantHttpFixture {
        directory,
        database,
        address: _,
        handle,
        task,
    } = fixture;
    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("grant server shutdown is bounded")
        .expect("grant server task joins");
    (directory, database)
}

async fn close_fixture(fixture: GrantHttpFixture) {
    let (_directory, database) = shutdown_server(fixture).await;
    database.close().await.expect("grant database closes");
}

async fn credit_post(
    address: std::net::SocketAddr,
    body: &[u8],
    bearer: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to grant route");
    let mut request = format!(
        "POST /payments/credit HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(token) = bearer {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write grant request headers");
    stream
        .write_all(body)
        .await
        .expect("write grant request body");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response))
        .await
        .expect("grant response is bounded")
        .expect("grant response reads");
    let response = String::from_utf8_lossy(&response).into_owned();
    let status = response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .expect("grant HTTP status is present");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    (status, body)
}

async fn get_path(address: std::net::SocketAddr, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to rendered surface");
    let request = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write rendered request");
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut response))
        .await
        .expect("rendered response is bounded")
        .expect("rendered response reads");
    let status = response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .expect("rendered HTTP status is present");
    (status, response)
}

fn grant_body(reference: &str, amount: i64) -> String {
    topup_grant_body(reference, "user-1", amount)
}

fn topup_grant_body(reference: &str, account_id: &str, amount: i64) -> String {
    serde_json::json!({
        "reference": reference,
        "account_id": account_id,
        "amount_microdollars": amount,
        "purpose": "topup",
    })
    .to_string()
}

fn plan_grant_body(reference: &str, account_id: &str, amount: i64) -> String {
    serde_json::json!({
        "reference": reference,
        "account_id": account_id,
        "amount_microdollars": amount,
        "purpose": "plan",
        "plan_id": "plan-1",
        "period_start": "2020-01-01 00:00:00",
        "period_end": "2999-01-01 00:00:00",
    })
    .to_string()
}

async fn posting_count(database: &Database, reference: &str) -> i64 {
    let reference = reference.to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM billing_ledger_postings
                 WHERE source_kind = 'payment' AND source_id = ?1
                   AND bucket = 'prepaid' AND kind = 'topup'",
                [&reference],
                |row| row.get(0),
            )
        })
        .await
        .expect("posting count reads")
}

async fn posting_count_for_account(database: &Database, reference: &str, account_id: &str) -> i64 {
    let reference = reference.to_owned();
    let account_id = account_id.to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM billing_ledger_postings
                 WHERE account_id = ?1 AND source_kind = 'payment' AND source_id = ?2
                   AND bucket = 'prepaid' AND kind = 'topup'",
                [&account_id, &reference],
                |row| row.get(0),
            )
        })
        .await
        .expect("account-scoped posting count reads")
}

async fn plan_period_count_for_account(
    database: &Database,
    reference: &str,
    account_id: &str,
) -> i64 {
    let reference = reference.to_owned();
    let account_id = account_id.to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM billing_plan_periods
                 WHERE account_id = ?1 AND rail_reference = ?2",
                [&account_id, &reference],
                |row| row.get(0),
            )
        })
        .await
        .expect("account-scoped plan period count reads")
}

async fn plan_period_count(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM billing_plan_periods", [], |row| {
                row.get(0)
            })
        })
        .await
        .expect("plan period count reads")
}

async fn prepaid_balance(database: &Database, account_id: &str) -> i64 {
    ledger::member_balance(database, account_id)
        .await
        .expect("grant balance reads")
        .prepaid_microdollars
}

async fn grant_audit_count(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit
                 WHERE action = 'billing_credit_grant'
                   AND target_kind = 'billing_payment'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("grant audit count reads")
}

async fn rejected_event_count(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(event_count), 0) FROM security_events
                 WHERE event_code = 'payment_grant_rejected'
                   AND outcome = 'denied'
                   AND principal_kind = 'operator_service'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("rejected event count reads")
}

async fn balance(database: &Database) -> i64 {
    ledger::member_balance(database, "user-1")
        .await
        .expect("grant balance reads")
        .prepaid_microdollars
}

#[tokio::test(flavor = "current_thread")]
async fn absent_configuration_omits_the_route_and_keeps_all_state_unchanged() {
    let fixture = grant_http_fixture(false).await;
    let body = grant_body("test-rail-absent", 10_000_000);
    let (status, response_body) = credit_post(fixture.address, body.as_bytes(), None).await;
    assert_eq!(status, 404, "an unconfigured payment section has no route");
    assert!(!response_body.contains(TEST_GRANT_TOKEN));
    assert_eq!(
        posting_count(&fixture.database, "test-rail-absent").await,
        0
    );
    assert_eq!(plan_period_count(&fixture.database).await, 0);
    assert_eq!(grant_audit_count(&fixture.database).await, 0);
    assert_eq!(balance(&fixture.database).await, 0);
    close_fixture(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn missing_and_wrong_credentials_return_401_record_an_audit_event_and_echo_nothing() {
    let fixture = grant_http_fixture(true).await;
    let body = grant_body("test-rail-denied", 10_000_000);

    let (missing_status, missing_body) = credit_post(fixture.address, body.as_bytes(), None).await;
    assert_eq!(missing_status, 401);
    let (wrong_status, wrong_body) =
        credit_post(fixture.address, body.as_bytes(), Some(TEST_WRONG_TOKEN)).await;
    assert_eq!(wrong_status, 401);
    for text in [&missing_body, &wrong_body] {
        assert!(!text.contains(TEST_GRANT_TOKEN));
        assert!(!text.contains(TEST_WRONG_TOKEN));
        assert!(!text.contains(TEST_SIGNING_KEY));
    }
    assert_eq!(
        posting_count(&fixture.database, "test-rail-denied").await,
        0
    );
    assert_eq!(plan_period_count(&fixture.database).await, 0);
    assert_eq!(grant_audit_count(&fixture.database).await, 0);
    assert_eq!(balance(&fixture.database).await, 0);

    // Rendered surfaces touched by the route do not carry the synthetic
    // credential either.
    let (_, login_page) = get_path(fixture.address, "/login").await;
    let (_, site_page) = get_path(fixture.address, "/site").await;
    for page in [&login_page, &site_page] {
        assert!(!page.contains(TEST_GRANT_TOKEN));
        assert!(!page.contains(TEST_SIGNING_KEY));
    }

    // Shutdown flushes the bounded security-event buffer and then closes the
    // server's own database handle; reopen the SQLite file to read the flushed
    // aggregate.
    let (directory, database) = shutdown_server(fixture).await;
    drop(database);
    let reopened = open_database(&directory.path().join("grant-http.sqlite3")).await;
    assert_eq!(rejected_event_count(&reopened).await, 2);
    let audit_text: String = reopened
        .call(|connection| {
            connection.query_row(
                "SELECT COALESCE(group_concat(event_code || ':' || outcome || ':' || principal_kind, ','), '')
                 FROM security_events",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("security event rows read");
    assert!(!audit_text.contains(TEST_GRANT_TOKEN));
    assert!(!audit_text.contains(TEST_WRONG_TOKEN));
    let _ = reopened.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn oversized_unknown_and_malformed_payloads_are_refused_before_any_state_change() {
    let fixture = grant_http_fixture(true).await;

    let mut oversized = grant_body("test-rail-oversized", 10_000_000);
    while oversized.len() <= eggpool::billing::payments::GRANT_PAYLOAD_MAX {
        oversized.push(' ');
    }
    let (oversized_status, oversized_body) = credit_post(
        fixture.address,
        oversized.as_bytes(),
        Some(TEST_GRANT_TOKEN),
    )
    .await;
    assert_eq!(oversized_status, 413);

    let unknown = r#"{"reference":"test-rail-unknown","account_id":"user-1","amount_microdollars":10000000,"purpose":"topup","unexpected_field":"test-unknown-value"}"#;
    let (unknown_status, unknown_body) =
        credit_post(fixture.address, unknown.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(unknown_status, 400);
    assert!(!unknown_body.contains("unexpected_field"));
    assert!(!unknown_body.contains("test-unknown-value"));

    let malformed = b"{ not json";
    let (malformed_status, malformed_body) =
        credit_post(fixture.address, malformed, Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(malformed_status, 400);
    assert!(!malformed_body.contains("not json"));

    for body in [&oversized_body, &unknown_body, &malformed_body] {
        assert!(!body.contains(TEST_GRANT_TOKEN));
        assert!(!body.contains(TEST_SIGNING_KEY));
    }
    assert_eq!(
        posting_count(&fixture.database, "test-rail-oversized").await,
        0
    );
    assert_eq!(
        posting_count(&fixture.database, "test-rail-unknown").await,
        0
    );
    assert_eq!(plan_period_count(&fixture.database).await, 0);
    assert_eq!(grant_audit_count(&fixture.database).await, 0);
    assert_eq!(balance(&fixture.database).await, 0);
    close_fixture(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn valid_replay_and_conflicting_confirmations_post_exactly_once() {
    let fixture = grant_http_fixture(true).await;
    let reference = "test-rail-valid";
    let first = grant_body(reference, 10_000_000);

    let (applied_status, applied_body) =
        credit_post(fixture.address, first.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(applied_status, 200);
    let applied: serde_json::Value =
        serde_json::from_str(&applied_body).expect("applied response is JSON");
    assert_eq!(applied["status"], "applied");
    assert_eq!(posting_count(&fixture.database, reference).await, 1);
    assert_eq!(plan_period_count(&fixture.database).await, 0);
    assert_eq!(grant_audit_count(&fixture.database).await, 1);
    assert_eq!(balance(&fixture.database).await, 10_000_000);

    let (replay_status, replay_body) =
        credit_post(fixture.address, first.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(replay_status, 200);
    let replay: serde_json::Value =
        serde_json::from_str(&replay_body).expect("replay response is JSON");
    assert_eq!(replay["status"], "replayed");
    assert_eq!(posting_count(&fixture.database, reference).await, 1);
    assert_eq!(grant_audit_count(&fixture.database).await, 1);
    assert_eq!(balance(&fixture.database).await, 10_000_000);

    let conflict = grant_body(reference, 20_000_000);
    let (conflict_status, conflict_body) =
        credit_post(fixture.address, conflict.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(conflict_status, 409);
    assert!(!conflict_body.contains(TEST_GRANT_TOKEN));
    assert!(!conflict_body.contains(TEST_SIGNING_KEY));
    assert_eq!(posting_count(&fixture.database, reference).await, 1);
    assert_eq!(grant_audit_count(&fixture.database).await, 1);
    assert_eq!(balance(&fixture.database).await, 10_000_000);
    close_fixture(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn payment_replay_keys_are_account_and_purpose_scoped() {
    let fixture = grant_http_fixture(true).await;
    let reference = "test-rail-account-purpose-scope";

    for account_id in ["user-1", "user-2"] {
        let body = topup_grant_body(reference, account_id, 10_000_000);
        let (status, response_body) =
            credit_post(fixture.address, body.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
        assert_eq!(status, 200);
        let response: serde_json::Value =
            serde_json::from_str(&response_body).expect("top-up response is JSON");
        assert_eq!(response["status"], "applied");
    }
    for account_id in ["user-1", "user-2"] {
        let body = topup_grant_body(reference, account_id, 10_000_000);
        let (status, response_body) =
            credit_post(fixture.address, body.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
        assert_eq!(status, 200);
        let response: serde_json::Value =
            serde_json::from_str(&response_body).expect("top-up replay response is JSON");
        assert_eq!(response["status"], "replayed");
    }

    // The same rail reference in the same account is a separate plan purpose,
    // and the plan reference is independently scoped to the second account.
    for account_id in ["user-1", "user-2"] {
        let body = plan_grant_body(reference, account_id, 20_000_000);
        let (status, response_body) =
            credit_post(fixture.address, body.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
        assert_eq!(status, 200);
        let response: serde_json::Value =
            serde_json::from_str(&response_body).expect("plan response is JSON");
        assert_eq!(response["status"], "applied");
    }

    let replay = plan_grant_body(reference, "user-1", 20_000_000);
    let (replay_status, replay_body) =
        credit_post(fixture.address, replay.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(replay_status, 200);
    let replay: serde_json::Value =
        serde_json::from_str(&replay_body).expect("plan replay response is JSON");
    assert_eq!(replay["status"], "replayed");

    let conflict = plan_grant_body(reference, "user-1", 10_000_000);
    let (conflict_status, _) =
        credit_post(fixture.address, conflict.as_bytes(), Some(TEST_GRANT_TOKEN)).await;
    assert_eq!(
        conflict_status, 409,
        "changed amount conflicts within a purpose"
    );

    assert_eq!(
        posting_count_for_account(&fixture.database, reference, "user-1").await,
        1
    );
    assert_eq!(
        posting_count_for_account(&fixture.database, reference, "user-2").await,
        1
    );
    assert_eq!(
        plan_period_count_for_account(&fixture.database, reference, "user-1").await,
        1
    );
    assert_eq!(
        plan_period_count_for_account(&fixture.database, reference, "user-2").await,
        1
    );
    assert_eq!(plan_period_count(&fixture.database).await, 2);
    assert_eq!(
        prepaid_balance(&fixture.database, "user-1").await,
        10_000_000
    );
    assert_eq!(
        prepaid_balance(&fixture.database, "user-2").await,
        10_000_000
    );
    close_fixture(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn concurrent_duplicate_confirmations_post_once() {
    let fixture = grant_http_fixture(true).await;
    let address = fixture.address;
    let body = Arc::new(grant_body("test-rail-concurrent", 10_000_000));
    let barrier = Arc::new(Barrier::new(3));

    let first = {
        let body = Arc::clone(&body);
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            credit_post(address, body.as_bytes(), Some(TEST_GRANT_TOKEN)).await
        })
    };
    let second = {
        let body = Arc::clone(&body);
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            credit_post(address, body.as_bytes(), Some(TEST_GRANT_TOKEN)).await
        })
    };
    barrier.wait().await;
    let (first, second) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(first, second)
    })
    .await
    .expect("concurrent confirmations complete");
    let first = first.expect("first confirmation joins");
    let second = second.expect("second confirmation joins");
    assert_eq!((first.0, second.0), (200, 200));
    let first: serde_json::Value = serde_json::from_str(&first.1).expect("first response is JSON");
    let second: serde_json::Value =
        serde_json::from_str(&second.1).expect("second response is JSON");
    let statuses = [first["status"].as_str(), second["status"].as_str()];
    assert!(statuses.contains(&Some("applied")));
    assert!(statuses.contains(&Some("replayed")));
    assert_eq!(
        posting_count(&fixture.database, "test-rail-concurrent").await,
        1
    );
    assert_eq!(grant_audit_count(&fixture.database).await, 1);
    assert_eq!(balance(&fixture.database).await, 10_000_000);
    close_fixture(fixture).await;
}

#[test]
fn configuration_diagnostics_redact_payment_secrets() {
    let directory = tempdir().expect("grant diagnostic directory");
    let path = directory.path().join("config.toml");
    let config = Config {
        payments: configured_payments(true),
        ..Config::default()
    };
    std::fs::write(
        &path,
        toml::to_string(&config).expect("payment config serializes"),
    )
    .expect("payment config writes");

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_eggpool"))
        .arg("--config")
        .arg(&path)
        .arg("check-config")
        .output()
        .expect("check-config runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}{stderr}");
    assert!(output.status.success(), "check-config failed: {combined}");
    assert!(
        stdout.contains("Payments: configured (checkout, grants, auto top-up)"),
        "{stdout}"
    );
    for secret in [
        TEST_GRANT_TOKEN,
        TEST_WRONG_TOKEN,
        TEST_SIGNING_KEY,
        "billing.example.test",
    ] {
        assert!(
            !combined.contains(secret),
            "check-config echoed a payment credential, endpoint, or signing key"
        );
    }
}
