//! O007 operator services, command coverage, and bounded metrics flush.

use std::{fs, path::Path};

use clap::Parser;
use eggpool::{
    Cli, Config,
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    db::{Database, DatabaseConfig, MigrationRunner},
    operations::{
        metrics::{MetricsWriteCoalescer, UsageMetricEvent},
        operator,
    },
};
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::params;

async fn database(path: &Path) -> Database {
    let database = Database::open(DatabaseConfig {
        path: path.display().to_string(),
        ..Default::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("canonical schema");
    database
}

fn config(directory: &TempDir) -> (Config, std::path::PathBuf) {
    let mut config = Config::default();
    let config_path = directory.path().join("config.toml");
    config.database.path = directory.path().join("usage.sqlite3").display().to_string();
    fs::write(&config_path, toml::to_string(&config).expect("config TOML")).expect("config file");
    (config, config_path)
}

#[derive(Clone, Copy)]
struct CostRepricingFixture {
    model_id: &'static str,
    upstream_protocol: Option<&'static str>,
    input_tokens: i64,
    input_tokens_reported: Option<i64>,
    output_tokens: i64,
    cache_read_tokens: i64,
    has_price_snapshot: bool,
    snapshot_has_rates: bool,
    started_at: &'static str,
}

async fn cached_pricing_database(path: &Path, fixtures: &[CostRepricingFixture]) -> Database {
    let database = database(path).await;
    let fixtures = fixtures.to_vec();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO providers (provider_id, base_url, protocols)
                 VALUES ('cached-provider', 'https://provider.invalid', '[\"openai\",\"anthropic\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id)
                 VALUES ('cached-account', 'CACHED_KEY', 1, 1.0, 'cached-provider')",
                [],
            )?;
            for fixture in fixtures {
                let model_protocol = fixture.upstream_protocol.unwrap_or("openai");
                connection.execute(
                    "INSERT INTO models (model_id, protocol, provider_id)
                     VALUES (?1, ?2, 'cached-provider')",
                    params![fixture.model_id, model_protocol],
                )?;
                if fixture.has_price_snapshot {
                    // A snapshot without a usable rate exercises the fallback
                    // estimation path rather than the priced path.
                    connection.execute(
                        "INSERT INTO model_price_snapshots (
                            model_id, provider_id, input_price_per_1k, output_price_per_1k,
                            input_per_million_microdollars, output_per_million_microdollars,
                            cache_read_per_million_microdollars)
                         VALUES (?1, 'cached-provider', ?2, ?3, ?4, ?5, ?6)",
                        params![
                            fixture.model_id,
                            fixture.snapshot_has_rates.then_some(0.003_f64),
                            fixture.snapshot_has_rates.then_some(0.012_f64),
                            fixture.snapshot_has_rates.then_some(3_000_000_i64),
                            fixture.snapshot_has_rates.then_some(12_000_000_i64),
                            fixture.snapshot_has_rates.then_some(1_000_000_i64),
                        ],
                    )?;
                }
                connection.execute(
                    "INSERT INTO requests (
                        account_id, model_id, provider_id, status, input_tokens,
                        input_tokens_reported, output_tokens, cache_read_tokens,
                        cache_read_input_tokens, cache_counter_status, cost_microdollars,
                        exactness, protocol, upstream_protocol, started_at)
                     VALUES (1, ?1, 'cached-provider', 'completed', ?2, ?3, ?4,
                        ?5, ?5, 'reported', 999, 'estimated', 'openai', ?6, ?7)",
                    params![
                        fixture.model_id,
                        fixture.input_tokens,
                        fixture.input_tokens_reported,
                        fixture.output_tokens,
                        fixture.cache_read_tokens,
                        fixture.upstream_protocol,
                        fixture.started_at,
                    ],
                )?;
            }
            Ok(())
        })
        .await
        .expect("cached repricing fixtures insert");
    database
}

