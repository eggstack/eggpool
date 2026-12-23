//! M003 capacity caps, bounded queue, overflow, and process ownership.
//!
//! These tests drive the real router with an immutable policy snapshot. A
//! capacity acquisition is synchronous with the claim, so a refused request
//! leaves no claim, a queued request holds no claim, and a bounded wait either
//! grants the admitted candidate or overflows to the next eligible one.

use std::collections::BTreeSet;
use std::sync::Arc;

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    db::{
        Account, Database, DatabaseConfig, MigrationRunner,
        routing_policy::{CapacityKey, CapacityPolicy, ExposureMode, RoutingPolicyRows},
        sql,
    },
    health::HealthManager,
    quota::{AccountQuota, QuotaEstimator},
    routing::{
        CapacityAcquire, CapacityKeyMetrics, CapacityRegistry, CapacityWaitOutcome,
        CapacityWaitResolution, EligibilityPolicy, FairnessMode, FairnessScope, LocalQuotaMode,
        RoutingRequestFacts, RoutingRouter, SelectionClaim, SelectionOutcome,
    },
    routing_policy::{CapacityPermitPolicy, RoutingPolicySnapshot},
    runtime_lifecycle::ProcessRuntime,
};

fn provider_key(provider_id: &str) -> CapacityKey {
    CapacityKey::Provider(provider_id.into())
}

fn provider_model_key(provider_id: &str, model_id: &str) -> CapacityKey {
    CapacityKey::ProviderModel {
        provider_id: provider_id.into(),
        model_id: model_id.into(),
    }
}

fn account_key(account_name: &str) -> CapacityKey {
    CapacityKey::Account(account_name.into())
}

fn snapshot(
    entries: impl IntoIterator<Item = (CapacityKey, i64, i64, i64, bool)>,
) -> Arc<RoutingPolicySnapshot> {
    let mut rows = RoutingPolicyRows {
        revision: 2,
        exposure_mode: ExposureMode::Consolidated,
        ..RoutingPolicyRows::default()
    };
    for (key, max_concurrent, queue_depth, wait_budget_ms, enabled) in entries {
        rows.capacity.insert(
            key,
            CapacityPolicy {
                max_concurrent,
                queue_depth,
                wait_budget_ms,
                enabled,
                updated_by: Some("admin-1".into()),
                updated_at: "2026-01-01T00:00:00Z".into(),
            },
        );
    }
    Arc::new(RoutingPolicySnapshot::from_rows(rows))
}

struct Fixture {
    router: RoutingRouter,
    registry: CapacityRegistry,
    estimator: QuotaEstimator,
}

fn fixture(providers: &[(&str, u32, &[&str])]) -> Fixture {
    let mut config = Config::default();
    let mut durable = Vec::new();
    let mut next_id = 1_i64;
    for (provider_id, priority, accounts) in providers {
        let mut provider = ProviderConfig {
            id: (*provider_id).into(),
            base_url: format!("https://{provider_id}.invalid/v1"),
            protocols: vec!["openai".into()],
            auth: ProviderAuthConfig {
                mode: "none".into(),
                ..Default::default()
            },
            routing_priority: *priority,
            ..Default::default()
        };
        for account_name in *accounts {
            provider.accounts.push(AccountConfig {
                name: (*account_name).into(),
                ..Default::default()
            });
            durable.push(Account {
                id: next_id,
                name: (*account_name).into(),
                api_key_env: String::new(),
                enabled: true,
                weight: 1.0,
                provider_id: (*provider_id).into(),
            });
            next_id += 1;
        }
        config.providers.insert((*provider_id).into(), provider);
    }
    config.validate().expect("fixture config validates");
    let account_registry =
        AccountRegistry::from_config(&config, &durable, &CredentialStore::default())
            .expect("account registry builds");
    let mut catalog = ModelCatalogCache::default();
    let mut quotas = Vec::new();
    for account in &durable {
        catalog.set_account_provider(&account.name, &account.provider_id);
        quotas.push(AccountQuota::new(&account.name));
        let models = ["model-a", "model-b"].map(|model_id| {
            let mut model = ModelInput::new(model_id);
            model.protocol = Some("openai".into());
            model.protocol_source = Some("fixture".into());
            model.resolution_status = ProtocolResolutionStatus::Resolved;
            model
        });
        catalog
            .update_from_account(&account.name, &account.provider_id, &models, true, true)
            .expect("catalog account updates");
    }
    let estimator = QuotaEstimator::new(quotas);
    let health = HealthManager::new();
    for identity in account_registry.all() {
        health.register_account(identity.account_id, &identity.account_name);
    }
    let registry = CapacityRegistry::new();
    let router = RoutingRouter::new(
        account_registry,
        catalog,
        estimator.clone(),
        Some(health),
        EligibilityPolicy {
            fairness_mode: FairnessMode::RoundRobin,
            fairness_scope: FairnessScope::ProviderModelProtocol,
            local_quota_mode: LocalQuotaMode::ScoreOnly,
            ..Default::default()
        },
    )
    .with_capacity_registry(registry.clone());
    Fixture {
        router,
        registry,
        estimator,
    }
}

