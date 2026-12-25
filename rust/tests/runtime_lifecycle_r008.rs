//! R008 startup recovery and generation-leased maintenance integration.

use std::collections::BTreeMap;

use eggpool::{
    Config,
    db::{Database, DatabaseConfig, MigrationRunner, RetentionCleanupPolicy},
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
};
async fn database() -> Database {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations");
    database
}

#[tokio::test]
async fn startup_recovery_converges_multiple_bounded_passes_without_provider_work() {
    let database = database().await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('fixture', 'https://fixture.invalid', '[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id) VALUES ('fixture-account', 'FIXTURE_KEY', 1, 1.0, 'fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id) VALUES ('fixture-model', 'openai', 'fixture')",
                [],
            )?;
            for _ in 0..501 {
                connection.execute(
                    "INSERT INTO requests (account_id, model_id, status) VALUES (1, 'fixture-model', 'pending')",
                    [],
                )?;
            }
            let request_id = connection.last_insert_rowid();
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('recovery-member', 'Recovery Member', 'recovery member', 'member', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO billing_reservation_splits \
                 (request_id, account_id, plan_microdollars, prepaid_microdollars, \
                  overflow_enabled, state, expires_at) \
                 VALUES (?1, 'recovery-member', 0, 250, 1, 'active', \
                         datetime('now', '+900 seconds'))",
                [request_id],
            )?;
            Ok(())
        })
        .await
        .expect("seed crash leftovers");

    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let report = process.reconcile_startup().await.expect("startup recovery");
    assert!(report.passes >= 2);
    assert_eq!(report.requests_interrupted, 501);
    assert_eq!(report.billing_splits_released, 1);
    assert!(report.converged);
    assert_eq!(process.startup_recovery_report(), Some(report.clone()));
    let recovery_events = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*), MAX(details_json) FROM operational_events WHERE event_type = 'crash_recovery'",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )
        })
        .await
        .expect("startup recovery audit event is queryable");
    assert_eq!(recovery_events.0, 1);
    assert_eq!(
        recovery_events.1,
        r#"{"interrupted_requests":501,"released_reservations":0,"affected_accounts":1}"#
    );
    let active_splits: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM billing_reservation_splits WHERE state = 'active'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("active split count reads");
    assert_eq!(active_splits, 0);

    let second = eggpool::coordinator::CrashReconciler::new(database.clone())
        .reconcile_once()
        .await
        .expect("second recovery pass");
    assert!(second.converged);
    assert_eq!(second.fixed_total(), 0);
    database.close().await.expect("database close");
}

#[tokio::test]
async fn maintenance_capabilities_are_registered_or_explicitly_deferred() {
    let database = database().await;
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let capabilities = process.task_capability_inventory();
    let by_name = capabilities
        .into_iter()
        .map(|capability| (capability.name.clone(), capability))
        .collect::<BTreeMap<_, _>>();

    for name in [
        "catalog_refresh",
        "retention_cleanup",
        "checkpoint",
        "security_events",
    ] {
        assert!(by_name[name].registered, "{name} should be implemented");
    }
    for name in ["metrics_flush", "automatic_backup"] {
        assert!(!by_name[name].registered, "{name} must remain deferred");
        assert!(by_name[name].future_owner.is_some());
        assert!(by_name[name].reason.is_some());
    }
    assert!(by_name["update_checker"].registered);
    assert!(by_name["update_checker"].future_owner.is_none());
    assert!(by_name["billing_delivery"].registered);
    assert!(by_name["billing_delivery"].future_owner.is_none());
    assert_eq!(
        by_name["billing_delivery"].ownership,
        eggpool::task_supervisor::TaskOwnership::ActiveGenerationLeased
    );

    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        Config::default(),
        "r008-initial".to_owned(),
        1,
    )
    .await
    .expect("generation");
    let manager = RuntimeManager::new(candidate.transfer().expect("transfer"));
    process
        .install_initial_tasks(manager.clone(), &Config::default())
        .await
        .expect("initial tasks");
    let names = process
        .task_supervisor()
        .snapshot()
        .into_iter()
        .map(|snapshot| snapshot.name)
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        vec![
            "catalog_refresh",
            "checkpoint",
            "retention_cleanup",
            "security_events",
        ]
    );

    manager.shutdown();
    let report = process.task_supervisor().shutdown().await;
    assert_eq!(report.remaining, 0);
    let _ = manager.active_generation().close().await;
    database.close().await.expect("database close");
}

