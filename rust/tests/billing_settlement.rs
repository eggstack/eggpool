use std::{
    collections::HashSet,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use clap::Parser;
use eggpool::{
    Cli, Config,
    billing::{
        delivery,
        tariff::{self, TariffPrice},
    },
    config::{
        AccountConfig, BillingConfig, ProviderAuthConfig, ProviderConfig, ProviderStaticModelConfig,
    },
    db::{
        AccountConfig as DbAccountConfig, AccountRepository, Database, DatabaseConfig,
        MigrationRunner,
    },
    identity,
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ServerRuntimeHandle, ShutdownReason},
};
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot, watch},
};

type SettlementDeliveryRow = (String, String, i64, Option<String>, Option<String>, i64);

async fn open_migrated_database(path: &Path) -> Database {
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("billing database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("billing schema migrates");
    database
}

async fn insert_settlement(database: &Database, id: &str, created_at: &str, state: &str) {
    let id = id.to_owned();
    let created_at = created_at.to_owned();
    let state = state.to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO billing_settlements
                 (settlement_id, request_id, user_id, plan_id, plan_assignment_version,
                  tariff_revision, input_tokens, output_tokens, cache_read_tokens,
                  cache_write_tokens, reasoning_tokens, input_price, output_price,
                  cache_read_price, cache_write_price, amount_microdollars, currency, free, created_at)
                 VALUES (?1, ?2, 'user-1', NULL, NULL, 1, 10, 20, 0, 0, 0,
                         1000000, 1000000, 0, 0, 30, 'USD', 0, ?3)",
                (&id, format!("request-{id}"), &created_at),
            )?;
            connection.execute(
                "INSERT INTO billing_settlement_delivery
                 (settlement_id, state, attempts, cycle_started_at, next_attempt_at)
                 VALUES (?1, ?2, 2, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)",
                (&id, &state),
            )?;
            Ok(())
        })
        .await
        .expect("settlement fixture inserted");
}

