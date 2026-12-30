use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use eggpool::{
    db::{
        AccountBackoffRepository, Database, DatabaseConfig, MigrationRunner,
        ModelQuarantineRepository,
    },
    health::{
        BackoffReason, CircuitBreaker, CircuitState, EvidenceProvenance, HealthManager,
        ModelQuarantine, QuarantineEntry, QuarantineState, classify_failure_category,
        compute_backoff_seconds, get_backoff_policy,
    },
};

#[test]
fn categories_and_backoff_match_the_frozen_python_boundary() {
    assert_eq!(
        classify_failure_category(None, Some(402)),
        BackoffReason::QuotaExhausted
    );
    assert_eq!(
        classify_failure_category(None, Some(408)),
        BackoffReason::ConnectTimeout
    );
    assert_eq!(
        classify_failure_category(Some("authentication_timeout"), None),
        BackoffReason::ConnectTimeout
    );
    assert_eq!(
        classify_failure_category(Some("auth"), None),
        BackoffReason::AuthenticationFailed
    );
    assert_eq!(
        classify_failure_category(None, Some(409)),
        BackoffReason::Unknown
    );
    assert_eq!(
        classify_failure_category(None, Some(500)),
        BackoffReason::UpstreamServerError
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::QuotaExhausted, 1, None, false),
        Some(300.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::RateLimited, 6, None, false),
        Some(1_800.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::UpstreamServerError, 99, None, false),
        Some(1_800.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::RateLimited, 1, Some(2_000.0), false),
        Some(1_800.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::RateLimited, 1, Some(-1.0), false),
        Some(60.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::AuthenticationFailed, 1, None, false),
        None
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::ContextLimitExceeded, 1, None, false),
        None
    );
}

