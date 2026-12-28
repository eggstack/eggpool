//! M009 prepaid ledger integration tests.
//!
//! These cover the public ledger surface: a grant, an operator adjustment, the
//! reconciliation view, the member view, and the posting history. The
//! admission split, the finalization debit, and the expiry pass are internal
//! to the crate and are covered by `billing::write_path_tests`, which executes
//! those statements against a migrated database.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    billing::{BillingError, ledger, tariff},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    coordinator::{
        DurableFinalizer, FinalizationData, FinalizationOutcome, PublicationInput,
        PublicationOutcome, PublicationService,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    health::HealthManager,
    identity::{AuthenticatedPrincipal, PrincipalKind},
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
};
use tempfile::tempdir;

async fn open_migrated_database(path: &Path) -> Database {
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("ledger database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("ledger schema migrates");
    database
}

async fn seed(database: &Database) {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-1', 'Member One', 'member one', 'member', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-2', 'Member Two', 'member two', 'member', 'hash')",
                [],
            )?;
            connection.execute(
                "INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars) VALUES ('plan-1', 'Team', 20000000, 40000000)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("ledger fixture inserts");
}

async fn open_period(database: &Database, reference: Option<&str>) -> ledger::PlanGrantOutcome {
    ledger::open_plan_period(
        database,
        ledger::PlanGrantRequest {
            account_id: "user-1",
            plan_id: "plan-1",
            actor: "admin-1",
            period_start: "2020-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: reference,
            rail_amount_microdollars: None,
        },
    )
    .await
    .expect("plan period opens")
}