#[tokio::test]
async fn model_info_stats_cost_and_explain_services_are_real_and_safe() {
    let directory = tempfile::tempdir().expect("temp root");
    let (config, _) = config(&directory);
    let database = database(&directory.path().join("usage.sqlite3")).await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "INSERT INTO providers (provider_id,base_url,protocols) VALUES ('fixture','https://fixture.invalid','[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name,api_key_env,enabled,weight,provider_id) VALUES ('fixture-account','FIXTURE_KEY',1,1.0,'fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id,protocol,provider_id) VALUES ('fixture-model','openai','fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO model_price_snapshots (model_id,provider_id,input_price_per_1k,output_price_per_1k) VALUES ('fixture-model','fixture',1.0,2.0)",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests (account_id,model_id,provider_id,status,input_tokens,output_tokens,cost_microdollars,exactness,protocol,upstream_protocol,started_at) VALUES (1,'fixture-model','fixture','completed',1000,1000,999999999,'estimated','openai','anthropic',datetime('now','-1 minute'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO model_info_canonical (model_id,status,detail_json,provenance_json,conflicts_json) VALUES ('fixture-model','sparse_new','{}','{\"sources\":[\"provider_catalog\"]}','{}')",
                [],
            )?;
            connection.execute(
                "INSERT INTO model_info_aliases (model_id,provider_id,alias,source) VALUES ('fixture-model','fixture','fixture-alias','curated')",
                [],
            )?;
            connection.execute(
                "INSERT INTO model_info_observations (model_id,provider_id,source,source_model_id,confidence,raw_hash,normalized_json,raw_json) VALUES ('fixture-model','fixture','fixture-source','fixture-source-model',0.9,'fixture-hash','{\"display_name\":\"safe\"}','{\"raw\":\"must not render\"}')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("seed operator rows");

    let aliases = operator::list_aliases(&database, "fixture-model", Some("curated"))
        .await
        .expect("aliases");
    assert_eq!(aliases.len(), 1);
    assert_eq!(
        operator::list_model_info(&database, Some("sparse_new"))
            .await
            .expect("model info")
            .len(),
        1
    );
    assert!(
        operator::show_model_info(&database, "FIXTURE-MODEL")
            .await
            .expect("show")
            .is_some()
    );
    let observations = operator::list_compact_model_observations(&database, "FIXTURE-MODEL")
        .await
        .expect("compact model observations");
    assert_eq!(observations.len(), 2);
    assert_eq!(observations[0]["source"], "fixture-source");
    assert_eq!(observations[0]["display_name"], "safe");
    assert_eq!(observations[1]["source"], "provider_catalog");
    assert_eq!(observations[1]["provider_id"], "fixture");
    assert!(observations[0].get("raw_json").is_none());
    assert!(observations[0].get("raw_hash").is_none());

    let explain = operator::explain_dashboard(&database, "24h", "hour", "provider_model")
        .await
        .expect("dashboard explain");
    assert_eq!(explain.len(), 6);
    assert!(operator::validate_period("invalid").is_err());
    assert!(operator::validate_dashboard_options("24h", "week", "provider").is_err());

    let transcoding = operator::transcoding_stats(&database, "24h")
        .await
        .expect("transcoding stats");
    assert_eq!(transcoding["transcoded_count"], 1);

    let dry = operator::recompute_costs(&database, None, false)
        .await
        .expect("dry recompute");
    assert_eq!(dry.updated, 1);
    let still_original: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT cost_microdollars FROM requests WHERE id=1",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("original cost");
    assert_eq!(still_original, 999_999_999);

    let applied = operator::recompute_costs(&database, None, true)
        .await
        .expect("apply recompute");
    assert_eq!(applied.updated, 1);
    let repaired = operator::repair_costs(&database, None, None, None, true)
        .await
        .expect("repair");
    assert_eq!(repaired.skipped_provider_reported, 0);
    database.close().await.expect("close");
    let _ = config;
}

#[tokio::test]
async fn metrics_flush_coalesces_additively_and_rebuffers_on_capacity() {
    let directory = tempfile::tempdir().expect("temp root");
    let (mut config, _) = config(&directory);
    config.metrics.max_buffered_events = 2;
    let database = database(&directory.path().join("usage.sqlite3")).await;
    let coalescer = MetricsWriteCoalescer::new(&config.metrics, database.clone());
    assert!(
        UsageMetricEvent::now("fixture", "model", 7, "openai", "success")
            .bucket_start
            .contains(' ')
    );
    let mut first = UsageMetricEvent::now("fixture", "model", 7, "openai", "success");
    first.bucket_start = "2026-01-01T00:00:00Z".into();
    first.input_tokens = 3;
    assert!(coalescer.record_usage(first.clone()));
    assert!(coalescer.record_usage(first));
    assert_eq!(coalescer.snapshot().buffered_events, 2);
    assert_eq!(coalescer.flush().await.expect("flush"), 1);
    let row: (String, i64, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT bucket_start,request_count,input_tokens FROM usage_rollups WHERE provider_id='fixture'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("rollup row");
    assert_eq!(row, ("2026-01-01 00:00:00".into(), 2, 6));
    assert_eq!(coalescer.flush().await.expect("empty flush"), 0);
    database.close().await.expect("close");
}

#[test]
fn every_o007_parser_variant_has_a_real_operation_entrypoint() {
    for args in [
        ["eggpool", "accounts", "list"].as_slice(),
        ["eggpool", "accounts", "status"].as_slice(),
        ["eggpool", "accounts", "explain", "--model", "m"].as_slice(),
        ["eggpool", "models", "refresh"].as_slice(),
        ["eggpool", "modelinfo", "aliases", "m"].as_slice(),
        ["eggpool", "modelinfo", "list"].as_slice(),
        ["eggpool", "modelinfo", "refresh"].as_slice(),
        ["eggpool", "modelinfo", "repair"].as_slice(),
        ["eggpool", "modelinfo", "show", "m"].as_slice(),
        ["eggpool", "stats", "transcoding"].as_slice(),
        ["eggpool", "stats", "recompute-costs"].as_slice(),
        ["eggpool", "stats", "repair-costs"].as_slice(),
        ["eggpool", "stats", "explain-dashboard"].as_slice(),
    ] {
        Cli::try_parse_from(args).expect("O007 command parses");
    }
}

#[tokio::test]
async fn every_o007_dispatch_path_reaches_rust_behavior() {
    let directory = tempfile::tempdir().expect("temp root");
    let (config, config_path) = config(&directory);
    let commands: Vec<Vec<String>> = vec![
        vec!["accounts".into(), "list".into()],
        vec!["accounts".into(), "status".into()],
        vec![
            "accounts".into(),
            "explain".into(),
            "--model".into(),
            "m".into(),
        ],
        vec!["models".into(), "refresh".into()],
        vec!["modelinfo".into(), "aliases".into(), "m".into()],
        vec!["modelinfo".into(), "list".into()],
        vec!["modelinfo".into(), "refresh".into()],
        vec!["modelinfo".into(), "repair".into()],
        vec!["modelinfo".into(), "show".into(), "m".into()],
        vec!["stats".into(), "transcoding".into()],
        vec!["stats".into(), "recompute-costs".into()],
        vec!["stats".into(), "repair-costs".into()],
        vec!["stats".into(), "explain-dashboard".into()],
    ];
    for command in commands {
        let mut args = vec![
            "eggpool".to_owned(),
            "--config".to_owned(),
            config_path.display().to_string(),
        ];
        args.extend(command);
        let result = eggpool::run(args).await;
        if let Err(eggpool::AppError::Bootstrap(eggpool::BootstrapError::NotImplemented {
            command,
        })) = result
        {
            panic!("O007 dispatch fell through to NotImplemented: {command}");
        }
    }
    let _ = config;
}

type RollupRow = (
    String,
    i64,
    i64,
    i64,
    i64,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    i64,
    i64,
    i64,
);

#[allow(clippy::too_many_arguments)]
fn metric_event(
    bucket: &str,
    provider: &str,
    model: &str,
    status: &str,
    input_tokens: i64,
    output_tokens: i64,
    cost: i64,
    latency_ms: i64,
    first_byte_ms: Option<i64>,
) -> UsageMetricEvent {
    let mut event = UsageMetricEvent::now(provider, model, 7, "openai", status);
    event.bucket_start = bucket.into();
    event.input_tokens = input_tokens;
    event.output_tokens = output_tokens;
    event.cost_microdollars = cost;
    event.latency_ms = latency_ms;
    event.first_byte_ms = first_byte_ms;
    event.bytes_received = 11;
    event.bytes_emitted = 13;
    event
}

#[tokio::test]
async fn metrics_flush_writes_many_rows_additively_in_one_transaction() {
    let directory = tempfile::tempdir().expect("temp root");
    let (config, _) = config(&directory);
    let database = database(&directory.path().join("usage.sqlite3")).await;
    let coalescer = MetricsWriteCoalescer::new(&config.metrics, database.clone());
    assert!(coalescer.record_usage(metric_event(
        "2026-02-01T00:00:00Z",
        "fixture",
        "model-a",
        "success",
        10,
        20,
        100,
        10,
        Some(5)
    )));
    assert!(coalescer.record_usage(metric_event(
        "2026-02-01T00:00:00Z",
        "fixture",
        "model-a",
        "success",
        30,
        40,
        200,
        30,
        None
    )));
    assert!(coalescer.record_usage(metric_event(
        "2026-02-01T00:00:00Z",
        "fixture",
        "model-b",
        "error",
        1,
        2,
        7,
        50,
        Some(9)
    )));
    assert_eq!(coalescer.snapshot().buffered_rows, 2);
    assert_eq!(coalescer.flush().await.expect("flush"), 2);
    let snapshot = coalescer.snapshot();
    assert_eq!(snapshot.last_flush_rows, 2);
    assert_eq!(snapshot.total_flushed, 3);
    assert_eq!(snapshot.flush_failures, 0);

    let rows: Vec<RollupRow> = database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT model_id, request_count, error_count, input_tokens,\
                 output_tokens, cost_microdollars, latency_ms_sum,\
                 latency_ms_min, latency_ms_max, first_byte_ms_sum,\
                 first_byte_ms_count, bytes_received FROM usage_rollups ORDER BY model_id",
            )?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                        row.get(9)?,
                        row.get(10)?,
                        row.get(11)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .expect("rollup rows");
    assert_eq!(rows.len(), 2);
    let expected_a: RollupRow = (
        "model-a".to_owned(),
        2,
        0,
        40,
        60,
        300,
        40,
        Some(10),
        Some(30),
        5,
        1,
        22,
    );
    assert_eq!(rows[0], expected_a);
    let expected_b: RollupRow = (
        "model-b".to_owned(),
        1,
        1,
        1,
        2,
        7,
        50,
        Some(50),
        Some(50),
        9,
        1,
        11,
    );
    assert_eq!(rows[1], expected_b);
    database.close().await.expect("close");
}

#[tokio::test]
async fn metrics_failed_flush_rebuffers_exactly_and_keeps_concurrent_events() {
    let directory = tempfile::tempdir().expect("temp root");
    let (config, _) = config(&directory);
    let database = database(&directory.path().join("usage.sqlite3")).await;
    let coalescer = MetricsWriteCoalescer::new(&config.metrics, database.clone());
    assert!(coalescer.record_usage(metric_event(
        "2026-03-01T00:00:00Z",
        "fixture",
        "model-a",
        "success",
        5,
        5,
        5,
        5,
        None
    )));
    assert!(coalescer.record_usage(metric_event(
        "2026-03-01T00:00:00Z",
        "fixture",
        "model-a",
        "success",
        7,
        7,
        7,
        7,
        None
    )));
    assert!(coalescer.record_usage(metric_event(
        "2026-03-01T00:00:00Z",
        "fixture",
        "model-b",
        "success",
        1,
        1,
        1,
        1,
        None
    )));
    // A closed database fails the flush deterministically; the single owned
    // batch must come back without duplication or loss.
    database.close().await.expect("close");
    let failed = coalescer.flush().await.expect_err("flush fails");
    assert!(format!("{failed}").contains("database operation failed"));
    let snapshot = coalescer.snapshot();
    assert_eq!(snapshot.flush_failures, 1);
    assert_eq!(snapshot.total_flushed, 0);
    assert_eq!(snapshot.buffered_events, 3);
    assert_eq!(snapshot.buffered_rows, 2);
    // A retry against the same closed database is idempotent: still exactly
    // the same three events, never doubled.
    coalescer.flush().await.expect_err("retry fails");
    let snapshot = coalescer.snapshot();
    assert_eq!(snapshot.flush_failures, 2);
    assert_eq!(snapshot.buffered_events, 3);

    // An event recorded while a failing flush is in flight lands either in
    // the failed batch or in the live buffer; both paths must converge to
    // the exact total without loss or duplication.
    let concurrent = coalescer.clone();
    let flush = tokio::spawn(async move { concurrent.flush().await });
    assert!(coalescer.record_usage(metric_event(
        "2026-03-01T00:00:00Z",
        "fixture",
        "model-c",
        "success",
        2,
        2,
        2,
        2,
        None
    )));
    flush.await.expect("flush joins").expect_err("flush fails");
    let snapshot = coalescer.snapshot();
    assert_eq!(snapshot.buffered_events, 4);
    assert_eq!(snapshot.total_dropped, 0);
}

#[tokio::test]
async fn metrics_immediate_mode_flushes_through_the_same_boundary() {
    let directory = tempfile::tempdir().expect("temp root");
    let (mut config, _) = config(&directory);
    config.metrics.write_mode = "immediate".into();
    let database = database(&directory.path().join("usage.sqlite3")).await;
    let coalescer = MetricsWriteCoalescer::new(&config.metrics, database.clone());
    assert_eq!(coalescer.write_mode(), "immediate");
    // Immediate mode never buffers through the synchronous entry point.
    assert!(!coalescer.record_usage(metric_event(
        "2026-04-01T00:00:00Z",
        "fixture",
        "model-a",
        "success",
        4,
        4,
        4,
        4,
        None
    )));
    assert!(
        coalescer
            .record_usage_async(metric_event(
                "2026-04-01T00:00:00Z",
                "fixture",
                "model-a",
                "success",
                4,
                6,
                8,
                12,
                Some(3)
            ))
            .await
            .expect("immediate record")
    );
    let row: (i64, i64, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT request_count, input_tokens, first_byte_ms_sum FROM usage_rollups WHERE provider_id='fixture'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("rollup row");
    assert_eq!(row, (1, 4, 3));
    assert_eq!(coalescer.snapshot().total_flushed, 1);
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_uses_uncached_input_and_separate_cache_read() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = database(&directory.path().join("cached-pricing.sqlite3")).await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "INSERT INTO providers (provider_id, base_url, protocols)
                 VALUES ('cached-provider', 'https://provider.invalid', '[]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id)
                 VALUES ('cached-account', 'CACHED_KEY', 1, 1.0, 'cached-provider')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id)
                 VALUES ('cached-model', 'openai', 'cached-provider')",
                [],
            )?;
            connection.execute(
                "INSERT INTO model_price_snapshots (
                    model_id, provider_id, input_price_per_1k, output_price_per_1k,
                    input_per_million_microdollars, output_per_million_microdollars,
                    cache_read_per_million_microdollars)
                 VALUES ('cached-model', 'cached-provider', 0.003, 0.012,
                    3000000, 12000000, 1000000)",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests (
                    account_id, model_id, provider_id, status, input_tokens,
                    input_tokens_reported, output_tokens, cache_read_tokens,
                    cache_read_input_tokens, cache_counter_status, cost_microdollars,
                    exactness, protocol, upstream_protocol, started_at)
                 VALUES (1, 'cached-model', 'cached-provider', 'completed', 7, 10,
                    2, 3, 3, 'reported', 999, 'estimated', 'openai', 'openai',
                    datetime('now', '-1 minute'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("canonical cached pricing fixture inserts");

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("dry cached repricing");
    assert_eq!(summary.updated, 1);
    assert_eq!(summary.changes.len(), 1);
    assert_eq!(
        summary.changes[0].new_cost, 48,
        "7 uncached input + 3 cache-read + 2 output are priced in separate components"
    );
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_pre_change_openai_row_does_not_double_bill_cache_read() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("pre-change-pricing.sqlite3"),
        &[CostRepricingFixture {
            model_id: "pre-change-openai",
            upstream_protocol: Some("openai"),
            input_tokens: 10,
            input_tokens_reported: Some(10),
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: true,
            snapshot_has_rates: true,
            started_at: "2026-12-10 00:00:00",
        }],
    )
    .await;

    let dry_run = operator::recompute_costs(&database, None, false)
        .await
        .expect("dry-run repricing");
    assert_eq!(dry_run.changes[0].new_cost, 48);
    assert_eq!(dry_run.pre_change_inclusive_rows, 1);
    assert_eq!(dry_run.canonical_uncached_input_rows, 0);
    assert_eq!(
        dry_run.input_convention_boundary,
        operator::COST_REPRICING_BOUNDARY
    );
    let before_apply: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT cost_microdollars FROM requests WHERE model_id='pre-change-openai'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("stored cost before apply");
    assert_eq!(before_apply, 999, "dry run does not rewrite the stored row");

    let applied = operator::recompute_costs(&database, None, true)
        .await
        .expect("apply repricing");
    assert_eq!(applied.changes[0].new_cost, dry_run.changes[0].new_cost);
    let after_apply: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT cost_microdollars FROM requests WHERE model_id='pre-change-openai'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("stored cost after apply");
    assert_eq!(after_apply, 48);
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_pre_change_gemini_row_does_not_double_bill_cache_read() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("pre-change-gemini-pricing.sqlite3"),
        &[CostRepricingFixture {
            model_id: "pre-change-gemini",
            upstream_protocol: Some("gemini"),
            input_tokens: 10,
            input_tokens_reported: Some(10),
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: true,
            snapshot_has_rates: true,
            started_at: "2026-12-10 00:00:00",
        }],
    )
    .await;

    let dry_run = operator::recompute_costs(&database, None, false)
        .await
        .expect("dry-run Gemini repricing");
    assert_eq!(dry_run.changes[0].new_cost, 48);
    assert_eq!(dry_run.pre_change_inclusive_rows, 1);
    assert_eq!(dry_run.canonical_uncached_input_rows, 0);

    let applied = operator::recompute_costs(&database, None, true)
        .await
        .expect("apply Gemini repricing");
    assert_eq!(applied.changes[0].new_cost, 48);
    let stored: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT cost_microdollars FROM requests WHERE model_id='pre-change-gemini'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("stored Gemini cost");
    assert_eq!(stored, 48);
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_canonical_gemini_row_is_priced_unchanged() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("canonical-gemini-pricing.sqlite3"),
        &[CostRepricingFixture {
            model_id: "canonical-gemini",
            upstream_protocol: Some("gemini"),
            input_tokens: 7,
            input_tokens_reported: Some(10),
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: true,
            snapshot_has_rates: true,
            started_at: "2026-12-12 00:00:00",
        }],
    )
    .await;

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("canonical Gemini repricing");
    assert_eq!(summary.changes[0].new_cost, 48);
    assert_eq!(summary.pre_change_inclusive_rows, 0);
    assert_eq!(summary.canonical_uncached_input_rows, 1);
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_anthropic_input_is_not_reduced_in_either_era() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("anthropic-pricing.sqlite3"),
        &[
            CostRepricingFixture {
                model_id: "anthropic-pre-change",
                upstream_protocol: Some("anthropic"),
                input_tokens: 7,
                input_tokens_reported: Some(7),
                output_tokens: 2,
                cache_read_tokens: 3,
                has_price_snapshot: true,
                snapshot_has_rates: true,
                started_at: "2026-12-10 00:00:00",
            },
            CostRepricingFixture {
                model_id: "anthropic-post-change",
                upstream_protocol: Some("anthropic"),
                input_tokens: 7,
                input_tokens_reported: Some(7),
                output_tokens: 2,
                cache_read_tokens: 3,
                has_price_snapshot: true,
                snapshot_has_rates: true,
                started_at: "2026-12-12 00:00:00",
            },
        ],
    )
    .await;

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("Anthropic repricing");
    for model_id in ["anthropic-pre-change", "anthropic-post-change"] {
        let change = summary
            .changes
            .iter()
            .find(|change| change.model_id == model_id)
            .expect("Anthropic row is repriced");
        assert_eq!(
            change.new_cost, 48,
            "Anthropic input excludes the cache read in either era"
        );
    }
    assert_eq!(summary.canonical_uncached_input_rows, 2);
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_missing_reported_prompt_uses_canonical_default() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("missing-reported-prompt.sqlite3"),
        &[CostRepricingFixture {
            model_id: "missing-reported-prompt",
            upstream_protocol: Some("openai"),
            input_tokens: 10,
            input_tokens_reported: None,
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: true,
            snapshot_has_rates: true,
            started_at: "2026-12-12 00:00:00",
        }],
    )
    .await;

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("missing reported prompt repricing");
    assert_eq!(summary.changes[0].new_cost, 57);
    assert_eq!(summary.pre_change_inclusive_rows, 0);
    assert_eq!(summary.canonical_uncached_input_rows, 1);
    assert_eq!(
        summary.input_convention_boundary,
        operator::COST_REPRICING_BOUNDARY
    );
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repricing_summary_counts_both_input_conventions() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("mixed-convention-pricing.sqlite3"),
        &[
            CostRepricingFixture {
                model_id: "legacy-openai",
                upstream_protocol: Some("openai"),
                input_tokens: 10,
                input_tokens_reported: Some(10),
                output_tokens: 2,
                cache_read_tokens: 3,
                has_price_snapshot: true,
                snapshot_has_rates: true,
                started_at: "2026-12-10 00:00:00",
            },
            CostRepricingFixture {
                model_id: "canonical-openai",
                upstream_protocol: Some("openai"),
                input_tokens: 7,
                input_tokens_reported: Some(10),
                output_tokens: 2,
                cache_read_tokens: 3,
                has_price_snapshot: true,
                snapshot_has_rates: true,
                started_at: "2026-12-12 00:00:00",
            },
        ],
    )
    .await;

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("mixed convention repricing");
    assert_eq!(summary.pre_change_inclusive_rows, 1);
    assert_eq!(summary.canonical_uncached_input_rows, 1);
    assert_eq!(
        summary.input_convention_boundary,
        operator::COST_REPRICING_BOUNDARY
    );
    database.close().await.expect("close");
}

