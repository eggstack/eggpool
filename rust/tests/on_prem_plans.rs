//! Public-deployment M003: plans as durable commercial policy bundles.
//!
//! A plan bundles model authorization with per-window limits. Assignment
//! materializes ordinary budget rules and a policy-profile assignment in one
//! transaction, so admission keeps exactly one evaluator. These tests cover
//! the materialization, its rollback, its versioning, the displaced profile,
//! and the intersection between a plan cap and an ad-hoc or instance cap.

use std::collections::BTreeSet;

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    commercial_plan::{
        CommercialPlanError, CommercialPlanLimit, CommercialPlanService, PlanDefinition,
    },
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    coordinator::{PublicationError, PublicationInput, PublicationOutcome, PublicationService},
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    health::HealthManager,
    instance_budget::InstanceBudgetService,
    model_policy::{ModelPolicyService, ProfileRateTier},
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
    user_budget::{
        BudgetEnforcement, BudgetLimits, BudgetRuleSource, BudgetWindow, UserBudgetService,
    },
};

struct Fixture {
    database: Database,
    router: RoutingRouter,
}

async fn fixture() -> Fixture {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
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
                 VALUES (1, 'plan-account', 'UNUSED', 1, 'provider-a')",
                [],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)
                 VALUES ('model-a', 'openai', 'provider-a', 'resolved')",
                [],
            )?;
            for (id, role) in [("plan-admin", "admin"), ("plan-member", "member")] {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash)
                     VALUES (?1, ?1, ?1, ?2, 'test-hash')",
                    [id, role],
                )?;
            }
            Ok(())
        })
        .await
        .expect("fixture rows insert");

    let mut config = Config::default();
    let mut provider = ProviderConfig {
        id: "provider-a".into(),
        base_url: "https://provider.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(AccountConfig {
        name: "plan-account".into(),
        ..Default::default()
    });
    config.providers.insert("provider-a".into(), provider);
    config.validate().expect("fixture config validates");
    let registry = AccountRegistry::from_config(
        &config,
        &[Account {
            id: 1,
            name: "plan-account".into(),
            api_key_env: "UNUSED".into(),
            enabled: true,
            weight: 1.0,
            provider_id: "provider-a".into(),
        }],
        &CredentialStore::default(),
    )
    .expect("registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("plan-account", "provider-a");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("plan-account", "provider-a", &[model], true, true)
        .expect("catalog model");
    let health = HealthManager::new();
    for identity in registry.all() {
        health.register_account(identity.account_id, &identity.account_name);
    }
    let router = RoutingRouter::new(
        registry,
        catalog,
        QuotaEstimator::new([AccountQuota::new("plan-account")]),
        Some(health),
        EligibilityPolicy::default(),
    );
    Fixture { database, router }
}

/// A plan with one day cap and one five-hour cap.
fn plan_definition(id: &str, day_requests: i64) -> PlanDefinition {
    PlanDefinition {
        id: id.to_owned(),
        name: "Starter".to_owned(),
        description: "A starter plan".to_owned(),
        policy_profile_id: None,
        price_microdollars: 0,
        grant_microdollars: 0,
        grant_multiplier_bps: None,
        interval: "none".to_owned(),
        limits: vec![
            CommercialPlanLimit {
                model_id: None,
                window: BudgetWindow::Day,
                max_requests: Some(day_requests),
                max_tokens: None,
                max_microdollars: None,
                max_concurrent: None,
                enforcement: BudgetEnforcement::Estimated,
            },
            CommercialPlanLimit {
                model_id: None,
                window: BudgetWindow::FiveHour,
                max_requests: Some(100),
                max_tokens: None,
                max_microdollars: None,
                max_concurrent: None,
                enforcement: BudgetEnforcement::Estimated,
            },
        ],
    }
}

