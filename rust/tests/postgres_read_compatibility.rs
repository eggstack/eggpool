//! Executable SQLite/PostgreSQL read-path compatibility regression tests.
//!
//! These tests exercise the shared domain SQL that previously used SQLite-only
//! boolean aggregates and untyped nullable filter parameters. The SQLite path
//! runs in the normal serial suite; the PostgreSQL path runs only when
//! `EGGPOOL_TEST_POSTGRES_URL` supplies a disposable database.

#[cfg(feature = "postgres")]
use std::{
    env,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use eggpool::{
    billing::{BillingError, delivery},
    db::{
        Database, MigrationRunner,
        domains::{dashboard::DashboardRepository, models::ModelRepository, ping::PingRepository},
    },
    operations::operator,
};
use serde_json::Value;

#[cfg(feature = "postgres")]
use eggpool::config::DatabaseBackend;

const PROVIDER_ALPHA: &str = "provider-alpha";
const PROVIDER_BETA: &str = "provider-beta";
const ACCOUNT_ALPHA: &str = "account-alpha";
const ACCOUNT_BETA: &str = "account-beta";

const SEED_SQL: &str = r#"
INSERT INTO accounts (api_key_env, name, provider_id, enabled)
VALUES ('FIXTURE_A', 'account-alpha', 'provider-alpha', 1),
       ('FIXTURE_B', 'account-beta', 'provider-beta', 1);

INSERT INTO models (model_id, provider_id, protocol, resolution_status, display_name)
VALUES ('model-alpha', 'provider-alpha', 'openai', 'resolved', 'Model Alpha'),
       ('model-beta', 'provider-beta', 'openai', 'resolved', 'Model Beta');

INSERT INTO requests
(account_id, model_id, provider_id, protocol, upstream_protocol, status, request_kind,
 started_at, streamed, first_byte_ms, upstream_latency_ms, input_tokens, output_tokens,
 cache_read_tokens, cache_write_tokens, cached_input_tokens, cache_counter_status,
 segmentation_status, compression_status, compression_candidate_count,
 compression_eligible_candidate_count, compression_suppressed_candidate_count,
 stable_prefix_bytes, semi_stable_bytes, volatile_bytes,
 stable_prefix_estimated_tokens, semi_stable_estimated_tokens, volatile_estimated_tokens,
 cost_microdollars, exactness, original_model_id, proxy_request_id, tariff_revision,
 input_tokens_reported, output_tokens_reported, reasoning_tokens, status_code)
SELECT id, 'model-alpha', 'provider-alpha', 'openai', 'openai', 'completed', 'logical',
       datetime('now', '-1 hour'), 1, 5, 10.0, 10, 5, 100, 10, 120, 'reported',
       'segmented', 'observed', 3, 2, 1, 50, 20, 10, 5, 2, 1, 25, 'estimated',
       'model-original', 'proxy-1', 1, 10, 5, 0, 200
FROM accounts WHERE name = 'account-alpha';

INSERT INTO requests
(account_id, model_id, provider_id, protocol, upstream_protocol, status, request_kind,
 started_at, streamed, first_byte_ms, upstream_latency_ms, input_tokens, output_tokens,
 cache_read_tokens, cache_write_tokens, cached_input_tokens, cache_counter_status,
 segmentation_status, compression_status, compression_candidate_count,
 compression_eligible_candidate_count, compression_suppressed_candidate_count,
 stable_prefix_bytes, semi_stable_bytes, volatile_bytes,
 stable_prefix_estimated_tokens, semi_stable_estimated_tokens, volatile_estimated_tokens,
 cost_microdollars, exactness, original_model_id, proxy_request_id, tariff_revision,
 input_tokens_reported, output_tokens_reported, reasoning_tokens, status_code)
SELECT id, 'model-beta', 'provider-beta', 'openai', 'openai', 'completed', 'logical',
       datetime('now', '-1 hour'), 0, NULL, 20.0, 4, 2, 0, 0, 0, 'not_reported',
       'empty_request', 'disabled', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 'exact',
       NULL, 'proxy-2', 1, 4, 2, 0, 200
FROM accounts WHERE name = 'account-beta';

INSERT INTO requests
(account_id, model_id, provider_id, protocol, upstream_protocol, status, request_kind,
 started_at, streamed, first_byte_ms, upstream_latency_ms, input_tokens, output_tokens,
 cache_read_tokens, cache_write_tokens, cached_input_tokens, cache_counter_status,
 segmentation_status, compression_status, compression_candidate_count,
 compression_eligible_candidate_count, compression_suppressed_candidate_count,
 stable_prefix_bytes, semi_stable_bytes, volatile_bytes,
 stable_prefix_estimated_tokens, semi_stable_estimated_tokens, volatile_estimated_tokens,
 cost_microdollars, exactness, original_model_id, proxy_request_id, tariff_revision,
 input_tokens_reported, output_tokens_reported, reasoning_tokens, status_code)
SELECT id, 'model-alpha', 'provider-alpha', 'openai', 'openai', 'completed', 'logical',
       datetime('now', '-1 hour'), 1, 7, 30.0, 6, 1, 5, 0, 6, 'unknown_format',
       'parse_failure', 'observed', 1, 0, 0, 5, 0, 2, 1, 0, 1, 12, 'unknown',
       NULL, 'proxy-3', 1, 6, 1, 0, 200
FROM accounts WHERE name = 'account-alpha';

INSERT INTO billing_settlements
(settlement_id, request_id, user_id, plan_id, plan_assignment_version, tariff_revision,
 input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens,
 input_price, output_price, cache_read_price, cache_write_price, amount_microdollars,
 currency, free, created_at)
VALUES
('a0000000000000000000000000000001', 'settlement-request-1', 'user-1', NULL, NULL, 1,
 10, 5, 100, 10, 0, 1, 2, 3, 4, 25, 'USD', FALSE, datetime('now')),
('a0000000000000000000000000000002', 'settlement-request-2', 'user-2', NULL, NULL, 1,
 4, 2, 0, 0, 0, 1, 2, 3, 4, 0, 'USD', TRUE, datetime('now')),
('a0000000000000000000000000000003', 'settlement-request-3', 'user-1', NULL, NULL, 1,
 6, 1, 5, 0, 0, 1, 2, 3, 4, 12, 'USD', FALSE, datetime('now'));

INSERT INTO billing_settlement_delivery
(settlement_id, state, attempts, cycle_started_at, next_attempt_at, delivered_at, last_outcome, reference)
VALUES
('a0000000000000000000000000000001', 'pending', 0, datetime('now'), datetime('now'), NULL, NULL, NULL),
('a0000000000000000000000000000002', 'delivered', 1, datetime('now'), NULL, datetime('now'), 'accepted', 'reference-2'),
('a0000000000000000000000000000003', 'failed', 2, datetime('now'), NULL, NULL, 'terminal', NULL);

INSERT INTO model_info_canonical (model_id, status, summary)
VALUES ('model-alpha', 'fresh', 'Alpha'),
       ('model-beta', 'stale', 'Beta');

INSERT INTO model_info_aliases (provider_id, alias, source, model_id, confidence, active)
VALUES ('provider-alpha', 'alpha-alias', 'catalog', 'model-alpha', 0.9, 1),
       ('provider-alpha', 'alpha-alias-2', 'configured', 'model-alpha', 0.8, 1);

INSERT INTO provider_pings (provider_id, account_name, probed_at, latency_ms, status_code, error, model_count)
VALUES ('provider-alpha', 'account-alpha', datetime('now'), 12, 200, NULL, 2),
       ('provider-beta', 'account-beta', datetime('now'), 24, 200, NULL, 1);

INSERT INTO personal_upstream_bindings (provider_id, account_name, actor_id, user_id, state)
VALUES ('provider-alpha', 'personal-account-alpha', 'user-1', 'user-1', 'active'),
       ('provider-beta', 'personal-account-beta', 'user-2', 'user-2', 'withdrawn');
"#;

fn json_i64(value: &Value, pointer: &str) -> i64 {
    value
        .pointer(pointer)
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("missing integer at {pointer}: {value}"))
}

