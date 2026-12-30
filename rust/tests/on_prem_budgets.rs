use std::collections::BTreeSet;

use eggpool::health::HealthManager;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    coordinator::{
        CrashReconciler, DurableFinalizer, EndpointError, FinalizationData, FinalizationError,
        FinalizationOutcome, PublicationError, PublicationFaultInjector, PublicationInput,
        PublicationOutcome, PublicationService, PublicationStage, endpoint_error_body_for,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    identity::{AuthenticatedPrincipal, PrincipalKind},
    operations::backup::BackupService,
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
    user_budget::{
        BudgetEnforcement, BudgetLimits, BudgetProof, BudgetWindow, PERIOD_NOT_STARTED,
        UserBudgetError, UserBudgetService,
    },
    wire::ir::ClientSurface,
};

struct Fixture {
    database: Database,
    router: RoutingRouter,
}

async fn fixture() -> Fixture {
    fixture_on(&DatabaseConfig::default()).await
}

async fn fixture_on(config: &DatabaseConfig) -> Fixture {
    let database = Database::open(config.clone())
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (1, 'budget-account', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)
                 VALUES ('model-a', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash)
                 VALUES ('budget-admin', 'budget-admin', 'budget-admin', 'admin', 'test-hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash)
                 VALUES ('budget-member', 'budget-member', 'budget-member', 'member', 'test-hash')",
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
        name: "budget-account".into(),
        ..Default::default()
    });
    config.providers.insert("provider-a".into(), provider);
    config.validate().expect("fixture config validates");
    let registry = AccountRegistry::from_config(
        &config,
        &[Account {
            id: 1,
            name: "budget-account".into(),
            api_key_env: "UNUSED".into(),
            enabled: true,
            weight: 1.0,
            provider_id: "provider-a".into(),
        }],
        &CredentialStore::default(),
    )
    .expect("registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("budget-account", "provider-a");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("budget-account", "provider-a", &[model], true, true)
        .expect("catalog model");
    // The health gate treats an account with no manager as not healthy, so the
    // fixture registers every account the router can select.
    let health = HealthManager::new();
    for account in registry.all() {
        health.register_account(account.account_id, &account.account_name);
    }
    let router = RoutingRouter::new(
        registry,
        catalog,
        QuotaEstimator::new([AccountQuota::new("budget-account")]),
        Some(health),
        EligibilityPolicy::default(),
    );
    Fixture { database, router }
}

async fn claim(fixture: &Fixture) -> eggpool::routing::SelectionClaim {
    let mut facts = RoutingRequestFacts::new("model-a");
    facts.requested_protocol = Some("openai".into());
    facts.client_protocol = Some("openai".into());
    facts.projected_tokens = 42;
    fixture
        .router
        .select_and_claim(&facts, &BTreeSet::new())
        .await
        .unwrap()
        .unwrap()
}

fn attribution() -> eggpool::identity::RequestAttribution {
    AuthenticatedPrincipal {
        user_id: Some("budget-member".into()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution()
}

#[tokio::test]
async fn concurrent_last_request_reservations_cannot_over_admit() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                requests: Some(1),
                tokens: Some(100),
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("admin sets request and concurrency ceilings");

    let service = PublicationService::new(fixture.database.clone());
    let first_claim = claim(&fixture).await;
    let second_claim = claim(&fixture).await;
    let first = service.publish_attributed(
        first_claim,
        PublicationInput::new("budget-race-a", "openai", "openai", false, 1),
        Some(attribution()),
    );
    let second = service.publish_attributed(
        second_claim,
        PublicationInput::new("budget-race-b", "openai", "openai", false, 1),
        Some(attribution()),
    );
    let (first, second) = tokio::join!(first, second);
    let mut published = None;
    let mut denied = 0;
    for result in [first, second] {
        match result {
            Ok(PublicationOutcome::Published(attempt)) => {
                assert!(published.replace(attempt).is_none());
            }
            Err(PublicationError::BudgetExceeded) => denied += 1,
            other => panic!("unexpected concurrent budget result: {other:?}"),
        }
    }
    assert_eq!(denied, 1);
    assert_eq!(
        fixture
            .database
            .call(|connection| {
                Ok((
                    connection.query_row("SELECT count(*) FROM requests", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row(
                        "SELECT count(*) FROM user_budget_reservations WHERE status = 'active'",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?,
                ))
            })
            .await
            .unwrap(),
        (1, 1)
    );
    let published = published.expect("one request was published");
    let finalizer = DurableFinalizer::new(fixture.database.clone());
    let proxy_request_id = published.identity.proxy_request_id.clone();
    finalizer
        .finalize_failed_attempt(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(502),
                input_tokens: 10,
                output_tokens: 5,
                input_tokens_reported: Some(10),
                output_tokens_reported: Some(5),
                cost_microdollars: 4,
                provider_cost_microdollars: Some(4),
                ..FinalizationData::default()
            },
            Some(published.claim),
        )
        .await
        .expect("failed upstream attempt keeps the logical user hold");
    let retry = service
        .publish_attributed(
            claim(&fixture).await,
            PublicationInput::new(proxy_request_id, "openai", "openai", false, 2),
            Some(attribution()),
        )
        .await
        .expect("retry reuses the same logical reservation");
    let PublicationOutcome::Published(retry) = retry else {
        panic!("retry should publish a new attempt");
    };
    let final_data = FinalizationData {
        outcome: FinalizationOutcome::Completed,
        input_tokens: 27,
        output_tokens: 12,
        cache_read_tokens: 3,
        cache_counter_status: Some("reported".into()),
        cache_read_input_tokens: Some(3),
        input_tokens_reported: Some(30),
        output_tokens_reported: Some(12),
        total_tokens_reported: Some(42),
        cost_microdollars: 21,
        provider_cost_microdollars: Some(21),
        ..FinalizationData::default()
    };
    finalizer
        .finalize_request(&retry.identity, final_data.clone(), Some(retry.claim))
        .await
        .expect("durable completion settles the user budget");
    finalizer
        .finalize_request(&retry.identity, final_data, None)
        .await
        .expect("duplicate finalization converges idempotently");
    let usage = budgets
        .usage("budget-member", "2026-01-01", 10)
        .await
        .expect("bounded usage query succeeds");
    assert_eq!(usage.len(), 2, "one daily and one monthly bucket are kept");
    assert!(usage.iter().all(|bucket| {
        bucket.request_count == 1
            && bucket.token_count == 57
            && bucket.cost_microdollars == 25
            && bucket.provider_reported_microdollars == 25
            && bucket.local_estimated_microdollars == 0
            && bucket.reservation_fallback_microdollars == 0
    }));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn rules_validate_admin_scope_and_usage_reads_are_bounded() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    assert!(matches!(
        budgets
            .set_rule(
                "budget-member",
                "budget-member",
                None,
                BudgetWindow::Day,
                BudgetLimits {
                    requests: Some(1),
                    ..Default::default()
                },
            )
            .await,
        Err(UserBudgetError::ActorNotAdmin)
    ));
    assert!(matches!(
        budgets
            .set_rule(
                "budget-admin",
                "budget-member",
                None,
                BudgetWindow::Day,
                BudgetLimits {
                    requests: Some(0),
                    ..Default::default()
                },
            )
            .await,
        Err(UserBudgetError::InvalidRule)
    ));
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            Some("model-a"),
            BudgetWindow::Day,
            BudgetLimits {
                requests: Some(20),
                tokens: Some(50_000),
                microdollars: Some(10_000),
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("admin rule is recorded");
    let recorded = budgets.rules("budget-member").await.unwrap();
    assert_eq!(recorded.len(), 1);
    // Compatibility default: rules created without an explicit mode are
    // estimated, never silently hard.
    assert_eq!(
        recorded[0].enforcement,
        eggpool::user_budget::BudgetEnforcement::Estimated
    );
    assert!(
        budgets
            .remove_rule(
                "budget-admin",
                "budget-member",
                Some("model-a"),
                BudgetWindow::Day,
            )
            .await
            .unwrap()
    );
    assert!(budgets.rules("budget-member").await.unwrap().is_empty());
    assert_eq!(
        fixture
            .database
            .call(|connection| {
                connection.query_row("SELECT count(*) FROM user_budget_rule_audit", [], |row| {
                    row.get::<_, i64>(0)
                })
            })
            .await
            .unwrap(),
        2
    );
    assert!(
        budgets
            .usage("budget-member", "2026-01-01", 501)
            .await
            .is_err()
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn unknown_cost_settlement_consumes_the_reserved_estimate() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                microdollars: Some(10_000),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            PublicationInput::new("budget-unknown-cost", "openai", "openai", false, 1),
            Some(attribution()),
        )
        .await
        .expect("conservative estimate fits configured budget");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let request_id = published.identity.db_request_id;
    let held = fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT held_microdollars FROM user_budget_reservations WHERE request_id = ?1",
                [request_id],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .unwrap();
    assert!(held > 0, "unpriced use still carries a nonzero hold");
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &published.identity,
            FinalizationData::default(),
            Some(published.claim),
        )
        .await
        .expect("unknown usage settles conservatively");
    let usage = budgets
        .usage("budget-member", "2026-01-01", 10)
        .await
        .unwrap();
    assert!(usage.iter().all(|bucket| {
        bucket.cost_microdollars == held
            && bucket.reservation_fallback_microdollars == held
            && bucket.unknown_cost_requests == 1
            && bucket.unknown_token_requests == 1
    }));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_limit_releases_only_after_terminal_settlement() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let service = PublicationService::new(fixture.database.clone());
    let first = service
        .publish_attributed(
            claim(&fixture).await,
            PublicationInput::new("budget-concurrent-a", "openai", "openai", false, 1),
            Some(attribution()),
        )
        .await
        .unwrap();
    let PublicationOutcome::Published(first) = first else {
        panic!("first concurrent request should publish");
    };
    assert!(matches!(
        service
            .publish_attributed(
                claim(&fixture).await,
                PublicationInput::new("budget-concurrent-b", "openai", "openai", false, 1),
                Some(attribution()),
            )
            .await,
        Err(PublicationError::BudgetExceeded)
    ));
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &first.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                input_tokens: 42,
                input_tokens_reported: Some(42),
                ..FinalizationData::default()
            },
            Some(first.claim),
        )
        .await
        .unwrap();
    let after_settlement = service
        .publish_attributed(
            claim(&fixture).await,
            PublicationInput::new("budget-concurrent-c", "openai", "openai", false, 1),
            Some(attribution()),
        )
        .await
        .unwrap();
    let PublicationOutcome::Published(after_settlement) = after_settlement else {
        panic!("terminal settlement should release the concurrency slot");
    };
    after_settlement
        .claim
        .release_all()
        .expect("test claim is released");
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn expired_user_hold_does_not_consume_rule_or_profile_concurrency() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("user concurrency rule sets");
    let service = PublicationService::new(fixture.database.clone());
    let tier = eggpool::model_policy::ProfileRateTier {
        max_concurrent: Some(1),
        ..eggpool::model_policy::ProfileRateTier::default()
    };

    let mut first_input =
        PublicationInput::new("expired-user-hold-a", "openai", "openai", false, 1);
    first_input.plan_rate_tier = tier;
    let first = service
        .publish_attributed(claim(&fixture).await, first_input, Some(attribution()))
        .await
        .expect("first user request publishes");
    let PublicationOutcome::Published(first) = first else {
        panic!("first user request should publish");
    };
    fixture
        .database
        .call({
            let request_id = first.identity.db_request_id;
            move |connection| {
                connection.execute(
                    "UPDATE user_budget_reservations
                     SET expires_at = '2000-01-01 00:00:00'
                     WHERE request_id = ?1 AND status = 'active'",
                    [request_id],
                )?;
                Ok(())
            }
        })
        .await
        .expect("user hold expires without a delay");

    let mut second_input =
        PublicationInput::new("expired-user-hold-b", "openai", "openai", false, 1);
    second_input.plan_rate_tier = tier;
    let second = service
        .publish_attributed(claim(&fixture).await, second_input, Some(attribution()))
        .await;
    assert!(
        matches!(second, Ok(PublicationOutcome::Published(_))),
        "the expired user hold is excluded from rule and profile counts: {second:?}"
    );
    let rows = fixture
        .database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT COUNT(*) FROM requests", [], |row| {
                    row.get::<_, i64>(0)
                })?,
                connection.query_row(
                    "SELECT COUNT(*) FROM user_budget_reservations",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .expect("both request and hold rows read");
    assert_eq!(rows, (2, 2));
    fixture.database.close().await.unwrap();
}

