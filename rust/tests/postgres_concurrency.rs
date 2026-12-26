//! PostgreSQL concurrent-session integration tests for M006.
//!
//! Each case runs inside a disposable PostgreSQL schema against independent
//! pooled connections. Contention is observed through row locks, unique
//! constraints, barriers, and bounded timeouts: no test sleeps for a fixed
//! duration.

#![cfg(feature = "postgres")]

use std::{
    collections::BTreeSet,
    env,
    process::Command,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    billing::{
        BillingError,
        ledger::{self, Bucket},
        payments::{self, CreditGrantPayload, GrantOutcome},
        tariff::{self, TariffPrice},
    },
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, DatabaseBackend, ProviderAuthConfig, ProviderConfig},
    coordinator::{
        CoordinatorFaultInjector, CrashFaultPoint, CrashReconciler, DurableFinalizer,
        FinalizationData, FinalizationError, FinalizationOutcome, PublicationError,
        PublicationFaultInjector, PublicationInput, PublicationOutcome, PublicationService,
        PublicationStage,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner, RequestRepository, sql},
    health::HealthManager,
    identity::{AuthenticatedPrincipal, PrincipalKind},
    instance_budget::InstanceBudgetService,
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
    user_budget::{BudgetLimits, BudgetWindow, UserBudgetService},
};
use tokio::time::timeout;

const POSTGRES_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
const CASE_INDEX_ENV: &str = "EGGPOOL_TEST_POSTGRES_CASE_INDEX";
const WORKER_URL_ENV_NAME_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL_ENV";
const BOUNDED_WAIT: Duration = Duration::from_secs(10);
static SCHEMA_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConcurrencyCase {
    BudgetHoldRelease,
    ExpiredBudgetHolds,
    AdmissionSplit,
    LedgerPostings,
    CreditReplayConflict,
    PlanPeriodUniqueness,
    SettlementFinalization,
    CrashSplitRelease,
    ReservationStateGuard,
    GeneratedIds,
    TransactionCancellation,
    CheckedLockingPrimitives,
    ConcurrentDuplicatePublication,
}

impl ConcurrencyCase {
    const ALL: &'static [Self] = &[
        Self::BudgetHoldRelease,
        Self::ExpiredBudgetHolds,
        Self::AdmissionSplit,
        Self::LedgerPostings,
        Self::CreditReplayConflict,
        Self::PlanPeriodUniqueness,
        Self::SettlementFinalization,
        Self::CrashSplitRelease,
        Self::ReservationStateGuard,
        Self::GeneratedIds,
        Self::TransactionCancellation,
        Self::CheckedLockingPrimitives,
        Self::ConcurrentDuplicatePublication,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::BudgetHoldRelease => "budget hold/release",
            Self::ExpiredBudgetHolds => "expired budget hold exclusion",
            Self::AdmissionSplit => "admission split",
            Self::LedgerPostings => "ledger posting/cached balance",
            Self::CreditReplayConflict => "credit replay/conflict",
            Self::PlanPeriodUniqueness => "plan period uniqueness",
            Self::SettlementFinalization => "settlement/finalization/reconciliation",
            Self::CrashSplitRelease => "crash reconciliation split release",
            Self::ReservationStateGuard => "reservation state guards",
            Self::GeneratedIds => "generated ids",
            Self::TransactionCancellation => "transaction cancellation lease ownership",
            Self::CheckedLockingPrimitives => {
                "checked row, unique, optimistic, and serializable locking"
            }
            Self::ConcurrentDuplicatePublication => "concurrent duplicate publication",
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|case| *case == self)
            .expect("every concurrency case is listed in ALL")
    }
}

fn postgres_fixture_config(url_env: String) -> DatabaseConfig {
    DatabaseConfig {
        backend: DatabaseBackend::Postgres,
        url_env: Some(url_env),
        pool_max_connections: 8,
        ..DatabaseConfig::default()
    }
}

fn postgres_schema_url(base_url: &str, schema: &str) -> String {
    let separator = if base_url.contains('?') { '&' } else { '?' };
    format!("{base_url}{separator}options=-csearch_path%3D{schema}%2Cpublic")
}

