//! Routing policy store and snapshot behavior (M001).

use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use eggpool::{
    db::{
        Database, DatabaseConfig, MigrationRunner,
        routing_policy::{ExposureMode, MetadataOverride},
    },
    routing_policy::RoutingPolicyService,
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