/// The fallback estimation path prices the counter the per-row decision
/// returns. The pre-change row stores 10 input tokens that already contain
/// its 3 cache-read tokens, so the estimate is 7 uncached input tokens plus 2
/// output tokens, not 10 uncached input tokens.
#[tokio::test]
async fn operator_repricing_fallback_estimate_uses_the_decided_input_counter() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("fallback-pricing.sqlite3"),
        &[CostRepricingFixture {
            model_id: "fallback-pre-change-openai",
            upstream_protocol: Some("openai"),
            input_tokens: 10,
            input_tokens_reported: Some(10),
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: true,
            snapshot_has_rates: false,
            started_at: "2026-12-10 00:00:00",
        }],
    )
    .await;

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("fallback repricing");
    assert_eq!(summary.changes[0].new_cost, 51);
    assert_eq!(summary.changes[0].new_exactness, "estimated");
    assert_eq!(summary.pre_change_inclusive_rows, 1);
    assert_eq!(summary.skipped_no_snapshot, 0);
    database.close().await.expect("close");
}

/// A row with no price snapshot is not priced at all, and that is unchanged
/// by this milestone: the stored amount of a row written after the convention
/// change does not change.
#[tokio::test]
async fn operator_repricing_skips_a_row_without_a_price_snapshot() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("no-snapshot-pricing.sqlite3"),
        &[CostRepricingFixture {
            model_id: "no-snapshot-openai",
            upstream_protocol: Some("openai"),
            input_tokens: 10,
            input_tokens_reported: Some(10),
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: false,
            snapshot_has_rates: true,
            started_at: "2026-12-10 00:00:00",
        }],
    )
    .await;

    let summary = operator::recompute_costs(&database, None, false)
        .await
        .expect("no-snapshot repricing");
    assert_eq!(summary.scanned, 1);
    assert_eq!(summary.skipped_no_snapshot, 1);
    assert!(
        summary.changes.is_empty(),
        "a row with no price is not priced"
    );
    assert_eq!(summary.pre_change_inclusive_rows, 0);
    assert_eq!(summary.canonical_uncached_input_rows, 0);
    let stored: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT cost_microdollars FROM requests WHERE model_id='no-snapshot-openai'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("stored cost reads");
    assert_eq!(stored, 999, "the dry run rewrites no stored row");
    database.close().await.expect("close");
}