async fn run_postgres_case(case: ConcurrencyCase) {
    let base_url = env::var(POSTGRES_URL_ENV)
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("{POSTGRES_URL_ENV} must be set and non-empty to run PostgreSQL concurrency case {}", case.name())
        });
    let admin = Database::open(postgres_fixture_config(POSTGRES_URL_ENV.to_owned()))
        .await
        .expect("PostgreSQL admin connection opens for disposable schemas");
    let schema = format!(
        "eggpool_concurrency_{}_{}",
        std::process::id(),
        SCHEMA_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let create_schema = schema.clone();
    admin
        .sql_call(move |connection| {
            connection.execute_batch(&format!("CREATE SCHEMA {create_schema}"))
        })
        .await
        .unwrap_or_else(|error| panic!("create isolated PostgreSQL schema: {error}"));

    let url_env = format!(
        "EGGPOOL_TEST_POSTGRES_URL_{}_{}",
        std::process::id(),
        case.index()
    );
    let scoped_url = postgres_schema_url(&base_url, &schema);
    let executable = env::current_exe().expect("test executable path is available");
    let worker_url_env = url_env.clone();
    let case_index = case.index();
    let worker_result = tokio::task::spawn_blocking(move || {
        let mut command = Command::new(executable);
        command
            .arg("--ignored")
            .arg("--exact")
            .arg("postgres_concurrency_case_worker")
            .arg("--nocapture")
            .env(WORKER_URL_ENV_NAME_ENV, &worker_url_env)
            .env(&worker_url_env, scoped_url)
            .env(CASE_INDEX_ENV, case_index.to_string());
        command.output()
    })
    .await;

    let drop_schema = schema.clone();
    let cleanup = admin
        .sql_call(move |connection| {
            connection.execute_batch(&format!("DROP SCHEMA {drop_schema} CASCADE"))
        })
        .await;
    cleanup.unwrap_or_else(|error| panic!("drop isolated PostgreSQL schema: {error}"));

    let output = worker_result
        .expect("PostgreSQL concurrency worker thread completes")
        .unwrap_or_else(|error| panic!("launch {} worker: {error}", case.name()));
    assert!(
        output.status.success(),
        "PostgreSQL concurrency case {} failed.\nstdout:\n{}\nstderr:\n{}",
        case.name(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_budget_hold_release() {
    run_postgres_case(ConcurrencyCase::BudgetHoldRelease).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_expired_budget_holds() {
    run_postgres_case(ConcurrencyCase::ExpiredBudgetHolds).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_admission_split() {
    run_postgres_case(ConcurrencyCase::AdmissionSplit).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_ledger_postings() {
    run_postgres_case(ConcurrencyCase::LedgerPostings).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_credit_replay_conflict() {
    run_postgres_case(ConcurrencyCase::CreditReplayConflict).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_plan_period_uniqueness() {
    run_postgres_case(ConcurrencyCase::PlanPeriodUniqueness).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_settlement_finalization() {
    run_postgres_case(ConcurrencyCase::SettlementFinalization).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_crash_split_release() {
    run_postgres_case(ConcurrencyCase::CrashSplitRelease).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_reservation_state_guard() {
    run_postgres_case(ConcurrencyCase::ReservationStateGuard).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_generated_ids() {
    run_postgres_case(ConcurrencyCase::GeneratedIds).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_transaction_cancellation() {
    run_postgres_case(ConcurrencyCase::TransactionCancellation).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_checked_locking_primitives() {
    run_postgres_case(ConcurrencyCase::CheckedLockingPrimitives).await;
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_concurrency_duplicate_publication() {
    run_postgres_case(ConcurrencyCase::ConcurrentDuplicatePublication).await;
}

#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn postgres_concurrency_case_worker() {
    let index = env::var(CASE_INDEX_ENV)
        .expect("parent supplies the concurrency case index")
        .parse::<usize>()
        .expect("concurrency case index parses");
    let case = *ConcurrencyCase::ALL
        .get(index)
        .expect("concurrency case index is in range");
    let url_env = env::var(WORKER_URL_ENV_NAME_ENV).unwrap_or_else(|_| {
        panic!("{WORKER_URL_ENV_NAME_ENV} must be supplied by the parent for the EGGPOOL_TEST_POSTGRES_URL worker")
    });
    let scoped_url = env::var(&url_env)
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("{url_env} must be set and non-empty for the EGGPOOL_TEST_POSTGRES_URL worker")
        });
    assert!(!scoped_url.trim().is_empty());
    let fixture = fixture(url_env).await;
    match case {
        ConcurrencyCase::BudgetHoldRelease => budget_hold_release(&fixture).await,
        ConcurrencyCase::ExpiredBudgetHolds => expired_budget_holds(&fixture).await,
        ConcurrencyCase::AdmissionSplit => admission_split(&fixture).await,
        ConcurrencyCase::LedgerPostings => ledger_postings(&fixture).await,
        ConcurrencyCase::CreditReplayConflict => credit_replay_conflict(&fixture).await,
        ConcurrencyCase::PlanPeriodUniqueness => plan_period_uniqueness(&fixture).await,
        ConcurrencyCase::SettlementFinalization => settlement_finalization(&fixture).await,
        ConcurrencyCase::CrashSplitRelease => crash_split_release(&fixture).await,
        ConcurrencyCase::ReservationStateGuard => reservation_state_guard(&fixture).await,
        ConcurrencyCase::GeneratedIds => generated_ids(&fixture).await,
        ConcurrencyCase::TransactionCancellation => transaction_cancellation(&fixture).await,
        ConcurrencyCase::CheckedLockingPrimitives => checked_locking_primitives(&fixture).await,
        ConcurrencyCase::ConcurrentDuplicatePublication => {
            concurrent_duplicate_publication(&fixture).await
        }
    }
    fixture
        .database
        .close()
        .await
        .expect("concurrency PostgreSQL pool closes");
}

struct Fixture {
    database: Database,
    url_env: String,
    router: RoutingRouter,
}

async fn fixture(url_env: String) -> Fixture {
    let database = Database::open(DatabaseConfig {
        backend: DatabaseBackend::Postgres,
        url_env: Some(url_env.clone()),
        pool_max_connections: 16,
        ..DatabaseConfig::default()
    })
    .await
    .expect("PostgreSQL concurrency database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("PostgreSQL baseline applies");
    database
        .sql_call(|connection| {
            connection.execute_batch(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, 'concurrency-account', 'UNUSED', 1, 'provider-a'); \
                 INSERT INTO models (model_id, protocol, provider_id, resolution_status) \
                 VALUES ('model-a', 'openai', 'provider-a', 'resolved'); \
                 INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('concurrency-admin', 'concurrency-admin', 'concurrency-admin', 'admin', 'test-hash'); \
                 INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('concurrency-member', 'concurrency-member', 'concurrency-member', 'member', 'test-hash'); \
                 INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES ('concurrency-member-b', 'concurrency-member-b', 'concurrency-member-b', 'member', 'test-hash'); \
                 INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars) \
                 VALUES ('concurrency-plan', 'Concurrency plan', 0, 5000000);",
            )
        })
        .await
        .expect("concurrency fixture rows insert");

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
        name: "concurrency-account".into(),
        ..Default::default()
    });
    config.providers.insert("provider-a".into(), provider);
    config.validate().expect("concurrency config validates");
    let registry = AccountRegistry::from_config(
        &config,
        &[Account {
            id: 1,
            name: "concurrency-account".into(),
            api_key_env: "UNUSED".into(),
            enabled: true,
            weight: 1.0,
            provider_id: "provider-a".into(),
        }],
        &CredentialStore::default(),
    )
    .expect("concurrency registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("concurrency-account", "provider-a");
    let mut model = ModelInput::new("model-a");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("fixture".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account("concurrency-account", "provider-a", &[model], true, true)
        .expect("concurrency catalog model loads");
    let estimator = QuotaEstimator::new([AccountQuota::new("concurrency-account")]);
    estimator.set_account_model_override("concurrency-account", "model-a", 1.0, 1.0);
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
    Fixture {
        database,
        url_env,
        router,
    }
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
        .expect("claim succeeds")
        .expect("concurrency fixture has a model candidate")
}

fn attribution(user_id: &str) -> eggpool::identity::RequestAttribution {
    AuthenticatedPrincipal {
        user_id: Some(user_id.into()),
        credential_id: None,
        role: Some("member".into()),
        scopes: vec!["inference".into()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution()
}

async fn install_tariff(database: &Database) {
    tariff::set_path(
        database,
        TariffPrice {
            provider_id: "provider-a".into(),
            model_id: "model-a".into(),
            input_price: 1_000_000,
            output_price: 0,
            cache_read_price: 0,
            cache_write_price: 0,
            free: false,
        },
        "concurrency-admin",
    )
    .await
    .expect("priced tariff installs");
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

async fn scalar_or_count(database: &Database, statement: String) -> i64 {
    database
        .sql_call(move |connection| {
            connection.query_row(&statement, sql::params![], |row| row.get(0))
        })
        .await
        .expect("scalar PostgreSQL query succeeds")
}

async fn count_rows(database: &Database, table: &'static str) -> i64 {
    scalar_or_count(database, format!("SELECT COUNT(*) FROM {table}")).await
}

async fn count_where(database: &Database, table: &'static str, predicate: &'static str) -> i64 {
    scalar_or_count(
        database,
        format!("SELECT COUNT(*) FROM {table} WHERE {predicate}"),
    )
    .await
}

async fn balance_prepaid(database: &Database, account_id: &str) -> i64 {
    let account_id = account_id.to_owned();
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT balance_microdollars FROM billing_balance_cache \
                 WHERE account_id = ?1 AND bucket = 'prepaid'",
                sql::params![account_id.as_str()],
                |row| row.get(0),
            )
        })
        .await
        .expect("prepaid cached balance reads")
}

async fn assert_reconciled(database: &Database) {
    let rows = ledger::reconciliation(database)
        .await
        .expect("ledger reconciliation reads");
    let drifted = rows
        .iter()
        .filter(|row| row.delta_microdollars != 0)
        .collect::<Vec<_>>();
    assert!(
        drifted.is_empty(),
        "cached balances must equal posted sums: {drifted:?}"
    );
}

async fn budget_hold_release(fixture: &Fixture) {
    let database = &fixture.database;
    let budgets = UserBudgetService::new(database.clone());
    budgets
        .set_rule(
            "concurrency-admin",
            "concurrency-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                requests: Some(10),
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("user budget rule set");

    let service = PublicationService::new(database.clone());
    let first_claim = claim(fixture).await;
    let second_claim = claim(fixture).await;
    let first = service.publish_attributed(
        first_claim,
        PublicationInput::new("concurrency-hold-a", "openai", "openai", false, 1),
        Some(attribution("concurrency-member")),
    );
    let second = service.publish_attributed(
        second_claim,
        PublicationInput::new("concurrency-hold-b", "openai", "openai", false, 1),
        Some(attribution("concurrency-member")),
    );
    let (first, second) = tokio::join!(first, second);
    let mut published = Vec::new();
    let mut denied = 0_usize;
    for result in [first, second] {
        match result {
            Ok(PublicationOutcome::Published(attempt)) => published.push(*attempt),
            Err(PublicationError::BudgetExceeded) => denied += 1,
            other => panic!("unexpected concurrent budget admission result: {other:?}"),
        }
    }
    assert_eq!(
        published.len(),
        1,
        "the concurrency ceiling admits exactly one request"
    );
    assert_eq!(denied, 1, "the competing admission is refused");
    assert_eq!(count_rows(database, "requests").await, 1);
    assert_eq!(count_rows(database, "request_attempts").await, 1);
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'active'").await,
        1
    );

    let published = published.pop().expect("one request was published");
    let finalizer = DurableFinalizer::new(database.clone());
    let finalized = finalizer
        .finalize_request(
            &published.identity,
            FinalizationData {
                outcome: FinalizationOutcome::Completed,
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
        .expect("completion settles the user budget hold");
    assert!(finalized.progress.completed, "finalization converges");
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'active'").await,
        0,
        "settlement releases the active hold"
    );
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'settled'").await,
        1
    );

    let next = service
        .publish_attributed(
            claim(fixture).await,
            PublicationInput::new("concurrency-hold-c", "openai", "openai", false, 1),
            Some(attribution("concurrency-member")),
        )
        .await
        .expect("a settled hold frees the concurrency slot");
    let PublicationOutcome::Published(next) = next else {
        panic!("the request after a released hold should publish");
    };
    let next_finalized = finalizer
        .finalize_request(&next.identity, completed_usage(1), Some(next.claim))
        .await
        .expect("the next request settles");
    assert!(next_finalized.progress.completed);
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'active'").await,
        0
    );

    // A cancelled publication at the BeforeCommit barrier releases its claim
    // and leaves no stranded hold or durable row under PostgreSQL.
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let injector = PublicationFaultInjector::block_once_at(
        PublicationStage::BeforeCommit,
        Arc::clone(&barrier),
        Arc::clone(&entered),
    );
    let cancelled_service = PublicationService::new(database.clone()).with_fault_injector(injector);
    let pending_claim = claim(fixture).await;
    let task = tokio::spawn({
        let service = cancelled_service.clone();
        async move {
            service
                .publish(
                    pending_claim,
                    PublicationInput::new("concurrency-hold-cancel", "openai", "openai", false, 1),
                )
                .await
        }
    });
    timeout(BOUNDED_WAIT, async {
        while !entered.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("publication reaches the BeforeCommit barrier");
    task.abort();
    barrier.wait();

    timeout(BOUNDED_WAIT, async {
        loop {
            if fixture.router.active_request_count("concurrency-account") == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("cancelled publication releases its selection claim");
    let request_count = count_rows(database, "requests").await;
    assert!(
        request_count == 2 || request_count == 3,
        "a cancelled admission either rolled back or compensated its durable rows; requests={request_count}"
    );
    assert_eq!(
        count_where(database, "reservations", "status = 'active'").await,
        0
    );
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'active'").await,
        0
    );
}

async fn expired_budget_holds(fixture: &Fixture) {
    let database = &fixture.database;
    UserBudgetService::new(database.clone())
        .set_rule(
            "concurrency-admin",
            "concurrency-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("user concurrency rule sets");
    InstanceBudgetService::new(database.clone())
        .set_rule(
            "concurrency-admin",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                concurrent: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("instance concurrency rule sets");

    let service = PublicationService::new(database.clone());
    let first = service
        .publish_attributed(
            claim(fixture).await,
            PublicationInput::new("expired-hold-first", "openai", "openai", false, 1),
            Some(attribution("concurrency-member")),
        )
        .await
        .expect("initial budgeted request publishes");
    let PublicationOutcome::Published(first) = first else {
        panic!("initial budgeted request should publish");
    };
    let request_id = first.identity.db_request_id;
    database
        .sql_call(move |connection| {
            connection.execute(
                "UPDATE user_budget_reservations SET expires_at = '2000-01-01 00:00:00'
                 WHERE request_id = ?1 AND status = 'active'",
                sql::params![request_id],
            )?;
            connection.execute(
                "UPDATE instance_budget_reservations SET expires_at = '2000-01-01 00:00:00'
                 WHERE request_id = ?1 AND status = 'active'",
                sql::params![request_id],
            )?;
            Ok(())
        })
        .await
        .expect("both holds expire at a fixed database value");

    let second = service.publish_attributed(
        claim(fixture).await,
        PublicationInput::new("expired-hold-second", "openai", "openai", false, 1),
        Some(attribution("concurrency-member")),
    );
    let third = service.publish_attributed(
        claim(fixture).await,
        PublicationInput::new("expired-hold-third", "openai", "openai", false, 1),
        Some(attribution("concurrency-member")),
    );
    let (second, third) = timeout(BOUNDED_WAIT, async { tokio::join!(second, third) })
        .await
        .expect("competing post-expiry admissions are bounded");
    let mut admitted = 0;
    let mut denied = 0;
    for result in [second, third] {
        match result {
            Ok(PublicationOutcome::Published(_)) => admitted += 1,
            Err(PublicationError::BudgetExceeded) => denied += 1,
            other => panic!("unexpected post-expiry admission result: {other:?}"),
        }
    }
    assert_eq!(
        admitted, 1,
        "one request claims the freed user and instance slot"
    );
    assert_eq!(
        denied, 1,
        "the competing request observes the new active holds"
    );
    assert_eq!(count_rows(database, "requests").await, 2);
    assert_eq!(
        count_rows(database, "user_budget_reservations").await,
        2,
        "the expired row remains durable alongside the admitted row"
    );
    assert_eq!(
        count_rows(database, "instance_budget_reservations").await,
        2
    );
}

async fn admission_split(fixture: &Fixture) {
    let database = &fixture.database;
    install_tariff(database).await;
    let first_claim = claim(fixture).await;
    let second_claim = claim(fixture).await;
    let hold = first_claim.projected_cost_microdollars();
    assert!(hold > 1, "projected hold must exceed one microdollar");
    assert_eq!(hold, second_claim.projected_cost_microdollars());
    ledger::apply_adjustment(
        database,
        "concurrency-member",
        Bucket::Prepaid,
        hold,
        "concurrency-admin",
        "admission split fixture",
    )
    .await
    .expect("prepaid balance funds exactly one hold");

    let service = PublicationService::new(database.clone()).with_accounting(true, None);
    let first = service.publish_attributed(
        first_claim,
        PublicationInput::new("concurrency-split-a", "openai", "openai", false, 1),
        Some(attribution("concurrency-member")),
    );
    let second = service.publish_attributed(
        second_claim,
        PublicationInput::new("concurrency-split-b", "openai", "openai", false, 1),
        Some(attribution("concurrency-member")),
    );
    let (first, second) = tokio::join!(first, second);
    let mut published = Vec::new();
    let mut refused = 0_usize;
    for result in [first, second] {
        match result {
            Ok(PublicationOutcome::Published(attempt)) => published.push(*attempt),
            Err(PublicationError::InsufficientFunds { .. }) => refused += 1,
            other => panic!("unexpected concurrent admission split result: {other:?}"),
        }
    }
    assert_eq!(
        published.len(),
        1,
        "only one admission can hold the available balance"
    );
    assert_eq!(
        refused, 1,
        "the competing admission is refused for insufficient funds"
    );
    assert_eq!(count_rows(database, "requests").await, 1);
    assert_eq!(count_rows(database, "request_attempts").await, 1);
    assert_eq!(
        count_where(database, "billing_reservation_splits", "state = 'active'").await,
        1
    );
    let split_total: i64 = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(plan_microdollars + prepaid_microdollars), 0) \
                 FROM billing_reservation_splits WHERE account_id = 'concurrency-member'",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
        .expect("split total reads");
    assert_eq!(split_total, hold);
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        hold,
        "admission holds funds without debiting the cached balance"
    );
    assert_reconciled(database).await;

    let published = published.pop().expect("one request was published");
    let finalizer = DurableFinalizer::new(database.clone()).with_accounting(true, None);
    finalizer
        .finalize_request(
            &published.identity,
            completed_usage(1),
            Some(published.claim),
        )
        .await
        .expect("the winning request settles");
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        hold - 1
    );
    assert_eq!(
        count_where(database, "billing_reservation_splits", "state = 'settled'").await,
        1
    );
    assert_eq!(
        count_where(database, "billing_ledger_postings", "kind = 'usage'").await,
        1
    );
    assert_reconciled(database).await;
}

async fn ledger_postings(fixture: &Fixture) {
    let database = &fixture.database;
    ledger::apply_adjustment(
        database,
        "concurrency-member",
        Bucket::Prepaid,
        1_000,
        "concurrency-admin",
        "ledger fixture",
    )
    .await
    .expect("prepaid fixture balance posts");
    let debit_a = ledger::apply_adjustment(
        database,
        "concurrency-member",
        Bucket::Prepaid,
        -800,
        "concurrency-admin",
        "debit a",
    );
    let debit_b = ledger::apply_adjustment(
        database,
        "concurrency-member",
        Bucket::Prepaid,
        -800,
        "concurrency-admin",
        "debit b",
    );
    let (debit_a, debit_b) = tokio::join!(debit_a, debit_b);
    let mut applied = 0_usize;
    let mut floored = 0_usize;
    for result in [debit_a, debit_b] {
        match result {
            Ok(()) => applied += 1,
            Err(BillingError::BalanceFloor) => floored += 1,
            other => panic!("unexpected concurrent debit result: {other:?}"),
        }
    }
    assert_eq!(applied, 1, "only one debit fits the prepaid floor");
    assert_eq!(floored, 1, "the competing debit is refused at the floor");
    assert_eq!(balance_prepaid(database, "concurrency-member").await, 200);
    assert_eq!(
        count_where(
            database,
            "billing_ledger_postings",
            "account_id = 'concurrency-member'"
        )
        .await,
        2
    );
    let posted_total: i64 = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(amount_microdollars), 0) FROM billing_ledger_postings \
                 WHERE account_id = 'concurrency-member'",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
        .expect("posted total reads");
    assert_eq!(posted_total, 200);
    assert_reconciled(database).await;
    let balance_rows = ledger::balances(database, 200)
        .await
        .expect("balances read");
    assert_eq!(balance_rows.len(), 1);
    assert_eq!(balance_rows[0].account_id, "concurrency-member");
    assert_eq!(balance_rows[0].plan_microdollars, 0);
    assert_eq!(balance_rows[0].prepaid_microdollars, 200);
    assert!(balance_rows[0].cache_matches_postings);

    let mut credits = tokio::task::JoinSet::new();
    for index in 0..6 {
        let database = database.clone();
        let reason = format!("credit {index}");
        credits.spawn(async move {
            ledger::apply_adjustment(
                &database,
                "concurrency-member",
                Bucket::Prepaid,
                100,
                "concurrency-admin",
                &reason,
            )
            .await
        });
    }
    let mut credited = 0_usize;
    while let Some(result) = credits.join_next().await {
        result
            .expect("credit task joins")
            .expect("concurrent credit posts");
        credited += 1;
    }
    assert_eq!(credited, 6);
    assert_eq!(balance_prepaid(database, "concurrency-member").await, 800);
    let counts: (i64, i64) = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*), COUNT(DISTINCT posting_id) FROM billing_ledger_postings \
                 WHERE account_id = 'concurrency-member'",
                sql::params![],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("posting id counts read");
    assert_eq!(counts, (8, 8));
    assert_eq!(
        count_where(
            database,
            "user_admin_audit",
            "action = 'billing_ledger_adjustment'"
        )
        .await,
        8
    );
    let total: i64 = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COALESCE(SUM(amount_microdollars), 0) FROM billing_ledger_postings \
                 WHERE account_id = 'concurrency-member'",
                sql::params![],
                |row| row.get(0),
            )
        })
        .await
        .expect("final posted total reads");
    assert_eq!(total, 800);
    assert_reconciled(database).await;
}

async fn credit_replay_conflict(fixture: &Fixture) {
    let database = &fixture.database;
    let grant = |reference: &str, amount: i64| CreditGrantPayload {
        reference: reference.to_owned(),
        account_id: "concurrency-member".to_owned(),
        amount_microdollars: amount,
        purpose: "topup".to_owned(),
        plan_id: None,
        period_start: None,
        period_end: None,
    };
    let grant_for = |reference: &str, account_id: &str, amount: i64| CreditGrantPayload {
        reference: reference.to_owned(),
        account_id: account_id.to_owned(),
        amount_microdollars: amount,
        purpose: "topup".to_owned(),
        plan_id: None,
        period_start: None,
        period_end: None,
    };
    let ceiling = 10_000_000;

    let replay_a = payments::apply_credit_grant(database, grant("rail-replay", 1_000_000), ceiling);
    let replay_b = payments::apply_credit_grant(database, grant("rail-replay", 1_000_000), ceiling);
    let (replay_a, replay_b) = tokio::join!(replay_a, replay_b);
    let outcomes = [
        replay_a.expect("same-reference grant converges"),
        replay_b.expect("same-reference replay converges"),
    ];
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| matches!(outcome, GrantOutcome::Applied { .. }))
            .count(),
        1,
        "one confirmation applies the credit"
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| matches!(outcome, GrantOutcome::Replayed))
            .count(),
        1,
        "the duplicate confirmation replays"
    );
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        1_000_000
    );
    assert_eq!(
        count_where(
            database,
            "billing_ledger_postings",
            "source_kind = 'payment' AND source_id = 'rail-replay'"
        )
        .await,
        1
    );

    let cross_account_a = payments::apply_credit_grant(
        database,
        grant_for("rail-account-purpose", "concurrency-member", 1_000_000),
        ceiling,
    );
    let cross_account_b = payments::apply_credit_grant(
        database,
        grant_for("rail-account-purpose", "concurrency-member-b", 1_000_000),
        ceiling,
    );
    let (cross_account_a, cross_account_b) = tokio::join!(cross_account_a, cross_account_b);
    assert!(matches!(cross_account_a, Ok(GrantOutcome::Applied { .. })));
    assert!(matches!(cross_account_b, Ok(GrantOutcome::Applied { .. })));
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        2_000_000
    );
    assert_eq!(
        balance_prepaid(database, "concurrency-member-b").await,
        1_000_000
    );

    database
        .sql_call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars)
                 VALUES ('concurrency-plan-paid', 'Paid concurrency plan', 2000000, 5000000)",
                sql::params![],
            )?;
            Ok(())
        })
        .await
        .expect("paid replay plan inserts");
    let plan_grant = |account_id: &str| CreditGrantPayload {
        reference: "rail-account-purpose".to_owned(),
        account_id: account_id.to_owned(),
        amount_microdollars: 2_000_000,
        purpose: "plan".to_owned(),
        plan_id: Some("concurrency-plan-paid".to_owned()),
        period_start: Some("2026-01-01 00:00:00".to_owned()),
        period_end: Some("2999-01-01 00:00:00".to_owned()),
    };
    let plan_a = payments::apply_credit_grant(database, plan_grant("concurrency-member"), ceiling);
    let plan_b =
        payments::apply_credit_grant(database, plan_grant("concurrency-member-b"), ceiling);
    let (plan_a, plan_b) = tokio::join!(plan_a, plan_b);
    assert!(matches!(plan_a, Ok(GrantOutcome::Applied { .. })));
    assert!(matches!(plan_b, Ok(GrantOutcome::Applied { .. })));
    assert_eq!(
        payments::apply_credit_grant(database, plan_grant("concurrency-member"), ceiling)
            .await
            .expect("same-account plan replay succeeds"),
        GrantOutcome::Replayed
    );
    let scoped_rows = database
        .sql_call(|connection| {
            Ok((
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_ledger_postings
                     WHERE source_kind = 'payment' AND source_id = 'rail-account-purpose'
                       AND bucket = 'prepaid' AND kind = 'topup'",
                    sql::params![],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_ledger_postings
                     WHERE source_kind = 'payment' AND source_id = 'rail-account-purpose'
                       AND bucket = 'plan_allowance' AND kind = 'grant'",
                    sql::params![],
                    |row| row.get::<_, i64>(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_plan_periods
                     WHERE rail_reference = 'rail-account-purpose'",
                    sql::params![],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .await
        .expect("account and purpose replay rows read");
    assert_eq!(scoped_rows, (2, 2, 2));

    let conflict_a =
        payments::apply_credit_grant(database, grant("rail-conflict", 2_000_000), ceiling);
    let conflict_b =
        payments::apply_credit_grant(database, grant("rail-conflict", 3_000_000), ceiling);
    let (conflict_a, conflict_b) = tokio::join!(conflict_a, conflict_b);
    let mut applied_amount = None;
    let mut conflicts = 0_usize;
    for result in [conflict_a, conflict_b] {
        match result {
            Ok(GrantOutcome::Applied {
                credited_microdollars,
                period_id,
            }) => {
                assert_eq!(period_id, None);
                assert!(applied_amount.replace(credited_microdollars).is_none());
            }
            Err(BillingError::GrantConflict) => conflicts += 1,
            other => panic!("unexpected concurrent credit conflict result: {other:?}"),
        }
    }
    let applied_amount = applied_amount.expect("one conflicting confirmation applies");
    assert!(applied_amount == 2_000_000 || applied_amount == 3_000_000);
    assert_eq!(conflicts, 1, "the competing amount conflicts");
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        2_000_000 + applied_amount
    );
    let (postings, amount): (i64, i64) = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*), COALESCE(SUM(amount_microdollars), 0) \
                 FROM billing_ledger_postings \
                 WHERE source_kind = 'payment' AND source_id = 'rail-conflict'",
                sql::params![],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("conflicting credit posting reads");
    assert_eq!((postings, amount), (1, applied_amount));
    assert_eq!(
        count_where(
            database,
            "user_admin_audit",
            "action = 'billing_credit_grant'"
        )
        .await,
        4
    );
    assert_reconciled(database).await;
}

async fn plan_period_uniqueness(fixture: &Fixture) {
    let database = &fixture.database;
    let first = ledger::open_plan_period(
        database,
        ledger::PlanGrantRequest {
            account_id: "concurrency-member",
            plan_id: "concurrency-plan",
            actor: "concurrency-admin",
            period_start: "2026-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: Some("rail-plan-a"),
        },
    );
    let second = ledger::open_plan_period(
        database,
        ledger::PlanGrantRequest {
            account_id: "concurrency-member",
            plan_id: "concurrency-plan",
            actor: "concurrency-admin",
            period_start: "2026-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: Some("rail-plan-b"),
        },
    );
    let (first, second) = tokio::join!(first, second);
    let mut opened = Vec::new();
    let mut already_open = 0_usize;
    for result in [first, second] {
        match result {
            Ok(outcome) => opened.push(outcome),
            Err(BillingError::PeriodAlreadyOpen) => already_open += 1,
            other => panic!("unexpected concurrent plan period result: {other:?}"),
        }
    }
    assert_eq!(opened.len(), 1, "one account holds one open period");
    assert_eq!(already_open, 1, "the competing period is refused");
    let first_period = opened.pop().expect("one period opened");
    assert!(!first_period.replayed);
    assert_eq!(first_period.grant_microdollars, 5_000_000);
    assert_eq!(first_period.period_id.len(), 32);
    assert!(
        first_period
            .period_id
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    );
    assert_eq!(
        count_where(
            database,
            "billing_plan_periods",
            "account_id = 'concurrency-member'"
        )
        .await,
        1
    );
    assert_eq!(
        ledger::member_balance(database, "concurrency-member")
            .await
            .expect("plan balance reads")
            .plan_microdollars,
        5_000_000
    );

    let first = ledger::open_plan_period(
        database,
        ledger::PlanGrantRequest {
            account_id: "concurrency-member-b",
            plan_id: "concurrency-plan",
            actor: "concurrency-admin",
            period_start: "2026-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: Some("rail-plan-same"),
        },
    );
    let second = ledger::open_plan_period(
        database,
        ledger::PlanGrantRequest {
            account_id: "concurrency-member-b",
            plan_id: "concurrency-plan",
            actor: "concurrency-admin",
            period_start: "2026-01-01 00:00:00",
            period_end: "2999-01-01 00:00:00",
            rail_reference: Some("rail-plan-same"),
        },
    );
    let (first, second) = tokio::join!(first, second);
    let outcomes = [
        first.expect("first same-reference period converges"),
        second.expect("second same-reference period converges"),
    ];
    assert_eq!(
        outcomes.iter().filter(|outcome| !outcome.replayed).count(),
        1
    );
    assert_eq!(
        outcomes.iter().filter(|outcome| outcome.replayed).count(),
        1
    );
    assert_eq!(outcomes[0].period_id, outcomes[1].period_id);
    assert_eq!(outcomes[0].grant_microdollars, 5_000_000);
    assert_ne!(first_period.period_id, outcomes[0].period_id);
    assert_eq!(
        count_rows(database, "billing_plan_periods").await,
        2,
        "one period per account"
    );
    assert_eq!(
        count_where(database, "billing_ledger_postings", "kind = 'grant'").await,
        2,
        "one grant posting per account"
    );
    assert_eq!(
        count_where(
            database,
            "user_admin_audit",
            "action = 'billing_plan_grant'"
        )
        .await,
        2
    );
    assert_reconciled(database).await;
}

async fn settlement_finalization(fixture: &Fixture) {
    let database = &fixture.database;
    install_tariff(database).await;
    ledger::apply_adjustment(
        database,
        "concurrency-member",
        Bucket::Prepaid,
        1_000_000,
        "concurrency-admin",
        "settlement fixture",
    )
    .await
    .expect("prepaid balance funds admission");
    let service = PublicationService::new(database.clone()).with_accounting(true, None);
    let outcome = service
        .publish_attributed(
            claim(fixture).await,
            PublicationInput::new("concurrency-settlement", "openai", "openai", false, 1),
            Some(attribution("concurrency-member")),
        )
        .await
        .expect("request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let data = completed_usage(5);
    let finalizer = DurableFinalizer::new(database.clone())
        .with_accounting(true, None)
        .with_settlement_enabled(true);
    let (first, second) = tokio::join!(
        finalizer.finalize_request(&published.identity, data.clone(), Some(published.claim)),
        finalizer.finalize_request(&published.identity, data.clone(), None),
    );
    let first = first.expect("first concurrent finalization converges");
    let second = second.expect("second concurrent finalization converges");
    assert_ne!(
        first.request_transitioned, second.request_transitioned,
        "exactly one connection transitions the request"
    );
    assert_ne!(
        first.runtime_released, second.runtime_released,
        "only the claim owner releases runtime ownership"
    );
    assert!(first.progress.completed && second.progress.completed);
    assert_eq!(
        count_where(
            database,
            "billing_settlements",
            "request_id = 'concurrency-settlement'"
        )
        .await,
        1,
        "one settlement row is committed"
    );
    let (amount, free): (i64, i64) = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT amount_microdollars, free FROM billing_settlements \
                 WHERE request_id = 'concurrency-settlement'",
                sql::params![],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("settlement row reads");
    assert_eq!(free, 0);
    assert_eq!(amount, 5);
    assert_eq!(count_rows(database, "billing_settlement_delivery").await, 1);
    assert_eq!(
        count_where(database, "billing_reservation_splits", "state = 'settled'").await,
        1
    );
    let usage: (i64, i64) = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*), COALESCE(SUM(amount_microdollars), 0) \
                 FROM billing_ledger_postings \
                 WHERE source_kind = 'settlement' AND kind = 'usage'",
                sql::params![],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("settlement usage posting reads");
    assert_eq!(usage, (1, -amount));
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        1_000_000 - amount
    );
    assert_eq!(
        count_where(database, "requests", "status = 'completed'").await,
        1
    );
    assert_eq!(
        count_where(database, "reservations", "status = 'released'").await,
        1
    );
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'settled'").await,
        1
    );
    let report = CrashReconciler::new(database.clone())
        .reconcile_once()
        .await
        .expect("post-finalization reconciliation runs");
    assert_eq!(report.fixed_total(), 0);
    assert!(report.converged);
    assert_eq!(report.requests_interrupted, 0);
    assert_eq!(report.reservations_released, 0);
    assert_eq!(report.attempts_terminalized, 0);
    assert_eq!(report.user_budget_holds_released, 0);
    assert_reconciled(database).await;
}