#[test]
fn circuit_read_only_checks_do_not_consume_the_single_probe() {
    let now = Arc::new(AtomicU64::new(0));
    let clock = {
        let now = Arc::clone(&now);
        move || now.load(Ordering::Relaxed) as f64
    };
    let breaker = CircuitBreaker::with_clock(clock, 2, 300.0, 1);
    breaker.record_failure();
    breaker.record_failure();
    assert_eq!(breaker.state(), CircuitState::Open);
    now.store(300, Ordering::Relaxed);
    assert!(breaker.can_request());
    assert!(breaker.can_request());
    assert!(breaker.allow_request());
    assert!(!breaker.allow_request());
    breaker.release_probe();
    assert!(breaker.allow_request());
    breaker.record_success();
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn health_separates_cooldowns_models_operator_disable_and_circuit() {
    let now = Arc::new(AtomicU64::new(100));
    let manager = {
        let now = Arc::clone(&now);
        HealthManager::with_clock(move || now.load(Ordering::Relaxed) as f64)
    };
    manager.register_account(1, "account-a");
    assert!(manager.is_model_healthy_read_only("account-a", "model-a"));
    manager.record_cooldown("account-a", BackoffReason::RateLimited, 60.0);
    assert!(!manager.is_account_healthy_read_only("account-a"));
    assert_eq!(
        manager
            .snapshot("account-a")
            .expect("health")
            .circuit
            .failure_count,
        0
    );
    now.store(160, Ordering::Relaxed);
    assert!(manager.is_account_healthy_read_only("account-a"));
    manager.disable_model("account-a", "model-a", Some(10.0));
    assert!(!manager.is_model_healthy_read_only("account-a", "model-a"));
    now.store(170, Ordering::Relaxed);
    assert!(manager.is_model_healthy_read_only("account-a", "model-a"));
    manager.disable_account("account-a", "operator", None);
    manager.record_success("account-a", None);
    assert!(!manager.is_account_healthy_read_only("account-a"));
    manager.enable_account("account-a");
    assert!(manager.is_account_healthy_read_only("account-a"));
}

#[test]
fn record_success_does_not_clear_an_active_cooldown() {
    let now = Arc::new(AtomicU64::new(100));
    let manager = {
        let now = Arc::clone(&now);
        HealthManager::with_clock(move || now.load(Ordering::Relaxed) as f64)
    };
    manager.register_account(1, "account-a");
    manager.record_cooldown("account-a", BackoffReason::RateLimited, 60.0);
    assert!(!manager.is_account_healthy_read_only("account-a"));
    // An in-flight success for a different request must not re-admit an
    // account that is serving out a backoff.
    manager.record_success("account-a", None);
    assert!(
        !manager.is_account_healthy_read_only("account-a"),
        "a success must not clear a live cooldown"
    );
    now.store(160, Ordering::Relaxed);
    assert!(manager.is_account_healthy_read_only("account-a"));
    // Once the cooldown has expired a success still normalizes the record.
    manager.record_cooldown("account-a", BackoffReason::RateLimited, 60.0);
    now.store(400, Ordering::Relaxed);
    manager.record_success("account-a", None);
    let snapshot = manager.snapshot("account-a").expect("health");
    assert_eq!(snapshot.cooldown_until, 0.0);
}

#[test]
fn quarantine_is_exact_key_bounded_and_terminal_recovery_is_authoritative() {
    let quarantine = ModelQuarantine::default();
    let key = quarantine.key(
        "provider-a",
        "account-a",
        "model",
        Some("upstream"),
        "openai",
    );
    let sibling = quarantine.key(
        "provider-b",
        "account-a",
        "model",
        Some("upstream"),
        "openai",
    );
    let first = quarantine.record_observation(
        key.clone(),
        EvidenceProvenance::RuntimeHttp,
        "missing",
        Some(404),
        None,
        100.0,
    );
    assert_eq!(first.state, QuarantineState::Suspected);
    assert!(quarantine.is_model_quarantined(&key, 100.0));
    let second = quarantine.record_observation(
        key.clone(),
        EvidenceProvenance::RuntimeHttp,
        "missing",
        Some(404),
        None,
        101.0,
    );
    assert_eq!(second.state, QuarantineState::Quarantined);
    assert!(!quarantine.is_model_quarantined(&sibling, 101.0));
    assert!(quarantine.clear_exact_key(&key, "successful_request", 102.0));
    assert!(!quarantine.is_model_quarantined(&key, 102.0));
    let _ = quarantine.record_observation(
        key.clone(),
        EvidenceProvenance::RuntimeHttp,
        "missing",
        Some(404),
        None,
        103.0,
    );
    let terminal = quarantine
        .set_terminal_withdrawn(
            key.clone(),
            "catalog_absence",
            EvidenceProvenance::ProviderCatalog,
            104.0,
        )
        .expect("authoritative terminal state");
    assert_eq!(terminal.state, QuarantineState::TerminalWithdrawn);
    assert!(quarantine.is_model_quarantined(&key, 104.0));
    assert!(quarantine.clear_authoritative_reappearance(&key, 105.0));
    assert_eq!(
        quarantine.get_entry(&key).expect("audit row").state,
        QuarantineState::Healthy
    );
}

#[test]
fn authoritative_reappearance_lifts_a_terminal_withdrawal_by_account_and_model() {
    let quarantine = ModelQuarantine::default();
    let key = quarantine.key("openai", "acct-a", "gpt-x", None, "openai.chat.v1");
    quarantine
        .set_terminal_withdrawn(
            key.clone(),
            "catalog_absence",
            EvidenceProvenance::ProviderCatalog,
            10.0,
        )
        .expect("authoritative terminal state");
    // A terminal withdrawal has no expiry, so it outlives every clock tick.
    assert!(quarantine.is_model_quarantined(&key, 10.0));
    assert!(quarantine.is_model_quarantined(&key, 10_000.0));

    // A successful upstream call for the same account/model is authoritative
    // evidence the withdrawal is stale and must lift it.
    assert_eq!(
        quarantine.clear_authoritative_reappearance_for("acct-a", "gpt-x", 20.0),
        1
    );
    assert!(!quarantine.is_model_quarantined(&key, 20.0));
    assert_eq!(
        quarantine.get_entry(&key).expect("audit row").state,
        QuarantineState::Healthy
    );

    // An unrelated account or model must not clear someone else's withdrawal.
    let other = quarantine.key("openai", "acct-b", "gpt-x", None, "openai.chat.v1");
    quarantine
        .set_terminal_withdrawn(
            other.clone(),
            "catalog_absence",
            EvidenceProvenance::ProviderCatalog,
            21.0,
        )
        .expect("authoritative terminal state");
    assert_eq!(
        quarantine.clear_authoritative_reappearance_for("acct-a", "gpt-y", 22.0),
        0
    );
    assert!(quarantine.is_model_quarantined(&other, 22.0));
    assert_eq!(
        quarantine.clear_authoritative_reappearance_for("acct-b", "gpt-x", 23.0),
        1
    );
    assert!(!quarantine.is_model_quarantined(&other, 23.0));
}

#[tokio::test(flavor = "current_thread")]
async fn schema54_health_rows_round_trip_and_corrupt_state_fails_closed() {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations");
    database
        .call(|connection| {
            connection.execute_batch(include_str!(
                "../../tests/fixtures/database/schema54-routing-domain-seed.sql"
            ))
        })
        .await
        .expect("seed");
    let backoffs = AccountBackoffRepository::new(&database)
        .list_all(10)
        .await
        .expect("backoffs");
    assert_eq!(backoffs.len(), 2);
    assert_eq!(backoffs[0].reason, BackoffReason::RateLimited);
    let quarantines = ModelQuarantineRepository::new(&database)
        .list_all(10)
        .await
        .expect("quarantine");
    assert_eq!(quarantines.len(), 2);
    assert!(
        quarantines
            .iter()
            .any(|row| row.upstream_model_id.is_none())
    );
    database
        .call(|connection| {
            connection.execute("UPDATE model_quarantine SET state='corrupt' WHERE id=1", [])
        })
        .await
        .expect("corrupt row");
    assert!(
        ModelQuarantineRepository::new(&database)
            .list_all(10)
            .await
            .is_err()
    );
    database.close().await.expect("close");
}

#[tokio::test(flavor = "current_thread")]
async fn rust_health_writes_are_readable_by_python_sqlite() {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "eggpool-d005-{}-{}.sqlite3",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id,name,api_key_env,enabled,weight,provider_id) VALUES (1,'account-a','KEY',1,1.0,'provider-a')",
                [],
            )
        })
        .await
        .expect("account");
    let wall_now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs_f64();
    AccountBackoffRepository::new(&database)
        .upsert(&eggpool::health::AccountBackoffRecord {
            id: 0,
            account_id: 1,
            model_id: None,
            reason: BackoffReason::ProtocolError,
            status_code: Some(502),
            error_class: Some("protocol_error".into()),
            consecutive_failures: 1,
            backoff_until_epoch: Some(wall_now + 30.0),
            last_failure_epoch: wall_now,
            updated_epoch: wall_now,
        })
        .await
        .expect("backoff write");
    let quarantine = ModelQuarantine::default();
    let entry = quarantine.record_observation(
        quarantine.key("provider-a", "account-a", "model-rust", None, "openai"),
        EvidenceProvenance::RuntimeHttp,
        "model_unavailable",
        Some(404),
        Some("model_not_found".into()),
        wall_now,
    );
    ModelQuarantineRepository::new(&database)
        .upsert_entry(&entry)
        .await
        .expect("quarantine write");
    database.close().await.expect("close");
    let output = Command::new("python3")
        .args([
            "-c",
            "import sqlite3, sys; db=sqlite3.connect(sys.argv[1]); print(db.execute(\"SELECT reason FROM account_backoffs WHERE account_id=1\").fetchone()); print(db.execute(\"SELECT state, evidence_provenance FROM model_quarantine WHERE canonical_model_id='model-rust'\").fetchone())",
        ])
        .arg(&path)
        .output()
        .expect("Python is available");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("protocol_error"));
    assert!(stdout.contains("suspected"));
    fs::remove_file(path).expect("temporary database removed");
}