#[tokio::test(flavor = "current_thread")]
async fn tariff_revision_export_range_retry_and_audit_are_bounded() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;

    let first_revision = tariff::set_path(
        &database,
        TariffPrice {
            provider_id: "provider-a".to_owned(),
            model_id: "model-a".to_owned(),
            input_price: 10,
            output_price: 20,
            cache_read_price: 0,
            cache_write_price: 0,
            free: false,
        },
        "admin-1",
    )
    .await
    .expect("tariff revision writes");
    assert_eq!(first_revision, 1);
    let (revision, tariffs) = tariff::list(&database).await.expect("current tariff reads");
    assert_eq!(revision, 1);
    assert_eq!(tariffs.len(), 1);

    insert_settlement(
        &database,
        "00000000000000000000000000000001",
        "2026-01-01 00:00:00",
        "delivered",
    )
    .await;
    insert_settlement(
        &database,
        "00000000000000000000000000000002",
        "2026-01-02 00:00:00",
        "failed",
    )
    .await;
    let all_first = delivery::export_jsonl(&database, 2)
        .await
        .expect("export succeeds");
    let all_second = delivery::export_jsonl(&database, 2)
        .await
        .expect("export is repeatable");
    assert_eq!(all_first, all_second, "export is byte-stable");
    assert_eq!(all_first.lines().count(), 2);
    assert!(!all_first.contains("Bearer"));
    assert!(!all_first.contains("\"token\""));
    assert!(!all_first.contains("api_key"));

    let range = delivery::export_jsonl_range(&database, 10, Some("2026-01-02"), Some("2026-01-02"))
        .await
        .expect("date range exports");
    assert_eq!(range.lines().count(), 1);
    assert!(range.contains("00000000000000000000000000000002"));
    assert!(
        delivery::export_jsonl_range(&database, 10, Some("not-a-date"), None)
            .await
            .is_err()
    );
    assert!(
        delivery::export_jsonl_range(&database, 10, Some("2026-01-03"), Some("2026-01-01"),)
            .await
            .is_err()
    );

    let before_retry = range.lines().next().expect("one row").to_owned();
    assert_eq!(
        delivery::retry(&database, "00000000000000000000000000000002", "admin-1",)
            .await
            .expect("manual retry is audited"),
        delivery::RetryOutcome::Reopened,
        "a failed settlement is reopened",
    );
    let (state, attempts, manual_retries): (String, i64, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT state, attempts, manual_retries FROM billing_settlement_delivery
                 WHERE settlement_id = '00000000000000000000000000000002'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("delivery row reloads");
    assert_eq!(
        (state.as_str(), attempts, manual_retries),
        ("pending", 0, 1)
    );
    let after_retry =
        delivery::export_jsonl_range(&database, 10, Some("2026-01-02"), Some("2026-01-02"))
            .await
            .expect("retried row exports");
    let after_value: serde_json::Value =
        serde_json::from_str(after_retry.lines().next().unwrap()).expect("JSONL row parses");
    let before_value: serde_json::Value =
        serde_json::from_str(&before_retry).expect("old row parses");
    for key in [
        "settlement_id",
        "request_id",
        "amount_microdollars",
        "tariff_revision",
    ] {
        assert_eq!(
            before_value[key], after_value[key],
            "contract field {key} is unchanged"
        );
    }
    let audit_count: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'billing_settlement_retry'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("retry audit count reads");
    assert_eq!(audit_count, 1);

    // A second click on a settlement that is no longer failed is reported, never
    // implied as a redelivery, and still audited (plan 6.6: two clicks, two rows).
    assert_eq!(
        delivery::retry(&database, "00000000000000000000000000000002", "admin-1")
            .await
            .expect("second retry answers"),
        delivery::RetryOutcome::NotFailed,
    );
    assert_eq!(
        delivery::retry(&database, "000000000000000000000000000000ff", "admin-1")
            .await
            .expect("unknown settlement answers"),
        delivery::RetryOutcome::NotFound,
    );
    let audit_count: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'billing_settlement_retry'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("retry audit count reads");
    assert_eq!(audit_count, 2, "every click on an existing row is audited");
    let (state, attempts): (String, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT state, attempts FROM billing_settlement_delivery
                 WHERE settlement_id = '00000000000000000000000000000002'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("delivery row reloads");
    assert_eq!(
        (state.as_str(), attempts),
        ("pending", 0),
        "a non-failed row is not reset"
    );

    let _ = database.close().await;
    drop(directory);
}

async fn read_receiver_request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    let mut head = Vec::new();
    loop {
        let mut byte = [0_u8; 1];
        stream
            .read_exact(&mut byte)
            .await
            .expect("request header byte");
        head.push(byte[0]);
        assert!(head.len() <= 16 * 1024, "bounded request headers");
        if head.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let header = String::from_utf8(head).expect("HTTP headers are UTF-8");
    let content_length = header
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().expect("content length"))
        })
        .unwrap_or(0);
    let mut body = vec![0_u8; content_length];
    stream.read_exact(&mut body).await.expect("request body");
    (header, body)
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_retry_reuses_contract_headers_and_identical_body() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let settlement_id = "00000000000000000000000000000003";
    insert_settlement(&database, settlement_id, "2026-01-03 00:00:00", "pending").await;

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let receiver = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (status, body) in [
            ("503 Service Unavailable", r#"{"error":"retry"}"#),
            ("201 Created", r#"{"reference":"receiver-123"}"#),
        ] {
            let (mut stream, _) = listener.accept().await.expect("delivery connection");
            let request = read_receiver_request(&mut stream).await;
            requests.push(request);
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("receiver response");
        }
        requests
    });

    let config = BillingConfig {
        endpoint: format!("http://{address}/settlements"),
        token: Some("billing-test-token".into()),
        ..BillingConfig::default()
    };
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    delivery::run_pass(&database, &client)
        .await
        .expect("first delivery pass");
    let after_failure: (String, i64, Option<String>) = database
        .call(|connection| {
            connection.query_row(
                "SELECT state, attempts, last_outcome FROM billing_settlement_delivery
                 WHERE settlement_id = '00000000000000000000000000000003'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("pending delivery state reads");
    assert_eq!(
        after_failure,
        ("pending".to_owned(), 3, Some("http_retryable".to_owned()))
    );

    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_settlement_delivery SET next_attempt_at = CURRENT_TIMESTAMP
                 WHERE settlement_id = '00000000000000000000000000000003'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("make retry due without waiting");
    delivery::run_pass(&database, &client)
        .await
        .expect("retry delivery pass");

    let delivered: (String, i64, Option<String>, Option<String>) = database
        .call(|connection| {
            connection.query_row(
                "SELECT state, attempts, last_outcome, reference FROM billing_settlement_delivery
                 WHERE settlement_id = '00000000000000000000000000000003'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
        })
        .await
        .expect("delivered state reads");
    assert_eq!(
        delivered,
        (
            "delivered".to_owned(),
            4,
            Some("delivered".to_owned()),
            Some("receiver-123".to_owned())
        )
    );

    let requests = receiver.await.expect("receiver task completes");
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].1, requests[1].1, "retry body is byte-identical");
    let first_headers = requests[0].0.to_ascii_lowercase();
    let retry_headers = requests[1].0.to_ascii_lowercase();
    for headers in [&first_headers, &retry_headers] {
        assert!(headers.contains("authorization: bearer billing-test-token"));
        assert!(headers.contains("content-type: application/json"));
        assert!(headers.contains(&format!("idempotency-key: {settlement_id}")));
        assert!(headers.contains("eggpool-contract: 1"));
    }
    let contract: serde_json::Value =
        serde_json::from_slice(&requests[0].1).expect("contract JSON");
    assert_eq!(contract["settlement_id"], settlement_id);
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_attempt_and_age_limits_terminalize_pending_rows() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let attempt_id = "00000000000000000000000000000005";
    insert_settlement(&database, attempt_id, "2026-01-05 00:00:00", "pending").await;
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE billing_settlement_delivery SET attempts = 9, next_attempt_at = CURRENT_TIMESTAMP
                 WHERE settlement_id = ?1",
                [attempt_id],
            )?;
            Ok(())
        })
        .await
        .expect("set row to its final attempt");

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let receiver = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("delivery connection");
        let _ = read_receiver_request(&mut stream).await;
        stream
            .write_all(
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("receiver response");
    });
    let config = BillingConfig {
        endpoint: format!("http://{address}/settlements"),
        token: Some("billing-test-token".into()),
        ..BillingConfig::default()
    };
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    delivery::run_pass(&database, &client)
        .await
        .expect("final attempt pass");
    receiver.await.expect("receiver finishes");
    let attempt_result: (String, i64, Option<String>) = database
        .call(|connection| {
            connection.query_row(
                "SELECT state, attempts, last_outcome FROM billing_settlement_delivery
                 WHERE settlement_id = '00000000000000000000000000000005'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("final attempt result reads");
    assert_eq!(
        attempt_result,
        ("failed".to_owned(), 10, Some("http_retryable".to_owned()))
    );

    let expired_id = "00000000000000000000000000000006";
    insert_settlement(&database, expired_id, "2026-01-06 00:00:00", "pending").await;
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE billing_settlement_delivery
                 SET cycle_started_at = datetime('now', '-8 days'), next_attempt_at = CURRENT_TIMESTAMP
                 WHERE settlement_id = ?1",
                [expired_id],
            )?;
            Ok(())
        })
        .await
        .expect("expire the retry cycle");
    delivery::run_pass(&database, &client)
        .await
        .expect("expired cycle terminalizes without network");
    let expired_result: (String, i64, Option<String>) = database
        .call(|connection| {
            connection.query_row(
                "SELECT state, attempts, last_outcome FROM billing_settlement_delivery
                 WHERE settlement_id = '00000000000000000000000000000006'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("expired cycle result reads");
    assert_eq!(
        expired_result,
        ("failed".to_owned(), 3, Some("cycle_expired".to_owned()))
    );
    let _ = database.close().await;
    drop(directory);
}

fn response_cookie(response: &str, name: &str) -> String {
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
        .expect("response cookie is set")
}

async fn dashboard_request(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: &str,
) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("dashboard connection");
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
    request.push_str(&format!(
        "Origin: {origin}\r\nReferer: {origin}{path}\r\n\r\n{body}"
    ));
    stream
        .write_all(request.as_bytes())
        .await
        .expect("dashboard request writes");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("dashboard response reads");
    response
}

async fn shutdown_dashboard(handle: ServerRuntimeHandle, task: tokio::task::JoinHandle<()>) {
    handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("dashboard server shuts down")
        .expect("dashboard server task joins");
}

#[tokio::test(flavor = "current_thread")]
async fn billing_admin_routes_render_and_fence_mutations_with_audit() {
    let directory = tempdir().expect("temporary admin directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    identity::mark_fresh_uninitialized(&database)
        .await
        .expect("fresh identity state");
    let (admin, _) =
        identity::bootstrap_admin(&database, "admin", "M007 strong admin password passphrase")
            .await
            .expect("bootstrap admin");
    identity::enable_managed(&database, &admin.id)
        .await
        .expect("enable managed mode");
    let settlement_id = "00000000000000000000000000000004";
    insert_settlement(&database, settlement_id, "2026-01-04 00:00:00", "failed").await;

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = eggpool::Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "billing-admin-test".to_owned(),
        1,
    )
    .await
    .expect("runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("initial tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("dashboard listener");
    let address = listener.local_addr().expect("dashboard address");
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    let origin = format!("http://{address}");

    let signed_in = dashboard_request(
        address,
        "POST",
        "/login",
        "username=admin&password=M007+strong+admin+password+passphrase",
        None,
        &origin,
    )
    .await;
    assert!(signed_in.starts_with("HTTP/1.1 303"), "{signed_in}");
    let session = response_cookie(&signed_in, "eggpool_session");
    let csrf = response_cookie(&signed_in, "eggpool_csrf");
    let cookies = format!("eggpool_session={session}; eggpool_csrf={csrf}");

    let page = dashboard_request(
        address,
        "GET",
        "/admin/billing",
        "",
        Some(&cookies),
        &origin,
    )
    .await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    for visible in [
        "Current tariff",
        "Recent settlements",
        settlement_id,
        "failed",
    ] {
        assert!(
            page.contains(visible),
            "billing page omits {visible}: {page}"
        );
    }

    let forged_tariff = "provider_id=provider-a&model_id=model-a&input_price=10&output_price=20&cache_read_price=0&cache_write_price=0&csrf=forged";
    let rejected_tariff = dashboard_request(
        address,
        "POST",
        "/admin/billing/tariff",
        forged_tariff,
        Some(&cookies),
        &origin,
    )
    .await;
    assert!(
        rejected_tariff.starts_with("HTTP/1.1 403"),
        "{rejected_tariff}"
    );
    let tariff_before: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT revision FROM billing_tariff_state WHERE id = 1",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("tariff revision reads");
    assert_eq!(tariff_before, 0, "forged CSRF did not mutate the tariff");

    let tariff_form = format!(
        "provider_id=provider-a&model_id=model-a&input_price=10&output_price=20&cache_read_price=0&cache_write_price=0&csrf={csrf}"
    );
    let accepted_tariff = dashboard_request(
        address,
        "POST",
        "/admin/billing/tariff",
        &tariff_form,
        Some(&cookies),
        &origin,
    )
    .await;
    assert!(
        accepted_tariff.starts_with("HTTP/1.1 303"),
        "{accepted_tariff}"
    );
    let tariff_audit: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'billing_tariff_update'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("tariff audit count reads");
    assert_eq!(tariff_audit, 1);

    let retry_path = format!("/admin/billing/settlements/{settlement_id}/retry");
    let rejected_retry = dashboard_request(
        address,
        "POST",
        &retry_path,
        "csrf=forged",
        Some(&cookies),
        &origin,
    )
    .await;
    assert!(
        rejected_retry.starts_with("HTTP/1.1 403"),
        "{rejected_retry}"
    );
    let retry_state: String = database
        .call(move |connection| {
            connection.query_row(
                "SELECT state FROM billing_settlement_delivery WHERE settlement_id = ?1",
                [settlement_id],
                |row| row.get(0),
            )
        })
        .await
        .expect("failed state reads");
    assert_eq!(
        retry_state, "failed",
        "forged CSRF leaves delivery state alone"
    );

    let accepted_retry = dashboard_request(
        address,
        "POST",
        &retry_path,
        &format!("csrf={csrf}"),
        Some(&cookies),
        &origin,
    )
    .await;
    assert!(
        accepted_retry.starts_with("HTTP/1.1 303"),
        "{accepted_retry}"
    );
    let retry_audit: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'billing_settlement_retry'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("retry audit count reads");
    assert_eq!(retry_audit, 1);

    shutdown_dashboard(handle, task).await;
    database
        .close()
        .await
        .expect("billing dashboard database closes");
}

#[test]
fn settlements_export_command_accepts_date_bounds_limit_and_output() {
    let cli = Cli::try_parse_from([
        "eggpool",
        "settlements",
        "export",
        "--since",
        "2026-01-01",
        "--until",
        "2026-01-31",
        "--limit",
        "20",
        "--out",
        "-",
    ])
    .expect("settlements export command parses");
    assert!(matches!(
        cli.command,
        Some(eggpool::Command::Settlements(_))
    ));
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_run_pass_records_the_status_of_every_terminal_rejection() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    for index in 0..3 {
        insert_settlement(
            &database,
            &format!("0000000000000000000000000000000{}", index + 4),
            "2026-01-04 00:00:00",
            "pending",
        )
        .await;
    }

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let receiver = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (status, body) in [
            ("400 Bad Request", r#"{"error":"malformed"}"#),
            ("204 No Content", ""),
            ("409 Conflict", ""),
        ] {
            let (mut stream, _) = listener.accept().await.expect("delivery connection");
            requests.push(read_receiver_request(&mut stream).await);
            let response = format!(
                "HTTP/1.1 {status}
Content-Type: application/json
Content-Length: {}
Connection: close

{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("receiver response");
        }
        requests
    });

    let config = BillingConfig {
        endpoint: format!("http://{address}/settlements"),
        token: Some("billing-test-token".into()),
        ..BillingConfig::default()
    };
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    delivery::run_pass(&database, &client)
        .await
        .expect("terminal delivery pass");

    let rows = database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT settlement_id, state, attempts, last_outcome, reference,
                        next_attempt_at IS NULL
                 FROM billing_settlement_delivery ORDER BY settlement_id",
            )?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)? != 0,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .expect("delivery rows read");
    assert_eq!(
        rows,
        vec![
            (
                "00000000000000000000000000000004".to_owned(),
                "failed".to_owned(),
                3,
                Some("http_status_400".to_owned()),
                None,
                true,
            ),
            (
                "00000000000000000000000000000005".to_owned(),
                "failed".to_owned(),
                3,
                Some("missing_reference_204".to_owned()),
                None,
                true,
            ),
            // A conflict is the idempotent re-post answer: already accepted.
            (
                "00000000000000000000000000000006".to_owned(),
                "delivered".to_owned(),
                3,
                Some("delivered".to_owned()),
                None,
                true,
            ),
        ],
        "a terminal rejection keeps its status and is never retried",
    );
    assert_eq!(
        receiver.await.expect("receiver task completes").len(),
        3,
        "each due settlement is posted once"
    );
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn unbillable_request_count_ignores_unpriced_and_settled_requests() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env) VALUES ('receiver', 'RECEIVER_KEY')",
                [],
            )?;
            connection.execute("INSERT INTO models(model_id) VALUES ('gpt-5')", [])?;
            for (proxy_request_id, status, request_kind, tariff_revision) in [
                // local and public-invited completions never carry a revision.
                ("request-local", "completed", "logical", None),
                ("request-unpriced", "completed", "logical", Some(1_i64)),
                ("request-settled", "completed", "logical", Some(1_i64)),
                (
                    "request-selector",
                    "completed",
                    "internal_selector",
                    Some(1_i64),
                ),
                ("request-pending", "pending", "logical", Some(1_i64)),
            ] {
                connection.execute(
                    "INSERT INTO requests(account_id, model_id, status, proxy_request_id,
                        provider_id, user_id, request_kind, tariff_revision)
                     VALUES (1, 'gpt-5', ?1, ?2, 'openai', 'user-1', ?3, ?4)",
                    (status, proxy_request_id, request_kind, tariff_revision),
                )?;
            }
            Ok(())
        })
        .await
        .expect("request fixture");
    insert_settlement(
        &database,
        "00000000000000000000000000000009",
        "2026-01-09 00:00:00",
        "pending",
    )
    .await;
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_settlements SET request_id = 'request-settled'
                 WHERE settlement_id = '00000000000000000000000000000009'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("settlement joins its request");

    assert_eq!(
        delivery::unbillable_request_count(&database)
            .await
            .expect("unbillable count reads"),
        1,
        "only a priced, completed, unsettled logical request is unbillable"
    );
    let _ = database.close().await;
    drop(directory);
}
// ---------------------------------------------------------------------------
// Milestone 007 request-level evidence: a paid profile settles one completed
// request, and an unreachable delivery endpoint changes nothing.
// ---------------------------------------------------------------------------

