//! Public-deployment M047: the declared public model offering store.

use eggpool::{
    db::{Database, DatabaseConfig, MigrationRunner},
    public_offering::{
        PUBLIC_OFFERING_MODEL_LIMIT, PublicOfferingError, add_all_served, add_model, read_declared,
        read_published, remove_model, set_order,
    },
};
use tokio_rusqlite::rusqlite::params;

const ACTOR: &str = "m047-admin";

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.sqlite3")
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

async fn insert_models(database: &Database, model_ids: &[String]) {
    let model_ids = model_ids.to_vec();
    database
        .call(move |connection| {
            for model_id in model_ids {
                connection.execute(
                    "INSERT INTO models(model_id) VALUES (?1)",
                    params![model_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("catalog model rows insert");
}

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[tokio::test]
async fn the_offering_bound_is_enforced_with_a_typed_error() {
    let (_directory, database) = database().await;
    let model_ids = (0..=PUBLIC_OFFERING_MODEL_LIMIT)
        .map(|index| format!("model-{index:03}"))
        .collect::<Vec<_>>();
    insert_models(&database, &model_ids).await;

    let error = set_order(&database, ACTOR, &model_ids)
        .await
        .expect_err("a write over the code-owned bound is refused");
    assert!(
        matches!(
            error,
            PublicOfferingError::TooManyModels {
                limit: PUBLIC_OFFERING_MODEL_LIMIT,
                ..
            }
        ),
        "the bound failure remains typed: {error:?}"
    );
    assert!(
        read_declared(&database)
            .await
            .expect("declaration reads")
            .is_empty()
    );
}

#[tokio::test]
async fn declared_model_order_round_trips_and_mutations_are_audited() {
    let (_directory, database) = database().await;
    insert_models(&database, &ids(&["model-a", "model-b", "model-c"])).await;
    for model_id in ids(&["model-a", "model-b", "model-c"]) {
        add_model(&database, ACTOR, &model_id)
            .await
            .expect("catalog model adds");
    }

    set_order(&database, ACTOR, &ids(&["model-c", "model-a", "model-b"]))
        .await
        .expect("the operator order is stored");
    assert_eq!(
        read_declared(&database).await.expect("declaration reads"),
        ids(&["model-c", "model-a", "model-b"])
    );

    remove_model(&database, ACTOR, "model-a")
        .await
        .expect("one model is removed");
    assert_eq!(
        read_declared(&database).await.expect("declaration reads"),
        ids(&["model-c", "model-b"]),
        "removal closes the position gap without changing remaining order"
    );
    let audit_count = database
        .call(|connection| {
            connection.query_row(
                "SELECT count(*) FROM user_admin_audit WHERE actor_id = ?1                  AND target_kind = 'public_model_offering'",
                [ACTOR],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("audit rows read");
    assert_eq!(
        audit_count, 5,
        "three adds, reorder, and removal are audited"
    );
}

#[tokio::test]
async fn an_empty_declaration_publishes_nothing() {
    let (_directory, database) = database().await;
    let projection = read_published(&database, &ids(&["served-but-undeclared"]))
        .await
        .expect("the empty declaration reads");
    assert!(projection.declared_model_ids.is_empty());
    assert!(projection.published_model_ids.is_empty());
    assert!(projection.disagreements.is_empty());
}

#[tokio::test]
async fn unservable_declarations_are_reported_and_undeclared_served_models_stay_hidden() {
    let (_directory, database) = database().await;
    insert_models(
        &database,
        &ids(&["declared-unservable", "served-undeclared"]),
    )
    .await;
    add_model(&database, ACTOR, "declared-unservable")
        .await
        .expect("the catalog model is declared");

    let projection = read_published(&database, &ids(&["served-undeclared"]))
        .await
        .expect("the projection reads");
    assert_eq!(projection.declared_model_ids, ids(&["declared-unservable"]));
    assert!(projection.published_model_ids.is_empty());
    assert_eq!(projection.disagreements, ids(&["declared-unservable"]));
}

#[tokio::test]
async fn an_unreadable_store_returns_a_typed_error_not_an_empty_declaration() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("unmigrated.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens before migrations");

    let error = read_declared(&database)
        .await
        .expect_err("a missing offering table is a store error");
    assert!(
        matches!(error, PublicOfferingError::Database(_)),
        "an unreadable store is not treated as empty: {error:?}"
    );
}

#[tokio::test]
async fn deleting_a_catalog_model_cascades_from_the_additive_offering_table() {
    let (_directory, database) = database().await;
    insert_models(&database, &ids(&["cascade-model"])).await;
    add_model(&database, ACTOR, "cascade-model")
        .await
        .expect("the catalog model is declared");

    let table_exists = database
        .call(|connection| {
            connection.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'                  AND name = 'public_model_offering'",
                [],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("the additive table is present");
    assert_eq!(table_exists, 1);

    database
        .call(|connection| {
            connection.execute("DELETE FROM models WHERE model_id = 'cascade-model'", [])?;
            Ok(())
        })
        .await
        .expect("catalog model deletes");
    assert!(
        read_declared(&database)
            .await
            .expect("the offering remains readable")
            .is_empty(),
        "the foreign key cascades the deleted catalog identity"
    );
}

#[tokio::test]
async fn add_all_served_is_deduplicated_ordered_and_idempotent() {
    let (_directory, database) = database().await;
    insert_models(&database, &ids(&["model-a", "model-b"])).await;
    let served = ids(&["model-b", "model-a", "model-b"]);
    add_all_served(&database, ACTOR, &served)
        .await
        .expect("the served set bootstraps");
    add_all_served(&database, ACTOR, &served)
        .await
        .expect("the repeated bootstrap is a no-op");
    assert_eq!(
        read_declared(&database).await.expect("declaration reads"),
        ids(&["model-b", "model-a"])
    );
}

#[tokio::test]
async fn an_unknown_catalog_model_is_refused_before_the_write() {
    let (_directory, database) = database().await;
    let error = add_model(&database, ACTOR, "not-in-catalog")
        .await
        .expect_err("an unknown catalog id is refused");
    assert!(
        matches!(error, PublicOfferingError::UnknownModel(ref id) if id == "not-in-catalog"),
        "{error:?}"
    );
    assert!(
        read_declared(&database)
            .await
            .expect("declaration reads")
            .is_empty()
    );
}