fn facts(model: &str, policy: Option<Arc<RoutingPolicySnapshot>>) -> RoutingRequestFacts {
    let mut facts = RoutingRequestFacts::new(model);
    facts.requested_protocol = Some("openai".into());
    facts.projected_tokens = 100;
    facts.now = 1_700_000_000;
    facts.routing_policy = policy;
    facts
}

async fn claim(router: &RoutingRouter, facts: &RoutingRequestFacts) -> SelectionClaim {
    match router
        .select_and_claim_outcome(facts, &BTreeSet::new())
        .await
        .expect("selection succeeds")
    {
        SelectionOutcome::Claimed(claim) => claim,
        other => panic!("expected a claim, got {other:?}"),
    }
}

fn key_metrics(registry: &CapacityRegistry, key: &CapacityKey) -> CapacityKeyMetrics {
    registry
        .metrics()
        .into_iter()
        .find(|metrics| metrics.key == *key)
        .expect("key metrics exist")
}

fn pending_requests(estimator: &QuotaEstimator, accounts: &[&str]) -> i64 {
    let names = accounts
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    estimator
        .snapshot(&names)
        .values()
        .map(|row| row.pending_requests)
        .sum()
}

#[tokio::test(flavor = "current_thread")]
async fn provider_cap_is_never_exceeded_and_reports_the_observed_maximum() {
    let fixture = fixture(&[("provider-a", 0, &["account-a", "account-b"])]);
    let policy = snapshot([(provider_key("provider-a"), 2, 1, 500, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    let second = claim(&fixture.router, &facts).await;
    assert_ne!(first.account_name(), second.account_name());
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        2
    );
    let metrics = key_metrics(&fixture.registry, &provider_key("provider-a"));
    assert_eq!(metrics.max_observed, 2);
    assert_eq!(metrics.overflow_count, 0);

    let fairness_before = fixture.router.fairness_key_count();
    let wait = match fixture
        .router
        .select_and_claim_outcome(&facts, &BTreeSet::new())
        .await
        .expect("selection outcome")
    {
        SelectionOutcome::Queued(wait) => wait,
        other => panic!("a third request must wait: {other:?}"),
    };
    assert_eq!(wait.blocked_key(), &provider_key("provider-a"));
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        2
    );
    assert_eq!(
        fixture.router.fairness_key_count(),
        fairness_before,
        "a queued request commits no fairness position"
    );
    assert_eq!(
        pending_requests(&fixture.estimator, &["account-a", "account-b"]),
        2,
        "a queued request publishes no pending claim"
    );

    first.rollback_claim().expect("release first claim");
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        2,
        "the promoted waiter reserves the released permit"
    );
    let granted = match fixture
        .router
        .resolve_capacity_wait(&facts, wait)
        .await
        .expect("wait resolves")
    {
        CapacityWaitResolution::Claimed(claim) => *claim,
        CapacityWaitResolution::Excluded { account_name } => {
            panic!("the promoted waiter is excluded instead of claimed: {account_name}")
        }
    };
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        2
    );
    assert_eq!(
        key_metrics(&fixture.registry, &provider_key("provider-a")).max_observed,
        2
    );

    second.rollback_claim().expect("release second claim");
    granted.rollback_claim().expect("release granted claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(fixture.router.active_request_count("account-b"), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn provider_model_cap_is_independent_of_provider_cap() {
    let fixture = fixture(&[("provider-a", 0, &["account-a"])]);
    let policy = snapshot([
        (provider_key("provider-a"), 2, 2, 500, true),
        (provider_model_key("provider-a", "model-a"), 1, 2, 500, true),
    ]);
    let model_a = facts("model-a", Some(Arc::clone(&policy)));
    let model_b = facts("model-b", Some(policy));

    let first = claim(&fixture.router, &model_a).await;
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(
        fixture
            .registry
            .active_count(&provider_model_key("provider-a", "model-a")),
        1
    );

    let wait = match fixture
        .router
        .select_and_claim_outcome(&model_a, &BTreeSet::new())
        .await
        .expect("selection outcome")
    {
        SelectionOutcome::Queued(wait) => wait,
        other => panic!("the provider-model cap must queue model-a: {other:?}"),
    };
    assert_eq!(
        wait.blocked_key(),
        &provider_model_key("provider-a", "model-a")
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1,
        "the blocked attempt increments no provider key"
    );

    let other_model = claim(&fixture.router, &model_b).await;
    assert_eq!(other_model.canonical_model_id(), "model-b");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        2,
        "model-b consumes the provider ceiling independently"
    );
    assert_eq!(
        fixture
            .registry
            .active_count(&provider_model_key("provider-a", "model-a")),
        1
    );
    assert_eq!(
        fixture.registry.metrics().len(),
        2,
        "only configured keys get registry state; model-b has no provider-model cap"
    );

    wait.cancel();
    first.rollback_claim().expect("release model-a claim");
    other_model.rollback_claim().expect("release model-b claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(
        fixture
            .registry
            .active_count(&provider_model_key("provider-a", "model-a")),
        0
    );
}