const PAID_PROVIDER: &str = "fixture";
const PAID_MODEL: &str = "attribution-model";

/// A loopback provider that answers one finite chat completion reporting a
/// one-token usage, so the settled amount is predictable.
async fn paid_provider_fixture(listener: TcpListener) {
    let (mut stream, _) = listener.accept().await.expect("one provider connection");
    let mut request = Vec::new();
    let header_end = loop {
        if let Some(index) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
        let mut buffer = [0_u8; 2048];
        let read = stream
            .read(&mut buffer)
            .await
            .expect("provider request reads");
        assert_ne!(read, 0, "provider request closes before headers");
        request.extend_from_slice(&buffer[..read]);
    };
    let headers = String::from_utf8_lossy(&request[..header_end]).into_owned();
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
        let read = stream.read(&mut buffer).await.expect("provider body reads");
        assert_ne!(read, 0, "provider request body ends early");
        request.extend_from_slice(&buffer[..read]);
    }
    let body = br#"{"id":"chatcmpl-paid","object":"chat.completion","model":"attribution-model","choices":[{"index":0,"message":{"role":"assistant","content":"settled"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12,"prompt_tokens_details":{"cached_tokens":3}}}"#;
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .expect("provider head writes");
    stream.write_all(body).await.expect("provider body writes");
}