// Hard-mode proofs carry admission output bounds and the operator tariff
// snapshot, matching what coordinators assemble from the claim and provider configuration.
fn hard_input(
    proxy_id: &str,
    attempt: i64,
    input_worst: i64,
    output: Option<i64>,
    tariff: Option<i64>,
) -> PublicationInput {
    let mut input = PublicationInput::new(proxy_id, "openai", "openai", false, attempt);
    input.budget_proof = Some(BudgetProof {
        input_worst_case_tokens: input_worst,
        requested_output_tokens: output,
        tariff_microdollars_per_million_tokens: tariff,
    });
    input
}

async fn hard_rule(budgets: &UserBudgetService, model_id: Option<&str>, limits: BudgetLimits) {
    hard_rule_in(budgets, model_id, BudgetWindow::Day, limits).await;
}

async fn hard_rule_in(
    budgets: &UserBudgetService,
    model_id: Option<&str>,
    window: BudgetWindow,
    limits: BudgetLimits,
) {
    budgets
        .set_rule("budget-admin", "budget-member", model_id, window, limits)
        .await
        .expect("admin sets hard budget rule");
}

/// The durable period row an anchored window is currently accounted against.
async fn stored_user_period(
    database: &Database,
    user_id: &str,
    window: BudgetWindow,
) -> Option<(String, String)> {
    let user_id = user_id.to_owned();
    let window = window.as_str();
    database
        .call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT period_start, period_end FROM user_budget_periods
                 WHERE user_id = ?1 AND window = ?2",
            )?;
            let rows = statement
                .query_map([user_id.as_str(), window], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows.into_iter().next())
        })
        .await
        .expect("period row reads")
}

/// The periods a reservation was admitted under, as stored on the hold itself.
async fn reservation_anchors(
    database: &Database,
    request_id: i64,
) -> (Option<String>, Option<String>) {
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT five_hour_start, week_start
                 FROM user_budget_reservations WHERE request_id = ?1",
                [request_id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, Option<String>>(1)?,
                    ))
                },
            )
        })
        .await
        .expect("reservation anchors read")
}

async fn aged_period(database: &Database, window: BudgetWindow, start: &str, end: &str) {
    let window = window.as_str().to_owned();
    let start = start.to_owned();
    let end = end.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE user_budget_periods SET period_start = ?1, period_end = ?2
                 WHERE user_id = 'budget-member' AND window = ?3",
                [start.as_str(), end.as_str(), window.as_str()],
            )?;
            Ok(())
        })
        .await
        .expect("period ages");
}

async fn publish_five_hour(fixture: &Fixture, proxy: &str) -> String {
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(fixture).await,
            hard_input(proxy, 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("anchored admission publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("anchored admission should publish");
    };
    let (five_hour, _) =
        reservation_anchors(&fixture.database, published.identity.db_request_id).await;
    five_hour.expect("session start")
}

async fn publish_week(fixture: &Fixture, proxy: &str) -> String {
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(fixture).await,
            hard_input(proxy, 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("weekly admission publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("weekly admission should publish");
    };
    let (_, week) = reservation_anchors(&fixture.database, published.identity.db_request_id).await;
    week.expect("weekly start")
}

async fn period_row_count(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.query_row("SELECT count(*) FROM user_budget_periods", [], |row| {
                row.get(0)
            })
        })
        .await
        .expect("period rows count")
}

async fn set_period_end(database: &Database, window: BudgetWindow, end: &str) {
    let window = window.as_str().to_owned();
    let end = end.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "UPDATE user_budget_periods SET period_end = ?1
                 WHERE user_id = 'budget-member' AND window = ?2",
                [end.as_str(), window.as_str()],
            )?;
            Ok(())
        })
        .await
        .expect("period end moves");
}

async fn settled_usage_requests(
    database: &Database,
    window: BudgetWindow,
    window_start: &str,
) -> i64 {
    let window = window.as_str().to_owned();
    let window_start = window_start.to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT coalesce(sum(request_count), 0) FROM user_budget_usage
                 WHERE window = ?1 AND window_start = ?2",
                [window.as_str(), window_start.as_str()],
                |row| row.get(0),
            )
        })
        .await
        .expect("usage rows read")
}

async fn sql_timestamp(database: &Database, sql: &str, argument: Option<&str>) -> String {
    let sql = sql.to_owned();
    let argument = argument.map(str::to_owned);
    database
        .call(move |connection| {
            let value: String = match argument {
                Some(argument) => {
                    connection.query_row(&sql, [argument.as_str()], |row| row.get(0))?
                }
                None => connection.query_row(&sql, [], |row| row.get(0))?,
            };
            Ok(value)
        })
        .await
        .expect("timestamp reads")
}

fn hard_limits(tokens: Option<i64>, microdollars: Option<i64>) -> BudgetLimits {
    BudgetLimits {
        tokens,
        microdollars,
        enforcement: BudgetEnforcement::Hard,
        ..Default::default()
    }
}

async fn table_counts(database: &Database) -> (i64, i64) {
    database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT count(*) FROM requests", [], |row| {
                    row.get::<_, i64>(0)
                })?,
                connection.query_row(
                    "SELECT count(*) FROM user_budget_reservations",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .unwrap()
}

