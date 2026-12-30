//! PostgreSQL migration integration coverage (enabled when the postgres feature is built).

use eggpool::db::{DatabaseError, MigrationRunner};

#[test]
fn embedded_postgres_checksums_reject_corrupted_migration_copy() {
    MigrationRunner::validate_embedded_postgres_checksums()
        .expect("embedded PostgreSQL migration checksums match");

    let mut corrupted = *MigrationRunner::postgres_migrations()
        .first()
        .expect("the PostgreSQL baseline is embedded");
    corrupted.sql = "SELECT 'corrupted migration';";
    let error = MigrationRunner::validate_checksums(&[corrupted])
        .expect_err("a modified copy of an embedded migration fails checksum validation");
    assert!(
        matches!(error, DatabaseError::MigrationChecksumMismatch { .. }),
        "expected a typed checksum mismatch, got {error:?}"
    );
}

#[cfg(feature = "postgres")]
use std::{
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(feature = "postgres")]
use eggpool::{
    config::DatabaseBackend,
    db::{Database, DatabaseConfig},
};

#[cfg(feature = "postgres")]
const POSTGRES_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
#[cfg(feature = "postgres")]
const CHILD_MODE_ENV: &str = "EGGPOOL_POSTGRES_MIGRATIONS_CHILD_MODE";
#[cfg(feature = "postgres")]
const CHILD_DATABASE_ENV: &str = "EGGPOOL_POSTGRES_MIGRATIONS_DATABASE";
#[cfg(feature = "postgres")]
const CHILD_TEST_NAME_ENV: &str = "EGGPOOL_POSTGRES_MIGRATIONS_TEST_NAME";
#[cfg(feature = "postgres")]
static NEXT_DATABASE_ID: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "postgres")]
#[derive(Clone, Copy)]
enum MigrationCase {
    EmptyToHead,
    ExistingV87Upgrade,
    VersionAhead,
    ConcurrentMigrators,
    Rollback,
    CoordinationRollback,
    LedgerNameMismatch,
}

#[cfg(feature = "postgres")]
impl MigrationCase {
    fn connection_suffixes(self) -> &'static [&'static str] {
        match self {
            Self::ConcurrentMigrators => &["MIGRATOR_A", "MIGRATOR_B"],
            _ => &["DATABASE"],
        }
    }
}

#[cfg(feature = "postgres")]
fn url_env_name(test_name: &str, suffix: &str) -> String {
    format!(
        "EGGPOOL_TEST_POSTGRES_URL_{}_{}",
        test_name.to_ascii_uppercase(),
        suffix
    )
}

#[cfg(feature = "postgres")]
fn postgres_config(url_env: String) -> DatabaseConfig {
    DatabaseConfig {
        backend: DatabaseBackend::Postgres,
        url_env: Some(url_env),
        pool_max_connections: 8,
        ..DatabaseConfig::default()
    }
}

#[cfg(feature = "postgres")]
async fn open_postgres(test_name: &str, suffix: &str) -> Database {
    Database::open(postgres_config(url_env_name(test_name, suffix)))
        .await
        .expect("isolated PostgreSQL database opens")
}

#[cfg(feature = "postgres")]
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

#[cfg(feature = "postgres")]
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

#[cfg(feature = "postgres")]
fn safe_database_identifier(database_name: &str) -> bool {
    !database_name.is_empty()
        && database_name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[cfg(feature = "postgres")]
fn unique_database_name() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos();
    let sequence = NEXT_DATABASE_ID.fetch_add(1, Ordering::Relaxed);
    format!(
        "eggpool_migration_{}_{}_{}",
        std::process::id(),
        timestamp,
        sequence
    )
}

#[cfg(feature = "postgres")]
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

