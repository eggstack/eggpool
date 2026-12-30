use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use eggpool::health::HealthManager;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    coordinator::{
        AttemptBuilder, CoordinatorFaultInjector, CrashFaultPoint, CrashReconciler,
        DurableFinalizer, EffectLedger, FailureObservation, FinalizationCommand, FinalizationData,
        FinalizationDrainError, FinalizationError, FinalizationOutcome, FinalizationSupervisor,
        FiniteCoordinator, FiniteRequest, PublicationFaultInjector, PublicationInput,
        PublicationOutcome, PublicationService, PublicationStage, RetryPolicy, StreamRequest,
        StreamingCoordinator, WireResolver, WireResolverConfig, classify,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    providers::ProviderClientPool,
    quota::{AccountQuota, QuotaEstimator},
    request::StaticRoutingFacts,
    routing::{ClaimTransition, EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
    wire::{
        ConfiguredWireProfile, WireCodecId, WireProfileDefinition, WireRuntime, WireSurface,
        ir::ClientSurface,
    },
};

struct Fixture {
    database: Database,
    router: RoutingRouter,
    estimator: QuotaEstimator,
}

async fn fixture() -> Fixture {
    open_fixture(DatabaseConfig::default()).await
}

async fn open_fixture(database_config: DatabaseConfig) -> Fixture {
    let database = Database::open(database_config)
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations apply");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (2, 'account-b', 'UNUSED_B', 1, 'provider-b')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)
                 VALUES ('model-a', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("fixture rows insert");
    let mut config = Config::default();
    let mut provider = eggpool::config::ProviderConfig {
        id: "provider-a".into(),
        base_url: "https://provider.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: eggpool::config::ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(eggpool::config::AccountConfig {
        name: "account-a".into(),
        ..Default::default()
    });
    config.providers.insert("provider-a".into(), provider);
    let mut second_provider = eggpool::config::ProviderConfig {
        id: "provider-b".into(),
        base_url: "https://provider-b.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: eggpool::config::ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    second_provider
        .accounts
        .push(eggpool::config::AccountConfig {
            name: "account-b".into(),
            ..Default::default()
        });
    config
        .providers
        .insert("provider-b".into(), second_provider);
    config.validate().expect("fixture config validates");
    let registry = AccountRegistry::from_config(
        &config,
        &[
            Account {
                id: 1,
                name: "account-a".into(),
                api_key_env: "UNUSED".into(),
                enabled: true,
                weight: 1.0,
                provider_id: "provider-a".into(),
            },
            Account {
                id: 2,
                name: "account-b".into(),
                api_key_env: "UNUSED_B".into(),
                enabled: true,
                weight: 1.0,
                provider_id: "provider-b".into(),
            },
        ],
        &CredentialStore::default(),
    )
    .expect("registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("account-a", "provider-a");
    catalog.set_account_provider("account-b", "provider-b");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("account-a", "provider-a", &[model], true, true)
        .expect("catalog model");
    let mut second_model = ModelInput::new("model-a");
    second_model.protocol = Some("openai".into());
    second_model.protocol_source = Some("fixture".into());
    second_model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("account-b", "provider-b", &[second_model], true, true)
        .expect("second catalog model");
    let estimator = QuotaEstimator::new([
        AccountQuota::new("account-a"),
        AccountQuota::new("account-b"),
    ]);
    // The health gate treats an account with no manager as not healthy, so the
    // fixture registers every account the router can select.
    let health = HealthManager::new();
    for account in registry.all() {
        health.register_account(account.account_id, &account.account_name);
    }
    let router = RoutingRouter::new(
        registry,
        catalog,
        estimator.clone(),
        Some(health),
        EligibilityPolicy::default(),
    );
    Fixture {
        database,
        router,
        estimator,
    }
}

async fn published_attempt(
    fixture: &Fixture,
    request_id: &str,
    attempt_number: i64,
) -> eggpool::coordinator::PublishedAttempt {
    published_attempt_for_account(fixture, request_id, attempt_number, "account-a").await
}

async fn published_attempt_for_account(
    fixture: &Fixture,
    request_id: &str,
    attempt_number: i64,
    account_name: &str,
) -> eggpool::coordinator::PublishedAttempt {
    let mut facts = RoutingRequestFacts::new("model-a");
    facts.requested_protocol = Some("openai".into());
    facts.client_protocol = Some("openai".into());
    facts.projected_tokens = 42;
    let excluded_accounts = ["account-a", "account-b"]
        .into_iter()
        .filter(|candidate| *candidate != account_name)
        .map(str::to_owned)
        .collect();
    let claim = fixture
        .router
        .select_and_claim(&facts, &excluded_accounts)
        .await
        .expect("claim succeeds")
        .expect("candidate exists");
    let outcome = PublicationService::new(fixture.database.clone())
        .publish(
            claim,
            PublicationInput::new(request_id, "openai", "openai", false, attempt_number),
        )
        .await
        .expect("publication succeeds");
    let PublicationOutcome::Published(value) = outcome else {
        panic!("expected published attempt");
    };
    *value
}

async fn published(fixture: &Fixture, request_id: &str) -> eggpool::coordinator::PublishedAttempt {
    published_attempt(fixture, request_id, 1).await
}

async fn pending_request_count(fixture: &Fixture) -> i64 {
    fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM requests WHERE status = 'pending'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("pending request count")
}

async fn request_status(fixture: &Fixture, request_id: i64) -> String {
    fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT status FROM requests WHERE id = ?1",
                [request_id],
                |row| row.get::<_, String>(0),
            )
        })
        .await
        .expect("request status")
}

async fn request_status_for_proxy_id(fixture: &Fixture, proxy_request_id: &str) -> String {
    let proxy_request_id = proxy_request_id.to_owned();
    fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT status FROM requests WHERE proxy_request_id = ?1",
                [proxy_request_id],
                |row| row.get::<_, String>(0),
            )
        })
        .await
        .expect("request status by proxy id")
}