#[tokio::test(flavor = "current_thread")]
async fn account_cap_applies_across_models() {
    let fixture = fixture(&[("provider-a", 0, &["account-a", "account-b"])]);
    let policy = snapshot([
        (account_key("account-a"), 1, 1, 500, true),
        (account_key("account-b"), 1, 1, 500, true),
    ]);
    let model_a = facts("model-a", Some(Arc::clone(&policy)));
    let model_b = facts("model-b", Some(policy));

    let first = claim(&fixture.router, &model_a).await;
    assert_eq!(first.account_name(), "account-a");
    let second = claim(&fixture.router, &model_b).await;
    assert_eq!(
        second.account_name(),
        "account-b",
        "account-a's cap holds across models, so model-b selects account-b"
    );
    assert_eq!(fixture.registry.active_count(&account_key("account-a")), 1);
    assert_eq!(fixture.registry.active_count(&account_key("account-b")), 1);

    let fairness_before = fixture.router.fairness_key_count();
    let wait = match fixture
        .router
        .select_and_claim_outcome(&model_a, &BTreeSet::new())
        .await
        .expect("selection outcome")
    {
        SelectionOutcome::Queued(wait) => wait,
        other => panic!("both capped accounts must queue: {other:?}"),
    };
    assert!(matches!(wait.blocked_key(), CapacityKey::Account(_)));
    assert_eq!(fixture.registry.active_count(&account_key("account-a")), 1);
    assert_eq!(fixture.registry.active_count(&account_key("account-b")), 1);
    assert_eq!(
        fixture.registry.queued_count(&account_key("account-a"))
            + fixture.registry.queued_count(&account_key("account-b")),
        1,
        "only the retained waiter remains queued"
    );
    assert_eq!(fixture.router.fairness_key_count(), fairness_before);
    assert_eq!(
        pending_requests(&fixture.estimator, &["account-a", "account-b"]),
        2
    );

    wait.cancel();
    first.rollback_claim().expect("release first claim");
    second.rollback_claim().expect("release second claim");
    assert_eq!(fixture.registry.active_count(&account_key("account-a")), 0);
    assert_eq!(fixture.registry.active_count(&account_key("account-b")), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn capacity_refusal_leaves_no_claim() {
    let fixture = fixture(&[("provider-a", 0, &["account-a"])]);
    let policy = snapshot([(provider_key("provider-a"), 1, 0, 500, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );
    let fairness_before = fixture.router.fairness_key_count();
    let outcome = fixture
        .router
        .select_and_claim_outcome(&facts, &BTreeSet::new())
        .await
        .expect("selection outcome");
    assert!(
        matches!(outcome, SelectionOutcome::NoCandidate),
        "a zero queue depth refuses immediately: {outcome:?}"
    );
    let metrics = key_metrics(&fixture.registry, &provider_key("provider-a"));
    assert_eq!(metrics.overflow_count, 1);
    assert_eq!(metrics.wait_count(), 0);
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(fixture.router.active_request_count("account-a"), 1);
    assert_eq!(fixture.router.fairness_key_count(), fairness_before);

    first.rollback_claim().expect("release claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn zero_wait_budget_overflows_and_reselects_a_lower_priority_tier() {
    let fixture = fixture(&[
        ("provider-a", 10, &["account-a"]),
        ("provider-b", 0, &["account-b"]),
    ]);
    let policy = snapshot([(provider_key("provider-a"), 1, 4, 0, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    assert_eq!(first.account_name(), "account-a");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );

    let next = claim(&fixture.router, &facts).await;
    assert_eq!(
        next.account_name(),
        "account-b",
        "a zero wait budget overflows the capped tier and descends"
    );
    assert!(
        next.selection_snapshot()
            .exclusions
            .iter()
            .any(|exclusion| {
                exclusion.account_name == "account-a"
                    && exclusion.reason_code == "capacity_exhausted"
            }),
        "the accepted trace keeps the bounded overflow reason: {:?}",
        next.selection_snapshot().exclusions
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(
        key_metrics(&fixture.registry, &provider_key("provider-a")).overflow_count,
        1
    );

    first.rollback_claim().expect("release first claim");
    next.rollback_claim().expect("release second claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
}

#[tokio::test(flavor = "current_thread")]
async fn full_queue_overflows_to_lower_tier_while_the_waiter_stays_queued() {
    let fixture = fixture(&[
        ("provider-a", 10, &["account-a"]),
        ("provider-b", 0, &["account-b"]),
    ]);
    let policy = snapshot([(provider_key("provider-a"), 1, 1, 5_000, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    assert_eq!(first.account_name(), "account-a");
    let wait = match fixture
        .router
        .select_and_claim_outcome(&facts, &BTreeSet::new())
        .await
        .expect("selection outcome")
    {
        SelectionOutcome::Queued(wait) => wait,
        other => panic!("the bounded queue admits one waiter: {other:?}"),
    };
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        1
    );

    let overflowed = claim(&fixture.router, &facts).await;
    assert_eq!(
        overflowed.account_name(),
        "account-b",
        "a full queue overflows immediately to the lower tier"
    );
    assert!(
        overflowed
            .selection_snapshot()
            .exclusions
            .iter()
            .any(|exclusion| {
                exclusion.account_name == "account-a"
                    && exclusion.reason_code == "capacity_queue_full"
            }),
        "the accepted trace names the full queue: {:?}",
        overflowed.selection_snapshot().exclusions
    );
    let metrics = key_metrics(&fixture.registry, &provider_key("provider-a"));
    assert_eq!(metrics.overflow_count, 1);
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );

    first.rollback_claim().expect("release first claim");
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1,
        "the original waiter is promoted under the cap it admitted with"
    );
    let granted = match fixture
        .router
        .resolve_capacity_wait(&facts, wait)
        .await
        .expect("wait resolves")
    {
        CapacityWaitResolution::Claimed(claim) => *claim,
        CapacityWaitResolution::Excluded { account_name } => {
            panic!("the queued waiter should claim, not exclude {account_name}")
        }
    };
    assert_eq!(granted.account_name(), "account-a");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(
        key_metrics(&fixture.registry, &provider_key("provider-a")).max_observed,
        1
    );

    overflowed.rollback_claim().expect("release overflow claim");
    granted.rollback_claim().expect("release granted claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
}

#[tokio::test(flavor = "current_thread")]
async fn wait_expiry_excludes_the_blocked_account_and_reselects_lower_tier() {
    let fixture = fixture(&[
        ("provider-a", 10, &["account-a"]),
        ("provider-b", 0, &["account-b"]),
    ]);
    let policy = snapshot([(provider_key("provider-a"), 1, 1, 1, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    assert_eq!(first.account_name(), "account-a");
    let wait = match fixture
        .router
        .select_and_claim_outcome(&facts, &BTreeSet::new())
        .await
        .expect("selection outcome")
    {
        SelectionOutcome::Queued(wait) => wait,
        other => panic!("the capped candidate must queue: {other:?}"),
    };
    assert_eq!(wait.wait_budget_ms(), 1);
    assert_eq!(wait.blocked_key(), &provider_key("provider-a"));

    let resolution = fixture
        .router
        .resolve_capacity_wait(&facts, wait)
        .await
        .expect("wait resolves");
    let excluded_name = match resolution {
        CapacityWaitResolution::Excluded { account_name } => account_name,
        CapacityWaitResolution::Claimed(claim) => {
            panic!(
                "no release happened, so the wait must expire: {}",
                claim.account_name()
            )
        }
    };
    assert_eq!(excluded_name, "account-a");
    let metrics = key_metrics(&fixture.registry, &provider_key("provider-a"));
    assert_eq!(metrics.overflow_count, 1);
    assert_eq!(metrics.wait_count(), 1);
    assert_eq!(metrics.active, 1);
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        0
    );

    let mut excluded = BTreeSet::new();
    excluded.insert(excluded_name);
    let reselected = match fixture
        .router
        .select_and_claim_outcome(&facts, &excluded)
        .await
        .expect("reselect succeeds")
    {
        SelectionOutcome::Claimed(claim) => claim,
        other => panic!("the lower priority tier is eligible: {other:?}"),
    };
    assert_eq!(reselected.account_name(), "account-b");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );

    first.rollback_claim().expect("release first claim");
    reselected
        .rollback_claim()
        .expect("release reselected claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
}

#[tokio::test(flavor = "current_thread")]
async fn cancelled_waiter_leaves_no_waiter_and_no_permit() {
    let fixture = fixture(&[("provider-a", 0, &["account-a", "account-b"])]);
    let policy = snapshot([(provider_key("provider-a"), 1, 2, 500, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    let fairness_before = fixture.router.fairness_key_count();
    let pending_before = pending_requests(&fixture.estimator, &["account-a", "account-b"]);
    let wait = match fixture
        .router
        .select_and_claim_outcome(&facts, &BTreeSet::new())
        .await
        .expect("selection outcome")
    {
        SelectionOutcome::Queued(wait) => wait,
        other => panic!("the capped candidate must queue: {other:?}"),
    };
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        1
    );

    wait.cancel();
    assert_eq!(
        fixture.registry.queued_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        1
    );
    assert_eq!(fixture.router.fairness_key_count(), fairness_before);
    assert_eq!(
        pending_requests(&fixture.estimator, &["account-a", "account-b"]),
        pending_before
    );

    first.rollback_claim().expect("release claim");
    assert_eq!(
        fixture.registry.active_count(&provider_key("provider-a")),
        0
    );
    assert_eq!(fixture.router.active_request_count("account-a"), 0);
    assert_eq!(fixture.router.active_request_count("account-b"), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn empty_capacity_policy_matches_the_baseline_decisions() {
    let plain = fixture(&[("provider-a", 0, &["account-a", "account-b"])]);
    let with_empty_policy = fixture(&[("provider-a", 0, &["account-a", "account-b"])]);
    let plain_facts = facts("model-a", None);
    let empty_facts = facts("model-a", Some(snapshot([])));

    let plain_first = claim(&plain.router, &plain_facts).await;
    let policy_first = claim(&with_empty_policy.router, &empty_facts).await;
    assert_eq!(plain_first.account_name(), policy_first.account_name());
    let plain_second = claim(&plain.router, &plain_facts).await;
    let policy_second = claim(&with_empty_policy.router, &empty_facts).await;
    assert_eq!(plain_second.account_name(), policy_second.account_name());
    assert!(
        with_empty_policy.registry.metrics().is_empty(),
        "an absent capacity row creates no registry key"
    );
    assert!(
        !policy_first
            .selection_snapshot()
            .exclusions
            .iter()
            .any(|exclusion| exclusion.reason_code.starts_with("capacity_"))
    );

    plain_first.rollback_claim().expect("release plain first");
    plain_second.rollback_claim().expect("release plain second");
    policy_first.rollback_claim().expect("release policy first");
    policy_second
        .rollback_claim()
        .expect("release policy second");
}

#[tokio::test(flavor = "current_thread")]
async fn process_owned_registry_shares_waiters_across_generation_handles() {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database opens");
    let process = ProcessRuntime::new(database.clone()).expect("process runtime builds");
    let first_generation = process.capacity_registry();
    let second_generation = process.capacity_registry();
    let permits = [CapacityPermitPolicy {
        key: provider_key("provider-a"),
        max_concurrent: 1,
        queue_depth: 1,
        wait_budget_ms: 500,
    }];
    let held = match first_generation.acquire("account-a", &permits) {
        CapacityAcquire::Acquired(lease) => lease,
        other => panic!("first generation acquires: {other:?}"),
    };
    let wait = match first_generation.acquire("account-a", &permits) {
        CapacityAcquire::Queued(wait) => wait,
        other => panic!("a waiter queues in the process-owned registry: {other:?}"),
    };
    assert_eq!(
        second_generation.queued_count(&provider_key("provider-a")),
        1,
        "a second generation handle observes the same registry state"
    );

    held.release();
    assert_eq!(
        second_generation.active_count(&provider_key("provider-a")),
        1,
        "the waiter drains under the cap it admitted with"
    );
    assert_eq!(
        second_generation.queued_count(&provider_key("provider-a")),
        0
    );
    let lease = match wait.wait().await {
        CapacityWaitOutcome::Granted(lease) => lease,
        CapacityWaitOutcome::TimedOut => panic!("the shared waiter is granted"),
    };
    assert_eq!(lease.keys(), &[provider_key("provider-a")]);
    lease.release();
    assert_eq!(
        second_generation.active_count(&provider_key("provider-a")),
        0
    );
    drop(process);
    database.close().await.expect("database closes");
}

#[tokio::test(flavor = "current_thread")]
async fn single_mode_capacity_claim_runs_without_shared_coordination_tables() {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("SQLite migrations apply");
    let coordination_tables = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'table' AND name LIKE 'coordination_%'",
                sql::params![],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("SQLite schema is readable");
    assert_eq!(
        coordination_tables, 0,
        "single-mode SQLite has no shared coordination tables"
    );
    let fixture = fixture(&[("provider-a", 0, &["account-a"])]);
    let policy = snapshot([(account_key("account-a"), 1, 0, 0, true)]);
    let facts = facts("model-a", Some(policy));

    let first = claim(&fixture.router, &facts).await;
    assert_eq!(first.account_name(), "account-a");
    assert_eq!(
        fixture.registry.active_count(&account_key("account-a")),
        1,
        "the process-owned registry holds the permitted slot"
    );
    let outcome = fixture
        .router
        .select_and_claim_outcome(&facts, &BTreeSet::new())
        .await
        .expect("selection outcome");
    assert!(
        matches!(outcome, SelectionOutcome::NoCandidate),
        "the process-owned cap refuses a second request without coordination: {outcome:?}"
    );
    let metrics = key_metrics(&fixture.registry, &account_key("account-a"));
    assert_eq!(metrics.overflow_count, 1);
    assert_eq!(metrics.active, 1);
    assert_eq!(fixture.registry.active_count(&account_key("account-a")), 1);
    first.rollback_claim().expect("release claim");
    assert_eq!(fixture.registry.active_count(&account_key("account-a")), 0);
    let remaining_tables = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'table' AND name LIKE 'coordination_%'",
                sql::params![],
                |row| row.get::<_, i64>(0),
            )
        })
        .await
        .expect("SQLite schema stays readable");
    assert_eq!(
        remaining_tables, 0,
        "single-mode capacity claims execute no shared coordination SQL"
    );
    database.close().await.expect("database closes");
}