#[cfg(feature = "postgres")]
fn invoke_test_process(
    helper_test_name: &str,
    test_name: &str,
    mode: &str,
    database_name: &str,
    base_url: &str,
    target_url: &str,
    case: MigrationCase,
) -> Output {
    let mut command = Command::new(std::env::current_exe().expect("test executable path"));
    command
        .args(["--ignored", "--exact", helper_test_name, "--nocapture"])
        .env(CHILD_MODE_ENV, mode)
        .env(CHILD_DATABASE_ENV, database_name)
        .env(CHILD_TEST_NAME_ENV, test_name)
        .env(url_env_name(test_name, "ADMIN"), base_url);
    for suffix in case.connection_suffixes() {
        command.env(url_env_name(test_name, suffix), target_url);
    }
    command
        .output()
        .expect("migration test helper process starts")
}

#[cfg(feature = "postgres")]
fn assert_child_test_passed(output: Output, mode: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "PostgreSQL {mode} helper must run exactly one test and pass; stdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

#[cfg(feature = "postgres")]
async fn run_postgres_case(test_name: &str, case: MigrationCase) {
    if let Some(mode) = std::env::var_os(CHILD_MODE_ENV) {
        let mode = mode.to_string_lossy();
        let database_name = std::env::var(CHILD_DATABASE_ENV)
            .expect("helper process receives its disposable database name");
        match mode.as_ref() {
            "worker" => {
                create_disposable_database(test_name, &database_name).await;
                run_migration_case(test_name, case).await;
            }
            "cleanup" => drop_disposable_database(test_name, &database_name).await,
            _ => panic!("unknown PostgreSQL test helper mode"),
        }
        return;
    }

    let base_url = required_postgres_url();
    let database_name = unique_database_name();
    let target_url = url_for_database(&base_url, &database_name);
    let worker = invoke_test_process(
        "postgres_migrations_case_worker",
        test_name,
        "worker",
        &database_name,
        &base_url,
        &target_url,
        case,
    );
    // Cleanup runs in a separate process even if the test body panics, and
    // FORCE also closes any target pool connections left by that failure.
    let cleanup = invoke_test_process(
        "postgres_migrations_case_cleanup",
        test_name,
        "cleanup",
        &database_name,
        &base_url,
        &target_url,
        case,
    );
    assert_child_test_passed(cleanup, "cleanup");
    assert_child_test_passed(worker, "worker");
}

#[cfg(feature = "postgres")]
fn required_environment_value(name: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("{name} must be set and non-empty; EGGPOOL_TEST_POSTGRES_URL is required for this PostgreSQL test")
        })
}

#[cfg(feature = "postgres")]
fn required_postgres_url() -> String {
    required_environment_value(POSTGRES_URL_ENV)
}

#[cfg(feature = "postgres")]
fn migration_case_for_test_name(test_name: &str) -> MigrationCase {
    match test_name {
        "postgres_empty_to_head_migrates_once_then_noops" => MigrationCase::EmptyToHead,
        "postgres_existing_v87_upgrades_through_v92" => MigrationCase::ExistingV87Upgrade,
        "postgres_version_ahead_is_refused" => MigrationCase::VersionAhead,
        "postgres_concurrent_migrators_serialize" => MigrationCase::ConcurrentMigrators,
        "postgres_baseline_failure_rolls_back" => MigrationCase::Rollback,
        "postgres_coordination_failure_rolls_back_v88_only" => MigrationCase::CoordinationRollback,
        "postgres_ledger_name_mismatch_is_refused" => MigrationCase::LedgerNameMismatch,
        _ => panic!("unknown PostgreSQL migration parent test name"),
    }
}

#[cfg(feature = "postgres")]
async fn run_migration_helper(expected_mode: &str) {
    let mode = required_environment_value(CHILD_MODE_ENV);
    assert_eq!(
        mode, expected_mode,
        "migration helper mode matches its test"
    );
    let test_name = required_environment_value(CHILD_TEST_NAME_ENV);
    let case = migration_case_for_test_name(&test_name);
    required_environment_value(CHILD_DATABASE_ENV);
    required_environment_value(&url_env_name(&test_name, "ADMIN"));
    if expected_mode == "worker" {
        for suffix in case.connection_suffixes() {
            required_environment_value(&url_env_name(&test_name, suffix));
        }
    }
    run_postgres_case(&test_name, case).await;
}

