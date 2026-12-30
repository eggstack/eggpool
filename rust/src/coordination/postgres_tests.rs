//! PostgreSQL coordination tests in a disposable schema.
//!
//! The parent test creates an isolated schema, spawns the child test process
//! with a scoped URL environment variable, and drops the schema afterwards.
//! Child assertions synchronize on observable database rows and bounded
//! timeouts; no test sleeps for a fixed duration to guess coordination state.

use std::{
    env,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

use super::*;
use crate::db::sql;
use crate::db::sql::OptionalExtension;
use crate::db::{Database, DatabaseConfig, DatabaseError, MigrationRunner};
use crate::quota::QuotaPolicy;

static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(1);

fn tls_connector() -> tokio_postgres_rustls::MakeRustlsConnect {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("TLS protocol versions are supported")
        .with_root_certificates(roots)
        .with_no_client_auth();
    tokio_postgres_rustls::MakeRustlsConnect::new(tls)
}

fn url_for_schema(base_url: &str, schema: &str) -> String {
    let (base, query) = base_url.split_once('?').unwrap_or((base_url, ""));
    let mut parameters = query
        .split('&')
        .filter(|parameter| {
            !parameter.is_empty() && !parameter.to_ascii_lowercase().starts_with("options=")
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    parameters.push(format!("options=-c%20search_path%3D{schema}%2Cpublic"));
    format!("{base}?{}", parameters.join("&"))
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_coordination_fixture_uses_a_disposable_schema() {
    let base_url = env::var("EGGPOOL_TEST_POSTGRES_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| panic!("EGGPOOL_TEST_POSTGRES_URL must be set and non-empty for PostgreSQL coordination tests"));
    let fixture_id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
    let unique = format!("{}_{}", std::process::id(), fixture_id);
    let schema = format!("eggpool_m007_test_{unique}");
    let url_env = format!("EGGPOOL_TEST_POSTGRES_URL_M007_{unique}");
    let admin_config = base_url
        .parse::<tokio_postgres::Config>()
        .expect("test PostgreSQL URL parses");
    let (admin, connection) = admin_config
        .connect(tls_connector())
        .await
        .expect("test PostgreSQL URL connects");
    let connection_task = tokio::spawn(async move {
        let _ = connection.await;
    });
    admin
        .batch_execute(&format!("CREATE SCHEMA \"{schema}\""))
        .await
        .expect("disposable PostgreSQL schema is created");

    let child_result = Command::new(env::current_exe().expect("test executable path"))
        .args([
            "--ignored",
            "--exact",
            "coordination::postgres_tests::postgres_coordination_child_checks",
            "--nocapture",
        ])
        .env("EGGPOOL_COORDINATION_TEST_URL_ENV", &url_env)
        .env(&url_env, url_for_schema(&base_url, &schema))
        .output();
    let cleanup_result = admin
        .batch_execute(&format!("DROP SCHEMA \"{schema}\" CASCADE"))
        .await;
    drop(admin);
    connection_task.abort();
    cleanup_result.expect("disposable PostgreSQL schema is dropped");

    let output = child_result.expect("PostgreSQL coordination child process runs");
    assert!(
        output.status.success(),
        "child test failed; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[test]
fn postgres_coordination_child_checks() {
    let url_env = env::var("EGGPOOL_COORDINATION_TEST_URL_ENV")
        .unwrap_or_else(|_| panic!("EGGPOOL_COORDINATION_TEST_URL_ENV is required for this EGGPOOL_TEST_POSTGRES_URL subprocess helper"));
    if !env::var(&url_env).is_ok_and(|url| !url.trim().is_empty()) {
        panic!(
            "{url_env} must be set and non-empty for the EGGPOOL_TEST_POSTGRES_URL subprocess helper"
        );
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("PostgreSQL test runtime builds");
    runtime.block_on(async move {
        let database = Database::open(DatabaseConfig {
            backend: crate::config::DatabaseBackend::Postgres,
            url_env: Some(url_env),
            pool_max_connections: 8,
            ..Default::default()
        })
        .await
        .expect("disposable PostgreSQL schema opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("PostgreSQL migrations apply");
        capacity_permits_are_exact(&database).await;
        capacity_permits_expire_in_database_time(&database).await;
        capacity_permits_join_the_node_lease(&database).await;
        capacity_permits_fence_stale_epochs(&database).await;
        capacity_permits_renew_and_fail_closed(&database).await;
        capacity_permits_cleanup_is_bounded(&database).await;
        capacity_admission_prelocks_the_node_key(&database).await;
        token_rate_publication_concurrency_is_bounded(&database).await;
        capacity_permit_inputs_are_rejected(&database).await;
        capacity_permits_do_not_collide_with_quota(&database).await;
        visibility_revisions_are_shared(&database).await;
        leader_lease_is_single_and_fenced(&database).await;
        flush_events_are_node_scoped(&database).await;
        durable_hard_quota_reservations_are_exact(&database).await;
        statement_cache_and_lazy_identity_use_the_pool_slot().await;
        node_lease_read_only_verification_and_shared_locks(&database).await;
        coordination_expiry_filters_and_prune_bounds(&database).await;
        fairness_certification_is_non_consuming(&database).await;
        scoped_fairness_locks_allow_independent_principals(&database).await;
        scoped_fairness_global_lock_only_binds_configured_limits(&database).await;
        scoped_fairness_gate_bounds_concurrent_new_principals(&database).await;
        scoped_raw_body_locks_allow_independent_principals(&database).await;
        scoped_raw_body_gate_bounds_new_principals(&database).await;
        scoped_coordination_cancellation_releases_locks(&database).await;
        scoped_throttle_held_keys_bound_only_their_subjects(&database).await;
        scoped_throttle_locks_allow_independent_keys(&database).await;
        scoped_throttle_concurrent_limits_are_exact(&database).await;
        scoped_throttle_registration_capacity_is_exact(&database).await;
        scoped_throttle_gate_blocks_new_keys_not_existing(&database).await;
        scoped_throttle_eviction_preserves_capacity_and_order(&database).await;
        scoped_throttle_clear_is_account_scoped_and_fenced(&database).await;
        advisory_lock_wait_is_bounded_and_recovers(&database).await;
        off_runtime_guard_drops_release_shared_state(&database).await;
        database.close().await.expect("PostgreSQL fixture closes");
    });
}

async fn capacity_admission_prelocks_the_node_key(database: &Database) {
    let url_env =
        env::var("EGGPOOL_COORDINATION_TEST_URL_ENV").expect("scoped URL environment name is set");
    let scoped_url = env::var(&url_env).expect("scoped PostgreSQL URL is set");
    let admin_config = scoped_url
        .parse::<tokio_postgres::Config>()
        .expect("scoped PostgreSQL URL parses");
    let (admin, connection) = admin_config
        .connect(tls_connector())
        .await
        .expect("node-lock blocker connects");
    let connection_task = tokio::spawn(async move {
        let _ = connection.await;
    });
    let node_id = "m024-capacity-prelock-node";
    crate::db::domains::coordination::renew_node_lease(database, node_id)
        .await
        .expect("capacity prelock node lease creates");
    let node_key = format!("eggpool:node:{node_id}");
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_lock(hashtextextended('{node_key}', 0))"
        ))
        .await
        .expect("test holds the node session lock");
    let keys = vec![crate::db::domains::coordination::CapacityAcquireKey {
        cap_kind: "provider".to_owned(),
        cap_key: "m024-prelock-provider".to_owned(),
        slots: 1,
        limit: 4,
    }];
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::acquire_capacity_permits(
            &database_for_task,
            node_id,
            &keys,
            60.0,
        )
        .await
    });
    let waiting_pid: i32 = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let rows = admin
                .query(
                    "SELECT pid FROM pg_locks WHERE locktype = 'advisory' AND NOT granted AND database = (SELECT oid FROM pg_database WHERE datname = current_database()) LIMIT 1",
                    &[],
                )
                .await
                .expect("pending advisory lock lookup succeeds");
            if let Some(row) = rows.first() {
                break row.get::<_, i32>(0);
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("capacity admission waits on the held node session lock");
    let query: String = admin
        .query_one(
            "SELECT query FROM pg_stat_activity WHERE pid = $1",
            &[&waiting_pid],
        )
        .await
        .expect("waiting backend query text is observable")
        .get(0);
    assert!(
        query.contains("pg_advisory_lock_shared("),
        "capacity admission must wait on the shared node session pre-lock before BEGIN (observed query: {query})"
    );
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_unlock(hashtextextended('{node_key}', 0))"
        ))
        .await
        .expect("test releases the node session lock");
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(10), pending)
        .await
        .expect("capacity admission completes after the node lock is released")
        .expect("capacity admission task completes")
        .expect("capacity admission succeeds after the lock is released")
        .expect("capacity permit is granted");
    assert_eq!(outcome.permits.len(), 1);
    crate::db::domains::coordination::release_capacity_permits(
        database,
        node_id,
        outcome.node_epoch,
        &[outcome.permits[0].permit_id],
    )
    .await
    .expect("capacity permit releases");
    let remaining: i64 = database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                crate::db::sql::params![],
                |row| row.get(0),
            )
        })
        .await
        .expect("advisory lock inventory");
    assert_eq!(
        remaining, 0,
        "capacity admission leaves no held advisory lock"
    );
    drop(admin);
    connection_task.abort();
}

async fn token_rate_publication_concurrency_is_bounded(database: &Database) {
    const NODE_ID: &str = "m024-token-rate-node";
    const USER_ID: &str = "m024-token-rate-user";
    const CALLERS: usize = 16;
    const LIMIT: u32 = 10;
    const TOKENS: i64 = 10;
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("token-rate test node lease creates");
    let started = std::time::Instant::now();
    let mut tasks = Vec::with_capacity(CALLERS);
    for _ in 0..CALLERS {
        let database = database.clone();
        tasks.push(tokio::spawn(async move {
            let transaction = database
                .begin_transaction()
                .await
                .expect("READ COMMITTED publication-style transaction begins");
            let decision = transaction
                .call(move |connection| {
                    crate::db::domains::coordination::consume_token_rate(
                        connection, NODE_ID, LIMIT, USER_ID, TOKENS, 32,
                    )
                })
                .await
                .expect("token-rate charge composes inside the transaction");
            transaction
                .commit()
                .await
                .expect("READ COMMITTED publication-style transaction commits");
            decision
        }));
    }
    let mut allowed = 0usize;
    let mut limited = 0usize;
    for task in tasks {
        match task.await.expect("token-rate task completes") {
            crate::request::TokenRateDecision::Allowed { .. } => allowed += 1,
            crate::request::TokenRateDecision::Limited {
                retry_after_seconds,
            } => {
                assert!(retry_after_seconds >= 1);
                limited += 1;
            }
        }
    }
    assert_eq!(allowed + limited, CALLERS);
    let elapsed_seconds = started.elapsed().as_secs_f64();
    let maximum_allowed = 1 + elapsed_seconds.ceil() as usize;
    assert!(
        allowed >= 1,
        "at least one concurrent token-rate charge is admitted"
    );
    assert!(
        allowed <= maximum_allowed,
        "token-rate allowance stays bounded: {allowed} admitted in {elapsed_seconds:.3}s (maximum {maximum_allowed})"
    );
    assert!(
        limited >= 1,
        "concurrent charges above capacity are limited"
    );
}

async fn two_nodes(database: &Database) -> (Arc<SharedCoordination>, Arc<SharedCoordination>) {
    let first = SharedCoordination::start(database.clone())
        .await
        .expect("first node starts");
    let second = SharedCoordination::start(database.clone())
        .await
        .expect("second node starts");
    assert_ne!(first.node_id(), second.node_id());
    (first, second)
}

fn capacity_permits(
    entries: &[(&str, &str, usize)],
) -> Vec<crate::routing_policy::CapacityPermitPolicy> {
    entries
        .iter()
        .map(
            |(kind, id, max_concurrent)| crate::routing_policy::CapacityPermitPolicy {
                key: match *kind {
                    "provider" => crate::routing_policy::CapacityKey::Provider((*id).to_owned()),
                    "provider_model" => {
                        let (provider_id, model_id) = id.split_once(':').expect("provider:model");
                        crate::routing_policy::CapacityKey::ProviderModel {
                            provider_id: provider_id.to_owned(),
                            model_id: model_id.to_owned(),
                        }
                    }
                    "account" => crate::routing_policy::CapacityKey::Account((*id).to_owned()),
                    _ => panic!("unknown capacity key kind"),
                },
                max_concurrent: *max_concurrent,
                queue_depth: 0,
                wait_budget_ms: 0,
            },
        )
        .collect()
}

async fn capacity_row_count(database: &Database, node_id: &str) -> i64 {
    let node_id = node_id.to_owned();
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM coordination_capacity_permits WHERE node_id = ?1 AND cap_kind IN ('provider', 'provider_model', 'account')",
                crate::db::sql::params![node_id],
                |row| row.get(0),
            )
        })
        .await
        .expect("capacity permit count")
}

async fn capacity_permit_expires_at(database: &Database, permit_id: i64) -> Option<f64> {
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT expires_at FROM coordination_capacity_permits WHERE permit_id = ?1",
                    crate::db::sql::params![permit_id],
                    |row| row.get(0),
                )
                .optional()
        })
        .await
        .expect("capacity permit expiry read")
}

async fn node_lease_epoch(database: &Database, node_id: &str) -> i64 {
    let node_id = node_id.to_owned();
    database
        .sql_call(move |connection| {
            connection.query_row(
                "SELECT fencing_epoch FROM coordination_leases WHERE lease_kind = 'node' AND lease_key = ?1",
                crate::db::sql::params![node_id],
                |row| row.get(0),
            )
        })
        .await
        .expect("node lease epoch read")
}

async fn capacity_permits_are_exact(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let permits = capacity_permits(&[("provider", "provider-a", 2), ("account", "acct-a", 1)]);
    let held = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("both caps fit");
    assert_eq!(held.inner.permits.len(), 2, "one permit per cap key");
    assert_eq!(held.inner.permits[0].cap_kind, "provider");
    assert_eq!(held.inner.permits[0].cap_key, "provider:provider-a");
    assert_eq!(held.inner.permits[1].cap_kind, "account");
    assert_eq!(held.inner.permits[1].cap_key, "account:acct-a");
    assert_eq!(
        held.node_epoch(),
        node_lease_epoch(database, first.node_id()).await
    );
    assert!(
        second
            .acquire_capacity_permits(&permits)
            .await
            .expect("capacity acquire")
            .is_none(),
        "a full cap refuses the whole set"
    );
    assert_eq!(
        capacity_row_count(database, second.node_id()).await,
        0,
        "a refused set inserts no permit for any key"
    );
    held.release_now().await;
    let replacement = second
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("a released slot is reusable");
    assert_eq!(replacement.inner.permits.len(), 2);
    replacement.release_now().await;
}

async fn capacity_permits_expire_in_database_time(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let permits = capacity_permits(&[("provider", "provider-expire", 1)]);
    let permit = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("first slot is admitted");
    assert!(
        second
            .acquire_capacity_permits(&permits)
            .await
            .expect("capacity acquire")
            .is_none()
    );
    let permit_id = permit.inner.permits[0].permit_id;
    crate::db::domains::coordination::expire_capacity_permit_fixture(database, permit_id)
        .await
        .expect("permit expiry fixture update");
    let replacement = second
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("an expired permit is reclaimable");
    permit.release_now().await;
    replacement.release_now().await;
}

async fn capacity_permits_join_the_node_lease(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let permits = capacity_permits(&[("provider", "provider-lease", 1)]);
    let held = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("first slot is admitted");
    assert!(
        second
            .acquire_capacity_permits(&permits)
            .await
            .expect("capacity acquire")
            .is_none()
    );
    let holder = first.node_id().to_owned();
    crate::db::domains::coordination::expire_node_lease_fixture(database, &holder)
        .await
        .expect("node lease expiry fixture");
    assert_eq!(
        capacity_row_count(database, &holder).await,
        1,
        "the dead node's permit row is still present"
    );
    let replacement = second
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("active usage excludes the expired node lease");
    assert_eq!(
        capacity_row_count(database, &holder).await,
        1,
        "the dead node's permit row waits for the bounded prune"
    );
    let removed = crate::db::domains::coordination::prune_expired(database)
        .await
        .expect("bounded prune");
    assert_eq!(
        removed, 1,
        "the bounded prune reclaims the dead node's permit"
    );
    assert_eq!(
        capacity_row_count(database, &holder).await,
        0,
        "the dead node's permit is reclaimed by prune"
    );
    assert_eq!(
        capacity_row_count(database, second.node_id()).await,
        1,
        "prune leaves the live permit"
    );
    held.release_now().await;
    replacement.release_now().await;
}

async fn capacity_permits_fence_stale_epochs(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let permits = capacity_permits(&[("provider", "provider-epoch", 1)]);
    let old_set = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("first slot is admitted");
    let old_epoch = old_set.node_epoch();
    let old_permit_id = old_set.inner.permits[0].permit_id;
    crate::db::domains::coordination::expire_node_lease_fixture(database, first.node_id())
        .await
        .expect("node lease expiry fixture");
    first
        .renew_node_lease()
        .await
        .expect("node lease renew bumps epoch");
    let new_epoch = node_lease_epoch(database, first.node_id()).await;
    assert!(new_epoch > old_epoch, "the node lease epoch advances");
    assert!(
        capacity_permit_expires_at(database, old_permit_id)
            .await
            .is_none(),
        "the epoch bump removes the prior-epoch permit"
    );
    assert!(
        matches!(
            crate::db::domains::coordination::renew_capacity_permits(
                database,
                first.node_id(),
                old_epoch,
                &[old_permit_id],
                30.0,
            )
            .await,
            Err(crate::db::domains::coordination::CoordinationStoreError::LeaseLost)
        ),
        "a stale epoch renewal changes zero rows and fails closed"
    );
    let new_set = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("the new epoch acquires the slot");
    assert_eq!(new_set.node_epoch(), new_epoch);
    let new_permit_id = new_set.inner.permits[0].permit_id;
    crate::db::domains::coordination::release_capacity_permits(
        database,
        first.node_id(),
        old_epoch,
        &[new_permit_id],
    )
    .await
    .expect("stale epoch release is a zero-row no-op");
    assert!(
        capacity_permit_expires_at(database, new_permit_id)
            .await
            .is_some(),
        "a stale epoch release cannot delete the new epoch's permit"
    );
    let before = capacity_permit_expires_at(database, new_permit_id)
        .await
        .expect("new permit exists");
    assert!(
        matches!(
            crate::db::domains::coordination::renew_capacity_permits(
                database,
                first.node_id(),
                old_epoch,
                &[new_permit_id],
                30.0,
            )
            .await,
            Err(crate::db::domains::coordination::CoordinationStoreError::LeaseLost)
        ),
        "a stale epoch renewal cannot extend the new epoch's permit"
    );
    assert_eq!(
        capacity_permit_expires_at(database, new_permit_id).await,
        Some(before),
        "the stale renewal leaves the expiry unchanged"
    );
    // A stale node cannot free another node's newer permit either.
    crate::db::domains::coordination::release_capacity_permits(
        database,
        first.node_id(),
        old_epoch,
        &[new_permit_id],
    )
    .await
    .expect("stale release is a no-op");
    assert!(
        capacity_permit_expires_at(database, new_permit_id)
            .await
            .is_some()
    );
    new_set.release_now().await;
    let second_permits = capacity_permits(&[("account", "acct-epoch", 1)]);
    let second_set = second
        .acquire_capacity_permits(&second_permits)
        .await
        .expect("capacity acquire")
        .expect("second node acquires its own key");
    let second_id = second_set.inner.permits[0].permit_id;
    crate::db::domains::coordination::release_capacity_permits(
        database,
        first.node_id(),
        new_epoch,
        &[second_id],
    )
    .await
    .expect("foreign release is a no-op");
    assert!(
        capacity_permit_expires_at(database, second_id)
            .await
            .is_some(),
        "a stale node cannot free another node's permit"
    );
    second_set.release_now().await;
    old_set.release_now().await;
}