async fn reservation_hold(
    database: &Database,
    request_id: i64,
) -> (i64, i64, String, i64, i64, Option<String>) {
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT held_tokens, held_microdollars, enforcement,
                        bound_tokens, bound_microdollars, price_source
                 FROM user_budget_reservations WHERE request_id = ?1",
                [request_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn hard_token_rule_admits_bounded_request_with_worst_case_hold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000), None)).await;
    // Single-attempt worst case is 100 + 50 = 150; the initial hold covers
    // two attempt-equivalents (concrete attempt plus selector overhead).
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-token", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("bounded request should publish");
    };
    let request_id = published.identity.db_request_id;
    let (held_tokens, held_micros, enforcement, bound_tokens, bound_micros, price) =
        reservation_hold(&fixture.database, request_id).await;
    assert_eq!(held_tokens, 300);
    assert_eq!(enforcement, "hard");
    assert_eq!(bound_tokens, 300);
    // Token-hard leaves the cost dimension on the estimator projection: no
    // hard price is claimed.
    assert!(held_micros > 0, "estimated cost projection is preserved");
    assert_eq!(bound_micros, 0);
    assert_eq!(price, None);
    assert_eq!(table_counts(&fixture.database).await, (1, 1));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_token_rule_denies_unbounded_request_without_upstream_io() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let result = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-unbounded", 1, 100, None, None),
            Some(attribution()),
        )
        .await;
    assert!(
        matches!(result, Err(PublicationError::BudgetNotEnforceable)),
        "unbounded hard-token request must be denied as not enforceable, got {result:?}"
    );
    // Denial happens inside the publication transaction before claim
    // conversion, so no request row exists for later dispatch.
    assert_eq!(table_counts(&fixture.database).await, (0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_token_rule_denies_missing_proof_without_upstream_io() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let result = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            PublicationInput::new("budget-hard-noproof", "openai", "openai", false, 1),
            Some(attribution()),
        )
        .await;
    assert!(matches!(
        result,
        Err(PublicationError::BudgetNotEnforceable)
    ));
    assert_eq!(table_counts(&fixture.database).await, (0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_usd_rule_denies_unknown_price_without_upstream_io() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(None, Some(1_000_000))).await;
    // A bounded token proof with no operator tariff still cannot prove a
    // hard USD ceiling: estimator fallbacks are never a hard price.
    let result = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-noprice", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await;
    assert!(matches!(
        result,
        Err(PublicationError::BudgetNotEnforceable)
    ));
    assert_eq!(table_counts(&fixture.database).await, (0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_usd_rule_admits_with_operator_tariff_hold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(None, Some(1_000_000))).await;
    // This positive bound rounds up instead of becoming zero at a tiny tariff.
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-tariff", 1, 100, Some(50), Some(1)),
            Some(attribution()),
        )
        .await
        .expect("tariff-backed hard-USD request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    assert_eq!(
        reservation_hold(&fixture.database, published.identity.db_request_id).await,
        (
            42,
            1,
            "hard".to_owned(),
            0,
            1,
            Some("operator_tariff".to_owned())
        )
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_token_and_usd_rule_admits_with_combined_worst_case_hold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(100_000), Some(1_000_000))).await;
    // Worst case 150 tokens times two equivalents; USD converts the same
    // 300-token bound at $3/MTok.
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-combined", 1, 100, Some(50), Some(3_000_000)),
            Some(attribution()),
        )
        .await
        .expect("combined hard rule publishes within bounds");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    assert_eq!(
        reservation_hold(&fixture.database, published.identity.db_request_id).await,
        (
            300,
            900,
            "hard".to_owned(),
            300,
            900,
            Some("operator_tariff".to_owned())
        )
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_retry_denies_extension_beyond_remaining_budget() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(400), None)).await;
    let service = PublicationService::new(fixture.database.clone());
    let first = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-retry", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("initial 300-token hold fits the 400-token cap");
    let PublicationOutcome::Published(first) = first else {
        panic!("first attempt should publish");
    };
    DurableFinalizer::new(fixture.database.clone())
        .finalize_failed_attempt(
            &first.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(502),
                ..FinalizationData::default()
            },
            Some(first.claim),
        )
        .await
        .expect("failed attempt keeps the logical hold");
    // Retry would extend by one 150-token equivalent: 300 + 150 > 400.
    let retry = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-retry", 2, 100, Some(50), None),
            Some(attribution()),
        )
        .await;
    assert!(
        matches!(retry, Err(PublicationError::BudgetExceeded)),
        "retry beyond remaining hard budget must be denied, got {retry:?}"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_retry_extends_within_remaining_budget() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000), None)).await;
    let service = PublicationService::new(fixture.database.clone());
    let first = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-retry-ok", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("initial hold publishes");
    let PublicationOutcome::Published(first) = first else {
        panic!("first attempt should publish");
    };
    let proxy_request_id = first.identity.proxy_request_id.clone();
    DurableFinalizer::new(fixture.database.clone())
        .finalize_failed_attempt(
            &first.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(502),
                ..FinalizationData::default()
            },
            Some(first.claim),
        )
        .await
        .expect("failed attempt keeps the logical hold");
    let retry = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input(&proxy_request_id, 2, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("retry within remaining hard budget publishes");
    let PublicationOutcome::Published(retry) = retry else {
        panic!("retry should publish");
    };
    // 300 initial + 150 retry extension, all inside the 1000-token cap.
    let (held, _, _, _, _, _) =
        reservation_hold(&fixture.database, retry.identity.db_request_id).await;
    assert_eq!(held, 450);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_overflow_and_nonpositive_output_fail_closed() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(i64::MAX), None)).await;
    let service = PublicationService::new(fixture.database.clone());
    for (label, output) in [
        ("overflow", Some(i64::MAX)),
        ("zero", Some(0)),
        ("negative", Some(-5)),
    ] {
        let result = service
            .publish_attributed(
                claim(&fixture).await,
                hard_input("budget-hard-overflow", 1, 100, output, None),
                Some(attribution()),
            )
            .await;
        assert!(
            matches!(result, Err(PublicationError::BudgetNotEnforceable)),
            "{label} output bound must fail closed, got {result:?}"
        );
    }
    assert_eq!(table_counts(&fixture.database).await, (0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn hard_settlement_records_provider_overrun_without_hiding() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(100_000), None)).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-overrun", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    // The provider reports 400 tokens against a 300-token worst-case hold.
    // Settlement must charge what was observed, not silently clamp to held.
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                input_tokens: 200,
                output_tokens: 200,
                input_tokens_reported: Some(200),
                output_tokens_reported: Some(200),
                ..FinalizationData::default()
            },
            Some(published.claim),
        )
        .await
        .expect("terminal settlement records observed usage");
    let usage = budgets
        .usage("budget-member", "2026-01-01", 10)
        .await
        .expect("usage reads succeed");
    assert!(
        usage
            .iter()
            .all(|bucket| bucket.token_count == 400 && bucket.unknown_token_requests == 0),
        "observed overrun must be charged visibly, got {usage:?}"
    );
    let observed = fixture
        .database
        .call({
            let request_id = published.identity.db_request_id;
            move |connection| {
                connection.query_row(
                    "SELECT observed_tokens FROM user_budget_reservations WHERE request_id = ?1",
                    [request_id],
                    |row| row.get::<_, i64>(0),
                )
            }
        })
        .await
        .unwrap();
    assert_eq!(observed, 400);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn zero_cost_tariff_admits_hard_usd_without_hold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(None, Some(1_000_000))).await;
    // An explicit zero tariff is a verified free declaration, distinct from
    // unknown price: hard USD admits with a zero hold.
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-hard-zerocost", 1, 100, Some(50), Some(0)),
            Some(attribution()),
        )
        .await
        .expect("verified zero-cost request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    assert_eq!(
        reservation_hold(&fixture.database, published.identity.db_request_id).await,
        (
            42,
            0,
            "hard".to_owned(),
            0,
            0,
            Some("operator_tariff".to_owned())
        )
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn endpoint_error_maps_not_enforceable_to_stable_429() {
    let error = EndpointError::BudgetNotEnforceable;
    assert_eq!(error.status().as_u16(), 429);
    assert_eq!(
        error.to_string(),
        "Hard budget cannot be enforced: include a positive output cap supported by this API, and configure an operator tariff when a hard USD limit applies"
    );
    let body = endpoint_error_body_for(ClientSurface::ChatCompletions, &error);
    let parsed: serde_json::Value = serde_json::from_slice(&body).expect("error body is JSON");
    assert_eq!(
        parsed["error"]["message"].as_str(),
        Some(
            "Hard budget cannot be enforced: include a positive output cap supported by this API, and configure an operator tariff when a hard USD limit applies"
        )
    );
    assert_eq!(
        parsed["error"]["code"].as_str(),
        Some("hard_budget_not_enforceable")
    );
    let messages = endpoint_error_body_for(ClientSurface::Messages, &error);
    let parsed: serde_json::Value = serde_json::from_slice(&messages).expect("JSON error");
    assert_eq!(parsed["error"]["code"], "hard_budget_not_enforceable");
    let exceeded = endpoint_error_body_for(
        ClientSurface::ChatCompletions,
        &EndpointError::BudgetExceeded,
    );
    let parsed: serde_json::Value = serde_json::from_slice(&exceeded).expect("JSON error");
    assert_eq!(parsed["error"]["code"], "budget_exceeded");
}

#[tokio::test]
async fn admission_extracts_per_surface_output_bounds() {
    use eggpool::request::{AdmissionOptions, admit_compact_request, admit_request};

    let chat_capped =
        br#"{"model":"m","messages":[{"role":"user","content":"hi"}],"max_tokens":128}"#;
    let admitted = admit_request(
        chat_capped,
        AdmissionOptions {
            client_surface: ClientSurface::ChatCompletions,
            ..AdmissionOptions::default()
        },
    )
    .expect("chat admission succeeds");
    assert_eq!(admitted.budget_facts.requested_output_tokens, Some(128));
    assert!(admitted.budget_facts.input_worst_case_tokens >= chat_capped.len() as i64);

    let chat_uncapped = br#"{"model":"m","messages":[{"role":"user","content":"hi"}]}"#;
    let admitted = admit_request(
        chat_uncapped,
        AdmissionOptions {
            client_surface: ClientSurface::ChatCompletions,
            ..AdmissionOptions::default()
        },
    )
    .expect("uncapped chat admission succeeds");
    assert_eq!(admitted.budget_facts.requested_output_tokens, None);

    let chat_zero = br#"{"model":"m","messages":[{"role":"user","content":"hi"}],"max_tokens":0}"#;
    let admitted = admit_request(
        chat_zero,
        AdmissionOptions {
            client_surface: ClientSurface::ChatCompletions,
            ..AdmissionOptions::default()
        },
    )
    .expect("zero-cap chat admission succeeds structurally");
    // An unusable cap degrades to unbounded: hard rules fail closed on it.
    assert_eq!(admitted.budget_facts.requested_output_tokens, None);

    let responses_capped = br#"{"model":"m","input":"hi","max_output_tokens":64}"#;
    let admitted = admit_request(
        responses_capped,
        AdmissionOptions {
            client_surface: ClientSurface::Responses,
            ..AdmissionOptions::default()
        },
    )
    .expect("responses admission succeeds");
    assert_eq!(admitted.budget_facts.requested_output_tokens, Some(64));

    let messages_capped =
        br#"{"model":"m","max_tokens":32,"messages":[{"role":"user","content":"hi"}]}"#;
    let admitted = admit_request(
        messages_capped,
        AdmissionOptions {
            client_surface: ClientSurface::Messages,
            ..AdmissionOptions::default()
        },
    )
    .expect("messages admission succeeds");
    assert_eq!(admitted.budget_facts.requested_output_tokens, Some(32));

    let compact_capped = br#"{"model":"m","input":"history","max_output_tokens":16}"#;
    let compact = admit_compact_request(
        compact_capped,
        AdmissionOptions {
            client_surface: ClientSurface::Responses,
            ..AdmissionOptions::default()
        },
    )
    .expect("compact admission succeeds");
    assert_eq!(compact.budget_facts.requested_output_tokens, Some(16));
}

#[test]
fn invalid_agent_output_caps_are_rejected_across_surfaces() {
    use eggpool::request::{AdmissionOptions, admit_request};

    for (surface, cap_field) in [
        (ClientSurface::ChatCompletions, "max_tokens"),
        (ClientSurface::Responses, "max_output_tokens"),
        (ClientSurface::Messages, "max_tokens"),
    ] {
        let mut payload = serde_json::Map::new();
        payload.insert("model".into(), serde_json::json!("synthetic-model"));
        payload.insert(cap_field.into(), serde_json::json!("unbounded"));
        let body = serde_json::to_vec(&payload).expect("synthetic request encodes");
        let result = admit_request(
            &body,
            AdmissionOptions {
                client_surface: surface,
                ..AdmissionOptions::default()
            },
        );
        assert!(
            result.is_err(),
            "invalid output cap accepted for {surface:?}"
        );
    }
}

#[test]
fn sanitized_agent_budget_capture_corpus_records_supported_surfaces() {
    let corpus: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/on_prem_budget_agent_compatibility.json"
    ))
    .expect("compatibility corpus is valid JSON");
    assert_eq!(corpus["clients"][0]["version"], "0.162.1");
    assert_eq!(corpus["clients"][0]["surface"], "responses");
    assert!(corpus["clients"][0]["output_cap"].is_null());
    assert_eq!(
        corpus["clients"][0]["budget_compatibility"],
        "unbounded; EggPool hard rules reject before dispatch under the proof contract"
    );
    assert_eq!(corpus["clients"][1]["version"], "1.18.35");
    assert_eq!(corpus["clients"][1]["output_cap"], 1024);
    assert_eq!(
        corpus["surface_fields"]["chat_completions"],
        serde_json::json!(["max_completion_tokens", "max_tokens"])
    );
    assert_eq!(
        corpus["surface_fields"]["responses"],
        serde_json::json!(["max_output_tokens", "max_completion_tokens", "max_tokens"])
    );
    assert_eq!(
        corpus["surface_fields"]["compact_responses"],
        corpus["surface_fields"]["responses"]
    );
    assert_eq!(
        corpus["surface_fields"]["anthropic_messages"],
        serde_json::json!(["max_tokens"])
    );
}