#[cfg(feature = "postgres")]
#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_migrations_case_worker() {
    run_migration_helper("worker").await;
}

#[cfg(feature = "postgres")]
#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_migrations_case_cleanup() {
    run_migration_helper("cleanup").await;
}

#[cfg(feature = "postgres")]
async fn scalar_i64(database: &Database, statement: &'static str) -> i64 {
    database
        .sql_call(move |connection| connection.query_row(statement, (), |row| row.get::<_, i64>(0)))
        .await
        .expect("PostgreSQL scalar query succeeds")
}

#[cfg(feature = "postgres")]
async fn scalar_bool(database: &Database, statement: &'static str) -> bool {
    database
        .sql_call(move |connection| {
            connection.query_row(statement, (), |row| row.get::<_, bool>(0))
        })
        .await
        .expect("PostgreSQL boolean query succeeds")
}

#[cfg(feature = "postgres")]
async fn assert_postgres_migration_ledger_rows(database: &Database) {
    assert_eq!(
        scalar_i64(database, "SELECT COUNT(*)::bigint FROM _migrations").await,
        6,
        "all six PostgreSQL migrations are recorded exactly once"
    );
    assert_eq!(
        scalar_i64(database, "SELECT MIN(version) FROM _migrations").await,
        87
    );
    assert_eq!(
        scalar_i64(database, "SELECT MAX(version) FROM _migrations").await,
        92
    );
}

#[cfg(feature = "postgres")]
async fn assert_baseline_objects(database: &Database) {
    assert!(
        scalar_bool(
            database,
            "SELECT to_regclass('public.accounts') IS NOT NULL"
        )
        .await,
        "the baseline accounts table exists"
    );
    assert!(
        scalar_bool(
            database,
            "SELECT to_regprocedure('public.datetime(text)') IS NOT NULL"
        )
        .await,
        "the baseline compatibility function exists"
    );
    assert!(
        scalar_bool(
            database,
            "SELECT EXISTS (SELECT 1 FROM pg_trigger WHERE tgname = 'public_site_state_revision_update' AND NOT tgisinternal)"
        )
        .await,
        "the baseline revision trigger exists"
    );
}

#[cfg(feature = "postgres")]
async fn assert_coordination_objects(database: &Database) {
    for table in ["coordination_buckets", "coordination_visibility"] {
        assert!(
            scalar_bool(
                database,
                match table {
                    "coordination_buckets" =>
                        "SELECT to_regclass('public.coordination_buckets') IS NOT NULL",
                    _ => "SELECT to_regclass('public.coordination_visibility') IS NOT NULL",
                }
            )
            .await,
            "coordination table exists after v88"
        );
    }
}

#[cfg(feature = "postgres")]
async fn assert_security_event_payment_codes(database: &Database) {
    assert!(
        scalar_bool(
            database,
            "SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'security_events_chk_1' AND pg_get_constraintdef(oid) LIKE '%''payment_grant_rejected''%')"
        )
        .await,
        "the v89 event_code constraint accepts payment_grant_rejected"
    );
    assert!(
        scalar_bool(
            database,
            "SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'security_events_chk_4' AND pg_get_constraintdef(oid) LIKE '%''operator_service''%')"
        )
        .await,
        "the v89 principal_kind constraint accepts operator_service"
    );
}