async fn crash_split_release(fixture: &Fixture) {
    let database = &fixture.database;
    install_tariff(database).await;
    ledger::apply_adjustment(
        database,
        "concurrency-member",
        Bucket::Prepaid,
        10_000_000_000,
        "concurrency-admin",
        "crash split fixture credit",
    )
    .await
    .expect("prepaid balance funds crash splits");
    let service = PublicationService::new(database.clone()).with_accounting(true, None);
    for proxy_request_id in ["concurrency-crash-split-a", "concurrency-crash-split-b"] {
        let outcome = service
            .publish_attributed(
                claim(fixture).await,
                PublicationInput::new(proxy_request_id, "openai", "openai", false, 1),
                Some(attribution("concurrency-member")),
            )
            .await
            .expect("billed request publishes");
        let PublicationOutcome::Published(published) = outcome else {
            panic!("billed request should publish");
        };
        drop(published.claim);
    }
    assert_eq!(
        count_where(database, "billing_reservation_splits", "state = 'active'").await,
        2
    );
    let postings_before = count_rows(database, "billing_ledger_postings").await;
    let balance_before = balance_prepaid(database, "concurrency-member").await;

    let report = CrashReconciler::new(database.clone())
        .reconcile_once()
        .await
        .expect("crash split reconciliation runs");
    assert_eq!(
        report
            .classification
            .pending_requests_with_active_billing_split,
        2
    );
    assert_eq!(
        report
            .classification
            .interrupted_requests_with_active_billing_split,
        0
    );
    assert_eq!(report.requests_interrupted, 2);
    assert_eq!(report.reservations_released, 2);
    assert_eq!(report.attempts_terminalized, 2);
    assert_eq!(report.billing_splits_released, 2);
    assert!(!report.converged);
    assert_eq!(
        count_where(database, "billing_reservation_splits", "state = 'active'").await,
        0
    );
    assert_eq!(
        count_where(
            database,
            "billing_reservation_splits",
            "state = 'released' AND released_at IS NOT NULL AND settled_at IS NULL"
        )
        .await,
        2
    );
    assert_eq!(
        count_where(database, "billing_reservation_splits", "state = 'settled'").await,
        0
    );
    assert_eq!(
        count_where(database, "requests", "status = 'interrupted'").await,
        2
    );
    assert_eq!(
        count_rows(database, "billing_ledger_postings").await,
        postings_before,
        "split release posts no ledger entry"
    );
    assert_eq!(
        balance_prepaid(database, "concurrency-member").await,
        balance_before,
        "split release moves no cached balance"
    );
    assert_reconciled(database).await;

    let repeat = CrashReconciler::new(database.clone())
        .reconcile_once()
        .await
        .expect("repeat crash split reconciliation runs");
    assert_eq!(repeat.billing_splits_released, 0);
    assert_eq!(repeat.fixed_total(), 0);
    assert!(repeat.converged);
}

