//! Bounded diagnostic billing summary lifecycle and no-authority tests.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use eggpool::Config;
use eggpool::billing::summary::{
    self, BillingSummaryRead, DIAGNOSTIC_FRESHNESS_SECONDS, DIAGNOSTIC_MAX_FINDINGS,
    DIAGNOSTIC_PAGE_SIZE, DIAGNOSTIC_REFRESH_ABANDON_SECONDS, DIAGNOSTIC_SCAN_COUNT,
    RefreshOutcome,
};
use eggpool::db::{
    Database, DatabaseConfig, MigrationRunner, domains::billing_diagnostic as repository,
};
use eggpool::runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager};
use eggpool::server::{AppState, build_router};
use http_body_util::BodyExt;
use tempfile::tempdir;
use tower::ServiceExt;

async fn open_migrated(path: &Path) -> Database {
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("diagnostic database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("diagnostic schema migrates");
    database
}

async fn insert_request_base(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT OR IGNORE INTO accounts (id, name, api_key_env) VALUES (1, 'account-a', 'KEY_A')",
                [],
            )?;
            connection.execute(
                "INSERT OR IGNORE INTO models (model_id) VALUES ('model-a')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("request base rows insert");
}

async fn insert_user(database: &Database, id: &str) {
    let id = id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, password_hash, role, state,
                                    must_change_password, auth_epoch, created_at, updated_at)
                 VALUES (?1, ?1, ?1, 'unused-test-hash', 'member', 'active', 0, 1,
                         datetime('now'), datetime('now'))",
                [&id],
            )?;
            Ok(())
        })
        .await
        .expect("user inserts");
}

async fn insert_settlement_rows(database: &Database, count: usize, pending: bool) {
    database
        .with_transaction(move |connection| {
            for index in 0..count {
                let settlement_id = format!("{index:032x}");
                let request_id = format!("settled-request-{index:04}");
                let state = if pending { "pending" } else { "delivered" };
                connection.execute(
                    "INSERT INTO billing_settlements
                     (settlement_id, request_id, user_id, plan_id, plan_assignment_version,
                      tariff_revision, input_tokens, output_tokens, cache_read_tokens,
                      cache_write_tokens, reasoning_tokens, input_price, output_price,
                      cache_read_price, cache_write_price, amount_microdollars, currency, free, created_at)
                     VALUES (?1, ?2, 'user-1', NULL, NULL, 1, 10, 20, 0, 0, 0, 1, 1, 0, 0, 30, 'USD', 0, datetime('now'))",
                    (&settlement_id, &request_id),
                )?;
                connection.execute(
                    "INSERT INTO billing_settlement_delivery
                     (settlement_id, state, attempts, cycle_started_at, next_attempt_at)
                     VALUES (?1, ?2, 0, datetime('now'), datetime('now'))",
                    (&settlement_id, state),
                )?;
            }
            Ok(())
        })
        .await
        .expect("settlement fixtures insert");
}

async fn insert_request(
    database: &Database,
    proxy: &str,
    started_at: &str,
    tariff_revision: Option<i64>,
) {
    let proxy = proxy.to_owned();
    let started_at = started_at.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO requests
                 (proxy_request_id, account_id, model_id, status, started_at, completed_at,
                  tariff_revision, request_kind)
                 VALUES (?1, 1, 'model-a', 'completed', ?2, ?2, ?3, 'logical')",
                (&proxy, &started_at, tariff_revision),
            )?;
            Ok(())
        })
        .await
        .expect("request fixture inserts");
}

async fn insert_settlement_for_request(database: &Database, proxy: &str) {
    let request_id = proxy.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO billing_settlements
                 (settlement_id, request_id, user_id, plan_id, plan_assignment_version,
                  tariff_revision, input_tokens, output_tokens, cache_read_tokens,
                  cache_write_tokens, reasoning_tokens, input_price, output_price,
                  cache_read_price, cache_write_price, amount_microdollars, currency, free, created_at)
                 VALUES ('aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', ?1, 'user-1', NULL, NULL, 1,
                         10, 20, 0, 0, 0, 1, 1, 0, 0, 30, 'USD', 0, datetime('now'))",
                [&request_id],
            )?;
            Ok(())
        })
        .await
        .expect("settlement for request inserts");
}