#[cfg(feature = "postgres")]
async fn assert_capacity_policy_objects(database: &Database) {
    assert!(
        scalar_bool(
            database,
            "SELECT to_regclass('public.capacity_policy') IS NOT NULL"
        )
        .await,
        "the v91 capacity_policy table exists"
    );
    assert!(
        scalar_bool(
            database,
            "SELECT EXISTS (SELECT 1 FROM pg_indexes WHERE schemaname = 'public' AND indexname = 'capacity_policy_key')"
        )
        .await,
        "the v91 capacity_policy unique key index exists"
    );
    for trigger in [
        "capacity_policy_revision_insert",
        "capacity_policy_revision_update",
        "capacity_policy_revision_delete",
    ] {
        assert!(
            scalar_bool(
                database,
                match trigger {
                    "capacity_policy_revision_insert" => "SELECT EXISTS (SELECT 1 FROM pg_trigger WHERE tgname = 'capacity_policy_revision_insert' AND NOT tgisinternal)",
                    "capacity_policy_revision_update" => "SELECT EXISTS (SELECT 1 FROM pg_trigger WHERE tgname = 'capacity_policy_revision_update' AND NOT tgisinternal)",
                    _ => "SELECT EXISTS (SELECT 1 FROM pg_trigger WHERE tgname = 'capacity_policy_revision_delete' AND NOT tgisinternal)",
                }
            )
            .await,
            "the v91 capacity policy revision trigger exists"
        );
    }
}

#[cfg(feature = "postgres")]
async fn assert_billing_diagnostic_objects(database: &Database) {
    for table in [
        "billing_diagnostic_refresh",
        "billing_diagnostic_progress",
        "billing_diagnostic_findings",
        "billing_diagnostic_snapshot",
    ] {
        assert!(
            scalar_bool(
                database,
                match table {
                    "billing_diagnostic_refresh" =>
                        "SELECT to_regclass('public.billing_diagnostic_refresh') IS NOT NULL",
                    "billing_diagnostic_progress" =>
                        "SELECT to_regclass('public.billing_diagnostic_progress') IS NOT NULL",
                    "billing_diagnostic_findings" =>
                        "SELECT to_regclass('public.billing_diagnostic_findings') IS NOT NULL",
                    _ => "SELECT to_regclass('public.billing_diagnostic_snapshot') IS NOT NULL",
                }
            )
            .await,
            "the v92 diagnostic table exists"
        );
    }
    assert!(
        scalar_bool(
            database,
            "SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'billing_diagnostic_progress_chk_10')"
        )
        .await,
        "the v92 diagnostic progress vocabulary check exists"
    );
}