#[tokio::test]
async fn checkpoint_task_is_single_process_owned_maintenance_loop() {
    let inventory = eggpool::task_supervisor::runtime_task_inventory();
    let checkpoints = inventory
        .iter()
        .filter(|spec| spec.name == "checkpoint")
        .collect::<Vec<_>>();
    assert_eq!(checkpoints.len(), 1, "exactly one checkpoint task exists");
    let checkpoint = checkpoints[0];
    assert_eq!(
        checkpoint.ownership,
        eggpool::task_supervisor::TaskOwnership::Process
    );
    assert!(checkpoint.run_immediately);
    assert!(
        checkpoint.interval_s > 0.0 && checkpoint.interval_s <= 3600.0,
        "checkpoint cadence must stay bounded: {}",
        checkpoint.interval_s
    );
    assert_eq!(checkpoint.callback_kind, "checkpoint");

    let database = database().await;
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let capabilities = process.task_capability_inventory();
    let checkpoint_capability = capabilities
        .iter()
        .find(|capability| capability.name == "checkpoint")
        .expect("checkpoint capability exists");
    assert!(checkpoint_capability.registered);
    assert_eq!(
        checkpoint_capability.ownership,
        eggpool::task_supervisor::TaskOwnership::Process
    );
    database.close().await.expect("database close");
}