async fn insert_mismatch_accounts(database: &Database, count: usize, delta: i64) {
    for index in 0..count {
        let id = format!("ledger-user-{index:03}");
        insert_user(database, &id).await;
        let id_for_posting = id.clone();
        database
            .call(move |connection| {
                connection.execute(
                    "INSERT INTO billing_ledger_postings
                     (account_id, bucket, kind, amount_microdollars, source_kind, source_id)
                     VALUES (?1, 'prepaid', 'topup', 1000, 'test_fixture', ?2)",
                    (&id_for_posting, &id_for_posting),
                )?;
                connection.execute(
                    "UPDATE billing_balance_cache SET balance_microdollars = balance_microdollars + ?2
                     WHERE account_id = ?1 AND bucket = 'prepaid'",
                    (&id_for_posting, delta),
                )?;
                Ok(())
            })
            .await
            .expect("mismatch fixture inserts");
    }
}

async fn authoritative_snapshot(database: &Database) -> String {
    database
        .call(|connection| {
            let mut parts = Vec::new();
            for query in [
                "SELECT COUNT(*) || ':' || COALESCE(SUM(amount_microdollars), 0) FROM billing_settlements",
                "SELECT COUNT(*) || ':' || COALESCE(SUM(attempts), 0) FROM billing_settlement_delivery",
                "SELECT CAST(COUNT(*) AS TEXT) FROM requests",
                "SELECT COUNT(*) || ':' || COALESCE(SUM(amount_microdollars), 0) FROM billing_ledger_postings",
                "SELECT COUNT(*) || ':' || COALESCE(SUM(balance_microdollars), 0) FROM billing_balance_cache",
            ] {
                let value: String = connection.query_row(query, [], |row| row.get::<_, String>(0))?;
                parts.push(value);
            }
            Ok(parts.join("|"))
        })
        .await
        .expect("authoritative snapshot reads")
}

fn assert_constants_pinned() {
    assert_eq!(DIAGNOSTIC_PAGE_SIZE, 256);
    assert_eq!(DIAGNOSTIC_MAX_FINDINGS, 16);
    assert_eq!(DIAGNOSTIC_FRESHNESS_SECONDS, 300.0);
    assert_eq!(DIAGNOSTIC_REFRESH_ABANDON_SECONDS, 300.0);
    assert_eq!(DIAGNOSTIC_SCAN_COUNT, 3);
}

