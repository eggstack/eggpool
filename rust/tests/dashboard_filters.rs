//! Dashboard filter contract: a submitted `(any …)` option means no filter.

use eggpool::db::{
    DashboardRepository, Database, DatabaseConfig, MigrationRunner, UsageRollupRepository,
};
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::params;

async fn open_database(directory: &TempDir, name: &str) -> Database {
    let path = directory.path().join(format!("{name}.sqlite3"));
    let database = Database::open(DatabaseConfig {
        path: path.display().to_string(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env) VALUES (1, 'account-a', 'KEY_A')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env) VALUES (2, 'account-b', 'KEY_B')",
                [],
            )?;
            connection.execute("INSERT INTO models (model_id) VALUES ('model-a')", [])?;
            for (request_id, account_id) in [(1, 1), (2, 2)] {
                connection.execute(
                    "INSERT INTO requests (id, account_id, model_id, status, started_at, completed_at) \
                     VALUES (?1, ?2, 'model-a', 'completed', datetime('now','-1 minute'), datetime('now','-1 minute'))",
                    params![request_id, account_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("fixture rows insert");
    database
}

#[tokio::test(flavor = "current_thread")]
async fn blank_timeseries_filters_mean_no_filter() {
    // The filter forms submit `(any account)` as an empty value, which
    // deserializes to `Some("")`. The SQL guards read
    // `?N IS NULL OR column = ?N`, so a blank value skipped the `IS NULL`
    // short-circuit and matched nothing: the page reported "no requests" for
    // a filter the operator never set.
    let directory = tempfile::tempdir().expect("fixture directory");
    let database = open_database(&directory, "blank").await;
    let repository = DashboardRepository::new(&database);

    let (rows, _) = repository
        .grouped_timeseries_json(
            "24h".into(),
            "hour".into(),
            "model".into(),
            Some(String::new()),
            Some(String::new()),
        )
        .await
        .expect("grouped series");
    assert!(!rows.is_empty(), "a blank account filter hid every series");

    let rows = repository
        .timeseries_json("24h".into(), "hour".into(), Some("  ".into()), None)
        .await
        .expect("plain series");
    assert!(
        !rows.is_empty(),
        "a whitespace account filter hid every point"
    );

    // A real account name still narrows the result.
    let (filtered, _) = repository
        .grouped_timeseries_json(
            "24h".into(),
            "hour".into(),
            "account".into(),
            Some("account-a".into()),
            None,
        )
        .await
        .expect("grouped series");
    assert_eq!(filtered.len(), 1, "account filter must scope the series");
    let account = filtered[0]
        .get("account_name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert_eq!(account, "account-a");

    database.close().await.expect("database closes");
}

#[tokio::test(flavor = "current_thread")]
async fn cache_observability_uses_shared_canonical_read_share() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = open_database(&directory, "cache-share").await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, started_at, input_tokens,
                    output_tokens, cache_read_tokens, cache_counter_status)
                 VALUES (1, 'model-a', 'completed', datetime('now','-1 minute'),
                    7, 2, 3, 'reported')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("canonical cache fixture inserts");

    let stats = DashboardRepository::new(&database)
        .observability_stats("24h")
        .await
        .expect("observability stats project");
    let cache = &stats["cache_observability"];
    assert_eq!(cache["input_tokens_total"].as_i64(), Some(7));
    assert_eq!(cache["cache_read_tokens_canonical"].as_i64(), Some(3));
    assert_eq!(cache["cache_eligible_input_tokens"].as_i64(), Some(10));
    assert_eq!(cache["cache_read_share_pct"].as_f64(), Some(30.0));
    database.close().await.expect("database closes");
}

#[tokio::test(flavor = "current_thread")]
async fn dashboard_cache_share_matches_the_canonical_projection_everywhere() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = open_database(&directory, "canonical-cache-share").await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, started_at, input_tokens,
                    output_tokens, cache_read_tokens, cache_write_tokens,
                    cache_counter_status)
                 VALUES (1, 'model-a', 'completed', datetime('now','-1 minute'),
                    0, 2, 50, 10, 'reported')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fully cached request inserts");

    let repository = DashboardRepository::new(&database);
    let summary = UsageRollupRepository::new(&database)
        .dashboard_summary_basic("24h")
        .await
        .expect("overview summary reads");
    let overview_share_pct = eggpool::public_stats::cache_read_share_pct(
        summary.total_cache_read_tokens,
        summary.total_input_tokens,
    );
    let data = repository.load("24h").await.expect("dashboard rows load");
    let account = data
        .accounts
        .iter()
        .find(|row| row.name == "account-a")
        .expect("account row exists");
    let model = data
        .models
        .iter()
        .find(|row| row.model_id == "model-a")
        .expect("model row exists");
    let stats = repository
        .observability_stats("24h")
        .await
        .expect("cache projection reads");
    let cache = &stats["cache_observability"];

    assert_eq!(overview_share_pct, 100.0);
    assert_eq!(account.cache_read_ratio, Some(1.0));
    assert_eq!(model.cache_read_ratio, Some(1.0));
    assert_eq!(cache["cache_eligible_input_tokens"].as_i64(), Some(50));
    assert_eq!(
        cache["cache_read_share_pct"].as_f64(),
        Some(overview_share_pct)
    );
    assert_eq!(
        account.cache_read_ratio.expect("account share") * 100.0,
        overview_share_pct
    );
    assert_eq!(
        model.cache_read_ratio.expect("model share") * 100.0,
        overview_share_pct
    );

    // The summary renderer and JSON projection must keep reading the shared
    // canonical helper, rather than restoring a local denominator.
    let overview_source = include_str!("../src/server/dashboard/render/overview.rs");
    assert!(overview_source.contains("crate::public_stats::cache_read_share_pct"));
    assert!(overview_source.contains("\"cache_read_ratio\": cache_read_ratio(summary)"));
    // The payload publishes no hit-rate-named key, dead or otherwise.
    assert!(
        !cache
            .as_object()
            .expect("cache projection is an object")
            .keys()
            .any(|key| key.contains("hit_rate")),
        "the console cache projection publishes a hit-rate-named key: {cache}"
    );
    database.close().await.expect("database closes");
}

