use eggpool::db::{
    BackendScope, Database, DatabaseConfig, MigrationRunner, SchemaManifest, TriggerAssignment,
    TriggerEffect, validate_live_schema,
};

async fn migrated_database() -> Database {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("in-memory database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations apply");
    database
}

fn table<'a>(manifest: &'a mut SchemaManifest, name: &str) -> &'a mut eggpool::db::TableManifest {
    manifest
        .tables
        .iter_mut()
        .find(|table| table.name == name)
        .expect("manifest table")
}

#[tokio::test(flavor = "current_thread")]
async fn embedded_manifest_matches_v90_sqlite_schema() {
    let database = migrated_database().await;
    let report = validate_live_schema(&database)
        .await
        .expect("v90 manifest validates against live SQLite");
    assert_eq!(report.schema_version, 90);
    assert_eq!(report.tables, 84);
    assert_eq!(report.columns, 913);
    assert_eq!(report.checks, 270);
    assert_eq!(report.indexes, 136);
    assert_eq!(report.foreign_keys, 61);
    assert_eq!(report.triggers, 45);

    let manifest = SchemaManifest::embedded().expect("embedded manifest parses");
    assert_eq!(manifest.schema_version, 90);
    assert_eq!(manifest.tables.len(), 91);
    assert_eq!(
        manifest
            .tables
            .iter()
            .filter(|table| table.scope == BackendScope::Shared)
            .count(),
        84
    );
    assert_eq!(
        manifest
            .tables
            .iter()
            .filter(|table| table.scope == BackendScope::PostgreSql)
            .count(),
        7
    );
    assert!(
        manifest
            .tables
            .iter()
            .all(|table| table.name != "sqlite_sequence")
    );
    let accounts = manifest
        .tables
        .iter()
        .find(|table| table.name == "accounts")
        .expect("accounts table");
    assert_eq!(accounts.primary_key, vec!["id".to_owned()]);
    let public_site_state = manifest
        .tables
        .iter()
        .find(|table| table.name == "public_site_state")
        .expect("public_site_state table");
    let stats_enabled = public_site_state
        .columns
        .iter()
        .find(|column| column.name == "stats_enabled")
        .expect("public_site_state.stats_enabled");
    assert_eq!(
        stats_enabled.logical_type,
        eggpool::db::LogicalType::Boolean
    );
    assert!(!stats_enabled.nullable);

    let migrations = MigrationRunner::migrations();
    assert_eq!(migrations.len(), 90);
    assert_eq!(migrations.last().expect("last migration").version, 90);
    MigrationRunner::validate_embedded_checksums().expect("migration checksums unchanged");
}

#[tokio::test(flavor = "current_thread")]
async fn deliberate_manifest_mutations_fail_validation() {
    let database = migrated_database().await;
    let baseline = SchemaManifest::embedded().expect("embedded manifest parses");
    baseline
        .validate_against_database(&database)
        .await
        .expect("baseline validates");

    let mut missing_column = baseline.clone();
    table(&mut missing_column, "accounts")
        .columns
        .retain(|column| column.name != "weight");
    let error = missing_column
        .validate_against_database(&database)
        .await
        .expect_err("missing column drift fails");
    assert!(error.to_string().contains("column weight"), "{error}");

    let mut type_drift = baseline.clone();
    let column = table(&mut type_drift, "public_site_state")
        .columns
        .iter_mut()
        .find(|column| column.name == "stats_enabled")
        .expect("stats_enabled column");
    column.logical_type = eggpool::db::LogicalType::Integer;
    let error = type_drift
        .validate_against_database(&database)
        .await
        .expect_err("type drift fails");
    assert!(error.to_string().contains("logical type"), "{error}");

    let mut check_drift = baseline.clone();
    let accounts = table(&mut check_drift, "public_site_pages");
    accounts.checks.pop();
    let error = check_drift
        .validate_against_database(&database)
        .await
        .expect_err("check constraint drift fails");
    assert!(error.to_string().contains("check constraints"), "{error}");

    let mut index_drift = baseline.clone();
    table(&mut index_drift, "accounts").indexes.pop();
    let error = index_drift
        .validate_against_database(&database)
        .await
        .expect_err("index drift fails");
    assert!(
        error.to_string().contains("index idx_accounts_enabled"),
        "{error}"
    );

    let mut trigger_drift = baseline.clone();
    let trigger = trigger_drift
        .triggers
        .iter_mut()
        .find(|trigger| trigger.name == "public_site_state_revision_update")
        .expect("public site revision trigger");
    let TriggerEffect::Update { assignments, .. } = &mut trigger.effects[0] else {
        panic!("expected update trigger effect");
    };
    let TriggerAssignment::Increment { delta, .. } = &mut assignments[0] else {
        panic!("expected increment assignment");
    };
    *delta = 2;
    let error = trigger_drift
        .validate_against_database(&database)
        .await
        .expect_err("trigger effect drift fails");
    assert!(error.to_string().contains("effect mismatch"), "{error}");
}

#[tokio::test(flavor = "current_thread")]
async fn deliberate_live_schema_drift_fails_validation() {
    let database = migrated_database().await;
    database
        .call(|connection| connection.execute_batch("ALTER TABLE accounts ADD COLUMN drift TEXT"))
        .await
        .expect("deliberate extra column applies");
    let error = validate_live_schema(&database)
        .await
        .expect_err("extra live column fails validation");
    assert!(
        error.to_string().contains("unexpected column drift"),
        "{error}"
    );

    let database = migrated_database().await;
    database
        .call(|connection| connection.execute_batch("DROP INDEX idx_accounts_enabled"))
        .await
        .expect("deliberate index drop applies");
    let error = validate_live_schema(&database)
        .await
        .expect_err("missing live index fails validation");
    assert!(
        error
            .to_string()
            .contains("missing index idx_accounts_enabled"),
        "{error}"
    );

    let database = migrated_database().await;
    database
        .call(|connection| {
            connection.execute_batch("DROP TRIGGER public_site_state_revision_update")
        })
        .await
        .expect("deliberate trigger drop applies");
    let error = validate_live_schema(&database)
        .await
        .expect_err("missing live trigger fails validation");
    assert!(
        error
            .to_string()
            .contains("missing trigger public_site_state_revision_update"),
        "{error}"
    );

    let database = migrated_database().await;
    database
        .call(|connection| connection.execute_batch("CREATE TABLE drift_table (id INTEGER)"))
        .await
        .expect("deliberate extra table applies");
    let error = validate_live_schema(&database)
        .await
        .expect_err("extra live table fails validation");
    assert!(
        error.to_string().contains("unexpected table drift_table"),
        "{error}"
    );
}