#[tokio::test]
async fn request_finalization_converges_rows_and_runtime_once() {
    let fixture = fixture().await;
    let published = published(&fixture, "c006-complete").await;
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let result = finalizer
        .finalize_request(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                input_tokens: 3,
                output_tokens: 5,
                cost_microdollars: 7,
                release_reason: Some("completed".into()),
                ..FinalizationData::default()
            },
            Some(published.claim),
        )
        .await
        .expect("finalization succeeds");
    assert!(result.request_transitioned);
    assert!(result.attempt_transitioned);
    assert!(result.reservation_transitioned);
    assert!(result.runtime_released);
    assert!(result.progress.completed);
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(
        fixture.estimator.snapshot(&["account-a".into()])["account-a"].reserved_requests,
        0
    );

    let observed = finalizer
        .finalize_request(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                release_reason: Some("completed".into()),
                ..FinalizationData::default()
            },
            None,
        )
        .await
        .expect("duplicate compatible finalization observes convergence");
    assert!(!observed.request_transitioned);
    assert!(observed.progress.completed);
    assert!(!observed.progress.runtime_cleanup_required);
    let conflict = finalizer
        .finalize_request(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::ClientError,
                ..FinalizationData::default()
            },
            None,
        )
        .await
        .expect_err("incompatible terminal outcome must fail closed");
    assert!(matches!(
        conflict,
        FinalizationError::TerminalConflict { .. }
    ));
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn failed_attempt_cleanup_leaves_request_retryable() {
    let fixture = fixture().await;
    let published = published(&fixture, "c006-retry").await;
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let result = finalizer
        .finalize_failed_attempt(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(503),
                error_class: Some("temporary".into()),
                error_detail: Some("secret\0provider detail".into()),
                release_reason: Some("retryable".into()),
                ..FinalizationData::default()
            },
            Some(published.claim),
        )
        .await
        .expect("failed attempt cleanup succeeds");
    assert!(result.attempt_terminal);
    assert!(!result.request_terminal);
    assert!(result.progress.completed);
    let rows = fixture
        .database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT status FROM requests WHERE id = 1", [], |row| {
                    row.get::<_, String>(0)
                })?,
                connection.query_row(
                    "SELECT completed_at IS NOT NULL FROM request_attempts WHERE id = 1",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row(
                    "SELECT status FROM reservations WHERE id = 1",
                    [],
                    |row| row.get::<_, String>(0),
                )?,
                connection.query_row(
                    "SELECT error_detail FROM request_attempts WHERE id = 1",
                    [],
                    |row| row.get::<_, Option<String>>(0),
                )?,
            ))
        })
        .await
        .expect("lifecycle rows");
    assert_eq!(rows.0, "pending");
    assert_eq!(rows.1, 1);
    assert_eq!(rows.2, "released");
    assert!(!rows.3.unwrap().contains('\0'));
    let duplicate = finalizer
        .finalize_failed_attempt(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(503),
                error_class: Some("temporary".into()),
                release_reason: Some("retryable".into()),
                ..FinalizationData::default()
            },
            None,
        )
        .await
        .expect("duplicate failed-attempt observation converges");
    assert!(duplicate.progress.completed);
    assert!(!duplicate.progress.runtime_cleanup_required);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn retained_supervisor_shares_duplicate_job_and_is_bounded() {
    let fixture = fixture().await;
    let published = published(&fixture, "c006-supervisor").await;
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let supervisor = FinalizationSupervisor::with_capacity(finalizer, 1);
    let command = FinalizationCommand::Request {
        identity: published.identity.clone(),
        data: FinalizationData {
            outcome: FinalizationOutcome::Completed,
            release_reason: Some("completed".into()),
            ..FinalizationData::default()
        },
        claim: Some(published.claim),
    };
    let first = supervisor
        .register(command.clone())
        .await
        .expect("register job");
    let second = supervisor
        .register(command)
        .await
        .expect("duplicate shares job");
    let (first, second) = tokio::join!(first.wait(), second.wait());
    assert!(first.is_ok());
    assert!(second.is_ok());
    supervisor.drain().await;
    assert_eq!(supervisor.snapshot().active_jobs, 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn finite_and_streaming_drop_handoffs_use_captured_runtime_without_current_context() {
    let fixture = fixture().await;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("local provider listener binds");
    let provider_base_url = format!(
        "http://{}/v1",
        listener.local_addr().expect("listener address")
    );
    let provider = tokio::spawn(async move {
        let error_body =
            br#"{"error":{"message":"fixture rejection","type":"invalid_request_error"}}"#;
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.expect("provider request arrives");
            let mut request = [0_u8; 8192];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut request)
                .await
                .expect("provider request reads");
            let response_head = format!(
                "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n",
                error_body.len()
            );
            tokio::io::AsyncWriteExt::write_all(&mut socket, response_head.as_bytes())
                .await
                .expect("provider response headers write");
            tokio::io::AsyncWriteExt::write_all(&mut socket, error_body)
                .await
                .expect("provider response body writes");
        }
    });

    let mut config = Config::default();
    let mut providers = BTreeMap::new();
    for (provider_id, account_name) in [("provider-a", "account-a"), ("provider-b", "account-b")] {
        let mut provider = ProviderConfig {
            id: provider_id.into(),
            base_url: provider_base_url.clone(),
            protocols: vec!["openai".into()],
            auth: ProviderAuthConfig {
                mode: "none".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        provider.accounts.push(AccountConfig {
            name: account_name.into(),
            ..Default::default()
        });
        config
            .providers
            .insert(provider_id.into(), provider.clone());
        providers.insert(provider_id.into(), provider);
    }
    config
        .validate()
        .expect("drop-path provider config validates");
    let profile = ConfiguredWireProfile {
        definition: WireProfileDefinition {
            surface: WireSurface::OpenaiChatCompletions,
            request_codec: WireCodecId::OpenaiChat,
            response_codec: WireCodecId::OpenaiChat,
            stream_codec: WireCodecId::OpenaiChatSse,
        },
        path_template: "/v1/{model}/dispatch".into(),
        stream_path_template: Some("/v1/{model}/stream".into()),
        priority: 0,
    };
    let provider_profiles = BTreeMap::from([
        ("provider-a".into(), vec![profile.clone()]),
        ("provider-b".into(), vec![profile]),
    ]);
    let wire = WireRuntime::embedded().expect("wire runtime builds");
    let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(fixture.database.clone()));
    let finite = FiniteCoordinator::new(
        fixture.router.clone(),
        PublicationService::new(fixture.database.clone()),
        AttemptBuilder::new(
            ProviderClientPool::from_config(&config).expect("finite provider pool"),
            wire.clone(),
        ),
        wire.clone(),
        WireResolver::new(WireResolverConfig::default()),
        provider_profiles.clone(),
        providers.clone(),
        CredentialStore::default(),
        supervisor.clone(),
        RetryPolicy::default(),
    );
    let streaming = StreamingCoordinator::new(
        fixture.router.clone(),
        PublicationService::new(fixture.database.clone()),
        AttemptBuilder::new(
            ProviderClientPool::from_config(&config).expect("stream provider pool"),
            wire.clone(),
        ),
        wire,
        WireResolver::new(WireResolverConfig::default()),
        provider_profiles,
        providers,
        CredentialStore::default(),
        supervisor.clone(),
        RetryPolicy::default(),
    );
    let routing_facts = || StaticRoutingFacts {
        known_provider_ids: BTreeSet::new(),
        requested_protocol: None,
        transcode_protocols: Vec::new(),
        catalog_stale_after_s: None,
        capability_policy: BTreeMap::new(),
        now: 0,
    };

    let finite_proxy_request_id = "c014-finite-drop-no-runtime";
    let finite_execution = finite
        .execute(
            FiniteRequest::new(
                finite_proxy_request_id,
                bytes::Bytes::from_static(
                    br#"{"model":"model-a","messages":[{"role":"user","content":"hi"}]}"#,
                ),
                http::HeaderMap::new(),
                ClientSurface::ChatCompletions,
                routing_facts(),
            )
            .expect("finite request admits"),
        )
        .await
        .expect("finite provider rejection returns a terminal execution");
    std::thread::spawn(move || {
        assert!(tokio::runtime::Handle::try_current().is_err());
        drop(finite_execution);
    })
    .join()
    .expect("finite execution drops without a runtime context");
    supervisor
        .drain_with_timeout(Duration::from_secs(5))
        .await
        .expect("finite drop re-drives on the captured runtime");
    assert_eq!(
        request_status_for_proxy_id(&fixture, finite_proxy_request_id).await,
        "error"
    );

    let stream_proxy_request_id = "c014-stream-drop-no-runtime";
    let stream_execution = streaming
        .execute(
            StreamRequest::new(
                stream_proxy_request_id,
                bytes::Bytes::from_static(
                    br#"{"model":"model-a","stream":true,"messages":[{"role":"user","content":"hi"}]}"#,
                ),
                http::HeaderMap::new(),
                ClientSurface::ChatCompletions,
                routing_facts(),
            )
            .expect("stream request admits"),
        )
        .await
        .expect("stream provider rejection returns a terminal execution");
    assert!(!stream_execution.is_stream());
    std::thread::spawn(move || {
        assert!(tokio::runtime::Handle::try_current().is_err());
        drop(stream_execution);
    })
    .join()
    .expect("stream execution drops without a runtime context");
    supervisor
        .drain_with_timeout(Duration::from_secs(5))
        .await
        .expect("stream drop re-drives on the captured runtime");
    assert_eq!(
        request_status_for_proxy_id(&fixture, stream_proxy_request_id).await,
        "error"
    );
    tokio::time::timeout(Duration::from_secs(5), provider)
        .await
        .expect("both provider responses are served")
        .expect("provider task completes");
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn reconcile_once_redrives_retained_work_before_reporting_an_empty_snapshot() {
    let fixture = fixture().await;
    let attempt = published(&fixture, "c014-reconcile-retained").await;
    let request_id = attempt.identity.db_request_id;
    let command = FinalizationCommand::Request {
        identity: attempt.identity,
        data: FinalizationData {
            outcome: FinalizationOutcome::Completed,
            release_reason: Some("completed".into()),
            ..FinalizationData::default()
        },
        claim: Some(attempt.claim),
    };
    // Construct and retain without any runtime. `reconcile_once` must find the
    // queued command, attach to the caller's runtime, and either keep it visible
    // or finish its durable write before reporting an empty snapshot.
    let database = fixture.database.clone();
    let supervisor = std::thread::spawn(move || {
        assert!(tokio::runtime::Handle::try_current().is_err());
        let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(database));
        supervisor.retain(command).expect("command is retained");
        assert_eq!(supervisor.snapshot().active_jobs, 0);
        assert_eq!(supervisor.snapshot().waiting_registrations, 1);
        supervisor
    })
    .join()
    .expect("retained command setup completes outside a runtime");

    let snapshot = supervisor.reconcile_once().await;
    let status = request_status(&fixture, request_id).await;
    assert!(
        snapshot.active_jobs + snapshot.waiting_registrations > 0 || status == "completed",
        "an empty snapshot must follow durable convergence, not a scheduling yield"
    );
    supervisor
        .drain_with_timeout(Duration::from_secs(5))
        .await
        .expect("retained work converges");
    assert_eq!(request_status(&fixture, request_id).await, "completed");
    let settled = supervisor.snapshot();
    assert_eq!(settled.active_jobs, 0);
    assert_eq!(settled.waiting_registrations, 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn reconcile_once_returns_a_truthful_empty_snapshot_when_no_work_is_retained() {
    let fixture = fixture().await;
    let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(fixture.database.clone()));
    let snapshot = supervisor.reconcile_once().await;
    assert_eq!(snapshot.active_jobs, 0);
    assert_eq!(snapshot.waiting_registrations, 0);
    assert_eq!(snapshot.capacity_waits, 0);
    assert_eq!(snapshot.abandoned_registrations, 0);
    assert_eq!(snapshot.refused_registrations, 0);
    assert_eq!(snapshot.failed_jobs, 0);
    assert_eq!(snapshot.last_failure, None);
    assert_eq!(pending_request_count(&fixture).await, 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unadmitted_finalization_survives_runtime_shutdown_for_crash_reconciliation() {
    let fixture = fixture().await;
    let attempt = published(&fixture, "c014-runtime-shutdown-unadmitted").await;
    let (request_id, attempt_id, reservation_id) = (
        attempt.identity.db_request_id,
        attempt.identity.attempt_id,
        attempt.identity.reservation_id,
    );
    let command = FinalizationCommand::Request {
        identity: attempt.identity,
        data: FinalizationData {
            outcome: FinalizationOutcome::Completed,
            release_reason: Some("completed".into()),
            ..FinalizationData::default()
        },
        claim: Some(attempt.claim),
    };
    let (supervisor, before_shutdown) = std::thread::spawn({
        let database = fixture.database.clone();
        move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("isolated runtime builds");
            let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(database));
            {
                // Enter captures a valid handle, but the current-thread runtime
                // is never driven, so the retained command cannot be admitted.
                let _entered = runtime.enter();
                supervisor
                    .retain(command)
                    .expect("unadmitted command is retained");
            }
            let snapshot = supervisor.snapshot();
            runtime.shutdown_background();
            (supervisor, snapshot)
        }
    })
    .join()
    .expect("runtime shuts down with command unadmitted");
    assert_eq!(before_shutdown.active_jobs, 0);
    assert_eq!(before_shutdown.waiting_registrations, 1);
    assert_eq!(supervisor.snapshot().waiting_registrations, 1);

    let before_recovery = fixture
        .database
        .call(move |connection| {
            Ok((
                connection.query_row(
                    "SELECT status FROM requests WHERE id = ?1",
                    [request_id],
                    |row| row.get::<_, String>(0),
                )?,
                connection.query_row(
                    "SELECT completed_at IS NULL, error_class FROM request_attempts WHERE id = ?1",
                    [attempt_id],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)),
                )?,
                connection.query_row(
                    "SELECT status FROM reservations WHERE id = ?1",
                    [reservation_id],
                    |row| row.get::<_, String>(0),
                )?,
            ))
        })
        .await
        .expect("durable attempt survives runtime shutdown");
    assert_eq!(before_recovery.0, "pending");
    assert_eq!(before_recovery.1, (1, None));
    assert_eq!(before_recovery.2, "active");
    // Dropping the dead supervisor releases only process-local ownership. A
    // fresh startup reconciler, not the old handoff, owns durable convergence.
    drop(supervisor);
    let report = CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("fresh crash reconciler converges durable rows");
    assert_eq!(report.requests_interrupted, 1);
    assert_eq!(report.attempts_terminalized, 1);
    assert_eq!(report.reservations_released, 1);
    assert!(report.bounded);
    let after_recovery = fixture
        .database
        .call(move |connection| {
            Ok((
                connection.query_row(
                    "SELECT status FROM requests WHERE id = ?1",
                    [request_id],
                    |row| row.get::<_, String>(0),
                )?,
                connection.query_row(
                    "SELECT completed_at IS NOT NULL, error_class FROM request_attempts WHERE id = ?1",
                    [attempt_id],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(1)?)),
                )?,
                connection.query_row(
                    "SELECT status, release_reason FROM reservations WHERE id = ?1",
                    [reservation_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                        ))
                    },
                )?,
            ))
        })
        .await
        .expect("startup reconciliation state");
    assert_eq!(after_recovery.0, "interrupted");
    assert_eq!(after_recovery.1, (1, Some("process_interrupted".into())));
    assert_eq!(
        after_recovery.2,
        ("released".into(), Some("crash_recovery".into()))
    );
    fixture.database.close().await.expect("database closes");
}