async fn capacity_permits_renew_and_fail_closed(database: &Database) {
    let (first, _second) = two_nodes(database).await;
    let permits = capacity_permits(&[("provider_model", "provider-a:model-a", 1)]);
    let set = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("first slot is admitted");
    let permit_id = set.inner.permits[0].permit_id;
    let before = capacity_permit_expires_at(database, permit_id)
        .await
        .expect("permit exists");
    first
        .renew_capacity_permits(set.node_epoch(), &[permit_id])
        .await
        .expect("renewal before expiry extends the permit");
    let after = capacity_permit_expires_at(database, permit_id)
        .await
        .expect("permit exists");
    assert!(after > before, "renewal advances the database-time expiry");
    crate::db::domains::coordination::expire_capacity_permit_fixture(database, permit_id)
        .await
        .expect("permit expiry fixture");
    assert!(
        matches!(
            first
                .renew_capacity_permits(set.node_epoch(), &[permit_id])
                .await,
            Err(CoordinationError::LeaseLost)
        ),
        "renewing an expired permit fails lease lost"
    );
    let live = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("the expired row is reclaimable");
    let live_id = live.inner.permits[0].permit_id;
    crate::db::domains::coordination::expire_node_lease_fixture(database, first.node_id())
        .await
        .expect("node lease expiry fixture");
    assert!(
        matches!(
            first
                .renew_capacity_permits(live.node_epoch(), &[live_id])
                .await,
            Err(CoordinationError::LeaseLost)
        ),
        "renewal requires a live matching node lease"
    );
    let before = capacity_permit_expires_at(database, live_id)
        .await
        .expect("live permit row still exists");
    assert!(matches!(
        first
            .renew_capacity_permits(live.node_epoch(), &[live_id])
            .await,
        Err(CoordinationError::LeaseLost)
    ));
    assert_eq!(
        capacity_permit_expires_at(database, live_id).await,
        Some(before),
        "a failed renewal never extends the expiry"
    );
    set.release_now().await;
    live.release_now().await;
}

async fn capacity_permits_cleanup_is_bounded(database: &Database) {
    loop {
        let removed = crate::db::domains::coordination::prune_expired(database)
            .await
            .expect("cleanup drain");
        if removed == 0 {
            break;
        }
    }
    crate::db::domains::coordination::seed_expired_capacity_permits_fixture(database, 300)
        .await
        .expect("expired permit seed");
    let first = crate::db::domains::coordination::prune_expired(database)
        .await
        .expect("bounded cleanup");
    assert_eq!(
        first,
        crate::db::domains::coordination::CAPACITY_PRUNE_BATCH,
        "cleanup deletes one bounded batch"
    );
    let rest = crate::db::domains::coordination::prune_expired(database)
        .await
        .expect("bounded cleanup continuation");
    assert_eq!(rest, 300 - first, "the remaining expired rows drain next");
}

async fn capacity_permit_inputs_are_rejected(database: &Database) {
    let (first, _second) = two_nodes(database).await;
    let key = |cap_kind: &str, cap_key: &str, slots: i64, limit: i64| {
        crate::db::domains::coordination::CapacityAcquireKey {
            cap_kind: cap_kind.to_owned(),
            cap_key: cap_key.to_owned(),
            slots,
            limit,
        }
    };
    let invalid_sets = [
        vec![],
        vec![key("quota_reservation", "quota:1:tokens", 1, 1)],
        vec![key("member_profile", "member_profile:default", 1, 1)],
        vec![
            key("provider", "provider-x", 1, 1),
            key("provider", "provider-x", 1, 1),
        ],
        vec![key("provider", "provider-x", 0, 1)],
        vec![key("provider", "provider-x", 1, 0)],
        vec![key("provider", "", 1, 1)],
    ];
    for keys in &invalid_sets {
        assert!(
            matches!(
                crate::db::domains::coordination::acquire_capacity_permits(
                    database,
                    first.node_id(),
                    keys,
                    30.0,
                )
                .await,
                Err(crate::db::domains::coordination::CoordinationStoreError::Invalid)
            ),
            "invalid capacity input is refused before writing"
        );
    }
    assert!(
        matches!(
            crate::db::domains::coordination::acquire_capacity_permits(
                database,
                first.node_id(),
                &[key("provider", "provider-x", 1, 1)],
                f64::NAN,
            )
            .await,
            Err(crate::db::domains::coordination::CoordinationStoreError::Invalid)
        ),
        "non-finite TTL is refused"
    );
    assert!(matches!(
        first.acquire_capacity_permits(&[]).await,
        Err(CoordinationError::InvalidCapacity)
    ));
    assert_eq!(capacity_row_count(database, first.node_id()).await, 0);
}

async fn capacity_permits_do_not_collide_with_quota(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let policy = QuotaPolicy {
        capacity_5h_tokens: Some(100),
        capacity_7d_tokens: Some(100),
        capacity_30d_tokens: Some(100),
        ..QuotaPolicy::default()
    };
    let reservation = first
        .try_reserve_quota(1, "acct-a", 10, 0, 1.0, policy)
        .await
        .expect("quota reservation")
        .expect("quota fits");
    let permits = capacity_permits(&[("account", "acct-a", 1)]);
    let set = first
        .acquire_capacity_permits(&permits)
        .await
        .expect("capacity acquire")
        .expect("a capacity permit fits beside a quota reservation");
    assert!(
        second
            .acquire_capacity_permits(&permits)
            .await
            .expect("capacity acquire")
            .is_none(),
        "the account capacity cap counts only capacity permits"
    );
    set.release_now().await;
    reservation.release().await.expect("quota release");
}

async fn visibility_revisions_are_shared(database: &Database) {
    let (first, second) = two_nodes(database).await;
    assert_eq!(second.visibility_revision("health").await.expect("read"), 0);
    assert_eq!(
        first.mark_visibility_changed("health").await.expect("bump"),
        1
    );
    assert_eq!(
        second.visibility_revision("health").await.expect("read"),
        1,
        "a committed bump from one node is visible to another"
    );
    assert_eq!(
        second
            .mark_visibility_changed("health")
            .await
            .expect("bump"),
        2
    );
    assert_eq!(first.visibility_revision("health").await.expect("read"), 2);
    assert_eq!(second.visibility_revision("quota").await.expect("read"), 0);
}

async fn leader_lease_is_single_and_fenced(database: &Database) {
    assert_eq!(
        crate::coordination::leader_renewal_interval(crate::coordination::LEADER_LEASE_TTL_SECONDS),
        std::time::Duration::from_secs(20),
        "production renewal cadence is derived as TTL/3"
    );
    const {
        assert!(
            crate::coordination::LEADER_LEASE_TTL_SECONDS > 0.0
                && crate::coordination::LEADER_LEASE_TTL_SECONDS <= 60.0,
            "production leader TTL stays bounded"
        );
    }
    let (first, second) = two_nodes(database).await;
    let lease = first
        .acquire_leader(
            "catalog_refresh",
            crate::coordination::LEADER_LEASE_TTL_SECONDS,
        )
        .await
        .expect("leader acquire")
        .expect("first node leads");
    assert_eq!(lease.epoch(), 1);
    assert_eq!(
        lease.renewal_interval(),
        crate::coordination::leader_renewal_interval(crate::coordination::LEADER_LEASE_TTL_SECONDS),
        "an acquired production lease exposes the single derived cadence"
    );
    assert_eq!(
        fixture_scalar_i64(
            database,
            "SELECT CAST(COUNT(*) AS BIGINT) FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh' AND expires_at - updated_at BETWEEN 59.0 AND 61.0",
            vec![],
        )
        .await
        .expect("production leader TTL query"),
        1,
        "production acquisition stores the 60-second database-time window"
    );
    assert!(
        second
            .acquire_leader(
                "catalog_refresh",
                crate::coordination::LEADER_LEASE_TTL_SECONDS,
            )
            .await
            .expect("leader acquire")
            .is_none(),
        "only one leader holds a global task"
    );
    lease
        .renew(crate::coordination::LEADER_LEASE_TTL_SECONDS)
        .await
        .expect("the live leader renews before expiry");
    assert_eq!(
        fixture_scalar_i64(
            database,
            "SELECT CAST(COUNT(*) AS BIGINT) FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh' AND expires_at - updated_at BETWEEN 59.0 AND 61.0",
            vec![],
        )
        .await
        .expect("renewed leader TTL query"),
        1,
        "renewal extends the same production database-time window"
    );
    // Expire the lease through database time state, not a process sleep.
    crate::db::domains::coordination::expire_leader_lease_fixture(database, "catalog_refresh")
        .await
        .expect("leader lease expiry fixture update");
    assert!(
        matches!(
            lease
                .renew(crate::coordination::LEADER_LEASE_TTL_SECONDS)
                .await,
            Err(CoordinationError::LeaseLost)
        ),
        "an expired leader cannot renew"
    );
    assert!(
        matches!(lease.verify().await, Err(CoordinationError::LeaseLost)),
        "the paused old leader is fenced after expiry"
    );
    let first_for_takeover = Arc::clone(&first);
    let second_for_takeover = Arc::clone(&second);
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let first_barrier = Arc::clone(&barrier);
    let first_takeover = tokio::spawn(async move {
        first_barrier.wait().await;
        first_for_takeover
            .acquire_leader(
                "catalog_refresh",
                crate::coordination::LEADER_LEASE_TTL_SECONDS,
            )
            .await
    });
    let second_barrier = Arc::clone(&barrier);
    let second_takeover = tokio::spawn(async move {
        second_barrier.wait().await;
        second_for_takeover
            .acquire_leader(
                "catalog_refresh",
                crate::coordination::LEADER_LEASE_TTL_SECONDS,
            )
            .await
    });
    let first_result = first_takeover.await.expect("first takeover task joins");
    let second_result = second_takeover.await.expect("second takeover task joins");
    let mut winners = [first_result, second_result]
        .into_iter()
        .filter_map(|result| result.expect("leader acquire"))
        .collect::<Vec<_>>();
    assert_eq!(
        winners.len(),
        1,
        "exactly one follower acquires the expired leader lease"
    );
    let takeover = winners.pop().expect("one takeover winner");
    assert_eq!(takeover.epoch(), 2);
    assert!(
        matches!(
            lease
                .renew(crate::coordination::LEADER_LEASE_TTL_SECONDS)
                .await,
            Err(CoordinationError::LeaseLost)
        ),
        "the expired holder cannot renew after takeover"
    );
    lease
        .release()
        .await
        .expect("fenced lease release is harmless");
    takeover
        .verify()
        .await
        .expect("an old holder release cannot delete the new epoch");
    takeover
        .renew(crate::coordination::LEADER_LEASE_TTL_SECONDS)
        .await
        .expect("the new epoch renews after stale release");
    takeover.release().await.expect("leader release");
    let short_lease = second
        .acquire_leader("short_ttl_leader", 7.0)
        .await
        .expect("short TTL leader acquire")
        .expect("short TTL leader fits");
    assert_eq!(
        fixture_scalar_i64(
            database,
            "SELECT CAST(COUNT(*) AS BIGINT) FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = 'short_ttl_leader' AND expires_at - updated_at BETWEEN 6.5 AND 7.5",
            vec![],
        )
        .await
        .expect("short TTL leader query"),
        1,
        "test-only short TTL remains available through acquire_leader"
    );
    short_lease.release().await.expect("short TTL release");
    assert!(
        first
            .acquire_leader(
                "catalog_refresh",
                crate::coordination::LEADER_LEASE_TTL_SECONDS,
            )
            .await
            .expect("leader acquire")
            .is_some(),
        "a released global task is acquirable again"
    );
}

/// A hard quota caps the fleet, not one node's local mirror: a committed
/// reservation refuses another node's request, a dead node lease makes its
/// reservations reclaimable, and an explicit release frees the slot.
async fn durable_hard_quota_reservations_are_exact(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let policy = QuotaPolicy {
        capacity_5h_tokens: Some(100),
        capacity_7d_tokens: Some(100),
        capacity_30d_tokens: Some(100),
        ..QuotaPolicy::default()
    };
    let first_hold = first
        .try_reserve_quota(1, "acct-a", 99, 0, 1.0, policy)
        .await
        .expect("first quota reservation")
        .expect("99 tokens fit under a 100-token hard cap");
    assert!(
        second
            .try_reserve_quota(1, "acct-a", 1, 0, 1.0, policy)
            .await
            .expect("second quota reservation")
            .is_none(),
        "a live reservation on one node refuses another node at the hard cap"
    );

    // A node crash is represented by its node lease expiring in database
    // time, not by a process sleep. Its reservation must stop counting even
    // though its row has not been pruned yet.
    let holder = first.node_id().to_owned();
    crate::db::domains::coordination::expire_node_lease_fixture(database, &holder)
        .await
        .expect("node lease expiry fixture update");
    let after_crash = second
        .try_reserve_quota(1, "acct-a", 1, 0, 1.0, policy)
        .await
        .expect("quota reservation after node lease expiry")
        .expect("an expired node lease stops consuming the hard cap");
    first_hold
        .release()
        .await
        .expect("crashed node reservation release is harmless");
    after_crash.release().await.expect("replacement release");

    // After release, the full cap is available again.
    let released = second
        .try_reserve_quota(1, "acct-a", 99, 0, 1.0, policy)
        .await
        .expect("quota reservation after release")
        .expect("a released reservation frees the hard-cap slot");
    released.release().await.expect("final release");
}

async fn flush_events_are_node_scoped(database: &Database) {
    let (first, second) = two_nodes(database).await;
    assert!(
        first
            .record_flush_event("metrics_flush", "sequence-0")
            .await
            .expect("flush event insert")
    );
    assert!(
        !first
            .record_flush_event("metrics_flush", "sequence-0")
            .await
            .expect("flush event insert"),
        "a repeated per-node batch identity is not double-counted"
    );
    assert!(
        second
            .record_flush_event("metrics_flush", "sequence-0")
            .await
            .expect("flush event insert"),
        "the same batch key on another node is a distinct event"
    );
    assert!(
        first
            .record_flush_event("security_events", "sequence-0")
            .await
            .expect("flush event insert"),
        "event kinds are independent identities"
    );
}

/// Execute one test-fixture statement on a fresh pooled call.
async fn fixture_execute(
    database: &Database,
    statement: &str,
    values: Vec<sql::Value>,
) -> Result<usize, DatabaseError> {
    let statement = statement.to_owned();
    database
        .sql_call(move |connection| connection.execute(&statement, sql::ParamsValues(values)))
        .await
}

async fn fixture_batch(database: &Database, statement: &str) -> Result<(), DatabaseError> {
    let statement = statement.to_owned();
    database
        .sql_call(move |connection| connection.execute_batch(&statement))
        .await
}

async fn fixture_scalar_i64(
    database: &Database,
    query: &'static str,
    values: Vec<sql::Value>,
) -> Result<i64, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.query_row(
                query,
                sql::ParamsValues(values),
                |row| -> sql::Result<i64> { row.get(0) },
            )
        })
        .await
}

async fn fixture_scalar_string(
    database: &Database,
    query: &'static str,
) -> Result<String, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.query_row(query, sql::params![], |row| -> sql::Result<String> {
                row.get(0)
            })
        })
        .await
}

async fn scoped_admin_client() -> (tokio_postgres::Client, tokio::task::JoinHandle<()>) {
    let url_env =
        env::var("EGGPOOL_COORDINATION_TEST_URL_ENV").expect("scoped URL environment name is set");
    let scoped_url = env::var(&url_env).expect("scoped PostgreSQL URL is set");
    let admin_config = scoped_url
        .parse::<tokio_postgres::Config>()
        .expect("scoped PostgreSQL URL parses");
    let (admin, connection) = admin_config
        .connect(tls_connector())
        .await
        .expect("test PostgreSQL admin connection connects");
    let connection_task = tokio::spawn(async move {
        let _ = connection.await;
    });
    (admin, connection_task)
}

async fn wait_for_pending_advisory_query(admin: &tokio_postgres::Client) -> String {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let rows = admin
                .query(
                    "SELECT a.query FROM pg_locks l JOIN pg_stat_activity a ON a.pid = l.pid WHERE l.locktype = 'advisory' AND NOT l.granted AND l.database = (SELECT oid FROM pg_database WHERE datname = current_database()) LIMIT 1",
                    &[],
                )
                .await
                .expect("pending advisory lock lookup succeeds");
            if let Some(row) = rows.first() {
                return row.get::<_, String>(0);
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a backend waits on the held advisory lock")
}

async fn wait_for_pending_advisory_count(admin: &tokio_postgres::Client, expected: i64) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let count: i64 = admin
                .query_one(
                    "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                    &[],
                )
                .await
                .expect("pending advisory lock count succeeds")
                .get(0);
            if count >= expected {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("expected advisory lock waiters become visible");
}

async fn hold_session_lock(admin: &tokio_postgres::Client, key: &str) {
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_lock(hashtextextended('{key}', 0))"
        ))
        .await
        .expect("test holds the session advisory lock");
}

async fn release_session_lock(admin: &tokio_postgres::Client, key: &str) {
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_unlock(hashtextextended('{key}', 0))"
        ))
        .await
        .expect("test releases the session advisory lock");
}

async fn held_advisory_lock_count(database: &Database) -> i64 {
    database
        .sql_call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                sql::params![],
                |row| -> sql::Result<i64> { row.get(0) },
            )
        })
        .await
        .expect("advisory lock inventory")
}

async fn node_lease_row(database: &Database, node_id: &str) -> Option<(String, i64, f64, f64)> {
    let node_id = node_id.to_owned();
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT holder_id, fencing_epoch, expires_at, updated_at FROM coordination_leases WHERE lease_kind = 'node' AND lease_key = ?1",
                    sql::params![node_id],
                    |row| -> sql::Result<(String, i64, f64, f64)> {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    },
                )
                .optional()
        })
        .await
        .expect("node lease row read")
}