async fn reservation_state_guard(fixture: &Fixture) {
    let database = &fixture.database;
    let budgets = UserBudgetService::new(database.clone());
    budgets
        .set_rule(
            "concurrency-admin",
            "concurrency-member",
            None,
            BudgetWindow::Day,
            BudgetLimits {
                requests: Some(10),
                concurrent: Some(5),
                ..Default::default()
            },
        )
        .await
        .expect("user budget rule set");
    let service = PublicationService::new(database.clone());

    // Reconcile commits while the finalizer is parked before its durable write.
    let outcome = service
        .publish_attributed(
            claim(fixture).await,
            PublicationInput::new("concurrency-guard-reconcile", "openai", "openai", false, 1),
            Some(attribution("concurrency-member")),
        )
        .await
        .expect("request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("request should publish");
    };
    let barrier = Arc::new(Barrier::new(2));
    let entered = Arc::new(AtomicBool::new(false));
    let injector = CoordinatorFaultInjector::block_once_at(
        CrashFaultPoint::DurableFinalizerWriteBefore,
        Arc::clone(&barrier),
        Arc::clone(&entered),
    );
    let finalizer = DurableFinalizer::new(database.clone()).with_fault_injector(injector);
    let identity = published.identity.clone();
    let task = tokio::spawn({
        let finalizer = finalizer.clone();
        async move {
            finalizer
                .finalize_request(&identity, completed_usage(1), Some(published.claim))
                .await
        }
    });
    timeout(BOUNDED_WAIT, async {
        while !entered.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("finalizer reaches the durable write barrier");
    let report = CrashReconciler::new(database.clone())
        .reconcile_once()
        .await
        .expect("reconciliation runs while the finalizer is parked");
    assert_eq!(
        report.requests_interrupted, 1,
        "reconciliation interrupts the pending request"
    );
    assert_eq!(
        report.reservations_released, 1,
        "reconciliation releases the active reservation"
    );
    assert_eq!(
        report.attempts_terminalized, 1,
        "reconciliation terminalizes the open attempt"
    );
    assert_eq!(
        report.user_budget_holds_released, 1,
        "reconciliation releases the active budget hold"
    );
    assert!(!report.converged, "the pass changed durable rows");
    barrier.wait();
    let outcome = timeout(BOUNDED_WAIT, task)
        .await
        .expect("finalize task joins")
        .expect("finalize task completes");
    let error = outcome.expect_err("finalize refuses an interrupted request");
    assert!(
        matches!(error, FinalizationError::TerminalConflict { ref status } if status == "interrupted"),
        "expected terminal conflict, got {error:?}"
    );
    assert_eq!(
        fixture.router.active_request_count("concurrency-account"),
        0,
        "claim and quota ownership release on conflict"
    );
    assert_eq!(
        count_where(database, "requests", "status = 'interrupted'").await,
        1
    );
    assert_eq!(
        count_where(
            database,
            "reservations",
            "release_reason = 'crash_recovery'"
        )
        .await,
        1
    );
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'released'").await,
        1
    );

    // Finalize commits first; a later reconciliation pass leaves it untouched.
    let outcome = service
        .publish_attributed(
            claim(fixture).await,
            PublicationInput::new("concurrency-guard-finalize", "openai", "openai", false, 1),
            Some(attribution("concurrency-member")),
        )
        .await
        .expect("second request publishes");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("second request should publish");
    };
    let finalizer = DurableFinalizer::new(database.clone());
    let finalized = finalizer
        .finalize_request(
            &published.identity,
            completed_usage(1),
            Some(published.claim),
        )
        .await
        .expect("finalize completes before reconciliation");
    assert!(finalized.request_transitioned);
    let report = CrashReconciler::new(database.clone())
        .reconcile_once()
        .await
        .expect("post-finalize reconciliation runs");
    assert_eq!(report.requests_interrupted, 0);
    assert_eq!(report.reservations_released, 0);
    assert_eq!(report.attempts_terminalized, 0);
    assert_eq!(report.user_budget_holds_released, 0);
    assert!(
        report.converged,
        "reconciliation sees the finalized request as converged"
    );
    assert_eq!(
        count_where(database, "requests", "status = 'completed'").await,
        1
    );
    assert_eq!(
        count_where(database, "reservations", "status = 'released'").await,
        2
    );
    assert_eq!(
        count_where(database, "user_budget_reservations", "status = 'settled'").await,
        1
    );
}

