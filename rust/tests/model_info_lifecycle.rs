//! M066: local model-info lifecycle, truthful status/TTL, and bounded manual refresh.

use std::{collections::BTreeMap, path::Path, time::Duration};

use eggpool::{
    Config,
    config::{
        AccountConfig, ModelInfoAliasConfig, ProviderAuthConfig, ProviderConfig,
        ProviderModelsEndpointConfig, ProviderStaticModelConfig,
    },
    db::{
        AccountConfig as DbAccountConfig, AccountRepository, Database, DatabaseConfig,
        MigrationRunner,
    },
    operations::operator,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::{OptionalExtension, params};

const PROVIDER_CATALOG_FLOOR_S: u64 = 300;

async fn database_at(path: &Path) -> Database {
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations apply");
    database
}

async fn database(directory: &TempDir) -> Database {
    database_at(&directory.path().join("model-info-lifecycle.sqlite3")).await
}

async fn insert_model(
    database: &Database,
    model_id: &str,
    display_name: Option<&str>,
    capabilities: &str,
    source_metadata: &str,
) {
    let model_id = model_id.to_owned();
    let display_name = display_name.map(str::to_owned);
    let capabilities = capabilities.to_owned();
    let source_metadata = source_metadata.to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO models (model_id, display_name, protocol, capabilities, source_metadata) \
                 VALUES (?1, ?2, 'openai', ?3, ?4)",
                params![model_id, display_name, capabilities, source_metadata],
            )?;
            Ok(())
        })
        .await
        .expect("catalog model inserts");
}

async fn update_model_facts(
    database: &Database,
    model_id: &str,
    display_name: Option<&str>,
    capabilities: &str,
    source_metadata: &str,
) {
    let model_id = model_id.to_owned();
    let display_name = display_name.map(str::to_owned);
    let capabilities = capabilities.to_owned();
    let source_metadata = source_metadata.to_owned();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "UPDATE models SET display_name=?2, capabilities=?3, source_metadata=?4 \
                 WHERE model_id=?1",
                params![model_id, display_name, capabilities, source_metadata],
            )?;
            Ok(())
        })
        .await
        .expect("catalog model updates");
}

#[allow(clippy::too_many_arguments)]
async fn seed_canonical(
    database: &Database,
    model_id: &str,
    status: &str,
    detail: Value,
    provenance: Value,
    conflicts: Value,
    next_refresh_sql: &str,
    first_seen_sql: &str,
) {
    let query = format!(
        "INSERT INTO model_info_canonical \
         (model_id,status,summary,detail_json,provenance_json,conflicts_json,sparse, \
          first_seen_at,last_seen_at,last_refreshed_at,next_refresh_at) \
         VALUES (?1,?2,'seeded',?3,?4,?5,0,{first_seen_sql},datetime('now'),datetime('now'),{next_refresh_sql})"
    );
    let model_id = model_id.to_owned();
    let status = status.to_owned();
    let detail = detail.to_string();
    let provenance = provenance.to_string();
    let conflicts = conflicts.to_string();
    database
        .with_transaction(move |connection| {
            connection.execute(
                &query,
                params![model_id, status, detail, provenance, conflicts],
            )?;
            Ok(())
        })
        .await
        .expect("canonical row seeds");
}

struct CanonicalRow {
    status: String,
    sparse: i64,
    detail: Value,
    provenance: Value,
    conflicts: Value,
    next_refresh_at: Option<String>,
    first_seen_at: String,
}

type CanonicalRowColumns = (String, i64, String, String, String, Option<String>, String);

async fn canonical(database: &Database, model_id: &str) -> Option<CanonicalRow> {
    let model_id = model_id.to_owned();
    let row: Option<CanonicalRowColumns> = database
        .call(move |connection| {
            connection
                .query_row(
                    "SELECT status,sparse,detail_json,provenance_json,conflicts_json, \
                            next_refresh_at,first_seen_at \
                     FROM model_info_canonical WHERE model_id=?1",
                    [model_id],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                        ))
                    },
                )
                .optional()
        })
        .await
        .expect("canonical row read");
    row.map(|row| CanonicalRow {
        status: row.0,
        sparse: row.1,
        detail: serde_json::from_str(&row.2).expect("detail JSON"),
        provenance: serde_json::from_str(&row.3).expect("provenance JSON"),
        conflicts: serde_json::from_str(&row.4).expect("conflicts JSON"),
        next_refresh_at: row.5,
        first_seen_at: row.6,
    })
}

async fn canonical_ttl_seconds(database: &Database, model_id: &str) -> Option<i64> {
    let model_id = model_id.to_owned();
    let row: Option<Option<i64>> = database
        .call(move |connection| {
            connection
                .query_row(
                    "SELECT CAST(strftime('%s', next_refresh_at) AS INTEGER) - \
                            CAST(strftime('%s', last_refreshed_at) AS INTEGER) \
                     FROM model_info_canonical WHERE model_id=?1",
                    [model_id],
                    |row| row.get(0),
                )
                .optional()
        })
        .await
        .expect("ttl read");
    row.flatten()
}

