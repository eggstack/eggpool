#![cfg(feature = "postgres")]

//! PostgreSQL schema-manifest integration coverage. Each case gets its own
//! disposable database, so schema mutations cannot affect another test.

use std::{
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use eggpool::{
    config::DatabaseBackend,
    db::{Database, DatabaseConfig, MigrationRunner, validate_live_schema},
};

const POSTGRES_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
const CHILD_MODE_ENV: &str = "EGGPOOL_SCHEMA_MANIFEST_CHILD_MODE";
const CHILD_DATABASE_ENV: &str = "EGGPOOL_SCHEMA_MANIFEST_CHILD_DATABASE";
const CHILD_TEST_NAME_ENV: &str = "EGGPOOL_SCHEMA_MANIFEST_TEST_NAME";
static NEXT_DATABASE_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
enum SchemaManifestCase {
    Parity,
    LiveDrift,
}

fn url_env_name(test_name: &str, suffix: &str) -> String {
    format!(
        "EGGPOOL_SCHEMA_MANIFEST_URL_{}_{}",
        test_name.to_ascii_uppercase(),
        suffix
    )
}

fn postgres_config(url_env: String) -> DatabaseConfig {
    DatabaseConfig {
        backend: DatabaseBackend::Postgres,
        url_env: Some(url_env),
        pool_max_connections: 8,
        ..DatabaseConfig::default()
    }
}

async fn open_postgres(test_name: &str, suffix: &str) -> Database {
    Database::open(postgres_config(url_env_name(test_name, suffix)))
        .await
        .expect("isolated PostgreSQL database opens")
}

fn safe_database_identifier(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn unique_database_name() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos();
    let sequence = NEXT_DATABASE_ID.fetch_add(1, Ordering::Relaxed);
    format!(
        "eggpool_schema_{}_{}_{}",
        std::process::id(),
        timestamp,
        sequence
    )
}

fn url_for_database(base_url: &str, database_name: &str) -> String {
    let (scheme, rest) = base_url
        .split_once("://")
        .expect("EGGPOOL_TEST_POSTGRES_URL is a PostgreSQL URI");
    let query_start = rest.find('?').unwrap_or(rest.len());
    let (authority_and_path, query) = rest.split_at(query_start);
    let authority_end = authority_and_path
        .find('/')
        .unwrap_or(authority_and_path.len());
    let authority = &authority_and_path[..authority_end];
    format!("{scheme}://{authority}/{database_name}{query}")
}

async fn create_disposable_database(test_name: &str, database_name: &str) {
    assert!(safe_database_identifier(database_name));
    let admin = open_postgres(test_name, "ADMIN").await;
    let statement = format!("CREATE DATABASE \"{database_name}\" TEMPLATE template0");
    admin
        .sql_call(move |connection| connection.execute_batch(&statement))
        .await
        .expect("disposable PostgreSQL database is created");
    admin
        .close()
        .await
        .expect("admin pool closes after creation");
}

async fn drop_disposable_database(test_name: &str, database_name: &str) {
    assert!(safe_database_identifier(database_name));
    let admin = open_postgres(test_name, "ADMIN").await;
    let statement = format!("DROP DATABASE IF EXISTS \"{database_name}\" WITH (FORCE)");
    admin
        .sql_call(move |connection| connection.execute_batch(&statement))
        .await
        .expect("disposable PostgreSQL database is removed");
    admin
        .close()
        .await
        .expect("admin pool closes after cleanup");
}

fn invoke_test_process(
    helper_test_name: &str,
    test_name: &str,
    mode: &str,
    database_name: &str,
    base_url: &str,
    target_url: &str,
) -> Output {
    let mut command = Command::new(std::env::current_exe().expect("test executable path"));
    command
        .args(["--ignored", "--exact", helper_test_name, "--nocapture"])
        .env(CHILD_MODE_ENV, mode)
        .env(CHILD_DATABASE_ENV, database_name)
        .env(CHILD_TEST_NAME_ENV, test_name)
        .env(url_env_name(test_name, "ADMIN"), base_url)
        .env(url_env_name(test_name, "DATABASE"), target_url);
    command
        .output()
        .expect("schema-manifest helper process starts")
}

fn assert_child_test_passed(output: Output, mode: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "PostgreSQL {mode} helper must run exactly one test and pass; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

async fn apply_postgres_migrations(database: &Database) {
    let state = MigrationRunner::new(database)
        .run()
        .await
        .expect("PostgreSQL baseline migrates");
    assert_eq!(state.applied_versions, vec![87, 88, 89, 90, 91, 92]);
    assert_eq!(state.applied_this_run, vec![87, 88, 89, 90, 91, 92]);
}

async fn run_schema_manifest_case(test_name: &str, case: SchemaManifestCase) {
    let database = open_postgres(test_name, "DATABASE").await;
    apply_postgres_migrations(&database).await;

    match case {
        SchemaManifestCase::Parity => {
            let report = validate_live_schema(&database).await.expect(
                "PostgreSQL v92 schema matches the shared manifest and coordination tables",
            );
            assert_eq!(report.schema_version, 92);
            assert_eq!(report.tables, 95);
            assert_eq!(report.columns, 989);
            assert_eq!(report.unique_constraints, 16);
            assert_eq!(report.checks, 292);
            assert_eq!(report.indexes, 144);
            assert_eq!(report.foreign_keys, 61);
            assert_eq!(report.triggers, 45);
        }
        SchemaManifestCase::LiveDrift => {
            validate_live_schema(&database)
                .await
                .expect("baseline validates before deliberate drift");
            database
                .sql_call(|connection| {
                    connection
                        .execute_batch("ALTER TABLE accounts ADD COLUMN schema_manifest_drift TEXT")
                })
                .await
                .expect("deliberate column drift applies");
            let error = validate_live_schema(&database)
                .await
                .expect_err("unexpected live column is rejected");
            assert!(
                error
                    .to_string()
                    .contains("unexpected column schema_manifest_drift"),
                "{error}"
            );

            database
                .sql_call(|connection| {
                    connection.execute_batch(
                        "ALTER TABLE accounts DROP COLUMN schema_manifest_drift; \
                         DROP INDEX idx_accounts_enabled",
                    )
                })
                .await
                .expect("deliberate index drift applies");
            let error = validate_live_schema(&database)
                .await
                .expect_err("missing live index is rejected");
            assert!(
                error
                    .to_string()
                    .contains("missing index idx_accounts_enabled"),
                "{error}"
            );

            database
                .sql_call(|connection| {
                    connection.execute_batch(
                        "CREATE OR REPLACE FUNCTION public.eggpool_instance_budget_rules_revision_insert_fn() \
                         RETURNS trigger LANGUAGE plpgsql AS $$ \
                         BEGIN UPDATE policy_state SET revision = revision + 2 WHERE singleton = 1; \
                         RETURN NULL; END; $$",
                    )
                })
                .await
                .expect("deliberate trigger-effect drift applies");
            let error = validate_live_schema(&database)
                .await
                .expect_err("changed trigger effect is rejected");
            assert!(
                error
                    .to_string()
                    .contains("trigger instance_budget_rules_revision_insert effect mismatch"),
                "{error}"
            );
        }
    }
    database.close().await.expect("schema-manifest pool closes");
}

async fn run_postgres_case(test_name: &str, case: SchemaManifestCase) {
    if let Some(mode) = std::env::var_os(CHILD_MODE_ENV) {
        let mode = mode.to_string_lossy();
        let database_name = std::env::var(CHILD_DATABASE_ENV)
            .expect("helper process receives its disposable database name");
        match mode.as_ref() {
            "worker" => {
                create_disposable_database(test_name, &database_name).await;
                run_schema_manifest_case(test_name, case).await;
            }
            "cleanup" => drop_disposable_database(test_name, &database_name).await,
            _ => panic!("unknown schema-manifest helper mode"),
        }
        return;
    }

    let base_url = required_postgres_url();
    let database_name = unique_database_name();
    assert!(safe_database_identifier(&database_name));
    let target_url = url_for_database(&base_url, &database_name);
    let worker = invoke_test_process(
        "postgres_schema_manifest_case_worker",
        test_name,
        "worker",
        &database_name,
        &base_url,
        &target_url,
    );
    // Cleanup runs separately even after a worker panic and FORCE closes
    // target connections left behind by an interrupted test body.
    let cleanup = invoke_test_process(
        "postgres_schema_manifest_case_cleanup",
        test_name,
        "cleanup",
        &database_name,
        &base_url,
        &target_url,
    );
    assert_child_test_passed(cleanup, "cleanup");
    assert_child_test_passed(worker, "worker");
}

fn required_environment_value(name: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("{name} must be set and non-empty; EGGPOOL_TEST_POSTGRES_URL is required for this schema-manifest test")
        })
}

