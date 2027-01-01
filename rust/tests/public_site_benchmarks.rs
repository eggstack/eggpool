//! M041: public benchmark scores are read from cached model metadata only.

use std::collections::BTreeSet;

use eggpool::{
    db::{Database, DatabaseConfig, MigrationRunner},
    public_stats::public_benchmarks,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::params;

async fn database() -> (TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("public-benchmarks.sqlite3")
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

fn valid_detail(observed_at: &str) -> Value {
    json!({
        "benchmarks": [{
            "name": "M041 benchmark",
            "score": 42.5,
            "source": "Benchmark Lab",
            "observed_at": observed_at,
        }]
    })
}

async fn insert_model(
    database: &Database,
    model_id: &str,
    detail: Option<Value>,
    hide_benchmark_sources: bool,
) {
    let model_id = model_id.to_owned();
    let detail_json = detail.map(|value| value.to_string());
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO models (model_id) VALUES (?1)",
                params![model_id],
            )?;
            if let Some(detail_json) = detail_json {
                connection.execute(
                    "INSERT INTO model_info_canonical (model_id, status, detail_json)
                     VALUES (?1, 'known', ?2)",
                    params![model_id, detail_json],
                )?;
            }
            if hide_benchmark_sources {
                connection.execute(
                    "INSERT INTO model_info_overrides (model_id, hide_benchmark_sources)
                     VALUES (?1, 1)",
                    params![model_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("model fixture inserts");
}

#[tokio::test]
async fn publishes_only_complete_attributed_rows_with_computable_age() {
    let (_directory, database) = database().await;
    let timestamp: String = database
        .call(|connection| {
            connection.query_row("SELECT datetime('now', '-12 days')", [], |row| row.get(0))
        })
        .await
        .expect("fixture timestamp is available");
    let detail = json!({
        "account_id": "private-account-marker",
        "api_key": "private-credential-marker",
        "cost_microdollars": 999999,
        "bytes_received": 1234,
        "error_message": "private-error-marker",
        "request_id": "private-request-marker",
        "user_id": "private-member-marker",
        "benchmarks": [
            {
                "name": "Complete benchmark",
                "score": 42.5,
                "source": "Benchmark Lab",
                "observed_at": timestamp.clone()
            },
            {
                "benchmark": "Alternate name",
                "score": 17,
                "source": "Second Lab",
                "observed_at": timestamp.clone()
            },
            {"score": 2, "source": "Missing Name Lab", "observed_at": timestamp.clone()},
            {"name": "Missing score", "source": "Missing Score Lab", "observed_at": timestamp.clone()},
            {"name": "String score", "score": "9", "source": "String Score Lab", "observed_at": timestamp.clone()},
            {"name": "Missing source", "score": 1, "observed_at": timestamp.clone()},
            {"name": "Blank source", "score": 1, "source": "  ", "observed_at": timestamp.clone()},
            {"name": "Missing timestamp", "score": 1, "source": "No Time Lab"},
            {"name": "Invalid timestamp", "score": 1, "source": "Bad Time Lab", "observed_at": "not a timestamp"},
            {"name": "Future timestamp", "score": 1, "source": "Future Lab", "observed_at": "2999-01-01T00:00:00Z"},
            {"name": "  ", "score": 1, "source": "Blank Name Lab", "observed_at": timestamp.clone()}
        ]
    });
    insert_model(&database, "scored-model", Some(detail), false).await;

    let model_ids = vec!["scored-model".to_owned()];
    let hidden_sources = BTreeSet::new();
    let published = public_benchmarks(&database, &model_ids, &hidden_sources).await;

    assert_eq!(published.len(), 1);
    assert_eq!(published[0].model_id, "scored-model");
    assert!(!published[0].sources_hidden);
    assert_eq!(published[0].benchmarks.len(), 2);
    assert_eq!(published[0].benchmarks[0].name, "Complete benchmark");
    assert_eq!(published[0].benchmarks[0].score, 42.5);
    assert_eq!(published[0].benchmarks[0].source, "Benchmark Lab");
    assert_eq!(published[0].benchmarks[0].observed_at, timestamp);
    assert_eq!(published[0].benchmarks[0].observed_age, "12 days ago");
    assert_eq!(published[0].benchmarks[1].name, "Alternate name");

    let projection = format!("{published:?}");
    for forbidden in [
        "private-account-marker",
        "private-credential-marker",
        "private-error-marker",
        "private-request-marker",
        "private-member-marker",
        "cost_microdollars",
        "bytes_received",
    ] {
        assert!(
            !projection.contains(forbidden),
            "forbidden metadata reached the public projection: {forbidden}"
        );
    }
}

#[tokio::test]
async fn returns_ordered_empty_states_and_honours_config_and_stored_hide_flags() {
    let (_directory, database) = database().await;
    let timestamp: String = database
        .call(|connection| {
            connection.query_row("SELECT datetime('now', '-1 day')", [], |row| row.get(0))
        })
        .await
        .expect("fixture timestamp is available");
    let detail = Some(valid_detail(&timestamp));
    insert_model(&database, "stored-hidden", detail.clone(), true).await;
    insert_model(&database, "no-metadata", None, false).await;
    insert_model(&database, "config-hidden", detail.clone(), false).await;
    insert_model(&database, "visible-model", detail, false).await;

    let model_ids = [
        "stored-hidden",
        "no-metadata",
        "config-hidden",
        "visible-model",
    ]
    .map(str::to_owned);
    let hidden_sources = BTreeSet::from(["config-hidden".to_owned()]);
    let published = public_benchmarks(&database, &model_ids, &hidden_sources).await;

    assert_eq!(
        published
            .iter()
            .map(|model| model.model_id.as_str())
            .collect::<Vec<_>>(),
        model_ids.iter().map(String::as_str).collect::<Vec<_>>()
    );
    assert!(published[0].sources_hidden);
    assert!(published[0].benchmarks.is_empty());
    assert!(!published[1].sources_hidden);
    assert!(published[1].benchmarks.is_empty());
    assert!(published[2].sources_hidden);
    assert!(published[2].benchmarks.is_empty());
    assert!(!published[3].sources_hidden);
    assert_eq!(published[3].benchmarks.len(), 1);
    assert_eq!(published[3].benchmarks[0].source, "Benchmark Lab");
}

#[tokio::test]
async fn oversized_model_lists_fail_closed_without_an_unbounded_database_read() {
    let (_directory, database) = database().await;
    let timestamp: String = database
        .call(|connection| connection.query_row("SELECT datetime('now')", [], |row| row.get(0)))
        .await
        .expect("fixture timestamp is available");
    insert_model(
        &database,
        "overflow-visible",
        Some(valid_detail(&timestamp)),
        false,
    )
    .await;

    let mut model_ids = vec!["overflow-visible".to_owned()];
    model_ids.extend((0..25).map(|index| format!("overflow-{index}")));
    assert_eq!(model_ids.len(), 26);
    let calls_before = database.stats().calls;
    let published = public_benchmarks(&database, &model_ids, &BTreeSet::new()).await;

    assert_eq!(published.len(), model_ids.len());
    assert_eq!(
        published
            .iter()
            .map(|model| model.model_id.as_str())
            .collect::<Vec<_>>(),
        model_ids.iter().map(String::as_str).collect::<Vec<_>>()
    );
    assert!(published.iter().all(|model| model.benchmarks.is_empty()));
    assert_eq!(database.stats().calls, calls_before);
}

#[tokio::test]
async fn hiding_all_benchmark_sources_retains_rows_and_republishing_restores_them() {
    let (_directory, database) = database().await;
    let timestamp: String = database
        .call(|connection| {
            connection.query_row("SELECT datetime('now', '-2 days')", [], |row| row.get(0))
        })
        .await
        .expect("fixture timestamp is available");
    let detail = json!({
        "benchmarks": [
            {"name": "First benchmark", "score": 42.5, "source": "Benchmark Lab", "observed_at": timestamp},
            {"name": "Second benchmark", "score": 71.25, "source": "Second Lab", "observed_at": timestamp}
        ]
    });
    insert_model(&database, "m067-benchmark-model", Some(detail), false).await;
    let model_ids = vec!["m067-benchmark-model".to_owned()];
    let hidden_sources = BTreeSet::new();

    let before = public_benchmarks(&database, &model_ids, &hidden_sources).await;
    assert_eq!(before.len(), 1);
    assert!(!before[0].sources_hidden);
    assert_eq!(before[0].benchmarks.len(), 2);
    let stored_before: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT length(detail_json) FROM model_info_canonical WHERE model_id = ?1",
                ["m067-benchmark-model"],
                |row| row.get(0),
            )
        })
        .await
        .expect("the canonical row remains stored");

    eggpool::operations::model_info_facts::set_hide_benchmark_sources(
        &database,
        "operator",
        "m067-benchmark-model",
        true,
    )
    .await
    .expect("the hide flag stores");
    let hidden = public_benchmarks(&database, &model_ids, &hidden_sources).await;
    assert!(hidden[0].sources_hidden);
    assert!(
        hidden[0].benchmarks.is_empty(),
        "every benchmark source is hidden for the model"
    );
    let stored_after_hide: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT length(detail_json) FROM model_info_canonical WHERE model_id = ?1",
                ["m067-benchmark-model"],
                |row| row.get(0),
            )
        })
        .await
        .expect("the canonical row remains stored after hiding");
    assert_eq!(
        stored_after_hide, stored_before,
        "hiding keeps the stored benchmark rows"
    );

    eggpool::operations::model_info_facts::set_hide_benchmark_sources(
        &database,
        "operator",
        "m067-benchmark-model",
        false,
    )
    .await
    .expect("the republish flag stores");
    let republished = public_benchmarks(&database, &model_ids, &hidden_sources).await;
    assert!(!republished[0].sources_hidden);
    assert_eq!(
        republished[0].benchmarks.len(),
        2,
        "republishing restores the stored rows"
    );
    assert_eq!(republished[0].benchmarks[0].name, "First benchmark");
    assert_eq!(republished[0].benchmarks[1].name, "Second benchmark");
}
