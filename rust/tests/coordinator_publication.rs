use std::{
    collections::BTreeSet,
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
    coordinator::{
        DurableFinalizer, FinalizationData, FinalizationOutcome, PublicationError,
        PublicationFaultInjector, PublicationInput, PublicationOutcome, PublicationService,
        PublicationStage,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    identity::{AttributedRequestKind, AuthenticatedPrincipal, PrincipalKind},
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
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
        .expect("canonical migrations apply");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)\n\
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)\n\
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
    config.validate().expect("fixture config validates");
    let registry = AccountRegistry::from_config(
        &config,
        &[Account {
            id: 1,
            name: "account-a".into(),
            api_key_env: "UNUSED".into(),
            enabled: true,
            weight: 1.0,
            provider_id: "provider-a".into(),
        }],
        &CredentialStore::default(),
    )
    .expect("registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("account-a", "provider-a");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("account-a", "provider-a", &[model], true, true)
        .expect("catalog model");
    let estimator = QuotaEstimator::new([AccountQuota::new("account-a")]);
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

fn facts() -> RoutingRequestFacts {
    let mut facts = RoutingRequestFacts::new("model-a");
    facts.requested_protocol = Some("openai".into());
    facts.client_protocol = Some("openai".into());
    facts.projected_tokens = 42;
    facts
}

async fn claim(fixture: &Fixture) -> eggpool::routing::SelectionClaim {
    fixture
        .router
        .select_and_claim(&facts(), &BTreeSet::new())
        .await
        .expect("claim succeeds")
        .expect("fixture has a candidate")
}

async fn row_counts(database: &Database) -> (i64, i64, i64, i64) {
    database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT COUNT(*) FROM requests", [], |row| row.get(0))?,
                connection.query_row("SELECT COUNT(*) FROM request_attempts", [], |row| {
                    row.get(0)
                })?,
                connection.query_row("SELECT COUNT(*) FROM reservations", [], |row| row.get(0))?,
                connection.query_row("SELECT COUNT(*) FROM routing_decisions", [], |row| {
                    row.get(0)
                })?,
            ))
        })
        .await
        .expect("row counts")
}

fn input(attempt_number: i64) -> PublicationInput {
    PublicationInput::new("proxy-c002", "openai", "openai", false, attempt_number)
}

async fn set_fixture_tariff(fixture: &Fixture, free: bool) {
    let price = eggpool::billing::tariff::TariffPrice {
        provider_id: "provider-a".to_owned(),
        model_id: "model-a".to_owned(),
        input_price: if free { 0 } else { 1_000_000 },
        output_price: if free { 0 } else { 1_000_000 },
        cache_read_price: 0,
        cache_write_price: 0,
        free,
    };
    eggpool::billing::tariff::set_path(&fixture.database, price, "test-admin")
        .await
        .expect("fixture tariff installs");
}

async fn add_users(fixture: &Fixture, users: &[(&str, &str)]) {
    let users = users
        .iter()
        .map(|(id, role)| (id.to_string(), role.to_string()))
        .collect::<Vec<_>>();
    fixture
        .database
        .call(move |connection| {
            for (id, role) in users {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                     VALUES (?1, ?1, ?1, ?2, 'hash')",
                    (id.as_str(), role.as_str()),
                )?;
            }
            Ok(())
        })
        .await
        .expect("budget users insert");
}

fn hard_token_input(proxy_request_id: &str) -> PublicationInput {
    let mut input = PublicationInput::new(proxy_request_id, "openai", "openai", false, 1);
    input.budget_proof = Some(eggpool::user_budget::BudgetProof {
        input_worst_case_tokens: 42,
        requested_output_tokens: Some(8),
        tariff_microdollars_per_million_tokens: None,
    });
    input
}

fn member_attribution(user_id: &str) -> eggpool::identity::RequestAttribution {
    AuthenticatedPrincipal {
        user_id: Some(user_id.to_owned()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::BrowserSession,
    }
    .request_attribution()
}

async fn budget_limited_request(
    fixture: &Fixture,
    service: &PublicationService,
    user_id: &str,
    proxy_request_id: &str,
) -> Result<PublicationOutcome, PublicationError> {
    service
        .publish_attributed(
            claim(fixture).await,
            hard_token_input(proxy_request_id),
            Some(member_attribution(user_id)),
        )
        .await
}

#[tokio::test]
async fn publication_commits_all_rows_and_converts_the_claim_once() {
    let fixture = fixture().await;
    let service = PublicationService::new(fixture.database.clone());
    let outcome = service
        .publish(claim(&fixture).await, input(1))
        .await
        .expect("publication succeeds");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("expected a new publication");
    };
    assert_eq!(published.identity.proxy_request_id, "proxy-c002");
    assert_eq!(published.identity.attempt_number, 1);
    assert!(published.receipt.pending_request_added);
    assert!(published.receipt.pending_tokens_added);
    assert!(published.receipt.pending_load_converted);
    assert!(published.receipt.quota_reservation_added);
    assert!(published.receipt.routing_decision_persisted);
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    let snapshot = fixture.estimator.snapshot(&["account-a".into()]);
    assert_eq!(snapshot["account-a"].pending_requests, 0);
    assert_eq!(snapshot["account-a"].reserved_requests, 1);

    published
        .claim
        .release_active_claim()
        .expect("later lifecycle can release the converted claim");
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    fixture.database.close().await.expect("database closes");
}