#[test]
fn failure_policy_keeps_wire_account_and_handoff_scopes_distinct() {
    let mut observation =
        eggpool::coordinator::FailureObservation::response(7, 1, http::StatusCode::BAD_REQUEST);
    observation.wire_rejection = true;
    assert_eq!(
        classify(&observation, RetryPolicy::default()).action,
        eggpool::coordinator::NextAction::RetryWire
    );
    observation.wire_rejection = false;
    observation.status = Some(503);
    assert_eq!(
        classify(&observation, RetryPolicy::default()).retry_scope,
        eggpool::coordinator::RetryScope::Account
    );
    observation.response_started = true;
    assert_eq!(
        classify(&observation, RetryPolicy::default()).action,
        eggpool::coordinator::NextAction::Complete
    );
}

#[test]
fn failure_policy_distinguishes_ambiguous_credentials_and_model_evidence() {
    let ambiguous = FailureObservation::response(1, 1, http::StatusCode::UNAUTHORIZED);
    let effects = classify(&ambiguous, RetryPolicy::default());
    assert_eq!(effects.account_effect, "failure");
    assert!(effects.retry);

    let explicit = FailureObservation::response(1, 1, http::StatusCode::UNAUTHORIZED)
        .signal("credential_invalid");
    let effects = classify(&explicit, RetryPolicy::default());
    assert_eq!(effects.account_effect, "disable_auth");
    assert!(effects.retry);

    let mut model =
        FailureObservation::response(1, 1, http::StatusCode::NOT_FOUND).signal("model_absent");
    let effects = classify(&model, RetryPolicy::default());
    assert_eq!(effects.model_effect, "quarantine");
    assert_eq!(effects.wire_effect, "none");

    model.response_started = true;
    assert!(!classify(&model, RetryPolicy::default()).retry);
}

