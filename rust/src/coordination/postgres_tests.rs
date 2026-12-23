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
use crate::db::sql::OptionalExtension;
use crate::db::{Database, DatabaseConfig, MigrationRunner};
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
        capacity_permit_inputs_are_rejected(&database).await;
        capacity_permits_do_not_collide_with_quota(&database).await;
        visibility_revisions_are_shared(&database).await;
        leader_lease_is_single_and_fenced(&database).await;
        flush_events_are_node_scoped(&database).await;
        durable_hard_quota_reservations_are_exact(&database).await;
        database.close().await.expect("PostgreSQL fixture closes");
    });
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
        0,
        "the dead node's permit is removed once it stops counting"
    );
    assert_eq!(
        capacity_row_count(database, second.node_id()).await,
        1,
        "cleanup leaves the live permit"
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
    let (first, second) = two_nodes(database).await;
    let lease = first
        .acquire_leader("catalog_refresh", 300.0)
        .await
        .expect("leader acquire")
        .expect("first node leads");
    assert_eq!(lease.epoch(), 1);
    assert!(
        second
            .acquire_leader("catalog_refresh", 300.0)
            .await
            .expect("leader acquire")
            .is_none(),
        "only one leader holds a global task"
    );
    // Expire the lease through database time state, not a process sleep.
    crate::db::domains::coordination::expire_leader_lease_fixture(database, "catalog_refresh")
        .await
        .expect("leader lease expiry fixture update");
    let takeover = second
        .acquire_leader("catalog_refresh", 300.0)
        .await
        .expect("leader acquire")
        .expect("a waiting node takes over after expiry");
    assert_eq!(takeover.epoch(), 2);
    assert!(
        matches!(lease.verify().await, Err(CoordinationError::LeaseLost)),
        "the paused old leader is fenced by the new epoch"
    );
    lease
        .release()
        .await
        .expect("fenced lease release is harmless");
    takeover.release().await.expect("leader release");
    assert!(
        first
            .acquire_leader("catalog_refresh", 300.0)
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