async fn statement_cache_and_lazy_identity_use_the_pool_slot() {
    let url_env =
        env::var("EGGPOOL_COORDINATION_TEST_URL_ENV").expect("scoped URL environment name is set");
    let single = Database::open(DatabaseConfig {
        backend: crate::config::DatabaseBackend::Postgres,
        url_env: Some(url_env),
        pool_max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("single-slot PostgreSQL fixture opens");

    // Two separate pooled calls run the same SQL on the one physical slot; the
    // second call must hit the slot cache instead of preparing a second
    // server-side statement, and each call still traces its prepare step.
    let first_trace = single
        .sql_call(|connection| {
            let mut statement = connection.prepare("SELECT 7001")?;
            let _value: i64 =
                statement.query_row(sql::params![], |row| -> sql::Result<i64> { row.get(0) })?;
            Ok(connection.execution_trace())
        })
        .await
        .expect("first cached read executes");
    let second_trace = single
        .sql_call(|connection| {
            let mut statement = connection.prepare("SELECT 7001")?;
            let _value: i64 =
                statement.query_row(sql::params![], |row| -> sql::Result<i64> { row.get(0) })?;
            Ok(connection.execution_trace())
        })
        .await
        .expect("second cached read executes");
    for trace in [&first_trace, &second_trace] {
        let prepared = trace
            .statements()
            .iter()
            .filter(|event| event.action == sql::StatementAction::Prepared)
            .count();
        let queried = trace
            .statements()
            .iter()
            .filter(|event| event.action == sql::StatementAction::Queried)
            .count();
        assert_eq!(
            prepared, 1,
            "every prepare call records a Prepared trace event"
        );
        assert_eq!(queried, 1, "every query call records a Queried trace event");
    }
    let prepared_count = fixture_scalar_i64(
        &single,
        "SELECT COUNT(*) FROM pg_prepared_statements WHERE statement = ?1",
        vec![sql::Value::Text("SELECT 7001".to_owned())],
    )
    .await
    .expect("prepared statement inventory");
    assert_eq!(
        prepared_count, 1,
        "one physical slot reuses one prepared statement across pooled calls"
    );

    fixture_batch(
        &single,
        "CREATE TABLE m025_identity_probe (id BIGINT GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY, name TEXT NOT NULL)",
    )
    .await
    .expect("identity probe table creates");
    fixture_batch(
        &single,
        "CREATE TABLE m025_non_identity_probe (name TEXT NOT NULL)",
    )
    .await
    .expect("non-identity probe table creates");
    fixture_batch(
        &single,
        "CREATE TABLE m025_lastval_calls (calls BIGINT NOT NULL)",
    )
    .await
    .expect("lastval call probe table creates");
    fixture_batch(
        &single,
        "CREATE TABLE m025_shadow_mode (value TEXT NOT NULL); INSERT INTO m025_shadow_mode (value) VALUES ('pass')",
    )
    .await
    .expect("shadow mode table seeds");
    let schema = fixture_scalar_string(&single, "SELECT current_schema()")
        .await
        .expect("fixture schema name");
    let shadow = format!(
        r#"CREATE OR REPLACE FUNCTION "{schema}".eggpool_lastval() RETURNS BIGINT LANGUAGE plpgsql AS $$
        DECLARE
            mode text;
        BEGIN
            SELECT value INTO mode FROM "{schema}".m025_shadow_mode LIMIT 1;
            IF mode = 'raise-55000' THEN
                RAISE EXCEPTION USING ERRCODE = '55000';
            END IF;
            IF mode = 'raise-p0001' THEN
                RAISE EXCEPTION USING ERRCODE = 'P0001';
            END IF;
            INSERT INTO "{schema}".m025_lastval_calls (calls) VALUES (1);
            RETURN public.eggpool_lastval();
        END $$"#
    );
    fixture_batch(&single, &shadow)
        .await
        .expect("schema-local lastval shadow creates");

    let non_identity_id = single
        .sql_call(|connection| {
            connection.execute(
                "INSERT INTO m025_non_identity_probe (name) VALUES (?1)",
                sql::params!["plain"],
            )?;
            connection.last_insert_rowid()
        })
        .await
        .expect("non-identity insert preserves prior identity");
    assert_eq!(
        non_identity_id, 0,
        "a fresh connection keeps zero when no identity was generated"
    );
    fixture_batch(&single, "DELETE FROM m025_lastval_calls")
        .await
        .expect("lastval call probe resets");

    let (calls_before_read, inserted_id, calls_after_read, repeated_id, calls_repeated) = single
        .sql_call(|connection| {
            connection.execute(
                "INSERT INTO m025_identity_probe (name) VALUES (?1)",
                sql::params!["deferred"],
            )?;
            let calls_before_read: i64 = connection.query_row(
                "SELECT COUNT(*) FROM m025_lastval_calls",
                sql::params![],
                |row| -> sql::Result<i64> { row.get(0) },
            )?;
            let inserted_id = connection.last_insert_rowid()?;
            let calls_after_read: i64 = connection.query_row(
                "SELECT COUNT(*) FROM m025_lastval_calls",
                sql::params![],
                |row| -> sql::Result<i64> { row.get(0) },
            )?;
            let repeated_id = connection.last_insert_rowid()?;
            let calls_repeated: i64 = connection.query_row(
                "SELECT COUNT(*) FROM m025_lastval_calls",
                sql::params![],
                |row| -> sql::Result<i64> { row.get(0) },
            )?;
            Ok((
                calls_before_read,
                inserted_id,
                calls_after_read,
                repeated_id,
                calls_repeated,
            ))
        })
        .await
        .expect("deferred identity read succeeds");
    assert_eq!(
        calls_before_read, 0,
        "an insert without an id read never calls eggpool_lastval()"
    );
    assert!(inserted_id > 0, "identity insert resolves its generated id");
    assert_eq!(
        calls_after_read, 1,
        "reading the id resolves eggpool_lastval() exactly once"
    );
    assert_eq!(
        repeated_id, inserted_id,
        "a repeated read returns the stored identity"
    );
    assert_eq!(
        calls_repeated, 1,
        "a repeated read issues no additional lastval query"
    );

    let (first_id, preserved_id) = single
        .sql_call(|connection| {
            connection.execute("UPDATE m025_shadow_mode SET value = 'pass'", sql::params![])?;
            connection.execute(
                "INSERT INTO m025_identity_probe (name) VALUES (?1)",
                sql::params!["first"],
            )?;
            let first_id = connection.last_insert_rowid()?;
            connection.execute(
                "UPDATE m025_shadow_mode SET value = 'raise-55000'",
                sql::params![],
            )?;
            connection.execute(
                "INSERT INTO m025_non_identity_probe (name) VALUES (?1)",
                sql::params!["second"],
            )?;
            let preserved_id = connection.last_insert_rowid()?;
            Ok((first_id, preserved_id))
        })
        .await
        .expect("SQLSTATE 55000 keeps the previous identity");
    assert!(first_id > 0);
    assert_eq!(
        preserved_id, first_id,
        "SQLSTATE 55000 preserves the previous identity for a table without identity"
    );

    let error = single
        .sql_call(|connection| {
            connection.execute(
                "UPDATE m025_shadow_mode SET value = 'raise-p0001'",
                sql::params![],
            )?;
            connection.execute(
                "INSERT INTO m025_identity_probe (name) VALUES (?1)",
                sql::params!["error-row"],
            )?;
            let _ = connection.last_insert_rowid()?;
            Ok(())
        })
        .await
        .expect_err("a lastval database failure propagates");
    match &error {
        DatabaseError::Query { source, .. } => match source.as_ref() {
            sql::Error::Backend { detail } => {
                assert!(
                    detail.contains("P0001"),
                    "classified detail carries the SQLSTATE: {detail}"
                );
            }
            other => panic!("unexpected lastval error classification: {other:?}"),
        },
        other => panic!("unexpected database error: {other:?}"),
    }
    let identity_rows =
        fixture_scalar_i64(&single, "SELECT COUNT(*) FROM m025_identity_probe", vec![])
            .await
            .expect("identity probe count");
    assert_eq!(
        identity_rows, 3,
        "the insert completed before the id read failed"
    );

    fixture_batch(
        &single,
        &format!(
            r#"CREATE OR REPLACE FUNCTION "{schema}".eggpool_lastval() RETURNS BIGINT LANGUAGE plpgsql AS $$
            BEGIN
                RETURN public.eggpool_lastval();
            END $$"#
        ),
    )
    .await
    .expect("lastval shadow restores pass-through behavior");
    single.close().await.expect("single-slot fixture closes");
}

async fn node_lease_read_only_verification_and_shared_locks(database: &Database) {
    use crate::db::domains::coordination::{
        CapacityAcquireKey, CoordinationStoreError, LoginThrottlePolicy, QuotaReservationInput,
        RawBodyGrowOutcome,
    };

    let node_id = "m025-lease-node";
    crate::db::domains::coordination::renew_node_lease(database, node_id)
        .await
        .expect("read-only lease node creates");
    let before = node_lease_row(database, node_id)
        .await
        .expect("node lease row exists");
    assert_eq!(before.0, node_id);
    assert_eq!(before.1, 1);

    let fairness_policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: Some(600),
        max_tracked_principals: 8,
    };
    let decision = crate::db::domains::coordination::admit_fairness(
        database,
        node_id,
        fairness_policy,
        Some("m025-ro-principal"),
    )
    .await
    .expect("admit_fairness verifies the live lease");
    assert!(matches!(
        decision,
        AdmissionFairnessDecision::Allowed { .. }
    ));

    let reservation = crate::db::domains::coordination::reserve_raw_body(
        database,
        node_id,
        "m025-ro-principal",
        64,
        1024 * 1024,
        8,
    )
    .await
    .expect("reserve_raw_body verifies the live lease");
    let (reservation_id, _epoch) = match reservation {
        Ok(Some(reservation)) => reservation,
        Ok(None) => panic!("raw body reservation should return an id"),
        Err(_) => panic!("raw body reservation should be admitted within budget"),
    };
    crate::db::domains::coordination::release_raw_body(database, node_id, reservation_id)
        .await
        .expect("raw body release");

    let quota_policy = QuotaPolicy {
        capacity_5h_tokens: Some(10_000),
        capacity_7d_tokens: Some(10_000),
        capacity_30d_tokens: Some(10_000),
        ..QuotaPolicy::default()
    };
    let quota = crate::db::domains::coordination::try_reserve_quota(
        database,
        QuotaReservationInput {
            node_id,
            account_id: 25_001,
            account_name: "m025-ro-account",
            projected_tokens: 10,
            projected_cost_microdollars: 0,
            weight: 1.0,
            policy: quota_policy,
        },
    )
    .await
    .expect("try_reserve_quota verifies the live lease")
    .expect("quota reservation fits");
    crate::db::domains::coordination::release_quota_permits(database, node_id, &quota)
        .await
        .expect("quota release");

    let capacity_keys = [CapacityAcquireKey {
        cap_kind: "provider".to_owned(),
        cap_key: "m025-ro-provider".to_owned(),
        slots: 1,
        limit: 4,
    }];
    let capacity = crate::db::domains::coordination::acquire_capacity_permits(
        database,
        node_id,
        &capacity_keys,
        30.0,
    )
    .await
    .expect("acquire_capacity_permits verifies the live lease")
    .expect("capacity fits");
    crate::db::domains::coordination::release_capacity_permits(
        database,
        node_id,
        capacity.node_epoch,
        &[capacity.permits[0].permit_id],
    )
    .await
    .expect("capacity release");

    let verdict = crate::db::domains::coordination::check_registration_throttle(
        database,
        node_id,
        "m025-ro-registration",
        5,
        60.0,
        8,
    )
    .await
    .expect("registration throttle verifies the live lease");
    assert_eq!(verdict, crate::registration::ThrottleVerdict::Admitted);
    assert!(
        crate::db::domains::coordination::login_allowed(
            database,
            node_id,
            "m025-ro-login-account",
            "m025-ro-login-ip",
            5,
            5,
        )
        .await
        .expect("login_allowed verifies the live lease")
    );
    crate::db::domains::coordination::record_login_failure(
        database,
        node_id,
        "m025-ro-login-account",
        "m025-ro-login-ip",
        LoginThrottlePolicy {
            account_limit: 5,
            ip_limit: 5,
            window_seconds: 60.0,
            bucket_limit: 8,
        },
    )
    .await
    .expect("record_login_failure verifies the live lease");
    assert!(
        crate::db::domains::coordination::personal_token_allowed(
            database,
            node_id,
            "m025-ro-personal-token",
            5,
        )
        .await
        .expect("personal_token_allowed verifies the live lease")
    );
    crate::db::domains::coordination::record_personal_token_failure(
        database,
        node_id,
        "m025-ro-personal-token",
        5,
        60.0,
        8,
    )
    .await
    .expect("record_personal_token_failure verifies the live lease");

    let transaction = database
        .begin_transaction()
        .await
        .expect("token-rate transaction begins");
    let token_decision = transaction
        .call(move |connection| {
            crate::db::domains::coordination::consume_token_rate(
                connection,
                "m025-lease-node",
                100,
                "m025-ro-token-user",
                1,
                8,
            )
        })
        .await
        .expect("consume_token_rate verifies the live lease");
    transaction
        .commit()
        .await
        .expect("token-rate transaction commits");
    assert!(matches!(
        token_decision,
        crate::request::TokenRateDecision::Allowed { .. }
    ));

    let after = node_lease_row(database, node_id)
        .await
        .expect("node lease row still exists");
    assert_eq!(
        after, before,
        "hot operations verify the lease read-only and never write it"
    );

    // Shared node pre-locks let concurrent hot operations proceed beside an
    // external shared holder; renewal requests the exclusive node lock and
    // waits for every shared holder.
    let lock_node = "m025-lock-node";
    crate::db::domains::coordination::renew_node_lease(database, lock_node)
        .await
        .expect("lock node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let node_key = format!("eggpool:node:{lock_node}");
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_lock_shared(hashtextextended('{node_key}', 0))"
        ))
        .await
        .expect("test holds the shared node session lock");

    let database_a = database.clone();
    let fairness_task = tokio::spawn(async move {
        let policy = AdmissionFairnessPolicy {
            requests_per_minute_per_principal: Some(60),
            global_requests_per_minute: Some(600),
            max_tracked_principals: 8,
        };
        crate::db::domains::coordination::admit_fairness(
            &database_a,
            "m025-lock-node",
            policy,
            Some("m025-lock-principal"),
        )
        .await
    });
    let database_b = database.clone();
    let capacity_task = tokio::spawn(async move {
        let keys = [CapacityAcquireKey {
            cap_kind: "provider".to_owned(),
            cap_key: "m025-lock-provider".to_owned(),
            slots: 1,
            limit: 2,
        }];
        crate::db::domains::coordination::acquire_capacity_permits(
            &database_b,
            "m025-lock-node",
            &keys,
            30.0,
        )
        .await
    });
    let fairness = tokio::time::timeout(std::time::Duration::from_secs(10), fairness_task)
        .await
        .expect("a shared node holder does not block a hot fairness operation")
        .expect("fairness task joins")
        .expect("fairness operation succeeds");
    assert!(matches!(
        fairness,
        AdmissionFairnessDecision::Allowed { .. }
    ));
    let capacity = tokio::time::timeout(std::time::Duration::from_secs(10), capacity_task)
        .await
        .expect("a shared node holder does not block a hot capacity operation")
        .expect("capacity task joins")
        .expect("capacity operation succeeds")
        .expect("capacity permit fits");
    crate::db::domains::coordination::release_capacity_permits(
        database,
        lock_node,
        capacity.node_epoch,
        &[capacity.permits[0].permit_id],
    )
    .await
    .expect("lock node capacity release");

    let database_renew = database.clone();
    let renewal = tokio::spawn(async move {
        crate::db::domains::coordination::renew_node_lease(&database_renew, "m025-lock-node").await
    });
    let waiting_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        waiting_query.contains("pg_advisory_lock(")
            && !waiting_query.contains("pg_advisory_lock_shared("),
        "node lease renewal must wait on the exclusive node session lock (observed query: {waiting_query})"
    );
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_unlock_shared(hashtextextended('{node_key}', 0))"
        ))
        .await
        .expect("test releases the shared node session lock");
    tokio::time::timeout(std::time::Duration::from_secs(10), renewal)
        .await
        .expect("renewal completes once the shared holder releases")
        .expect("renewal task joins")
        .expect("node lease renewal succeeds");
    let renewed = node_lease_row(database, lock_node)
        .await
        .expect("renewed lease row exists");
    assert_eq!(renewed.1, 1, "a live renewal keeps the epoch");

    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_lock(hashtextextended('{node_key}', 0))"
        ))
        .await
        .expect("test holds the exclusive node session lock");
    let database_hot = database.clone();
    let blocked_hot = tokio::spawn(async move {
        let policy = AdmissionFairnessPolicy {
            requests_per_minute_per_principal: Some(60),
            global_requests_per_minute: Some(600),
            max_tracked_principals: 8,
        };
        crate::db::domains::coordination::admit_fairness(
            &database_hot,
            "m025-lock-node",
            policy,
            Some("m025-lock-principal-two"),
        )
        .await
    });
    let waiting_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        waiting_query.contains("pg_advisory_lock_shared("),
        "hot coordination must request the shared node session lock (observed query: {waiting_query})"
    );
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_unlock(hashtextextended('{node_key}', 0))"
        ))
        .await
        .expect("test releases the exclusive node session lock");
    let hot = tokio::time::timeout(std::time::Duration::from_secs(10), blocked_hot)
        .await
        .expect("hot operation completes after the exclusive holder releases")
        .expect("hot task joins")
        .expect("hot operation succeeds after release");
    assert!(matches!(hot, AdmissionFairnessDecision::Allowed { .. }));
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "shared and exclusive coordination locks leave no residual advisory lock"
    );

    // Missing lease fails every hot operation closed without resurrecting it.
    let missing_node = "m025-missing-node";
    assert!(matches!(
        crate::db::domains::coordination::admit_fairness(
            database,
            missing_node,
            fairness_policy,
            Some("m025-missing-principal"),
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::reserve_raw_body(
            database,
            missing_node,
            "m025-missing-principal",
            16,
            1024,
            4,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::grow_raw_body(database, missing_node, 1, 1, 16, 1024,)
            .await,
        Ok(RawBodyGrowOutcome::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::try_reserve_quota(
            database,
            QuotaReservationInput {
                node_id: missing_node,
                account_id: 25_002,
                account_name: "m025-missing-account",
                projected_tokens: 1,
                projected_cost_microdollars: 0,
                weight: 1.0,
                policy: quota_policy,
            },
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    let missing_keys = [CapacityAcquireKey {
        cap_kind: "provider".to_owned(),
        cap_key: "m025-missing-provider".to_owned(),
        slots: 1,
        limit: 1,
    }];
    assert!(matches!(
        crate::db::domains::coordination::acquire_capacity_permits(
            database,
            missing_node,
            &missing_keys,
            30.0,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::check_registration_throttle(
            database,
            missing_node,
            "m025-missing-registration",
            5,
            60.0,
            8,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::login_allowed(
            database,
            missing_node,
            "m025-missing-account",
            "m025-missing-ip",
            5,
            5,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::record_login_failure(
            database,
            missing_node,
            "m025-missing-account",
            "m025-missing-ip",
            LoginThrottlePolicy {
                account_limit: 5,
                ip_limit: 5,
                window_seconds: 60.0,
                bucket_limit: 8,
            },
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::personal_token_allowed(
            database,
            missing_node,
            "m025-missing-token",
            5,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::record_personal_token_failure(
            database,
            missing_node,
            "m025-missing-token",
            5,
            60.0,
            8,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));

    // Token-rate keeps its documented point-in-time lease check: an already
    // missing lease refuses admission and writes no bucket.
    let transaction = database
        .begin_transaction()
        .await
        .expect("missing-lease token-rate transaction begins");
    let outcome = transaction
        .call(move |connection| {
            crate::db::domains::coordination::consume_token_rate(
                connection,
                "m025-missing-node",
                100,
                "m025-missing-token-user",
                1,
                8,
            )
        })
        .await;
    transaction
        .rollback()
        .await
        .expect("missing-lease token-rate transaction rolls back");
    let token_rate_lease_lost = match outcome {
        Err(DatabaseError::Query { source, .. }) => match source.as_ref() {
            sql::Error::Backend { detail } => {
                detail == "shared coordination lease is no longer held"
            }
            _ => false,
        },
        _ => false,
    };
    assert!(
        token_rate_lease_lost,
        "a missing node lease refuses token-rate admission with the lease-lost classification"
    );
    let token_rate_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = ?1 AND bucket_key = ?2",
        vec![
            sql::Value::Text("token-rate".to_owned()),
            sql::Value::Text(crate::coordination::hash_key(
                "token-rate-principal",
                "m025-missing-token-user",
            )),
        ],
    )
    .await
    .expect("token-rate bucket count");
    assert_eq!(
        token_rate_rows, 0,
        "a refused token-rate admission writes no bucket"
    );

    // A foreign holder fails hot operations closed and cannot silently renew.
    let wrong_holder_node = "m025-wrong-holder-node";
    crate::db::domains::coordination::renew_node_lease(database, wrong_holder_node)
        .await
        .expect("wrong-holder lease creates");
    fixture_execute(
        database,
        "UPDATE coordination_leases SET holder_id = ?1 WHERE lease_kind = 'node' AND lease_key = ?2",
        vec![
            sql::Value::Text("m025-foreign-holder".to_owned()),
            sql::Value::Text(wrong_holder_node.to_owned()),
        ],
    )
    .await
    .expect("holder fixture update");
    assert!(matches!(
        crate::db::domains::coordination::admit_fairness(
            database,
            wrong_holder_node,
            fairness_policy,
            Some("m025-wrong-holder-principal"),
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::renew_node_lease(database, wrong_holder_node).await,
        Err(CoordinationStoreError::Database)
    ));
    fixture_execute(
        database,
        "UPDATE coordination_leases SET holder_id = ?1 WHERE lease_kind = 'node' AND lease_key = ?2",
        vec![
            sql::Value::Text(wrong_holder_node.to_owned()),
            sql::Value::Text(wrong_holder_node.to_owned()),
        ],
    )
    .await
    .expect("holder fixture restore");
    crate::db::domains::coordination::renew_node_lease(database, wrong_holder_node)
        .await
        .expect("restored holder renews");

    // An expired lease fails closed; renewal bumps the epoch and reclaims the
    // prior epoch's capacity permit and raw-body reservation.
    let expire_node = "m025-expire-node";
    crate::db::domains::coordination::renew_node_lease(database, expire_node)
        .await
        .expect("expire node lease creates");
    let epoch_before = node_lease_epoch(database, expire_node).await;
    let stale_keys = [CapacityAcquireKey {
        cap_kind: "provider".to_owned(),
        cap_key: "m025-expire-provider".to_owned(),
        slots: 1,
        limit: 1,
    }];
    let stale_capacity = crate::db::domains::coordination::acquire_capacity_permits(
        database,
        expire_node,
        &stale_keys,
        30.0,
    )
    .await
    .expect("capacity acquire on live lease")
    .expect("capacity fits");
    let stale_permit_id = stale_capacity.permits[0].permit_id;
    let raw = crate::db::domains::coordination::reserve_raw_body(
        database,
        expire_node,
        "m025-expire-principal",
        32,
        1024,
        4,
    )
    .await
    .expect("raw body reserve on live lease");
    let (stale_reservation_id, _) = match raw {
        Ok(Some(reservation)) => reservation,
        _ => panic!("raw body reservation should be admitted"),
    };
    assert!(matches!(
        crate::db::domains::coordination::grow_raw_body(
            database,
            expire_node,
            stale_reservation_id,
            epoch_before + 1,
            1,
            1024,
        )
        .await,
        Ok(RawBodyGrowOutcome::LeaseLost)
    ));
    crate::db::domains::coordination::expire_node_lease_fixture(database, expire_node)
        .await
        .expect("node lease expiry fixture");
    assert!(matches!(
        crate::db::domains::coordination::admit_fairness(
            database,
            expire_node,
            fairness_policy,
            Some("m025-expire-principal"),
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::acquire_capacity_permits(
            database,
            expire_node,
            &stale_keys,
            30.0,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    assert!(matches!(
        crate::db::domains::coordination::reserve_raw_body(
            database,
            expire_node,
            "m025-expire-principal",
            1,
            1024,
            4,
        )
        .await,
        Err(CoordinationStoreError::LeaseLost)
    ));
    crate::db::domains::coordination::renew_node_lease(database, expire_node)
        .await
        .expect("expired lease renewal succeeds");
    let epoch_after = node_lease_epoch(database, expire_node).await;
    assert!(
        epoch_after > epoch_before,
        "renewing an expired lease bumps the fencing epoch"
    );
    assert!(
        capacity_permit_expires_at(database, stale_permit_id)
            .await
            .is_none(),
        "the epoch bump removes the prior-epoch capacity permit"
    );
    let stale_raw_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE reservation_id = ?1",
        vec![sql::Value::Integer(stale_reservation_id)],
    )
    .await
    .expect("stale raw body count");
    assert_eq!(
        stale_raw_rows, 0,
        "the epoch bump removes the prior-epoch raw body reservation"
    );
    let fresh = crate::db::domains::coordination::acquire_capacity_permits(
        database,
        expire_node,
        &stale_keys,
        30.0,
    )
    .await
    .expect("capacity acquire on renewed lease")
    .expect("capacity fits after renewal");
    crate::db::domains::coordination::release_capacity_permits(
        database,
        expire_node,
        fresh.node_epoch,
        &[fresh.permits[0].permit_id],
    )
    .await
    .expect("renewed capacity release");

    // Cancelling a renewal waiting on an exclusive node holder releases the
    // wait cleanly and returns the single pooled slot with no residual lock.
    let url_env =
        env::var("EGGPOOL_COORDINATION_TEST_URL_ENV").expect("scoped URL environment name is set");
    let single = Database::open(DatabaseConfig {
        backend: crate::config::DatabaseBackend::Postgres,
        url_env: Some(url_env),
        pool_max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("single-slot cancellation fixture opens");
    let cancel_node = "m025-cancel-node";
    crate::db::domains::coordination::renew_node_lease(&single, cancel_node)
        .await
        .expect("cancellation node lease creates");
    let cancel_key = format!("eggpool:node:{cancel_node}");
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_lock(hashtextextended('{cancel_key}', 0))"
        ))
        .await
        .expect("test holds the exclusive cancel node lock");
    let single_for_task = single.clone();
    let cancelled = tokio::spawn(async move {
        crate::db::domains::coordination::renew_node_lease(&single_for_task, "m025-cancel-node")
            .await
    });
    let waiting_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        waiting_query.contains("pg_advisory_lock("),
        "cancelled renewal waits on the exclusive node lock (observed query: {waiting_query})"
    );
    cancelled.abort();
    let _ = cancelled.await;
    admin
        .batch_execute(&format!(
            "SELECT pg_advisory_unlock(hashtextextended('{cancel_key}', 0))"
        ))
        .await
        .expect("test releases the exclusive cancel node lock");
    let after_cancel = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        crate::db::domains::coordination::admit_fairness(
            &single,
            cancel_node,
            AdmissionFairnessPolicy {
                requests_per_minute_per_principal: Some(60),
                global_requests_per_minute: Some(600),
                max_tracked_principals: 8,
            },
            Some("m025-cancel-principal"),
        )
        .await
    })
    .await
    .expect("a cancelled lock wait returns the single pooled slot")
    .expect("hot operation succeeds after a cancelled renewal");
    assert!(matches!(
        after_cancel,
        AdmissionFairnessDecision::Allowed { .. }
    ));
    single
        .close()
        .await
        .expect("single-slot cancellation fixture closes");
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "cancellation leaves no residual advisory lock"
    );

    drop(admin);
    admin_task.abort();
}

async fn expired_coordination_counts(database: &Database) -> [i64; 6] {
    const QUERIES: [&str; 6] = [
        "SELECT COUNT(*) FROM coordination_buckets WHERE expires_at <= CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        "SELECT COUNT(*) FROM coordination_throttles WHERE expires_at <= CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        "SELECT COUNT(*) FROM coordination_capacity_permits p WHERE p.expires_at <= CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) OR NOT EXISTS (SELECT 1 FROM coordination_leases l WHERE l.lease_kind = 'node' AND l.lease_key = p.node_id AND l.fencing_epoch = p.node_epoch AND l.expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION))",
        "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE expires_at <= CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        "SELECT COUNT(*) FROM coordination_flush_events WHERE created_at <= CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 604800",
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'node' AND expires_at <= CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 86400",
    ];
    let mut counts = [0i64; 6];
    for (index, query) in QUERIES.iter().enumerate() {
        counts[index] = fixture_scalar_i64(database, query, vec![])
            .await
            .expect("expired coordination row count");
    }
    counts
}

async fn drain_expired_coordination_rows(database: &Database) {
    for _ in 0..64 {
        if expired_coordination_counts(database).await == [0; 6] {
            return;
        }
        crate::db::domains::coordination::prune_expired(database)
            .await
            .expect("bounded prune drains expired coordination rows");
    }
    panic!("expired coordination rows did not drain within the bounded prune attempts");
}

async fn coordination_expiry_filters_and_prune_bounds(database: &Database) {
    use crate::db::domains::coordination::{
        LoginThrottlePolicy, QuotaReservationInput, RawBodyGrowOutcome,
    };

    let node = "m025-expiry-node";
    crate::db::domains::coordination::renew_node_lease(database, node)
        .await
        .expect("expiry node lease creates");
    let node_epoch = node_lease_epoch(database, node).await;
    fixture_batch(
        database,
        "DELETE FROM coordination_buckets; DELETE FROM coordination_throttles; DELETE FROM coordination_raw_body_reservations; DELETE FROM coordination_capacity_permits",
    )
    .await
    .expect("expiry fixture tables clear");

    // Fairness: expired principal and global buckets are ignored, reused keys
    // reset, active limits stay exact, and tracked capacity counts only
    // active principals.
    fixture_batch(
        database,
        "INSERT INTO coordination_buckets (bucket_kind, bucket_key, tokens, updated_at, expires_at) VALUES ('fairness:principal', 'm025-expired-principal', 0, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION), 0), ('fairness:global', 'global', 0, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION), 0), ('fairness:principal', 'm025-expired-peer', 0, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION), 0)",
    )
    .await
    .expect("expired fairness buckets seed");
    let policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(2),
        global_requests_per_minute: Some(2),
        max_tracked_principals: 1,
    };
    let first = crate::db::domains::coordination::admit_fairness(
        database,
        node,
        policy,
        Some("m025-expired-principal"),
    )
    .await
    .expect("expired fairness buckets are ignored");
    match first {
        AdmissionFairnessDecision::Allowed { remaining, scope } => {
            assert_eq!(remaining, 1, "an expired principal bucket starts fresh");
            assert_eq!(scope, "principal,global");
        }
        other => panic!("unexpected fairness decision: {other:?}"),
    }
    let tracked_policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(10),
        global_requests_per_minute: None,
        max_tracked_principals: 2,
    };
    let tracked = crate::db::domains::coordination::admit_fairness(
        database,
        node,
        tracked_policy,
        Some("m025-second-principal"),
    )
    .await
    .expect("expired principals do not consume tracked principal capacity");
    match tracked {
        AdmissionFairnessDecision::Allowed { remaining, scope } => {
            assert_eq!(
                remaining, 9,
                "a fresh principal bucket starts at full capacity"
            );
            assert_eq!(scope, "principal");
        }
        other => panic!("unexpected fairness decision: {other:?}"),
    }
    let second = crate::db::domains::coordination::admit_fairness(
        database,
        node,
        policy,
        Some("m025-expired-principal"),
    )
    .await
    .expect("second fairness charge succeeds");
    assert!(matches!(
        second,
        AdmissionFairnessDecision::Allowed { remaining: 0, .. }
    ));
    let third = crate::db::domains::coordination::admit_fairness(
        database,
        node,
        policy,
        Some("m025-expired-principal"),
    )
    .await
    .expect("third fairness charge is classified");
    assert!(matches!(
        third,
        AdmissionFairnessDecision::Limited {
            scope: "principal",
            ..
        }
    ));
    let capped = crate::db::domains::coordination::admit_fairness(
        database,
        node,
        policy,
        Some("m025-third-principal"),
    )
    .await
    .expect("new principal over tracked capacity is classified");
    assert!(matches!(
        capped,
        AdmissionFairnessDecision::Limited {
            scope: "principal_state_capacity",
            ..
        }
    ));
    let fairness_peer = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'fairness:principal' AND bucket_key = 'm025-expired-peer' AND expires_at = 0",
        vec![],
    )
    .await
    .expect("expired fairness peer count");
    assert_eq!(
        fairness_peer, 1,
        "hot fairness reads leave expired peers for the bounded prune"
    );
    let fairness_reset = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'fairness:principal' AND bucket_key = 'm025-expired-principal' AND expires_at > 0",
        vec![],
    )
    .await
    .expect("fairness reset count");
    assert_eq!(
        fairness_reset, 1,
        "reusing an expired fairness key resets the bucket"
    );

    // Token rate: expired buckets are ignored, reused keys reset, and eviction
    // considers active buckets only.
    fixture_batch(
        database,
        "DELETE FROM coordination_buckets WHERE bucket_kind = 'token-rate'",
    )
    .await
    .expect("token-rate fixture clears");
    let expired_token_key =
        crate::coordination::hash_key("token-rate-principal", "m025-expired-token-user");
    let expired_token_peer =
        crate::coordination::hash_key("token-rate-principal", "m025-expired-token-peer");
    fixture_execute(
        database,
        "INSERT INTO coordination_buckets (bucket_kind, bucket_key, tokens, updated_at, expires_at) VALUES ('token-rate', ?1, 0, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION), 0), ('token-rate', ?2, 5, 0, 0)",
        vec![
            sql::Value::Text(expired_token_key.clone()),
            sql::Value::Text(expired_token_peer.clone()),
        ],
    )
    .await
    .expect("expired token-rate buckets seed");
    let transaction = database
        .begin_transaction()
        .await
        .expect("token-rate transaction begins");
    let decision = transaction
        .call(move |connection| {
            crate::db::domains::coordination::consume_token_rate(
                connection,
                "m025-expiry-node",
                10,
                "m025-expired-token-user",
                2,
                8,
            )
        })
        .await
        .expect("expired token-rate bucket is ignored");
    transaction
        .commit()
        .await
        .expect("token-rate transaction commits");
    assert!(matches!(
        decision,
        crate::request::TokenRateDecision::Allowed { remaining: 8 }
    ));
    let token_peer = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'token-rate' AND bucket_key = ?1 AND expires_at = 0",
        vec![sql::Value::Text(expired_token_peer.clone())],
    )
    .await
    .expect("expired token-rate peer count");
    assert_eq!(
        token_peer, 1,
        "hot token-rate charge leaves expired peers for the bounded prune"
    );
    let token_reset = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'token-rate' AND bucket_key = ?1 AND expires_at > 0",
        vec![sql::Value::Text(expired_token_key.clone())],
    )
    .await
    .expect("token-rate reset count");
    assert_eq!(
        token_reset, 1,
        "reusing an expired token-rate key resets the bucket"
    );
    fixture_batch(
        database,
        "DELETE FROM coordination_buckets WHERE bucket_kind = 'token-rate'",
    )
    .await
    .expect("token-rate eviction fixture clears");
    fixture_batch(
        database,
        "INSERT INTO coordination_buckets (bucket_kind, bucket_key, tokens, updated_at, expires_at) VALUES ('token-rate', 'm025-evict-expired', 5, 0, 0), ('token-rate', 'm025-evict-old', 5, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 30, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 120), ('token-rate', 'm025-evict-new', 5, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 10, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 120)",
    )
    .await
    .expect("token-rate eviction fixture seeds");
    let transaction = database
        .begin_transaction()
        .await
        .expect("eviction transaction begins");
    let decision = transaction
        .call(move |connection| {
            crate::db::domains::coordination::consume_token_rate(
                connection,
                "m025-expiry-node",
                10,
                "m025-evict-new-user",
                1,
                2,
            )
        })
        .await
        .expect("token-rate eviction classifies expired peers");
    transaction
        .commit()
        .await
        .expect("eviction transaction commits");
    assert!(matches!(
        decision,
        crate::request::TokenRateDecision::Allowed { .. }
    ));
    let evicted_old = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'token-rate' AND bucket_key = 'm025-evict-old'",
        vec![],
    )
    .await
    .expect("oldest active token-rate bucket count");
    assert_eq!(
        evicted_old, 0,
        "eviction removes the oldest active token-rate bucket"
    );
    let expired_kept = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'token-rate' AND bucket_key = 'm025-evict-expired' AND expires_at = 0",
        vec![],
    )
    .await
    .expect("expired eviction peer count");
    assert_eq!(
        expired_kept, 1,
        "eviction never deletes an expired token-rate peer"
    );
    let active_token_buckets = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'token-rate' AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("active token-rate count");
    assert_eq!(
        active_token_buckets, 2,
        "eviction leaves the newer active bucket and the new charge"
    );

    // Raw body: expired reservations do not count toward principal bytes,
    // existence, tracked capacity, or growth totals.
    fixture_batch(database, "DELETE FROM coordination_raw_body_reservations")
        .await
        .expect("raw body fixture clears");
    fixture_execute(
        database,
        "INSERT INTO coordination_raw_body_reservations (principal_key, node_id, node_epoch, bytes, created_at, expires_at) VALUES ('m025-raw-principal', ?1, ?2, 1000000, 0, 0), ('m025-raw-cap-1', ?1, ?2, 10, 0, 0), ('m025-raw-cap-2', ?1, ?2, 10, 0, 0), ('m025-raw-cap-3', ?1, ?2, 10, 0, 0)",
        vec![
            sql::Value::Text(node.to_owned()),
            sql::Value::Integer(node_epoch),
        ],
    )
    .await
    .expect("expired raw body reservations seed");
    let reservation = crate::db::domains::coordination::reserve_raw_body(
        database,
        node,
        "m025-raw-principal",
        100,
        1024,
        1,
    )
    .await
    .expect("expired raw body rows do not block reservation");
    let (reservation_id, reservation_epoch) = match reservation {
        Ok(Some(reservation)) => reservation,
        Ok(None) => panic!("raw body reservation should return an id"),
        Err(_) => panic!("expired raw body bytes must not refuse the reservation"),
    };
    assert_eq!(reservation_epoch, node_epoch);
    let grown = crate::db::domains::coordination::grow_raw_body(
        database,
        node,
        reservation_id,
        reservation_epoch,
        800,
        1024,
    )
    .await
    .expect("grow raw body succeeds");
    assert!(
        matches!(grown, RawBodyGrowOutcome::Applied),
        "expired raw body rows are excluded from the principal total"
    );
    crate::db::domains::coordination::release_raw_body(database, node, reservation_id)
        .await
        .expect("raw body release");
    let next = crate::db::domains::coordination::reserve_raw_body(
        database,
        node,
        "m025-raw-new",
        10,
        1024,
        1,
    )
    .await
    .expect("expired raw body principals do not consume tracked capacity");
    let (next_id, _) = match next {
        Ok(Some(reservation)) => reservation,
        Ok(None) => panic!("raw body reservation should return an id"),
        Err(_) => panic!("expired raw body principals must not exhaust tracked capacity"),
    };
    crate::db::domains::coordination::release_raw_body(database, node, next_id)
        .await
        .expect("new raw body release");
    let expired_raw_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE expires_at = 0",
        vec![],
    )
    .await
    .expect("expired raw body count");
    assert_eq!(
        expired_raw_rows, 4,
        "hot raw body reads leave expired rows for the bounded prune"
    );

    // Registration, login, and personal-token throttles ignore expired rows,
    // reset only the matching expired key, keep active limits exact, and
    // evict active buckets only.
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    fixture_batch(
        database,
        "INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) VALUES ('registration', 'm025-reg-key', 10, 0, 0), ('registration', 'm025-reg-peer', 10, 0, 0), ('login-account', 'm025-login-account', 99, 0, 0), ('login-ip', 'm025-login-ip', 99, 0, 0), ('personal-token-ip', 'm025-pt-key', 99, 0, 0), ('login-account', 'm025-login-peer', 5, 0, 0)",
    )
    .await
    .expect("expired throttle buckets seed");
    let verdict = crate::db::domains::coordination::check_registration_throttle(
        database,
        node,
        "m025-reg-key",
        1,
        60.0,
        1,
    )
    .await
    .expect("registration throttle ignores expired row");
    assert_eq!(verdict, crate::registration::ThrottleVerdict::Admitted);
    let exceeded = crate::db::domains::coordination::check_registration_throttle(
        database,
        node,
        "m025-reg-key",
        1,
        60.0,
        1,
    )
    .await
    .expect("reset registration row is checked");
    assert_eq!(
        exceeded,
        crate::registration::ThrottleVerdict::Exceeded,
        "the reset registration row is exact"
    );
    let registration_peer = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'registration' AND throttle_key = 'm025-reg-peer' AND expires_at = 0",
        vec![],
    )
    .await
    .expect("registration throttle peer count");
    assert_eq!(
        registration_peer, 1,
        "registration throttle leaves expired peers for the bounded prune"
    );
    assert!(
        crate::db::domains::coordination::login_allowed(
            database,
            node,
            "m025-login-account",
            "m025-login-ip",
            3,
            3,
        )
        .await
        .expect("login throttle ignores expired rows")
    );
    assert!(
        crate::db::domains::coordination::personal_token_allowed(database, node, "m025-pt-key", 1,)
            .await
            .expect("personal token throttle ignores expired row")
    );
    crate::db::domains::coordination::record_login_failure(
        database,
        node,
        "m025-login-account",
        "m025-login-ip",
        LoginThrottlePolicy {
            account_limit: 3,
            ip_limit: 3,
            window_seconds: 60.0,
            bucket_limit: 8,
        },
    )
    .await
    .expect("login failure resets expired rows");
    let account_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm025-login-account'",
        vec![],
    )
    .await
    .expect("login account attempts");
    assert_eq!(
        account_attempts, 1,
        "reusing an expired login account key resets attempts"
    );
    let ip_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-ip' AND throttle_key = 'm025-login-ip'",
        vec![],
    )
    .await
    .expect("login ip attempts");
    assert_eq!(
        ip_attempts, 1,
        "reusing an expired login ip key resets attempts"
    );
    let login_peer = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm025-login-peer' AND attempts = 5 AND expires_at = 0",
        vec![],
    )
    .await
    .expect("login throttle peer count");
    assert_eq!(
        login_peer, 1,
        "login throttle leaves expired peers for the bounded prune"
    );
    fixture_batch(
        database,
        "INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) VALUES ('login-account', 'm025-login-blocked', 3, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION), CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 60), ('personal-token-ip', 'm025-pt-blocked', 1, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION), CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 60)",
    )
    .await
    .expect("active throttle limit fixture seeds");
    assert!(
        !crate::db::domains::coordination::login_allowed(
            database,
            node,
            "m025-login-blocked",
            "m025-login-ip-other",
            3,
            3,
        )
        .await
        .expect("active login limit read")
    );
    assert!(
        !crate::db::domains::coordination::personal_token_allowed(
            database,
            node,
            "m025-pt-blocked",
            1,
        )
        .await
        .expect("active personal token limit read")
    );
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle eviction fixture clears");
    fixture_batch(
        database,
        "INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) VALUES ('login-account', 'm025-throttle-expired', 1, 0, 0), ('login-account', 'm025-throttle-old', 1, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 20, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 60), ('login-ip', 'm025-throttle-new', 1, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 10, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 60)",
    )
    .await
    .expect("throttle eviction fixture seeds");
    crate::db::domains::coordination::record_personal_token_failure(
        database,
        node,
        "m025-throttle-new-key",
        3,
        60.0,
        2,
    )
    .await
    .expect("throttle eviction counts active buckets only");
    let old_throttle = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm025-throttle-old'",
        vec![],
    )
    .await
    .expect("evicted throttle count");
    assert_eq!(
        old_throttle, 0,
        "throttle eviction removes the oldest active bucket"
    );
    let expired_throttle = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm025-throttle-expired' AND expires_at = 0",
        vec![],
    )
    .await
    .expect("expired throttle peer count");
    assert_eq!(
        expired_throttle, 1,
        "throttle eviction never deletes an expired peer"
    );
    let new_throttle = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'personal-token-ip' AND throttle_key = 'm025-throttle-new-key' AND attempts = 1 AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("new throttle row count");
    assert_eq!(
        new_throttle, 1,
        "throttle eviction inserts the new active row"
    );

    // Quota: expired reservation rows do not count toward the hard cap.
    fixture_execute(
        database,
        "INSERT INTO coordination_capacity_permits (cap_kind, cap_key, node_id, node_epoch, slots, created_at, expires_at) VALUES ('quota_reservation', 'account:77:tokens', ?1, ?2, 500, 0, 0), ('quota_reservation', 'account:77:requests', ?1, ?2, 99, 0, 0), ('quota_reservation', 'account:77:cost', ?1, ?2, 500, 0, 0)",
        vec![
            sql::Value::Text(node.to_owned()),
            sql::Value::Integer(node_epoch),
        ],
    )
    .await
    .expect("expired quota rows seed");
    let quota_policy = QuotaPolicy {
        capacity_5h_tokens: Some(100),
        capacity_7d_tokens: Some(100),
        capacity_30d_tokens: Some(100),
        ..QuotaPolicy::default()
    };
    let quota = crate::db::domains::coordination::try_reserve_quota(
        database,
        QuotaReservationInput {
            node_id: node,
            account_id: 77,
            account_name: "m025-expiry-account",
            projected_tokens: 10,
            projected_cost_microdollars: 0,
            weight: 1.0,
            policy: quota_policy,
        },
    )
    .await
    .expect("quota reservation ignores expired rows")
    .expect("expired quota slots must not count toward the hard cap");
    crate::db::domains::coordination::release_quota_permits(database, node, &quota)
        .await
        .expect("quota release");
    let expired_quota_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_capacity_permits WHERE cap_kind = 'quota_reservation' AND cap_key LIKE 'account:77:%' AND expires_at = 0",
        vec![],
    )
    .await
    .expect("expired quota row count");
    assert_eq!(
        expired_quota_rows, 3,
        "hot quota reads leave expired rows for the bounded prune"
    );

    // Bounded prune: every coordination table drains at most one 256-row
    // batch per tick and live rows survive.
    drain_expired_coordination_rows(database).await;
    assert_eq!(
        expired_coordination_counts(database).await,
        [0; 6],
        "the bounded drain clears every expired coordination table"
    );
    fixture_batch(
        database,
        "INSERT INTO coordination_buckets (bucket_kind, bucket_key, tokens, updated_at, expires_at) SELECT 'm025-prune-bucket', 'm025-prune-bucket-' || g, 0, 0, 0 FROM generate_series(1, 300) AS g; INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) SELECT 'm025-prune-throttle', 'm025-prune-throttle-' || g, 1, 0, 0 FROM generate_series(1, 300) AS g; INSERT INTO coordination_raw_body_reservations (principal_key, node_id, node_epoch, bytes, created_at, expires_at) SELECT 'm025-prune-raw-' || g, 'm025-prune-node', 1, 1, 0, 0 FROM generate_series(1, 300) AS g; INSERT INTO coordination_flush_events (node_id, event_kind, event_key, created_at) SELECT 'm025-prune-event-node', 'metrics_flush', 'm025-prune-event-' || g, 0 FROM generate_series(1, 300) AS g; INSERT INTO coordination_leases (lease_kind, lease_key, holder_id, fencing_epoch, expires_at, updated_at) SELECT 'node', 'm025-prune-node-' || g, 'm025-prune-node-' || g, 1, 0, 0 FROM generate_series(1, 300) AS g",
    )
    .await
    .expect("bounded prune fixture seeds");
    crate::db::domains::coordination::seed_expired_capacity_permits_fixture(database, 300)
        .await
        .expect("expired capacity permit fixture seeds");
    let prefix_queries: [(&str, &'static str); 6] = [
        (
            "buckets",
            "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'm025-prune-bucket'",
        ),
        (
            "throttles",
            "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'm025-prune-throttle'",
        ),
        (
            "capacity",
            "SELECT COUNT(*) FROM coordination_capacity_permits WHERE node_id = 'node-expired'",
        ),
        (
            "raw_body",
            "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE principal_key LIKE 'm025-prune-raw-%'",
        ),
        (
            "flush_events",
            "SELECT COUNT(*) FROM coordination_flush_events WHERE node_id = 'm025-prune-event-node'",
        ),
        (
            "node_leases",
            "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'node' AND lease_key LIKE 'm025-prune-node-%'",
        ),
    ];
    for (name, query) in prefix_queries {
        assert_eq!(
            fixture_scalar_i64(database, query, vec![])
                .await
                .expect("seeded prune row count"),
            300,
            "{name} rows seed before the bounded prune"
        );
    }
    let first_removed = crate::db::domains::coordination::prune_expired(database)
        .await
        .expect("first bounded prune");
    assert_eq!(
        first_removed,
        crate::db::domains::coordination::CAPACITY_PRUNE_BATCH,
        "the first prune deletes one bounded capacity batch"
    );
    assert_eq!(first_removed, 256);
    for (name, query) in prefix_queries {
        assert_eq!(
            fixture_scalar_i64(database, query, vec![])
                .await
                .expect("first prune row count"),
            44,
            "{name} drains exactly one 256-row batch per prune tick"
        );
    }
    let second_removed = crate::db::domains::coordination::prune_expired(database)
        .await
        .expect("second bounded prune");
    assert_eq!(
        second_removed, 44,
        "the second prune drains the remaining capacity batch"
    );
    for (name, query) in prefix_queries {
        assert_eq!(
            fixture_scalar_i64(database, query, vec![])
                .await
                .expect("second prune row count"),
            0,
            "{name} drains completely on the second prune tick"
        );
    }
    let third_removed = crate::db::domains::coordination::prune_expired(database)
        .await
        .expect("third bounded prune");
    assert_eq!(
        third_removed, 0,
        "an empty prune reports no capacity removals"
    );
    assert_eq!(
        expired_coordination_counts(database).await,
        [0; 6],
        "prune leaves no expired coordination rows"
    );
    assert!(
        node_lease_row(database, node).await.is_some(),
        "prune preserves the live node lease"
    );
}