#[tokio::test(flavor = "current_thread")]
async fn bounded_pages_progress_and_publish_only_the_complete_pass() {
    assert_constants_pinned();
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated(&directory.path().join("billing-diagnostic.sqlite3")).await;
    insert_request_base(&database).await;
    insert_settlement_rows(&database, 300, true).await;

    let before = authoritative_snapshot(&database).await;
    let first = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("first bounded refresh tick");
    let RefreshOutcome::Progress { pass_id, .. } = first else {
        panic!("300 delivery rows must span more than one page: {first:?}");
    };
    let mid = summary::load_summary(&database)
        .await
        .expect("summary reads");
    assert!(
        mid.snapshot.is_none(),
        "a partial scan must not publish a snapshot"
    );
    let refresh = mid.refresh.as_ref().expect("refresh is in progress");
    assert_eq!(refresh.pass_id, pass_id);
    assert_eq!(
        refresh.completed_scans, 2,
        "empty unbillable and reconciliation scans complete"
    );
    assert_eq!(summary::fresh_complete_counts(&mid), None);

    let progress: (Option<String>, i64, i64, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT cursor_text, partial_pending, partial_delivered, partial_failed
                 FROM billing_diagnostic_progress WHERE scan_kind = 'delivery'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
        })
        .await
        .expect("delivery progress reads");
    assert_eq!(progress.1, DIAGNOSTIC_PAGE_SIZE);
    assert_eq!((progress.2, progress.3), (0, 0));
    assert!(progress.0.is_some());

    let second = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("second bounded refresh tick");
    assert!(
        matches!(second, RefreshOutcome::Published { .. }),
        "{second:?}"
    );
    let done = summary::load_summary(&database)
        .await
        .expect("summary reads after completion");
    assert!(
        done.refresh.is_none(),
        "completion removes the active refresh row"
    );
    let snapshot = done.snapshot.as_ref().expect("complete snapshot publishes");
    assert_eq!(snapshot.pass_id, pass_id);
    assert_eq!(snapshot.pending_count, 300);
    assert_eq!((snapshot.delivered_count, snapshot.failed_count), (0, 0));
    assert!(snapshot.fresh);
    assert_eq!(summary::fresh_complete_counts(&done), Some((300, 0)));
    assert_eq!(
        authoritative_snapshot(&database).await,
        before,
        "diagnostic refresh never writes authoritative accounting tables"
    );
    let remaining: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT (SELECT COUNT(*) FROM billing_diagnostic_progress)
                        + (SELECT COUNT(*) FROM billing_diagnostic_refresh)",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("diagnostic cleanup reads");
    assert_eq!(remaining, 0);
}

#[tokio::test(flavor = "current_thread")]
async fn unbillable_scan_uses_a_fixed_seven_day_window_anchored_to_pass_start() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated(&directory.path().join("unbillable.sqlite3")).await;
    insert_request_base(&database).await;
    insert_request(&database, "too-old", "2020-01-01 00:00:00", Some(1)).await;
    insert_request(&database, "unbillable-one", "2099-01-01 00:00:00", Some(1)).await;
    insert_request(&database, "unbillable-two", "2099-01-01 00:00:00", Some(1)).await;
    insert_request(&database, "unpriced", "2099-01-01 00:00:00", None).await;
    insert_request(&database, "settled-one", "2099-01-01 00:00:00", Some(1)).await;
    insert_settlement_for_request(&database, "settled-one").await;
    insert_request(&database, "future-one", "2099-01-01 00:00:00", Some(1)).await;
    // A request inside the seven-day window relative to database now.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE requests SET started_at = datetime('now', '-1 day'),
                    completed_at = datetime('now', '-1 day')
                 WHERE proxy_request_id IN ('unbillable-one', 'unbillable-two', 'unpriced', 'settled-one')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("window fixture dates update");
    let outcome = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("refresh completes");
    assert!(matches!(outcome, RefreshOutcome::Published { .. }));
    let summary = summary::load_summary(&database)
        .await
        .expect("summary reads");
    let snapshot = summary.snapshot.as_ref().expect("snapshot exists");
    assert_eq!(
        snapshot.unbillable_count, 2,
        "only completed logical priced requests without a settlement count"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn reconciliation_findings_are_capped_and_never_repaired() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated(&directory.path().join("reconcile.sqlite3")).await;
    insert_request_base(&database).await;
    insert_mismatch_accounts(&database, 20, 50).await;
    let before = authoritative_snapshot(&database).await;
    let outcome = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("refresh completes");
    assert!(matches!(outcome, RefreshOutcome::Published { .. }));
    let summary = summary::load_summary(&database)
        .await
        .expect("summary reads");
    let snapshot = summary.snapshot.as_ref().expect("snapshot exists");
    assert_eq!(snapshot.reconciled_bucket_count, 20);
    assert_eq!(snapshot.mismatch_count, 20);
    assert_eq!(snapshot.mismatch_delta_microdollars, 1_000);
    assert!(snapshot.findings_truncated);
    assert_eq!(summary.findings.len() as i64, DIAGNOSTIC_MAX_FINDINGS);
    assert!(
        summary
            .findings
            .iter()
            .all(|row| row.delta_microdollars == 50)
    );
    assert_eq!(
        authoritative_snapshot(&database).await,
        before,
        "findings report drift and never repair the cache"
    );
    let rows: Vec<(String, i64)> = database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id, balance_microdollars FROM billing_balance_cache
                 WHERE bucket = 'prepaid' ORDER BY account_id",
            )?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .expect("cache reads");
    assert!(rows.iter().all(|(_, balance)| *balance == 1_050));
}

