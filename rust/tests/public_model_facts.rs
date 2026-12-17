//! Public-deployment M048: the model fact sheet and its provenance.
//!
//! These tests pin each fact's precedence and class, keep unknown distinct
//! from zero, exercise the existing bounded benchmark reader, and prove the
//! compact projection itself performs no I/O.

use std::collections::BTreeSet;

use eggpool::{
    catalog::{EffectiveModelLimits, ModelCapabilities},
    db::{
        CatalogRepository, Database, DatabaseConfig, MigrationRunner,
        routing_policy::MetadataOverride,
    },
    public_model_facts::{
        FACT_DEFINITIONS, FactClass, ModelFactInput, NOT_PRICED, UNKNOWN, definition_for,
        model_fact_line, model_facts,
    },
    public_site_content::PublicRate,
    public_stats::{PublicBenchmark, public_benchmarks},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::params;

fn limits(
    context: Option<u64>,
    input: Option<u64>,
    output: Option<u64>,
    context_source: &str,
    input_source: &str,
    output_source: &str,
) -> EffectiveModelLimits {
    EffectiveModelLimits {
        context_tokens: context,
        input_tokens: input,
        output_tokens: output,
        enforce: true,
        context_source: context_source.to_owned(),
        input_source: input_source.to_owned(),
        output_source: output_source.to_owned(),
    }
}

fn fact<'a>(
    facts: &'a [eggpool::public_model_facts::Fact],
    key: &str,
) -> &'a eggpool::public_model_facts::Fact {
    facts
        .iter()
        .find(|fact| fact.key == key)
        .unwrap_or_else(|| panic!("the fact sheet carries {key}"))
}