#[cfg(feature = "postgres")]
async fn run_migration_case(test_name: &str, case: MigrationCase) {
    match case {
        MigrationCase::EmptyToHead => {
            let database = open_postgres(test_name, "DATABASE").await;
            let first = MigrationRunner::new(&database)
                .run()
                .await
                .expect("empty PostgreSQL database migrates to head");
            assert_eq!(first.applied_this_run, vec![87, 88, 89, 90, 91, 92]);
            assert_eq!(first.applied_versions, vec![87, 88, 89, 90, 91, 92]);
            assert_postgres_migration_ledger_rows(&database).await;
            assert_baseline_objects(&database).await;
            assert_coordination_objects(&database).await;
            assert_security_event_payment_codes(&database).await;
            assert_capacity_policy_objects(&database).await;
            assert_billing_diagnostic_objects(&database).await;

            let second = MigrationRunner::new(&database)
                .run()
                .await
                .expect("a second migration run succeeds");
            assert!(second.applied_this_run.is_empty());
            assert_eq!(second.applied_versions, vec![87, 88, 89, 90, 91, 92]);
            assert_postgres_migration_ledger_rows(&database).await;
            database.close().await.expect("migration pool closes");
        }
        MigrationCase::ExistingV87Upgrade => {
            let database = open_postgres(test_name, "DATABASE").await;
            let baseline = *MigrationRunner::postgres_migrations()
                .first()
                .expect("the embedded baseline is present");
            assert_eq!(baseline.version, 87);
            database
                .sql_call(move |connection| connection.execute_batch(baseline.sql))
                .await
                .expect("the v87 baseline SQL is applied directly");
            let baseline_name = baseline.name;
            let baseline_version = baseline.version;
            let ledger = format!(
                "INSERT INTO _migrations (version, name, applied_at) VALUES ({baseline_version}, '{baseline_name}', CURRENT_TIMESTAMP)"
            );
            database
                .sql_call(move |connection| connection.execute_batch(&ledger))
                .await
                .expect("the embedded v87 name is recorded in the ledger");

            let upgrade = MigrationRunner::new(&database)
                .run()
                .await
                .expect("an existing v87 database upgrades");
            assert_eq!(upgrade.applied_this_run, vec![88, 89, 90, 91, 92]);
            assert_eq!(upgrade.applied_versions, vec![87, 88, 89, 90, 91, 92]);
            assert_postgres_migration_ledger_rows(&database).await;
            assert_baseline_objects(&database).await;
            assert_coordination_objects(&database).await;
            assert_security_event_payment_codes(&database).await;
            assert_capacity_policy_objects(&database).await;
            assert_billing_diagnostic_objects(&database).await;
            database.close().await.expect("migration pool closes");
        }
        MigrationCase::VersionAhead => {
            let database = open_postgres(test_name, "DATABASE").await;
            MigrationRunner::new(&database)
                .run()
                .await
                .expect("known migrations apply before version-ahead fixture");
            database
                .sql_call(|connection| {
                    connection.execute_batch(
                        "INSERT INTO _migrations (version, name, applied_at) VALUES (93, 'future_migration', 'test')",
                    )
                })
                .await
                .expect("future ledger marker is inserted");

            let error = MigrationRunner::new(&database)
                .run()
                .await
                .expect_err("a binary refuses a database newer than its migration head");
            assert!(
                matches!(error, DatabaseError::UnknownMigration { version: 93 }),
                "expected typed unknown migration refusal, got {error:?}"
            );
            database.close().await.expect("migration pool closes");
        }
        MigrationCase::ConcurrentMigrators => {
            let first_database = open_postgres(test_name, "MIGRATOR_A").await;
            let second_database = open_postgres(test_name, "MIGRATOR_B").await;
            let first_runner = MigrationRunner::new(&first_database);
            let second_runner = MigrationRunner::new(&second_database);
            let (first_result, second_result) =
                tokio::join!(first_runner.run(), second_runner.run());
            let first = first_result.expect("first concurrent migrator completes");
            let second = second_result.expect("second concurrent migrator completes");
            assert_eq!(first.applied_versions, vec![87, 88, 89, 90, 91, 92]);
            assert_eq!(second.applied_versions, vec![87, 88, 89, 90, 91, 92]);
            assert_ne!(
                first.applied_this_run.is_empty(),
                second.applied_this_run.is_empty(),
                "exactly one migrator applies all migrations"
            );
            assert!(
                (first.applied_this_run == vec![87, 88, 89, 90, 91, 92]
                    && second.applied_this_run.is_empty())
                    || (second.applied_this_run == vec![87, 88, 89, 90, 91, 92]
                        && first.applied_this_run.is_empty()),
                "one migrator applies v87 through v92 and the other reports no new migration"
            );
            assert_postgres_migration_ledger_rows(&first_database).await;
            assert_baseline_objects(&first_database).await;
            assert_coordination_objects(&first_database).await;
            assert_security_event_payment_codes(&first_database).await;
            assert_capacity_policy_objects(&first_database).await;
            assert_billing_diagnostic_objects(&first_database).await;
            first_database
                .close()
                .await
                .expect("first migrator pool closes");
            second_database
                .close()
                .await
                .expect("second migrator pool closes");
        }
        MigrationCase::Rollback => {
            let database = open_postgres(test_name, "DATABASE").await;
            database
                .sql_call(|connection| {
                    connection.execute_batch("CREATE TABLE accounts (id text PRIMARY KEY)")
                })
                .await
                .expect("conflicting baseline table is pre-created");

            let error = MigrationRunner::new(&database)
                .run()
                .await
                .expect_err("the conflicting baseline table makes migration fail");
            assert!(
                matches!(error, DatabaseError::MigrationFailed { .. }),
                "the baseline failure is returned through the migration error boundary: {error:?}"
            );
            assert!(
                scalar_bool(
                    &database,
                    "SELECT to_regclass('public._migrations') IS NULL"
                )
                .await,
                "the ledger table is rolled back with the baseline"
            );
            assert_eq!(
                scalar_i64(
                    &database,
                    "SELECT COUNT(*)::bigint FROM pg_tables WHERE schemaname = 'public'"
                )
                .await,
                1,
                "only the intentionally pre-created accounts table remains"
            );
            assert!(
                scalar_bool(
                    &database,
                    "SELECT to_regclass('public.accounts') IS NOT NULL"
                )
                .await,
                "the intentionally pre-created table remains"
            );
            database.close().await.expect("migration pool closes");
        }
        MigrationCase::CoordinationRollback => {
            let database = open_postgres(test_name, "DATABASE").await;
            database
                .sql_call(|connection| {
                    connection.execute_batch("CREATE TABLE coordination_buckets (sentinel integer)")
                })
                .await
                .expect("conflicting v88 coordination table is pre-created");

            let error = MigrationRunner::new(&database)
                .run()
                .await
                .expect_err("a failing v88 migration is rolled back independently");
            assert!(
                matches!(error, DatabaseError::MigrationFailed { .. }),
                "the v88 failure is returned through the migration error boundary: {error:?}"
            );
            assert_eq!(
                scalar_i64(&database, "SELECT COUNT(*)::bigint FROM _migrations").await,
                1,
                "the already committed v87 ledger row remains"
            );
            assert_eq!(
                scalar_i64(&database, "SELECT MAX(version) FROM _migrations").await,
                87
            );
            assert!(
                scalar_bool(
                    &database,
                    "SELECT to_regclass('public.accounts') IS NOT NULL"
                )
                .await,
                "the committed baseline remains"
            );
            assert!(
                scalar_bool(
                    &database,
                    "SELECT to_regclass('public.coordination_visibility') IS NULL"
                )
                .await,
                "the failed v88 migration leaves no partial coordination table"
            );
            database.close().await.expect("migration pool closes");
        }
        MigrationCase::LedgerNameMismatch => {
            let database = open_postgres(test_name, "DATABASE").await;
            MigrationRunner::new(&database)
                .run()
                .await
                .expect("known migrations apply before name-mismatch fixture");
            database
                .sql_call(|connection| {
                    connection.execute_batch(
                        "UPDATE _migrations SET name = 'wrong_baseline_name' WHERE version = 87",
                    )
                })
                .await
                .expect("ledger name is deliberately corrupted");

            let error = MigrationRunner::new(&database)
                .run()
                .await
                .expect_err("a mismatched ledger name is refused");
            assert!(
                matches!(
                    error,
                    DatabaseError::MigrationNameMismatch { version: 87, .. }
                ),
                "expected typed migration-name refusal, got {error:?}"
            );
            database.close().await.expect("migration pool closes");
        }
    }
}