fn required_postgres_url() -> String {
    required_environment_value(POSTGRES_URL_ENV)
}

fn schema_manifest_case_for_test_name(test_name: &str) -> SchemaManifestCase {
    match test_name {
        "postgres_schema_manifest_matches_migrated_baseline" => SchemaManifestCase::Parity,
        "postgres_schema_manifest_detects_live_drift" => SchemaManifestCase::LiveDrift,
        _ => panic!("unknown PostgreSQL schema-manifest parent test name"),
    }
}

async fn run_schema_manifest_helper(expected_mode: &str) {
    let mode = required_environment_value(CHILD_MODE_ENV);
    assert_eq!(
        mode, expected_mode,
        "schema-manifest helper mode matches its test"
    );
    let test_name = required_environment_value(CHILD_TEST_NAME_ENV);
    let case = schema_manifest_case_for_test_name(&test_name);
    required_environment_value(CHILD_DATABASE_ENV);
    required_environment_value(&url_env_name(&test_name, "ADMIN"));
    if expected_mode == "worker" {
        required_environment_value(&url_env_name(&test_name, "DATABASE"));
    }
    run_postgres_case(&test_name, case).await;
}

#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_schema_manifest_case_worker() {
    run_schema_manifest_helper("worker").await;
}

#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_schema_manifest_case_cleanup() {
    run_schema_manifest_helper("cleanup").await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_schema_manifest_matches_migrated_baseline() {
    run_postgres_case(
        "postgres_schema_manifest_matches_migrated_baseline",
        SchemaManifestCase::Parity,
    )
    .await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_schema_manifest_detects_live_drift() {
    run_postgres_case(
        "postgres_schema_manifest_detects_live_drift",
        SchemaManifestCase::LiveDrift,
    )
    .await;
}