async fn coordination_bucket_rows(database: &Database) -> Vec<(String, String, f64, f64, f64)> {
    database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT bucket_kind, bucket_key, tokens, updated_at, expires_at FROM coordination_buckets WHERE bucket_kind IN ('fairness:global', 'fairness:principal') ORDER BY bucket_kind, bucket_key",
            )?;
            let rows = statement.query_map(sql::params![], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, f64>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, f64>(4)?,
                ))
            })?;
            rows.collect::<sql::Result<Vec<_>>>()
        })
        .await
        .expect("coordination bucket rows read")
}

async fn fairness_certification_is_non_consuming(database: &Database) {
    fixture_execute(
        database,
        "DELETE FROM coordination_buckets WHERE bucket_kind IN ('fairness:global', 'fairness:principal')",
        vec![],
    )
    .await
    .expect("fairness bucket reset fixture");
    let coordination = SharedCoordination::start(database.clone())
        .await
        .expect("certification node starts");
    let policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(100),
        global_requests_per_minute: Some(2),
        max_tracked_principals: 8,
    };

    // No bucket rows: the conservative decision declines and creates nothing.
    assert!(
        coordination
            .certify_fairness_global_refusal(policy)
            .await
            .expect("empty-state certification")
            .is_none(),
        "absent buckets must not certify a refusal"
    );
    assert!(
        coordination_bucket_rows(database).await.is_empty(),
        "certification never creates bucket rows"
    );

    // Drain the global bucket through real admissions.
    for index in 0..2 {
        let decision = coordination
            .admit_fairness(policy, Some("m028-certify-member"))
            .await
            .expect("admission consumes the global bucket");
        assert!(
            matches!(decision, AdmissionFairnessDecision::Allowed { .. }),
            "admission {index} should be allowed: {decision:?}"
        );
    }
    let before = coordination_bucket_rows(database).await;
    assert_eq!(before.len(), 2, "one global and one principal bucket exist");
    assert!(
        before.iter().all(
            |(kind, key, ..)| (kind == "fairness:global" && key == "global")
                || (kind == "fairness:principal" && key != "legacy")
        ),
        "unattributed admission created a legacy principal bucket: {before:?}"
    );
    assert!(
        before
            .iter()
            .any(|(kind, _, tokens, ..)| kind == "fairness:global" && *tokens < 1.0),
        "the global bucket is exhausted: {before:?}"
    );

    let certified = coordination
        .certify_fairness_global_refusal(policy)
        .await
        .expect("snapshot certification succeeds")
        .expect("an exhausted global bucket certifies a global refusal");
    match certified {
        AdmissionFairnessDecision::Limited {
            retry_after_seconds,
            scope,
        } => {
            assert_eq!(scope, "global");
            assert!(retry_after_seconds >= 1);
        }
        other => panic!("expected a global limited certification, got {other:?}"),
    }
    let after = coordination_bucket_rows(database).await;
    assert_eq!(
        after, before,
        "certification leaves every bucket token and timestamp unchanged"
    );
    assert!(
        !after
            .iter()
            .any(|(kind, key, ..)| kind == "fairness:principal" && key == "legacy"),
        "certification never creates the legacy principal bucket"
    );

    // Refilling the global bucket above one token makes the certification
    // decline to answer early; the consuming admission remains authoritative.
    let refilled = fixture_execute(
        database,
        "UPDATE coordination_buckets SET updated_at = updated_at - 120.0 WHERE bucket_kind = 'fairness:global' AND bucket_key = 'global'",
        vec![],
    )
    .await
    .expect("global bucket refill fixture");
    assert_eq!(refilled, 1);
    assert!(
        coordination
            .certify_fairness_global_refusal(policy)
            .await
            .expect("refilled certification")
            .is_none(),
        "a refilled global bucket must not certify a refusal"
    );

    // A live principal below one token is a first possible refusal, so the
    // conservative certification declines even when global capacity is empty.
    fixture_execute(database, "DELETE FROM coordination_buckets", vec![])
        .await
        .expect("bucket reset fixture");
    let low_policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(1),
        global_requests_per_minute: Some(1),
        max_tracked_principals: 8,
    };
    let low = coordination
        .admit_fairness(low_policy, Some("m028-certify-low"))
        .await
        .expect("low-capacity admission");
    assert!(matches!(low, AdmissionFairnessDecision::Allowed { .. }));
    assert!(
        coordination
            .certify_fairness_global_refusal(low_policy)
            .await
            .expect("low-principal certification")
            .is_none(),
        "a live principal below one token must keep certification conservative"
    );

    // With the principal healthy again and principal tracking saturated, the
    // conservative certification also declines.
    fixture_execute(
        database,
        "UPDATE coordination_buckets SET tokens = 5.0 WHERE bucket_kind = 'fairness:principal'",
        vec![],
    )
    .await
    .expect("principal tokens fixture");
    let saturated_policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(100),
        global_requests_per_minute: Some(2),
        max_tracked_principals: 1,
    };
    assert!(
        coordination
            .certify_fairness_global_refusal(saturated_policy)
            .await
            .expect("saturated certification")
            .is_none(),
        "a saturated principal table must keep certification conservative"
    );
    let healthy_policy = AdmissionFairnessPolicy {
        max_tracked_principals: 8,
        ..saturated_policy
    };
    assert!(matches!(
        coordination
            .certify_fairness_global_refusal(healthy_policy)
            .await
            .expect("healthy certification"),
        Some(AdmissionFairnessDecision::Limited {
            scope: "global",
            ..
        })
    ));
}