#[test]
fn backoff_hydration_uses_remaining_wall_duration_and_caps_it() {
    let now = Arc::new(AtomicU64::new(10));
    let manager = {
        let now = Arc::clone(&now);
        HealthManager::with_clock(move || now.load(Ordering::Relaxed) as f64)
    };
    manager.register_account(1, "account-a");
    let records = [eggpool::health::AccountBackoffRecord {
        id: 1,
        account_id: 1,
        model_id: None,
        reason: BackoffReason::RateLimited,
        status_code: Some(429),
        error_class: Some("rate_limit".into()),
        consecutive_failures: 2,
        backoff_until_epoch: Some(9_999.0),
        last_failure_epoch: 1.0,
        updated_epoch: 1.0,
    }];
    manager
        .hydrate_backoffs(&records, &BTreeMap::from([(1, "account-a".into())]), 10.0)
        .expect("hydrate");
    let snapshot = manager.snapshot("account-a").expect("health");
    assert!(snapshot.cooldown_until <= 1_810.0);
    assert!(snapshot.cooldown_until > 10.0);
}

#[tokio::test]
async fn production_generation_connects_the_health_manager_to_its_router() {
    // The production router used to be constructed without a health manager at
    // all, so no cooldown, circuit-breaker, or model-withdrawal effect ever
    // ran and the status projection reported nothing. This goes through the
    // real generation factory rather than a hand-built router.
    use eggpool::{
        Config,
        config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
        runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory},
    };

    let directory = tempfile::tempdir().expect("temporary health database");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("health.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('provider-a', 'https://provider-a.invalid', '[\"openai\"]')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("durable account rows insert");

    let mut config = Config::default();
    let mut provider = ProviderConfig {
        id: "provider-a".to_owned(),
        base_url: "https://provider-a.invalid".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(AccountConfig {
        name: "account-a".to_owned(),
        ..Default::default()
    });
    config.providers.insert("provider-a".to_owned(), provider);
    config.validate().expect("config validates");

    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config,
        "health-production-wiring".to_owned(),
        1,
    )
    .await
    .expect("generation prepares");
    let generation = candidate.transfer().expect("generation transfers");
    let router = generation.inference().router_handle();

    assert!(
        router.health_manager().is_some(),
        "the production router must carry a health manager"
    );
    let snapshots = router.health_snapshots();
    let account = snapshots
        .iter()
        .find(|snapshot| snapshot.account_name == "account-a")
        .expect("every routable account is registered with the health gate");
    assert_eq!(account.health_state, "healthy");
    assert_eq!(
        account.circuit.state,
        CircuitState::Closed,
        "a freshly registered account starts closed"
    );

    // Unregistered accounts are rejected by the gate, so registration is what
    // keeps a configured account routable rather than an accidental pass.
    let unregistered = HealthManager::new();
    assert!(!unregistered.is_model_healthy_read_only("account-a", "model-a"));

    generation.close().await;
    database.close().await.expect("database closes");
}