#[test]
fn effect_ledger_evicts_the_oldest_classification_at_capacity() {
    let mut ledger = EffectLedger::with_capacity(2);
    assert_eq!(ledger.try_apply_once(1), Ok(true));
    assert_eq!(ledger.try_apply_once(1), Ok(false));
    assert_eq!(ledger.try_apply_once(2), Ok(true));
    // A full window evicts the oldest entry instead of failing closed.
    assert_eq!(ledger.try_apply_once(3), Ok(true));
    assert_eq!(ledger.len(), 2);
    assert!(!ledger.retire(1), "the evicted entry is already gone");
    assert!(ledger.retire(3));
    assert_eq!(ledger.len(), 1);
    assert_eq!(
        ledger.try_apply_once(3),
        Ok(true),
        "re-classified after retirement"
    );
    assert_eq!(
        ledger.try_apply_once(4),
        Ok(true),
        "capacity stays available"
    );
    assert_eq!(ledger.len(), 2);
}

#[tokio::test]
async fn finalization_rejects_missing_durable_identity_and_incompatible_jobs() {
    let fixture_missing = fixture().await;
    let published_missing = published(&fixture_missing, "c012-missing").await;
    let finalizer = DurableFinalizer::new(fixture_missing.database.clone());
    fixture_missing
        .database
        .call(|connection| {
            connection.execute("DELETE FROM reservations WHERE id = 1", [])?;
            connection.execute("DELETE FROM request_attempts WHERE id = 1", [])?;
            connection.execute("DELETE FROM requests WHERE id = 1", [])?;
            Ok(())
        })
        .await
        .expect("delete fixture request");
    let missing = finalizer
        .finalize_request(
            &published_missing.identity,
            FinalizationData::default(),
            None,
        )
        .await
        .expect_err("missing request is not convergence");
    assert!(matches!(
        missing,
        FinalizationError::Invariant {
            entity: "request",
            ..
        }
    ));
    fixture_missing
        .database
        .close()
        .await
        .expect("database closes");

    let fixture_attempt = fixture().await;
    let published_attempt = published(&fixture_attempt, "c013-missing-attempt").await;
    fixture_attempt
        .database
        .call(|connection| {
            connection.execute("DELETE FROM request_attempts WHERE id = 1", [])?;
            Ok(())
        })
        .await
        .expect("delete attempt");
    let missing_attempt = DurableFinalizer::new(fixture_attempt.database.clone())
        .finalize_request(
            &published_attempt.identity,
            FinalizationData::default(),
            None,
        )
        .await
        .expect_err("missing attempt is not convergence");
    assert!(matches!(
        missing_attempt,
        FinalizationError::Invariant {
            entity: "attempt",
            ..
        }
    ));
    published_attempt
        .claim
        .release_quota_reservation()
        .expect("release attempt fixture quota");
    published_attempt
        .claim
        .release_active_claim()
        .expect("release attempt fixture claim");
    fixture_attempt
        .database
        .close()
        .await
        .expect("database closes");

    let fixture_reservation = fixture().await;
    let published_reservation = published(&fixture_reservation, "c013-missing-reservation").await;
    fixture_reservation
        .database
        .call(|connection| {
            connection.execute("DELETE FROM reservations WHERE id = 1", [])?;
            Ok(())
        })
        .await
        .expect("delete reservation");
    let missing_reservation = DurableFinalizer::new(fixture_reservation.database.clone())
        .finalize_request(
            &published_reservation.identity,
            FinalizationData::default(),
            None,
        )
        .await
        .expect_err("missing reservation is not convergence");
    assert!(matches!(
        missing_reservation,
        FinalizationError::Invariant {
            entity: "reservation",
            ..
        }
    ));
    published_reservation
        .claim
        .release_quota_reservation()
        .expect("release reservation fixture quota");
    published_reservation
        .claim
        .release_active_claim()
        .expect("release reservation fixture claim");
    fixture_reservation
        .database
        .close()
        .await
        .expect("database closes");

    let fixture_conflict = fixture().await;
    let published_conflict = published(&fixture_conflict, "c012-conflict").await;
    let supervisor = FinalizationSupervisor::with_capacity(
        DurableFinalizer::new(fixture_conflict.database.clone()),
        1,
    );
    let base_data = FinalizationData {
        outcome: FinalizationOutcome::Completed,
        status_code: Some(200),
        input_tokens: 1,
        output_tokens: 2,
        cost_microdollars: 3,
        bytes_received: 4,
        bytes_emitted: 5,
        latency_ms: 6,
        upstream_request_id: Some("upstream-base".into()),
        error_class: Some("base-error".into()),
        release_reason: Some("base-release".into()),
        ..FinalizationData::default()
    };
    let first = supervisor
        .register(FinalizationCommand::Request {
            identity: published_conflict.identity.clone(),
            data: base_data.clone(),
            claim: Some(published_conflict.claim),
        })
        .await
        .expect("first command");
    let incompatible = supervisor
        .register(FinalizationCommand::Request {
            identity: published_conflict.identity.clone(),
            data: FinalizationData {
                outcome: FinalizationOutcome::ClientError,
                ..FinalizationData::default()
            },
            claim: None,
        })
        .await
        .expect_err("incompatible command must fail at registration");
    assert!(matches!(
        incompatible,
        FinalizationError::IncompatibleCommand
    ));
    let mut identity_conflict = published_conflict.identity.clone();
    identity_conflict.account_id = 99;
    let identity_incompatible = supervisor
        .register(FinalizationCommand::Request {
            identity: identity_conflict,
            data: FinalizationData {
                outcome: FinalizationOutcome::Completed,
                ..FinalizationData::default()
            },
            claim: None,
        })
        .await
        .expect_err("same key with different durable identity must not share");
    assert!(matches!(
        identity_incompatible,
        FinalizationError::IncompatibleCommand
    ));
    let incompatible_data = |mutate: fn(&mut FinalizationData)| {
        let mut data = base_data.clone();
        mutate(&mut data);
        FinalizationCommand::Request {
            identity: published_conflict.identity.clone(),
            data,
            claim: None,
        }
    };
    for command in [
        incompatible_data(|data| data.status_code = Some(201)),
        incompatible_data(|data| data.error_class = Some("different".into())),
        incompatible_data(|data| data.release_reason = Some("different".into())),
        incompatible_data(|data| data.input_tokens = 11),
        incompatible_data(|data| data.output_tokens = 12),
        incompatible_data(|data| data.cost_microdollars = 13),
        incompatible_data(|data| data.bytes_received = 14),
        incompatible_data(|data| data.bytes_emitted = 15),
        incompatible_data(|data| data.latency_ms = 16),
        incompatible_data(|data| data.upstream_request_id = Some("different".into())),
    ] {
        assert!(matches!(
            supervisor.register(command).await,
            Err(FinalizationError::IncompatibleCommand)
        ));
    }
    let mut proxy_incompatible = published_conflict.identity.clone();
    proxy_incompatible.proxy_request_id = "different-request".into();
    assert!(matches!(
        supervisor
            .register(FinalizationCommand::Request {
                identity: proxy_incompatible,
                data: base_data.clone(),
                claim: None,
            })
            .await,
        Err(FinalizationError::IncompatibleCommand)
    ));
    let mut attempt_number_incompatible = published_conflict.identity.clone();
    attempt_number_incompatible.attempt_number = 2;
    assert!(matches!(
        supervisor
            .register(FinalizationCommand::Request {
                identity: attempt_number_incompatible,
                data: base_data.clone(),
                claim: None,
            })
            .await,
        Err(FinalizationError::IncompatibleCommand)
    ));
    assert!(matches!(
        supervisor
            .register(FinalizationCommand::FailedAttempt {
                identity: published_conflict.identity.clone(),
                data: base_data,
                claim: None,
            })
            .await,
        Err(FinalizationError::IncompatibleCommand)
    ));
    first.wait().await.expect("first command completes");
    fixture_conflict
        .database
        .close()
        .await
        .expect("database closes");
}