async fn paid_inference_request(address: std::net::SocketAddr, token: &str) -> String {
    let body = serde_json::json!({
        "model": PAID_MODEL,
        "messages": [{"role": "user", "content": "hello"}],
        "stream": false,
    })
    .to_string();
    let request = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let mut stream = TcpStream::connect(address)
        .await
        .expect("downstream connects");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("downstream request writes");
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_end(&mut response))
        .await
        .expect("the downstream response completes")
        .expect("the downstream response reads");
    String::from_utf8_lossy(&response).into_owned()
}

#[tokio::test]
async fn a_paid_profile_settles_one_completed_request_while_delivery_is_unreachable() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("paid.sqlite3");
    let database = open_migrated_database(&path).await;
    identity::mark_fresh_uninitialized(&database)
        .await
        .expect("fresh instance");
    // The bootstrap agent token is used deliberately: the settlement guard is
    // role-independent, and authorizing a member would additionally depend on
    // a model-policy profile, which is a different milestone's subject.
    let (admin, credential) = identity::bootstrap_admin(
        &database,
        "paid-admin",
        "M007 paid settlement test password",
    )
    .await
    .expect("admin bootstrap");
    let revision = tariff::set_path(
        &database,
        TariffPrice {
            provider_id: PAID_PROVIDER.to_owned(),
            model_id: PAID_MODEL.to_owned(),
            input_price: 3_000_000,
            output_price: 12_000_000,
            cache_read_price: 1_000_000,
            cache_write_price: 0,
            free: false,
        },
        &admin.id,
    )
    .await
    .expect("the operator records one priced path");
    assert!(revision >= 1, "the tariff carries a revision");

    let provider_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("provider binds");
    let provider_address = provider_listener.local_addr().expect("provider address");
    let provider_task = tokio::spawn(paid_provider_fixture(provider_listener));

    // A loopback port with nothing listening: delivery is refused, so the
    // settlement has to survive as a local fact on its own.
    let dead = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("reserve a dead port");
    let dead_address = dead.local_addr().expect("dead address");
    drop(dead);

    let mut config = Config::default();
    config.deployment.profile = "public-paid".to_owned();
    // A paid public instance declares one origin; the settlement path itself
    // is unaffected by which host that is.
    config.registration.base_url = "http://127.0.0.1".to_owned();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.public = false;
    config.models.startup_refresh = false;
    config.billing.endpoint = format!("http://{dead_address}/settlements");
    config.billing.token = Some("billing-test-token".into());
    let provider = ProviderConfig {
        id: PAID_PROVIDER.to_owned(),
        base_url: format!("http://{provider_address}"),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..ProviderAuthConfig::default()
        },
        accounts: vec![AccountConfig {
            name: "fixture-account".to_owned(),
            ..AccountConfig::default()
        }],
        static_models: vec![ProviderStaticModelConfig {
            id: PAID_MODEL.to_owned(),
            protocol: Some("openai".to_owned()),
            ..ProviderStaticModelConfig::default()
        }],
        ..ProviderConfig::default()
    };
    config.providers.insert(PAID_PROVIDER.to_owned(), provider);
    AccountRepository::new(&database)
        .sync_from_config(vec![DbAccountConfig {
            name: "fixture-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: PAID_PROVIDER.to_owned(),
        }])
        .await
        .expect("the account syncs");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)
                 VALUES (?1, 'openai', ?2, 'resolved')",
                (PAID_MODEL, PAID_PROVIDER),
            )?;
            Ok(())
        })
        .await
        .expect("model fixture");

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "public-paid-settlement".to_owned(),
        1,
    )
    .await
    .expect("the paid generation builds");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("candidate ownership transfers"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("the initial tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("server binds");
    let address = listener.local_addr().expect("server address");
    let server_task = tokio::spawn(async move { runtime.serve_listener(listener).await });

    let response = paid_inference_request(address, &credential.token).await;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");

    let settled = database
        .call(|connection| {
            connection.query_row(
                "SELECT amount_microdollars, input_tokens, output_tokens, cache_read_tokens,
                        cache_write_tokens, free, tariff_revision, user_id, request_id,
                        input_price, output_price
                 FROM billing_settlements",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, i64>(9)?,
                        row.get::<_, i64>(10)?,
                    ))
                },
            )
        })
        .await
        .expect("exactly one settlement is committed with the request");
    assert_eq!(
        settled.0, 48,
        "7 uncached input tokens, 3 cache-read tokens, and 2 output tokens are priced once"
    );
    assert_eq!((settled.1, settled.2), (7, 2));
    assert_eq!(
        (settled.3, settled.4),
        (3, 0),
        "the cached tokens are settled in their separate cache-read component"
    );
    assert_eq!(settled.5, 0, "a priced path is not free");
    assert_eq!(
        settled.6, revision,
        "the amount is priced at the revision admission captured"
    );
    assert_eq!(
        settled.7, admin.id,
        "the record names the authenticated owner"
    );
    assert!(!settled.8.is_empty(), "the record names its request");
    assert_eq!((settled.9, settled.10), (3_000_000, 12_000_000));

    let settlement_revision = settled.6;
    let counts = database
        .call(move |connection| {
            let settlements: i64 =
                connection.query_row("SELECT COUNT(*) FROM billing_settlements", [], |row| {
                    row.get(0)
                })?;
            let deliveries: i64 = connection.query_row(
                "SELECT COUNT(*) FROM billing_settlement_delivery",
                [],
                |row| row.get(0),
            )?;
            let delivered: i64 = connection.query_row(
                "SELECT COUNT(*) FROM billing_settlement_delivery WHERE state = 'delivered'",
                [],
                |row| row.get(0),
            )?;
            let logical: i64 = connection.query_row(
                "SELECT COUNT(*) FROM requests
                 WHERE request_kind = 'logical' AND tariff_revision = ?1",
                [settlement_revision],
                |row| row.get(0),
            )?;
            Ok((settlements, deliveries, delivered, logical))
        })
        .await
        .expect("settlement counts read");
    assert_eq!(
        counts.0, 1,
        "one completed logical request settles exactly once"
    );
    assert_eq!(counts.1, 1, "one delivery row tracks that record");
    assert_eq!(counts.2, 0, "an unreachable endpoint delivers nothing");
    assert_eq!(counts.3, 1, "one priced logical request was admitted");
    assert_eq!(
        delivery::unbillable_request_count(&database)
            .await
            .expect("unbillable count reads"),
        0,
        "no priced completion is left without its record"
    );

    handle.request_shutdown(ShutdownReason::Requested);
    server_task
        .await
        .expect("server joins")
        .expect("server stops cleanly");
    provider_task.await.expect("provider joins");
    let _ = database.close().await;
    drop(directory);
}