#[tokio::test(flavor = "current_thread")]
async fn a_grant_posts_once_and_a_replayed_reference_posts_nothing() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;
    seed(&database).await;

    let opened = open_period(&database, Some("rail-1")).await;
    assert_eq!(opened.grant_microdollars, 40_000_000);
    assert!(!opened.replayed);

    let replayed = open_period(&database, Some("rail-1")).await;
    assert!(replayed.replayed, "the operator reference posts once");
    assert_eq!(replayed.period_id, opened.period_id);

    let reopened = ledger::open_plan_period(
        &database,
        ledger::PlanGrantRequest {
            account_id: "user-1",
            plan_id: "plan-1",
            actor: "admin-1",
            period_start: "2020-02-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: None,
            rail_amount_microdollars: None,
        },
    )
    .await;
    assert!(
        matches!(reopened, Err(BillingError::PeriodAlreadyOpen)),
        "one account holds one open period",
    );

    let balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(balance.plan_microdollars, 40_000_000);
    assert_eq!(balance.prepaid_microdollars, 0);
    assert!(balance.overflow_enabled, "overflow defaults on");
    assert!(!balance.auto_topup_enabled);

    let history = ledger::posting_history(&database, "user-1", 20)
        .await
        .expect("history reads");
    assert_eq!(history.len(), 1, "a replay adds no posting");
    assert_eq!(history[0].kind, "grant");
    assert_eq!(history[0].bucket, "plan_allowance");
    assert_eq!(history[0].amount_microdollars, 40_000_000);
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_adjustment_is_bounded_and_a_negative_one_refuses_the_floor() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;
    seed(&database).await;

    ledger::apply_adjustment(
        &database,
        "user-1",
        ledger::Bucket::Prepaid,
        7_000_000,
        "admin-1",
        "opening credit",
    )
    .await
    .expect("a positive adjustment posts");
    let funded = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(funded.prepaid_microdollars, 7_000_000);

    let floor = ledger::apply_adjustment(
        &database,
        "user-1",
        ledger::Bucket::Prepaid,
        -8_000_000,
        "admin-1",
        "too far",
    )
    .await;
    assert!(matches!(floor, Err(BillingError::BalanceFloor)));
    let unchanged = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(unchanged.prepaid_microdollars, 7_000_000, "nothing posts");

    let zero = ledger::apply_adjustment(
        &database,
        "user-1",
        ledger::Bucket::Prepaid,
        0,
        "admin-1",
        "no-op",
    )
    .await;
    assert!(matches!(zero, Err(BillingError::InvalidAmount)));
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_reconciliation_view_reports_drift_and_repairs_nothing() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;
    seed(&database).await;
    open_period(&database, None).await;

    let clean = ledger::balances(&database, 200)
        .await
        .expect("balances read");
    assert_eq!(clean.len(), 1, "an account with no position is not listed");
    assert!(clean[0].cache_matches_postings);
    assert_eq!(clean[0].plan_microdollars, 40_000_000);

    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_balance_cache SET balance_microdollars = balance_microdollars + 7",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("hand corruption writes");

    let drifted = ledger::reconciliation(&database)
        .await
        .expect("reconciliation reads");
    let plan_row = drifted
        .iter()
        .find(|row| row.bucket == "plan_allowance")
        .expect("the plan bucket is reported");
    assert_eq!(plan_row.delta_microdollars, 7);

    let after = ledger::balances(&database, 200)
        .await
        .expect("balances read");
    assert!(!after[0].cache_matches_postings, "the drift is visible");
    assert_eq!(after[0].plan_microdollars, 40_000_007);

    let still_drifted = ledger::reconciliation(&database)
        .await
        .expect("reconciliation re-reads");
    assert_eq!(
        still_drifted
            .iter()
            .find(|row| row.bucket == "plan_allowance")
            .map(|row| row.delta_microdollars),
        Some(7),
        "the view repairs nothing",
    );
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_account_with_no_position_reads_zeroes_and_owns_its_overflow_toggle() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;
    seed(&database).await;

    let empty = ledger::member_balance(&database, "user-2")
        .await
        .expect("balance reads");
    assert_eq!(empty.plan_microdollars, 0);
    assert_eq!(empty.prepaid_microdollars, 0);
    assert_eq!(empty.period_end, None);
    assert!(empty.overflow_enabled);

    ledger::set_overflow(&database, "user-2", false, "user-2")
        .await
        .expect("the toggle writes");
    let toggled = ledger::member_balance(&database, "user-2")
        .await
        .expect("balance reads");
    assert!(!toggled.overflow_enabled);

    let audited: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit
                  WHERE action = 'billing_overflow_update' AND target_id = 'user-2'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("audit count reads");
    assert_eq!(audited, 1, "the member's own toggle is audited");
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn spend_preferences_are_audited_and_legacy_overflow_maps_to_the_same_states() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;
    seed(&database).await;
    let service = ledger::BillingService::new(database.clone());

    let default = service
        .spend_preference("user-2")
        .await
        .expect("preference reads");
    assert_eq!(default.preference, ledger::SpendPreference::Auto);
    assert_eq!(default.effective_order, ledger::SpendOrder::PlanFirst);

    let refused = service
        .set_spend_preference(
            "user-2",
            "user-2",
            ledger::SpendPreference::PrepaidFirst,
            Some(15),
            false,
        )
        .await;
    assert!(matches!(refused, Err(BillingError::ConsentRequired)));

    let burst = service
        .set_spend_preference(
            "user-2",
            "user-2",
            ledger::SpendPreference::PrepaidFirst,
            Some(15),
            true,
        )
        .await
        .expect("acknowledged burst preference writes");
    assert_eq!(burst.preference, ledger::SpendPreference::PrepaidFirst);
    assert_eq!(burst.effective_order, ledger::SpendOrder::PrepaidFirst);
    assert!(
        burst.until.is_some(),
        "the selected duration is an absolute expiry"
    );
    assert!(burst.acknowledged_at.is_some());

    let plan_only = service
        .set_spend_preference(
            "user-2",
            "user-2",
            ledger::SpendPreference::PlanOnly,
            None,
            false,
        )
        .await
        .expect("plan-only preference writes");
    assert_eq!(plan_only.preference, ledger::SpendPreference::PlanOnly);
    assert_eq!(plan_only.effective_order, ledger::SpendOrder::PlanFirst);
    assert_eq!(plan_only.until, None);
    assert!(
        !ledger::member_balance(&database, "user-2")
            .await
            .unwrap()
            .overflow_enabled
    );

    let automatic = service
        .set_spend_preference(
            "user-2",
            "user-2",
            ledger::SpendPreference::Auto,
            None,
            false,
        )
        .await
        .expect("automatic preference writes");
    assert_eq!(automatic.preference, ledger::SpendPreference::Auto);
    assert!(
        ledger::member_balance(&database, "user-2")
            .await
            .unwrap()
            .overflow_enabled
    );

    ledger::set_overflow(&database, "user-2", false, "user-2")
        .await
        .expect("legacy overflow maps to plan-only");
    let legacy = service
        .spend_preference("user-2")
        .await
        .expect("preference reads");
    assert_eq!(legacy.preference, ledger::SpendPreference::PlanOnly);
    assert!(
        !ledger::member_balance(&database, "user-2")
            .await
            .unwrap()
            .overflow_enabled
    );

    let (preference_audits, legacy_audits): (i64, i64) = database
        .call(|connection| {
            Ok((
                connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit
                     WHERE action = 'billing_spend_preference_update' AND target_id = 'user-2'",
                    [],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit
                     WHERE action = 'billing_overflow_update' AND target_id = 'user-2'",
                    [],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
        .expect("preference audit counts read");
    assert_eq!(
        preference_audits, 3,
        "one audit per successful preference write"
    );
    assert_eq!(
        legacy_audits, 1,
        "legacy writes keep the legacy audit action"
    );
    let _ = database.close().await;
}

struct AdmissionFixture {
    _directory: tempfile::TempDir,
    path: PathBuf,
    database: Database,
    router: RoutingRouter,
}

async fn admission_fixture(prepaid_microdollars: i64) -> AdmissionFixture {
    admission_fixture_with_plan(prepaid_microdollars, true).await
}

async fn admission_fixture_without_plan() -> AdmissionFixture {
    admission_fixture_with_plan(0, false).await
}

async fn admission_fixture_with_plan(
    prepaid_microdollars: i64,
    open_plan: bool,
) -> AdmissionFixture {
    let directory = tempdir().expect("admission directory");
    let path = directory.path().join("admission.sqlite3");
    let database = open_migrated_database(&path).await;
    seed(&database).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (1, 'account-a', 'UNUSED', 1, 'provider-a')",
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
        .expect("routing fixture inserts");
    if open_plan {
        open_period(&database, None).await;
    }
    if prepaid_microdollars > 0 {
        ledger::apply_adjustment(
            &database,
            "user-1",
            ledger::Bucket::Prepaid,
            prepaid_microdollars,
            "admin-1",
            "fixture credit",
        )
        .await
        .expect("prepaid fixture balance posts");
    }
    tariff::set_path(
        &database,
        tariff::TariffPrice {
            provider_id: "provider-a".to_owned(),
            model_id: "model-a".to_owned(),
            input_price: 1_000_000,
            output_price: 0,
            cache_read_price: 0,
            cache_write_price: 0,
            free: false,
        },
        "admin-1",
    )
    .await
    .expect("settlement tariff installs");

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
    config.validate().expect("routing config validates");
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
    .expect("account registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("account-a", "provider-a");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("account-a", "provider-a", &[model], true, true)
        .expect("model catalog fixture loads");
    let estimator = QuotaEstimator::new([AccountQuota::new("account-a")]);
    estimator.set_account_model_override("account-a", "model-a", 1.0, 1.0);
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
    AdmissionFixture {
        _directory: directory,
        path,
        database,
        router,
    }
}

fn admission_facts() -> RoutingRequestFacts {
    let mut facts = RoutingRequestFacts::new("model-a");
    facts.requested_protocol = Some("openai".into());
    facts.client_protocol = Some("openai".into());
    facts.projected_tokens = 42;
    facts
}

async fn publish_member_request(
    fixture: &AdmissionFixture,
    proxy_request_id: &str,
) -> eggpool::coordinator::PublishedAttempt {
    let claim = fixture
        .router
        .select_and_claim(&admission_facts(), &BTreeSet::new())
        .await
        .expect("member request claim succeeds")
        .expect("fixture has a model candidate");
    let attribution = AuthenticatedPrincipal {
        user_id: Some("user-1".into()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::BrowserSession,
    }
    .request_attribution();
    let outcome = PublicationService::new(fixture.database.clone())
        .with_accounting(true, None)
        .publish_attributed(
            claim,
            PublicationInput::new(proxy_request_id, "openai", "openai", false, 1),
            Some(attribution),
        )
        .await
        .expect("member request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request is newly published");
    };
    *published
}

async fn split_snapshot(database: &Database, request_id: i64) -> (i64, i64, String, i64) {
    database
        .call(move |connection| {
            connection.query_row(
                "SELECT plan_microdollars, prepaid_microdollars, spend_order,
                        shortfall_microdollars
                 FROM billing_reservation_splits WHERE request_id = ?1",
                [request_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
        })
        .await
        .expect("admission split reads")
}

async fn usage_postings(database: &Database, request_id: i64) -> Vec<(String, i64)> {
    database
        .call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT bucket, amount_microdollars FROM billing_ledger_postings
                 WHERE source_kind = 'request' AND source_id = ?1 AND kind = 'usage'
                 ORDER BY bucket",
            )?;
            let rows = statement
                .query_map([request_id.to_string()], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .expect("usage postings read")
}

fn completed_usage(input_tokens: i64) -> FinalizationData {
    FinalizationData {
        outcome: FinalizationOutcome::Completed,
        status_code: Some(200),
        input_tokens,
        output_tokens: 0,
        input_tokens_reported: Some(input_tokens),
        output_tokens_reported: Some(0),
        ..FinalizationData::default()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn explicit_free_settlement_records_zero_without_a_ledger_posting() {
    let fixture = admission_fixture_without_plan().await;
    tariff::set_path(
        &fixture.database,
        tariff::TariffPrice {
            provider_id: "provider-a".to_owned(),
            model_id: "model-a".to_owned(),
            input_price: 0,
            output_price: 0,
            cache_read_price: 0,
            cache_write_price: 0,
            free: true,
        },
        "admin-1",
    )
    .await
    .expect("explicit free tariff installs");
    let before = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("empty balance reads");
    assert_eq!(before.plan_microdollars, 0);
    assert_eq!(before.prepaid_microdollars, 0);

    let published = publish_member_request(&fixture, "ledger-explicit-free").await;
    let (plan_hold, prepaid_hold, _, _) =
        split_snapshot(&fixture.database, published.identity.db_request_id).await;
    assert_eq!((plan_hold, prepaid_hold), (0, 0));
    let _finalization = DurableFinalizer::new(fixture.database.clone())
        .with_accounting(true, None)
        .with_settlement_enabled(true)
        .finalize_request(
            &published.identity,
            completed_usage(5),
            Some(published.claim),
        )
        .await
        .expect("free request finalizes");
    let request_id = published.identity.proxy_request_id.clone();
    let settlement = fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT free, amount_microdollars FROM billing_settlements \
                 WHERE request_id = ?1",
                [request_id],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
        })
        .await
        .expect("free settlement reads");
    assert_eq!(settlement, (1, 0));
    let (plan_hold, prepaid_hold, _, shortfall) =
        split_snapshot(&fixture.database, published.identity.db_request_id).await;
    assert_eq!((plan_hold, prepaid_hold, shortfall), (0, 0, 0));
    assert!(
        usage_postings(&fixture.database, published.identity.db_request_id)
            .await
            .is_empty(),
        "zero settlement writes no usage posting"
    );
    let after = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("settled balance reads");
    assert_eq!(after.plan_microdollars, 0);
    assert_eq!(after.prepaid_microdollars, 0);
    let split_state = fixture
        .database
        .call(move |connection| {
            connection.query_row(
                "SELECT state FROM billing_reservation_splits WHERE request_id = ?1",
                [published.identity.db_request_id],
                |row| row.get::<_, String>(0),
            )
        })
        .await
        .expect("settled split state reads");
    assert_eq!(split_state, "settled");
    let _ = fixture.database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn prepaid_first_admission_settles_from_prepaid_and_leaves_plan_untouched() {
    let fixture = admission_fixture(1_000_000).await;
    ledger::BillingService::new(fixture.database.clone())
        .set_spend_preference(
            "user-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            None,
            true,
        )
        .await
        .expect("acknowledged prepaid-first preference writes");
    let plan_before = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("starting balance reads")
        .plan_microdollars;
    let published = publish_member_request(&fixture, "ledger-prepaid-first").await;
    let (plan_hold, prepaid_hold, order, _) =
        split_snapshot(&fixture.database, published.identity.db_request_id).await;
    assert_eq!(order, "prepaid_first");
    assert_eq!(plan_hold, 0, "the funded hold leaves plan allowance alone");
    assert!(prepaid_hold > 5, "prepaid funds the admitted hold");

    let finalized = DurableFinalizer::new(fixture.database.clone())
        .with_accounting(true, None)
        .finalize_request(
            &published.identity,
            completed_usage(5),
            Some(published.claim),
        )
        .await
        .expect("usage settles against the captured split");
    assert!(finalized.request_terminal);
    let balance = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("settled balance reads");
    assert_eq!(balance.plan_microdollars, plan_before);
    assert_eq!(balance.prepaid_microdollars, 1_000_000 - 5);
    assert_eq!(
        usage_postings(&fixture.database, published.identity.db_request_id).await,
        vec![("prepaid".to_owned(), -5)],
    );
    let _ = fixture.database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn prepaid_first_falls_back_to_the_plan_bucket_when_its_hold_is_too_small() {
    let fixture = admission_fixture(10).await;
    ledger::BillingService::new(fixture.database.clone())
        .set_spend_preference(
            "user-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            None,
            true,
        )
        .await
        .expect("acknowledged prepaid-first preference writes");
    let published = publish_member_request(&fixture, "ledger-prepaid-fallback").await;
    let (plan_hold, prepaid_hold, order, _) =
        split_snapshot(&fixture.database, published.identity.db_request_id).await;
    assert_eq!(order, "prepaid_first");
    assert_eq!(prepaid_hold, 10);
    assert!(plan_hold > 0, "the plan covers the hold remainder");
    let amount = prepaid_hold + plan_hold / 2;
    assert!(amount > prepaid_hold && amount <= prepaid_hold + plan_hold);
    let plan_before = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("starting balance reads")
        .plan_microdollars;

    DurableFinalizer::new(fixture.database.clone())
        .with_accounting(true, None)
        .finalize_request(
            &published.identity,
            completed_usage(amount),
            Some(published.claim),
        )
        .await
        .expect("settlement draws on the second source in the snapshotted order");
    let balance = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("settled balance reads");
    assert_eq!(balance.prepaid_microdollars, 0);
    assert_eq!(
        balance.plan_microdollars,
        plan_before - (amount - prepaid_hold)
    );
    assert_eq!(
        usage_postings(&fixture.database, published.identity.db_request_id).await,
        vec![
            ("plan_allowance".to_owned(), -(amount - prepaid_hold)),
            ("prepaid".to_owned(), -prepaid_hold),
        ],
    );
    let _ = fixture.database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn prepaid_first_shortfall_beyond_both_sources_does_not_drive_either_balance_negative() {
    let fixture = admission_fixture(10).await;
    ledger::BillingService::new(fixture.database.clone())
        .set_spend_preference(
            "user-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            None,
            true,
        )
        .await
        .expect("acknowledged prepaid-first preference writes");
    let published = publish_member_request(&fixture, "ledger-prepaid-shortfall").await;
    let (plan_hold, prepaid_hold, order, _) =
        split_snapshot(&fixture.database, published.identity.db_request_id).await;
    assert_eq!(order, "prepaid_first");
    assert_eq!(prepaid_hold, 10);
    let total_hold = plan_hold + prepaid_hold;
    let amount = total_hold + 100;

    DurableFinalizer::new(fixture.database.clone())
        .with_accounting(true, None)
        .finalize_request(
            &published.identity,
            completed_usage(amount),
            Some(published.claim),
        )
        .await
        .expect("settlement records excess beyond both held buckets");
    let (settled_plan, settled_prepaid, settled_order, shortfall) =
        split_snapshot(&fixture.database, published.identity.db_request_id).await;
    assert_eq!(settled_order, "prepaid_first");
    assert_eq!(settled_plan, plan_hold);
    assert_eq!(settled_prepaid, prepaid_hold);
    assert_eq!(shortfall, 100);
    let balance = ledger::member_balance(&fixture.database, "user-1")
        .await
        .expect("settled balance reads");
    assert!(balance.plan_microdollars >= 0);
    assert_eq!(balance.prepaid_microdollars, 0);
    assert_eq!(
        usage_postings(&fixture.database, published.identity.db_request_id).await,
        vec![
            ("plan_allowance".to_owned(), -plan_hold),
            ("prepaid".to_owned(), -prepaid_hold),
        ],
    );
    let _ = fixture.database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn expiry_and_restart_keep_an_admitted_order_for_settlement_then_default_new_admissions() {
    let fixture = admission_fixture(1_000_000).await;
    ledger::BillingService::new(fixture.database.clone())
        .set_spend_preference(
            "user-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            Some(15),
            true,
        )
        .await
        .expect("bounded prepaid-first burst writes");
    let admitted = publish_member_request(&fixture, "ledger-expiry-snapshot").await;
    let (plan_hold, prepaid_hold, admitted_order, _) =
        split_snapshot(&fixture.database, admitted.identity.db_request_id).await;
    assert_eq!(admitted_order, "prepaid_first");
    assert_eq!(plan_hold, 0);
    assert!(prepaid_hold > 0);

    // Advance the durable expiry without waiting; the admitted split remains
    // the authority for this request even after the database is reopened.
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_account_settings
                 SET spend_preference_until = datetime('now', '-1 second')
                 WHERE account_id = 'user-1'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("burst expiry advances in the fixture");
    let identity = admitted.identity.clone();
    drop(admitted);
    let path = fixture.path.clone();
    fixture
        .database
        .close()
        .await
        .expect("pre-restart database closes");
    let reopened = open_migrated_database(&path).await;
    let expired = ledger::BillingService::new(reopened.clone())
        .spend_preference("user-1")
        .await
        .expect("expired preference reads after restart");
    assert_eq!(expired.preference, ledger::SpendPreference::PrepaidFirst);
    assert_eq!(expired.effective_order, ledger::SpendOrder::PlanFirst);
    assert!(expired.until.is_some());
    assert!(expired.acknowledged_at.is_some());

    DurableFinalizer::new(reopened.clone())
        .with_accounting(true, None)
        .finalize_request(&identity, completed_usage(5), None)
        .await
        .expect("pre-restart admission settles after restart");
    assert_eq!(
        split_snapshot(&reopened, identity.db_request_id).await.2,
        "prepaid_first",
        "settlement retains the order stored at admission",
    );
    assert_eq!(
        usage_postings(&reopened, identity.db_request_id).await,
        vec![("prepaid".to_owned(), -5)],
    );

    let next = publish_member_request(
        &AdmissionFixture {
            _directory: fixture._directory,
            path: path.clone(),
            database: reopened.clone(),
            router: fixture.router,
        },
        "ledger-after-expiry",
    )
    .await;
    let (next_plan, next_prepaid, next_order, _) =
        split_snapshot(&reopened, next.identity.db_request_id).await;
    assert_eq!(
        next_order, "plan_first",
        "a new request sees the default order"
    );
    assert!(next_plan > 0);
    assert_eq!(next_prepaid, 0);
    DurableFinalizer::new(reopened.clone())
        .with_accounting(true, None)
        .finalize_request(&next.identity, completed_usage(5), Some(next.claim))
        .await
        .expect("the post-expiry admission settles");
    let _ = reopened.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn the_machine_readable_tariff_listing_keeps_priced_free_and_unpriced_distinct() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;

    tariff::set_path(
        &database,
        tariff::TariffPrice {
            provider_id: "provider-a".to_owned(),
            model_id: "model-paid".to_owned(),
            input_price: 3_000_000,
            output_price: 15_000_000,
            cache_read_price: 300_000,
            cache_write_price: 0,
            free: false,
        },
        "admin-1",
    )
    .await
    .expect("the priced path installs");
    tariff::set_path(
        &database,
        tariff::TariffPrice {
            provider_id: "provider-a".to_owned(),
            model_id: "model-free".to_owned(),
            input_price: 0,
            output_price: 0,
            cache_read_price: 0,
            cache_write_price: 0,
            free: true,
        },
        "admin-1",
    )
    .await
    .expect("the free path installs");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO models(model_id, protocol, provider_id) \
                 VALUES ('model-unpriced', 'openai', 'provider-b')",
                [],
            )?;
            connection.execute(
                "INSERT INTO provider_model_metadata(model_id, provider_id) \
                 VALUES ('model-unpriced', 'provider-b')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the catalogued pair is recorded");

    let export = tariff::export_listing_jsonl(&database)
        .await
        .expect("the tariff listing exports");
    let rows: Vec<serde_json::Value> = export
        .lines()
        .map(|line| serde_json::from_str(line).expect("each row is one JSON object"))
        .collect();
    let status_of = |model_id: &str| {
        rows.iter()
            .find(|row| row["model_id"] == model_id)
            .map(|row| {
                row["status"]
                    .as_str()
                    .expect("the status is a string")
                    .to_owned()
            })
            .unwrap_or_else(|| panic!("{model_id} is listed"))
    };
    assert_eq!(status_of("model-paid"), "priced");
    assert_eq!(status_of("model-free"), "free");
    assert_eq!(status_of("model-unpriced"), "unpriced");

    let free = rows
        .iter()
        .find(|row| row["model_id"] == "model-free")
        .expect("the free row is listed");
    assert_eq!(free["provider_id"], "provider-a");
    assert_eq!(free["input_price"], 0);
    let unpriced = rows
        .iter()
        .find(|row| row["model_id"] == "model-unpriced")
        .expect("the unpriced row is listed");
    assert!(unpriced["input_price"].is_null());
    assert!(unpriced["output_price"].is_null());

    let revision = rows[0]["revision"]
        .as_i64()
        .expect("the revision is a number");
    assert!(revision > 0);
    assert!(
        rows.iter()
            .all(|row| row["revision"].as_i64() == Some(revision)),
        "every row is read at the same revision"
    );
    let _ = database.close().await;
}

#[test]
fn adjustment_dollars_cover_signed_bounds_and_refuse_overflow() {
    assert_eq!(
        ledger::adjustment_dollars_to_microdollars(-2).expect("negative debit converts"),
        -2_000_000
    );
    assert_eq!(
        ledger::adjustment_dollars_to_microdollars(10_000).expect("positive bound converts"),
        10_000_000_000
    );
    assert_eq!(
        ledger::adjustment_dollars_to_microdollars(-10_000).expect("negative bound converts"),
        -10_000_000_000
    );
    for invalid in [0, 10_001, -10_001, i64::MIN] {
        assert!(
            matches!(
                ledger::adjustment_dollars_to_microdollars(invalid),
                Err(BillingError::InvalidAmount)
            ),
            "{invalid} must be refused"
        );
    }
}

#[test]
fn threshold_dollars_allow_zero_and_refuse_negative_or_overflow() {
    assert_eq!(
        ledger::threshold_dollars_to_microdollars(0).expect("a zero threshold converts"),
        0
    );
    assert_eq!(
        ledger::threshold_dollars_to_microdollars(100_000).expect("the upper bound converts"),
        100_000_000_000
    );
    for invalid in [-1, 100_001, i64::MIN, i64::MAX] {
        assert!(
            matches!(
                ledger::threshold_dollars_to_microdollars(invalid),
                Err(BillingError::InvalidAmount)
            ),
            "{invalid} must be refused"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn an_adjustment_rejects_i64_min_without_overflowing() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("ledger.sqlite3")).await;
    seed(&database).await;

    let result = ledger::apply_adjustment(
        &database,
        "user-1",
        ledger::Bucket::Prepaid,
        i64::MIN,
        "admin-1",
        "overflow probe",
    )
    .await;
    assert!(matches!(result, Err(BillingError::InvalidAmount)));
    let _ = database.close().await;
}
