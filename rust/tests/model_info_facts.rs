//! M051: the operator-supplied model facts and the merge-preserving refresh.
//!
//! The service owns the read-modify-write of the model-info detail object and
//! the override row, so the CLI and the console share one validation and one
//! transaction. A benchmark row the service writes is a row the public reader
//! publishes, because both use the same validator.

use std::path::Path;

use eggpool::{
    Config,
    db::{Database, DatabaseConfig, MigrationRunner},
    operations::{
        model_info_facts::{
            BenchmarkInput, MAX_BENCHMARKS_PER_MODEL, ModelFactsUpdate, clear_benchmarks,
            set_benchmark, set_facts, set_hide_benchmark_sources,
        },
        operator,
    },
};
use serde_json::{Value, json};
use tokio_rusqlite::rusqlite::params;

const ACTOR: &str = "operator";
const OBSERVED_AT: &str = "2026-12-01T00:00:00Z";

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
        .expect("migrations apply");
    database
}

/// Insert the catalog rows the service validates its model identifiers against.
async fn add_model(database: &Database, model_id: &str, source_metadata: &str) {
    let model_id = model_id.to_owned();
    let source_metadata = source_metadata.to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                r#"INSERT INTO models (model_id, display_name, protocol, capabilities, source_metadata)
                   VALUES (?1, ?1, 'openai', '{}', ?2)"#,
                params![model_id, source_metadata],
            )?;
            Ok(())
        })
        .await
        .expect("catalog row inserts");
}