#[tokio::test]
async fn admission_preserves_routing_inputs_for_transcode_eligibility() {
    use eggpool::request::{AdmissionOptions, StaticRoutingFacts, admit_request};

    // Routing facts must preserve admission's transcode protocols and other
    // inputs; otherwise cross-surface requests lose upstream eligibility
    // without an admission error.
    let body = br#"{"model":"m","max_tokens":32,"messages":[{"role":"user","content":"hi"}]}"#;
    let admitted = admit_request(
        body.as_slice(),
        AdmissionOptions {
            client_surface: ClientSurface::Messages,
            ..AdmissionOptions::default()
        },
    )
    .expect("messages admission succeeds");
    let mut inputs = StaticRoutingFacts {
        requested_protocol: Some("anthropic".into()),
        transcode_protocols: vec!["openai".into(), "anthropic".into(), "gemini".into()],
        catalog_stale_after_s: Some(60),
        now: 1_700_000_000,
        ..StaticRoutingFacts::default()
    };
    inputs.capability_policy.insert("k".into(), "v".into());
    let facts = admitted.routing_facts(&inputs);
    assert_eq!(
        facts.transcode_protocols,
        vec![
            "openai".to_owned(),
            "anthropic".to_owned(),
            "gemini".to_owned()
        ]
    );
    assert_eq!(facts.requested_protocol.as_deref(), Some("anthropic"));
    assert_eq!(facts.catalog_stale_after_s, Some(60));
    assert_eq!(facts.now, 1_700_000_000);
    assert_eq!(facts.request_surface, "messages");
    assert_eq!(facts.budget_requested_output_tokens, Some(32));
}

#[tokio::test]
async fn provider_tariff_overflow_is_rejected_by_config_validation() {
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
        name: "budget-account".into(),
        ..Default::default()
    });
    provider.budget.max_microdollars_per_million_tokens = Some(u64::MAX);
    config.providers.insert("provider-a".into(), provider);
    assert!(
        config.validate().is_err(),
        "tariffs beyond i64 must be rejected"
    );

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
        name: "budget-account".into(),
        ..Default::default()
    });
    provider.budget.max_microdollars_per_million_tokens = Some(3_000_000);
    config.providers.insert("provider-a".into(), provider);
    config.validate().expect("in-range tariff validates");
}

#[tokio::test]
async fn hard_proof_flows_from_admission_through_claim_snapshot() {
    use eggpool::coordinator::budget_proof_for_claim;
    use eggpool::request::{AdmissionOptions, StaticRoutingFacts, admit_request};

    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(
        &budgets,
        None,
        hard_limits(Some(100_000_000), Some(1_000_000_000)),
    )
    .await;

    // Admission extracts the caller output cap and the byte-length input
    // bound; routing facts and the claim snapshot carry them untouched.
    let body =
        br#"{"model":"model-a","messages":[{"role":"user","content":"hi"}],"max_tokens":64}"#;
    let admitted = admit_request(
        body.as_slice(),
        AdmissionOptions {
            client_surface: ClientSurface::ChatCompletions,
            ..AdmissionOptions::default()
        },
    )
    .expect("chat admission succeeds");
    let mut inputs = StaticRoutingFacts::default();
    inputs.known_provider_ids.insert("provider-a".into());
    inputs.requested_protocol = Some("openai".into());
    let facts = admitted.routing_facts(&inputs);
    assert_eq!(facts.budget_requested_output_tokens, Some(64));
    let claim = fixture
        .router
        .select_and_claim(&facts, &BTreeSet::new())
        .await
        .unwrap()
        .expect("fixture route is selectable");
    assert_eq!(claim.budget_requested_output_tokens(), Some(64));
    assert!(claim.budget_input_worst_case_tokens() >= body.len() as i64);

    // The coordinator assembles the proof exactly as production does:
    // snapshot facts plus the selected provider's tariff snapshot.
    let worst = claim.budget_input_worst_case_tokens() + 64;
    let mut input = PublicationInput::new("budget-carriage", "openai", "openai", false, 1);
    input.budget_proof = Some(budget_proof_for_claim(&claim, Some(3_000_000)));
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(claim, input, Some(attribution()))
        .await
        .expect("carried proof publishes under hard rules");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let (held_tokens, held_micros, enforcement, bound_tokens, bound_micros, price) =
        reservation_hold(&fixture.database, published.identity.db_request_id).await;
    assert_eq!(held_tokens, worst * 2);
    assert_eq!(held_micros, worst * 2 * 3);
    assert_eq!(enforcement, "hard");
    assert_eq!(bound_tokens, worst * 2);
    assert_eq!(bound_micros, worst * 2 * 3);
    assert_eq!(price, Some("operator_tariff".to_owned()));
    fixture.database.close().await.unwrap();
}

// ---------------------------------------------------------------------------
// Crash recovery releases budget holds without folding usage or blocking the
// next admitted request.
// ---------------------------------------------------------------------------

async fn hold_status(database: &Database, request_id: i64) -> (String, Option<String>) {
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT status, settled_at FROM user_budget_reservations WHERE request_id = ?1",
                [request_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .unwrap()
}

async fn budget_row_counts(database: &Database) -> (i64, i64, i64) {
    database
        .call(|connection| {
            Ok((
                connection.query_row(
                    "SELECT count(*) FROM user_budget_reservations WHERE status = 'active'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row(
                    "SELECT count(*) FROM user_budget_attempt_usage",
                    [],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row("SELECT count(*) FROM user_budget_usage", [], |row| {
                    row.get::<_, i64>(0)
                })?,
            ))
        })
        .await
        .unwrap()
}

async fn concurrent_hard_rule(budgets: &UserBudgetService) {
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                tokens: Some(1_000_000),
                concurrent: Some(1),
                enforcement: BudgetEnforcement::Hard,
                ..Default::default()
            },
        )
        .await
        .expect("admin sets concurrent hard budget rule");
}