/// An unfunded admission is refused before the request row exists.
///
/// The refusal is decided inside the publication transaction against the
/// account's own ledger position, so the rollback leaves no request row, no
/// attempt row, and no reservation, and the router's claim is released rather
/// than left holding quota for a request that was never admitted.
#[tokio::test]
async fn an_unfunded_admission_writes_no_request_and_consumes_no_attempt() {
    let fixture = fixture().await;
    set_fixture_tariff(&fixture, false).await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('user-1', 'Member One', 'member one', 'member', 'hash')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("member row inserts");
    let service =
        PublicationService::new(fixture.database.clone()).with_accounting(true, Some(20_000_000));
    let attribution = AuthenticatedPrincipal {
        user_id: Some("user-1".into()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::BrowserSession,
    }
    .request_attribution();
    let error = service
        .publish_attributed(claim(&fixture).await, input(1), Some(attribution))
        .await
        .expect_err("an account with no balance cannot be admitted");
    assert!(
        matches!(
            error,
            PublicationError::InsufficientFunds {
                topup_hint_microdollars: Some(20_000_000)
            }
        ),
        "expected the funding refusal, got {error:?}"
    );
    assert_eq!(
        row_counts(&fixture.database).await,
        (0, 0, 0, 0),
        "the refusal rolls back every publication row, including the routing decision"
    );
    assert_eq!(
        fixture.router.active_request_count("account-a"),
        0,
        "the refused request releases its claim"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn explicit_free_tariff_admits_a_member_with_no_ledger_balance() {
    let fixture = fixture().await;
    set_fixture_tariff(&fixture, true).await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('free-user', 'Free User', 'free user', 'member', 'hash')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("member row inserts");
    let attribution = AuthenticatedPrincipal {
        user_id: Some("free-user".into()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::BrowserSession,
    }
    .request_attribution();
    let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
    let outcome = service
        .publish_attributed(claim(&fixture).await, input(1), Some(attribution))
        .await
        .expect("explicit free tariff admits without member balance");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("free request is newly published");
    };
    let split = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT plan_microdollars, prepaid_microdollars, state \
                 FROM billing_reservation_splits WHERE account_id = 'free-user'",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
        })
        .await
        .expect("free split persists");
    assert_eq!(split, (0, 0, "active".to_owned()));
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    published
        .claim
        .release_active_claim()
        .expect("free request claim releases");
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn explicit_free_admission_retains_hard_per_user_usage_holds() {
    let fixture = fixture().await;
    set_fixture_tariff(&fixture, true).await;
    fixture
        .estimator
        .set_account_model_override("account-a", "model-a", 1.0, 1.0);
    add_users(
        &fixture,
        &[("budget-admin", "admin"), ("budget-member", "member")],
    )
    .await;
    eggpool::user_budget::UserBudgetService::new(fixture.database.clone())
        .set_rule(
            "budget-admin",
            "budget-member",
            None,
            eggpool::user_budget::BudgetWindow::Day,
            eggpool::user_budget::BudgetLimits {
                tokens: Some(150),
                enforcement: eggpool::user_budget::BudgetEnforcement::Hard,
                ..Default::default()
            },
        )
        .await
        .expect("hard user token ceiling sets");

    let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
    let first = budget_limited_request(&fixture, &service, "budget-member", "free-user-budget-1")
        .await
        .expect("first free request is within the hard budget");
    let PublicationOutcome::Published(first) = first else {
        panic!("first free request publishes");
    };
    let user_hold = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT held_tokens, held_microdollars FROM user_budget_reservations \
                 WHERE user_id = 'budget-member'",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
        })
        .await
        .expect("user budget hold reads");
    assert_eq!(user_hold.0, 100, "hard token hold remains in place");
    assert!(user_hold.1 > 0, "projected upstream cost remains held");
    let split = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT plan_microdollars, prepaid_microdollars FROM billing_reservation_splits \
                 WHERE account_id = 'budget-member'",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
        })
        .await
        .expect("zero member ledger split reads");
    assert_eq!(split, (0, 0));
    first
        .claim
        .release_active_claim()
        .expect("claim releases without removing the budget hold");

    assert!(matches!(
        budget_limited_request(&fixture, &service, "budget-member", "free-user-budget-2",).await,
        Err(PublicationError::BudgetExceeded)
    ));
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn explicit_free_admission_retains_hard_instance_usage_holds() {
    let fixture = fixture().await;
    set_fixture_tariff(&fixture, true).await;
    fixture
        .estimator
        .set_account_model_override("account-a", "model-a", 1.0, 1.0);
    add_users(
        &fixture,
        &[
            ("budget-admin", "admin"),
            ("instance-member-a", "member"),
            ("instance-member-b", "member"),
        ],
    )
    .await;
    eggpool::instance_budget::InstanceBudgetService::new(fixture.database.clone())
        .set_rule(
            "budget-admin",
            Some("model-a"),
            eggpool::user_budget::BudgetWindow::Day,
            eggpool::user_budget::BudgetLimits {
                tokens: Some(150),
                enforcement: eggpool::user_budget::BudgetEnforcement::Hard,
                ..Default::default()
            },
        )
        .await
        .expect("hard instance token ceiling sets");

    let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
    let first = budget_limited_request(
        &fixture,
        &service,
        "instance-member-a",
        "free-instance-budget-1",
    )
    .await
    .expect("first free request is within the instance budget");
    let PublicationOutcome::Published(first) = first else {
        panic!("first free request publishes");
    };
    let instance_hold = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT held_tokens, held_microdollars FROM instance_budget_reservations \
                 WHERE status = 'active'",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
        })
        .await
        .expect("instance budget hold reads");
    assert_eq!(instance_hold.0, 100, "hard token hold remains in place");
    assert!(instance_hold.1 > 0, "projected upstream cost remains held");
    first
        .claim
        .release_active_claim()
        .expect("claim releases without removing the instance hold");

    assert!(matches!(
        budget_limited_request(
            &fixture,
            &service,
            "instance-member-b",
            "free-instance-budget-2",
        )
        .await,
        Err(PublicationError::BudgetExceeded)
    ));
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn unpriced_admission_is_refused_transactionally_and_releases_the_claim() {
    let fixture = fixture().await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('unpriced-user', 'Unpriced User', 'unpriced user', 'member', 'hash')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("member row inserts");
    let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
    let error = service
        .publish_attributed(
            claim(&fixture).await,
            input(1),
            Some(
                AuthenticatedPrincipal {
                    user_id: Some("unpriced-user".into()),
                    credential_id: None,
                    role: Some("member".into()),
                    scopes: vec!["inference".into()],
                    auth_epoch: Some(1),
                    kind: PrincipalKind::BrowserSession,
                }
                .request_attribution(),
            ),
        )
        .await
        .expect_err("accounting fails closed without a tariff row");
    assert!(matches!(error, PublicationError::ModelNotPriced));
    assert_eq!(row_counts(&fixture.database).await, (0, 0, 0, 0));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert!(!error.to_string().contains("unpriced-user"));
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn unpriced_admission_remains_unaffected_when_accounting_is_disabled() {
    let fixture = fixture().await;
    let service = PublicationService::new(fixture.database.clone());
    let outcome = service
        .publish(claim(&fixture).await, input(1))
        .await
        .expect("billing-disabled publication does not require a tariff");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request is newly published");
    };
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    published
        .claim
        .release_active_claim()
        .expect("claim releases");
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn publication_persists_owner_and_rejects_cross_user_request_id_replay() {
    let fixture = fixture().await;
    fixture
        .database
        .call(|connection| {
            for (user_id, username, credential_id) in [
                ("user-a", "user-a", "credential-a"),
                ("user-b", "user-b", "credential-b"),
            ] {
                connection.execute(
                    "INSERT INTO users\
                     (id, username, normalized_username, role, password_hash)\
                     VALUES (?1, ?2, ?2, 'member', 'test-hash')",
                    (user_id, username),
                )?;
                connection.execute(
                    "INSERT INTO user_credentials\
                     (id, user_id, label, selector, digest)\
                     VALUES (?1, ?2, 'test', ?1, 'test-digest')",
                    (credential_id, user_id),
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let service = PublicationService::new(fixture.database.clone());
    let attribution = AuthenticatedPrincipal {
        user_id: Some("user-a".into()),
        credential_id: Some("credential-a".into()),
        role: Some("agent".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution();
    let outcome = service
        .publish_attributed(claim(&fixture).await, input(1), Some(attribution))
        .await
        .expect("attributed publication succeeds");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("expected a new publication");
    };
    assert_eq!(published.identity.user_id.as_deref(), Some("user-a"));
    assert_eq!(
        published.identity.credential_id.as_deref(),
        Some("credential-a")
    );
    assert_eq!(published.identity.auth_epoch, Some(1));
    assert_eq!(
        published.identity.request_kind,
        AttributedRequestKind::Logical
    );

    let persisted = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT user_id, credential_id, auth_epoch, principal_kind, request_kind \
                 FROM requests WHERE proxy_request_id = 'proxy-c002'",
                [],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
        })
        .await
        .unwrap();
    assert_eq!(
        persisted,
        (
            Some("user-a".into()),
            Some("credential-a".into()),
            Some(1),
            "agent_token".into(),
            "logical".into()
        )
    );

    let other_user = AuthenticatedPrincipal {
        user_id: Some("user-b".into()),
        credential_id: Some("credential-b".into()),
        role: Some("agent".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution();
    let replay = service
        .publish_attributed(claim(&fixture).await, input(1), Some(other_user))
        .await;
    assert!(matches!(
        replay,
        Err(PublicationError::DuplicateConflict { .. })
    ));

    published
        .claim
        .release_active_claim()
        .expect("claim release succeeds");
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn selector_publication_keeps_user_owner_and_parent_link() {
    let fixture = fixture().await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users\
                 (id, username, normalized_username, role, password_hash)\
                 VALUES ('user-a', 'user-a', 'user-a', 'member', 'test-hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_credentials\
                 (id, user_id, label, selector, digest)\
                 VALUES ('credential-a', 'user-a', 'test', 'selector-a', 'test-digest')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let attribution = AuthenticatedPrincipal {
        user_id: Some("user-a".into()),
        credential_id: Some("credential-a".into()),
        role: Some("agent".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .selector_attribution("parent-proxy-id");
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(claim(&fixture).await, input(1), Some(attribution))
        .await
        .expect("selector publication succeeds");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("expected a new publication");
    };
    assert_eq!(published.identity.user_id.as_deref(), Some("user-a"));
    assert_eq!(
        published.identity.request_kind,
        AttributedRequestKind::InternalSelector
    );
    assert_eq!(
        published.identity.parent_proxy_request_id.as_deref(),
        Some("parent-proxy-id")
    );
    let persisted = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT user_id, request_kind, parent_proxy_request_id \
                 FROM requests WHERE proxy_request_id = 'proxy-c002'",
                [],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
        })
        .await
        .unwrap();
    assert_eq!(
        persisted,
        (
            Some("user-a".into()),
            "internal_selector".into(),
            Some("parent-proxy-id".into())
        )
    );
    published
        .claim
        .release_active_claim()
        .expect("claim release");
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn principal_epoch_or_credential_revocation_before_publication_fails_closed() {
    let fixture = fixture().await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users\
                 (id, username, normalized_username, role, password_hash)\
                 VALUES ('user-a', 'user-a', 'user-a', 'member', 'test-hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_credentials\
                 (id, user_id, label, selector, digest)\
                 VALUES ('credential-a', 'user-a', 'test', 'selector-a', 'test-digest')",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let attribution = AuthenticatedPrincipal {
        user_id: Some("user-a".into()),
        credential_id: Some("credential-a".into()),
        role: Some("agent".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution();
    let claim = claim(&fixture).await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE user_credentials SET revoked_at = CURRENT_TIMESTAMP \
                 WHERE id = 'credential-a'",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let result = PublicationService::new(fixture.database.clone())
        .publish_attributed(claim, input(1), Some(attribution))
        .await;
    assert!(matches!(result, Err(PublicationError::PrincipalChanged)));
    assert_eq!(row_counts(&fixture.database).await, (0, 0, 0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn every_precommit_failure_rolls_back_the_complete_publication() {
    for stage in [
        PublicationStage::Validation,
        PublicationStage::RequestInsert,
        PublicationStage::ReservationInsert,
        PublicationStage::AttemptInsert,
        PublicationStage::RoutingDecisionInsert,
        PublicationStage::BeforeCommit,
    ] {
        let fixture = fixture().await;
        let injector = PublicationFaultInjector::fail_once_at(stage);
        let service =
            PublicationService::new(fixture.database.clone()).with_fault_injector(injector);
        let error = service
            .publish(claim(&fixture).await, input(1))
            .await
            .expect_err("injected failure must reject publication");
        assert!(matches!(error, PublicationError::Injected { stage: actual } if actual == stage));
        assert_eq!(row_counts(&fixture.database).await, (0, 0, 0, 0));
        assert_eq!(fixture.router.active_request_count("account-a"), 0);
        let snapshot = fixture.estimator.snapshot(&["account-a".into()]);
        assert_eq!(snapshot["account-a"].pending_requests, 0);
        assert_eq!(snapshot["account-a"].reserved_requests, 0);
        fixture.database.close().await.expect("database closes");
    }
}

#[tokio::test]
async fn duplicate_attempt_observes_existing_identity_without_row_fanout() {
    let fixture = fixture().await;
    let service = PublicationService::new(fixture.database.clone());
    let first = service
        .publish(claim(&fixture).await, input(1))
        .await
        .expect("first publication");
    let PublicationOutcome::Published(first) = first else {
        panic!("first publication must be new");
    };
    first
        .claim
        .release_active_claim()
        .expect("release first claim");

    let second = service
        .publish(claim(&fixture).await, input(1))
        .await
        .expect("duplicate observes existing publication");
    let PublicationOutcome::AlreadyPublished(identity) = second else {
        panic!("second publication must observe the first");
    };
    assert_eq!(*identity, first.identity);
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn later_attempt_reuses_the_pending_request_without_creating_a_parent() {
    let fixture = fixture().await;
    let service = PublicationService::new(fixture.database.clone());
    let first = service
        .publish(claim(&fixture).await, input(1))
        .await
        .expect("first publication");
    let PublicationOutcome::Published(first) = first else {
        panic!("first publication must be new");
    };
    DurableFinalizer::new(fixture.database.clone())
        .finalize_failed_attempt(
            &first.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                release_reason: Some("retryable".into()),
                ..FinalizationData::default()
            },
            Some(first.claim),
        )
        .await
        .expect("finalize first attempt before retry");

    let second = service
        .publish(claim(&fixture).await, input(2))
        .await
        .expect("retry publication");
    let PublicationOutcome::Published(second) = second else {
        panic!("retry publication must create a second attempt");
    };
    assert_eq!(second.identity.db_request_id, first.identity.db_request_id);
    assert_eq!(second.identity.attempt_number, 2);
    assert_eq!(row_counts(&fixture.database).await, (1, 2, 2, 2));
    second
        .claim
        .release_active_claim()
        .expect("release second claim");
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn postcommit_interruption_retains_identity_and_compensates_idempotently() {
    let fixture = fixture().await;
    let injector = PublicationFaultInjector::fail_once_at(PublicationStage::AfterCommit);
    let service = PublicationService::new(fixture.database.clone()).with_fault_injector(injector);
    let error = service
        .publish(claim(&fixture).await, input(1))
        .await
        .expect_err("post-commit interruption is surfaced");
    let PublicationError::PostCommit { mut interruption } = error else {
        panic!("expected retained post-commit identity");
    };
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));
    service
        .compensate_post_commit(&mut interruption)
        .await
        .expect("compensation converges");
    service
        .compensate_post_commit(&mut interruption)
        .await
        .expect("repeated compensation remains idempotent");
    let state = fixture
        .database
        .call(|connection| {
            Ok((
                connection.query_row(
                    "SELECT completed_at IS NOT NULL FROM request_attempts",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row("SELECT status FROM reservations", [], |row| {
                    row.get::<_, String>(0)
                })?,
            ))
        })
        .await
        .expect("compensated rows read");
    assert_eq!(state, (1, "released".to_owned()));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn cancelling_the_waiter_cannot_strand_a_claim_or_durable_rows() {
    let fixture = fixture().await;
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let injector = PublicationFaultInjector::block_once_at(
        PublicationStage::BeforeCommit,
        Arc::clone(&barrier),
        Arc::clone(&entered),
    );
    let service = PublicationService::new(fixture.database.clone()).with_fault_injector(injector);
    let pending_claim = claim(&fixture).await;
    let task = tokio::spawn({
        let service = service.clone();
        async move { service.publish(pending_claim, input(1)).await }
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        while !entered.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("publication reaches the BeforeCommit barrier");
    task.abort();
    barrier.wait();

    let released = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if fixture.router.active_request_count("account-a") == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await;
    if released.is_err() {
        let counts = row_counts(&fixture.database).await;
        let reservation_status = if counts.2 == 1 {
            fixture
                .database
                .call(|connection| {
                    connection.query_row("SELECT status FROM reservations", [], |row| {
                        row.get::<_, String>(0)
                    })
                })
                .await
                .expect("reservation status")
        } else {
            "none".to_owned()
        };
        panic!(
            "publication compensation did not release the claim: active_request_count={}, row_counts={counts:?}, reservation_status={reservation_status:?}, before_commit_entered={}",
            fixture.router.active_request_count("account-a"),
            entered.load(Ordering::Acquire),
        );
    }
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    let counts = row_counts(&fixture.database).await;
    assert!(counts == (0, 0, 0, 0) || counts == (1, 1, 1, 1));
    if counts == (1, 1, 1, 1) {
        let status = fixture
            .database
            .call(|connection| {
                connection.query_row("SELECT status FROM reservations", [], |row| {
                    row.get::<_, String>(0)
                })
            })
            .await
            .expect("reservation status");
        assert_eq!(status, "released");
    }
    fixture.database.close().await.expect("database closes");
}

struct ExclusionFixture {
    database: Database,
    router: RoutingRouter,
}

async fn exclusion_fixture() -> ExclusionFixture {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("canonical migrations apply");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)\n\
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)\n\
                 VALUES (2, 'account-b', 'UNUSED', 0, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)\n\
                 VALUES (3, 'account-c', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)\n\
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
    for (name, enabled) in [
        ("account-a", true),
        ("account-b", false),
        ("account-c", true),
    ] {
        provider.accounts.push(eggpool::config::AccountConfig {
            name: name.into(),
            enabled,
            ..Default::default()
        });
    }
    config.providers.insert("provider-a".into(), provider);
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
                api_key_env: "UNUSED".into(),
                enabled: false,
                weight: 1.0,
                provider_id: "provider-a".into(),
            },
            Account {
                id: 3,
                name: "account-c".into(),
                api_key_env: "UNUSED".into(),
                enabled: true,
                weight: 1.0,
                provider_id: "provider-a".into(),
            },
        ],
        &CredentialStore::default(),
    )
    .expect("registry builds");
    // Only account-a receives catalog model support, so account-c is
    // excluded as no_model while account-b is excluded as disabled.
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("account-a", "provider-a");
    catalog.set_account_provider("account-b", "provider-a");
    catalog.set_account_provider("account-c", "provider-a");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("account-a", "provider-a", &[model], true, true)
        .expect("catalog model");
    let estimator = QuotaEstimator::new([
        AccountQuota::new("account-a"),
        AccountQuota::new("account-b"),
        AccountQuota::new("account-c"),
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
        estimator,
        Some(health),
        EligibilityPolicy::default(),
    );
    ExclusionFixture { database, router }
}

#[tokio::test]
async fn prepared_routing_row_persists_multi_exclusion_and_score_facts() {
    let fixture = exclusion_fixture().await;
    let claim = fixture
        .router
        .select_and_claim(&facts(), &BTreeSet::new())
        .await
        .expect("claim succeeds")
        .expect("account-a is selectable");
    assert_eq!(claim.account_name(), "account-a");
    let snapshot = claim.selection_snapshot().clone();
    assert_eq!(snapshot.exclusions.len(), 2);
    let service = PublicationService::new(fixture.database.clone());
    let outcome = service
        .publish(claim, input(1))
        .await
        .expect("publication succeeds");
    assert!(matches!(outcome, PublicationOutcome::Published(_)));

    let row = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT selected_account_id, selected_account_name, selected_tier, \
                 selected_score, eligible_count, scored_count, \
                 attempted_excluded_count, top_score, top_score_account_name, \
                 exclude_reasons_json, score_components_json \
                 FROM routing_decisions",
                [],
                |row| {
                    Ok((
                        row.get::<_, Option<i64>>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, Option<f64>>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, Option<f64>>(7)?,
                        row.get::<_, Option<String>>(8)?,
                        row.get::<_, String>(9)?,
                        row.get::<_, String>(10)?,
                    ))
                },
            )
        })
        .await
        .expect("routing decision row reads");
    assert_eq!(row.0, Some(1));
    assert_eq!(row.1, "account-a");
    assert_eq!(row.2, snapshot.selected_priority.map(i64::from));
    assert_eq!(row.4, snapshot.eligible_candidate_count as i64);
    assert_eq!(row.5, snapshot.candidates.len() as i64);
    assert_eq!(row.6, snapshot.exclusions.len() as i64);
    assert_eq!(row.6, 2);
    let expected_selected = snapshot
        .selected_score
        .as_ref()
        .map(|score| score.final_score());
    assert_eq!(row.3, expected_selected);
    assert_eq!(
        row.7,
        snapshot
            .candidates
            .first()
            .map(|candidate| candidate.score.final_score())
    );
    assert_eq!(row.8, snapshot.top_account_name);

    let exclusions: serde_json::Value =
        serde_json::from_str(&row.9).expect("exclusions JSON parses");
    let mut reasons = exclusions
        .as_array()
        .expect("exclusions array")
        .iter()
        .map(|entry| {
            (
                entry["account"].as_str().expect("account").to_owned(),
                entry["reason"].as_str().expect("reason").to_owned(),
            )
        })
        .collect::<Vec<_>>();
    reasons.sort();
    assert_eq!(
        reasons,
        vec![
            ("account-b".to_owned(), "disabled".to_owned()),
            ("account-c".to_owned(), "no_model".to_owned()),
        ]
    );
    let components: serde_json::Value =
        serde_json::from_str(&row.10).expect("score components JSON parses");
    assert!(
        components.is_object(),
        "score components must be a JSON object"
    );
    // Byte comparison against the same deterministic serializer: the prepared
    // row must carry exactly the snapshot's score facts. (Parsed-Value float
    // comparison is avoided because decimal parsing need not reproduce the
    // identical f64 bits for 17-digit doubles.)
    assert_eq!(
        row.10,
        serde_json::to_string(snapshot.selected_score.as_ref().expect("selected score"))
            .expect("score serializes")
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn file_backed_cached_publication_rows_match_a_second_execution() {
    let directory = tempfile::tempdir().expect("file-backed database directory");
    let config = DatabaseConfig {
        path: directory
            .path()
            .join("publication.sqlite")
            .display()
            .to_string(),
        ..DatabaseConfig::default()
    };
    let fixture = open_fixture(config).await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users (id, username, normalized_username, role, password_hash) \
                 VALUES ('admin-a', 'admin-a', 'admin-a', 'admin', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO users (id, username, normalized_username, role, password_hash) \
                 VALUES ('user-a', 'user-a', 'user-a', 'member', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_credentials (id, user_id, label, selector, digest) \
                 VALUES ('credential-a', 'user-a', 'test', 'credential-a', 'digest')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("users insert");
    eggpool::user_budget::UserBudgetService::new(fixture.database.clone())
        .set_rule(
            "admin-a",
            "user-a",
            None,
            eggpool::user_budget::BudgetWindow::Day,
            eggpool::user_budget::BudgetLimits {
                requests: Some(10),
                ..eggpool::user_budget::BudgetLimits::default()
            },
        )
        .await
        .expect("budget rule");
    let service = PublicationService::new(fixture.database.clone());
    let attribution = AuthenticatedPrincipal {
        user_id: Some("user-a".into()),
        credential_id: Some("credential-a".into()),
        role: Some("agent".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution();
    for proxy_request_id in ["proxy-parity-a", "proxy-parity-b"] {
        let mut publication = input(1);
        publication.proxy_request_id = proxy_request_id.into();
        let outcome = service
            .publish_attributed(
                claim(&fixture).await,
                publication,
                Some(attribution.clone()),
            )
            .await
            .expect("publication succeeds");
        let PublicationOutcome::Published(published) = outcome else {
            panic!("expected a new publication");
        };
        published
            .claim
            .release_active_claim()
            .expect("claim releases");
    }
    let rows = fixture
        .database
        .call(|connection| {
            let direct_name: String = connection.query_row(
                "SELECT name FROM accounts WHERE id = ?1",
                [1_i64],
                |row| row.get(0),
            )?;
            let cached_name: String = connection
                .prepare_cached("SELECT name FROM accounts WHERE id = ?1")?
                .query_row([1_i64], |row| row.get(0))?;
            assert_eq!(direct_name, cached_name);
            Ok((
                text_rows(
                    connection,
                    "SELECT account_id, model_id, provider_id, protocol, streamed, status, \
                     reserved_microdollars, user_id, credential_id, auth_epoch, principal_kind, \
                     request_kind FROM requests ORDER BY proxy_request_id",
                )?,
                text_rows(
                    connection,
                    "SELECT account_id, provider_id, model_id, protocol, streamed, attempt_number \
                     FROM request_attempts ORDER BY id",
                )?,
                text_rows(
                    connection,
                    "SELECT account_id, model_id, reserved_microdollars, estimated_tokens, status \
                     FROM reservations ORDER BY id",
                )?,
                text_rows(
                    connection,
                    "SELECT model_id, provider_id, protocol, selected_account_name, selected_tier, \
                     eligible_count, scored_count, attempted_excluded_count \
                     FROM routing_decisions ORDER BY id",
                )?,
                text_rows(
                    connection,
                    "SELECT user_id, model_id, held_tokens, held_microdollars, status, enforcement \
                     FROM user_budget_reservations ORDER BY request_id",
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM instance_budget_reservations",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .expect("row comparison");
    let (requests, attempts, reservations, decisions, budgets, instance_budgets) = rows;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0], requests[1]);
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0], attempts[1]);
    assert_eq!(reservations.len(), 2);
    assert_eq!(reservations[0], reservations[1]);
    assert_eq!(decisions.len(), 2);
    assert_eq!(decisions[0], decisions[1]);
    assert_eq!(
        budgets.len(),
        2,
        "each attributed request holds a user budget"
    );
    assert_eq!(budgets[0], budgets[1]);
    assert_eq!(instance_budgets, 0);
    fixture.database.close().await.expect("database closes");
}

fn text_rows(
    connection: &tokio_rusqlite::rusqlite::Connection,
    sql: &str,
) -> Result<Vec<Vec<String>>, tokio_rusqlite::rusqlite::Error> {
    let mut statement = connection.prepare(sql)?;
    let width = statement.column_count();
    let rows = statement.query_map([], |row| {
        let mut values = Vec::with_capacity(width);
        for index in 0..width {
            let value: tokio_rusqlite::rusqlite::types::Value = row.get(index)?;
            values.push(format!("{value:?}"));
        }
        Ok(values)
    })?;
    rows.collect()
}

async fn profile_tier_request(
    fixture: &Fixture,
    service: &PublicationService,
    user_id: &str,
    proxy_request_id: &str,
    plan_rate_tier: eggpool::model_policy::ProfileRateTier,
    prepaid_rate_tier: eggpool::model_policy::ProfileRateTier,
    projected_tokens: i64,
) -> Result<PublicationOutcome, PublicationError> {
    let mut publication = PublicationInput::new(proxy_request_id, "openai", "openai", false, 1);
    publication.plan_rate_tier = plan_rate_tier;
    publication.prepaid_rate_tier = prepaid_rate_tier;
    let mut request_facts = facts();
    request_facts.projected_tokens = projected_tokens;
    let selected_claim = fixture
        .router
        .select_and_claim(&request_facts, &BTreeSet::new())
        .await
        .expect("rate-tier claim succeeds")
        .expect("fixture has a candidate");
    let attribution = AuthenticatedPrincipal {
        user_id: Some(user_id.to_owned()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::BrowserSession,
    }
    .request_attribution();
    service
        .publish_attributed(selected_claim, publication, Some(attribution))
        .await
}

async fn active_billing_split_totals(database: &Database, user_id: &str) -> (i64, i64, i64) {
    let user_id = user_id.to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*), COALESCE(SUM(plan_microdollars), 0), \
                 COALESCE(SUM(prepaid_microdollars), 0) \
                 FROM billing_reservation_splits \
                 WHERE account_id = ?1 AND state = 'active'",
                [user_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
        })
        .await
        .expect("billing split totals")
}

#[tokio::test]
async fn funding_split_selects_concurrency_tier_without_changing_authorization() {
    let fixture = fixture().await;
    set_fixture_tariff(&fixture, false).await;
    fixture
        .database
        .call(|connection| {
            for (id, role) in [
                ("rate-admin", "admin"),
                ("plan-member", "member"),
                ("prepaid-member", "member"),
                ("free-member", "member"),
            ] {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                     VALUES (?1, ?1, ?1, ?2, 'test-hash')",
                    (id, role),
                )?;
            }
            Ok(())
        })
        .await
        .expect("rate-tier users insert");

    let plan_tier = eggpool::model_policy::ProfileRateTier {
        max_concurrent: Some(2),
        ..Default::default()
    };
    let member_tier = eggpool::model_policy::ProfileRateTier {
        max_concurrent: Some(8),
        ..Default::default()
    };
    let policy = eggpool::model_policy::ModelPolicyService::new(fixture.database.clone());
    policy
        .create_profile(
            "plan-entitlement",
            "Plan entitlement",
            "deny",
            plan_tier,
            "rate-admin",
        )
        .await
        .expect("plan entitlement profile");
    policy
        .set_profile_rule("plan-entitlement", "model-a", "allow", "rate-admin")
        .await
        .expect("entitled model rule");
    policy
        .create_profile(
            "member-own",
            "Member own",
            "allow",
            member_tier,
            "rate-admin",
        )
        .await
        .expect("member profile");
    for user_id in ["plan-member", "prepaid-member", "free-member"] {
        policy
            .assign_profile(user_id, "member-own", "rate-admin")
            .await
            .expect("member profile assigned");
        policy
            .assign_profile(user_id, "plan-entitlement", "rate-admin")
            .await
            .expect("plan entitlement profile assigned");
    }
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans \
                 (id, name, policy_profile_id, price_microdollars, grant_microdollars) \
                 VALUES ('rate-plan', 'Rate plan', 'plan-entitlement', 0, 100000000)",
                [],
            )?;
            for user_id in ["plan-member", "prepaid-member", "free-member"] {
                connection.execute(
                    "INSERT INTO user_plan_assignments \
                     (user_id, plan_id, assigned_by, displaced_profile_id) \
                     VALUES (?1, 'rate-plan', 'rate-admin', 'member-own')",
                    [user_id],
                )?;
            }
            Ok(())
        })
        .await
        .expect("plan entitlement assignments");
    eggpool::billing::ledger::open_plan_period(
        &fixture.database,
        eggpool::billing::ledger::PlanGrantRequest {
            account_id: "plan-member",
            plan_id: "rate-plan",
            actor: "rate-admin",
            period_start: "2020-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: None,
            rail_amount_microdollars: None,
        },
    )
    .await
    .expect("plan allowance opens");
    eggpool::billing::ledger::apply_adjustment(
        &fixture.database,
        "prepaid-member",
        eggpool::billing::ledger::Bucket::Prepaid,
        1_000_000,
        "rate-admin",
        "test fixture credit",
    )
    .await
    .expect("prepaid balance opens");

    for user_id in ["plan-member", "prepaid-member", "free-member"] {
        let snapshot = policy.snapshot(user_id).await.expect("policy snapshot");
        assert_eq!(snapshot.rate_tier(), plan_tier);
        assert_eq!(snapshot.prepaid_rate_tier(), member_tier);
        assert!(snapshot.allows("model-a", None));
        assert!(
            !snapshot.allows("not-in-plan", None),
            "a prepaid ceiling must not grant model authorization to {user_id}"
        );
    }

    let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
    let disagreements_before = eggpool::coordinator::spend_source_disagreements();
    for (user_id, limit, plan_funded) in
        [("plan-member", 2_usize, true), ("prepaid-member", 8, false)]
    {
        for ordinal in 1..=limit + 1 {
            let proxy_request_id = format!("{user_id}-{ordinal}");
            let result = profile_tier_request(
                &fixture,
                &service,
                user_id,
                &proxy_request_id,
                plan_tier,
                member_tier,
                42,
            )
            .await;
            if ordinal <= limit {
                let Ok(PublicationOutcome::Published(published)) = result else {
                    panic!("the {user_id} request within its source tier must publish");
                };
                published
                    .claim
                    .release_active_claim()
                    .expect("local claim releases while durable reservation stays active");
            } else {
                assert!(
                    matches!(result, Err(PublicationError::BudgetExceeded)),
                    "the {user_id} request beyond its source tier must be refused"
                );
            }
        }
        let (count, plan_microdollars, prepaid_microdollars) =
            active_billing_split_totals(&fixture.database, user_id).await;
        assert_eq!(count, limit as i64);
        if plan_funded {
            assert!(plan_microdollars > 0);
            assert_eq!(prepaid_microdollars, 0);
        } else {
            assert_eq!(plan_microdollars, 0);
            assert!(prepaid_microdollars > 0);
        }
    }
    assert_eq!(
        row_counts(&fixture.database).await,
        (10, 10, 10, 10),
        "the two over-ceiling refusals add no durable request, attempt, reservation, or routing row"
    );

    // Direct PublicationInput callers cannot set the crate-private prediction.
    // A zero-cost hold still exercises the prepaid/member ceiling and leaves
    // the money split empty; the mismatch-increment path remains inaccessible
    // through this integration API.
    for ordinal in 1..=9 {
        let proxy_request_id = format!("free-member-{ordinal}");
        let result = profile_tier_request(
            &fixture,
            &service,
            "free-member",
            &proxy_request_id,
            plan_tier,
            member_tier,
            0,
        )
        .await;
        if ordinal <= 8 {
            let Ok(PublicationOutcome::Published(published)) = result else {
                panic!("zero-cost requests use the member's prepaid ceiling of eight");
            };
            published
                .claim
                .release_active_claim()
                .expect("local free-request claim releases");
        } else {
            assert!(
                matches!(result, Err(PublicationError::BudgetExceeded)),
                "the ninth zero-cost request exceeds the member's ceiling"
            );
        }
    }
    assert_eq!(
        active_billing_split_totals(&fixture.database, "free-member").await,
        (8, 0, 0)
    );
    assert_eq!(row_counts(&fixture.database).await, (18, 18, 18, 18));
    assert_eq!(
        eggpool::coordinator::spend_source_disagreements(),
        disagreements_before,
        "this API supplies no predicted source, so it cannot observe the disagreement counter increment"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn mixed_source_admissions_share_one_pool_and_enforce_the_funding_source_tier() {
    let fixture = fixture().await;
    set_fixture_tariff(&fixture, false).await;
    add_users(
        &fixture,
        &[("rate-admin", "admin"), ("mixed-member", "member")],
    )
    .await;

    let plan_tier = eggpool::model_policy::ProfileRateTier {
        max_concurrent: Some(2),
        ..Default::default()
    };
    let prepaid_tier = eggpool::model_policy::ProfileRateTier {
        max_concurrent: Some(4),
        ..Default::default()
    };
    let policy = eggpool::model_policy::ModelPolicyService::new(fixture.database.clone());
    policy
        .create_profile(
            "mixed-plan-tier",
            "Mixed plan tier",
            "deny",
            plan_tier,
            "rate-admin",
        )
        .await
        .expect("plan tier profile");
    policy
        .set_profile_rule("mixed-plan-tier", "model-a", "allow", "rate-admin")
        .await
        .expect("plan profile allows fixture model");
    policy
        .create_profile(
            "mixed-member-tier",
            "Mixed member tier",
            "allow",
            prepaid_tier,
            "rate-admin",
        )
        .await
        .expect("prepaid tier profile");
    policy
        .assign_profile("mixed-member", "mixed-member-tier", "rate-admin")
        .await
        .expect("member profile assigned");
    policy
        .assign_profile("mixed-member", "mixed-plan-tier", "rate-admin")
        .await
        .expect("plan profile assigned");
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans \
                 (id, name, policy_profile_id, price_microdollars, grant_microdollars) \
                 VALUES ('mixed-plan', 'Mixed plan', 'mixed-plan-tier', 0, 100000000)",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_plan_assignments \
                 (user_id, plan_id, assigned_by, displaced_profile_id) \
                 VALUES ('mixed-member', 'mixed-plan', 'rate-admin', 'mixed-member-tier')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("member plan assignment stored");
    eggpool::billing::ledger::open_plan_period(
        &fixture.database,
        eggpool::billing::ledger::PlanGrantRequest {
            account_id: "mixed-member",
            plan_id: "mixed-plan",
            actor: "rate-admin",
            period_start: "2020-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: None,
            rail_amount_microdollars: None,
        },
    )
    .await
    .expect("plan allowance opens");
    eggpool::billing::ledger::apply_adjustment(
        &fixture.database,
        "mixed-member",
        eggpool::billing::ledger::Bucket::Prepaid,
        1_000_000,
        "rate-admin",
        "test fixture credit",
    )
    .await
    .expect("prepaid balance opens");
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO billing_account_settings \
                 (account_id, spend_preference, spend_preference_acknowledged_at) \
                 VALUES ('mixed-member', 'prepaid_first', '2026-12-05 00:00:00') \
                 ON CONFLICT(account_id) DO UPDATE SET \
                    spend_preference = 'prepaid_first', \
                    spend_preference_until = NULL, \
                    spend_preference_acknowledged_at = '2026-12-05 00:00:00'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("prepaid-first fixture preference stored");

    let snapshot = policy
        .snapshot("mixed-member")
        .await
        .expect("policy snapshot");
    assert_eq!(snapshot.rate_tier(), plan_tier);
    assert_eq!(snapshot.prepaid_rate_tier(), prepaid_tier);
    assert!(snapshot.allows("model-a", None));

    let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
    let first = profile_tier_request(
        &fixture,
        &service,
        "mixed-member",
        "mixed-source-prepaid-first",
        plan_tier,
        prepaid_tier,
        42,
    )
    .await;
    let Ok(PublicationOutcome::Published(first)) = first else {
        panic!("prepaid-first request should publish from prepaid");
    };
    first
        .claim
        .release_active_claim()
        .expect("prepaid-funded claim releases");
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    let (first_count, first_plan, first_prepaid) =
        active_billing_split_totals(&fixture.database, "mixed-member").await;
    assert_eq!(first_count, 1);
    assert_eq!(first_plan, 0);
    assert!(first_prepaid > 0);
    assert_eq!(row_counts(&fixture.database).await, (1, 1, 1, 1));

    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_account_settings SET spend_preference = 'auto', \
                 spend_preference_until = NULL, spend_preference_acknowledged_at = NULL \
                 WHERE account_id = 'mixed-member'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("plan-first fixture preference stored");
    let second = profile_tier_request(
        &fixture,
        &service,
        "mixed-member",
        "mixed-source-plan-first",
        plan_tier,
        prepaid_tier,
        42,
    )
    .await;
    let Ok(PublicationOutcome::Published(second)) = second else {
        panic!("plan-first request should publish from the plan allowance");
    };
    second
        .claim
        .release_active_claim()
        .expect("plan-funded claim releases");
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    let (second_count, second_plan, second_prepaid) =
        active_billing_split_totals(&fixture.database, "mixed-member").await;
    assert_eq!(second_count, 2);
    assert!(second_plan > first_plan);
    assert_eq!(second_prepaid, first_prepaid);
    assert_eq!(row_counts(&fixture.database).await, (2, 2, 2, 2));
    let active_pool_count = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_budget_reservations \
                 WHERE user_id = 'mixed-member' AND status = 'active'",
                [],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("shared active reservation pool count");
    assert_eq!(
        active_pool_count, 2,
        "the active pool contains prepaid- and plan-funded requests"
    );

    let plan_over_tier = profile_tier_request(
        &fixture,
        &service,
        "mixed-member",
        "mixed-source-plan-over-tier",
        plan_tier,
        prepaid_tier,
        42,
    )
    .await;
    assert!(matches!(
        plan_over_tier,
        Err(PublicationError::BudgetExceeded)
    ));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(row_counts(&fixture.database).await, (2, 2, 2, 2));
    assert_eq!(
        active_billing_split_totals(&fixture.database, "mixed-member").await,
        (2, second_plan, second_prepaid),
        "the plan-tier refusal adds no active split or amount"
    );

    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_account_settings SET spend_preference = 'prepaid_first', \
                 spend_preference_until = NULL, spend_preference_acknowledged_at = '2026-12-05 00:00:00' \
                 WHERE account_id = 'mixed-member'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("prepaid-first fixture preference restored");
    let third = profile_tier_request(
        &fixture,
        &service,
        "mixed-member",
        "mixed-source-higher-prepaid-tier",
        plan_tier,
        prepaid_tier,
        42,
    )
    .await;
    let Ok(PublicationOutcome::Published(third)) = third else {
        panic!("prepaid-funded request should use the higher prepaid ceiling");
    };
    third
        .claim
        .release_active_claim()
        .expect("second prepaid-funded claim releases");
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    let (third_count, third_plan, third_prepaid) =
        active_billing_split_totals(&fixture.database, "mixed-member").await;
    assert_eq!(third_count, 3);
    assert_eq!(third_plan, second_plan);
    assert!(third_prepaid > second_prepaid);
    assert_eq!(row_counts(&fixture.database).await, (3, 3, 3, 3));
    let active_pool_count = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_budget_reservations \
                 WHERE user_id = 'mixed-member' AND status = 'active'",
                [],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("shared active reservation pool count after prepaid admission");
    assert_eq!(
        active_pool_count, 3,
        "the higher prepaid tier permits three shared active requests"
    );

    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_account_settings SET spend_preference = 'auto', \
                 spend_preference_until = NULL, spend_preference_acknowledged_at = NULL \
                 WHERE account_id = 'mixed-member'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("plan-first fixture preference restored");
    let plan_over_higher_prepaid_tier = profile_tier_request(
        &fixture,
        &service,
        "mixed-member",
        "mixed-source-plan-cannot-use-prepaid-tier",
        plan_tier,
        prepaid_tier,
        42,
    )
    .await;
    assert!(matches!(
        plan_over_higher_prepaid_tier,
        Err(PublicationError::BudgetExceeded)
    ));
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(row_counts(&fixture.database).await, (3, 3, 3, 3));
    assert_eq!(
        active_billing_split_totals(&fixture.database, "mixed-member").await,
        (3, third_plan, third_prepaid),
        "a plan-funded attempt cannot borrow the prepaid tier's higher limit or add a durable row"
    );
    fixture.database.close().await.expect("database closes");
}
