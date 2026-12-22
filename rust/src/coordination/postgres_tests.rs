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
        .env("EGGPOOL_M007_TEST_URL_ENV", &url_env)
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
    let url_env = env::var("EGGPOOL_M007_TEST_URL_ENV")
        .unwrap_or_else(|_| panic!("EGGPOOL_M007_TEST_URL_ENV is required for this EGGPOOL_TEST_POSTGRES_URL subprocess helper"));
    let scoped_url = env::var(&url_env)
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| panic!("{url_env} must be set and non-empty for the EGGPOOL_TEST_POSTGRES_URL subprocess helper"));
    assert!(!scoped_url.trim().is_empty());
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

async fn capacity_permits_are_exact(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let permit = first
        .try_acquire_capacity("account", "acct-a", 1, 2, 60.0)
        .await
        .expect("capacity acquire")
        .expect("first slot is admitted");
    let other = second
        .try_acquire_capacity("account", "acct-a", 1, 2, 60.0)
        .await
        .expect("capacity acquire")
        .expect("second slot is admitted");
    assert!(
        first
            .try_acquire_capacity("account", "acct-a", 1, 2, 60.0)
            .await
            .expect("capacity acquire")
            .is_none(),
        "the fleet-wide cap refuses a third slot"
    );
    // One node's release frees exactly one slot for every node.
    let permit_id = permit.permit_id;
    permit
        .coordination
        .release_capacity(permit_id)
        .await
        .expect("permit release");
    let replacement = second
        .try_acquire_capacity("account", "acct-a", 1, 2, 60.0)
        .await
        .expect("capacity acquire");
    assert!(replacement.is_some(), "a released slot is reusable");
    let _ = other;
}

async fn capacity_permits_expire_in_database_time(database: &Database) {
    let (first, second) = two_nodes(database).await;
    let permit = first
        .try_acquire_capacity("provider", "provider-a", 1, 1, 60.0)
        .await
        .expect("capacity acquire")
        .expect("first slot is admitted");
    assert!(
        second
            .try_acquire_capacity("provider", "provider-a", 1, 1, 60.0)
            .await
            .expect("capacity acquire")
            .is_none()
    );
    let permit_id = permit.permit_id;
    crate::db::domains::coordination::expire_capacity_permit_fixture(database, permit_id)
        .await
        .expect("permit expiry fixture update");
    // The expired row is removed and its slot becomes reclaimable without
    // any node-local lease cache participating in the decision.
    let replacement = second
        .try_acquire_capacity("provider", "provider-a", 1, 1, 60.0)
        .await
        .expect("capacity acquire");
    assert!(replacement.is_some(), "an expired permit is reclaimable");
    let _ = replacement;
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