#[test]
fn the_policy_applies_its_base_escalation_and_cap() {
    // The policy is the only source of a live backoff duration: the first
    // failure takes the base delay, every consecutive failure doubles it up
    // to the consecutive-failure ceiling, and the result never leaves the
    // cap the policy declares.
    let quota = get_backoff_policy(BackoffReason::QuotaExhausted).expect("quota policy");
    assert_eq!(quota.base_delay, 300.0);
    assert_eq!(quota.cap, 1_800.0);
    assert_eq!(quota.max_consecutive, 3);
    assert_eq!(
        compute_backoff_seconds(BackoffReason::QuotaExhausted, 1, None, true),
        Some(300.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::QuotaExhausted, 2, None, true),
        Some(600.0)
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::QuotaExhausted, 3, None, true),
        Some(1_200.0)
    );
    // The fourth consecutive failure would be 2400 seconds, so the policy
    // cap holds it at 1800 and every further failure stays there.
    for rung in 4..=64 {
        assert_eq!(
            compute_backoff_seconds(BackoffReason::QuotaExhausted, rung, None, true),
            Some(1_800.0),
            "rung {rung} must not exceed the policy cap"
        );
    }
    // A reason whose policy declares no timed backoff has none at all.
    assert_eq!(
        compute_backoff_seconds(BackoffReason::AuthenticationFailed, 1, None, true),
        None
    );
    assert_eq!(
        compute_backoff_seconds(BackoffReason::Unknown, 1, None, true),
        None
    );
}

#[test]
fn every_written_reason_round_trips_through_its_stored_string() {
    // The durable writer serializes a reason with `as_str` and the durable
    // reader parses it back. A row written before the typed mapping existed
    // must stay readable and map to the same reason.
    let reasons = [
        BackoffReason::AuthenticationFailed,
        BackoffReason::QuotaExhausted,
        BackoffReason::RateLimited,
        BackoffReason::ModelUnavailable,
        BackoffReason::ConnectTimeout,
        BackoffReason::ConnectionFailure,
        BackoffReason::UpstreamServerError,
        BackoffReason::ProtocolError,
        BackoffReason::ContextLimitExceeded,
        BackoffReason::Unknown,
    ];
    for reason in reasons {
        let stored = reason.as_str();
        assert_eq!(
            BackoffReason::try_from(stored),
            Ok(reason),
            "{stored} must round-trip to the reason it was written from"
        );
    }
    // A value outside the vocabulary is not a reason: it fails closed instead
    // of being normalized into one.
    assert!(BackoffReason::try_from("not-a-reason").is_err());
}