#[tokio::test]
async fn retention_cleanup_is_bounded_and_preserves_pending_requests() {
    let database = database().await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('fixture', 'https://fixture.invalid', '[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id) VALUES ('fixture-account', 'FIXTURE_KEY', 1, 1.0, 'fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id) VALUES ('fixture-model', 'openai', 'fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests (account_id, model_id, status, started_at) VALUES (1, 'fixture-model', 'completed', datetime('now', '-100 days'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests (account_id, model_id, status, started_at) VALUES (1, 'fixture-model', 'pending', datetime('now', '-100 days'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO operational_events (event_type, occurred_at) VALUES ('fixture', datetime('now', '-100 days'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("seed historical rows");

    let report = database
        .cleanup_retention(RetentionCleanupPolicy {
            request_days: 30,
            event_days: 30,
            ping_days: 30,
            operational_event_days: 30,
            routing_decision_days: 30,
            rollup_days: 30,
            price_snapshot_days: 30,
            model_info_observation_seconds: 2_592_000,
            max_rows_per_batch: 1,
            max_batches: 1,
            max_tick_duration: std::time::Duration::from_secs(1),
            target_rows_per_tick: 1,
        })
        .await
        .expect("retention cleanup");
    assert!(report.rows_changed > 0);
    assert_eq!(report.batches_completed, 1);
    assert!(report.budget_exhausted);

    let counts = database
        .call(|connection| {
            let completed: i64 = connection.query_row(
                "SELECT COUNT(*) FROM requests WHERE status = 'completed'",
                [],
                |row| row.get(0),
            )?;
            let pending: i64 = connection.query_row(
                "SELECT COUNT(*) FROM requests WHERE status = 'pending'",
                [],
                |row| row.get(0),
            )?;
            Ok((completed, pending))
        })
        .await
        .expect("read cleanup result");
    assert_eq!(counts, (0, 1));
    database.close().await.expect("database close");
}

#[tokio::test]
async fn retention_cleanup_never_wedges_on_request_reservations() {
    // `reservations.request_id` is a foreign key into `requests(id)` with no
    // cascade. Selecting the oldest request ids by age alone can pick a request
    // whose reservations are not all in the same batch, which fails the whole
    // tick and leaves every later retention run wedged.
    let database = database().await;
    database
        .with_transaction(|connection| {
            connection.execute(
                "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('fixture', 'https://fixture.invalid', '[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id) VALUES ('fixture-account', 'FIXTURE_KEY', 1, 1.0, 'fixture')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id) VALUES ('fixture-model', 'openai', 'fixture')",
                [],
            )?;
            for (index, reservation_count) in [(1, 2), (2, 1)] {
                connection.execute(
                    &format!(
                        "INSERT INTO requests (id, account_id, model_id, status, started_at) VALUES ({index}, 1, 'fixture-model', 'completed', datetime('now', '-100 days'))"
                    ),
                    [],
                )?;
                for reservation in 0..reservation_count {
                    connection.execute(
                        &format!(
                            "INSERT INTO reservations (request_id, account_id, model_id, reserved_microdollars, created_at) VALUES ({index}, 1, 'fixture-model', {reservation}, datetime('now', '-100 days'))"
                        ),
                        [],
                    )?;
                }
            }
            Ok(())
        })
        .await
        .expect("seed historical rows with reservations");

    // A single row per batch is the smallest budget that used to select a
    // request whose reservations could not all be removed with it.
    let narrow = database
        .cleanup_retention(RetentionCleanupPolicy {
            request_days: 30,
            event_days: 30,
            ping_days: 30,
            operational_event_days: 30,
            routing_decision_days: 30,
            rollup_days: 30,
            price_snapshot_days: 30,
            model_info_observation_seconds: 2_592_000,
            max_rows_per_batch: 1,
            max_batches: 1,
            max_tick_duration: std::time::Duration::from_secs(1),
            target_rows_per_tick: 1,
        })
        .await
        .expect("bounded retention tick does not fail");
    assert!(narrow.rows_changed > 0);
    assert!(narrow.budget_exhausted);

    // The batch that deleted reservations leaves the request itself for the
    // next tick; a wider tick then clears both requests and their reservations.
    let wide = database
        .cleanup_retention(RetentionCleanupPolicy {
            request_days: 30,
            event_days: 30,
            ping_days: 30,
            operational_event_days: 30,
            routing_decision_days: 30,
            rollup_days: 30,
            price_snapshot_days: 30,
            model_info_observation_seconds: 2_592_000,
            max_rows_per_batch: 500,
            max_batches: 4,
            max_tick_duration: std::time::Duration::from_secs(5),
            target_rows_per_tick: 1_000,
        })
        .await
        .expect("retention cleanup");
    assert!(wide.rows_changed > 0);

    let (requests, reservations) = database
        .call(|connection| {
            let requests: i64 =
                connection.query_row("SELECT COUNT(*) FROM requests", [], |row| row.get(0))?;
            let reservations: i64 =
                connection.query_row("SELECT COUNT(*) FROM reservations", [], |row| row.get(0))?;
            Ok((requests, reservations))
        })
        .await
        .expect("read cleanup result");
    assert_eq!((requests, reservations), (0, 0));
    database.close().await.expect("database close");
}

/// A retention policy with a stated row target and a generous time budget.
fn target_policy(target_rows_per_tick: u64, max_rows_per_batch: u32) -> RetentionCleanupPolicy {
    RetentionCleanupPolicy {
        request_days: 30,
        event_days: 30,
        ping_days: 30,
        operational_event_days: 30,
        routing_decision_days: 30,
        rollup_days: 30,
        price_snapshot_days: 30,
        model_info_observation_seconds: 2_592_000,
        max_rows_per_batch,
        max_batches: 1,
        max_tick_duration: std::time::Duration::from_secs(5),
        target_rows_per_tick,
    }
}

/// Seed the provider, account, and model the request rows refer to.
fn seed_fixtures(
    connection: &mut tokio_rusqlite::rusqlite::Connection,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    connection.execute(
        "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('fixture', 'https://fixture.invalid', '[\"openai\"]')",
        [],
    )?;
    connection.execute(
        "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id) VALUES ('fixture-account', 'FIXTURE_KEY', 1, 1.0, 'fixture')",
        [],
    )?;
    connection.execute(
        "INSERT INTO models (model_id, protocol, provider_id) VALUES ('fixture-model', 'openai', 'fixture')",
        [],
    )?;
    Ok(())
}

/// Seed completed requests that are older than every retention window.
async fn seed_completed_requests(database: &Database, count: usize) {
    database
        .with_transaction(move |connection| {
            seed_fixtures(connection)?;
            for _ in 0..count {
                connection.execute(
                    "INSERT INTO requests (account_id, model_id, status, started_at) VALUES (1, 'fixture-model', 'completed', datetime('now', '-100 days'))",
                    [],
                )?;
            }
            Ok(())
        })
        .await
        .expect("seed historical requests");
}

/// The number of request rows left in the store.
async fn request_count(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row("SELECT COUNT(*) FROM requests", [], |row| row.get(0))
        })
        .await
        .expect("read the request count")
}

