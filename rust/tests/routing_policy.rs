//! Routing policy store and snapshot behavior (M001).

use std::{
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use eggpool::{
    coordinator::EndpointError,
    db::{
        Database, DatabaseConfig, MigrationRunner,
        routing_policy::{ExposureMode, MetadataOverride},
    },
    routing_policy::{RoutingPolicyError, RoutingPolicyService},
};

fn temporary_database_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock is after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "eggpool-routing-policy-{label}-{}-{nanos}.sqlite3",
        std::process::id()
    ))
}

async fn migrated_database(label: &str) -> (Database, PathBuf) {
    let path = temporary_database_path(label);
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
    (database, path)
}

#[tokio::test(flavor = "current_thread")]
async fn empty_policy_is_the_configuration_baseline() {
    let (database, path) = migrated_database("empty").await;
    let service = RoutingPolicyService::new(database.clone());
    let snapshot = service.snapshot().await.expect("snapshot loads");
    assert_eq!(snapshot.revision(), 1);
    assert_eq!(snapshot.exposure_mode(), ExposureMode::Consolidated);
    assert!(snapshot.model_enabled("any-provider", "any-model"));
    assert!(snapshot.metadata_override("any-model", None).is_none());
    assert!(snapshot.model_policy_rows().is_empty());
    assert!(snapshot.metadata_rows().is_empty());
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn mutations_advance_the_revision_and_are_audited() {
    let (database, path) = migrated_database("mutations").await;
    let service = RoutingPolicyService::new(database.clone());

    service
        .set_model_policy("provider-a", "model-a", false, "admin-1")
        .await
        .expect("disable saves");
    let snapshot = service.snapshot().await.expect("snapshot loads");
    assert_eq!(snapshot.revision(), 2, "one trigger bump per mutation");
    assert!(!snapshot.model_enabled("provider-a", "model-a"));
    assert!(
        snapshot.model_enabled("provider-a", "model-b"),
        "an unlisted model still inherits"
    );

    service
        .set_exposure_mode(ExposureMode::Separate, "admin-1")
        .await
        .expect("mode saves");
    let snapshot = service.snapshot().await.expect("snapshot reloads");
    assert_eq!(snapshot.exposure_mode(), ExposureMode::Separate);
    assert_eq!(snapshot.revision(), 3);

    let audit = service.recent_audit(50).await.expect("audit loads");
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0].action, "set_exposure_mode");
    assert_eq!(audit[1].action, "disable_provider_model");
    assert_eq!(audit[1].target_id, "model-a");
    assert_eq!(audit[1].detail.as_deref(), Some("provider-a"));
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn metadata_scope_prefers_provider_then_global_and_reverts() {
    let (database, path) = migrated_database("metadata").await;
    let service = RoutingPolicyService::new(database.clone());
    let global = MetadataOverride {
        display_name: Some("Global name".into()),
        context_tokens: Some(1000),
        input_tokens: None,
        output_tokens: Some(200),
    };
    let scoped = MetadataOverride {
        display_name: Some("Provider name".into()),
        context_tokens: Some(2000),
        input_tokens: Some(1500),
        output_tokens: None,
    };
    service
        .set_metadata("model-a", None, &global, "admin-1")
        .await
        .expect("global metadata saves");
    service
        .set_metadata("model-a", Some("provider-a"), &scoped, "admin-1")
        .await
        .expect("provider metadata saves");

    let snapshot = service.snapshot().await.expect("snapshot loads");
    assert_eq!(
        snapshot
            .metadata_override("model-a", Some("provider-a"))
            .and_then(|overlay| overlay.display_name.as_deref()),
        Some("Provider name")
    );
    assert_eq!(
        snapshot
            .metadata_override("model-a", Some("provider-b"))
            .and_then(|overlay| overlay.display_name.as_deref()),
        Some("Global name"),
        "an unrelated provider falls back to the global scope"
    );
    assert_eq!(snapshot.metadata_rows().len(), 2);

    assert!(
        service
            .remove_metadata("model-a", Some("provider-a"), "admin-1")
            .await
            .expect("provider metadata reverts")
    );
    let snapshot = service.snapshot().await.expect("snapshot reloads");
    assert_eq!(
        snapshot
            .metadata_override("model-a", Some("provider-a"))
            .and_then(|overlay| overlay.display_name.as_deref()),
        Some("Global name"),
        "revert restores the inherited scope"
    );
    assert!(
        !service
            .remove_metadata("model-a", Some("provider-a"), "admin-1")
            .await
            .expect("a missing row is a no-op"),
        "deleting an absent row reports no change"
    );
    let audit = service.recent_audit(50).await.expect("audit loads");
    assert_eq!(audit.len(), 3, "the no-op delete writes no audit row");
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn input_validation_rejects_before_writing() {
    let (database, path) = migrated_database("validation").await;
    let service = RoutingPolicyService::new(database.clone());
    assert!(
        service
            .set_model_policy("", "model-a", false, "admin-1")
            .await
            .is_err()
    );
    assert!(
        service
            .set_model_policy("provider-a", "", false, "admin-1")
            .await
            .is_err()
    );
    assert!(
        service
            .set_model_policy("provider-a", "model-a", false, " ")
            .await
            .is_err()
    );
    assert!(
        service
            .set_metadata(
                "model-a",
                None,
                &MetadataOverride {
                    context_tokens: Some(0),
                    ..MetadataOverride::default()
                },
                "admin-1",
            )
            .await
            .is_err()
    );
    let snapshot = service.snapshot().await.expect("snapshot loads");
    assert_eq!(
        snapshot.revision(),
        1,
        "no rejected write bumped the revision"
    );
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn direct_row_writes_bump_the_revision_through_triggers() {
    let (database, path) = migrated_database("triggers").await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO provider_model_policy(provider_id, model_id, enabled) \
                 VALUES ('provider-a', 'model-a', 0)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("direct insert succeeds");
    let snapshot = RoutingPolicyService::new(database.clone())
        .snapshot()
        .await
        .expect("snapshot loads");
    assert_eq!(snapshot.revision(), 2);
    assert!(!snapshot.model_enabled("provider-a", "model-a"));
    let _ = std::fs::remove_file(path);
}
#[tokio::test(flavor = "current_thread")]
async fn policy_persists_for_a_new_service_over_the_same_database() {
    let (database, path) = migrated_database("restart").await;
    {
        let service = RoutingPolicyService::new(database.clone());
        service
            .set_model_policy("provider-a", "model-a", false, "admin-1")
            .await
            .expect("disable saves");
        service
            .set_metadata(
                "model-a",
                None,
                &MetadataOverride {
                    display_name: Some("Persisted".into()),
                    ..MetadataOverride::default()
                },
                "admin-1",
            )
            .await
            .expect("metadata saves");
    }
    let snapshot = RoutingPolicyService::new(database.clone())
        .snapshot()
        .await
        .expect("a fresh service reads the persisted rows");
    assert!(!snapshot.model_enabled("provider-a", "model-a"));
    assert_eq!(
        snapshot
            .metadata_override("model-a", None)
            .and_then(|overlay| overlay.display_name.as_deref()),
        Some("Persisted")
    );
    let _ = std::fs::remove_file(path);
}

async fn revision(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row(
                "SELECT revision FROM routing_policy_state WHERE singleton = 1",
                [],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("the revision reads")
}

#[tokio::test(flavor = "current_thread")]
async fn triggers_advance_the_revision_on_insert_update_and_delete() {
    let (database, path) = migrated_database("trigger-matrix").await;
    assert_eq!(revision(&database).await, 1);

    let statements = [
        (
            "provider_model_policy",
            "INSERT INTO provider_model_policy(provider_id, model_id, enabled) \
             VALUES ('provider-a', 'model-a', 0)",
            "UPDATE provider_model_policy SET enabled = 0 \
             WHERE provider_id = 'provider-a' AND model_id = 'model-a'",
            "DELETE FROM provider_model_policy \
             WHERE provider_id = 'provider-a' AND model_id = 'model-a'",
        ),
        (
            "model_metadata_override",
            "INSERT INTO model_metadata_override(model_id, provider_id, context_tokens) \
             VALUES ('model-a', 'provider-a', 1000)",
            "UPDATE model_metadata_override SET context_tokens = 1000 \
             WHERE model_id = 'model-a'",
            "DELETE FROM model_metadata_override WHERE model_id = 'model-a'",
        ),
    ];
    for (table, insert, update, delete) in statements {
        let (insert, update, delete) = (insert.to_owned(), update.to_owned(), delete.to_owned());
        let mut expected = revision(&database).await;
        database
            .call(move |connection| connection.execute(insert.as_str(), []))
            .await
            .expect("direct insert succeeds");
        expected += 1;
        assert_eq!(
            revision(&database).await,
            expected,
            "{table}: a direct insert advances the revision once"
        );
        database
            .call(move |connection| connection.execute(update.as_str(), []))
            .await
            .expect("direct update succeeds");
        expected += 1;
        assert_eq!(
            revision(&database).await,
            expected,
            "{table}: an unchanged-value update still advances exactly once"
        );
        database
            .call(move |connection| connection.execute(delete.as_str(), []))
            .await
            .expect("direct delete succeeds");
        expected += 1;
        assert_eq!(
            revision(&database).await,
            expected,
            "{table}: a direct delete advances the revision once"
        );
    }

    // The singleton mode update is a manual bump, not a trigger.
    let before_mode = revision(&database).await;
    RoutingPolicyService::new(database.clone())
        .set_exposure_mode(ExposureMode::Separate, "admin-1")
        .await
        .expect("mode saves");
    assert_eq!(
        revision(&database).await,
        before_mode + 1,
        "a mode save advances the revision exactly once"
    );
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn a_failed_audit_rolls_back_the_policy_row_and_the_revision() {
    let (database, path) = migrated_database("rollback").await;
    // The audit action CHECK bounds the column at 64 characters, so this
    // insert fails inside the mutation transaction.
    let oversized_action = "x".repeat(65);
    let result = database
        .sql_transaction_by_name("routing_policy.set_model_policy", move |connection| {
            eggpool::db::routing_policy::upsert_model_policy(
                connection,
                "provider-a",
                "model-a",
                false,
                "admin-1",
            )?;
            eggpool::db::routing_policy::insert_audit(
                connection,
                "admin-1",
                &oversized_action,
                "provider_model",
                "model-a",
                Some("provider-a"),
            )?;
            Ok(())
        })
        .await;
    assert!(
        result.is_err(),
        "the audit constraint refuses the mutation, so the handler sees an error"
    );

    let snapshot = RoutingPolicyService::new(database.clone())
        .snapshot()
        .await
        .expect("snapshot loads");
    assert_eq!(
        snapshot.revision(),
        1,
        "a rolled-back mutation does not advance the revision"
    );
    assert!(
        snapshot.model_policy_rows().is_empty(),
        "the policy row rolled back with the audit row"
    );
    let audit = RoutingPolicyService::new(database.clone())
        .recent_audit(10)
        .await
        .expect("audit loads");
    assert!(audit.is_empty(), "no partial audit row survives");
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn repeated_snapshot_without_a_mutation_returns_the_same_arc() {
    let (database, path) = migrated_database("same-arc").await;
    let service = RoutingPolicyService::new(database.clone());
    let first = service.snapshot().await.expect("snapshot loads");
    let second = service.snapshot().await.expect("snapshot reloads");
    assert!(
        Arc::ptr_eq(&first, &second),
        "a matching revision reuses the cached snapshot instead of rebuilding"
    );

    service
        .set_model_policy("provider-a", "model-a", false, "admin-1")
        .await
        .expect("disable saves");
    let third = service.snapshot().await.expect("snapshot rebuilds");
    assert!(
        !Arc::ptr_eq(&second, &third),
        "a mutation publishes a new immutable snapshot"
    );
    assert_eq!(third.revision(), 2);
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn an_unmigrated_database_reports_unavailable_and_maps_to_503() {
    let path = temporary_database_path("unmigrated");
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens without a schema");
    let error = RoutingPolicyService::new(database.clone())
        .snapshot()
        .await
        .expect_err("an unreadable store must not resolve a policy");
    assert!(
        matches!(error, RoutingPolicyError::Unavailable(_)),
        "a store failure is the typed unavailable signal, got {error:?}"
    );
    assert_eq!(
        EndpointError::RoutingPolicyUnavailable.status().as_u16(),
        503,
        "every inference surface fails closed with 503"
    );
    database.close().await.expect("database closes");
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn debug_names_the_cached_revision_and_no_policy_content() {
    let (database, path) = migrated_database("debug").await;
    let service = RoutingPolicyService::new(database.clone());
    service
        .set_metadata(
            "model-a",
            Some("provider-a"),
            &MetadataOverride {
                display_name: Some("Secret Display".into()),
                context_tokens: Some(4096),
                ..MetadataOverride::default()
            },
            "admin-secret-actor",
        )
        .await
        .expect("metadata saves");
    let snapshot = service.snapshot().await.expect("snapshot loads");
    assert_eq!(snapshot.revision(), 2);

    let debug = format!("{service:?}");
    assert!(debug.contains("cached_revision"), "{debug}");
    assert!(debug.contains('2'), "{debug}");
    for forbidden in [
        "Secret Display",
        "admin-secret-actor",
        "model-a",
        "provider-a",
    ] {
        assert!(
            !debug.contains(forbidden),
            "Debug must stay secret-free, found {forbidden:?} in {debug}"
        );
    }
    let _ = std::fs::remove_file(path);
}

#[tokio::test(flavor = "current_thread")]
async fn concurrent_readers_observe_one_complete_snapshot() {
    let (database, path) = migrated_database("concurrent").await;
    let writer = RoutingPolicyService::new(database.clone());
    writer
        .set_model_policy("provider-a", "model-a", false, "admin-1")
        .await
        .expect("disable saves");
    writer
        .set_metadata(
            "model-a",
            None,
            &MetadataOverride {
                display_name: Some("Concurrent".into()),
                output_tokens: Some(512),
                ..MetadataOverride::default()
            },
            "admin-1",
        )
        .await
        .expect("metadata saves");

    // A cold service races two rebuilds against each other.
    let cold = RoutingPolicyService::new(database.clone());
    let (left, right) = tokio::join!(cold.snapshot(), cold.snapshot());
    let left = left.expect("first reader resolves");
    let right = right.expect("second reader resolves");
    for snapshot in [&left, &right] {
        assert_eq!(
            snapshot.revision(),
            3,
            "every reader observes the committed revision"
        );
        assert!(
            !snapshot.model_enabled("provider-a", "model-a"),
            "no reader observes a partially built snapshot"
        );
        assert_eq!(snapshot.model_policy_rows().len(), 1);
        assert_eq!(
            snapshot
                .metadata_override("model-a", None)
                .and_then(|overlay| overlay.output_tokens),
            Some(512)
        );
    }
    let _ = std::fs::remove_file(path);
}