fn attribution() -> eggpool::identity::RequestAttribution {
    eggpool::identity::AuthenticatedPrincipal {
        user_id: Some("plan-member".into()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: eggpool::identity::PrincipalKind::AgentToken,
    }
    .request_attribution()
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
        .expect("claim")
        .expect("a claim is published")
}

fn input() -> PublicationInput {
    PublicationInput::new("plan-request", "openai", "openai", false, 1)
}

/// Settled user usage for today, in requests.
async fn seed_user_usage(database: &Database, requests: i64) {
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO user_budget_usage(
                    user_id, model_id, window, window_start, request_count)
                 VALUES ('plan-member', 'model-a', 'day', date('now'), ?1)",
                [requests],
            )?;
            Ok(())
        })
        .await
        .expect("usage seeded");
}

/// Settled instance usage for today, in requests.
async fn seed_instance_usage(database: &Database, requests: i64) {
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO instance_budget_usage(
                    model_id, window, window_start, request_count)
                 VALUES ('model-a', 'day', date('now'), ?1)",
                [requests],
            )?;
            Ok(())
        })
        .await
        .expect("instance usage seeded");
}

async fn audit_rows(database: &Database, action: &str) -> i64 {
    let action = action.to_owned();
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit WHERE action = ?1",
                [action],
                |row| row.get(0),
            )
        })
        .await
        .expect("audit count")
}