async fn advisory_lock_wait_is_bounded_and_recovers(database: &Database) {
    const NODE_ID: &str = "m028-bounded-lock-node";
    let lock_timeout = fixture_scalar_string(database, "SHOW lock_timeout")
        .await
        .expect("session lock_timeout reads");
    assert_eq!(
        lock_timeout, "5s",
        "runtime PostgreSQL sessions carry the bounded lock timeout"
    );
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("bounded lock wait node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let held_key = crate::db::domains::coordination::fairness_principal_lock_key_for_test(
        "m028-bounded-principal",
    );
    hold_session_lock(&admin, &held_key).await;
    let policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: Some(600),
        max_tracked_principals: 8,
    };
    let started = std::time::Instant::now();
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        crate::db::domains::coordination::admit_fairness(
            database,
            NODE_ID,
            policy,
            Some("m028-bounded-principal"),
        ),
    )
    .await
    .expect("a stalled advisory-lock holder fails the wait within the bounded timeout");
    let elapsed = started.elapsed();
    assert!(
        matches!(outcome, Err(CoordinationStoreError::Database)),
        "the bounded wait fails closed as a database error: {outcome:?}"
    );
    assert!(
        elapsed >= std::time::Duration::from_secs(4),
        "the failed wait is bounded by the five-second session lock_timeout (elapsed: {elapsed:?})"
    );
    release_session_lock(&admin, &held_key).await;
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "a timed-out coordination wait leaves no residual advisory lock"
    );
    let diagnostics = database
        .postgres_pool_diagnostics()
        .expect("PostgreSQL pool diagnostics are available");
    assert_eq!(
        diagnostics.in_use, 0,
        "a bounded lock wait returns its pooled connection"
    );
    let decision = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::admit_fairness(
            database,
            NODE_ID,
            policy,
            Some("m028-bounded-principal"),
        ),
    )
    .await
    .expect("the operation recovers after the holder releases")
    .expect("the recovered operation succeeds");
    assert!(matches!(
        decision,
        AdmissionFairnessDecision::Allowed { .. }
    ));
    drop(admin);
    admin_task.abort();
}