fn settlement_id_from_body(body: &[u8]) -> String {
    let contract: serde_json::Value =
        serde_json::from_slice(body).expect("settlement contract JSON");
    contract["settlement_id"]
        .as_str()
        .expect("settlement_id field")
        .to_owned()
}

fn settlement_response(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn settlement_config(address: std::net::SocketAddr, batch_size: u32) -> BillingConfig {
    BillingConfig {
        endpoint: format!("http://{address}/settlements"),
        token: Some("billing-test-token".into()),
        batch_size,
        ..BillingConfig::default()
    }
}

fn settlement_id(label: &str) -> String {
    let mut id = label.to_owned();
    assert!(id.len() <= 32, "settlement id label fits the schema bound");
    id.push_str(&"0".repeat(32 - id.len()));
    id
}

async fn wait_for_settlement_state_count(database: &Database, state: &str, expected: i64) {
    let state = state.to_owned();
    let started = tokio::time::Instant::now();
    loop {
        let query_state = state.clone();
        let count: i64 = database
            .call(move |connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_settlement_delivery WHERE state = ?1",
                    [&query_state],
                    |row| row.get(0),
                )
            })
            .await
            .expect("delivery state count reads");
        if count == expected {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "timed out waiting for {state}={expected}; saw {count}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

struct HoldSettlementReceiver {
    address: std::net::SocketAddr,
    started: mpsc::UnboundedReceiver<String>,
    hold: Arc<std::sync::Mutex<HashSet<String>>>,
    release: watch::Sender<bool>,
    accept_task: tokio::task::JoinHandle<()>,
}

impl HoldSettlementReceiver {
    async fn new(hold_ids: impl IntoIterator<Item = String>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("loopback receiver");
        let address = listener.local_addr().expect("receiver address");
        let hold = Arc::new(std::sync::Mutex::new(
            hold_ids.into_iter().collect::<HashSet<_>>(),
        ));
        let (started_tx, started) = mpsc::unbounded_channel();
        let (release, _) = watch::channel(false);
        let hold_loop = Arc::clone(&hold);
        let release_loop = release.clone();
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let started_tx = started_tx.clone();
                let hold = Arc::clone(&hold_loop);
                let mut release_rx = release_loop.subscribe();
                tokio::spawn(async move {
                    let (_, body) = read_receiver_request(&mut stream).await;
                    let id = settlement_id_from_body(&body);
                    let held = hold.lock().expect("hold set").contains(&id);
                    if held {
                        let _ = started_tx.send(id);
                        while !*release_rx.borrow() {
                            if release_rx.changed().await.is_err() {
                                break;
                            }
                        }
                    }
                    let response = settlement_response(201, r#"{"reference":"ok"}"#);
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                });
            }
        });
        Self {
            address,
            started,
            hold,
            release,
            accept_task,
        }
    }

    async fn next_started(&mut self) -> String {
        tokio::time::timeout(Duration::from_secs(3), self.started.recv())
            .await
            .expect("held request starts")
            .expect("started channel open")
    }

    fn release_all(&self) {
        self.hold.lock().expect("hold set").clear();
        let _ = self.release.send(true);
    }
}