#[tokio::test(flavor = "current_thread")]
async fn resume_stale_abandon_and_stale_publisher_are_fenced() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated(&directory.path().join("resume.sqlite3")).await;
    insert_request_base(&database).await;
    insert_settlement_rows(&database, 4, true).await;
    let start = repository::start_or_resume_pass(&database, DIAGNOSTIC_REFRESH_ABANDON_SECONDS)
        .await
        .expect("pass starts");
    assert!(!start.resumed);
    let first = repository::advance_delivery_page(
        &database,
        start.pass_id,
        DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
        2,
    )
    .await
    .expect("first page advances");
    assert_eq!(
        first,
        repository::PageAdvance::Advanced {
            complete: false,
            rows: 2
        }
    );
    let resumed = repository::start_or_resume_pass(&database, DIAGNOSTIC_REFRESH_ABANDON_SECONDS)
        .await
        .expect("pass resumes");
    assert!(resumed.resumed);
    assert_eq!(resumed.pass_id, start.pass_id);
    assert!(!resumed.completed(repository::DiagnosticScan::Delivery));
    let partial_publish = repository::publish_snapshot_if_complete(
        &database,
        start.pass_id,
        DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
    )
    .await
    .expect("partial publish check");
    assert_eq!(partial_publish, repository::PublishOutcome::Incomplete);

    // Backdate liveness instead of sleeping; the next leader abandons the pass.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_diagnostic_refresh SET updated_at = datetime('now', '-1 hour')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("refresh backdates");
    let abandoned = repository::start_or_resume_pass(&database, DIAGNOSTIC_REFRESH_ABANDON_SECONDS)
        .await
        .expect("stale pass is replaced");
    assert!(!abandoned.resumed);
    assert!(abandoned.pass_id > start.pass_id);
    assert_eq!(
        repository::advance_delivery_page(
            &database,
            start.pass_id,
            DIAGNOSTIC_REFRESH_ABANDON_SECONDS,
            2
        )
        .await
        .expect("stale page check"),
        repository::PageAdvance::Stale
    );
    assert_eq!(
        repository::publish_snapshot_if_complete(
            &database,
            start.pass_id,
            DIAGNOSTIC_REFRESH_ABANDON_SECONDS
        )
        .await
        .expect("stale publish check"),
        repository::PublishOutcome::Stale
    );
}