#[tokio::test(flavor = "current_thread")]
async fn a_policy_derived_deadline_survives_a_durable_write() {
    let directory = tempfile::tempdir().expect("temporary health database");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("health.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id,name,api_key_env,enabled,weight,provider_id) \
                 VALUES (1,'account-a','KEY',1,1.0,'provider-a')",
                [],
            )
        })
        .await
        .expect("account row");
    let wall_now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs_f64();
    // The deadline the policy derives for the first quota failure.
    let delay = compute_backoff_seconds(BackoffReason::QuotaExhausted, 1, None, true)
        .expect("a quota failure has a policy delay");
    let deadline = wall_now + delay;
    let backoffs = AccountBackoffRepository::new(&database);
    backoffs
        .upsert(&eggpool::health::AccountBackoffRecord {
            id: 0,
            account_id: 1,
            model_id: None,
            reason: BackoffReason::QuotaExhausted,
            status_code: Some(402),
            error_class: Some("quota_exhausted".into()),
            consecutive_failures: 1,
            backoff_until_epoch: Some(deadline),
            last_failure_epoch: wall_now,
            updated_epoch: wall_now,
        })
        .await
        .expect("backoff write");
    let rows = backoffs.list_all(10).await.expect("backoff rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].reason, BackoffReason::QuotaExhausted);
    let stored = rows[0]
        .backoff_until_epoch
        .expect("a timed reason keeps its deadline");
    assert!(
        stored >= deadline - 0.001,
        "a policy-derived deadline within the cap must not be shortened by the write: {stored} < {deadline}"
    );
    // The durable ceiling is the policy's own cap, so a deadline beyond it is
    // bounded rather than persisted as an unbounded suppression.
    let beyond = wall_now + delay + 10_000.0;
    backoffs
        .upsert(&eggpool::health::AccountBackoffRecord {
            id: 0,
            account_id: 1,
            model_id: None,
            reason: BackoffReason::QuotaExhausted,
            status_code: Some(402),
            error_class: Some("quota_exhausted".into()),
            consecutive_failures: 1,
            backoff_until_epoch: Some(beyond),
            last_failure_epoch: wall_now,
            updated_epoch: wall_now,
        })
        .await
        .expect("backoff write");
    let rows = backoffs.list_all(10).await.expect("backoff rows");
    let stored = rows[0]
        .backoff_until_epoch
        .expect("a timed reason keeps its deadline");
    assert!(
        stored
            <= wall_now
                + get_backoff_policy(BackoffReason::QuotaExhausted)
                    .expect("quota policy")
                    .cap
                + 1.0,
        "the durable deadline must stay inside the policy cap: {stored}"
    );
    database.close().await.expect("database closes");
}

#[test]
fn durable_backoff_sync_clears_stale_local_effects_and_keeps_operator_state() {
    let now = Arc::new(AtomicU64::new(100));
    let manager = {
        let now = Arc::clone(&now);
        HealthManager::with_clock(move || now.load(Ordering::Relaxed) as f64)
    };
    manager.register_account(1, "account-a");
    manager.disable_model("account-a", "model-stale", Some(300.0));
    manager.record_cooldown("account-a", BackoffReason::RateLimited, 300.0);
    let account_names = BTreeMap::from([(1, "account-a".into())]);
    let records = [eggpool::health::AccountBackoffRecord {
        id: 1,
        account_id: 1,
        model_id: Some("model-durable".into()),
        reason: BackoffReason::ModelUnavailable,
        status_code: Some(404),
        error_class: None,
        consecutive_failures: 2,
        backoff_until_epoch: Some(160.0),
        last_failure_epoch: 100.0,
        updated_epoch: 100.0,
    }];
    manager
        .sync_backoffs(&records, &account_names, 100.0)
        .expect("durable sync");
    let snapshot = manager.snapshot("account-a").expect("health");
    assert!(!snapshot.disabled_models.contains_key("model-stale"));
    assert_eq!(
        snapshot
            .disabled_models
            .get("model-durable")
            .copied()
            .flatten(),
        Some(160.0)
    );
    assert_eq!(snapshot.health_state, "healthy");
    assert_eq!(snapshot.cooldown_until, 0.0);
    assert_eq!(manager.model_failure_count("account-a", "model-durable"), 2);
    // Empty durable truth clears the effect another node cleared.
    manager
        .sync_backoffs(&[], &account_names, 100.0)
        .expect("durable sync");
    let snapshot = manager.snapshot("account-a").expect("health");
    assert!(snapshot.disabled_models.is_empty());
    // An operator disable is outside the durable writer's vocabulary and
    // must survive a refresh.
    manager.disable_account("account-a", "operator", Some(60.0));
    manager
        .sync_backoffs(&[], &account_names, 100.0)
        .expect("durable sync");
    let snapshot = manager.snapshot("account-a").expect("health");
    assert_eq!(snapshot.disabled_reason, "operator");
    assert_eq!(snapshot.health_state, "operator");
    assert!(!snapshot.is_healthy);
    // An authentication disable is durable-backed and clears when gone.
    manager.disable_account("account-a", "authentication_failed", None);
    manager
        .sync_backoffs(&[], &account_names, 100.0)
        .expect("durable sync");
    let snapshot = manager.snapshot("account-a").expect("health");
    assert!(snapshot.disabled_reason.is_empty());
    assert!(snapshot.is_healthy);
    assert_eq!(snapshot.health_state, "healthy");
}