async fn database() -> (TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("public-model-facts.sqlite3")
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

async fn insert_model(
    database: &Database,
    model_id: &str,
    first_seen_at: i64,
    detail: Option<Value>,
    hide_benchmark_sources: bool,
) {
    let model_id = model_id.to_owned();
    let detail_json = detail.map(|value| value.to_string());
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO models (model_id, first_seen_at) VALUES (?1, ?2)",
                params![model_id, first_seen_at],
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

#[test]
fn every_definition_is_unique_one_sentence_and_reachable() {
    let expected = BTreeSet::from([
        "display_name",
        "author",
        "context",
        "input_limit",
        "output",
        "inputs",
        "first_seen",
        "price",
        "benchmarks",
    ]);
    let keys = FACT_DEFINITIONS
        .iter()
        .map(|definition| definition.key)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        FACT_DEFINITIONS.len(),
        expected.len(),
        "no duplicate definitions"
    );
    assert_eq!(keys, expected, "every published fact has one definition");

    for definition in FACT_DEFINITIONS {
        let punctuation_count = definition
            .definition
            .chars()
            .filter(|character| matches!(character, '.' | '!' | '?'))
            .count();
        assert_eq!(punctuation_count, 1, "{definition:?} must be one sentence");
        assert!(definition.definition.ends_with('.'), "{definition:?}");
        assert_eq!(definition_for(definition.key), Some(definition.definition));
    }
}

#[test]
fn operator_overlay_precedes_catalog_and_limit_sources_are_labelled() {
    let overlay = MetadataOverride {
        display_name: Some("Operator name".to_owned()),
        context_tokens: Some(2_000_000),
        input_tokens: None,
        output_tokens: None,
    };
    let effective_limits = limits(
        Some(1_000_000),
        Some(128_000),
        Some(4_096),
        "upstream_metadata",
        "static_config",
        "conservative",
    );
    let input = ModelFactInput {
        model_id: "model-a",
        display_name: Some("Catalog name"),
        overlay: Some(&overlay),
        limits: Some(&effective_limits),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&input);

    assert_eq!(fact(&facts, "display_name").value, "Operator name");
    assert_eq!(
        fact(&facts, "display_name").class,
        FactClass::OperatorDeclaration
    );
    assert_eq!(fact(&facts, "context").value, "2M");
    assert_eq!(fact(&facts, "context").source.as_deref(), Some("operator"));
    assert_eq!(
        fact(&facts, "context").class,
        FactClass::OperatorDeclaration
    );
    assert_eq!(fact(&facts, "input_limit").value, "128K");
    assert_eq!(
        fact(&facts, "input_limit").source.as_deref(),
        Some("operator")
    );
    assert_eq!(
        fact(&facts, "input_limit").class,
        FactClass::OperatorDeclaration
    );
    assert_eq!(fact(&facts, "output").value, "4K");
    assert_eq!(fact(&facts, "output").source.as_deref(), Some("catalog"));
    assert_eq!(fact(&facts, "output").class, FactClass::UpstreamCatalog);
}

#[test]
fn unknown_zero_and_unknown_limit_source_remain_distinct() {
    let absent = ModelFactInput {
        model_id: "model-a",
        ..ModelFactInput::default()
    };
    let absent_fact = fact(&model_facts(&absent), "context").clone();
    assert_eq!(absent_fact.value, UNKNOWN);
    assert!(!absent_fact.known);
    assert_eq!(absent_fact.source.as_deref(), Some("unknown"));

    let zero_limits = limits(
        Some(0),
        None,
        None,
        "upstream_metadata",
        "unknown",
        "unknown",
    );
    let zero_input = ModelFactInput {
        model_id: "model-a",
        limits: Some(&zero_limits),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&zero_input);
    let zero_fact = fact(&facts, "context");
    assert_eq!(zero_fact.value, "0");
    assert!(zero_fact.known);
    assert_eq!(zero_fact.source.as_deref(), Some("catalog"));

    let unknown_source_limits = limits(
        Some(12_000),
        None,
        None,
        "unrecognized-source",
        "unknown",
        "unknown",
    );
    let unknown_source_input = ModelFactInput {
        model_id: "model-a",
        limits: Some(&unknown_source_limits),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&unknown_source_input);
    let unknown_source_fact = fact(&facts, "context");
    assert_eq!(unknown_source_fact.value, "12K");
    assert!(unknown_source_fact.known);
    assert_eq!(unknown_source_fact.source.as_deref(), Some("unknown"));
}

#[tokio::test]
async fn first_seen_uses_the_durable_catalog_timestamp_as_a_date() {
    let (_directory, database) = database().await;
    insert_model(&database, "model-a", 1_700_000_000, None, false).await;
    let catalog = CatalogRepository::new(&database)
        .list_models()
        .await
        .expect("durable catalog rows read");
    let row = catalog
        .iter()
        .find(|model| model.model_id == "model-a")
        .expect("durable model row");
    let input = ModelFactInput {
        model_id: &row.model_id,
        first_seen_at: Some(&row.first_seen_at),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&input);
    let first_seen = fact(&facts, "first_seen");
    assert_eq!(first_seen.value, "2023-11-14");
    assert_eq!(first_seen.class, FactClass::UpstreamCatalog);
    assert!(first_seen.known);
}

#[test]
fn price_joins_on_model_id_and_keeps_every_component_and_flag() {
    let mismatched_rate = PublicRate {
        model_id: "other-model".to_owned(),
        input_price: 1,
        output_price: 2,
        cache_read_price: 3,
        cache_write_price: 4,
        free: false,
        upper_bound: false,
    };
    let mismatched = ModelFactInput {
        model_id: "model-a",
        rate: Some(&mismatched_rate),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&mismatched);
    let mismatched_fact = fact(&facts, "price");
    assert_eq!(mismatched_fact.value, NOT_PRICED);
    assert!(!mismatched_fact.known);

    let rate = PublicRate {
        model_id: "model-a".to_owned(),
        input_price: 150_000,
        output_price: 1_200_000,
        cache_read_price: 42_500,
        cache_write_price: 250_000,
        free: false,
        upper_bound: true,
    };
    let priced = ModelFactInput {
        model_id: "model-a",
        rate: Some(&rate),
        currency_label: Some("USD"),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&priced);
    let priced_fact = fact(&facts, "price");
    assert_eq!(
        priced_fact.value,
        "input 0.15 / output 1.2 / cache read 0.0425 / cache write 0.25 USD per million tokens (upper bound)"
    );
    assert!(priced_fact.known);

    let free_rate = PublicRate {
        model_id: "model-a".to_owned(),
        input_price: 0,
        output_price: 0,
        cache_read_price: 0,
        cache_write_price: 0,
        free: true,
        upper_bound: false,
    };
    let free = ModelFactInput {
        model_id: "model-a",
        rate: Some(&free_rate),
        currency_label: Some("USD"),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&free);
    let free_fact = fact(&facts, "price");
    assert_eq!(
        free_fact.value,
        "input 0 / output 0 / cache read 0 / cache write 0 USD per million tokens (free)"
    );
    assert!(free_fact.known);
}

#[test]
fn input_modalities_use_catalog_values_without_name_inference() {
    let capabilities = ModelCapabilities {
        supports_tools: Some(true),
        supports_vision: Some(true),
        thinking: eggpool::catalog::ThinkingCapability::default(),
    };
    let metadata = json!({"modalities": ["text", "image", "text"]});
    let input = ModelFactInput {
        model_id: "model-a",
        capabilities: Some(&capabilities),
        source_metadata: Some(&metadata),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&input);
    let inputs = fact(&facts, "inputs");
    assert_eq!(inputs.value, "text, image, tool");
    assert_eq!(inputs.class, FactClass::UpstreamCatalog);
    assert!(inputs.known);

    let unknown = ModelFactInput {
        model_id: "model-that-sounds-visual",
        ..ModelFactInput::default()
    };
    let facts = model_facts(&unknown);
    let inputs = fact(&facts, "inputs");
    assert_eq!(inputs.value, UNKNOWN);
    assert!(!inputs.known);
}

#[tokio::test]
async fn benchmarks_keep_attribution_age_and_hide_behavior() {
    let (_directory, database) = database().await;
    let timestamp: String = database
        .call(|connection| {
            connection.query_row("SELECT datetime('now', '-12 days')", [], |row| row.get(0))
        })
        .await
        .expect("fixture timestamp is available");
    let detail = json!({
        "benchmarks": [
            {
                "name": "Leaderboard",
                "score": 42.5,
                "source": "Benchmark Lab",
                "observed_at": timestamp.clone()
            },
            {
                "name": "Unattributed score",
                "score": 99,
                "observed_at": timestamp.clone()
            },
            {
                "name": "Invalid age",
                "score": 100,
                "source": "Future Lab",
                "observed_at": "2999-01-01T00:00:00Z"
            }
        ]
    });
    for (model_id, hidden) in [
        ("visible-model", false),
        ("stored-hidden", true),
        ("config-hidden", false),
    ] {
        insert_model(
            &database,
            model_id,
            1_700_000_000,
            Some(detail.clone()),
            hidden,
        )
        .await;
    }
    let visible_pair = ["visible-model", "stored-hidden"].map(str::to_owned);
    let configured_pair = ["visible-model", "config-hidden"].map(str::to_owned);
    let configured_hidden = BTreeSet::from(["config-hidden".to_owned()]);
    let calls_before = database.stats().calls;
    let projected = public_benchmarks(&database, &visible_pair, &BTreeSet::new()).await;
    let configured_projected =
        public_benchmarks(&database, &configured_pair, &configured_hidden).await;
    assert_eq!(
        database.stats().calls - calls_before,
        2,
        "one bounded reader call covers each supplied page or pair"
    );
    assert_eq!(projected.len(), visible_pair.len());
    assert_eq!(configured_projected.len(), configured_pair.len());

    let visible = projected
        .iter()
        .find(|model| model.model_id == "visible-model")
        .expect("visible model benchmark result");
    assert!(!visible.sources_hidden);
    assert_eq!(
        visible.benchmarks.len(),
        1,
        "incomplete and invalid rows are omitted"
    );
    assert_eq!(visible.benchmarks[0].source, "Benchmark Lab");
    assert_eq!(visible.benchmarks[0].observed_age, "12 days ago");
    let visible_input = ModelFactInput {
        model_id: &visible.model_id,
        benchmarks: &visible.benchmarks,
        ..ModelFactInput::default()
    };
    let facts = model_facts(&visible_input);
    let visible_fact = fact(&facts, "benchmarks");
    assert_eq!(visible_fact.class, FactClass::ThirdPartyClaim);
    assert!(visible_fact.known);
    assert_eq!(
        visible_fact.value,
        "Leaderboard 42.5 (Benchmark Lab, 12 days ago)"
    );

    let stored_hidden = projected
        .iter()
        .find(|model| model.model_id == "stored-hidden")
        .expect("stored-hidden benchmark result");
    let configured_hidden_model = configured_projected
        .iter()
        .find(|model| model.model_id == "config-hidden")
        .expect("config-hidden benchmark result");
    for hidden in [stored_hidden, configured_hidden_model] {
        assert!(hidden.sources_hidden);
        assert!(hidden.benchmarks.is_empty());
        let hidden_input = ModelFactInput {
            model_id: &hidden.model_id,
            benchmarks: &hidden.benchmarks,
            ..ModelFactInput::default()
        };
        let facts = model_facts(&hidden_input);
        let hidden_fact = fact(&facts, "benchmarks");
        assert_eq!(hidden_fact.value, UNKNOWN);
        assert!(!hidden_fact.known);
        assert_eq!(hidden_fact.class, FactClass::ThirdPartyClaim);
    }
}

#[tokio::test]
async fn compact_list_projection_is_pure_and_carries_no_benchmark_rows() {
    let (_directory, database) = database().await;
    let benchmark_rows = [PublicBenchmark {
        name: "detail only".to_owned(),
        score: 1.0,
        source: "Third Party".to_owned(),
        observed_at: "2026-01-01T00:00:00Z".to_owned(),
        observed_age: "1 day ago".to_owned(),
    }];
    let calls_before = database.stats().calls;

    let one = ModelFactInput {
        model_id: "model-0",
        benchmarks: &benchmark_rows,
        ..ModelFactInput::default()
    };
    let line = model_fact_line(&one);
    assert_eq!(line.model_id, "model-0");
    assert_eq!(line.context, UNKNOWN);
    assert_eq!(line.price, NOT_PRICED);

    for index in 0..100 {
        let model_id = format!("model-{index}");
        let input = ModelFactInput {
            model_id: &model_id,
            benchmarks: &benchmark_rows,
            ..ModelFactInput::default()
        };
        let line = model_fact_line(&input);
        assert_eq!(line.model_id, model_id);
    }
    assert_eq!(
        database.stats().calls,
        calls_before,
        "compact projections perform no per-model reads"
    );
}