#[tokio::test]
async fn retention_retires_the_configured_row_target_and_the_next_tick_continues() {
    let database = database().await;
    seed_completed_requests(&database, 40).await;

    let first = database
        .cleanup_retention(target_policy(25, 10))
        .await
        .expect("first retention tick");
    assert!(
        first.rows_changed >= 25,
        "one tick retires its row target: {first:?}"
    );
    assert!(
        first.target_reached,
        "the tick reached its target: {first:?}"
    );
    assert_eq!(
        request_count(&database).await,
        40 - i64::try_from(first.rows_changed).expect("the deleted count fits")
    );

    let second = database
        .cleanup_retention(target_policy(25, 10))
        .await
        .expect("second retention tick");
    assert!(
        second.rows_changed > 0,
        "the next tick continues where the first stopped: {second:?}"
    );
    assert!(
        !second.target_reached,
        "the target was not reached: {second:?}"
    );
    assert!(second.exhausted, "the eligible set is empty: {second:?}");
    assert_eq!(request_count(&database).await, 0);
    database.close().await.expect("database close");
}

#[tokio::test]
async fn retention_stops_early_when_the_eligible_set_is_exhausted() {
    let database = database().await;
    seed_completed_requests(&database, 3).await;

    let report = database
        .cleanup_retention(target_policy(500, 10))
        .await
        .expect("retention tick");
    assert_eq!(report.rows_changed, 3, "only eligible rows go: {report:?}");
    assert!(
        !report.target_reached,
        "the target was not reached: {report:?}"
    );
    assert!(report.exhausted, "the eligible set is empty: {report:?}");
    assert!(
        !report.budget_exhausted,
        "the tick did not run out of budget: {report:?}"
    );
    database.close().await.expect("database close");
}