#[tokio::test]
async fn retry_replacement_waits_for_prior_attempt_cleanup_and_converges_once() {
    let fixture = fixture().await;
    let first = published_attempt(&fixture, "c013-retry-order", 1).await;
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let failed = finalizer
        .finalize_failed_attempt(
            &first.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(503),
                release_reason: Some("retryable".into()),
                ..FinalizationData::default()
            },
            Some(first.claim),
        )
        .await
        .expect("first attempt cleanup");
    assert!(failed.attempt_terminal);
    assert!(!failed.request_terminal);
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(
        fixture.estimator.snapshot(&["account-a".into()])["account-a"].reserved_requests,
        0
    );

    let second = published_attempt(&fixture, "c013-retry-order", 2).await;
    assert_eq!(second.identity.db_request_id, first.identity.db_request_id);
    assert_ne!(second.identity.attempt_id, first.identity.attempt_id);
    let completed = finalizer
        .finalize_request(
            &second.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                release_reason: Some("completed".into()),
                ..FinalizationData::default()
            },
            Some(second.claim),
        )
        .await
        .expect("second attempt completion");
    assert!(completed.request_terminal);
    let rows = fixture
        .database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT status FROM requests", [], |row| {
                    row.get::<_, String>(0)
                })?,
                connection.query_row("SELECT COUNT(*) FROM request_attempts", [], |row| {
                    row.get::<_, i64>(0)
                })?,
                connection.query_row(
                    "SELECT COUNT(*) FROM reservations WHERE status = 'released'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .expect("terminal rows");
    assert_eq!(rows, ("completed".into(), 2, 2));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn historical_retry_finalization_uses_attempt_identity_not_parent_selection() {
    let fixture = fixture().await;
    let first = published_attempt_for_account(&fixture, "c014-history", 1, "account-a").await;
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let first_data = FinalizationData {
        outcome: FinalizationOutcome::UpstreamError,
        status_code: Some(503),
        error_class: Some("temporary".into()),
        bytes_received: 11,
        bytes_emitted: 7,
        latency_ms: 13,
        upstream_request_id: Some("upstream-first".into()),
        release_reason: Some("retryable".into()),
        ..FinalizationData::default()
    };
    finalizer
        .finalize_failed_attempt(&first.identity, first_data.clone(), Some(first.claim))
        .await
        .expect("first retryable attempt finalizes");

    let second = published_attempt_for_account(&fixture, "c014-history", 2, "account-b").await;
    let historical = finalizer
        .finalize_failed_attempt(&first.identity, first_data, None)
        .await
        .expect("historical retry finalization remains idempotent");
    assert!(historical.progress.completed);
    assert!(!historical.request_terminal);

    let request_id = first.identity.db_request_id;
    let second_reservation_id = second.identity.reservation_id;
    let parent = fixture
        .database
        .call(move |connection| {
            Ok((
                connection.query_row(
                    "SELECT account_id, provider_id, status FROM requests WHERE id = ?1",
                    [request_id],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    },
                )?,
                connection.query_row(
                    "SELECT status FROM reservations WHERE id = ?1",
                    [second_reservation_id],
                    |row| row.get::<_, String>(0),
                )?,
            ))
        })
        .await
        .expect("historical rows");
    assert_eq!(parent.0, (2, "provider-b".into(), "pending".into()));
    assert_eq!(parent.1, "active");

    let completed = finalizer
        .finalize_request(
            &second.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                release_reason: Some("completed".into()),
                ..FinalizationData::default()
            },
            Some(second.claim),
        )
        .await
        .expect("replacement attempt completes");
    assert!(completed.progress.completed);
    let rows = fixture
        .database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT status FROM requests", [], |row| {
                    row.get::<_, String>(0)
                })?,
                connection.query_row(
                    "SELECT COUNT(*) FROM request_attempts WHERE completed_at IS NOT NULL",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM reservations WHERE status IN ('released', 'expired')",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .expect("terminal retry rows");
    assert_eq!(rows, ("completed".into(), 2, 2));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(fixture.router.active_request_count("account-b"), 0);
    assert_eq!(
        fixture
            .estimator
            .snapshot(&["account-a".into(), "account-b".into()])["account-a"]
            .reserved_requests,
        0
    );
    assert_eq!(
        fixture
            .estimator
            .snapshot(&["account-a".into(), "account-b".into()])["account-b"]
            .reserved_requests,
        0
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn replacement_claim_cannot_bypass_a_blocked_prior_publication() {
    let fixture = fixture().await;
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let injector = PublicationFaultInjector::block_once_at(
        PublicationStage::BeforeCommit,
        Arc::clone(&barrier),
        Arc::clone(&entered),
    );
    let service = PublicationService::new(fixture.database.clone()).with_fault_injector(injector);
    let mut facts = RoutingRequestFacts::new("model-a");
    facts.requested_protocol = Some("openai".into());
    facts.client_protocol = Some("openai".into());
    facts.projected_tokens = 42;
    let only_account_a = BTreeSet::from(["account-b".to_owned()]);
    let first_claim = fixture
        .router
        .select_and_claim(&facts, &only_account_a)
        .await
        .expect("first claim selection")
        .expect("first claim exists");
    let task = tokio::spawn({
        let service = service.clone();
        async move {
            service
                .publish(
                    first_claim,
                    PublicationInput::new("c013-race", "openai", "openai", false, 1),
                )
                .await
        }
    });
    while !entered.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }
    barrier.wait();
    let first = task.await.expect("publication task").expect("publication");
    let eggpool::coordinator::PublicationOutcome::Published(first) = first else {
        panic!("expected first publication");
    };
    let replacement = fixture
        .router
        .select_and_claim(&facts, &only_account_a)
        .await
        .expect("replacement selection")
        .expect("replacement claim exists for the publication gate");
    let replacement_error = service
        .publish(
            replacement,
            PublicationInput::new("c013-race", "openai", "openai", false, 2),
        )
        .await
        .expect_err("replacement publication must wait for attempt cleanup");
    assert!(matches!(
        replacement_error,
        eggpool::coordinator::PublicationError::PriorAttemptNotFinalized
    ));
    first
        .claim
        .release_active_claim()
        .expect("release blocked claim");
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    fixture.database.close().await.expect("database closes");
}

// The injected pause blocks its worker on a `std::sync::Barrier`, so these
// tests need a second runtime thread to make progress while that worker waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn capacity_handoff_finalizes_the_waiting_completion() {
    // The job map is a bookkeeping bound, not a completion budget: a
    // completion above it waits for a slot and then finalizes. On the baseline
    // path the second registration was refused with
    // `FinalizationError::Capacity`, which left its request pending and its
    // reservation active until restart.
    let fixture = fixture().await;
    // Hold the first worker before it completes so the single job slot stays
    // occupied; the injected pause is the observable boundary, never a sleep.
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let supervisor =
        FinalizationSupervisor::with_capacity(DurableFinalizer::new(fixture.database.clone()), 1)
            .with_fault_injector(CoordinatorFaultInjector::block_once_at(
                CrashFaultPoint::TerminalJobCompletionBefore,
                Arc::clone(&barrier),
                Arc::clone(&entered),
            ));
    let completed_data = || FinalizationData {
        outcome: FinalizationOutcome::Completed,
        release_reason: Some("completed".into()),
        ..FinalizationData::default()
    };

    let held = published(&fixture, "c006-capacity-held").await;
    let held_handle = supervisor
        .register(FinalizationCommand::Request {
            identity: held.identity.clone(),
            data: completed_data(),
            claim: Some(held.claim),
        })
        .await
        .expect("first job registers");
    while !entered.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }
    // The held worker is parked inside `pause_at`; release the barrier on
    // unwinding too so a failed assertion reports instead of leaving the
    // runtime drop waiting for a parked worker.
    struct BarrierGuard {
        barrier: Arc<Barrier>,
        armed: bool,
    }
    impl Drop for BarrierGuard {
        fn drop(&mut self) {
            if self.armed {
                self.barrier.wait();
            }
        }
    }
    let mut barrier_guard = BarrierGuard {
        barrier: Arc::clone(&barrier),
        armed: true,
    };
    assert_eq!(supervisor.snapshot().active_jobs, 1);

    let waiting = published(&fixture, "c006-capacity-waiting").await;
    let waiting_request = waiting.identity.db_request_id;
    let waiting_claim = waiting.claim.clone();
    let waiting_task = tokio::spawn({
        let supervisor = supervisor.clone();
        async move {
            let handle = supervisor
                .register(FinalizationCommand::Request {
                    identity: waiting.identity,
                    data: completed_data(),
                    claim: Some(waiting.claim),
                })
                .await?;
            handle.wait().await
        }
    });
    // The waiting registration is the observable boundary: the second
    // completion parks until the held worker releases its slot.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = supervisor.snapshot();
            if snapshot.waiting_registrations == 1 && snapshot.capacity_waits == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("second completion waits for a job slot");
    let waiting_snapshot = supervisor.snapshot();
    assert_eq!(waiting_snapshot.active_jobs, 1);
    assert_eq!(waiting_snapshot.waiting_registrations, 1);
    assert_eq!(waiting_snapshot.capacity_waits, 1);
    // A waiting registration owns its claim: the completion it carries is
    // still accounted for while it waits.
    assert_eq!(fixture.router.active_request_count("account-a"), 2);
    // The durable request stays pending while its completion waits; it is
    // neither deleted nor partially terminalized.
    assert_eq!(request_status(&fixture, waiting_request).await, "pending");

    barrier_guard.armed = false;
    barrier.wait();
    held_handle.wait().await.expect("held job completes");
    waiting_task
        .await
        .expect("waiting registration completes")
        .expect("waiting finalization converges");
    supervisor.drain().await;

    assert_eq!(request_status(&fixture, waiting_request).await, "completed");
    let settled = supervisor.snapshot();
    assert_eq!(settled.active_jobs, 0);
    assert_eq!(settled.waiting_registrations, 0);
    assert_eq!(settled.abandoned_registrations, 0);
    assert_eq!(settled.failed_jobs, 0);
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(
        fixture.estimator.snapshot(&["account-a".into()])["account-a"].reserved_requests,
        0
    );
    assert!(
        matches!(
            waiting_claim.release_active_claim(),
            Ok(ClaimTransition::AlreadyTransitioned)
        ),
        "the waiting command released its claim at convergence"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_waiting_registration_is_redriven_to_convergence() {
    // A caller that stops waiting cannot cancel the accepted completion's
    // durable convergence. The supervisor re-drives its own command instead
    // of dropping its claim and leaving the request pending for startup
    // reconciliation.
    struct ReleaseBarrier(Option<Arc<Barrier>>);
    impl Drop for ReleaseBarrier {
        fn drop(&mut self) {
            if let Some(barrier) = self.0.take() {
                barrier.wait();
            }
        }
    }
    let fixture = fixture().await;
    let barrier = Arc::new(Barrier::new(2));
    let mut barrier_guard = ReleaseBarrier(Some(Arc::clone(&barrier)));
    let entered = Arc::new(AtomicBool::new(false));
    let supervisor =
        FinalizationSupervisor::with_capacity(DurableFinalizer::new(fixture.database.clone()), 1)
            .with_fault_injector(CoordinatorFaultInjector::block_once_at(
                CrashFaultPoint::TerminalJobCompletionBefore,
                Arc::clone(&barrier),
                Arc::clone(&entered),
            ));
    let completed_data = || FinalizationData {
        outcome: FinalizationOutcome::Completed,
        release_reason: Some("completed".into()),
        ..FinalizationData::default()
    };

    let held = published(&fixture, "c006-cancel-held").await;
    let held_handle = supervisor
        .register(FinalizationCommand::Request {
            identity: held.identity.clone(),
            data: completed_data(),
            claim: Some(held.claim),
        })
        .await
        .expect("first job registers");
    while !entered.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }

    let abandoned = published(&fixture, "c006-cancel-waiting").await;
    let abandoned_request = abandoned.identity.db_request_id;
    let abandoned_claim = abandoned.claim.clone();
    let waiting_task = tokio::spawn({
        let supervisor = supervisor.clone();
        async move {
            supervisor
                .register(FinalizationCommand::Request {
                    identity: abandoned.identity,
                    data: completed_data(),
                    claim: Some(abandoned.claim),
                })
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = supervisor.snapshot();
            if snapshot.waiting_registrations == 1 && snapshot.capacity_waits == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("second completion waits for a job slot");
    assert_eq!(fixture.router.active_request_count("account-a"), 2);

    waiting_task.abort();
    assert!(
        waiting_task.await.is_err(),
        "the waiting registration was cancelled"
    );
    assert!(
        supervisor.snapshot().waiting_registrations >= 1,
        "the re-drive stays visible to drain across the handoff gap"
    );

    // The supervisor keeps owning the cancelled completion and re-enters the
    // wait queue on its own; the account's active count is not released and
    // the re-drive counts as a second capacity wait.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = supervisor.snapshot();
            if snapshot.capacity_waits == 2 && snapshot.waiting_registrations == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the cancelled completion is re-driven into the wait queue");
    let cancelled = supervisor.snapshot();
    assert_eq!(cancelled.abandoned_registrations, 1);
    assert_eq!(cancelled.waiting_registrations, 1);
    assert_eq!(cancelled.capacity_waits, 2);
    assert_eq!(fixture.router.active_request_count("account-a"), 2);
    assert_eq!(request_status(&fixture, abandoned_request).await, "pending");

    barrier_guard.0 = None;
    barrier.wait();
    held_handle.wait().await.expect("held job completes");
    supervisor
        .drain_with_timeout(Duration::from_secs(5))
        .await
        .expect("re-driven completion converges");

    assert_eq!(
        request_status(&fixture, abandoned_request).await,
        "completed"
    );
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert!(
        matches!(
            abandoned_claim.release_active_claim(),
            Ok(ClaimTransition::AlreadyTransitioned)
        ),
        "the re-driven completion released its claim once"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drain_reports_waiting_completions_instead_of_claiming_quiescence() {
    // A shutdown must not report quiescence while an accepted completion
    // still waits for a slot, and it must not wait forever either.
    let fixture = fixture().await;
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let supervisor =
        FinalizationSupervisor::with_capacity(DurableFinalizer::new(fixture.database.clone()), 1)
            .with_fault_injector(CoordinatorFaultInjector::block_once_at(
                CrashFaultPoint::TerminalJobCompletionBefore,
                Arc::clone(&barrier),
                Arc::clone(&entered),
            ));
    let completed_data = || FinalizationData {
        outcome: FinalizationOutcome::Completed,
        release_reason: Some("completed".into()),
        ..FinalizationData::default()
    };

    let held = published(&fixture, "c006-drain-held").await;
    let held_handle = supervisor
        .register(FinalizationCommand::Request {
            identity: held.identity,
            data: completed_data(),
            claim: Some(held.claim),
        })
        .await
        .expect("first job registers");
    while !entered.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }
    // The held worker is parked inside `pause_at`; release the barrier on
    // unwinding too so a failed assertion reports instead of leaving the
    // runtime drop waiting for a parked worker.
    struct BarrierGuard {
        barrier: Arc<Barrier>,
        armed: bool,
    }
    impl Drop for BarrierGuard {
        fn drop(&mut self) {
            if self.armed {
                self.barrier.wait();
            }
        }
    }
    let mut barrier_guard = BarrierGuard {
        barrier: Arc::clone(&barrier),
        armed: true,
    };
    let waiting = published(&fixture, "c006-drain-waiting").await;
    let waiting_task = tokio::spawn({
        let supervisor = supervisor.clone();
        async move {
            let handle = supervisor
                .register(FinalizationCommand::Request {
                    identity: waiting.identity,
                    data: completed_data(),
                    claim: Some(waiting.claim),
                })
                .await?;
            handle.wait().await
        }
    });
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = supervisor.snapshot();
            if snapshot.waiting_registrations == 1 && snapshot.capacity_waits == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("second completion waits for a job slot");

    // The deadline is a bound on the drain, not a readiness proof: the
    // waiting gauge above already established that work is outstanding.
    let drained = tokio::time::timeout(
        Duration::from_secs(5),
        supervisor.drain_with_timeout(Duration::from_millis(20)),
    )
    .await
    .expect("the drain deadline returns instead of hanging");
    match drained.expect_err("waiting work is not quiescent") {
        FinalizationDrainError::Timeout { active_jobs } => {
            assert_eq!(active_jobs, 2, "one job and one waiting completion remain");
        }
        other => panic!("unexpected drain failure: {other:?}"),
    }

    barrier_guard.armed = false;
    barrier.wait();
    held_handle.wait().await.expect("held job completes");
    waiting_task
        .await
        .expect("waiting registration completes")
        .expect("waiting finalization converges");
    supervisor.drain().await;
    assert_eq!(supervisor.snapshot().active_jobs, 0);
    assert_eq!(supervisor.snapshot().waiting_registrations, 0);
    assert_eq!(pending_request_count(&fixture).await, 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn above_capacity_burst_completes_without_leaking_job_entries() {
    // More simultaneous completions than the supervisor admits all finalize,
    // and repeated waves leave no job entry, claim, or waiting registration
    // behind.
    let fixture = fixture().await;
    // Hold the one job slot before it completes so every other completion of
    // the burst is observably waiting at the same time.
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let supervisor =
        FinalizationSupervisor::with_capacity(DurableFinalizer::new(fixture.database.clone()), 1)
            .with_fault_injector(CoordinatorFaultInjector::block_once_at(
                CrashFaultPoint::TerminalJobCompletionBefore,
                Arc::clone(&barrier),
                Arc::clone(&entered),
            ));
    let completed =
        |attempt: eggpool::coordinator::PublishedAttempt| FinalizationCommand::Request {
            identity: attempt.identity,
            data: FinalizationData {
                outcome: FinalizationOutcome::Completed,
                release_reason: Some("completed".into()),
                ..FinalizationData::default()
            },
            claim: Some(attempt.claim),
        };

    let held = published(&fixture, "c006-burst-held").await;
    let held_handle = supervisor
        .register(completed(held))
        .await
        .expect("held completion registers");
    while !entered.load(Ordering::Acquire) {
        tokio::task::yield_now().await;
    }
    // The held job is parked inside `pause_at` on a worker thread. Release
    // the barrier on unwinding too, so a failed assertion below reports
    // instead of leaving the runtime drop waiting for a parked worker.
    struct BarrierGuard {
        barrier: Arc<Barrier>,
        armed: bool,
    }
    impl Drop for BarrierGuard {
        fn drop(&mut self) {
            if self.armed {
                self.barrier.wait();
            }
        }
    }
    let mut barrier_guard = BarrierGuard {
        barrier: Arc::clone(&barrier),
        armed: true,
    };

    let mut waiting_tasks = Vec::new();
    for index in 0..4 {
        let attempt = published(&fixture, &format!("c006-burst-waiting-{index}")).await;
        waiting_tasks.push(tokio::spawn({
            let supervisor = supervisor.clone();
            async move {
                let handle = supervisor.register(completed(attempt)).await?;
                handle.wait().await
            }
        }));
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = supervisor.snapshot();
            if snapshot.waiting_registrations >= 4 && snapshot.capacity_waits >= 4 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the burst waits for the single job slot");
    let pressure = supervisor.snapshot();
    assert_eq!(pressure.active_jobs, 1);
    assert_eq!(pressure.waiting_registrations, 4);
    assert_eq!(pressure.capacity_waits, 4);

    barrier_guard.armed = false;
    barrier.wait();
    held_handle.wait().await.expect("held completion finalizes");
    for task in waiting_tasks {
        task.await
            .expect("burst completion registration survives")
            .expect("burst completion finalizes");
    }
    let settled = supervisor.snapshot();
    assert_eq!(settled.active_jobs, 0);
    assert_eq!(settled.waiting_registrations, 0);
    assert_eq!(settled.abandoned_registrations, 0);
    assert_eq!(settled.failed_jobs, 0);
    assert_eq!(fixture.router.active_request_count("account-a"), 0);

    // A second wave on the same supervisor still leaves no entry behind.
    for index in 0..3 {
        let attempt = published(&fixture, &format!("c006-burst-second-{index}")).await;
        supervisor
            .register(completed(attempt))
            .await
            .expect("second-wave completion registers")
            .wait()
            .await
            .expect("second-wave completion finalizes");
    }
    let second_wave = supervisor.snapshot();
    assert_eq!(second_wave.active_jobs, 0);
    assert_eq!(second_wave.waiting_registrations, 0);
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    // The burst converges on a live instance: no request stays pending and
    // no reservation stays active after it.
    assert_eq!(pending_request_count(&fixture).await, 0);
    assert_eq!(
        fixture.estimator.snapshot(&["account-a".into()])["account-a"].reserved_requests,
        0
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn file_backed_cached_finalization_rows_match_a_second_execution() {
    let directory = tempfile::tempdir().expect("file-backed database directory");
    let config = DatabaseConfig {
        path: directory
            .path()
            .join("finalization.sqlite")
            .display()
            .to_string(),
        ..DatabaseConfig::default()
    };
    let fixture = open_fixture(config).await;
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let data = FinalizationData {
        outcome: FinalizationOutcome::Completed,
        input_tokens: 3,
        output_tokens: 5,
        cost_microdollars: 7,
        release_reason: Some("completed".into()),
        ..FinalizationData::default()
    };
    for proxy_request_id in ["finalize-parity-a", "finalize-parity-b"] {
        let published = published(&fixture, proxy_request_id).await;
        let result = finalizer
            .finalize_request(&published.identity, data.clone(), Some(published.claim))
            .await
            .expect("finalization succeeds");
        assert!(result.request_transitioned);
    }
    let rows = fixture
        .database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT status, input_tokens, output_tokens, cost_microdollars \
                 FROM requests ORDER BY proxy_request_id",
            )?;
            let requests = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut statement = connection.prepare(
                "SELECT status_code IS NULL, error_class IS NULL, release_reason \
                 FROM request_attempts ORDER BY id",
            )?;
            let attempts = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut statement = connection
                .prepare("SELECT status, release_reason FROM reservations ORDER BY id")?;
            let reservations = statement
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let budgets: i64 = connection.query_row(
                "SELECT COUNT(*) FROM user_budget_reservations",
                [],
                |row| row.get(0),
            )?;
            Ok((requests, attempts, reservations, budgets))
        })
        .await
        .expect("finalized rows");
    let (requests, attempts, reservations, budgets) = rows;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0], requests[1]);
    assert_eq!(requests[0].0, "completed");
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0], attempts[1]);
    assert_eq!(reservations.len(), 2);
    assert_eq!(reservations[0], reservations[1]);
    assert_eq!(reservations[0].0, "released");
    assert_eq!(budgets, 0);
    fixture.database.close().await.expect("database closes");
}