async fn generated_ids(fixture: &Fixture) {
    let database = &fixture.database;
    let service = PublicationService::new(database.clone());
    let mut claims = Vec::new();
    for _ in 0..8 {
        claims.push(claim(fixture).await);
    }
    let mut tasks = tokio::task::JoinSet::new();
    for (index, pending_claim) in claims.into_iter().enumerate() {
        let service = service.clone();
        let proxy_request_id = format!("concurrency-generated-{index}");
        tasks.spawn(async move {
            service
                .publish(
                    pending_claim,
                    PublicationInput::new(proxy_request_id, "openai", "openai", false, 1),
                )
                .await
        });
    }
    let mut request_ids = BTreeSet::new();
    let mut attempt_ids = BTreeSet::new();
    let mut reservation_ids = BTreeSet::new();
    while let Some(result) = tasks.join_next().await {
        let outcome = result
            .expect("publication task joins")
            .expect("concurrent publication succeeds");
        let PublicationOutcome::Published(published) = outcome else {
            panic!("every distinct proxy request should publish");
        };
        assert!(request_ids.insert(published.identity.db_request_id));
        assert!(attempt_ids.insert(published.identity.attempt_id));
        assert!(reservation_ids.insert(published.identity.reservation_id));
        published
            .claim
            .release_active_claim()
            .expect("active count releases");
        published
            .claim
            .release_quota_reservation()
            .expect("quota reservation releases");
    }
    assert_eq!(request_ids.len(), 8, "request ids are unique");
    assert_eq!(attempt_ids.len(), 8, "attempt ids are unique");
    assert_eq!(reservation_ids.len(), 8, "reservation ids are unique");
    let counts: (i64, i64, i64, i64, i64) = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT (SELECT COUNT(*) FROM requests), \
                        (SELECT COUNT(DISTINCT id) FROM requests), \
                        (SELECT COUNT(DISTINCT id) FROM request_attempts), \
                        (SELECT COUNT(DISTINCT id) FROM reservations), \
                        (SELECT COUNT(DISTINCT proxy_request_id) FROM requests)",
                sql::params![],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
        })
        .await
        .expect("generated id counts read");
    assert_eq!(counts, (8, 8, 8, 8, 8));
}