#[tokio::test]
async fn crash_after_publication_releases_user_hold_without_folding_usage() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    concurrent_hard_rule(&budgets).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-hold", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let request_id = published.identity.db_request_id;
    // The crash shape: committed publication, dead process. The hold is
    // durably active and no usage has been folded.
    assert_eq!(hold_status(&fixture.database, request_id).await.0, "active");
    assert_eq!(budget_row_counts(&fixture.database).await, (1, 0, 0));
    drop(published.claim);

    let report = CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("restart reconciliation succeeds");
    assert_eq!(report.requests_interrupted, 1);
    assert_eq!(report.user_budget_holds_released, 1);
    assert_eq!(report.instance_budget_holds_released, 0);
    assert!(report.classification.pending_requests_with_active_user_hold >= 1);

    // The hold is compensation, not credit: released, never settled, and no
    // usage bucket or attempt fact was folded.
    assert_eq!(
        hold_status(&fixture.database, request_id).await,
        ("released".to_owned(), None)
    );
    assert_eq!(budget_row_counts(&fixture.database).await, (0, 0, 0));
    let request_status: String = fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT status FROM requests WHERE id = ?1",
                [request_id],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert_eq!(request_status, "interrupted");

    // A second pass is a no-op: convergence is idempotent.
    let second = CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("second pass succeeds");
    assert!(second.converged);
    assert_eq!(second.user_budget_holds_released, 0);

    // The released hold frees the single concurrency slot: the next
    // admitted request publishes instead of wedging on a phantom hold.
    let next = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-next", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("next request admits after crash release");
    let PublicationOutcome::Published(next) = next else {
        panic!("next request should publish");
    };
    assert_eq!(
        hold_status(&fixture.database, next.identity.db_request_id)
            .await
            .0,
        "active"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn retry_after_crash_release_fails_closed_without_new_hold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-retry", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    drop(published.claim);
    CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("restart reconciliation succeeds");
    // The interrupted request can never settle, so a retry under the same
    // proxy id must deny instead of resurrecting a hold on dead work. The
    // duplicate gate refuses non-pending requests before any budget or
    // dispatch work happens.
    let retry = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-retry", 2, 100, Some(50), None),
            Some(attribution()),
        )
        .await;
    assert!(
        matches!(retry, Err(PublicationError::DuplicateConflict { .. })),
        "retry on an interrupted request must fail closed, got {retry:?}"
    );
    assert_eq!(budget_row_counts(&fixture.database).await, (0, 0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn compensated_publication_retry_reuses_hold_then_crash_releases_it() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let injector = PublicationFaultInjector::fail_once_at(PublicationStage::AfterCommit);
    let service = PublicationService::new(fixture.database.clone()).with_fault_injector(injector);
    let error = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-compensate", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect_err("post-commit interruption is surfaced");
    let PublicationError::PostCommit { mut interruption } = error else {
        panic!("expected retained post-commit identity");
    };
    let request_id = interruption.identity.db_request_id;
    service
        .compensate_post_commit(&mut interruption)
        .await
        .expect("compensation converges");
    // In-process compensation releases the legacy reservation but keeps the
    // request pending with its budget hold: a retry must reuse the same
    // hold rather than leak a second one.
    assert_eq!(hold_status(&fixture.database, request_id).await.0, "active");
    let retry = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-compensate", 2, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("retry reuses the compensated hold");
    let PublicationOutcome::Published(retried) = retry else {
        panic!("retry should publish a second attempt");
    };
    assert_eq!(retried.identity.db_request_id, request_id);
    assert_eq!(budget_row_counts(&fixture.database).await, (1, 0, 0));
    // Crash before the retry dispatches: the extended hold converges on
    // restart with no usage folded.
    drop(retried.claim);
    let report = CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("restart reconciliation succeeds");
    assert_eq!(report.user_budget_holds_released, 1);
    assert_eq!(
        hold_status(&fixture.database, request_id).await,
        ("released".to_owned(), None)
    );
    assert_eq!(budget_row_counts(&fixture.database).await, (0, 0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn settled_request_survives_restart_without_double_fold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-settled", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let request_id = published.identity.db_request_id;
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &published.identity,
            FinalizationData::default(),
            Some(published.claim),
        )
        .await
        .expect("terminal request settles");
    assert_eq!(
        hold_status(&fixture.database, request_id).await.0,
        "settled"
    );
    assert_eq!(budget_row_counts(&fixture.database).await, (0, 1, 2));
    // A restart after settlement must not touch the settled hold or fold
    // usage a second time.
    let report = CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("restart reconciliation succeeds");
    assert_eq!(report.user_budget_holds_released, 0);
    assert_eq!(report.instance_budget_holds_released, 0);
    assert!(report.converged);
    assert_eq!(
        hold_status(&fixture.database, request_id).await.0,
        "settled"
    );
    assert_eq!(budget_row_counts(&fixture.database).await, (0, 1, 2));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn duplicate_terminal_after_crash_release_cannot_double_fold() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-duplicate", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let identity = published.identity.clone();
    drop(published.claim);
    CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("restart reconciliation succeeds");
    // A stale duplicate terminal command for the interrupted request
    // conflicts instead of folding usage onto a released hold.
    let duplicate = DurableFinalizer::new(fixture.database.clone())
        .finalize_request(&identity, FinalizationData::default(), None)
        .await;
    assert!(
        matches!(duplicate, Err(FinalizationError::TerminalConflict { .. })),
        "duplicate terminal must conflict, got {duplicate:?}"
    );
    assert_eq!(budget_row_counts(&fixture.database).await, (0, 0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn cancel_terminalizes_and_settles_user_hold_conservatively() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-crash-cancel", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let request_id = published.identity.db_request_id;
    let held: i64 = fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT held_microdollars FROM user_budget_reservations WHERE request_id = ?1",
                [request_id],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::ClientCancelled,
                ..FinalizationData::default()
            },
            Some(published.claim),
        )
        .await
        .expect("cancel terminalizes");
    // Cancel is terminal: the hold settles at the conservative unknown-usage
    // charge and a restart leaves it untouched. Day and month buckets each
    // carry the held charge exactly once.
    assert_eq!(
        hold_status(&fixture.database, request_id).await.0,
        "settled"
    );
    let bucket_costs: Vec<i64> = fixture
        .database
        .call(|connection| {
            let mut statement = connection
                .prepare("SELECT cost_microdollars FROM user_budget_usage ORDER BY window")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect::<Result<Vec<_>, _>>()
        })
        .await
        .unwrap();
    assert_eq!(bucket_costs, vec![held, held]);
    let report = CrashReconciler::new(fixture.database.clone())
        .reconcile_once()
        .await
        .expect("restart reconciliation succeeds");
    assert!(report.converged);
    assert_eq!(report.user_budget_holds_released, 0);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn backup_during_active_reservation_captures_hold_verbatim() {
    let directory = tempfile::tempdir().expect("temp root");
    let config_path = directory.path().join("config.toml");
    let db_path = directory.path().join("usage.sqlite3");
    let mut config = Config::default();
    config.database.path = db_path.display().to_string();
    std::fs::write(&config_path, toml::to_string(&config).expect("config TOML"))
        .expect("config writes");
    let fixture = fixture_on(&DatabaseConfig {
        path: db_path.display().to_string(),
        ..Default::default()
    })
    .await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule(&budgets, None, hard_limits(Some(1_000_000), None)).await;
    let outcome = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-backup-hold", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("bounded hard-token request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let request_id = published.identity.db_request_id;

    // Snapshot while the hold is active: the online backup must carry the
    // pending request and its active hold exactly as committed.
    let service = BackupService::from_config(&config_path, &config)
        .with_output_dir(directory.path().join("backups"));
    let archive = service
        .create(&fixture.database)
        .await
        .expect("backup during active hold")
        .archive;
    BackupService::validate_archive(&archive).expect("archive validates");

    // Restore over the live paths and prove the hold survived the round
    // trip with its active status and held amounts intact. The WAL is
    // checkpointed before close so no stale sidecar can shadow the
    // restored image on reopen.
    drop(published.claim);
    fixture
        .database
        .call(|connection| {
            connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
            Ok(())
        })
        .await
        .expect("wal checkpoints");
    fixture
        .database
        .close()
        .await
        .expect("live database closes");
    let restored = service.recover(&archive).expect("restore");
    assert_eq!(restored.database, db_path);
    let reopened = Database::open(DatabaseConfig {
        path: db_path.display().to_string(),
        ..Default::default()
    })
    .await
    .expect("restored database opens");
    let request_status: String = reopened
        .call(move |connection| {
            connection.query_row(
                "SELECT status FROM requests WHERE id = ?1",
                [request_id],
                |row| row.get(0),
            )
        })
        .await
        .unwrap();
    assert_eq!(request_status, "pending");
    assert_eq!(hold_status(&reopened, request_id).await.0, "active");
    // The restored copy reconciles exactly like a crashed live database:
    // the request interrupts and the hold releases with no usage folded.
    let report = CrashReconciler::new(reopened.clone())
        .reconcile_once()
        .await
        .expect("restored database reconciles");
    assert_eq!(report.requests_interrupted, 1);
    assert_eq!(report.user_budget_holds_released, 1);
    assert_eq!(hold_status(&reopened, request_id).await.0, "released");
    reopened.close().await.expect("restored database closes");
}

#[tokio::test]
async fn usage_windows_are_not_added_and_remaining_subtracts_holds() {
    let fixture = fixture().await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash)
                 VALUES ('budget-other', 'budget-other', 'budget-other', 'member', 'test-hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_budget_usage(
                    user_id, model_id, window, window_start, request_count)
                 VALUES ('budget-member', 'model-a', 'day', date('now'), 40),
                        ('budget-member', 'model-a', 'month', strftime('%Y-%m-01', 'now'), 40),
                        ('budget-member', 'model-a', 'day', '2000-01-01', 40),
                        ('budget-other', 'model-a', 'day', date('now'), 99)",
                [],
            )?;
            for _ in 0..10 {
                connection.execute(
                    "INSERT INTO requests(account_id, model_id, status) VALUES (1, 'model-a', 'pending')",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO user_budget_reservations(
                        request_id, user_id, model_id, policy_version, day_start, month_start,
                        held_requests, held_tokens, held_microdollars, status, expires_at)
                     VALUES (last_insert_rowid(), 'budget-member', 'model-a', 1, date('now'),
                             strftime('%Y-%m-01', 'now'), 1, 0, 0, 'active', '2999-01-01')",
                    [],
                )?;
            }
            Ok(())
        })
        .await
        .expect("usage fixture inserts");
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "budget-admin",
            "budget-member",
            Some("model-a"),
            BudgetWindow::Day,
            BudgetLimits {
                requests: Some(100),
                tokens: None,
                microdollars: None,
                concurrent: None,
                enforcement: BudgetEnforcement::Estimated,
            },
        )
        .await
        .expect("request ceiling is recorded");
    let allowance = budgets
        .current_allowance("budget-member")
        .await
        .expect("allowance reads");
    assert_eq!(allowance.len(), 1);
    assert_eq!(allowance[0].requests.settled, 40);
    assert_eq!(allowance[0].requests.held, 10);
    assert_eq!(allowance[0].requests.remaining, Some(50));
    assert_eq!(allowance[0].tokens.ceiling, None);
    assert_eq!(allowance[0].tokens.remaining, None);
    let other = budgets
        .current_allowance("budget-other")
        .await
        .expect("other allowance reads");
    assert!(other.is_empty());
    let snapshot = budgets
        .admin_usage_by_window(500)
        .await
        .expect("admin windows read");
    let current_day: i64 = snapshot
        .rows
        .iter()
        .filter(|row| {
            row.window == BudgetWindow::Day
                && row.window_start == snapshot.day_start
                && row.username == "budget-member"
        })
        .map(|row| row.request_count)
        .sum();
    let current_month: i64 = snapshot
        .rows
        .iter()
        .filter(|row| row.window == BudgetWindow::Month && row.window_start == snapshot.month_start)
        .map(|row| row.request_count)
        .sum();
    assert_eq!(current_day, 40);
    assert_eq!(current_month, 40);
    assert_ne!(current_day + current_month, current_day);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn anchored_five_hour_rule_starts_one_session_and_reuses_it() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let mut starts = Vec::new();
    for proxy in ["budget-session-1", "budget-session-2"] {
        let outcome = PublicationService::new(fixture.database.clone())
            .publish_attributed(
                claim(&fixture).await,
                hard_input(proxy, 1, 100, Some(50), None),
                Some(attribution()),
            )
            .await
            .expect("anchored request publishes");
        let PublicationOutcome::Published(published) = outcome else {
            panic!("anchored request should publish");
        };
        let (five_hour, week) =
            reservation_anchors(&fixture.database, published.identity.db_request_id).await;
        assert!(
            five_hour.is_some(),
            "the reservation records the session it was admitted under"
        );
        assert_eq!(week, None, "a five-hour rule claims no weekly period");
        starts.push(five_hour.expect("session start"));
    }
    assert_eq!(
        starts[0], starts[1],
        "a second admission inside the session reuses its start"
    );
    let period = stored_user_period(&fixture.database, "budget-member", BudgetWindow::FiveHour)
        .await
        .expect("the admitted session is persisted");
    assert_eq!(period.0, starts[0], "the stored period is the claimed one");
    assert!(
        period.1 > starts[0],
        "a session ends after it starts, got {} then {}",
        starts[0],
        period.1
    );
    assert_eq!(
        stored_user_period(&fixture.database, "budget-member", BudgetWindow::Week).await,
        None,
        "no weekly period is created for a five-hour rule"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn denied_anchored_admission_never_starts_a_session() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let result = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-denied-session", 1, 100, None, None),
            Some(attribution()),
        )
        .await;
    assert!(
        matches!(result, Err(PublicationError::BudgetNotEnforceable)),
        "an unbounded hard request is denied, got {result:?}"
    );
    assert_eq!(
        stored_user_period(&fixture.database, "budget-member", BudgetWindow::FiveHour).await,
        None,
        "a denied admission must not start a session"
    );
    assert_eq!(table_counts(&fixture.database).await, (0, 0));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn expired_five_hour_period_restarts_at_the_next_admission() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let first = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-restart-1", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("first admission publishes");
    let PublicationOutcome::Published(first) = first else {
        panic!("first admission should publish");
    };
    // The first admission opened a session; it becomes the aged start below.
    let (opened, _) = reservation_anchors(&fixture.database, first.identity.db_request_id).await;
    assert!(opened.is_some(), "first session start");
    // Age the session past its end without touching the rule: the next
    // admission must open a fresh one rather than stay inside a dead period.
    let aged_start = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-2 hours')",
        None,
    )
    .await;
    let aged_end = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-1 second')",
        None,
    )
    .await;
    aged_period(
        &fixture.database,
        BudgetWindow::FiveHour,
        &aged_start,
        &aged_end,
    )
    .await;
    let second = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-restart-2", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("second admission publishes");
    let PublicationOutcome::Published(second) = second else {
        panic!("second admission should publish");
    };
    let (restarted, _) =
        reservation_anchors(&fixture.database, second.identity.db_request_id).await;
    let restarted = restarted.expect("second session start");
    assert!(
        restarted > aged_start,
        "the expired session is replaced, got {restarted} for {aged_start}"
    );
    let period = stored_user_period(&fixture.database, "budget-member", BudgetWindow::FiveHour)
        .await
        .expect("the restarted session is persisted");
    assert_eq!(period.0, restarted);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn weekly_period_advances_on_the_stored_phase() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::Week,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let first = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-week-1", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("weekly admission publishes");
    let PublicationOutcome::Published(first) = first else {
        panic!("weekly admission should publish");
    };
    let (five_hour, opened) =
        reservation_anchors(&fixture.database, first.identity.db_request_id).await;
    assert_eq!(five_hour, None, "a weekly rule claims no five-hour period");
    let opened = opened.expect("weekly start");
    // Eight days in, the first week has elapsed and the second week is one
    // day underway, so the next period is the second week of the same phase:
    // exactly seven days after the first start, never "now plus seven" which
    // would drift the reset instant.
    let aged_start =
        sql_timestamp(&fixture.database, "SELECT datetime('now', '-8 days')", None).await;
    let aged_end = sql_timestamp(&fixture.database, "SELECT datetime('now', '-1 day')", None).await;
    aged_period(
        &fixture.database,
        BudgetWindow::Week,
        &aged_start,
        &aged_end,
    )
    .await;
    let expected = sql_timestamp(
        &fixture.database,
        "SELECT datetime(?1, '+7 days')",
        Some(&aged_start),
    )
    .await;
    let second = PublicationService::new(fixture.database.clone())
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-week-2", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("second weekly admission publishes");
    let PublicationOutcome::Published(second) = second else {
        panic!("second weekly admission should publish");
    };
    let (_, advanced) = reservation_anchors(&fixture.database, second.identity.db_request_id).await;
    assert_eq!(
        advanced.expect("advanced weekly start"),
        expected,
        "the weekly period advances on the stored phase"
    );
    let period = stored_user_period(&fixture.database, "budget-member", BudgetWindow::Week)
        .await
        .expect("the advanced week is persisted");
    assert_eq!(period.0, expected);
    let now = sql_timestamp(&fixture.database, "SELECT datetime('now')", None).await;
    assert!(
        period.0 <= now,
        "the rolled week starts in its active phase, got {} for {now}",
        period.0
    );
    assert_ne!(period.0, opened);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn unused_anchored_rule_reports_no_period_start() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::Week,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::Day,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let today = sql_timestamp(&fixture.database, "SELECT date('now')", None).await;
    let allowance = budgets
        .current_allowance("budget-member")
        .await
        .expect("allowance reads");
    assert_eq!(allowance.len(), 2);
    let day = allowance
        .iter()
        .find(|row| row.window == BudgetWindow::Day)
        .expect("day rule is listed");
    assert_eq!(day.window_start, today, "a calendar window keeps its date");
    let week = allowance
        .iter()
        .find(|row| row.window == BudgetWindow::Week)
        .expect("week rule is listed");
    assert_eq!(
        week.window_start, PERIOD_NOT_STARTED,
        "an anchored rule that never admitted shows no fabricated period"
    );
    assert_eq!(week.requests.held, 0);
    fixture.database.close().await.unwrap();
}