async fn exercise_read_paths(database: &Database) {
    assert_eq!(
        delivery::delivery_counts(database)
            .await
            .expect("empty delivery counts"),
        (0, 0, 0)
    );
    let dashboard = DashboardRepository::new(database);
    let empty = dashboard
        .observability_stats("24h")
        .await
        .expect("empty observability stats");
    assert_eq!(
        json_i64(
            &empty,
            "/cache_observability/cache_counter_reported_requests"
        ),
        0
    );

    database
        .sql_call(|connection| {
            connection.execute_batch(SEED_SQL)?;
            Ok(())
        })
        .await
        .expect("seed read-path fixture");

    assert_eq!(
        delivery::delivery_counts(database)
            .await
            .expect("seeded delivery counts"),
        (1, 1, 1)
    );
    let settlements = delivery::list_settlements(database, 10)
        .await
        .expect("list settlements");
    assert_eq!(settlements.len(), 3);
    assert_eq!(
        settlements
            .iter()
            .filter(|row| row.state == "delivered")
            .count(),
        1
    );
    assert_eq!(settlements.iter().filter(|row| row.free).count(), 1);
    assert_eq!(
        delivery::unbillable_request_count(database)
            .await
            .expect("unbillable request count"),
        3
    );
    assert_eq!(
        delivery::export_jsonl(database, 10)
            .await
            .expect("export jsonl")
            .lines()
            .count(),
        3
    );
    let ranged = delivery::export_jsonl_range(
        database,
        10,
        Some("2000-01-01 00:00:00"),
        Some("2100-01-01 00:00:00"),
    )
    .await
    .expect("export bounded range");
    assert_eq!(ranged.lines().count(), 3);
    let unbounded = delivery::export_jsonl_range(database, 10, None, None)
        .await
        .expect("export unbounded range");
    assert_eq!(unbounded.lines().count(), 3);
    assert!(matches!(
        delivery::export_jsonl_range(database, 10, Some("not-a-date"), None).await,
        Err(BillingError::InvalidExportRange)
    ));
    assert!(matches!(
        delivery::export_jsonl_range(
            database,
            10,
            Some("2100-01-01 00:00:00"),
            Some("2000-01-01 00:00:00")
        )
        .await,
        Err(BillingError::InvalidExportRange)
    ));

    let stats = dashboard
        .observability_stats("24h")
        .await
        .expect("observability stats");
    assert_eq!(
        json_i64(
            &stats,
            "/cache_observability/cache_counter_reported_requests"
        ),
        1
    );
    assert_eq!(
        json_i64(
            &stats,
            "/cache_observability/cache_counter_not_reported_requests"
        ),
        1
    );
    assert_eq!(
        json_i64(
            &stats,
            "/cache_observability/cache_counter_unknown_requests"
        ),
        1
    );
    assert_eq!(
        json_i64(&stats, "/cache_observability/cache_read_tokens_canonical"),
        100
    );
    assert_eq!(
        json_i64(&stats, "/cache_observability/cache_write_tokens_canonical"),
        10
    );
    assert_eq!(
        json_i64(&stats, "/cache_observability/total_cached_input_tokens"),
        120
    );
    assert_eq!(
        json_i64(&stats, "/cache_observability/cache_benefited_requests"),
        2
    );
    assert_eq!(json_i64(&stats, "/cache_observability/requests_total"), 3);
    assert_eq!(
        json_i64(
            &stats,
            "/canonical_request_segmentation/by_status/segmented"
        ),
        1
    );
    assert_eq!(
        json_i64(
            &stats,
            "/canonical_request_segmentation/by_status/empty_request"
        ),
        1
    );
    assert_eq!(
        json_i64(
            &stats,
            "/canonical_request_segmentation/by_status/parse_failure"
        ),
        1
    );
    assert_eq!(
        json_i64(
            &stats,
            "/canonical_request_segmentation/by_status/not_collected"
        ),
        0
    );
    assert_eq!(
        json_i64(&stats, "/compression_summary/observed_requests"),
        2
    );

    let all_series = dashboard
        .timeseries_json("24h".into(), "hour".into(), None, None)
        .await
        .expect("timeseries no filters");
    assert_eq!(all_series.len(), 1);
    assert_eq!(all_series[0]["request_count"].as_i64(), Some(3));
    let account_series = dashboard
        .timeseries_json(
            "24h".into(),
            "hour".into(),
            Some(ACCOUNT_ALPHA.into()),
            None,
        )
        .await
        .expect("timeseries account filter");
    assert_eq!(account_series.len(), 1);
    assert_eq!(account_series[0]["request_count"].as_i64(), Some(2));
    let model_series = dashboard
        .timeseries_json(
            "24h".into(),
            "hour".into(),
            None,
            Some("model-original".into()),
        )
        .await
        .expect("timeseries original-model filter");
    assert_eq!(model_series.len(), 1);
    assert_eq!(model_series[0]["request_count"].as_i64(), Some(1));
    let missing_series = dashboard
        .timeseries_json("24h".into(), "hour".into(), Some("missing".into()), None)
        .await
        .expect("timeseries missing filter");
    assert!(missing_series.is_empty());

    let (grouped, from_rollup) = dashboard
        .grouped_timeseries_json(
            "24h".into(),
            "hour".into(),
            "provider".into(),
            None,
            Some("model-alpha".into()),
        )
        .await
        .expect("grouped timeseries provider");
    assert!(!from_rollup);
    // The grouped projection keeps the original-model dimension, so the two
    // model-alpha rows form separate groups under the same provider.
    assert_eq!(grouped.len(), 2);
    assert!(
        grouped
            .iter()
            .all(|row| row["raw_series_key"] == PROVIDER_ALPHA)
    );
    assert_eq!(
        grouped
            .iter()
            .map(|row| row["request_count"].as_i64().unwrap_or_default())
            .sum::<i64>(),
        2
    );
    let (by_account, _) = dashboard
        .grouped_timeseries_json(
            "24h".into(),
            "hour".into(),
            "account".into(),
            Some(ACCOUNT_BETA.into()),
            None,
        )
        .await
        .expect("grouped timeseries account");
    assert_eq!(by_account.len(), 1);
    assert_eq!(by_account[0]["request_count"].as_i64(), Some(1));
    let transcoding = dashboard
        .transcoding_summary("24h")
        .await
        .expect("transcoding summary");
    assert_eq!(transcoding["total"].as_i64(), Some(3));
    let loaded = dashboard.load("24h").await.expect("dashboard load");
    assert_eq!(loaded.requests.len(), 3);
    assert!(loaded.accounts.len() >= 2);
    assert!(loaded.models.len() >= 2);

    let models = ModelRepository::new(database);
    // Migrations seed the built-in deprecated-model placeholder, so the
    // unfiltered read returns that row plus the two fixture rows.
    let all_models = models.list(None).await.expect("models all");
    assert_eq!(all_models.len(), 3, "{all_models:?}");
    assert_eq!(
        models
            .list(Some(PROVIDER_ALPHA))
            .await
            .expect("models provider filter")
            .len(),
        1
    );
    assert_eq!(
        models
            .list(Some(PROVIDER_BETA))
            .await
            .expect("models beta provider filter")
            .len(),
        1
    );
    assert!(
        models
            .list(Some("missing-provider"))
            .await
            .expect("models missing filter")
            .is_empty()
    );

    let pings = PingRepository::new(database);
    assert_eq!(pings.recent(None, 10).await.expect("pings all").len(), 2);
    assert_eq!(
        pings
            .recent(Some(PROVIDER_ALPHA), 10)
            .await
            .expect("pings provider filter")
            .len(),
        1
    );
    assert!(
        pings
            .recent(Some("missing-provider"), 10)
            .await
            .expect("pings missing filter")
            .is_empty()
    );

    assert_eq!(
        eggpool::personal_upstream::list_bindings(database, None)
            .await
            .expect("bindings all")
            .len(),
        2
    );
    assert_eq!(
        eggpool::personal_upstream::list_bindings(database, Some("user-1"))
            .await
            .expect("bindings user filter")
            .len(),
        1
    );
    assert!(
        eggpool::personal_upstream::list_bindings(database, Some("missing-user"))
            .await
            .expect("bindings missing filter")
            .is_empty()
    );

    assert_eq!(
        operator::list_model_info(database, None)
            .await
            .expect("model info all")
            .len(),
        2
    );
    assert_eq!(
        operator::list_model_info(database, Some("fresh"))
            .await
            .expect("model info status filter")
            .len(),
        1
    );
    assert!(
        operator::list_model_info(database, Some("missing-status"))
            .await
            .expect("model info missing status")
            .is_empty()
    );
    assert_eq!(
        operator::list_aliases(database, "model-alpha", None)
            .await
            .expect("aliases all")
            .len(),
        2
    );
    assert_eq!(
        operator::list_aliases(database, "model-alpha", Some("catalog"))
            .await
            .expect("aliases source filter")
            .len(),
        1
    );
    assert!(
        operator::list_aliases(database, "model-alpha", Some("missing-source"))
            .await
            .expect("aliases missing source")
            .is_empty()
    );

    assert_eq!(
        operator::repair_costs(database, None, None, Some(10), false)
            .await
            .expect("repair cost scan")
            .scanned,
        3
    );
    assert_eq!(
        operator::repair_costs(
            database,
            Some(PROVIDER_ALPHA),
            Some("2000-01-01 00:00:00"),
            Some(10),
            false
        )
        .await
        .expect("repair cost filtered scan")
        .scanned,
        2
    );
    assert_eq!(
        operator::repair_costs(
            database,
            Some("missing-provider"),
            Some("2000-01-01 00:00:00"),
            Some(10),
            false
        )
        .await
        .expect("repair cost empty scan")
        .scanned,
        0
    );

    let initial_summary = eggpool::billing::summary::load_summary(database)
        .await
        .expect("initial diagnostic summary reads");
    assert!(initial_summary.snapshot.is_none());
    assert!(initial_summary.refresh.is_none());
    assert_eq!(
        eggpool::billing::summary::fresh_complete_counts(&initial_summary),
        None
    );
    let outcome =
        eggpool::billing::summary::refresh_bounded(database, std::time::Duration::from_secs(5))
            .await
            .expect("bounded diagnostic refresh completes");
    assert!(matches!(
        outcome,
        eggpool::billing::summary::RefreshOutcome::Published { .. }
    ));
    let published = eggpool::billing::summary::load_summary(database)
        .await
        .expect("published diagnostic summary reads");
    let snapshot = published
        .snapshot
        .as_ref()
        .expect("complete diagnostic snapshot publishes");
    assert_eq!(
        (
            snapshot.pending_count,
            snapshot.delivered_count,
            snapshot.failed_count,
        ),
        (1, 1, 1)
    );
    assert_eq!(snapshot.unbillable_count, 3);
    assert!(snapshot.fresh);
    assert!(published.refresh.is_none());
    assert_eq!(
        eggpool::billing::summary::fresh_complete_counts(&published),
        Some((1, 1))
    );
    assert_eq!(
        eggpool::billing::summary::status_billing_counts(database).await,
        Some((1, 1))
    );
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_read_paths_match_nullable_filters_and_aggregates() {
    let database = Database::open(eggpool::db::DatabaseConfig::default())
        .await
        .expect("SQLite read compatibility database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("SQLite read compatibility migrations apply");
    exercise_read_paths(&database).await;
    database.close().await.expect("SQLite database closes");
}

#[cfg(feature = "postgres")]
const POSTGRES_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
#[cfg(feature = "postgres")]
const WORKER_URL_ENV_NAME: &str = "EGGPOOL_TEST_POSTGRES_READ_COMPAT_URL_ENV";
#[cfg(feature = "postgres")]
static SCHEMA_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "postgres")]
fn postgres_fixture_config(url_env: String) -> eggpool::db::DatabaseConfig {
    eggpool::db::DatabaseConfig {
        backend: DatabaseBackend::Postgres,
        url_env: Some(url_env),
        pool_max_connections: 8,
        ..eggpool::db::DatabaseConfig::default()
    }
}