async fn scoped_fairness_locks_allow_independent_principals(database: &Database) {
    const NODE_ID: &str = "m032-fairness-independent-node";
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M032 fairness node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let held_key =
        crate::db::domains::coordination::fairness_principal_lock_key_for_test("m032-principal-a");
    hold_session_lock(&admin, &held_key).await;
    let policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: None,
        max_tracked_principals: 8,
    };
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::admit_fairness(
            &database_for_task,
            NODE_ID,
            policy,
            Some("m032-principal-a"),
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "principal A waits on its scoped fairness key: {pending_query}"
    );
    let independent = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::admit_fairness(
            database,
            NODE_ID,
            policy,
            Some("m032-principal-b"),
        ),
    )
    .await
    .expect("an independent principal is not blocked by principal A fairness lock")
    .expect("independent fairness admission succeeds");
    assert_eq!(
        independent,
        AdmissionFairnessDecision::Allowed {
            remaining: 59,
            scope: "principal",
        }
    );
    release_session_lock(&admin, &held_key).await;
    let waited = tokio::time::timeout(std::time::Duration::from_secs(10), pending)
        .await
        .expect("principal A resumes after its key is released")
        .expect("pending fairness task joins")
        .expect("principal A fairness admission succeeds");
    assert_eq!(
        waited,
        AdmissionFairnessDecision::Allowed {
            remaining: 59,
            scope: "principal",
        }
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "scoped fairness admissions leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_fairness_global_lock_only_binds_configured_limits(database: &Database) {
    const NODE_ID: &str = "m032-fairness-global-node";
    fixture_execute(
        database,
        "DELETE FROM coordination_buckets WHERE bucket_kind IN ('fairness:global', 'fairness:principal')",
        vec![],
    )
    .await
    .expect("fairness bucket fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M032 fairness global node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let global_key = crate::db::domains::coordination::fairness_global_lock_key_for_test();
    hold_session_lock(&admin, &global_key).await;
    let principal_only = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: None,
        max_tracked_principals: 8,
    };
    let without_global = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::admit_fairness(
            database,
            NODE_ID,
            principal_only,
            Some("m032-no-global-principal"),
        ),
    )
    .await
    .expect("a principal-only policy does not wait on the global fairness key")
    .expect("principal-only admission succeeds");
    assert_eq!(
        without_global,
        AdmissionFairnessDecision::Allowed {
            remaining: 59,
            scope: "principal",
        }
    );
    let with_global = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: Some(600),
        max_tracked_principals: 8,
    };
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::admit_fairness(
            &database_for_task,
            NODE_ID,
            with_global,
            Some("m032-with-global-principal"),
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "a configured global limit serializes on the global fairness key: {pending_query}"
    );
    release_session_lock(&admin, &global_key).await;
    let decided = tokio::time::timeout(std::time::Duration::from_secs(10), pending)
        .await
        .expect("global admission resumes after the global key is released")
        .expect("pending global task joins")
        .expect("global admission succeeds");
    assert_eq!(
        decided,
        AdmissionFairnessDecision::Allowed {
            remaining: 59,
            scope: "principal,global",
        }
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "global fairness admissions leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_fairness_gate_bounds_concurrent_new_principals(database: &Database) {
    const NODE_ID: &str = "m032-fairness-gate-node";
    fixture_execute(
        database,
        "DELETE FROM coordination_buckets WHERE bucket_kind IN ('fairness:global', 'fairness:principal')",
        vec![],
    )
    .await
    .expect("fairness bucket fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M032 fairness gate node lease creates");
    let policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: None,
        max_tracked_principals: 1,
    };
    let first = crate::db::domains::coordination::admit_fairness(
        database,
        NODE_ID,
        policy,
        Some("m032-existing-principal"),
    )
    .await
    .expect("existing principal admission succeeds");
    assert!(matches!(
        first,
        AdmissionFairnessDecision::Allowed {
            scope: "principal",
            ..
        }
    ));
    let (admin, admin_task) = scoped_admin_client().await;
    let gate_key = crate::db::domains::coordination::fairness_namespace_gate_key_for_test();
    hold_session_lock(&admin, &gate_key).await;
    let database_for_task = database.clone();
    let first_new = tokio::spawn({
        let database = database_for_task.clone();
        async move {
            crate::db::domains::coordination::admit_fairness(
                &database,
                NODE_ID,
                policy,
                Some("m032-new-principal-a"),
            )
            .await
        }
    });
    let second_new = tokio::spawn(async move {
        crate::db::domains::coordination::admit_fairness(
            &database_for_task,
            NODE_ID,
            policy,
            Some("m032-new-principal-b"),
        )
        .await
    });
    wait_for_pending_advisory_count(&admin, 2).await;
    let existing = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::admit_fairness(
            database,
            NODE_ID,
            policy,
            Some("m032-existing-principal"),
        ),
    )
    .await
    .expect("existing principal does not wait on the fairness namespace gate")
    .expect("existing principal admission succeeds while the gate is held");
    assert!(matches!(
        existing,
        AdmissionFairnessDecision::Allowed {
            scope: "principal",
            ..
        }
    ));
    let active_principals = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'fairness:principal' AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("active fairness principal count");
    assert_eq!(
        active_principals, 1,
        "a gated new principal writes nothing before the gate is released"
    );
    release_session_lock(&admin, &gate_key).await;
    let outcomes = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        (first_new.await, second_new.await)
    })
    .await
    .expect("gated new principals finish after the gate is released");
    for outcome in [
        outcomes.0.expect("first new principal task joins"),
        outcomes.1.expect("second new principal task joins"),
    ] {
        let decision = outcome.expect("gated new principal admission returns a decision");
        assert!(
            matches!(
                decision,
                AdmissionFairnessDecision::Limited {
                    scope: "principal_state_capacity",
                    ..
                }
            ),
            "a new principal beyond tracked capacity is refused: {decision:?}"
        );
    }
    let active_principals = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind = 'fairness:principal' AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("active fairness principal count after gate release");
    assert_eq!(
        active_principals, 1,
        "concurrent first-time principals never exceed max_tracked_principals"
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "gated fairness admissions leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_raw_body_locks_allow_independent_principals(database: &Database) {
    const NODE_ID: &str = "m032-raw-independent-node";
    fixture_batch(database, "DELETE FROM coordination_raw_body_reservations")
        .await
        .expect("raw body fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M032 raw body node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let held_key =
        crate::db::domains::coordination::raw_body_principal_lock_key_for_test("m032-raw-a");
    hold_session_lock(&admin, &held_key).await;
    let database_for_task = database.clone();
    let first = tokio::spawn(async move {
        crate::db::domains::coordination::reserve_raw_body(
            &database_for_task,
            NODE_ID,
            "m032-raw-a",
            64,
            100,
            8,
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "raw body principal A waits on its scoped key: {pending_query}"
    );
    let database_for_task = database.clone();
    let second = tokio::spawn(async move {
        crate::db::domains::coordination::reserve_raw_body(
            &database_for_task,
            NODE_ID,
            "m032-raw-a",
            64,
            100,
            8,
        )
        .await
    });
    wait_for_pending_advisory_count(&admin, 2).await;
    let independent = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::reserve_raw_body(
            database,
            NODE_ID,
            "m032-raw-b",
            64,
            100,
            8,
        ),
    )
    .await
    .expect("an independent raw body principal is not blocked by principal A")
    .expect("independent raw body reservation succeeds")
    .expect("independent raw body reservation fits")
    .expect("independent raw body reservation returns an id");
    let (independent_id, independent_epoch) = independent;
    release_session_lock(&admin, &held_key).await;
    let outcomes = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        (first.await, second.await)
    })
    .await
    .expect("same-principal raw body reservations finish after release");
    let mut allowed = 0usize;
    let mut refused = 0usize;
    for outcome in [
        outcomes.0.expect("first raw body task joins"),
        outcomes.1.expect("second raw body task joins"),
    ] {
        match outcome.expect("same-principal raw body reservation returns an outcome") {
            Ok(Some(_)) => allowed += 1,
            Err(RawBodyBudgetRefusal::Principal) => refused += 1,
            other => panic!("unexpected same-principal raw body outcome: {other:?}"),
        }
    }
    assert_eq!(
        (allowed, refused),
        (1, 1),
        "same-principal reservations serialize exactly and never exceed the ceiling"
    );
    let principal_sum = fixture_scalar_i64(
        database,
        "SELECT CAST(COALESCE(SUM(bytes), 0) AS BIGINT) FROM coordination_raw_body_reservations WHERE principal_key = 'm032-raw-a' AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("raw body principal sum");
    assert_eq!(
        principal_sum, 64,
        "only the winning same-principal reservation is stored"
    );
    let grow_applied = crate::db::domains::coordination::grow_raw_body(
        database,
        NODE_ID,
        independent_id,
        independent_epoch,
        30,
        100,
    )
    .await
    .expect("raw body grow succeeds");
    assert!(matches!(grow_applied, RawBodyGrowOutcome::Applied));
    let grow_refused = crate::db::domains::coordination::grow_raw_body(
        database,
        NODE_ID,
        independent_id,
        independent_epoch,
        7,
        100,
    )
    .await
    .expect("raw body grow returns a refusal");
    assert!(matches!(
        grow_refused,
        RawBodyGrowOutcome::Refused(RawBodyBudgetRefusal::Principal)
    ));
    let wrong_epoch = crate::db::domains::coordination::grow_raw_body(
        database,
        NODE_ID,
        independent_id,
        independent_epoch + 1,
        1,
        100,
    )
    .await
    .expect("wrong-epoch grow returns an outcome");
    assert!(matches!(wrong_epoch, RawBodyGrowOutcome::LeaseLost));
    let wrong_node = crate::db::domains::coordination::grow_raw_body(
        database,
        "m032-raw-wrong-node",
        independent_id,
        independent_epoch,
        1,
        100,
    )
    .await
    .expect("wrong-node grow returns an outcome");
    assert!(matches!(wrong_node, RawBodyGrowOutcome::LeaseLost));
    crate::db::domains::coordination::release_raw_body(database, NODE_ID, independent_id)
        .await
        .expect("raw body release succeeds");
    crate::db::domains::coordination::release_raw_body(database, NODE_ID, independent_id)
        .await
        .expect("raw body release is idempotent");
    let after_release = crate::db::domains::coordination::grow_raw_body(
        database,
        NODE_ID,
        independent_id,
        independent_epoch,
        1,
        100,
    )
    .await
    .expect("released grow returns an outcome");
    assert!(matches!(after_release, RawBodyGrowOutcome::LeaseLost));
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "scoped raw body operations leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_raw_body_gate_bounds_new_principals(database: &Database) {
    const NODE_ID: &str = "m032-raw-gate-node";
    fixture_batch(database, "DELETE FROM coordination_raw_body_reservations")
        .await
        .expect("raw body fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M032 raw gate node lease creates");
    let existing = crate::db::domains::coordination::reserve_raw_body(
        database,
        NODE_ID,
        "m032-raw-existing",
        10,
        100,
        1,
    )
    .await
    .expect("existing raw body principal reservation runs")
    .expect("existing raw body principal reservation fits")
    .expect("existing raw body principal reservation returns an id");
    let (admin, admin_task) = scoped_admin_client().await;
    let gate_key = crate::db::domains::coordination::raw_body_namespace_gate_key_for_test();
    hold_session_lock(&admin, &gate_key).await;
    let database_for_task = database.clone();
    let first_new = tokio::spawn(async move {
        crate::db::domains::coordination::reserve_raw_body(
            &database_for_task,
            NODE_ID,
            "m032-raw-new-a",
            10,
            100,
            1,
        )
        .await
    });
    let database_for_task = database.clone();
    let second_new = tokio::spawn(async move {
        crate::db::domains::coordination::reserve_raw_body(
            &database_for_task,
            NODE_ID,
            "m032-raw-new-b",
            10,
            100,
            1,
        )
        .await
    });
    wait_for_pending_advisory_count(&admin, 2).await;
    let existing_again = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::reserve_raw_body(
            database,
            NODE_ID,
            "m032-raw-existing",
            10,
            100,
            1,
        ),
    )
    .await
    .expect("existing raw body principal does not wait on the namespace gate")
    .expect("existing raw body principal reservation runs")
    .expect("existing raw body principal reservation fits")
    .expect("existing raw body principal reservation returns an id");
    assert_ne!(existing.0, existing_again.0);
    release_session_lock(&admin, &gate_key).await;
    let outcomes = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        (first_new.await, second_new.await)
    })
    .await
    .expect("gated raw body principals finish after the gate is released");
    for outcome in [
        outcomes.0.expect("first raw body principal task joins"),
        outcomes.1.expect("second raw body principal task joins"),
    ] {
        let result = outcome.expect("gated raw body principal reservation returns an outcome");
        assert!(
            matches!(result, Err(RawBodyBudgetRefusal::PrincipalKeyCapacity)),
            "a new raw body principal beyond tracked capacity is refused: {result:?}"
        );
    }
    let active_principals = fixture_scalar_i64(
        database,
        "SELECT COUNT(DISTINCT principal_key) FROM coordination_raw_body_reservations WHERE expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("active raw body principal count");
    assert_eq!(
        active_principals, 1,
        "concurrent first-time raw body principals never exceed max_tracked"
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "gated raw body admissions leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_coordination_cancellation_releases_locks(database: &Database) {
    const NODE_ID: &str = "m032-cancel-node";
    fixture_execute(
        database,
        "DELETE FROM coordination_buckets WHERE bucket_kind IN ('fairness:global', 'fairness:principal')",
        vec![],
    )
    .await
    .expect("fairness bucket fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M032 cancellation node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let node_key = format!("eggpool:node:{NODE_ID}");
    hold_session_lock(&admin, &node_key).await;
    let policy = AdmissionFairnessPolicy {
        requests_per_minute_per_principal: Some(60),
        global_requests_per_minute: Some(600),
        max_tracked_principals: 8,
    };
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::admit_fairness(
            &database_for_task,
            NODE_ID,
            policy,
            Some("m032-cancel-principal"),
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock_shared")
            || pending_query.contains("pg_advisory_lock"),
        "the admission waits after acquiring its keyed session locks: {pending_query}"
    );
    pending.abort();
    let _ = pending.await;
    release_session_lock(&admin, &node_key).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let locks = held_advisory_lock_count(database).await;
            let in_use = database
                .postgres_pool_diagnostics()
                .expect("PostgreSQL pool diagnostics are available")
                .in_use;
            if locks == 0 && in_use == 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a cancelled coordination wait releases its session locks and pooled connection");
    let buckets = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE bucket_kind IN ('fairness:global', 'fairness:principal')",
        vec![],
    )
    .await
    .expect("fairness bucket count after cancellation");
    assert_eq!(
        buckets, 0,
        "a cancelled admission consumes no token and writes no bucket"
    );
    drop(admin);
    admin_task.abort();
}

async fn off_runtime_guard_drops_release_shared_state(database: &Database) {
    let coordination = SharedCoordination::start(database.clone())
        .await
        .expect("off-runtime guard node starts");
    let node_id = coordination.node_id().to_owned();
    let leader = coordination
        .acquire_leader(
            "m028-offruntime-leader",
            crate::coordination::LEADER_LEASE_TTL_SECONDS,
        )
        .await
        .expect("leader acquire")
        .expect("leader lease is available");
    let raw_policy =
        crate::request::resource_budget::RawBodyBudgetPolicy::resolve(true, 1024 * 1024, 8);
    let context = crate::request::resource_budget::RawBodyBudgetContext::new(
        raw_policy,
        Some("m028-offruntime-member"),
    );
    let raw_principal_key = context.shared_principal_key();
    let raw = coordination
        .reserve_raw_body(&context, 512)
        .await
        .expect("raw body reservation")
        .expect("shared raw body reservation fits");
    let quota_policy = QuotaPolicy {
        capacity_5h_tokens: Some(1000),
        capacity_7d_tokens: Some(1000),
        capacity_30d_tokens: Some(1000),
        ..QuotaPolicy::default()
    };
    let quota = coordination
        .try_reserve_quota(1, "acct-a", 10, 0, 1.0, quota_policy)
        .await
        .expect("quota reservation")
        .expect("quota slot fits");

    assert_eq!(
        fixture_scalar_i64(
            database,
            "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = 'm028-offruntime-leader'",
            vec![],
        )
        .await
        .expect("leader row count"),
        1
    );
    assert_eq!(
        fixture_scalar_i64(
            database,
            "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE principal_key = ?1 AND node_id = ?2",
            vec![
                sql::Value::Text(raw_principal_key.clone()),
                sql::Value::Text(node_id.clone()),
            ],
        )
        .await
        .expect("raw body row count"),
        1
    );
    let quota_rows_before = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_capacity_permits WHERE cap_kind = 'quota_reservation' AND node_id = ?1",
        vec![sql::Value::Text(node_id.clone())],
    )
    .await
    .expect("quota permit row count");
    assert!(
        quota_rows_before >= 1,
        "the quota guard holds at least one permit row before its drop"
    );

    std::thread::spawn(move || {
        assert!(
            tokio::runtime::Handle::try_current().is_err(),
            "guard drops run without an ambient Tokio runtime"
        );
        drop(leader);
        drop(raw);
        drop(quota);
    })
    .join()
    .expect("off-runtime guard drop thread joins");

    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let leader_rows = fixture_scalar_i64(
                database,
                "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = 'm028-offruntime-leader'",
                vec![],
            )
            .await
            .expect("leader row count after drop");
            let raw_rows = fixture_scalar_i64(
                database,
                "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE principal_key = ?1 AND node_id = ?2",
                vec![
                    sql::Value::Text(raw_principal_key.clone()),
                    sql::Value::Text(node_id.clone()),
                ],
            )
            .await
            .expect("raw body row count after drop");
            let quota_rows = fixture_scalar_i64(
                database,
                "SELECT COUNT(*) FROM coordination_capacity_permits WHERE cap_kind = 'quota_reservation' AND node_id = ?1",
                vec![sql::Value::Text(node_id.clone())],
            )
            .await
            .expect("quota permit row count after drop");
            if leader_rows == 0 && raw_rows == 0 && quota_rows == 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("captured runtime releases every shared guard off the runtime thread");
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_coordination_concurrent_admission_remains_available() {
    let base_url = env::var("EGGPOOL_TEST_POSTGRES_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| panic!("EGGPOOL_TEST_POSTGRES_URL must be set and non-empty for PostgreSQL coordination tests"));
    let fixture_id = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
    let unique = format!("{}_{}", std::process::id(), fixture_id);
    let schema = format!("eggpool_m007_concurrent_{unique}");
    let url_env = format!("EGGPOOL_TEST_POSTGRES_URL_M007_CONCURRENT_{unique}");
    let admin_config = base_url
        .parse::<tokio_postgres::Config>()
        .expect("test PostgreSQL URL parses");
    let (admin, connection) = admin_config
        .connect(tls_connector())
        .await
        .expect("test PostgreSQL URL connects");
    let connection_task = tokio::spawn(async move {
        let _ = connection.await;
    });
    admin
        .batch_execute(&format!("CREATE SCHEMA \"{schema}\""))
        .await
        .expect("disposable PostgreSQL schema is created");

    let child_result = Command::new(env::current_exe().expect("test executable path"))
        .args([
            "--ignored",
            "--exact",
            "coordination::postgres_tests::postgres_coordination_concurrent_admission_child",
            "--nocapture",
        ])
        .env("EGGPOOL_COORDINATION_TEST_URL_ENV", &url_env)
        .env(&url_env, url_for_schema(&base_url, &schema))
        .output();
    let cleanup_result = admin
        .batch_execute(&format!("DROP SCHEMA \"{schema}\" CASCADE"))
        .await;
    drop(admin);
    connection_task.abort();
    cleanup_result.expect("disposable PostgreSQL schema is dropped");

    let output = child_result.expect("PostgreSQL coordination child process runs");
    assert!(
        output.status.success(),
        "child test failed; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[test]
fn postgres_coordination_concurrent_admission_child() {
    let url_env = env::var("EGGPOOL_COORDINATION_TEST_URL_ENV")
        .unwrap_or_else(|_| panic!("EGGPOOL_COORDINATION_TEST_URL_ENV is required for this EGGPOOL_TEST_POSTGRES_URL subprocess helper"));
    if !env::var(&url_env).is_ok_and(|url| !url.trim().is_empty()) {
        panic!(
            "{url_env} must be set and non-empty for the EGGPOOL_TEST_POSTGRES_URL subprocess helper"
        );
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("PostgreSQL test runtime builds");
    runtime.block_on(async move {
        let open = || DatabaseConfig {
            backend: crate::config::DatabaseBackend::Postgres,
            url_env: Some(url_env.clone()),
            pool_max_connections: 16,
            ..Default::default()
        };
        let first_database = Database::open(open())
            .await
            .expect("first disposable PostgreSQL schema opens");
        let second_database = Database::open(open())
            .await
            .expect("second disposable PostgreSQL schema opens");
        MigrationRunner::new(&first_database)
            .run()
            .await
            .expect("PostgreSQL migrations apply");
        let first = SharedCoordination::start(first_database.clone())
            .await
            .expect("first node starts");
        let second = SharedCoordination::start(second_database.clone())
            .await
            .expect("second node starts");
        let callers = 64usize;

        // Authentication path: every inference request checks the shared
        // personal-token throttle before admission.
        let barrier = Arc::new(tokio::sync::Barrier::new(callers));
        let mut tasks = Vec::with_capacity(callers);
        for index in 0..callers {
            let coordination = if index % 2 == 0 {
                Arc::clone(&first)
            } else {
                Arc::clone(&second)
            };
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                coordination.personal_token_allowed(None).await
            }));
        }
        let mut failures = Vec::new();
        for task in tasks {
            match task.await.expect("concurrent caller task joins") {
                Ok(true) => {}
                Ok(false) => failures.push("personal-token admission throttled".to_owned()),
                Err(error) => failures.push(error.to_string()),
            }
        }
        assert!(
            failures.is_empty(),
            "concurrent personal-token admission failed {}/{callers}: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );

        // Shared fairness buckets: all callers update the same global and
        // principal buckets inside the serialized coordination transaction.
        let fairness_policy = AdmissionFairnessPolicy {
            requests_per_minute_per_principal: Some(100_000),
            global_requests_per_minute: Some(100_000),
            max_tracked_principals: 64,
        };
        let barrier = Arc::new(tokio::sync::Barrier::new(callers));
        let mut tasks = Vec::with_capacity(callers);
        for index in 0..callers {
            let coordination = if index % 2 == 0 {
                Arc::clone(&first)
            } else {
                Arc::clone(&second)
            };
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                coordination
                    .admit_fairness(fairness_policy, Some("member-concurrent"))
                    .await
            }));
        }
        let mut failures = Vec::new();
        for task in tasks {
            match task.await.expect("concurrent fairness task joins") {
                Ok(AdmissionFairnessDecision::Allowed { .. }) => {}
                other => failures.push(format!("{other:?}")),
            }
        }
        assert!(
            failures.is_empty(),
            "concurrent shared fairness failed {}/{callers}: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );

        // Raw-body reservations: same principal and shared reservation table.
        let first_node = first.node_id().to_owned();
        let second_node = second.node_id().to_owned();
        let barrier = Arc::new(tokio::sync::Barrier::new(callers));
        let mut tasks = Vec::with_capacity(callers);
        for index in 0..callers {
            let database = if index % 2 == 0 {
                first_database.clone()
            } else {
                second_database.clone()
            };
            let node_id = if index % 2 == 0 {
                first_node.clone()
            } else {
                second_node.clone()
            };
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                crate::db::domains::coordination::reserve_raw_body(
                    &database,
                    &node_id,
                    "principal-concurrent",
                    1024,
                    1024 * 1024,
                    128,
                )
                .await
            }));
        }
        let mut reservation_ids = std::collections::BTreeSet::new();
        let mut failures = Vec::new();
        for task in tasks {
            match task.await.expect("concurrent raw-body task joins") {
                Ok(Ok(Some((reservation_id, _)))) => {
                    assert!(reservation_ids.insert(reservation_id));
                }
                other => failures.push(format!("{other:?}")),
            }
        }
        assert!(
            failures.is_empty(),
            "concurrent raw-body reservation failed {}/{callers}: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );
        assert_eq!(reservation_ids.len(), callers);

        // Shared capacity: exactly the limit is granted across both nodes,
        // and every refusal is the normal None outcome, never a storage error.
        let barrier = Arc::new(tokio::sync::Barrier::new(callers));
        let mut tasks = Vec::with_capacity(callers);
        for index in 0..callers {
            let database = if index % 2 == 0 {
                first_database.clone()
            } else {
                second_database.clone()
            };
            let node_id = if index % 2 == 0 {
                first_node.clone()
            } else {
                second_node.clone()
            };
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                let keys = [crate::db::domains::coordination::CapacityAcquireKey {
                    cap_kind: "provider".to_owned(),
                    cap_key: "provider-concurrent".to_owned(),
                    slots: 1,
                    limit: 32,
                }];
                crate::db::domains::coordination::acquire_capacity_permits(
                    &database, &node_id, &keys, 30.0,
                )
                .await
            }));
        }
        let mut acquired = 0usize;
        let mut refused = 0usize;
        let mut failures = Vec::new();
        for task in tasks {
            match task.await.expect("concurrent capacity task joins") {
                Ok(Some(_)) => acquired += 1,
                Ok(None) => refused += 1,
                other => failures.push(format!("{other:?}")),
            }
        }
        assert!(
            failures.is_empty(),
            "concurrent shared capacity failed {}/{callers}: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );
        assert_eq!(acquired, 32);
        assert_eq!(refused, 32);

        // Hard quota reservation: exactly ten 10-token requests fit under a
        // 100-token shared cap; the rest are ordinary refusals.
        let quota_policy = QuotaPolicy {
            capacity_5h_tokens: Some(110),
            capacity_7d_tokens: Some(110),
            capacity_30d_tokens: Some(110),
            ..QuotaPolicy::default()
        };
        let barrier = Arc::new(tokio::sync::Barrier::new(callers));
        let mut tasks = Vec::with_capacity(callers);
        for index in 0..callers {
            let database = if index % 2 == 0 {
                first_database.clone()
            } else {
                second_database.clone()
            };
            let node_id = if index % 2 == 0 {
                first_node.clone()
            } else {
                second_node.clone()
            };
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                crate::db::domains::coordination::try_reserve_quota(
                    &database,
                    crate::db::domains::coordination::QuotaReservationInput {
                        node_id: &node_id,
                        account_id: 1,
                        account_name: "acct-concurrent",
                        projected_tokens: 10,
                        projected_cost_microdollars: 0,
                        weight: 1.0,
                        policy: quota_policy,
                    },
                )
                .await
            }));
        }
        let mut permitted = 0usize;
        let mut refused = 0usize;
        let mut failures = Vec::new();
        for task in tasks {
            match task.await.expect("concurrent quota task joins") {
                Ok(Some(_)) => permitted += 1,
                Ok(None) => refused += 1,
                other => failures.push(format!("{other:?}")),
            }
        }
        assert!(
            failures.is_empty(),
            "concurrent shared quota failed {}/{callers}: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );
        assert_eq!(permitted, 10);
        assert_eq!(refused, 54);

        // One deployment-wide leader under concurrent acquisition.
        let barrier = Arc::new(tokio::sync::Barrier::new(callers));
        let mut tasks = Vec::with_capacity(callers);
        for index in 0..callers {
            let coordination = if index % 2 == 0 {
                Arc::clone(&first)
            } else {
                Arc::clone(&second)
            };
            let barrier = Arc::clone(&barrier);
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                coordination
                    .acquire_leader(
                        "concurrent-leader",
                        crate::coordination::LEADER_LEASE_TTL_SECONDS,
                    )
                    .await
            }));
        }
        let mut leaders = Vec::new();
        let mut leader_refusals = 0usize;
        let mut failures = Vec::new();
        for task in tasks {
            match task.await.expect("concurrent leader task joins") {
                Ok(Some(lease)) => {
                    if lease.epoch() != 1 {
                        failures.push(format!("unexpected leader epoch {}", lease.epoch()));
                    } else {
                        leaders.push(lease);
                    }
                }
                Ok(None) => leader_refusals += 1,
                other => failures.push(format!("{other:?}")),
            }
        }
        assert!(
            failures.is_empty(),
            "concurrent leader election failed {}/{callers}: {:?}",
            failures.len(),
            &failures[..failures.len().min(5)]
        );
        assert_eq!(
            leaders.len(),
            callers / 2,
            "one node holds the task and every acquire on that node observes its one lease"
        );
        assert_eq!(leader_refusals, callers / 2);
        for leader in leaders {
            leader.release().await.expect("leader release");
        }

        // A failed serialized command releases its session advisory locks:
        // a wrong-epoch renewal fails closed and the same task kind is then
        // immediately acquirable.
        assert!(matches!(
            crate::db::domains::coordination::renew_leader(
                &second_database,
                second.node_id(),
                "error-cleanup-leader",
                999,
                crate::coordination::LEADER_LEASE_TTL_SECONDS,
            )
            .await,
            Err(CoordinationStoreError::LeaseLost)
        ));
        let acquired = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            first.acquire_leader(
                "error-cleanup-leader",
                crate::coordination::LEADER_LEASE_TTL_SECONDS,
            ),
        )
        .await
        .expect("error cleanup leaves locks acquirable")
        .expect("leader acquire after error cleanup")
        .expect("leader lease is available");
        assert_eq!(acquired.epoch(), 1);
        acquired.release().await.expect("error cleanup leader release");

        // No pooled session retains an advisory lock after all operations.
        let advisory_locks: i64 = first_database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                    crate::db::sql::params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("advisory lock inventory");
        assert_eq!(
            advisory_locks, 0,
            "no coordination session lock is left held in the pool"
        );

        // Cancelling a caller blocked behind a held session lock must release
        // the lock wait cleanly, return the pooled connection, and leave no
        // leader row behind.
        let one_pool_database = Database::open(DatabaseConfig {
            backend: crate::config::DatabaseBackend::Postgres,
            url_env: Some(url_env.clone()),
            pool_max_connections: 1,
            ..Default::default()
        })
        .await
        .expect("single-connection PostgreSQL pool opens");
        let cancel_node = SharedCoordination::start(one_pool_database.clone())
            .await
            .expect("cancellation test node starts");
        let scoped_url = env::var(&url_env).expect("scoped PostgreSQL URL is set");
        let admin_config = scoped_url
            .parse::<tokio_postgres::Config>()
            .expect("scoped PostgreSQL URL parses");
        let (admin, connection) = admin_config
            .connect(tls_connector())
            .await
            .expect("advisory-lock admin connects");
        let connection_task = tokio::spawn(async move {
            let _ = connection.await;
        });
        admin
            .batch_execute(
                "SELECT pg_advisory_lock(hashtextextended('eggpool:leader:cancel-wait', 0))",
            )
            .await
            .expect("test holds the leader lock");
        let cancel_coordination = Arc::clone(&cancel_node);
        let cancelled = tokio::spawn(async move {
            cancel_coordination
                .acquire_leader(
                    "cancel-wait",
                    crate::coordination::LEADER_LEASE_TTL_SECONDS,
                )
                .await
        });
        let mut waiting = false;
        let mut polls = 0usize;
        while polls < 1000 {
            polls += 1;
            let row = admin
                .query_one(
                    "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                    &[],
                )
                .await
                .expect("advisory lock wait inventory");
            if row.get::<_, i64>(0) >= 1 {
                waiting = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(waiting, "cancellation target waits on the held session lock");
        cancelled.abort();
        let _ = cancelled.await;
        admin
            .batch_execute(
                "SELECT pg_advisory_unlock(hashtextextended('eggpool:leader:cancel-wait', 0))",
            )
            .await
            .expect("test releases the leader lock");
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            cancel_node.renew_node_lease(),
        )
        .await
        .expect("cancelled lock wait returns its pooled connection")
        .expect("node lease renew succeeds after cancellation");
        let leaked_leader: i64 = one_pool_database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'leader' AND lease_key = 'cancel-wait'",
                    crate::db::sql::params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("cancelled leader row query");
        assert_eq!(leaked_leader, 0);
        let remaining_locks: i64 = admin
            .query_one(
                "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
                &[],
            )
            .await
            .expect("remaining advisory lock inventory")
            .get(0);
        assert_eq!(
            remaining_locks, 0,
            "cancelled lock wait releases the acquired session lock"
        );
        drop(admin);
        connection_task.abort();
        drop(cancel_node);

        drop(first);
        drop(second);
        first_database
            .close()
            .await
            .expect("first PostgreSQL fixture closes");
        second_database
            .close()
            .await
            .expect("second PostgreSQL fixture closes");
        one_pool_database
            .close()
            .await
            .expect("single-connection PostgreSQL fixture closes");
    });
}