impl Drop for HoldSettlementReceiver {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_concurrent_drain_bounds_in_flight_and_isolates_slow_row() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let total = delivery::DELIVERY_MAX_IN_FLIGHT + 1;
    let ids: Vec<String> = (0..total)
        .map(|index| settlement_id(&format!("conc-{index:02}")))
        .collect();
    for id in &ids {
        insert_settlement(&database, id, "2026-01-04 00:00:00", "pending").await;
    }
    let slow_id = ids[0].clone();

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let active = Arc::new(AtomicUsize::new(0));
    let max_active = Arc::new(AtomicUsize::new(0));
    let active_loop = Arc::clone(&active);
    let max_loop = Arc::clone(&max_active);
    let (started_tx, mut started_rx) =
        mpsc::unbounded_channel::<(String, oneshot::Sender<(u16, String)>)>();
    let receiver = tokio::spawn(async move {
        for _ in 0..total {
            let (mut stream, _) = listener.accept().await.expect("receiver accepts");
            let active = Arc::clone(&active_loop);
            let max_active = Arc::clone(&max_loop);
            let started_tx = started_tx.clone();
            tokio::spawn(async move {
                active.fetch_add(1, Ordering::AcqRel);
                max_active.fetch_max(active.load(Ordering::Acquire), Ordering::AcqRel);
                let (_, body) = read_receiver_request(&mut stream).await;
                let id = settlement_id_from_body(&body);
                let (reply_tx, reply_rx) = oneshot::channel();
                started_tx.send((id, reply_tx)).expect("started event sent");
                let (status, body) = reply_rx.await.expect("test responds");
                // Release the counted slot before writing so a bounded client
                // cannot overlap a new send with the finished slot.
                active.fetch_sub(1, Ordering::AcqRel);
                let response = settlement_response(status, &body);
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.flush().await;
            });
        }
    });

    let config = settlement_config(address, total as u32).await;
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    let pass_database = database.clone();
    let pass = tokio::spawn(async move {
        delivery::run_pass_within(&pass_database, &client, Duration::from_secs(5)).await
    });

    let mut initial = Vec::new();
    for _ in 0..delivery::DELIVERY_MAX_IN_FLIGHT {
        let started = tokio::time::timeout(Duration::from_secs(3), started_rx.recv())
            .await
            .expect("initial request starts")
            .expect("started channel open");
        initial.push(started);
    }
    let initial_ids: HashSet<String> = initial.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(
        initial_ids.len(),
        delivery::DELIVERY_MAX_IN_FLIGHT,
        "at most the code-owned in-flight bound starts"
    );
    assert!(initial_ids.contains(&slow_id));