#[cfg(feature = "postgres")]
fn postgres_schema_url(base_url: &str, schema: &str) -> String {
    let separator = if base_url.contains('?') { '&' } else { '?' };
    format!("{base_url}{separator}options=-csearch_path%3D{schema}%2Cpublic")
}

#[cfg(feature = "postgres")]
async fn run_postgres_read_compatibility_case() {
    let base_url = env::var(POSTGRES_URL_ENV)
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| {
            panic!(
                "{POSTGRES_URL_ENV} must be set and non-empty to run PostgreSQL read compatibility"
            )
        });
    let admin = Database::open(postgres_fixture_config(POSTGRES_URL_ENV.to_owned()))
        .await
        .expect("PostgreSQL admin connection opens for disposable schema");

    let schema = format!(
        "eggpool_read_compat_{}_{}",
        std::process::id(),
        SCHEMA_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let create_schema = schema.clone();
    admin
        .sql_call(move |connection| {
            connection.execute_batch(&format!("CREATE SCHEMA {create_schema}"))
        })
        .await
        .unwrap_or_else(|error| panic!("create isolated PostgreSQL schema: {error}"));

    let url_env = format!(
        "EGGPOOL_TEST_POSTGRES_URL_READ_{}_{}",
        std::process::id(),
        SCHEMA_COUNTER.load(Ordering::Relaxed)
    );
    let scoped_url = postgres_schema_url(&base_url, &schema);
    let executable = env::current_exe().expect("test executable path is available");
    let worker_url_env = url_env.clone();
    let worker_result = tokio::task::spawn_blocking(move || {
        let mut command = Command::new(executable);
        command
            .arg("--ignored")
            .arg("--exact")
            .arg("postgres_read_compat_case_worker")
            .arg("--nocapture")
            .env(WORKER_URL_ENV_NAME, &worker_url_env)
            .env(&worker_url_env, scoped_url);
        command.output()
    })
    .await;

    let drop_schema = schema.clone();
    admin
        .sql_call(move |connection| {
            connection.execute_batch(&format!("DROP SCHEMA {drop_schema} CASCADE"))
        })
        .await
        .unwrap_or_else(|error| panic!("drop isolated PostgreSQL schema: {error}"));
    admin
        .close()
        .await
        .expect("PostgreSQL admin connection closes");

    let output = worker_result
        .expect("PostgreSQL read compatibility worker thread completes")
        .unwrap_or_else(|error| panic!("launch PostgreSQL read compatibility worker: {error}"));
    assert!(
        output.status.success(),
        "PostgreSQL read compatibility regression failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_read_paths_match_sqlite_semantics() {
    #[cfg(feature = "postgres")]
    run_postgres_read_compatibility_case().await;
    #[cfg(not(feature = "postgres"))]
    panic!("EGGPOOL_TEST_POSTGRES_URL gate selected, but the postgres feature is not enabled");
}

#[cfg(feature = "postgres")]
#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_read_compat_case_worker() {
    let url_env = env::var(WORKER_URL_ENV_NAME).unwrap_or_else(|_| {
        panic!("{WORKER_URL_ENV_NAME} must be supplied by the PostgreSQL read compatibility parent")
    });
    if !env::var(&url_env).is_ok_and(|url| !url.trim().is_empty()) {
        panic!("{url_env} must be set and non-empty for the PostgreSQL read compatibility worker");
    }
    let database = Database::open(postgres_fixture_config(url_env))
        .await
        .expect("PostgreSQL read compatibility database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("PostgreSQL read compatibility migrations apply");
    exercise_read_paths(&database).await;
    database.close().await.expect("PostgreSQL database closes");
}