#[test]
fn dashboard_cache_share_uses_share_labels_not_hit_rate_labels() {
    let overview_source = include_str!("../src/server/dashboard/render/overview.rs");
    let cache_source = include_str!("../src/server/dashboard/render/cache.rs");
    let accounts_source = include_str!("../src/server/dashboard/render/accounts.rs");
    let models_source = include_str!("../src/server/dashboard/render/models.rs");
    assert!(overview_source.contains("\"Cache-read share\""));
    assert!(cache_source.contains("\"Cache-read share\""));
    assert!(overview_source.contains(
        "Cache-read share is cache-read tokens divided by uncached input tokens plus cache-read tokens."
    ));
    assert!(cache_source.contains("cache reads / (uncached input + cache reads)"));
    let table_tooltip = "Cache-read share is cache-read tokens divided by uncached input tokens plus cache-read tokens.";
    assert!(accounts_source.contains(table_tooltip));
    assert!(models_source.contains(table_tooltip));
    assert!(!overview_source.contains("hit rate"));
    assert!(!cache_source.contains("hit rate"));
    let runtime_source = include_str!("../src/server/dashboard/render/runtime.rs");
    assert!(!runtime_source.contains("hit rate"));
}

/// The overview card and the cache page's card both publish the share, so both
/// state the pre-change-row boundary. The plan asked for the boundary to be
/// stated once; it is stated in one sentence, carried by each surface that
/// publishes the figure, and this pins the single wording both placements use.
#[test]
fn dashboard_boundary_sentence_is_identical_on_both_share_surfaces() {
    const BOUNDARY: &str = "Rows written before the canonical input-token convention retain their earlier convention, so mixed windows can understate the share.";
    let surfaces = [
        (
            "overview card",
            include_str!("../src/server/dashboard/render/overview.rs"),
        ),
        (
            "cache page card",
            include_str!("../src/server/dashboard/render/runtime.rs"),
        ),
    ];
    for (surface, source) in surfaces {
        assert_eq!(
            source.matches(BOUNDARY).count(),
            1,
            "{surface} must state the boundary once, in the shared wording"
        );
    }
}