async fn scoped_throttle_held_keys_bound_only_their_subjects(database: &Database) {
    const NODE_ID: &str = "m036-throttle-held-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 held-key node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;

    let held_ip =
        crate::db::domains::coordination::login_ip_throttle_lock_key_for_test("m036-held-ip");
    hold_session_lock(&admin, &held_ip).await;
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::login_allowed(
            &database_for_task,
            NODE_ID,
            "m036-held-ip-account",
            "m036-held-ip",
            5,
            5,
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "a held ip key blocks only that ip subject: {pending_query}"
    );
    let other_ip = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::login_allowed(
            database,
            NODE_ID,
            "m036-other-account",
            "m036-other-ip",
            5,
            5,
        ),
    )
    .await
    .expect("an unrelated IP subject is not blocked by the held IP key")
    .expect("unrelated login check completes");
    assert!(other_ip);
    release_session_lock(&admin, &held_ip).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), pending)
        .await
        .expect("held IP login check resumes after release")
        .expect("held IP login task joins")
        .expect("held IP login check completes");

    let held_registration =
        crate::db::domains::coordination::registration_throttle_lock_key_for_test(
            "m036-held-registration",
        );
    hold_session_lock(&admin, &held_registration).await;
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::check_registration_throttle(
            &database_for_task,
            NODE_ID,
            "m036-held-registration",
            5,
            60.0,
            16,
        )
        .await
    });
    wait_for_pending_advisory_query(&admin).await;
    let other_registration = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::check_registration_throttle(
            database,
            NODE_ID,
            "m036-other-registration",
            5,
            60.0,
            16,
        ),
    )
    .await
    .expect("an unrelated registration key is not blocked by the held key")
    .expect("unrelated registration check completes");
    assert_eq!(
        other_registration,
        crate::registration::ThrottleVerdict::Admitted
    );
    release_session_lock(&admin, &held_registration).await;
    let held_registration_outcome =
        tokio::time::timeout(std::time::Duration::from_secs(10), pending)
            .await
            .expect("held registration check resumes after release")
            .expect("held registration task joins")
            .expect("held registration check completes");
    assert_eq!(
        held_registration_outcome,
        crate::registration::ThrottleVerdict::Admitted
    );

    let held_token = crate::db::domains::coordination::personal_token_throttle_lock_key_for_test(
        "m036-held-token",
    );
    hold_session_lock(&admin, &held_token).await;
    let database_for_task = database.clone();
    let pending = tokio::spawn(async move {
        crate::db::domains::coordination::personal_token_allowed(
            &database_for_task,
            NODE_ID,
            "m036-held-token",
            5,
        )
        .await
    });
    wait_for_pending_advisory_query(&admin).await;
    let other_token = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::personal_token_allowed(
            database,
            NODE_ID,
            "m036-other-token",
            5,
        ),
    )
    .await
    .expect("an unrelated personal-token key is not blocked by the held key")
    .expect("unrelated personal-token check completes");
    assert!(other_token);
    release_session_lock(&admin, &held_token).await;
    let held_token_outcome = tokio::time::timeout(std::time::Duration::from_secs(10), pending)
        .await
        .expect("held personal-token check resumes after release")
        .expect("held personal-token task joins")
        .expect("held personal-token check completes");
    assert!(held_token_outcome);
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "held-key throttle operations leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_throttle_locks_allow_independent_keys(database: &Database) {
    const NODE_ID: &str = "m036-throttle-independent-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 throttle node lease creates");
    let (admin, admin_task) = scoped_admin_client().await;
    let held_account = crate::db::domains::coordination::login_account_throttle_lock_key_for_test(
        "m036-throttle-account-a",
    );
    hold_session_lock(&admin, &held_account).await;
    let policy = crate::db::domains::coordination::LoginThrottlePolicy {
        account_limit: 5,
        ip_limit: 5,
        window_seconds: 60.0,
        bucket_limit: 32,
    };
    let database_for_task = database.clone();
    let blocked_record = tokio::spawn(async move {
        crate::db::domains::coordination::record_login_failure(
            &database_for_task,
            NODE_ID,
            "m036-throttle-account-a",
            "m036-throttle-ip-a",
            policy,
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "same-account login failure waits on its hashed account key: {pending_query}"
    );
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let registration = crate::db::domains::coordination::check_registration_throttle(
            database,
            NODE_ID,
            "m036-independent-registration",
            5,
            60.0,
            8,
        )
        .await
        .expect("independent registration throttle completes");
        assert_eq!(registration, crate::registration::ThrottleVerdict::Admitted);
        let login = crate::db::domains::coordination::login_allowed(
            database,
            NODE_ID,
            "m036-independent-account",
            "m036-independent-ip",
            5,
            5,
        )
        .await
        .expect("independent login check completes");
        assert!(login, "independent login account is admitted");
        crate::db::domains::coordination::record_login_failure(
            database,
            NODE_ID,
            "m036-independent-account",
            "m036-independent-ip",
            policy,
        )
        .await
        .expect("independent login failure records");
        let token_allowed = crate::db::domains::coordination::personal_token_allowed(
            database,
            NODE_ID,
            "m036-independent-token",
            5,
        )
        .await
        .expect("independent personal-token check completes");
        assert!(token_allowed, "independent personal-token key is admitted");
        crate::db::domains::coordination::record_personal_token_failure(
            database,
            NODE_ID,
            "m036-independent-token",
            5,
            60.0,
            16,
        )
        .await
        .expect("independent personal-token failure records");
        crate::db::domains::coordination::clear_login_failures(
            database,
            NODE_ID,
            "m036-independent-clear",
        )
        .await
        .expect("independent clear completes");
    })
    .await
    .expect("unrelated throttle keys are never blocked by the held account key");

    let database_for_task = database.clone();
    let blocked_allowed = tokio::spawn(async move {
        crate::db::domains::coordination::login_allowed(
            &database_for_task,
            NODE_ID,
            "m036-throttle-account-a",
            "m036-throttle-ip-b",
            5,
            5,
        )
        .await
    });
    wait_for_pending_advisory_count(&admin, 2).await;
    release_session_lock(&admin, &held_account).await;
    let outcomes = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        (blocked_record.await, blocked_allowed.await)
    })
    .await
    .expect("same-account throttle operations finish after their key is released");
    outcomes
        .0
        .expect("blocked login failure task joins")
        .expect("blocked login failure records after release");
    assert!(
        outcomes
            .1
            .expect("blocked login check task joins")
            .expect("blocked login check completes after release"),
        "same-account login check reflects the recorded failure below limit"
    );
    let account_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-throttle-account-a'",
        vec![],
    )
    .await
    .expect("same-account attempts");
    assert_eq!(account_attempts, 1);
    let ip_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-ip' AND throttle_key = 'm036-throttle-ip-a'",
        vec![],
    )
    .await
    .expect("same-account ip attempts");
    assert_eq!(ip_attempts, 1);
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "scoped throttle operations leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_throttle_concurrent_limits_are_exact(database: &Database) {
    const NODE_ID: &str = "m036-throttle-limits-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 throttle limits node lease creates");
    let account_policy = crate::db::domains::coordination::LoginThrottlePolicy {
        account_limit: 3,
        ip_limit: 100,
        window_seconds: 60.0,
        bucket_limit: 64,
    };
    let mut tasks = Vec::new();
    for index in 0..8 {
        let database = database.clone();
        tasks.push(tokio::spawn(async move {
            let ip = format!("m036-account-ip-{index}");
            crate::db::domains::coordination::record_login_failure(
                &database,
                NODE_ID,
                "m036-account-concurrent",
                &ip,
                account_policy,
            )
            .await
        }));
    }
    for task in tasks {
        task.await
            .expect("account limit task joins")
            .expect("account limit failure records");
    }
    let account_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-account-concurrent'",
        vec![],
    )
    .await
    .expect("concurrent account attempts");
    assert_eq!(
        account_attempts, 3,
        "concurrent failures across IPs clamp exactly to the account limit"
    );
    let account_admitted = crate::db::domains::coordination::login_allowed(
        database,
        NODE_ID,
        "m036-account-concurrent",
        "m036-account-fresh-ip",
        3,
        100,
    )
    .await
    .expect("account limit login check completes");
    assert!(
        !account_admitted,
        "an account at its concurrent limit is refused on a fresh IP"
    );

    let ip_policy = crate::db::domains::coordination::LoginThrottlePolicy {
        account_limit: 100,
        ip_limit: 2,
        window_seconds: 60.0,
        bucket_limit: 64,
    };
    let mut tasks = Vec::new();
    for index in 0..8 {
        let database = database.clone();
        tasks.push(tokio::spawn(async move {
            let account = format!("m036-ip-account-{index}");
            crate::db::domains::coordination::record_login_failure(
                &database,
                NODE_ID,
                &account,
                "m036-ip-concurrent",
                ip_policy,
            )
            .await
        }));
    }
    for task in tasks {
        task.await
            .expect("ip limit task joins")
            .expect("ip limit failure records");
    }
    let ip_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-ip' AND throttle_key = 'm036-ip-concurrent'",
        vec![],
    )
    .await
    .expect("concurrent ip attempts");
    assert_eq!(
        ip_attempts, 2,
        "concurrent failures across accounts clamp exactly to the ip limit"
    );
    let ip_admitted = crate::db::domains::coordination::login_allowed(
        database,
        NODE_ID,
        "m036-ip-fresh-account",
        "m036-ip-concurrent",
        100,
        2,
    )
    .await
    .expect("ip limit login check completes");
    assert!(
        !ip_admitted,
        "an IP at its concurrent limit is refused for a fresh account"
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "exact concurrent throttle limits leave no residual advisory locks"
    );
}