    let mut slow_reply = None;
    let mut fast_replies = Vec::new();
    for (id, reply) in initial {
        if id == slow_id {
            slow_reply = Some(reply);
        } else {
            fast_replies.push(reply);
        }
    }
    let slow_reply = slow_reply.expect("slow row starts in the initial page");
    for reply in fast_replies {
        let _ = reply.send((201, r#"{"reference":"ok"}"#.to_owned()));
    }

    let (last_id, last_reply) = tokio::time::timeout(Duration::from_secs(3), started_rx.recv())
        .await
        .expect("next row starts when a slot frees")
        .expect("started channel open");
    assert!(!initial_ids.contains(&last_id), "no row id starts twice");
    assert_ne!(last_id, slow_id);
    let _ = last_reply.send((201, r#"{"reference":"ok"}"#.to_owned()));

    wait_for_settlement_state_count(&database, "delivered", (total - 1) as i64).await;
    let slow_query = slow_id.clone();
    let slow_state: String = database
        .call(move |connection| {
            connection.query_row(
                "SELECT state FROM billing_settlement_delivery WHERE settlement_id = ?1",
                [&slow_query],
                |row| row.get(0),
            )
        })
        .await
        .expect("slow row state reads");
    assert_eq!(
        slow_state, "pending",
        "the held slow row does not block the other rows from completing"
    );

    let _ = slow_reply.send((201, r#"{"reference":"ok"}"#.to_owned()));
    let result = tokio::time::timeout(Duration::from_secs(3), pass)
        .await
        .expect("pass completes after slow row releases")
        .expect("pass task does not panic");
    assert!(result.is_ok(), "pass records every row: {result:?}");
    receiver.await.expect("receiver accept loop completes");
    assert_eq!(
        max_active.load(Ordering::Acquire),
        delivery::DELIVERY_MAX_IN_FLIGHT,
        "exact code-owned in-flight bound observed"
    );
    wait_for_settlement_state_count(&database, "delivered", total as i64).await;
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_run_pass_drains_multiple_bounded_pages() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let rows = delivery::DELIVERY_MAX_BATCHES_PER_PASS + 2;
    for index in 0..rows {
        insert_settlement(
            &database,
            &settlement_id(&format!("page-{index:02}")),
            "2026-01-04 00:00:00",
            "pending",
        )
        .await;
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let receiver = tokio::spawn(async move {
        let mut received = 0;
        for _ in 0..rows {
            let (mut stream, _) = listener.accept().await.expect("receiver accepts");
            let _ = read_receiver_request(&mut stream).await;
            let response = settlement_response(201, r#"{"reference":"ok"}"#);
            stream
                .write_all(response.as_bytes())
                .await
                .expect("receiver response");
            received += 1;
        }
        received
    });
    let config = settlement_config(address, 1).await;
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    delivery::run_pass_within(&database, &client, Duration::from_secs(5))
        .await
        .expect("first bounded pass");
    wait_for_settlement_state_count(
        &database,
        "delivered",
        delivery::DELIVERY_MAX_BATCHES_PER_PASS as i64,
    )
    .await;
    let pending: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM billing_settlement_delivery WHERE state = 'pending'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("pending count reads");
    assert_eq!(
        pending, 2,
        "one pass drains at most the code-owned page bound"
    );
    delivery::run_pass_within(&database, &client, Duration::from_secs(5))
        .await
        .expect("second bounded pass");
    assert_eq!(receiver.await.expect("receiver completes"), rows);
    wait_for_settlement_state_count(&database, "delivered", rows as i64).await;
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_deadline_stops_launches_and_leaves_ambiguous_rows_pending() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let fast_id = settlement_id("deadline-fast");
    let slow_ids = vec![
        settlement_id("deadline-slow-a"),
        settlement_id("deadline-slow-b"),
    ];
    insert_settlement(&database, &fast_id, "2026-01-04 00:00:00", "pending").await;
    for id in &slow_ids {
        insert_settlement(&database, id, "2026-01-04 00:00:00", "pending").await;
    }
    let mut receiver = HoldSettlementReceiver::new(slow_ids.clone()).await;
    let config = settlement_config(receiver.address, 8).await;
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    let retry_client = delivery::BillingDeliveryClient::new(&config).expect("retry client");
    let pass_database = database.clone();
    let pass = tokio::spawn(async move {
        delivery::run_pass_within(&pass_database, &client, Duration::from_millis(400)).await
    });
    let mut held_started = HashSet::new();
    while held_started.len() < slow_ids.len() {
        held_started.insert(receiver.next_started().await);
    }
    assert_eq!(
        held_started,
        slow_ids.iter().cloned().collect::<HashSet<_>>()
    );
    let result = tokio::time::timeout(Duration::from_secs(3), pass)
        .await
        .expect("deadline bounds the pass")
        .expect("pass task does not panic");
    assert!(
        result.is_ok(),
        "deadline stop is a bounded turn: {result:?}"
    );
    wait_for_settlement_state_count(&database, "delivered", 1).await;
    for id in &slow_ids {
        let query_id = id.clone();
        let state: (String, i64, Option<String>) = database
            .call(move |connection| {
                connection.query_row(
                    "SELECT state, attempts, next_attempt_at FROM billing_settlement_delivery
                     WHERE settlement_id = ?1",
                    [&query_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .await
            .expect("slow row state reads");
        assert_eq!(state.0, "pending");
        assert_eq!(state.1, 2, "an aborted send invents no attempt outcome");
        assert!(state.2.is_some(), "the aborted row remains due for retry");
    }
    receiver.release_all();
    delivery::run_pass_within(&database, &retry_client, Duration::from_secs(5))
        .await
        .expect("retry pass delivers the remaining rows");
    wait_for_settlement_state_count(&database, "delivered", 3).await;
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_cancellation_leaves_rows_pending_and_retryable() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let ids = vec![settlement_id("cancel-a"), settlement_id("cancel-b")];
    for id in &ids {
        insert_settlement(&database, id, "2026-01-04 00:00:00", "pending").await;
    }
    let mut receiver = HoldSettlementReceiver::new(ids.clone()).await;
    let config = settlement_config(receiver.address, 8).await;
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    let retry_client = delivery::BillingDeliveryClient::new(&config).expect("retry client");
    let pass_database = database.clone();
    let pass = tokio::spawn(async move { delivery::run_pass(&pass_database, &client).await });
    let mut started = HashSet::new();
    while started.len() < ids.len() {
        started.insert(receiver.next_started().await);
    }
    pass.abort();
    let joined = tokio::time::timeout(Duration::from_secs(2), pass)
        .await
        .expect("cancelled pass joins");
    assert!(joined.is_err(), "aborted task reports cancellation");
    for id in &ids {
        let query_id = id.clone();
        let state: (String, i64, Option<String>) = database
            .call(move |connection| {
                connection.query_row(
                    "SELECT state, attempts, next_attempt_at FROM billing_settlement_delivery
                     WHERE settlement_id = ?1",
                    [&query_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .await
            .expect("cancelled row state reads");
        assert_eq!(state.0, "pending");
        assert_eq!(state.1, 2);
        assert!(state.2.is_some());
    }
    receiver.release_all();
    delivery::run_pass_within(&database, &retry_client, Duration::from_secs(5))
        .await
        .expect("retry pass after cancellation");
    wait_for_settlement_state_count(&database, "delivered", ids.len() as i64).await;
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_duplicate_snapshot_advances_the_row_once() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let id = settlement_id("cas-dup-settlement");
    insert_settlement(&database, &id, "2026-01-04 00:00:00", "pending").await;

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let (started_tx, mut started_rx) =
        mpsc::unbounded_channel::<(String, Vec<u8>, oneshot::Sender<()>)>();
    let receiver = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().await.expect("receiver accepts");
            let started_tx = started_tx.clone();
            tokio::spawn(async move {
                let (_, body) = read_receiver_request(&mut stream).await;
                let settlement_id = settlement_id_from_body(&body);
                let (reply_tx, reply_rx) = oneshot::channel();
                started_tx
                    .send((settlement_id, body, reply_tx))
                    .expect("duplicate request event sent");
                reply_rx.await.expect("test releases duplicate response");
                let response = settlement_response(201, r#"{"reference":"cas-ok"}"#);
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.flush().await;
            });
        }
    });
    let config = settlement_config(address, 8).await;
    let client_a = delivery::BillingDeliveryClient::new(&config).expect("client a");
    let client_b = delivery::BillingDeliveryClient::new(&config).expect("client b");
    let database_a = database.clone();
    let database_b = database.clone();
    let pass_a = tokio::spawn(async move {
        delivery::run_pass_within(&database_a, &client_a, Duration::from_secs(5)).await
    });
    let pass_b = tokio::spawn(async move {
        delivery::run_pass_within(&database_b, &client_b, Duration::from_secs(5)).await
    });

    let first = tokio::time::timeout(Duration::from_secs(3), started_rx.recv())
        .await
        .expect("first duplicate request starts")
        .expect("started channel open");
    let second = tokio::time::timeout(Duration::from_secs(3), started_rx.recv())
        .await
        .expect("second duplicate request starts")
        .expect("started channel open");
    let expected_id = id.clone();
    assert_eq!(first.0, expected_id);
    assert_eq!(second.0, expected_id);
    assert_eq!(
        first.1, second.1,
        "both workers send the identical contract body"
    );
    let _ = first.2.send(());
    let _ = second.2.send(());
    for pass in [pass_a, pass_b] {
        let result = tokio::time::timeout(Duration::from_secs(3), pass)
            .await
            .expect("duplicate snapshot pass completes")
            .expect("pass task does not panic");
        assert!(result.is_ok(), "pass result: {result:?}");
    }
    receiver.await.expect("receiver accept loop completes");
    let state: (String, i64, Option<String>) = database
        .call(move |connection| {
            connection.query_row(
                "SELECT state, attempts, last_outcome FROM billing_settlement_delivery
                 WHERE settlement_id = ?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("settlement delivery state reads");
    assert_eq!(
        state,
        ("delivered".to_owned(), 3, Some("delivered".to_owned())),
        "the stale snapshot cannot advance the attempt a second time"
    );
    let _ = database.close().await;
    drop(directory);
}

#[tokio::test(flavor = "current_thread")]
async fn delivery_row_transport_failure_is_isolated_from_other_rows() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("billing.sqlite3");
    let database = open_migrated_database(&path).await;
    let delivered_id = settlement_id("err-delivered");
    let terminal_id = settlement_id("err-terminal");
    let transport_id = settlement_id("err-transport");
    for id in [&delivered_id, &terminal_id, &transport_id] {
        insert_settlement(&database, id, "2026-01-04 00:00:00", "pending").await;
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback receiver");
    let address = listener.local_addr().expect("receiver address");
    let receiver_delivered = delivered_id.clone();
    let receiver_terminal = terminal_id.clone();
    let receiver_transport = transport_id.clone();
    let receiver = tokio::spawn(async move {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().await.expect("receiver accepts");
            let delivered_id = receiver_delivered.clone();
            let terminal_id = receiver_terminal.clone();
            let transport_id = receiver_transport.clone();
            tokio::spawn(async move {
                let (_, body) = read_receiver_request(&mut stream).await;
                let id = settlement_id_from_body(&body);
                if id == transport_id {
                    drop(stream);
                } else if id == delivered_id {
                    let response = settlement_response(201, r#"{"reference":"ok"}"#);
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                } else if id == terminal_id {
                    let response = settlement_response(400, r#"{"error":"bad"}"#);
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.flush().await;
                } else {
                    panic!("unexpected settlement {id}");
                }
            });
        }
    });
    let config = settlement_config(address, 8).await;
    let client = delivery::BillingDeliveryClient::new(&config).expect("delivery client");
    delivery::run_pass_within(&database, &client, Duration::from_secs(5))
        .await
        .expect("row failure is isolated");
    receiver.await.expect("receiver accept loop completes");
    let rows: Vec<SettlementDeliveryRow> = database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT settlement_id, state, attempts, last_outcome, reference,
                        next_attempt_at IS NOT NULL
                 FROM billing_settlement_delivery ORDER BY settlement_id",
            )?;
            statement
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get::<_, i64>(5)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()
        })
        .await
        .expect("delivery rows read");
    assert_eq!(
        rows,
        vec![
            (
                delivered_id,
                "delivered".to_owned(),
                3,
                Some("delivered".to_owned()),
                Some("ok".to_owned()),
                0
            ),
            (
                terminal_id,
                "failed".to_owned(),
                3,
                Some("http_status_400".to_owned()),
                None,
                0
            ),
            (
                transport_id,
                "pending".to_owned(),
                3,
                Some("transport_failure".to_owned()),
                None,
                1
            ),
        ]
    );
    let _ = database.close().await;
    drop(directory);
}