#[test]
fn quarantine_sync_replaces_stale_entries_and_drops_healthy_rows() {
    let quarantine = ModelQuarantine::default();
    let stale_key = quarantine.key("provider-a", "account-a", "model-stale", None, "openai");
    quarantine.record_observation(
        stale_key.clone(),
        EvidenceProvenance::RuntimeHttp,
        "upstream_server_error",
        None,
        None,
        100.0,
    );
    assert!(quarantine.is_model_quarantined(&stale_key, 100.0));
    let durable_key = quarantine.key("provider-a", "account-a", "model-durable", None, "openai");
    let healthy_key = quarantine.key("provider-a", "account-a", "model-healthy", None, "openai");
    let mut durable = BTreeMap::new();
    for (key, state) in [
        (&durable_key, QuarantineState::Quarantined),
        (&healthy_key, QuarantineState::Healthy),
    ] {
        let expiry = (state == QuarantineState::Quarantined).then_some(200.0);
        durable.insert(
            key.clone(),
            QuarantineEntry {
                key: key.clone(),
                state,
                evidence_provenance: EvidenceProvenance::RuntimeHttp,
                reason: "upstream_server_error".into(),
                first_observed: 90.0,
                last_observed: 100.0,
                observation_count: 2,
                expiry,
                cleared_at: None,
                clear_reason: None,
                last_status_code: None,
                last_error_class: None,
            },
        );
    }
    quarantine.replace_entries(durable, 100.0);
    assert!(!quarantine.is_model_quarantined(&stale_key, 100.0));
    assert!(quarantine.is_model_quarantined(&durable_key, 100.0));
    assert!(!quarantine.is_model_quarantined(&healthy_key, 100.0));
    quarantine.replace_entries(BTreeMap::new(), 100.0);
    assert!(!quarantine.is_model_quarantined(&durable_key, 100.0));
}