#[tokio::test(flavor = "current_thread")]
async fn summary_reports_unknown_in_progress_stale_and_fresh_without_zero_substitution() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated(&directory.path().join("states.sqlite3")).await;
    insert_request_base(&database).await;
    let initial = summary::load_summary(&database)
        .await
        .expect("summary reads");
    assert!(initial.snapshot.is_none());
    assert!(initial.refresh.is_none());
    assert_eq!(summary::fresh_complete_counts(&initial), None);

    // A fresh empty pass completed in one tick produces a truthful zero snapshot.
    let outcome = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("refresh completes");
    assert!(matches!(outcome, RefreshOutcome::Published { .. }));
    let fresh = summary::load_summary(&database)
        .await
        .expect("summary reads");
    assert_eq!(summary::fresh_complete_counts(&fresh), Some((0, 0)));
    assert!(
        fresh
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.fresh)
    );

    // A stale snapshot is not fresh and status refuses its counts.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_diagnostic_snapshot SET completed_at = datetime('now', '-1 hour')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("snapshot backdates");
    let stale = summary::load_summary(&database)
        .await
        .expect("summary reads");
    assert!(
        stale
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| !snapshot.fresh)
    );
    assert_eq!(summary::fresh_complete_counts(&stale), None);

    // An active refresh marks in-progress and suppresses status counts even
    // when a fresh snapshot remains stored.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_diagnostic_snapshot SET completed_at = datetime('now')",
                [],
            )?;
            connection.execute(
                "INSERT INTO billing_diagnostic_refresh(singleton, pass_id, started_at, updated_at)
                 VALUES (1, 99, datetime('now', '-1 hour'), datetime('now', '-1 hour'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("refresh fixture inserts");
    let in_progress = summary::load_summary(&database)
        .await
        .expect("summary reads");
    let refresh = in_progress.refresh.as_ref().expect("refresh visible");
    assert!(refresh.stale);
    assert_eq!(summary::fresh_complete_counts(&in_progress), None);
    assert!(
        in_progress
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.fresh)
    );
}

#[tokio::test(flavor = "current_thread")]
async fn missing_diagnostic_tables_read_as_error_not_zero() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated(&directory.path().join("missing-tables.sqlite3")).await;
    database
        .call(|connection| {
            connection.execute_batch("DROP TABLE billing_diagnostic_snapshot;")?;
            Ok(())
        })
        .await
        .expect("diagnostic table drops");
    let result = summary::load_summary(&database).await;
    assert!(result.is_err(), "missing diagnostic storage is an error");
    let read: Result<BillingSummaryRead, _> = result;
    assert!(read.is_err());
}

async fn insert_request_rows(database: &Database, count: usize) {
    database
        .with_transaction(move |connection| {
            for index in 0..count {
                let proxy = format!("history-request-{index:04}");
                connection.execute(
                    "INSERT INTO requests
                     (proxy_request_id, account_id, model_id, status, started_at, completed_at,
                      tariff_revision, request_kind)
                     VALUES (?1, 1, 'model-a', 'completed', '2026-01-01 00:00:00',
                             '2026-01-01 00:00:00', 1, 'logical')",
                    [&proxy],
                )?;
            }
            Ok(())
        })
        .await
        .expect("request history rows insert");
}

async fn status_router(database: &Database, path: &Path, api_key: &str) -> axum::Router {
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let mut config = Config::default();
    config.server.api_key = Some(api_key.into());
    config.database.path = path.to_string_lossy().into_owned();
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "billing-diagnostic-status".to_owned(),
        1,
    )
    .await
    .expect("generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    build_router(AppState::from_runtime(config, database.clone(), manager))
}

async fn status_billing(router: &axum::Router, api_key: &str) -> serde_json::Value {
    let response = router
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .uri("/api/status")
                .header("authorization", format!("Bearer {api_key}"))
                .body(axum::body::Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("status request completes");
    assert_eq!(response.status(), 200);
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("status body collects")
        .to_bytes();
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).expect("status response is valid JSON");
    value
        .get("billing")
        .cloned()
        .expect("billing object is present")
}