/// Read the stored canonical row of one model.
async fn read_canonical(database: &Database, model_id: &str) -> (Value, Value) {
    let model_id = model_id.to_owned();
    let (detail, provenance): (String, String) = database
        .call(move |connection| {
            connection.query_row(
                "SELECT detail_json, provenance_json FROM model_info_canonical WHERE model_id=?1",
                [model_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("canonical row is readable");
    (
        serde_json::from_str(&detail).expect("detail JSON"),
        serde_json::from_str(&provenance).expect("provenance JSON"),
    )
}

fn benchmark(name: &str, score: f64, source: &str) -> BenchmarkInput {
    BenchmarkInput {
        name: name.to_owned(),
        score,
        source: source.to_owned(),
        observed_at: OBSERVED_AT.to_owned(),
    }
}

#[tokio::test]
async fn a_benchmark_write_creates_the_row_and_replaces_by_name_and_source() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-benchmark", "{}").await;

    set_benchmark(
        &database,
        ACTOR,
        "m051-benchmark",
        benchmark("mmlu", 0.82, "vendor-a"),
    )
    .await
    .expect("the first observation is written");

    let (detail, provenance) = read_canonical(&database, "m051-benchmark").await;
    assert_eq!(detail["benchmarks"].as_array().map(Vec::len), Some(1));
    assert_eq!(detail["benchmarks"][0]["name"], "mmlu");
    assert_eq!(detail["benchmarks"][0]["source"], "vendor-a");
    assert_eq!(
        provenance["sources"]["operator"]["source"], "operator",
        "{provenance}"
    );
    assert_eq!(
        provenance["sources"]["operator"]["fields"]["benchmarks"]["source"],
        "operator"
    );

    // The same name and source replaces the row; a different source appends.
    set_benchmark(
        &database,
        ACTOR,
        "m051-benchmark",
        benchmark("mmlu", 0.85, "vendor-a"),
    )
    .await
    .expect("the same pair replaces");
    set_benchmark(
        &database,
        ACTOR,
        "m051-benchmark",
        benchmark("mmlu", 0.71, "vendor-b"),
    )
    .await
    .expect("a different source appends");

    let (detail, _) = read_canonical(&database, "m051-benchmark").await;
    let rows = detail["benchmarks"].as_array().expect("benchmark rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["score"], 0.85);
    assert_eq!(rows[1]["source"], "vendor-b");

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_benchmark_write_is_refused_past_the_bound_and_for_an_unpublishable_row() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-bound", "{}").await;

    for index in 0..MAX_BENCHMARKS_PER_MODEL {
        set_benchmark(
            &database,
            ACTOR,
            "m051-bound",
            benchmark(&format!("benchmark-{index}"), index as f64, "vendor"),
        )
        .await
        .expect("a row within the bound is written");
    }
    let error = set_benchmark(
        &database,
        ACTOR,
        "m051-bound",
        benchmark("one-too-many", 1.0, "vendor"),
    )
    .await
    .expect_err("the row past the bound is refused");
    assert!(
        matches!(
            error,
            eggpool::operations::model_info_facts::ModelInfoFactsError::BenchmarkLimitExceeded { .. }
        ),
        "{error:?}"
    );

    for (name, score, source, observed_at) in [
        ("", 1.0, "vendor", OBSERVED_AT),
        ("named", f64::NAN, "vendor", OBSERVED_AT),
        ("named", 1.0, "", OBSERVED_AT),
        ("named", 1.0, "vendor", "not a timestamp"),
    ] {
        let error = set_benchmark(
            &database,
            ACTOR,
            "m051-bound",
            BenchmarkInput {
                name: name.to_owned(),
                score,
                source: source.to_owned(),
                observed_at: observed_at.to_owned(),
            },
        )
        .await
        .expect_err("an unpublishable row is refused");
        assert!(
            matches!(
                error,
                eggpool::operations::model_info_facts::ModelInfoFactsError::InvalidBenchmark
            ),
            "{error:?}"
        );
    }

    let error = set_benchmark(
        &database,
        ACTOR,
        "m051-absent",
        benchmark("x", 1.0, "vendor"),
    )
    .await
    .expect_err("an unknown model is refused");
    assert!(
        matches!(
            error,
            eggpool::operations::model_info_facts::ModelInfoFactsError::ModelNotFound
        ),
        "{error:?}"
    );

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn clearing_removes_one_row_or_every_row_of_a_model() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-clear", "{}").await;
    for (name, source) in [
        ("one", "vendor-a"),
        ("one", "vendor-b"),
        ("two", "vendor-a"),
    ] {
        set_benchmark(&database, ACTOR, "m051-clear", benchmark(name, 1.0, source))
            .await
            .expect("the observation is written");
    }

    let removed = clear_benchmarks(
        &database,
        ACTOR,
        "m051-clear",
        Some("one"),
        Some("vendor-a"),
    )
    .await
    .expect("one row is cleared");
    assert_eq!(removed, 1);
    let (detail, _) = read_canonical(&database, "m051-clear").await;
    assert_eq!(detail["benchmarks"].as_array().map(Vec::len), Some(2));

    let removed = clear_benchmarks(&database, ACTOR, "m051-clear", None, None)
        .await
        .expect("every row is cleared");
    assert_eq!(removed, 2);
    let (detail, _) = read_canonical(&database, "m051-clear").await;
    assert!(detail.get("benchmarks").is_none(), "{detail}");

    let error = clear_benchmarks(&database, ACTOR, "m051-clear", Some("one"), None)
        .await
        .expect_err("a partial selector is refused");
    assert!(
        matches!(
            error,
            eggpool::operations::model_info_facts::ModelInfoFactsError::InvalidBenchmarkSelector
        ),
        "{error:?}"
    );

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_fact_write_preserves_an_unrelated_key_and_syncs_the_override_row() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-facts", "{}").await;
    set_benchmark(
        &database,
        ACTOR,
        "m051-facts",
        benchmark("mmlu", 0.82, "vendor-a"),
    )
    .await
    .expect("the observation is written");

    set_facts(
        &database,
        ACTOR,
        "m051-facts",
        &ModelFactsUpdate {
            family: Some("Instruction family".to_owned()),
            license: Some("Apache-2.0".to_owned()),
            display_name: Some("Operator name".to_owned()),
            operator_note: Some("Keep this note".to_owned()),
            hide_benchmark_sources: None,
        },
    )
    .await
    .expect("the operator facts are written");

    let (detail, provenance) = read_canonical(&database, "m051-facts").await;
    assert_eq!(detail["family"], "Instruction family");
    assert_eq!(detail["license"], "Apache-2.0");
    assert_eq!(detail["display_name"], "Operator name");
    assert_eq!(detail["operator_note"], "Keep this note");
    // The write never touches a key it was not asked about.
    assert_eq!(detail["benchmarks"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        provenance["sources"]["operator"]["fields"]["family"]["source"],
        "operator"
    );

    let (family, display_name, notes): (Option<String>, Option<String>, Option<String>) = database
        .call(|connection| {
            connection.query_row(
                "SELECT family, display_name, notes FROM model_info_overrides WHERE model_id='m051-facts'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("the override row is readable");
    assert_eq!(family.as_deref(), Some("Instruction family"));
    assert_eq!(display_name.as_deref(), Some("Operator name"));
    assert_eq!(notes.as_deref(), Some("Keep this note"));

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn the_hide_flag_upserts_without_clobbering_the_other_overrides() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-hide", "{}").await;
    set_facts(
        &database,
        ACTOR,
        "m051-hide",
        &ModelFactsUpdate {
            family: Some("Instruction family".to_owned()),
            ..ModelFactsUpdate::default()
        },
    )
    .await
    .expect("the family is written");

    set_hide_benchmark_sources(&database, ACTOR, "m051-hide", true)
        .await
        .expect("the hide flag is written");

    let (family, hidden): (Option<String>, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT family, hide_benchmark_sources FROM model_info_overrides WHERE model_id='m051-hide'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("the override row is readable");
    assert_eq!(family.as_deref(), Some("Instruction family"));
    assert_eq!(hidden, 1);

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_catalog_refresh_keeps_the_operator_facts_and_lands_the_catalog_ones() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-merge", "{}").await;
    set_benchmark(
        &database,
        ACTOR,
        "m051-merge",
        benchmark("mmlu", 0.82, "vendor-a"),
    )
    .await
    .expect("the observation is written");
    set_facts(
        &database,
        ACTOR,
        "m051-merge",
        &ModelFactsUpdate {
            family: Some("Instruction family".to_owned()),
            display_name: Some("Operator name".to_owned()),
            ..ModelFactsUpdate::default()
        },
    )
    .await
    .expect("the operator facts are written");

    operator::refresh_model_info_from_catalog(&Config::default(), &database)
        .await
        .expect("the catalog refresh runs");

    let (detail, provenance) = read_canonical(&database, "m051-merge").await;
    assert_eq!(detail["benchmarks"].as_array().map(Vec::len), Some(1));
    assert_eq!(detail["family"], "Instruction family");
    // The operator's display name wins over the catalog's.
    assert_eq!(detail["display_name"], "Operator name");
    assert_eq!(provenance["sources"]["operator"]["source"], "operator");
    // The catalog's own facts still land.
    assert_eq!(detail["protocol"], "openai");
    assert_eq!(
        provenance["sources"]["provider_catalog"]["source"],
        "provider_catalog"
    );

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_catalog_refresh_projects_the_provider_row_without_a_release_date() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(
        &database,
        "m051-projection",
        &json!({
            "input_modalities": ["text", "image"],
            "license": "Apache-2.0",
            "created_at": "2026-01-02T03:04:05Z",
        })
        .to_string(),
    )
    .await;

    operator::refresh_model_info_from_catalog(&Config::default(), &database)
        .await
        .expect("the catalog refresh runs");

    let (detail, _) = read_canonical(&database, "m051-projection").await;
    assert_eq!(detail["input_modalities"][0], "text");
    assert_eq!(detail["license"], "Apache-2.0");
    assert_eq!(detail["first_listed_at"], "2026-01-02T03:04:05Z");
    // The listing time is published as a listing time, never as a release date.
    assert!(detail.get("release_date").is_none(), "{detail}");

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_refused_fact_write_keeps_the_previous_detail() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory.path().join("model-info.sqlite3")).await;
    add_model(&database, "m051-atomic", "{}").await;
    set_facts(
        &database,
        ACTOR,
        "m051-atomic",
        &ModelFactsUpdate {
            family: Some("Instruction family".to_owned()),
            ..ModelFactsUpdate::default()
        },
    )
    .await
    .expect("the family is written");

    let error = set_facts(
        &database,
        ACTOR,
        "m051-atomic",
        &ModelFactsUpdate {
            family: Some("   ".to_owned()),
            ..ModelFactsUpdate::default()
        },
    )
    .await
    .expect_err("an empty fact is refused");
    assert!(
        matches!(
            error,
            eggpool::operations::model_info_facts::ModelInfoFactsError::EmptyFact { .. }
        ),
        "{error:?}"
    );

    let (detail, _) = read_canonical(&database, "m051-atomic").await;
    assert_eq!(detail["family"], "Instruction family");

    database.close().await.expect("database closes");
}