#[tokio::test(flavor = "current_thread")]
async fn backoff_hydration_and_sync_read_beyond_the_inspection_limit() {
    let directory = tempfile::tempdir().expect("temporary health database");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("health-backoffs.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id,name,api_key_env,enabled,weight,provider_id) \
                 VALUES (1,'account-a','KEY',1,1.0,'provider-a')",
                [],
            )
        })
        .await
        .expect("account row");
    let mut insert = String::from(
        "INSERT INTO account_backoffs (account_id, model_id, reason, status_code, error_class, consecutive_failures, backoff_until, last_failure_at, updated_at) VALUES ",
    );
    for index in 0..5_001 {
        if index > 0 {
            insert.push(',');
        }
        insert.push_str(&format!(
            "(1,'model-{index:05}','rate_limited',429,NULL,1,'1300','1000','1000')"
        ));
    }
    database
        .call(move |connection| connection.execute_batch(&insert))
        .await
        .expect("5,001 durable backoff rows insert");
    let repository = AccountBackoffRepository::new(&database);
    assert_eq!(
        repository
            .list_all(5_000)
            .await
            .expect("bounded listing")
            .len(),
        5_000,
        "the bounded inspection API keeps its documented limit"
    );
    let account_names = BTreeMap::from([(1_i64, "account-a".to_owned())]);
    let hydrated_manager = HealthManager::with_clock(|| 1000.0);
    hydrated_manager.register_account(1, "account-a");
    let (hydrated, skipped) = repository
        .hydrate_into(&hydrated_manager, &account_names, 1000.0)
        .await
        .expect("complete hydration succeeds");
    assert_eq!(hydrated, 5_001, "every durable backoff row hydrates");
    assert_eq!(skipped, 0);
    let snapshot = hydrated_manager
        .snapshot("account-a")
        .expect("hydrated account health");
    assert_eq!(
        snapshot.disabled_models.len(),
        5_001,
        "no durable backoff row is dropped or cleared by truncation"
    );
    assert!(snapshot.disabled_models.contains_key("model-00000"));
    assert!(snapshot.disabled_models.contains_key("model-05000"));

    let synced_manager = HealthManager::with_clock(|| 1000.0);
    synced_manager.register_account(1, "account-a");
    repository
        .sync_into(&synced_manager, &account_names, 1000.0)
        .await
        .expect("complete sync succeeds");
    let synced = synced_manager
        .snapshot("account-a")
        .expect("synced account health");
    assert_eq!(
        synced.disabled_models.len(),
        5_001,
        "visibility sync sees the complete durable table"
    );
    database.close().await.expect("database closes");
}

#[tokio::test(flavor = "current_thread")]
async fn quarantine_sync_reads_active_rows_beyond_the_inspection_limit() {
    let directory = tempfile::tempdir().expect("temporary health database");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("health-quarantine.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    let mut insert = String::from(
        "INSERT INTO model_quarantine (provider_id, account_id, canonical_model_id, upstream_model_id, upstream_protocol, state, evidence_provenance, reason, first_observed, last_observed, observation_count, expiry) VALUES ",
    );
    for index in 0..4_001 {
        if index > 0 {
            insert.push(',');
        }
        // The oldest active row sorts last under the old last_observed DESC
        // bounded read, so the old LIMIT dropped it first.
        let last_observed = if index == 0 {
            "2000-01-01 00:00:00"
        } else {
            "2020-01-01 00:00:00"
        };
        insert.push_str(&format!(
            "('provider-a','account-a','active-{index:05}',NULL,'openai','quarantined','runtime_http','upstream_server_error','{last_observed}','{last_observed}',2,'2999-01-01 00:00:00')"
        ));
    }
    for index in 0..1_001 {
        insert.push(',');
        insert.push_str(&format!(
            "('provider-a','account-a','healthy-{index:05}',NULL,'openai','healthy','runtime_http','cleared','2030-01-01 00:00:00','2030-01-01 00:00:00',1,NULL)"
        ));
    }
    database
        .call(move |connection| connection.execute_batch(&insert))
        .await
        .expect("4,001 active and 1,001 healthy quarantine rows insert");
    let repository = ModelQuarantineRepository::new(&database);
    assert_eq!(
        repository
            .list_all(5_000)
            .await
            .expect("bounded listing")
            .len(),
        5_000,
        "the bounded inspection API keeps its documented limit"
    );
    let quarantine = ModelQuarantine::default();
    let active = repository
        .sync_into(&quarantine, 1000.0)
        .await
        .expect("complete quarantine sync succeeds");
    assert_eq!(
        active, 4_001,
        "every active durable quarantine row is restored"
    );
    let oldest = quarantine.key("provider-a", "account-a", "active-00000", None, "openai");
    let newest = quarantine.key("provider-a", "account-a", "active-04000", None, "openai");
    let healthy = quarantine.key("provider-a", "account-a", "healthy-00000", None, "openai");
    assert!(
        quarantine.is_model_quarantined(&oldest, 1000.0),
        "the oldest active row survives the complete visibility read"
    );
    assert!(quarantine.is_model_quarantined(&newest, 1000.0));
    assert!(
        !quarantine.is_model_quarantined(&healthy, 1000.0),
        "healthy rows remain audit rows and do not gate routing"
    );
    assert!(
        quarantine.get_entry(&healthy).is_none(),
        "healthy rows are not retained in the in-memory quarantine map"
    );
    database.close().await.expect("database closes");
}