#[tokio::test(flavor = "current_thread")]
async fn status_endpoint_keeps_its_shape_and_nulls_unavailable_counts() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("status-shape.sqlite3");
    let database = open_migrated(&path).await;
    let api_key = "billing-diagnostic-status-key";
    let router = status_router(&database, &path, api_key).await;
    insert_request_base(&database).await;

    // Unknown: no completed diagnostic pass exists.
    let unknown = status_billing(&router, api_key).await;
    let mut keys: Vec<&str> = unknown
        .as_object()
        .expect("billing is an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["configured", "failed", "pending"]);
    assert!(unknown["configured"].is_boolean());
    assert!(unknown["pending"].is_null());
    assert!(unknown["failed"].is_null());

    // Fresh complete snapshot: exact numeric counts.
    let outcome = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("refresh completes");
    assert!(matches!(outcome, RefreshOutcome::Published { .. }));
    let fresh = status_billing(&router, api_key).await;
    assert_eq!(fresh["pending"], 0);
    assert_eq!(fresh["failed"], 0);
    assert!(fresh["configured"].is_boolean());
    assert_eq!(fresh.as_object().expect("object").len(), 3);

    // Stale snapshot: counts become null, configured stays boolean.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_diagnostic_snapshot SET completed_at = datetime('now', '-1 hour')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("snapshot backdates");
    let stale = status_billing(&router, api_key).await;
    assert!(stale["pending"].is_null());
    assert!(stale["failed"].is_null());
    assert!(stale["configured"].is_boolean());

    // In-progress refresh suppresses counts even with a fresh stored snapshot.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_diagnostic_snapshot SET completed_at = datetime('now')",
                [],
            )?;
            connection.execute(
                "INSERT INTO billing_diagnostic_refresh(singleton, pass_id, started_at, updated_at)
                 VALUES (1, 99, datetime('now'), datetime('now'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("refresh fixture inserts");
    let in_progress = status_billing(&router, api_key).await;
    assert!(in_progress["pending"].is_null());
    assert!(in_progress["failed"].is_null());

    // Missing diagnostic tables read as unavailable (null), never zero.
    database
        .call(|connection| {
            connection.execute_batch("DROP TABLE billing_diagnostic_snapshot;")?;
            Ok(())
        })
        .await
        .expect("diagnostic table drops");
    let unavailable = status_billing(&router, api_key).await;
    assert!(unavailable["pending"].is_null());
    assert!(unavailable["failed"].is_null());
    assert!(unavailable["configured"].is_boolean());
}

#[tokio::test(flavor = "current_thread")]
async fn large_history_does_not_grow_request_path_query_work() {
    let directory = tempdir().expect("temporary directory");
    let path = directory.path().join("large-history.sqlite3");
    let database = open_migrated(&path).await;
    let api_key = "billing-diagnostic-history-key";
    let router = status_router(&database, &path, api_key).await;
    insert_request_base(&database).await;

    // Publish a complete snapshot before measuring the large-history cases.
    let outcome = summary::refresh_bounded(&database, Duration::from_secs(5))
        .await
        .expect("refresh completes");
    assert!(matches!(outcome, RefreshOutcome::Published { .. }));

    let calls_before = database.stats().calls;
    let _ = status_billing(&router, api_key).await;
    let small_status_calls = database.stats().calls - calls_before;
    assert!(small_status_calls > 0);

    let calls_before = database.stats().calls;
    let _ = summary::load_summary(&database)
        .await
        .expect("summary reads");
    assert_eq!(
        database.stats().calls - calls_before,
        1,
        "the diagnostic summary read is one bounded call"
    );

    // Grow authoritative history well past the existing 200-row page bound.
    insert_settlement_rows(&database, 600, true).await;
    insert_request_rows(&database, 400).await;

    let calls_before = database.stats().calls;
    let large_status_calls = {
        let _ = status_billing(&router, api_key).await;
        database.stats().calls - calls_before
    };
    assert_eq!(
        large_status_calls, small_status_calls,
        "status request-path database calls do not grow with authoritative history"
    );

    let calls_before = database.stats().calls;
    let loaded = summary::load_summary(&database)
        .await
        .expect("large-history summary reads");
    assert_eq!(
        database.stats().calls - calls_before,
        1,
        "large-history summary reads remain one bounded call"
    );
    assert!(loaded.findings.len() as i64 <= DIAGNOSTIC_MAX_FINDINGS);

    let bounded = eggpool::billing::delivery::list_settlements(&database, 200)
        .await
        .expect("bounded settlement list reads");
    assert_eq!(
        bounded.len(),
        200,
        "the existing 200-row list bound is unchanged"
    );
    let bounded_balances = eggpool::billing::ledger::balances(&database, 200)
        .await
        .expect("bounded balance list reads");
    assert!(bounded_balances.len() <= 200);
}