#[tokio::test]
async fn operator_repair_reprices_pre_change_local_estimate() {
    let directory = tempfile::tempdir().expect("temp root");
    let database = cached_pricing_database(
        &directory.path().join("repair-pre-change.sqlite3"),
        &[CostRepricingFixture {
            model_id: "repair-pre-change-openai",
            upstream_protocol: Some("openai"),
            input_tokens: 10,
            input_tokens_reported: Some(10),
            output_tokens: 2,
            cache_read_tokens: 3,
            has_price_snapshot: true,
            snapshot_has_rates: true,
            started_at: "2026-12-10 00:00:00",
        }],
    )
    .await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "UPDATE requests
                 SET cost_microdollars=225000000, exactness='estimated',
                     local_cost_microdollars=57, local_cost_exactness='derived'
                 WHERE model_id='repair-pre-change-openai'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("store suspicious cost and legacy local estimate");

    let summary = operator::repair_costs(&database, None, None, None, false)
        .await
        .expect("dry-run repair");
    assert_eq!(summary.repaired, 1);
    assert_eq!(summary.changes[0].new_cost, 48);
    assert_eq!(summary.changes[0].new_exactness, "derived");
    database.close().await.expect("close");
}

#[tokio::test]
async fn explain_accounts_keeps_an_exact_catalog_id_ending_in_a_provider_name() {
    let directory = tempfile::tempdir().expect("temp root");
    let (mut config, _) = config(&directory);
    let exact = "vendor/fixture";
    let mut provider = ProviderConfig {
        id: "fixture".to_owned(),
        base_url: "https://fixture.invalid".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(AccountConfig {
        name: "fixture-account".to_owned(),
        ..Default::default()
    });
    config.providers.insert("fixture".to_owned(), provider);

    let database = database(&directory.path().join("usage.sqlite3")).await;
    let exact_owned = exact.to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO providers (provider_id,base_url,protocols) VALUES ('fixture','https://fixture.invalid','[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name,api_key_env,enabled,weight,provider_id) VALUES ('fixture-account','UNUSED',1,1.0,'fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id,protocol,provider_id) VALUES (?1,'openai','fixture')",
                params![exact_owned.clone()],
            )?;
            connection.execute(
                "INSERT INTO provider_model_metadata (model_id,provider_id,protocol,resolution_status) VALUES (?1,'fixture','openai','resolved')",
                params![exact_owned.clone()],
            )?;
            connection.execute(
                "INSERT INTO account_models (account_id,model_id,enabled) SELECT id,?1,1 FROM accounts WHERE name = 'fixture-account'",
                params![exact_owned],
            )?;
            Ok(())
        })
        .await
        .expect("operator exact-id rows seed");

    let explain =
        operator::explain_accounts(&config, &database, exact, None, Some("openai"), true, true)
            .await
            .expect("explain resolves the exact catalog id");
    let candidates = explain["candidates"].as_array().expect("candidate array");
    assert_eq!(candidates.len(), 1, "{explain}");
    assert_eq!(candidates[0]["canonical_model_id"], exact);
    assert_eq!(candidates[0]["account_name"], "fixture-account");
    database.close().await.expect("close");
}