async fn assert_expired_anchored_period_reports_not_started(
    window: BudgetWindow,
    start_sql: &str,
    proxy_prefix: &str,
) {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        window,
        BudgetLimits {
            requests: Some(2),
            enforcement: BudgetEnforcement::Estimated,
            ..Default::default()
        },
    )
    .await;
    let service = PublicationService::new(fixture.database.clone());
    let opened = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input(&format!("{proxy_prefix}-1"), 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("anchored admission publishes");
    let PublicationOutcome::Published(opened) = opened else {
        panic!("anchored admission should publish");
    };
    let aged_start = sql_timestamp(&fixture.database, start_sql, None).await;
    let aged_end = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-1 second')",
        None,
    )
    .await;
    let anchor_column = match window {
        BudgetWindow::FiveHour => "five_hour_start",
        BudgetWindow::Week => "week_start",
        _ => panic!("test covers anchored windows"),
    };
    let request_id = opened.identity.db_request_id;
    let moved_start = aged_start.clone();
    fixture
        .database
        .call(move |connection| {
            connection.execute(
                &format!(
                    "UPDATE user_budget_reservations SET {anchor_column} = ?1 WHERE request_id = ?2"
                ),
                [moved_start.as_str(), &request_id.to_string()],
            )?;
            Ok(())
        })
        .await
        .expect("reservation anchor moves to the aged period");
    aged_period(&fixture.database, window, &aged_start, &aged_end).await;
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &opened.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                ..FinalizationData::default()
            },
            Some(opened.claim),
        )
        .await
        .expect("settlement succeeds");
    assert_eq!(
        settled_usage_requests(&fixture.database, window, &aged_start).await,
        1,
        "the settled request is stored in the aged period"
    );
    let stored_before = stored_user_period(&fixture.database, "budget-member", window).await;
    assert_eq!(
        stored_before,
        Some((aged_start.clone(), aged_end.clone())),
        "the expired stored period is present before the read"
    );

    let allowance = budgets
        .current_allowance("budget-member")
        .await
        .expect("allowance reads");
    let row = allowance
        .iter()
        .find(|row| row.window == window)
        .expect("anchored rule is listed");
    assert_eq!(
        row.window_start, PERIOD_NOT_STARTED,
        "an expired period reads as not started"
    );
    assert_eq!(row.requests.settled, 0, "expired usage is not reported");
    assert_eq!(row.requests.held, 0, "expired holds are not reported");
    assert_eq!(
        row.requests.remaining,
        Some(2),
        "remaining allowance is the full ceiling"
    );
    assert_eq!(
        stored_user_period(&fixture.database, "budget-member", window).await,
        stored_before,
        "a read neither persists nor fabricates a period"
    );
    assert_eq!(
        settled_usage_requests(&fixture.database, window, &aged_start).await,
        1,
        "the settled row remains in the period it was admitted in"
    );

    let next = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input(&format!("{proxy_prefix}-2"), 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("the next admission publishes");
    let PublicationOutcome::Published(next) = next else {
        panic!("the next admission should publish");
    };
    let (next_five_hour, next_week) =
        reservation_anchors(&fixture.database, next.identity.db_request_id).await;
    let next_start = match window {
        BudgetWindow::FiveHour => next_five_hour.expect("next five-hour start"),
        BudgetWindow::Week => next_week.expect("next weekly start"),
        _ => unreachable!(),
    };
    assert_ne!(
        next_start, aged_start,
        "the next admission opens a fresh period"
    );
    let after = budgets
        .current_allowance("budget-member")
        .await
        .expect("allowance reads after the new admission");
    let after_row = after
        .iter()
        .find(|row| row.window == window)
        .expect("anchored rule remains listed");
    assert_eq!(after_row.window_start, next_start);
    assert_eq!(
        after_row.requests.settled, 0,
        "the freshly opened period starts empty"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn expired_five_hour_period_reads_not_started_until_next_admission() {
    assert_expired_anchored_period_reports_not_started(
        BudgetWindow::FiveHour,
        "SELECT datetime('now', '-2 hours')",
        "expired-read-five-hour",
    )
    .await;
}

#[tokio::test]
async fn expired_weekly_period_reads_not_started_until_next_admission() {
    assert_expired_anchored_period_reports_not_started(
        BudgetWindow::Week,
        "SELECT datetime('now', '-8 days')",
        "expired-read-week",
    )
    .await;
}

#[tokio::test]
async fn five_hour_period_holds_until_its_end_and_rolls_at_it() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let opened = publish_five_hour(&fixture, "budget-bound-1").await;
    // Strictly inside the period the session is reused. A thirty-second margin
    // keeps this deterministic: timestamps have one-second resolution, so an
    // exactly-one-second margin would race the real clock rather than the
    // comparison under test.
    let inside = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '+30 seconds')",
        None,
    )
    .await;
    set_period_end(&fixture.database, BudgetWindow::FiveHour, &inside).await;
    let reused = publish_five_hour(&fixture, "budget-bound-2").await;
    assert_eq!(
        reused, opened,
        "a request strictly inside the period keeps the session"
    );
    // Past the end the period is over: the next admission opens a new one.
    let aged_start = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-2 hours')",
        None,
    )
    .await;
    let aged_end = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-1 second')",
        None,
    )
    .await;
    aged_period(
        &fixture.database,
        BudgetWindow::FiveHour,
        &aged_start,
        &aged_end,
    )
    .await;
    let rolled = publish_five_hour(&fixture, "budget-bound-3").await;
    assert!(
        rolled > aged_start,
        "a request at or past the end opens the next period, got {rolled} for {aged_start}"
    );
    assert_eq!(period_row_count(&fixture.database).await, 1);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn weekly_period_skips_a_long_idle_gap() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::Week,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let opened = publish_week(&fixture, "budget-idle-1").await;
    assert!(!opened.is_empty());
    // Twenty-two days idle is more than three whole weeks, so the next period
    // is the fourth week of the same phase: exactly twenty-one days after the
    // stored start, never "now plus seven".
    let aged_start = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-22 days')",
        None,
    )
    .await;
    let aged_end = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-15 days')",
        None,
    )
    .await;
    aged_period(
        &fixture.database,
        BudgetWindow::Week,
        &aged_start,
        &aged_end,
    )
    .await;
    let expected = sql_timestamp(
        &fixture.database,
        "SELECT datetime(?1, '+21 days')",
        Some(&aged_start),
    )
    .await;
    let advanced = publish_week(&fixture, "budget-idle-2").await;
    assert_eq!(
        advanced, expected,
        "a long idle gap still lands on the stored phase"
    );
    let now = sql_timestamp(&fixture.database, "SELECT datetime('now')", None).await;
    assert!(
        advanced <= now,
        "the rolled week starts in its active phase, got {advanced} for {now}"
    );
    assert_eq!(period_row_count(&fixture.database).await, 1);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn concurrent_admissions_open_one_session() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let service = PublicationService::new(fixture.database.clone());
    let (first, second) = tokio::join!(
        service.publish_attributed(
            claim(&fixture).await,
            hard_input("budget-race-1", 1, 100, Some(50), None),
            Some(attribution()),
        ),
        service.publish_attributed(
            claim(&fixture).await,
            hard_input("budget-race-2", 1, 100, Some(50), None),
            Some(attribution()),
        )
    );
    let mut starts = Vec::new();
    for result in [first, second] {
        let PublicationOutcome::Published(published) =
            result.expect("both concurrent admissions publish")
        else {
            panic!("concurrent admission should publish");
        };
        let (five_hour, _) =
            reservation_anchors(&fixture.database, published.identity.db_request_id).await;
        starts.push(five_hour.expect("concurrent session start"));
    }
    assert_eq!(
        starts[0], starts[1],
        "concurrent admissions agree on one session"
    );
    assert_eq!(
        period_row_count(&fixture.database).await,
        1,
        "concurrent admissions create exactly one period row"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_settled_request_stays_in_the_period_it_was_admitted_in() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        BudgetLimits {
            requests: Some(2),
            enforcement: BudgetEnforcement::Estimated,
            ..Default::default()
        },
    )
    .await;
    let service = PublicationService::new(fixture.database.clone());
    let settled = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-straddle-1", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("first admission publishes");
    let PublicationOutcome::Published(settled) = settled else {
        panic!("first admission should publish");
    };
    let (opened, _) = reservation_anchors(&fixture.database, settled.identity.db_request_id).await;
    opened.expect("opened session");
    // Move the request into an earlier session, which is the straddle this test
    // is about: the request is admitted in one period and settled after the
    // period has ended. Rewriting the reservation keeps the anchor and its usage
    // bucket consistent while making the two periods provably distinct.
    let older = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-2 hours')",
        None,
    )
    .await;
    let admitted = settled.identity.db_request_id;
    let moved = older.clone();
    fixture
        .database
        .call(move |connection| {
            connection.execute(
                "UPDATE user_budget_reservations SET five_hour_start = ?1
                 WHERE request_id = ?2",
                [moved.as_str(), &admitted.to_string()],
            )?;
            Ok(())
        })
        .await
        .expect("reservation moves to the earlier session");
    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &settled.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
                ..FinalizationData::default()
            },
            Some(settled.claim),
        )
        .await
        .expect("settlement succeeds");
    assert_eq!(
        settled_usage_requests(&fixture.database, BudgetWindow::FiveHour, &older).await,
        1,
        "settlement folds into the period the request was admitted in"
    );
    // Close that session, then admit again: the new period starts empty while the
    // settled request stays counted in the one it belongs to.
    let aged_end = sql_timestamp(
        &fixture.database,
        "SELECT datetime('now', '-1 second')",
        None,
    )
    .await;
    aged_period(&fixture.database, BudgetWindow::FiveHour, &older, &aged_end).await;
    let next = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-straddle-2", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("second admission publishes in the next period");
    let PublicationOutcome::Published(next) = next else {
        panic!("second admission should publish");
    };
    let (current, _) = reservation_anchors(&fixture.database, next.identity.db_request_id).await;
    let current = current.expect("current session");
    assert!(
        current > older,
        "the period reset past the settled session, got {current} for {older}"
    );
    let allowance = budgets
        .current_allowance("budget-member")
        .await
        .expect("allowance reads");
    let five_hour = allowance
        .iter()
        .find(|row| row.window == BudgetWindow::FiveHour)
        .expect("five-hour rule is listed");
    assert_eq!(five_hour.window_start, current);
    assert_eq!(five_hour.requests.settled, 0, "the new period starts empty");
    assert_eq!(
        settled_usage_requests(&fixture.database, BudgetWindow::FiveHour, &older).await,
        1,
        "the settled request still counts in the period it was admitted in"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn retry_without_a_stored_anchor_fails_closed() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    hard_rule_in(
        &budgets,
        None,
        BudgetWindow::FiveHour,
        hard_limits(Some(1_000_000), None),
    )
    .await;
    let service = PublicationService::new(fixture.database.clone());
    let first = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-noanchor", 1, 100, Some(50), None),
            Some(attribution()),
        )
        .await
        .expect("first admission publishes");
    let PublicationOutcome::Published(first) = first else {
        panic!("first admission should publish");
    };
    DurableFinalizer::new(fixture.database.clone())
        .finalize_failed_attempt(
            &first.identity,
            FinalizationData {
                outcome: FinalizationOutcome::UpstreamError,
                status_code: Some(502),
                ..FinalizationData::default()
            },
            Some(first.claim),
        )
        .await
        .expect("failed attempt keeps the logical hold");
    // Simulate a reservation admitted before the anchored windows existed: it
    // carries no session, so the retry cannot be evaluated and must not claim a
    // new one.
    let admitted = first.identity.db_request_id;
    fixture
        .database
        .call(move |connection| {
            connection.execute(
                "UPDATE user_budget_reservations SET five_hour_start = NULL
                 WHERE request_id = ?1",
                [admitted],
            )?;
            Ok(())
        })
        .await
        .expect("anchor is cleared");
    let before = stored_user_period(&fixture.database, "budget-member", BudgetWindow::FiveHour)
        .await
        .expect("session exists");
    let retry = service
        .publish_attributed(
            claim(&fixture).await,
            hard_input("budget-noanchor", 2, 100, Some(50), None),
            Some(attribution()),
        )
        .await;
    assert!(
        matches!(retry, Err(PublicationError::BudgetExceeded)),
        "a retry without a stored anchor must fail closed, got {retry:?}"
    );
    assert_eq!(
        stored_user_period(&fixture.database, "budget-member", BudgetWindow::FiveHour).await,
        Some(before),
        "a denied retry must not re-claim a period"
    );
    assert_eq!(period_row_count(&fixture.database).await, 1);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn profile_concurrency_ceiling_bounds_member_reservations_without_a_rule() {
    let fixture = fixture().await;
    let service = PublicationService::new(fixture.database.clone());
    let tier = eggpool::model_policy::ProfileRateTier {
        max_concurrent: Some(1),
        ..eggpool::model_policy::ProfileRateTier::default()
    };

    let mut first = PublicationInput::new("profile-tier-a", "openai", "openai", false, 1);
    first.plan_rate_tier = tier;
    let outcome = service
        .publish_attributed(claim(&fixture).await, first, Some(attribution()))
        .await
        .expect("the first request fits the profile ceiling");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("the first request should publish");
    };

    let mut second = PublicationInput::new("profile-tier-b", "openai", "openai", false, 1);
    second.plan_rate_tier = tier;
    let denied = service
        .publish_attributed(claim(&fixture).await, second, Some(attribution()))
        .await;
    assert!(
        matches!(denied, Err(PublicationError::BudgetExceeded)),
        "a second concurrent reservation exceeds the profile ceiling, got {denied:?}"
    );
    assert_eq!(
        fixture
            .database
            .call(|connection| {
                Ok((
                    connection.query_row("SELECT count(*) FROM requests", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row("SELECT count(*) FROM request_attempts", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                ))
            })
            .await
            .unwrap(),
        (1, 1),
        "a profile refusal writes no request row and consumes no attempt"
    );

    DurableFinalizer::new(fixture.database.clone())
        .finalize_request(
            &published.identity,
            FinalizationData::default(),
            Some(published.claim),
        )
        .await
        .expect("terminal settlement releases the profile reservation");
    let mut third = PublicationInput::new("profile-tier-c", "openai", "openai", false, 1);
    third.plan_rate_tier = tier;
    let admitted = service
        .publish_attributed(claim(&fixture).await, third, Some(attribution()))
        .await;
    assert!(
        matches!(admitted, Ok(PublicationOutcome::Published(_))),
        "settlement frees the ceiling for the next request, got {admitted:?}"
    );

    let fourth = service.publish_attributed(
        claim(&fixture).await,
        PublicationInput::new("profile-free-a", "openai", "openai", false, 1),
        Some(attribution()),
    );
    let fifth = service.publish_attributed(
        claim(&fixture).await,
        PublicationInput::new("profile-free-b", "openai", "openai", false, 1),
        Some(attribution()),
    );
    let (fourth, fifth) = tokio::join!(fourth, fifth);
    assert!(
        matches!(fourth, Ok(PublicationOutcome::Published(_)))
            && matches!(fifth, Ok(PublicationOutcome::Published(_))),
        "without a profile ceiling the member holds two reservations: {fourth:?} {fifth:?}"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_rate_tier_does_not_widen_the_instance_concurrency_ceiling_for_either_funding_source() {
    for (source, plan_funded) in [("plan", true), ("prepaid", false)] {
        let fixture = fixture().await;
        // Accounting is enabled for this milestone, so the admitted model must
        // carry a complete priced tariff. The price only selects the priced
        // state: the hold and the funding split come from the budget rules and
        // the ledger, never from the tariff.
        eggpool::billing::tariff::set_path(
            &fixture.database,
            eggpool::billing::tariff::TariffPrice {
                provider_id: "provider-a".to_owned(),
                model_id: "model-a".to_owned(),
                input_price: 1_000_000,
                output_price: 1_000_000,
                cache_read_price: 0,
                cache_write_price: 0,
                free: false,
            },
            "budget-admin",
        )
        .await
        .expect("priced tariff installs");
        eggpool::instance_budget::InstanceBudgetService::new(fixture.database.clone())
            .set_rule(
                "budget-admin",
                None,
                BudgetWindow::Day,
                BudgetLimits {
                    concurrent: Some(1),
                    ..Default::default()
                },
            )
            .await
            .expect("instance concurrency rule set");
        if plan_funded {
            fixture
                .database
                .call(|connection| {
                    connection.execute(
                        "INSERT INTO commercial_plans \
                         (id, name, price_microdollars, grant_microdollars) \
                         VALUES ('budget-tier-plan', 'Budget tier plan', 0, 1000000)",
                        [],
                    )?;
                    Ok(())
                })
                .await
                .expect("plan row inserts");
            eggpool::billing::ledger::open_plan_period(
                &fixture.database,
                eggpool::billing::ledger::PlanGrantRequest {
                    account_id: "budget-member",
                    plan_id: "budget-tier-plan",
                    actor: "budget-admin",
                    period_start: "2020-01-01 00:00:00",
                    period_end: "2999-01-01 00:00:00",
                    rail_reference: None,
                    rail_amount_microdollars: None,
                },
            )
            .await
            .expect("plan allowance opens");
        } else {
            eggpool::billing::ledger::apply_adjustment(
                &fixture.database,
                "budget-member",
                eggpool::billing::ledger::Bucket::Prepaid,
                1000000,
                "budget-admin",
                "test fixture credit",
            )
            .await
            .expect("prepaid balance opens");
        }

        let tier = eggpool::model_policy::ProfileRateTier {
            max_concurrent: Some(12),
            ..Default::default()
        };
        let service = PublicationService::new(fixture.database.clone()).with_accounting(true, None);
        let mut first_input = PublicationInput::new(
            format!("instance-tier-{source}-a"),
            "openai",
            "openai",
            false,
            1,
        );
        first_input.plan_rate_tier = tier;
        first_input.prepaid_rate_tier = tier;
        let first = service
            .publish_attributed(claim(&fixture).await, first_input, Some(attribution()))
            .await
            .expect("first request fits the broader rate tier");
        let PublicationOutcome::Published(first) = first else {
            panic!("first request should publish");
        };
        first
            .claim
            .release_active_claim()
            .expect("local claim releases while durable reservation remains active");
        let split: (i64, i64) = fixture
            .database
            .call(|connection| {
                connection.query_row(
                    "SELECT plan_microdollars, prepaid_microdollars \
                     FROM billing_reservation_splits WHERE account_id = 'budget-member'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })
            .await
            .expect("first request funding split");
        if plan_funded {
            assert!(split.0 > 0);
            assert_eq!(split.1, 0);
        } else {
            assert_eq!(split.0, 0);
            assert!(split.1 > 0);
        }

        let mut second_input = PublicationInput::new(
            format!("instance-tier-{source}-b"),
            "openai",
            "openai",
            false,
            1,
        );
        second_input.plan_rate_tier = tier;
        second_input.prepaid_rate_tier = tier;
        let second = service
            .publish_attributed(claim(&fixture).await, second_input, Some(attribution()))
            .await;
        assert!(
            matches!(second, Err(PublicationError::BudgetExceeded)),
            "the existing instance concurrency ceiling remains tighter than the {source} rate tier"
        );
        let rows = fixture
            .database
            .call(|connection| {
                Ok((
                    connection.query_row("SELECT COUNT(*) FROM requests", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row("SELECT COUNT(*) FROM request_attempts", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row(
                        "SELECT COUNT(*) FROM instance_budget_reservations",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?,
                    connection.query_row(
                        "SELECT COUNT(*) FROM billing_reservation_splits",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?,
                ))
            })
            .await
            .expect("refusal row counts");
        assert_eq!(
            rows,
            (1, 1, 1, 1),
            "the refusal creates no request, attempt, or reservation"
        );
        fixture.database.close().await.unwrap();
    }
}