async fn count_canonical(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM model_info_canonical", [], |row| {
                row.get(0)
            })
        })
        .await
        .expect("canonical count")
}

async fn count_aliases(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM model_info_aliases", [], |row| {
                row.get(0)
            })
        })
        .await
        .expect("alias count")
}

fn lifecycle_config() -> Config {
    let mut config = Config::default();
    config.model_info.known_ttl_s = 4444;
    config.model_info.partial_ttl_s = 3333;
    config.model_info.sparse_new_initial_ttl_s = 1111;
    config.model_info.sparse_new_later_ttl_s = 2222;
    config.model_info.sparse_new_accelerated_days = 7;
    config.model_info.conflict_ttl_s = 5555;
    config.model_info.sources.provider_catalog.ttl_seconds = PROVIDER_CATALOG_FLOOR_S;
    config
}

fn alias_for(model_id: &str) -> ModelInfoAliasConfig {
    ModelInfoAliasConfig {
        provider_id: "fixture".to_owned(),
        model_id: model_id.to_owned(),
        source: "curated".to_owned(),
        source_model_id: format!("{model_id}-alias"),
        ..ModelInfoAliasConfig::default()
    }
}

#[tokio::test]
async fn automatic_pass_classifies_and_schedules_from_catalog_facts() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory).await;
    insert_model(&database, "sparse-model", None, "{}", "{}").await;
    insert_model(
        &database,
        "partial-name-model",
        Some("Partial Name"),
        "{}",
        "{}",
    )
    .await;
    insert_model(
        &database,
        "partial-cap-model",
        None,
        "{\"supports_tools\":true}",
        "{}",
    )
    .await;
    insert_model(
        &database,
        "fresh-model",
        Some("Fresh Name"),
        "{\"supports_tools\":true}",
        "{\"license\":\"MIT\"}",
    )
    .await;

    let config = lifecycle_config();
    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("automatic pass runs");
    assert!(summary.enabled);
    assert!(summary.provider_catalog_enabled);
    assert_eq!(summary.canonical_created, 4);
    assert_eq!(summary.canonical_updated, 0);
    assert_eq!(summary.aliases_seeded, 0);

    let sparse = canonical(&database, "sparse-model")
        .await
        .expect("sparse canonical row");
    assert_eq!(sparse.status, "sparse_new");
    assert_eq!(sparse.sparse, 1);
    assert_eq!(
        canonical_ttl_seconds(&database, "sparse-model").await,
        Some(1111)
    );

    let partial_name = canonical(&database, "partial-name-model")
        .await
        .expect("partial name canonical row");
    assert_eq!(partial_name.status, "partial");
    assert_eq!(partial_name.sparse, 0);
    assert_eq!(
        canonical_ttl_seconds(&database, "partial-name-model").await,
        Some(3333)
    );

    let partial_cap = canonical(&database, "partial-cap-model")
        .await
        .expect("partial capability canonical row");
    assert_eq!(partial_cap.status, "partial");
    assert_eq!(partial_cap.sparse, 0);
    assert_eq!(
        canonical_ttl_seconds(&database, "partial-cap-model").await,
        Some(3333)
    );

    let fresh = canonical(&database, "fresh-model")
        .await
        .expect("fresh canonical row");
    assert_eq!(fresh.status, "fresh");
    assert_eq!(fresh.sparse, 0);
    assert_eq!(fresh.detail["display_name"], "Fresh Name");
    assert_eq!(fresh.detail["supports_tools"], Value::Bool(true));
    assert_eq!(fresh.detail["license"], "MIT");
    assert_eq!(
        fresh.provenance["sources"]["provider_catalog"]["source"],
        "provider_catalog"
    );
    assert_eq!(
        canonical_ttl_seconds(&database, "fresh-model").await,
        Some(4444)
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn sparse_new_ttl_uses_accelerated_window_and_provider_catalog_floor() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory).await;
    insert_model(&database, "window-model", None, "{}", "{}").await;

    let mut config = lifecycle_config();
    config.model_info.sparse_new_initial_ttl_s = 100;
    config.model_info.sparse_new_later_ttl_s = 2222;
    config.model_info.sparse_new_accelerated_days = 7;
    config.model_info.sources.provider_catalog.ttl_seconds = PROVIDER_CATALOG_FLOOR_S;

    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("first pass");
    assert_eq!(summary.canonical_created, 1);
    assert_eq!(
        canonical_ttl_seconds(&database, "window-model").await,
        Some(PROVIDER_CATALOG_FLOOR_S as i64),
        "initial sparse TTL is floored at provider_catalog.ttl_seconds"
    );

    database
        .with_transaction(|connection| {
            connection.execute(
                "UPDATE model_info_canonical SET first_seen_at=datetime('now','-8 days'), \
                 next_refresh_at=datetime('now','-1 minute') WHERE model_id='window-model'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("old sparse row update");
    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("later pass");
    assert_eq!(summary.canonical_updated, 1);
    let row = canonical(&database, "window-model")
        .await
        .expect("window row");
    assert_eq!(row.status, "sparse_new");
    assert_eq!(row.sparse, 1);
    assert_eq!(
        canonical_ttl_seconds(&database, "window-model").await,
        Some(2222)
    );

    database
        .with_transaction(|connection| {
            connection.execute(
                "UPDATE model_info_canonical SET first_seen_at=datetime('now','-6 days'), \
                 next_refresh_at=datetime('now','-1 minute') WHERE model_id='window-model'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("within-window sparse row update");
    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("within-window pass");
    assert_eq!(summary.canonical_updated, 1);
    assert_eq!(
        canonical_ttl_seconds(&database, "window-model").await,
        Some(PROVIDER_CATALOG_FLOOR_S as i64)
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn conflict_and_manual_override_states_are_preserved_and_promoted() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory).await;
    insert_model(
        &database,
        "conflict-model",
        Some("Conflict Name"),
        "{\"supports_tools\":true}",
        "{\"license\":\"MIT\"}",
    )
    .await;
    seed_canonical(
        &database,
        "conflict-model",
        "fresh",
        json!({}),
        json!({}),
        json!({"family":{"sources":{"a":"x","b":"y"},"selected":"x","reason":"disagreement"}}),
        "datetime('now','-1 minute')",
        "datetime('now','-2 days')",
    )
    .await;
    let seeded_first_seen = canonical(&database, "conflict-model")
        .await
        .expect("seeded conflict row")
        .first_seen_at;

    let config = lifecycle_config();
    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("automatic pass");
    assert_eq!(summary.canonical_updated, 1);
    let conflict = canonical(&database, "conflict-model")
        .await
        .expect("conflict row");
    assert_eq!(conflict.status, "conflicting");
    assert_eq!(conflict.sparse, 0);
    assert_eq!(
        conflict.first_seen_at, seeded_first_seen,
        "the first-seen timestamp survives materialization"
    );
    assert!(
        conflict
            .conflicts
            .as_object()
            .is_some_and(|map| !map.is_empty()),
        "the stored conflict marker survives materialization"
    );
    assert_eq!(conflict.detail["supports_tools"], Value::Bool(true));
    assert_eq!(
        canonical_ttl_seconds(&database, "conflict-model").await,
        Some(5555)
    );

    insert_model(&database, "manual-model", None, "{}", "{}").await;
    seed_canonical(
        &database,
        "manual-model",
        "manual_override",
        json!({"display_name":"Operator name","family":"Op family"}),
        json!({"sources":{"operator":{"source":"operator","fields":{"display_name":{"source":"operator"},"family":{"source":"operator"}}}}}),
        json!({}),
        "NULL",
        "datetime('now')",
    )
    .await;

    // With the provider catalog source disabled, an operator-only row keeps
    // its manual_override state.
    let mut without_source = lifecycle_config();
    without_source.model_info.sources.provider_catalog.enabled = false;
    let summary = operator::run_automatic_model_info_lifecycle(&without_source, &database)
        .await
        .expect("source-disabled pass");
    assert_eq!(summary.canonical_updated, 0);
    let manual = canonical(&database, "manual-model")
        .await
        .expect("manual row");
    assert_eq!(manual.status, "manual_override");
    assert_eq!(manual.detail["family"], "Op family");

    // Once provider facts arrive, the row moves to provider-derived status and
    // operator facts still survive.
    update_model_facts(
        &database,
        "manual-model",
        Some("Catalog name"),
        "{\"supports_tools\":true}",
        "{\"license\":\"Apache-2.0\"}",
    )
    .await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "UPDATE model_info_canonical SET next_refresh_at=datetime('now','-1 minute') \
                 WHERE model_id='conflict-model'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("conflict row becomes due");
    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("promotion pass");
    assert_eq!(
        summary.canonical_updated, 2,
        "manual and conflict rows are due"
    );
    let conflict = canonical(&database, "conflict-model")
        .await
        .expect("conflict row after re-materialization");
    assert_eq!(conflict.status, "conflicting");
    let promoted = canonical(&database, "manual-model")
        .await
        .expect("promoted row");
    assert_eq!(promoted.status, "fresh");
    assert_eq!(promoted.sparse, 0);
    assert_eq!(promoted.detail["display_name"], "Operator name");
    assert_eq!(promoted.detail["family"], "Op family");
    assert_eq!(promoted.detail["supports_tools"], Value::Bool(true));
    assert_eq!(promoted.detail["license"], "Apache-2.0");
    assert_eq!(
        promoted.provenance["sources"]["operator"]["source"],
        "operator"
    );
    assert_eq!(
        promoted.provenance["sources"]["provider_catalog"]["source"],
        "provider_catalog"
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn read_time_stale_derivation_matches_list_filter_and_show() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory).await;
    for (model_id, status, next_refresh) in [
        ("stale-fresh", "fresh", "datetime('now','-1 minute')"),
        ("stale-partial", "partial", "datetime('now','-1 minute')"),
        ("stale-sparse", "sparse_new", "datetime('now','-1 minute')"),
        ("fresh-future", "fresh", "datetime('now','+1 hour')"),
        ("conflict-due", "conflicting", "datetime('now','-1 minute')"),
        (
            "manual-due",
            "manual_override",
            "datetime('now','-1 minute')",
        ),
    ] {
        insert_model(&database, model_id, None, "{}", "{}").await;
        seed_canonical(
            &database,
            model_id,
            status,
            json!({}),
            json!({}),
            json!({}),
            next_refresh,
            "datetime('now')",
        )
        .await;
    }

    let statuses = operator::list_model_info(&database, None)
        .await
        .expect("model info list")
        .into_iter()
        .map(|row| {
            (
                row["model_id"].as_str().unwrap_or_default().to_owned(),
                row["status"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(statuses["stale-fresh"], "stale");
    assert_eq!(statuses["stale-partial"], "stale");
    assert_eq!(statuses["stale-sparse"], "stale");
    assert_eq!(statuses["fresh-future"], "fresh");
    assert_eq!(statuses["conflict-due"], "conflicting");
    assert_eq!(statuses["manual-due"], "manual_override");

    assert_eq!(
        operator::list_model_info(&database, Some("stale"))
            .await
            .expect("stale filter")
            .len(),
        3
    );
    assert_eq!(
        operator::list_model_info(&database, Some("fresh"))
            .await
            .expect("fresh filter")
            .len(),
        1
    );
    assert_eq!(
        operator::show_model_info(&database, "STALE-FRESH")
            .await
            .expect("show")
            .expect("row")["status"],
        "stale"
    );
    assert_eq!(
        operator::show_model_info(&database, "conflict-due")
            .await
            .expect("show")
            .expect("row")["status"],
        "conflicting"
    );
    assert!(
        operator::catalog_model_exists(&database, "STALE-FRESH")
            .await
            .expect("catalog lookup")
    );
    assert!(
        !operator::catalog_model_exists(&database, "missing-model")
            .await
            .expect("missing lookup")
    );
    assert!(
        !operator::catalog_model_exists(&database, "__deprecated__")
            .await
            .expect("deprecated lookup")
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn automatic_pass_honors_cap_due_order_and_missing_first() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory).await;
    insert_model(&database, "missing-b", None, "{}", "{}").await;
    insert_model(&database, "missing-a", None, "{}", "{}").await;
    for (model_id, offset) in [
        ("due-late", "-1 hours"),
        ("due-early", "-3 hours"),
        ("due-mid", "-2 hours"),
    ] {
        insert_model(&database, model_id, None, "{}", "{}").await;
        let next_refresh = format!("datetime('now','{offset}')");
        seed_canonical(
            &database,
            model_id,
            "fresh",
            json!({}),
            json!({}),
            json!({}),
            &next_refresh,
            "datetime('now')",
        )
        .await;
    }
    let mut due_before = BTreeMap::new();
    for model_id in ["due-late", "due-early", "due-mid"] {
        let row = canonical(&database, model_id).await.expect("due row");
        due_before.insert(model_id, row.next_refresh_at.expect("seeded due time"));
    }
    let before_next = due_before["due-late"].clone();
    let early_before = due_before["due-early"].clone();
    let mid_before = due_before["due-mid"].clone();

    let mut config = lifecycle_config();
    config.model_info.max_models_per_cycle = 2;
    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("first capped pass");
    assert_eq!(summary.canonical_created, 2);
    assert_eq!(summary.canonical_updated, 0);
    assert!(canonical(&database, "missing-a").await.is_some());
    assert!(canonical(&database, "missing-b").await.is_some());
    for (model_id, before) in &due_before {
        assert_eq!(
            canonical(&database, model_id)
                .await
                .expect("due row")
                .next_refresh_at
                .as_deref(),
            Some(before.as_str()),
            "the missing rows consume the first pass before due rows"
        );
    }

    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("second capped pass");
    assert_eq!(summary.canonical_created, 0);
    assert_eq!(summary.canonical_updated, 2);
    assert_ne!(
        canonical(&database, "due-early")
            .await
            .expect("early row")
            .next_refresh_at
            .as_deref(),
        Some(early_before.as_str())
    );
    assert_ne!(
        canonical(&database, "due-mid")
            .await
            .expect("mid row")
            .next_refresh_at
            .as_deref(),
        Some(mid_before.as_str())
    );
    assert_eq!(
        canonical(&database, "due-late")
            .await
            .expect("late row")
            .next_refresh_at
            .as_deref(),
        Some(before_next.as_str()),
        "the latest due row waits for a later pass"
    );

    let summary = operator::run_automatic_model_info_lifecycle(&config, &database)
        .await
        .expect("third pass");
    assert_eq!(summary.canonical_updated, 1);
    assert_ne!(
        canonical(&database, "due-late")
            .await
            .expect("late row")
            .next_refresh_at
            .as_deref(),
        Some(before_next.as_str())
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn zero_cap_disabled_source_disabled_and_alias_seeding_behave_truthfully() {
    let directory = tempfile::tempdir().expect("temporary directory");

    let zero = database_at(&directory.path().join("zero.sqlite3")).await;
    insert_model(&zero, "zero-model", None, "{}", "{}").await;
    let mut config = lifecycle_config();
    config.model_info.max_models_per_cycle = 0;
    config.model_info.aliases = vec![alias_for("zero-model")];
    let summary = operator::run_automatic_model_info_lifecycle(&config, &zero)
        .await
        .expect("zero-cap pass");
    assert!(summary.enabled);
    assert_eq!(summary.canonical_created, 0);
    assert_eq!(summary.canonical_updated, 0);
    assert_eq!(summary.aliases_seeded, 1);
    assert_eq!(count_canonical(&zero).await, 0);
    assert_eq!(count_aliases(&zero).await, 1);
    let summary = operator::run_automatic_model_info_lifecycle(&config, &zero)
        .await
        .expect("idempotent alias pass");
    assert_eq!(summary.canonical_created, 0);
    assert_eq!(count_aliases(&zero).await, 1);
    zero.close().await.expect("zero database closes");

    let disabled = database_at(&directory.path().join("disabled.sqlite3")).await;
    insert_model(&disabled, "disabled-model", None, "{}", "{}").await;
    let mut config = lifecycle_config();
    config.model_info.enabled = false;
    config.model_info.aliases = vec![alias_for("disabled-model")];
    let summary = operator::run_automatic_model_info_lifecycle(&config, &disabled)
        .await
        .expect("disabled pass");
    assert!(!summary.enabled);
    assert_eq!(summary.canonical_created, 0);
    assert_eq!(summary.aliases_seeded, 0);
    assert_eq!(count_canonical(&disabled).await, 0);
    assert_eq!(count_aliases(&disabled).await, 0);
    disabled.close().await.expect("disabled database closes");

    let source_off = database_at(&directory.path().join("source-off.sqlite3")).await;
    insert_model(&source_off, "source-off-model", None, "{}", "{}").await;
    let mut config = lifecycle_config();
    config.model_info.sources.provider_catalog.enabled = false;
    config.model_info.aliases = vec![alias_for("source-off-model")];
    let summary = operator::run_automatic_model_info_lifecycle(&config, &source_off)
        .await
        .expect("source-disabled pass");
    assert!(summary.enabled);
    assert!(!summary.provider_catalog_enabled);
    assert_eq!(summary.canonical_created, 0);
    assert_eq!(summary.aliases_seeded, 1);
    assert_eq!(count_canonical(&source_off).await, 0);
    assert_eq!(count_aliases(&source_off).await, 1);
    source_off
        .close()
        .await
        .expect("source-off database closes");

    let inert = database_at(&directory.path().join("inert.sqlite3")).await;
    insert_model(
        &inert,
        "inert-model",
        Some("Inert Model"),
        "{\"supports_tools\":true}",
        "{\"license\":\"MIT\"}",
    )
    .await;
    let mut config = lifecycle_config();
    config.model_info.sources.openrouter.enabled = true;
    assert!(config.model_info.sources.external_source_notice().is_some());
    let summary = operator::run_automatic_model_info_lifecycle(&config, &inert)
        .await
        .expect("external-source inertia pass");
    assert_eq!(summary.canonical_created, 1);
    let row = canonical(&inert, "inert-model")
        .await
        .expect("inert canonical row");
    let sources = row.provenance["sources"]
        .as_object()
        .expect("provenance sources");
    assert!(sources.contains_key("provider_catalog"));
    assert!(!sources.contains_key("openrouter"));
    assert!(
        !row.detail
            .to_string()
            .to_ascii_lowercase()
            .contains("openrouter"),
        "an enabled external source publishes nothing in this build"
    );
    inert.close().await.expect("inert database closes");
}

#[tokio::test]
async fn full_manual_sweep_ignores_automatic_gates_and_cap() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = database(&directory).await;
    for model_id in ["manual-a", "manual-b", "manual-c"] {
        insert_model(&database, model_id, Some(model_id), "{}", "{}").await;
    }
    let mut config = lifecycle_config();
    config.model_info.enabled = false;
    config.model_info.max_models_per_cycle = 0;
    config.model_info.sources.provider_catalog.enabled = false;
    config.model_info.aliases = vec![alias_for("manual-a")];

    let (created, updated) = operator::refresh_model_info_from_catalog(&config, &database)
        .await
        .expect("manual full sweep");
    assert_eq!((created, updated), (3, 0));
    assert_eq!(count_canonical(&database).await, 3);
    assert_eq!(
        operator::seed_configured_aliases(&config, &database)
            .await
            .expect("manual alias seed"),
        1
    );
    assert_eq!(count_aliases(&database).await, 1);
    database.close().await.expect("database closes");
}

fn cli_config(database_path: &Path) -> Config {
    let mut config = Config::default();
    config.database.path = database_path.to_string_lossy().into_owned();
    config.server.api_key = Some("test-key-m066-cli".into());
    config.models.startup_refresh = false;
    config.models.refresh_interval_s = 0;
    config.model_info.enabled = false;
    config.model_info.max_models_per_cycle = 0;
    config.model_info.aliases = vec![alias_for("cli-static")];
    config.providers.insert(
        "fixture".to_owned(),
        ProviderConfig {
            id: "fixture".to_owned(),
            base_url: "http://127.0.0.1:1".to_owned(),
            protocols: vec!["openai".to_owned()],
            auth: ProviderAuthConfig {
                mode: "none".to_owned(),
                ..Default::default()
            },
            models_endpoint: Some(ProviderModelsEndpointConfig {
                method: "DISABLED".to_owned(),
                required: false,
                ..Default::default()
            }),
            accounts: vec![AccountConfig {
                name: "fixture-account".to_owned(),
                enabled: true,
                ..Default::default()
            }],
            static_models: vec![ProviderStaticModelConfig {
                id: "cli-static".to_owned(),
                display_name: Some("CLI Static".to_owned()),
                protocol: Some("openai".to_owned()),
                max_context_tokens: Some(4096),
                supports_tools: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    config
}

#[tokio::test]
async fn modelinfo_refresh_flag_skips_canonical_and_alias_and_full_sweep_does_not() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database_path = directory.path().join("cli.sqlite3");
    let mut config = cli_config(&database_path);
    config.validate().expect("fixture config is valid");
    let config_path = directory.path().join("config.toml");
    std::fs::write(&config_path, toml::to_string(&config).expect("config TOML"))
        .expect("config writes");

    let seeded = database_at(&database_path).await;
    AccountRepository::new(&seeded)
        .sync_from_config(vec![DbAccountConfig {
            name: "fixture-account".to_owned(),
            api_key_env: String::new(),
            enabled: true,
            weight: 1.0,
            provider_id: "fixture".to_owned(),
        }])
        .await
        .expect("fixture account sync");
    insert_model(&seeded, "cli-static", Some("Seeded Name"), "{}", "{}").await;
    seed_canonical(
        &seeded,
        "cli-static",
        "fresh",
        json!({"sentinel": true}),
        json!({}),
        json!({}),
        "datetime('now','+1 hour')",
        "datetime('now')",
    )
    .await;
    let seeded_next_refresh = canonical(&seeded, "cli-static")
        .await
        .expect("seeded canonical row")
        .next_refresh_at;
    seeded
        .with_transaction(|connection| {
            connection.execute(
                "INSERT INTO model_info_aliases (model_id,provider_id,alias,source,confidence,active,notes) \
                 VALUES ('cli-static','fixture','cli-static-alias','curated',1.0,1,'sentinel-alias')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("sentinel alias seeds");
    seeded.close().await.expect("seed database closes");

    let flagged = [
        "eggpool",
        "--config",
        config_path.to_str().expect("config path"),
        "modelinfo",
        "refresh",
        "--provider-catalog-only",
    ];
    eggpool::run(
        flagged
            .iter()
            .map(|arg| (*arg).to_owned())
            .collect::<Vec<String>>(),
    )
    .await
    .expect("flagged modelinfo refresh runs");

    let after_flag = database_at(&database_path).await;
    let row = canonical(&after_flag, "cli-static")
        .await
        .expect("canonical row after flagged refresh");
    assert_eq!(row.detail, json!({"sentinel": true}));
    assert_eq!(row.next_refresh_at, seeded_next_refresh);
    assert_eq!(count_aliases(&after_flag).await, 1);
    let notes: Option<String> = after_flag
        .call(|connection| {
            connection.query_row(
                "SELECT notes FROM model_info_aliases WHERE alias='cli-static-alias'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("alias notes read");
    assert_eq!(notes.as_deref(), Some("sentinel-alias"));
    after_flag
        .close()
        .await
        .expect("after-flag database closes");

    let unflagged = [
        "eggpool",
        "--config",
        config_path.to_str().expect("config path"),
        "modelinfo",
        "refresh",
    ];
    eggpool::run(
        unflagged
            .iter()
            .map(|arg| (*arg).to_owned())
            .collect::<Vec<String>>(),
    )
    .await
    .expect("unflagged modelinfo refresh runs");

    let after_full = database_at(&database_path).await;
    let row = canonical(&after_full, "cli-static")
        .await
        .expect("canonical row after full refresh");
    assert_eq!(
        row.provenance["sources"]["provider_catalog"]["source"], "provider_catalog",
        "the full sweep materializes provider-catalog provenance: {}",
        row.provenance
    );
    assert_eq!(
        row.status, "partial",
        "a catalog row with only a display name is partial, not fresh"
    );
    assert_eq!(row.detail["display_name"], "Seeded Name");
    assert_ne!(
        row.next_refresh_at, seeded_next_refresh,
        "the full sweep recomputes the refresh schedule"
    );
    assert_eq!(count_aliases(&after_full).await, 1);
    let notes: Option<String> = after_full
        .call(|connection| {
            connection.query_row(
                "SELECT notes FROM model_info_aliases WHERE alias='cli-static-alias'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("alias notes read");
    assert_eq!(notes, None, "the full sweep reconciles configured aliases");
    after_full
        .close()
        .await
        .expect("after-full database closes");
}

fn static_model(id: &str) -> ProviderStaticModelConfig {
    ProviderStaticModelConfig {
        id: id.to_owned(),
        display_name: Some(format!("Static {id}")),
        protocol: Some("openai".to_owned()),
        max_context_tokens: Some(4096),
        supports_tools: Some(true),
        ..Default::default()
    }
}

fn server_config(api_key: &str, models: Vec<ProviderStaticModelConfig>) -> Config {
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = Some(api_key.into());
    config.models.startup_refresh = false;
    config.models.refresh_interval_s = 0;
    config.providers.insert(
        "fixture".to_owned(),
        ProviderConfig {
            id: "fixture".to_owned(),
            base_url: "http://127.0.0.1:1".to_owned(),
            protocols: vec!["openai".to_owned()],
            auth: ProviderAuthConfig {
                mode: "none".to_owned(),
                ..Default::default()
            },
            models_endpoint: Some(ProviderModelsEndpointConfig {
                method: "DISABLED".to_owned(),
                required: false,
                ..Default::default()
            }),
            accounts: vec![AccountConfig {
                name: "fixture-account".to_owned(),
                enabled: true,
                ..Default::default()
            }],
            static_models: models,
            ..Default::default()
        },
    );
    config
}

async fn healthz_is_ok(port: u16) -> bool {
    let address = format!("127.0.0.1:{port}");
    let connect = tokio::time::timeout(
        Duration::from_millis(200),
        tokio::net::TcpStream::connect(&address),
    )
    .await;
    let Ok(Ok(mut stream)) = connect else {
        return false;
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let request = b"GET /v1/healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    if stream.write_all(request).await.is_err() {
        return false;
    }
    let mut body = Vec::new();
    if tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut body))
        .await
        .is_err()
    {
        return false;
    }
    let text = String::from_utf8_lossy(&body);
    text.contains("200") && text.contains("\"status\":\"ok\"")
}

async fn wait_for_healthz(port: u16, child: &mut std::process::Child) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return false;
        }
        if healthz_is_ok(port).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

fn stop_server(mut child: std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

async fn start_server(directory: &Path, config: Config) -> (u16, std::process::Child) {
    let config_path = directory.join("server.toml");
    let mut last_log = String::new();
    for _ in 0..5 {
        let probe = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("free port probe");
        let port = probe.local_addr().expect("probe address").port();
        drop(probe);
        let mut config = config.clone();
        config.server.port = port;
        std::fs::write(&config_path, toml::to_string(&config).expect("config TOML"))
            .expect("config writes");
        let runtime_dir = directory.join(format!("runtime-{port}"));
        std::fs::create_dir_all(&runtime_dir).expect("runtime directory");
        let pid_file = directory.join(format!("eggpool-{port}.pid"));
        let log_file = directory.join(format!("eggpool-{port}.log"));
        let log = std::fs::File::create(&log_file).expect("server log file");
        let log_duplicate = log.try_clone().expect("server log duplicate");
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_eggpool"))
            .arg("--config")
            .arg(&config_path)
            .args(["serve", "--verbose", "--as-root"])
            .current_dir(directory)
            .env("HOME", directory)
            .env("EGGPOOL_CONFIG", &config_path)
            .env("EGGPOOL_RUNTIME_DIR", &runtime_dir)
            .env("EGGPOOL_PID_FILE", &pid_file)
            .env("EGGPOOL_LOG_FILE", &log_file)
            .env_remove("XDG_RUNTIME_DIR")
            .env_remove("XDG_STATE_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .stdout(std::process::Stdio::from(log))
            .stderr(std::process::Stdio::from(log_duplicate))
            .spawn()
            .expect("server starts");
        if wait_for_healthz(port, &mut child).await {
            return (port, child);
        }
        stop_server(child);
        last_log = std::fs::read_to_string(&log_file).unwrap_or_default();
    }
    panic!("server never reached readiness on a free loopback port: {last_log}");
}

#[tokio::test]
async fn startup_materializes_bounded_rows_and_seeds_aliases_with_zero_cadence() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database_path = directory.path().join("startup.sqlite3");
    let mut config = server_config(
        "test-key-m066-startup",
        vec![static_model("startup-a"), static_model("startup-b")],
    );
    config.database.path = database_path.to_string_lossy().into_owned();
    config.models.startup_refresh = true;
    config.models.refresh_interval_s = 0;
    config.model_info.enabled = true;
    config.model_info.startup_refresh = true;
    config.model_info.max_models_per_cycle = 1;
    config.model_info.aliases = vec![alias_for("startup-a")];

    let (port, child) = start_server(directory.path(), config).await;
    assert!(healthz_is_ok(port).await, "server is ready");
    stop_server(child);

    let database = database_at(&database_path).await;
    assert_eq!(
        count_canonical(&database).await,
        1,
        "startup materializes at most max_models_per_cycle rows"
    );
    assert_eq!(
        count_aliases(&database).await,
        1,
        "configured aliases seed during the startup pass"
    );
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn startup_flags_suppress_automatic_work_and_failure_is_isolated() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database_path = directory.path().join("startup-disabled.sqlite3");
    let mut config = server_config(
        "test-key-m066-disabled",
        vec![static_model("startup-disabled")],
    );
    config.database.path = database_path.to_string_lossy().into_owned();
    config.models.startup_refresh = true;
    config.models.refresh_interval_s = 0;
    config.model_info.enabled = true;
    config.model_info.startup_refresh = false;
    let (port, child) = start_server(directory.path(), config).await;
    assert!(healthz_is_ok(port).await, "server is ready");
    stop_server(child);
    let database = database_at(&database_path).await;
    assert_eq!(count_canonical(&database).await, 0);
    assert_eq!(count_aliases(&database).await, 0);
    database.close().await.expect("database closes");

    // A failing configured alias (unknown model id) after provider facts are
    // materialized must not prevent startup or readiness.
    let failing_path = directory.path().join("startup-failure.sqlite3");
    let mut failing = server_config(
        "test-key-m066-failure",
        vec![static_model("startup-failing")],
    );
    failing.database.path = failing_path.to_string_lossy().into_owned();
    failing.models.startup_refresh = true;
    failing.models.refresh_interval_s = 0;
    failing.model_info.enabled = true;
    failing.model_info.startup_refresh = true;
    failing.model_info.aliases = vec![alias_for("missing-model")];
    let (port, child) = start_server(directory.path(), failing).await;
    assert!(
        healthz_is_ok(port).await,
        "server is ready despite alias failure"
    );
    stop_server(child);
    let database = database_at(&failing_path).await;
    assert_eq!(
        count_canonical(&database).await,
        1,
        "provider facts materialize before the isolated alias failure"
    );
    assert_eq!(count_aliases(&database).await, 0);
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn leased_catalog_callback_materializes_and_isolates_model_info_failure() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database_path = directory.path().join("callback.sqlite3");
    let mut config = server_config(
        "test-key-m066-callback",
        vec![static_model("callback-model")],
    );
    config.database.path = database_path.to_string_lossy().into_owned();
    config.models.startup_refresh = false;
    config.models.refresh_interval_s = 1;
    config.model_info.enabled = true;
    config.model_info.startup_refresh = true;
    // The alias references a missing model, so the model-info pass fails
    // after the catalog refresh has already succeeded.
    config.model_info.aliases = vec![alias_for("missing-model")];

    let (port, child) = start_server(directory.path(), config).await;
    assert!(healthz_is_ok(port).await, "server is ready");

    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    let mut observed = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(database) = Database::open(DatabaseConfig {
            path: database_path.to_string_lossy().into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        {
            if let Ok(1) = database
                .call(|connection| {
                    connection.query_row(
                        "SELECT COUNT(*) FROM model_info_canonical WHERE model_id='callback-model'",
                        [],
                        |row| row.get::<_, i64>(0),
                    )
                })
                .await
            {
                observed = true;
                let _ = database.close().await;
                break;
            }
            let _ = database.close().await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        observed,
        "the generation-leased catalog callback materializes the catalog model"
    );
    assert!(
        healthz_is_ok(port).await,
        "a model-info failure is isolated from catalog refresh and readiness"
    );
    stop_server(child);

    let database = database_at(&database_path).await;
    assert_eq!(count_canonical(&database).await, 1);
    assert_eq!(count_aliases(&database).await, 0);
    database.close().await.expect("database closes");
}