#[tokio::test]
async fn explain_accounts_near_resolves_an_env_file_credential() {
    let directory = tempfile::tempdir().expect("temp root");
    let (mut config, config_path) = config(&directory);
    let env_name = format!("EGGPOOL_O007_ENV_FILE_KEY_{}", std::process::id());
    fs::write(
        directory.path().join(".env"),
        format!("{env_name}=fixture-secret\n"),
    )
    .expect("env file writes");
    let exact = "envfixture-model";
    let mut provider = ProviderConfig {
        id: "envfixture".to_owned(),
        base_url: "https://fixture.invalid".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "bearer".to_owned(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(AccountConfig {
        name: "env-account".to_owned(),
        enabled: true,
        api_key_env: env_name.clone(),
        ..Default::default()
    });
    config.providers.insert("envfixture".to_owned(), provider);

    let database = database(&directory.path().join("usage.sqlite3")).await;
    let exact_owned = exact.to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO providers (provider_id,base_url,protocols) VALUES ('envfixture','https://fixture.invalid','[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name,api_key_env,enabled,weight,provider_id) VALUES ('env-account',?1,1,1.0,'envfixture')",
                params![env_name],
            )?;
            connection.execute(
                "INSERT INTO models (model_id,protocol,provider_id) VALUES (?1,'openai','envfixture')",
                params![exact_owned.clone()],
            )?;
            connection.execute(
                "INSERT INTO account_models (account_id,model_id,enabled) SELECT id,?1,1 FROM accounts WHERE name = 'env-account'",
                params![exact_owned],
            )?;
            Ok(())
        })
        .await
        .expect("env-fixture rows seed");

    let explain = operator::explain_accounts_near(
        &config,
        Some(&config_path),
        &database,
        exact,
        None,
        Some("openai"),
        true,
        true,
    )
    .await
    .expect("explain loads the env-file credential");
    let candidates = explain["candidates"].as_array().expect("candidate array");
    assert_eq!(candidates.len(), 1, "{explain}");
    assert_eq!(candidates[0]["account_name"], "env-account");
    let accounts = explain["accounts"].as_array().expect("account array");
    let account = accounts
        .iter()
        .find(|account| account["name"] == "env-account")
        .expect("account row");
    assert_eq!(account["credential_configured"], true);
    assert_eq!(account["status"], "configured");
    assert_eq!(account["gates"]["credentials_usable"], true);
    database.close().await.expect("close");
}