async fn concurrent_duplicate_publication(fixture: &Fixture) {
    let database = &fixture.database;
    struct ReleaseBarrier(Option<Arc<Barrier>>);
    impl Drop for ReleaseBarrier {
        fn drop(&mut self) {
            if let Some(barrier) = self.0.take() {
                barrier.wait();
            }
        }
    }
    // Publication transactions serialize on the singleton `policy_state` row
    // lock before RequestInsert. Park the winner at RequestInsert, start the
    // loser, and release the winner only once the loser is observably waiting
    // on that lock. The loser has already passed the absent-row probe, so
    // after the winner commits the loser collides on the request unique key
    // and exercises the bounded replay path.
    let barrier = Arc::new(Barrier::new(2));
    let winner_entered = Arc::new(AtomicBool::new(false));
    let winner_service = PublicationService::new(database.clone()).with_fault_injector(
        PublicationFaultInjector::block_once_at(
            PublicationStage::RequestInsert,
            Arc::clone(&barrier),
            Arc::clone(&winner_entered),
        ),
    );
    let loser_service = PublicationService::new(database.clone());
    let winner_claim = claim(fixture).await;
    let loser_claim = claim(fixture).await;
    let winner = tokio::spawn(async move {
        winner_service
            .publish(
                winner_claim,
                PublicationInput::new("concurrency-duplicate", "openai", "openai", false, 1),
            )
            .await
    });
    timeout(BOUNDED_WAIT, async {
        while !winner_entered.load(Ordering::Acquire) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("winning publication reaches the RequestInsert barrier");
    let mut release_guard = ReleaseBarrier(Some(Arc::clone(&barrier)));
    let loser = tokio::spawn(async move {
        loser_service
            .publish(
                loser_claim,
                PublicationInput::new("concurrency-duplicate", "openai", "openai", false, 1),
            )
            .await
    });
    timeout(BOUNDED_WAIT, async {
        loop {
            let blocked: i64 = database
                .sql_call(|connection| {
                    connection.query_row(
                        "SELECT COUNT(*) FROM pg_stat_activity \
                         WHERE datname = current_database() \
                           AND pid <> pg_backend_pid() \
                           AND state = 'active' \
                           AND wait_event_type = 'Lock' \
                           AND query ILIKE '%FROM policy_state%'",
                        sql::params![],
                        |row| row.get(0),
                    )
                })
                .await
                .expect("loser publication lock wait is observable");
            if blocked >= 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("losing publication passes the absent-row probe and waits on policy_state");
    let release_barrier = Arc::clone(&barrier);
    tokio::task::spawn_blocking(move || release_barrier.wait())
        .await
        .expect("winner barrier release thread joins");
    release_guard.0 = None;

    let winner = timeout(BOUNDED_WAIT, winner)
        .await
        .expect("winning duplicate publication task finishes")
        .expect("winning duplicate publication task joins");
    let loser = timeout(BOUNDED_WAIT, loser)
        .await
        .expect("losing duplicate publication task finishes")
        .expect("losing duplicate publication task joins");
    let mut published = None;
    let mut already = None;
    for result in [winner, loser] {
        match result {
            Ok(PublicationOutcome::Published(attempt)) => {
                assert!(
                    published.is_none(),
                    "only one publication creates the request"
                );
                published = Some(*attempt);
            }
            Ok(PublicationOutcome::AlreadyPublished(identity)) => {
                assert!(
                    already.is_none(),
                    "only one duplicate resolves idempotently"
                );
                already = Some(*identity);
            }
            other => panic!("unexpected concurrent duplicate publication result: {other:?}"),
        }
    }
    let published = published.expect("one concurrent duplicate publication creates the request");
    let already = already.expect("the losing concurrent publication resolves idempotently");
    assert_eq!(
        already, published.identity,
        "the idempotent outcome names the winning request identity"
    );
    assert_eq!(count_rows(database, "requests").await, 1);
    assert_eq!(count_rows(database, "request_attempts").await, 1);
    assert_eq!(count_rows(database, "reservations").await, 1);
    assert_eq!(count_rows(database, "routing_decisions").await, 1);
    published
        .claim
        .release_active_claim()
        .expect("published claim active count releases");
    published
        .claim
        .release_quota_reservation()
        .expect("published claim quota reservation releases");
    assert_eq!(
        fixture.router.active_request_count("concurrency-account"),
        0
    );
}

async fn checked_locking_primitives(fixture: &Fixture) {
    let requests = RequestRepository::new(&fixture.database);
    let request_id = requests
        .create_pending(
            1,
            "model-a".to_owned(),
            "openai".to_owned(),
            "provider-a".to_owned(),
            "checked-lock-witness-row".to_owned(),
            false,
        )
        .await
        .expect("checked unique-constraint request insert succeeds");

    assert!(
        requests
            .complete(request_id, "completed".to_owned(), 0, 0, 0)
            .await
            .expect("checked row-lock request completion succeeds"),
        "pending request transitions once"
    );

    let revision = tariff::set_path(
        &fixture.database,
        TariffPrice {
            provider_id: "provider-a".to_owned(),
            model_id: "model-a".to_owned(),
            input_price: 1,
            output_price: 1,
            cache_read_price: 0,
            cache_write_price: 0,
            free: false,
        },
        "concurrency-admin",
    )
    .await
    .expect("checked optimistic tariff revision advances");
    assert!(revision > 0);

    let value = fixture
        .database
        .sql_transaction_by_name("coordination.login_allowed", |connection| {
            connection.query_row("SELECT 1", sql::params![], |row| row.get::<_, i64>(0))
        })
        .await
        .expect("checked serializable transaction succeeds");
    assert_eq!(value, 1);
}

async fn transaction_cancellation(fixture: &Fixture) {
    let database = Database::open(DatabaseConfig {
        backend: DatabaseBackend::Postgres,
        url_env: Some(fixture.url_env.clone()),
        pool_max_connections: 1,
        ..DatabaseConfig::default()
    })
    .await
    .expect("single-connection PostgreSQL pool opens");
    let barrier = Arc::new(Barrier::new(2));
    let (entered_tx, entered_rx) = tokio::sync::oneshot::channel::<String>();
    let operation_barrier = Arc::clone(&barrier);
    let operation = move |connection: &mut sql::Connection<'_>| -> Result<(), sql::Error> {
        let xid: String =
            connection.query_row("SELECT pg_current_xact_id()::text", sql::params![], |row| {
                row.get(0)
            })?;
        let _ = entered_tx.send(xid);
        let _ = operation_barrier.wait();
        Ok(())
    };
    let task_database = database.clone();
    let task = tokio::spawn(async move {
        task_database
            .sql_transaction_by_name("coordination.login_allowed", operation)
            .await
    });
    let xid = timeout(BOUNDED_WAIT, entered_rx)
        .await
        .expect("transaction operation reaches its barrier")
        .expect("transaction operation reports its xid");
    assert!(!xid.is_empty(), "transaction operation assigned an xid");
    // Dropping the future cancels the async transaction enforcer while the
    // blocking closure is still parked inside its operation.
    task.abort();
    assert!(
        task.await
            .expect_err("cancelled transaction task joins")
            .is_cancelled()
    );

    let early_database = database.clone();
    let mut early = Box::pin(early_database.sql_call(|connection| {
        connection.query_row(
            "SELECT pg_current_xact_id_if_assigned() IS NOT NULL",
            sql::params![],
            |row| row.get::<_, bool>(0),
        )
    }));
    let early_result = timeout(Duration::from_millis(500), early.as_mut()).await;
    // Always release the blocked operation so its blocking thread finishes,
    // whether or not the buggy pool reused the lease early.
    let release = tokio::task::spawn_blocking(move || barrier.wait());
    release.await.expect("barrier release joins");
    match early_result {
        Err(_) => {
            // Expected: the lease stayed with the blocked transaction.
            drop(early);
        }
        Ok(Ok(in_transaction)) => panic!(
            "a pooled operation observed the cancelled transaction: in_transaction={in_transaction}"
        ),
        Ok(Err(error)) => panic!("second pooled operation failed unexpectedly: {error}"),
    }

    let in_transaction = timeout(
        BOUNDED_WAIT,
        database.sql_call(|connection| {
            connection.query_row(
                "SELECT pg_current_xact_id_if_assigned() IS NOT NULL",
                sql::params![],
                |row| row.get::<_, bool>(0),
            )
        }),
    )
    .await
    .expect("post-cancellation operation is admitted")
    .expect("post-cancellation operation succeeds");
    assert!(
        !in_transaction,
        "cancelled transaction did not roll back before the connection was reused"
    );
    database
        .close()
        .await
        .expect("single-connection PostgreSQL pool closes");
}