#[tokio::test]
async fn retention_never_selects_a_pending_request_an_active_reservation_or_a_consumed_registration()
 {
    let database = database().await;
    database
        .with_transaction(|connection| {
            seed_fixtures(connection)?;
            connection.execute(
                "INSERT INTO requests (account_id, model_id, status, started_at) VALUES (1, 'fixture-model', 'pending', datetime('now', '-100 days'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO requests (id, account_id, model_id, status, started_at) VALUES (99, 1, 'fixture-model', 'completed', datetime('now', '-100 days'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO reservations (request_id, account_id, model_id, reserved_microdollars, created_at) VALUES (99, 1, 'fixture-model', 1, datetime('now', '-100 days'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO pending_registrations (id, username, normalized_username, email, normalized_email, password_hash, created_at, expires_at, consumed_at, consumed_user_id) VALUES ('consumed', 'consumed', 'consumed', 'consumed@example.test', 'consumed@example.test', 'hash', datetime('now', '-100 days'), datetime('now', '-100 days'), datetime('now', '-99 days'), 'member-1')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("seed the never-delete fixtures");

    let report = database
        .cleanup_retention(target_policy(10, 10))
        .await
        .expect("retention tick");
    let survivors = database
        .call(|connection| {
            let pending: i64 = connection.query_row(
                "SELECT COUNT(*) FROM requests WHERE status = 'pending'",
                [],
                |row| row.get(0),
            )?;
            let reserved: i64 =
                connection.query_row("SELECT COUNT(*) FROM requests WHERE id = 99", [], |row| {
                    row.get(0)
                })?;
            let reservations: i64 = connection.query_row(
                "SELECT COUNT(*) FROM reservations WHERE request_id = 99",
                [],
                |row| row.get(0),
            )?;
            let consumed: i64 = connection.query_row(
                "SELECT COUNT(*) FROM pending_registrations WHERE id = 'consumed'",
                [],
                |row| row.get(0),
            )?;
            Ok((pending, reserved, reservations, consumed))
        })
        .await
        .expect("read the survivors");
    assert_eq!(
        survivors,
        (1, 0, 0, 1),
        "a pending request and a consumed registration survive, and a reserved request is retired with its reservation instead of wedging the tick: {report:?}"
    );
    database.close().await.expect("database close");
}

#[tokio::test]
async fn the_retention_projection_reports_the_deleted_count_and_the_oldest_retained_request() {
    let database = database().await;
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        Config::default(),
        "r008-retention".to_owned(),
        1,
    )
    .await
    .expect("generation");
    let manager = RuntimeManager::new(candidate.transfer().expect("transfer"));

    assert!(
        process.diagnostics(&manager).retention.is_none(),
        "no tick has run yet"
    );

    let store = process.retention_status_store();
    eggpool::task_supervisor::run_retention_cleanup(&database, target_policy(50, 10), &store)
        .await
        .expect("retention tick");

    let empty = process
        .diagnostics(&manager)
        .retention
        .expect("the projection is recorded");
    assert_eq!(
        empty.rows_deleted_last_tick, 0,
        "an empty store retires nothing"
    );
    assert!(empty.oldest_retained_request_at.is_none());
    assert!(
        !empty.behind,
        "an empty eligible set is not behind: {empty:?}"
    );

    seed_completed_requests(&database, 20).await;
    eggpool::task_supervisor::run_retention_cleanup(&database, target_policy(10, 10), &store)
        .await
        .expect("retention tick");

    let populated = process
        .diagnostics(&manager)
        .retention
        .expect("the projection is recorded");
    assert_eq!(populated.rows_deleted_last_tick, 10);
    assert!(
        populated.oldest_retained_request_at.is_some(),
        "the oldest retained request is reported: {populated:?}"
    );
    assert!(
        populated.behind,
        "a tick that stopped at its target is behind: {populated:?}"
    );
    manager.shutdown();
    let _ = manager.active_generation().close().await;
    database.close().await.expect("database close");
}

#[tokio::test]
async fn retention_preserves_a_pending_request_that_holds_an_active_reservation() {
    let database = database().await;
    database
        .with_transaction(|connection| {
            seed_fixtures(connection)?;
            connection.execute(
                "INSERT INTO requests (id, account_id, model_id, status, started_at) VALUES (42, 1, 'fixture-model', 'pending', datetime('now', '-100 days'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO reservations (request_id, account_id, model_id, reserved_microdollars, created_at) VALUES (42, 1, 'fixture-model', 1, datetime('now', '-100 days'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("seed the pending request that holds an active reservation");

    let report = database
        .cleanup_retention(target_policy(10, 10))
        .await
        .expect("retention tick");
    let survivors = database
        .call(|connection| {
            let request: i64 =
                connection.query_row("SELECT COUNT(*) FROM requests WHERE id = 42", [], |row| {
                    row.get(0)
                })?;
            let reservation: i64 = connection.query_row(
                "SELECT COUNT(*) FROM reservations WHERE request_id = 42",
                [],
                |row| row.get(0),
            )?;
            Ok((request, reservation))
        })
        .await
        .expect("read the survivors");
    assert_eq!(
        survivors,
        (1, 1),
        "a pending request and the active reservation it holds both survive a tick: {report:?}"
    );
    database.close().await.expect("database close");
}