/// A model whose per-status group rows straddle the projection's 100-row limit
/// used to be reported with only part of its traffic: the limit was applied to
/// `(entity, status)` groups instead of to whole entities.
#[tokio::test]
async fn observability_projection_never_reports_a_partially_counted_model() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = open_database(&directory, "truncation").await;
    // More `(model, status)` groups than the projection keeps. The split model
    // sorts last among the one-request groups, so a group-wise limit drops its
    // single `segmented` request while keeping its bulk `not_collected` group.
    let model_count = 150_i64;
    let bulk = 200_i64;
    let split_model = "model-zzz-split";
    database
        .call(move |connection| {
            for index in 0..model_count {
                let model = format!("model-{index:03}");
                connection.execute(
                    &format!("INSERT INTO models (model_id) VALUES ('{model}')"),
                    [],
                )?;
                connection.execute(
                    &format!(
                        "INSERT INTO requests (account_id, model_id, provider_id, upstream_protocol, status, segmentation_status, stable_prefix_estimated_tokens, volatile_estimated_tokens, started_at) \
                         VALUES (1, '{model}', 'provider-a', 'openai', 'completed', 'segmented', 10, 5, datetime('now','-1 minute'))"
                    ),
                    [],
                )?;
            }
            connection.execute(
                &format!("INSERT INTO models (model_id) VALUES ('{split_model}')"),
                [],
            )?;
            connection.execute(
                &format!(
                    "INSERT INTO requests (account_id, model_id, provider_id, upstream_protocol, status, segmentation_status, started_at) \
                     VALUES (1, '{split_model}', 'provider-a', 'openai', 'completed', 'segmented', datetime('now','-1 minute'))"
                ),
                [],
            )?;
            for _ in 0..bulk {
                connection.execute(
                    &format!(
                        "INSERT INTO requests (account_id, model_id, provider_id, upstream_protocol, status, segmentation_status, stable_prefix_estimated_tokens, volatile_estimated_tokens, started_at) \
                         VALUES (1, '{split_model}', 'provider-a', 'openai', 'completed', 'not_collected', 10, 5, datetime('now','-1 minute'))"
                    ),
                    [],
                )?;
            }
            Ok(())
        })
        .await
        .expect("fixture rows insert");

    let stats = DashboardRepository::new(&database)
        .observability_stats("24h")
        .await
        .expect("observability stats project");
    let per_model = &stats["canonical_request_segmentation"]["per_model_status"];
    let split = &per_model[split_model];
    assert_eq!(
        split["total_requests"].as_i64(),
        Some(bulk + 1),
        "a retained model is reported in full, not up to the group limit: {split}"
    );
    assert_eq!(split["not_collected"].as_i64(), Some(bulk));
    assert_eq!(split["segmented"].as_i64(), Some(1));
    assert_eq!(
        split["stable_prefix_estimated_tokens"].as_i64(),
        Some(10 * bulk)
    );

    // No retained entity may be a partial count: its statuses always sum back
    // to its total.
    for (model, entry) in per_model.as_object().expect("per_model_status object") {
        let statuses: i64 = [
            "segmented",
            "not_collected",
            "empty_request",
            "parse_failure",
        ]
        .iter()
        .map(|status| {
            entry
                .get(*status)
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
        })
        .sum();
        assert_eq!(
            entry["total_requests"].as_i64(),
            Some(statuses),
            "model {model} is reported partially"
        );
    }

    let per_provider = &stats["canonical_request_segmentation"]["per_provider_status"];
    let pair = &per_provider["provider-a->openai"];
    assert_eq!(pair["segmented"].as_i64(), Some(model_count + 1));
    assert_eq!(pair["not_collected"].as_i64(), Some(bulk));
    database.close().await.expect("database closes");
}