#[tokio::test]
async fn materialization_writes_exactly_the_plan_windows() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    let rules = UserBudgetService::new(fixture.database.clone())
        .rules("plan-member")
        .await
        .expect("rules");
    assert_eq!(rules.len(), 2);
    assert!(
        rules
            .iter()
            .all(|rule| rule.source == BudgetRuleSource::Plan)
    );
    let windows: Vec<BudgetWindow> = rules.iter().map(|rule| rule.window).collect();
    assert!(windows.contains(&BudgetWindow::Day));
    assert!(windows.contains(&BudgetWindow::FiveHour));
    assert!(!windows.contains(&BudgetWindow::Week));
    assert!(!windows.contains(&BudgetWindow::Month));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn an_injected_failure_rolls_the_materialization_back() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    fixture
        .database
        .call(|connection| {
            connection.execute_batch(
                "CREATE TRIGGER inject_plan_failure BEFORE INSERT ON user_budget_rules
                 WHEN NEW.source = 'plan'
                 BEGIN SELECT RAISE(ABORT, 'injected failure'); END;",
            )?;
            Ok(())
        })
        .await
        .expect("trigger created");
    let error = plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect_err("the injected failure fails the assignment");
    assert!(
        matches!(error, CommercialPlanError::Database(_)),
        "{error:?}"
    );
    let rules = UserBudgetService::new(fixture.database.clone())
        .rules("plan-member")
        .await
        .expect("rules");
    assert!(rules.is_empty(), "the rollback leaves no plan rule");
    assert!(
        plans
            .assignment("plan-member")
            .await
            .expect("assignment read")
            .is_none(),
        "the rollback leaves no assignment"
    );
    assert_eq!(
        audit_rows(&fixture.database, "plan.assign").await,
        0,
        "the rollback leaves no assignment audit row"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn reassignment_bumps_the_version_and_appends_audit() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    let first = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(first.version, 1);
    plans
        .assign("plan-admin", "plan-member", "starter", Some(1))
        .await
        .expect("reassignment");
    let second = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(second.version, 2);
    assert_eq!(audit_rows(&fixture.database, "plan.assign").await, 2);
    let rules = UserBudgetService::new(fixture.database.clone())
        .rules("plan-member")
        .await
        .expect("rules");
    assert_eq!(rules.len(), 2, "reassignment does not duplicate rule rows");
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_stale_expected_version_fails_closed() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    let error = plans
        .assign("plan-admin", "plan-member", "starter", Some(99))
        .await
        .expect_err("a stale version is refused");
    assert!(matches!(error, CommercialPlanError::Conflict), "{error:?}");
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.version, 1,
        "the refused assignment changed nothing"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn unassign_removes_only_plan_rows_and_restores_the_displaced_profile() {
    let fixture = fixture().await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO policy_profiles(id, name, default_effect)
                 VALUES ('operator-profile', 'Operator', 'deny')",
                [],
            )?;
            connection.execute(
                "INSERT INTO policy_profiles(id, name, default_effect)
                 VALUES ('plan-profile', 'Plan', 'allow')",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by)
                 VALUES ('plan-member', 'operator-profile', 'plan-admin')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("profile fixture");
    let plans = CommercialPlanService::new(fixture.database.clone());
    let mut definition = plan_definition("starter", 2);
    definition.policy_profile_id = Some("plan-profile".to_owned());
    plans
        .create("plan-admin", &definition)
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    let profile: String = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT profile_id FROM user_profile_assignments WHERE user_id = 'plan-member'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("profile read");
    assert_eq!(profile, "plan-profile", "the plan overwrites the profile");
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("operator-profile")
    );

    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    let profile: String = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT profile_id FROM user_profile_assignments WHERE user_id = 'plan-member'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("profile read");
    assert_eq!(
        profile, "operator-profile",
        "clearing the plan restores the operator's own profile"
    );
    assert!(
        plans
            .assignment("plan-member")
            .await
            .expect("assignment read")
            .is_none()
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn an_adhoc_rule_survives_a_plan_assignment_and_is_never_destroyed() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "plan-admin",
            "plan-member",
            None,
            BudgetWindow::Week,
            BudgetLimits {
                requests: Some(11),
                ..Default::default()
            },
        )
        .await
        .expect("adhoc rule set");
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    let rules = budgets.rules("plan-member").await.expect("rules");
    assert_eq!(rules.len(), 1, "only the ad-hoc rule survives");
    assert_eq!(rules[0].source, BudgetRuleSource::Adhoc);
    assert_eq!(rules[0].window, BudgetWindow::Week);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_user_without_a_plan_is_unchanged() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    let rules = UserBudgetService::new(fixture.database.clone())
        .rules("plan-member")
        .await
        .expect("rules");
    assert!(rules.is_empty());
    assert!(
        plans
            .assignment("plan-member")
            .await
            .expect("assignment read")
            .is_none()
    );
    assert_eq!(audit_rows(&fixture.database, "plan.assign").await, 0);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn plan_and_adhoc_caps_intersect_and_the_tighter_one_denies() {
    for (adhoc_cap, plan_cap, denied) in [(5, 2, true), (2, 5, true), (5, 5, false)] {
        let fixture = fixture().await;
        let budgets = UserBudgetService::new(fixture.database.clone());
        budgets
            .set_rule(
                "plan-admin",
                "plan-member",
                None,
                BudgetWindow::Day,
                BudgetLimits {
                    requests: Some(adhoc_cap),
                    ..Default::default()
                },
            )
            .await
            .expect("adhoc rule set");
        let plans = CommercialPlanService::new(fixture.database.clone());
        plans
            .create("plan-admin", &plan_definition("starter", plan_cap))
            .await
            .expect("plan created");
        plans
            .assign("plan-admin", "plan-member", "starter", None)
            .await
            .expect("plan assigned");
        seed_user_usage(&fixture.database, 2).await;
        let result = PublicationService::new(fixture.database.clone())
            .publish_attributed(claim(&fixture).await, input(), Some(attribution()))
            .await;
        if denied {
            assert!(
                matches!(result, Err(PublicationError::BudgetExceeded)),
                "adhoc {adhoc_cap} / plan {plan_cap} must deny, got {result:?}"
            );
        } else {
            assert!(
                result.is_ok(),
                "adhoc {adhoc_cap} / plan {plan_cap} must admit, got {result:?}"
            );
        }
        fixture.database.close().await.unwrap();
    }
}

#[tokio::test]
async fn an_instance_ceiling_still_intersects_a_plan_cap() {
    let fixture = fixture().await;
    let instances = InstanceBudgetService::new(fixture.database.clone());
    instances
        .set_rule(
            "plan-admin",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                requests: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("instance ceiling set");
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 10))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    seed_instance_usage(&fixture.database, 1).await;
    let result = PublicationService::new(fixture.database.clone())
        .publish_attributed(claim(&fixture).await, input(), Some(attribution()))
        .await;
    assert!(
        matches!(result, Err(PublicationError::BudgetExceeded)),
        "the instance ceiling still denies, got {result:?}"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_disabled_user_keeps_its_plan_rows() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE users SET state = 'disabled' WHERE id = 'plan-member'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("user disabled");
    let rules = UserBudgetService::new(fixture.database.clone())
        .rules("plan-member")
        .await
        .expect("rules");
    assert_eq!(rules.len(), 2, "a disabled user keeps its plan rows");
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn deleting_an_assigned_plan_is_refused() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    let error = plans
        .remove("plan-admin", "starter")
        .await
        .expect_err("an assigned plan is not deleted");
    assert!(
        matches!(error, CommercialPlanError::PlanInUse(_)),
        "{error:?}"
    );
    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    plans
        .remove("plan-admin", "starter")
        .await
        .expect("an unassigned plan is deleted");
    let listed = plans.list().await.expect("plans listed");
    assert!(listed.is_empty());
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn the_projection_reports_the_rule_source() {
    let fixture = fixture().await;
    let budgets = UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            "plan-admin",
            "plan-member",
            None,
            BudgetWindow::Month,
            BudgetLimits {
                requests: Some(3),
                ..Default::default()
            },
        )
        .await
        .expect("adhoc rule set");
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("starter", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "starter", None)
        .await
        .expect("plan assigned");
    let allowances = budgets
        .current_allowance("plan-member")
        .await
        .expect("allowance");
    let sources: Vec<BudgetRuleSource> = allowances
        .iter()
        .filter(|allowance| allowance.window == BudgetWindow::Day)
        .map(|allowance| allowance.source)
        .collect();
    assert_eq!(sources, vec![BudgetRuleSource::Plan]);
    let month_sources: Vec<BudgetRuleSource> = allowances
        .iter()
        .filter(|allowance| allowance.window == BudgetWindow::Month)
        .map(|allowance| allowance.source)
        .collect();
    assert_eq!(month_sources, vec![BudgetRuleSource::Adhoc]);
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn an_unknown_plan_is_refused() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    let error = plans
        .assign("plan-admin", "plan-member", "missing", None)
        .await
        .expect_err("an unknown plan is refused");
    assert!(
        matches!(error, CommercialPlanError::UnknownPlan(_)),
        "{error:?}"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_non_admin_cannot_manage_plans() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    let error = plans
        .create("plan-member", &plan_definition("starter", 2))
        .await
        .expect_err("a member cannot create a plan");
    assert!(
        matches!(error, CommercialPlanError::ActorNotAdmin),
        "{error:?}"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_plan_rate_tier_does_not_widen_a_tighter_member_rule_for_either_funding_source() {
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
            "plan-admin",
        )
        .await
        .expect("priced tariff installs");
        let budgets = UserBudgetService::new(fixture.database.clone());
        budgets
            .set_rule(
                "plan-admin",
                "plan-member",
                None,
                BudgetWindow::Day,
                BudgetLimits {
                    concurrent: Some(1),
                    ..Default::default()
                },
            )
            .await
            .expect("member concurrency rule set");
        let plans = CommercialPlanService::new(fixture.database.clone());
        plans
            .create("plan-admin", &plan_definition("starter", 10))
            .await
            .expect("plan created");
        plans
            .assign("plan-admin", "plan-member", "starter", None)
            .await
            .expect("plan assigned");
        if plan_funded {
            fixture
                .database
                .call(|connection| {
                    connection.execute(
                        "UPDATE commercial_plans SET grant_microdollars = 1000000 \
                         WHERE id = 'starter'",
                        [],
                    )?;
                    Ok(())
                })
                .await
                .expect("plan grant configured");
            eggpool::billing::ledger::open_plan_period(
                &fixture.database,
                eggpool::billing::ledger::PlanGrantRequest {
                    account_id: "plan-member",
                    plan_id: "starter",
                    actor: "plan-admin",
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
                "plan-member",
                eggpool::billing::ledger::Bucket::Prepaid,
                1000000,
                "plan-admin",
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
            format!("plan-rule-{source}-a"),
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

        let (plan_amount, prepaid_amount): (i64, i64) = fixture
            .database
            .call(|connection| {
                connection.query_row(
                    "SELECT SUM(plan_microdollars), SUM(prepaid_microdollars) \
                     FROM billing_reservation_splits WHERE account_id = 'plan-member'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })
            .await
            .expect("first request funding split");
        if plan_funded {
            assert!(plan_amount > 0);
            assert_eq!(prepaid_amount, 0);
        } else {
            assert_eq!(plan_amount, 0);
            assert!(prepaid_amount > 0);
        }

        let mut second_input = PublicationInput::new(
            format!("plan-rule-{source}-b"),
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
            "the existing user concurrency rule remains tighter than the {source} rate tier"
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
                        "SELECT COUNT(*) FROM user_budget_reservations",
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
            "the refusal writes no attempt or reservation"
        );
        fixture.database.close().await.unwrap();
    }
}

async fn assigned_profile(database: &Database, user_id: &str) -> Option<String> {
    let user_id = user_id.to_owned();
    let mut rows = database
        .call(move |connection| {
            let mut statement = connection
                .prepare("SELECT profile_id FROM user_profile_assignments WHERE user_id = ?1")?;
            let rows = statement
                .query_map([&user_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(rows)
        })
        .await
        .expect("profile reader succeeds");
    rows.pop()
}

async fn insert_policy_profile(database: &Database, id: &str, effect: &str) {
    let id = id.to_owned();
    let effect = effect.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO policy_profiles(id, name, default_effect) VALUES (?1, ?1, ?2)",
                [id.as_str(), effect.as_str()],
            )?;
            Ok(())
        })
        .await
        .expect("policy profile inserts");
}

async fn assign_operator_profile(database: &Database, profile_id: &str) {
    let profile_id = profile_id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by)
                 VALUES ('plan-member', ?1, 'plan-admin')",
                [profile_id.as_str()],
            )?;
            Ok(())
        })
        .await
        .expect("operator profile assignment inserts");
}

#[tokio::test]
async fn reassigning_to_a_profileless_plan_restores_the_operator_profile() {
    let fixture = fixture().await;
    insert_policy_profile(&fixture.database, "operator-profile", "deny").await;
    insert_policy_profile(&fixture.database, "plan-profile", "allow").await;
    assign_operator_profile(&fixture.database, "operator-profile").await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    let mut profiled = plan_definition("profiled", 2);
    profiled.policy_profile_id = Some("plan-profile".to_owned());
    plans
        .create("plan-admin", &profiled)
        .await
        .expect("profiled plan created");
    plans
        .create("plan-admin", &plan_definition("profileless", 2))
        .await
        .expect("profileless plan created");

    plans
        .assign("plan-admin", "plan-member", "profiled", None)
        .await
        .expect("profiled plan assigned");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("plan-profile")
    );

    plans
        .assign("plan-admin", "plan-member", "profileless", None)
        .await
        .expect("profileless plan assigned");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("operator-profile"),
        "reassignment removes the previous plan's profile"
    );
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(assignment.plan_id, "profileless");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("operator-profile"),
        "the operator's own profile stays recorded across reassignment"
    );

    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("operator-profile"),
        "clearing the profile-less plan leaves the operator's own profile"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn unassign_restores_a_plan_profile_that_matched_the_operator_profile() {
    let fixture = fixture().await;
    insert_policy_profile(&fixture.database, "shared-profile", "allow").await;
    assign_operator_profile(&fixture.database, "shared-profile").await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    let mut definition = plan_definition("shared", 2);
    definition.policy_profile_id = Some("shared-profile".to_owned());
    plans
        .create("plan-admin", &definition)
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "shared", None)
        .await
        .expect("plan assigned");
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("shared-profile"),
        "the pre-existing operator profile is displaced even when it matches"
    );
    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("shared-profile"),
        "clearing the plan restores the operator's own profile"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_profileless_plan_keeps_the_members_own_profile_for_rate_tiers() {
    let fixture = fixture().await;
    let policy = ModelPolicyService::new(fixture.database.clone());
    let own_tier = ProfileRateTier {
        max_concurrent: Some(7),
        ..Default::default()
    };
    policy
        .create_profile("own-tier", "Own tier", "allow", own_tier, "plan-admin")
        .await
        .expect("own profile created");
    policy
        .assign_profile("plan-member", "own-tier", "plan-admin")
        .await
        .expect("own profile assigned");
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("profileless", 2))
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "profileless", None)
        .await
        .expect("plan assigned");
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("own-tier"),
        "a profile-less plan records the member's own profile"
    );
    let snapshot = policy.snapshot("plan-member").await.expect("snapshot");
    assert_eq!(
        snapshot.prepaid_rate_tier(),
        own_tier,
        "the member's own profile still supplies the prepaid rate tier"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn plans_store_and_resolve_their_grant_allowance() {
    let fixture = fixture().await;
    let plans = CommercialPlanService::new(fixture.database.clone());

    let mut definition = plan_definition("allowance", 2);
    definition.price_microdollars = 20_000_000;
    definition.grant_multiplier_bps = Some(15_000);
    plans
        .create("plan-admin", &definition)
        .await
        .expect("plan with multiplier allowance created");
    let stored = plans
        .show("allowance")
        .await
        .expect("plan with grant fields reads back");
    assert_eq!(stored.plan.grant_microdollars, 0);
    assert_eq!(stored.plan.grant_multiplier_bps, Some(15_000));
    let opened = eggpool::billing::ledger::open_plan_period(
        &fixture.database,
        eggpool::billing::ledger::PlanGrantRequest {
            account_id: "plan-member",
            plan_id: "allowance",
            actor: "plan-admin",
            period_start: "2026-01-01 00:00:00",
            period_end: "2027-01-01 00:00:00",
            rail_reference: None,
            rail_amount_microdollars: None,
        },
    )
    .await
    .expect("period opens with the multiplier allowance");
    assert_eq!(opened.grant_microdollars, 30_000_000);

    let mut absolute = plan_definition("absolute", 2);
    absolute.grant_microdollars = 12_500_000;
    absolute.grant_multiplier_bps = Some(50_000);
    plans
        .create("plan-admin", &absolute)
        .await
        .expect("plan with absolute allowance created");
    let stored = plans.show("absolute").await.expect("plan reads back");
    assert_eq!(stored.plan.grant_microdollars, 12_500_000);
    assert_eq!(stored.plan.grant_multiplier_bps, Some(50_000));
    let resolved = eggpool::billing::ledger::resolve_grant(
        stored.plan.price_microdollars,
        stored.plan.grant_microdollars,
        stored.plan.grant_multiplier_bps,
    )
    .expect("absolute allowance wins");
    assert_eq!(resolved, 12_500_000);

    let mut negative = plan_definition("negative-grant", 2);
    negative.grant_microdollars = -1;
    assert!(matches!(
        plans.create("plan-admin", &negative).await,
        Err(CommercialPlanError::InvalidPlan)
    ));
    let mut zero_multiplier = plan_definition("zero-multiplier", 2);
    zero_multiplier.grant_multiplier_bps = Some(0);
    assert!(matches!(
        plans.create("plan-admin", &zero_multiplier).await,
        Err(CommercialPlanError::InvalidPlan)
    ));
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn updating_a_plan_refreshes_assigned_rules_and_profile() {
    let fixture = fixture().await;
    insert_policy_profile(&fixture.database, "operator-profile", "deny").await;
    insert_policy_profile(&fixture.database, "first-profile", "allow").await;
    insert_policy_profile(&fixture.database, "second-profile", "deny").await;
    assign_operator_profile(&fixture.database, "operator-profile").await;
    let plans = CommercialPlanService::new(fixture.database.clone());
    let mut initial = plan_definition("editable", 2);
    initial.policy_profile_id = Some("first-profile".to_owned());
    plans
        .create("plan-admin", &initial)
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "editable", None)
        .await
        .expect("plan assigned");

    let mut updated = plan_definition("editable", 5);
    updated.policy_profile_id = Some("second-profile".to_owned());
    plans
        .update("plan-admin", "editable", &updated)
        .await
        .expect("plan updated");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("second-profile"),
        "updating the plan's profile updates the assigned member"
    );
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("operator-profile")
    );
    let rules = UserBudgetService::new(fixture.database.clone())
        .rules("plan-member")
        .await
        .expect("rules");
    let day = rules
        .iter()
        .find(|rule| rule.source == BudgetRuleSource::Plan && rule.window == BudgetWindow::Day)
        .expect("the plan's day rule is materialized");
    assert_eq!(
        day.max_requests,
        Some(5),
        "updating the plan's limits updates the assigned member's rule"
    );

    let mut cleared = updated.clone();
    cleared.policy_profile_id = None;
    plans
        .update("plan-admin", "editable", &cleared)
        .await
        .expect("plan profile cleared");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("operator-profile"),
        "clearing the plan's profile restores the operator's own profile"
    );
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("operator-profile")
    );
    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("operator-profile")
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn an_operator_profile_assignment_during_a_plan_becomes_the_restored_profile() {
    let fixture = fixture().await;
    let policy = ModelPolicyService::new(fixture.database.clone());
    let own_tier = ProfileRateTier {
        max_concurrent: Some(3),
        ..Default::default()
    };
    let plan_tier = ProfileRateTier {
        max_concurrent: Some(5),
        ..Default::default()
    };
    let new_tier = ProfileRateTier {
        max_concurrent: Some(9),
        ..Default::default()
    };
    policy
        .create_profile("own-tier", "Own tier", "allow", own_tier, "plan-admin")
        .await
        .expect("own profile created");
    policy
        .create_profile("plan-tier", "Plan tier", "deny", plan_tier, "plan-admin")
        .await
        .expect("plan profile created");
    policy
        .create_profile("new-tier", "New tier", "allow", new_tier, "plan-admin")
        .await
        .expect("new profile created");
    policy
        .assign_profile("plan-member", "own-tier", "plan-admin")
        .await
        .expect("own profile assigned");
    let mut definition = plan_definition("profiled", 2);
    definition.policy_profile_id = Some("plan-tier".to_owned());
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &definition)
        .await
        .expect("plan created");
    plans
        .assign("plan-admin", "plan-member", "profiled", None)
        .await
        .expect("plan assigned");
    assert_eq!(
        policy
            .snapshot("plan-member")
            .await
            .expect("snapshot")
            .prepaid_rate_tier(),
        own_tier
    );

    policy
        .assign_profile("plan-member", "new-tier", "plan-admin")
        .await
        .expect("operator profile reassigned");
    let assignment = plans
        .assignment("plan-member")
        .await
        .expect("assignment read")
        .expect("an assignment exists");
    assert_eq!(
        assignment.displaced_profile_id.as_deref(),
        Some("new-tier"),
        "the operator's latest profile becomes the displaced own profile"
    );
    assert_eq!(
        policy
            .snapshot("plan-member")
            .await
            .expect("snapshot")
            .prepaid_rate_tier(),
        new_tier,
        "the snapshot's member-own tier follows the operator assignment"
    );
    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("new-tier"),
        "clearing the plan restores the operator's latest profile"
    );
    fixture.database.close().await.unwrap();
}