async fn scoped_throttle_registration_capacity_is_exact(database: &Database) {
    const NODE_ID: &str = "m036-throttle-registration-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 registration node lease creates");
    let mut verdicts = Vec::new();
    for _ in 0..4 {
        verdicts.push(
            crate::db::domains::coordination::check_registration_throttle(
                database,
                NODE_ID,
                "m036-registration-limit",
                3,
                60.0,
                8,
            )
            .await
            .expect("registration limit check completes"),
        );
    }
    assert_eq!(
        verdicts,
        vec![
            crate::registration::ThrottleVerdict::Admitted,
            crate::registration::ThrottleVerdict::Admitted,
            crate::registration::ThrottleVerdict::Admitted,
            crate::registration::ThrottleVerdict::Exceeded,
        ],
        "registration attempts admit exactly the configured limit before refusing"
    );
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("registration capacity fixture clears");
    let mut tasks = Vec::new();
    for index in 0..8 {
        let database = database.clone();
        tasks.push(tokio::spawn(async move {
            let key = format!("m036-registration-capacity-{index}");
            crate::db::domains::coordination::check_registration_throttle(
                &database, NODE_ID, &key, 5, 60.0, 3,
            )
            .await
        }));
    }
    let mut admitted = 0usize;
    let mut at_capacity = 0usize;
    for task in tasks {
        match task
            .await
            .expect("registration capacity task joins")
            .expect("registration capacity check completes")
        {
            crate::registration::ThrottleVerdict::Admitted => admitted += 1,
            crate::registration::ThrottleVerdict::AtCapacity => at_capacity += 1,
            crate::registration::ThrottleVerdict::Exceeded => {
                panic!("a new registration key is not exceeded")
            }
        }
    }
    assert_eq!(
        (admitted, at_capacity),
        (3, 5),
        "concurrent new registration keys admit exactly the bucket capacity"
    );
    let active = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'registration' AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("active registration count");
    assert_eq!(
        active, 3,
        "concurrent registration capacity never exceeds the bucket limit"
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "registration capacity checks leave no residual advisory locks"
    );
}

async fn scoped_throttle_gate_blocks_new_keys_not_existing(database: &Database) {
    const NODE_ID: &str = "m036-throttle-gate-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 throttle gate node lease creates");
    let policy = crate::db::domains::coordination::LoginThrottlePolicy {
        account_limit: 5,
        ip_limit: 5,
        window_seconds: 60.0,
        bucket_limit: 32,
    };
    crate::db::domains::coordination::record_login_failure(
        database,
        NODE_ID,
        "m036-login-gate-existing",
        "m036-login-gate-existing-ip",
        policy,
    )
    .await
    .expect("existing login throttle row seeds");
    let first_registration = crate::db::domains::coordination::check_registration_throttle(
        database,
        NODE_ID,
        "m036-reg-gate-existing",
        5,
        60.0,
        2,
    )
    .await
    .expect("existing registration throttle seeds");
    assert_eq!(
        first_registration,
        crate::registration::ThrottleVerdict::Admitted
    );

    let (admin, admin_task) = scoped_admin_client().await;
    let registration_gate =
        crate::db::domains::coordination::registration_bucket_throttle_gate_key_for_test();
    hold_session_lock(&admin, &registration_gate).await;
    let database_for_task = database.clone();
    let first_new_registration = tokio::spawn(async move {
        crate::db::domains::coordination::check_registration_throttle(
            &database_for_task,
            NODE_ID,
            "m036-reg-gate-new-a",
            5,
            60.0,
            2,
        )
        .await
    });
    let database_for_task = database.clone();
    let second_new_registration = tokio::spawn(async move {
        crate::db::domains::coordination::check_registration_throttle(
            &database_for_task,
            NODE_ID,
            "m036-reg-gate-new-b",
            5,
            60.0,
            2,
        )
        .await
    });
    wait_for_pending_advisory_count(&admin, 2).await;
    let existing_registration = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::check_registration_throttle(
            database,
            NODE_ID,
            "m036-reg-gate-existing",
            5,
            60.0,
            2,
        ),
    )
    .await
    .expect("an existing registration key does not wait on the bucket gate")
    .expect("existing registration check completes while the gate is held");
    assert_eq!(
        existing_registration,
        crate::registration::ThrottleVerdict::Admitted
    );
    release_session_lock(&admin, &registration_gate).await;
    let outcomes = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        (first_new_registration.await, second_new_registration.await)
    })
    .await
    .expect("gated registration keys finish after the gate is released");
    let mut admitted = 0usize;
    let mut at_capacity = 0usize;
    for outcome in [
        outcomes
            .0
            .expect("first new registration task joins")
            .expect("first new registration check completes"),
        outcomes
            .1
            .expect("second new registration task joins")
            .expect("second new registration check completes"),
    ] {
        match outcome {
            crate::registration::ThrottleVerdict::Admitted => admitted += 1,
            crate::registration::ThrottleVerdict::AtCapacity => at_capacity += 1,
            crate::registration::ThrottleVerdict::Exceeded => {
                panic!("a new registration key is not exceeded")
            }
        }
    }
    assert_eq!(
        (admitted, at_capacity),
        (1, 1),
        "gated new registration keys respect exact bucket capacity"
    );

    let login_gate = crate::db::domains::coordination::login_bucket_throttle_gate_key_for_test();
    hold_session_lock(&admin, &login_gate).await;
    let database_for_task = database.clone();
    let pending_login = tokio::spawn(async move {
        crate::db::domains::coordination::record_login_failure(
            &database_for_task,
            NODE_ID,
            "m036-login-gate-new",
            "m036-login-gate-new-ip",
            policy,
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "a new login key waits on the login bucket gate: {pending_query}"
    );
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        crate::db::domains::coordination::record_login_failure(
            database,
            NODE_ID,
            "m036-login-gate-existing",
            "m036-login-gate-existing-ip",
            policy,
        ),
    )
    .await
    .expect("existing login keys do not wait on the bucket gate")
    .expect("existing login failure records while the gate is held");
    let existing_attempts = fixture_scalar_i64(
        database,
        "SELECT attempts FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-login-gate-existing'",
        vec![],
    )
    .await
    .expect("existing login attempts");
    assert_eq!(existing_attempts, 2);
    release_session_lock(&admin, &login_gate).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), pending_login)
        .await
        .expect("gated login failure finishes after the gate is released")
        .expect("gated login failure task joins")
        .expect("gated login failure records");
    let new_login_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-login-gate-new' AND attempts = 1 AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("new login row count");
    assert_eq!(new_login_rows, 1);
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "gated throttle operations leave no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}

async fn scoped_throttle_eviction_preserves_capacity_and_order(database: &Database) {
    const NODE_ID: &str = "m036-throttle-eviction-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 throttle eviction node lease creates");
    fixture_batch(
        database,
        "INSERT INTO coordination_throttles (throttle_kind, throttle_key, attempts, window_started, expires_at) VALUES ('login-account', 'm036-evict-expired', 1, 0, 0), ('login-account', 'm036-evict-old', 1, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 20, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 60), ('login-ip', 'm036-evict-newer', 1, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) - 10, CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION) + 60)",
    )
    .await
    .expect("throttle eviction fixture seeds");
    crate::db::domains::coordination::record_personal_token_failure(
        database,
        NODE_ID,
        "m036-evict-inserted",
        5,
        60.0,
        2,
    )
    .await
    .expect("evicting throttle insert succeeds");
    let old_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-evict-old'",
        vec![],
    )
    .await
    .expect("evicted old bucket count");
    assert_eq!(old_rows, 0, "the oldest active bucket is evicted");
    let newer_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-ip' AND throttle_key = 'm036-evict-newer'",
        vec![],
    )
    .await
    .expect("newer active bucket count");
    assert_eq!(newer_rows, 1, "a newer active bucket is kept");
    let expired_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-evict-expired' AND expires_at = 0",
        vec![],
    )
    .await
    .expect("expired peer bucket count");
    assert_eq!(
        expired_rows, 1,
        "eviction never deletes an expired peer row"
    );
    let inserted_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'personal-token-ip' AND throttle_key = 'm036-evict-inserted' AND attempts = 1 AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("inserted evicting bucket count");
    assert_eq!(inserted_rows, 1);

    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("concurrent eviction fixture clears");
    let mut tasks = Vec::new();
    for index in 0..8 {
        let database = database.clone();
        tasks.push(tokio::spawn(async move {
            let key = format!("m036-evict-concurrent-{index}");
            crate::db::domains::coordination::record_personal_token_failure(
                &database, NODE_ID, &key, 5, 60.0, 3,
            )
            .await
        }));
    }
    for task in tasks {
        task.await
            .expect("concurrent eviction task joins")
            .expect("concurrent eviction failure records");
    }
    let active = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind IN ('login-account', 'login-ip', 'personal-token-ip') AND expires_at > CAST(EXTRACT(EPOCH FROM clock_timestamp()) AS DOUBLE PRECISION)",
        vec![],
    )
    .await
    .expect("active login bucket count");
    assert_eq!(
        active, 3,
        "concurrent new keys under the gate never exceed bucket capacity"
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "eviction throttle operations leave no residual advisory locks"
    );
}

async fn scoped_throttle_clear_is_account_scoped_and_fenced(database: &Database) {
    const NODE_ID: &str = "m036-throttle-clear-node";
    fixture_batch(database, "DELETE FROM coordination_throttles")
        .await
        .expect("throttle fixture clears");
    crate::db::domains::coordination::renew_node_lease(database, NODE_ID)
        .await
        .expect("M036 throttle clear node lease creates");
    let policy = crate::db::domains::coordination::LoginThrottlePolicy {
        account_limit: 5,
        ip_limit: 5,
        window_seconds: 60.0,
        bucket_limit: 32,
    };
    crate::db::domains::coordination::record_login_failure(
        database,
        NODE_ID,
        "m036-clear-account",
        "m036-clear-ip",
        policy,
    )
    .await
    .expect("clear target login failure records");
    crate::db::domains::coordination::record_login_failure(
        database,
        NODE_ID,
        "m036-clear-other",
        "m036-clear-other-ip",
        policy,
    )
    .await
    .expect("clear peer login failure records");
    crate::db::domains::coordination::record_personal_token_failure(
        database,
        NODE_ID,
        "m036-clear-account",
        5,
        60.0,
        32,
    )
    .await
    .expect("clear target personal-token failure records");
    let (admin, admin_task) = scoped_admin_client().await;
    let held = crate::db::domains::coordination::login_account_throttle_lock_key_for_test(
        "m036-clear-account",
    );
    hold_session_lock(&admin, &held).await;
    let database_for_task = database.clone();
    let pending_clear = tokio::spawn(async move {
        crate::db::domains::coordination::clear_login_failures(
            &database_for_task,
            NODE_ID,
            "m036-clear-account",
        )
        .await
    });
    let pending_query = wait_for_pending_advisory_query(&admin).await;
    assert!(
        pending_query.contains("pg_advisory_lock"),
        "clear waits on the account throttle key: {pending_query}"
    );
    release_session_lock(&admin, &held).await;
    tokio::time::timeout(std::time::Duration::from_secs(10), pending_clear)
        .await
        .expect("clear finishes after its account key is released")
        .expect("pending clear task joins")
        .expect("clear succeeds");
    let account_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-clear-account'",
        vec![],
    )
    .await
    .expect("cleared account row count");
    assert_eq!(account_rows, 0, "clear removes the matching login account");
    let ip_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-ip' AND throttle_key = 'm036-clear-ip'",
        vec![],
    )
    .await
    .expect("clear ip row count");
    assert_eq!(ip_rows, 1, "clear never removes a login IP row");
    let peer_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-clear-other'",
        vec![],
    )
    .await
    .expect("clear peer row count");
    assert_eq!(peer_rows, 1, "clear leaves other account rows intact");
    let token_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'personal-token-ip' AND throttle_key = 'm036-clear-account'",
        vec![],
    )
    .await
    .expect("clear personal-token row count");
    assert_eq!(
        token_rows, 1,
        "clear never removes a personal-token row with the same key text"
    );
    assert!(matches!(
        crate::db::domains::coordination::clear_login_failures(
            database,
            "m036-clear-missing-node",
            "m036-clear-other",
        )
        .await,
        Err(crate::db::domains::coordination::CoordinationStoreError::LeaseLost)
    ));
    let peer_rows = fixture_scalar_i64(
        database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE throttle_kind = 'login-account' AND throttle_key = 'm036-clear-other'",
        vec![],
    )
    .await
    .expect("clear peer row count after missing lease");
    assert_eq!(
        peer_rows, 1,
        "a lease-lost clear deletes nothing and fails closed"
    );
    assert_eq!(
        held_advisory_lock_count(database).await,
        0,
        "clear leaves no residual advisory locks"
    );
    drop(admin);
    admin_task.abort();
}