#[cfg(feature = "postgres")]
macro_rules! postgres_migration_test {
    ($name:ident, $case:ident) => {
        #[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
        #[tokio::test(flavor = "current_thread")]
        async fn $name() {
            run_postgres_case(stringify!($name), MigrationCase::$case).await;
        }
    };
}

#[cfg(feature = "postgres")]
postgres_migration_test!(postgres_empty_to_head_migrates_once_then_noops, EmptyToHead);
#[cfg(feature = "postgres")]
postgres_migration_test!(
    postgres_existing_v87_upgrades_through_v92,
    ExistingV87Upgrade
);
#[cfg(feature = "postgres")]
postgres_migration_test!(postgres_version_ahead_is_refused, VersionAhead);
#[cfg(feature = "postgres")]
postgres_migration_test!(postgres_concurrent_migrators_serialize, ConcurrentMigrators);
#[cfg(feature = "postgres")]
postgres_migration_test!(postgres_baseline_failure_rolls_back, Rollback);
#[cfg(feature = "postgres")]
postgres_migration_test!(
    postgres_coordination_failure_rolls_back_v88_only,
    CoordinationRollback
);
#[cfg(feature = "postgres")]
postgres_migration_test!(postgres_ledger_name_mismatch_is_refused, LedgerNameMismatch);