#[tokio::test]
async fn a_legacy_profileless_plan_assignment_keeps_the_operator_profile_and_tier() {
    let fixture = fixture().await;
    let policy = ModelPolicyService::new(fixture.database.clone());
    let own_tier = ProfileRateTier {
        max_concurrent: Some(4),
        ..Default::default()
    };
    policy
        .create_profile("own-tier", "Own tier", "allow", own_tier, "plan-admin")
        .await
        .expect("own profile created");
    policy
        .assign_profile("plan-member", "own-tier", "plan-admin")
        .await
        .expect("own profile assigned");
    let plans = CommercialPlanService::new(fixture.database.clone());
    plans
        .create("plan-admin", &plan_definition("legacy", 2))
        .await
        .expect("legacy plan created");
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO user_plan_assignments(
                    user_id, plan_id, assigned_by, displaced_profile_id)
                 VALUES ('plan-member', 'legacy', 'plan-admin', NULL)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("legacy assignment inserted");
    assert_eq!(
        policy
            .snapshot("plan-member")
            .await
            .expect("snapshot")
            .prepaid_rate_tier(),
        own_tier,
        "a legacy NULL displaced profile falls back to the member's assignment"
    );
    plans
        .unassign("plan-admin", "plan-member")
        .await
        .expect("plan cleared");
    assert_eq!(
        assigned_profile(&fixture.database, "plan-member")
            .await
            .as_deref(),
        Some("own-tier"),
        "clearing a legacy profile-less plan preserves the operator profile"
    );
    fixture.database.close().await.unwrap();
}
