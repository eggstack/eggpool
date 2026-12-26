//! M010 payment-boundary integration tests.
//!
//! The signature vectors, the grant idempotency rules, and the consent gate are
//! exercised through the public boundary surface. The threshold-crossing
//! enqueue and the delivery failure rule are internal to the crate and are
//! covered by `billing::write_path_tests`.

use std::{path::Path, sync::Arc, time::Duration};

use eggpool::{
    Config,
    billing::{BillingError, ledger, payments},
    config::PaymentsConfig,
    db::{Database, DatabaseConfig, MigrationRunner},
    identity,
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{ServerRuntime, ServerRuntimeHandle, ShutdownReason},
};
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn open_migrated_database(path: &Path) -> Database {
    let database = Database::open(DatabaseConfig {
        path: path.to_string_lossy().into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("payment database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("payment schema migrates");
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
                "INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars) VALUES ('plan-1', 'Team', 20000000, 40000000)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("payment fixture inserts");
}

fn config() -> PaymentsConfig {
    PaymentsConfig {
        checkout_base_url: "https://billing.example.test/checkout".to_owned(),
        signing_key: Some("test-signing-key".into()),
        grant_token: Some("operator-credential".into()),
        topup_url: "https://billing.example.test/topup".to_owned(),
        max_amount_microdollars: 50_000_000,
        ..PaymentsConfig::default()
    }
}

/// Read the signed parameters back out of a checkout URL.
///
/// The account and plan identifiers used here need no percent encoding, so the
/// query can be split directly; the signing form is what is under test.
fn parameters(url: &str) -> payments::CheckoutParameters {
    let query = url.split_once('?').expect("the url carries a query").1;
    let mut fields = std::collections::BTreeMap::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').expect("a key and a value");
        fields.insert(key.to_owned(), value.to_owned());
    }
    payments::CheckoutParameters {
        account_id: fields["account"].clone(),
        purpose: payments::CheckoutPurpose::parse(&fields["purpose"]).expect("a known purpose"),
        plan_id: fields["plan"].clone(),
        amount_microdollars: fields["amount"].parse().expect("an integer amount"),
        issued_at: fields["issued"].parse().expect("an issued instant"),
        expires_at: fields["expires"].parse().expect("an expiry instant"),
        signature: fields["sig"].clone(),
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_checkout_link_verifies_tampering_fails_and_it_expires() {
    let config = config();
    let issued = 1_700_000_000;
    let url = payments::checkout_url(
        &config,
        "user-1",
        payments::CheckoutPurpose::Topup,
        "",
        20_000_000,
        issued,
    )
    .expect("a signed link is built");
    let parsed = parameters(&url);
    assert_eq!(parsed.account_id, "user-1");
    assert_eq!(parsed.amount_microdollars, 20_000_000);
    assert!(parsed.expires_at > parsed.issued_at);
    assert!(
        payments::verify_checkout(&config, &parsed, issued + 1),
        "a fresh link verifies",
    );

    let mut tampered = parsed.clone();
    tampered.amount_microdollars += 1;
    assert!(
        !payments::verify_checkout(&config, &tampered, issued + 1),
        "a changed amount breaks the signature",
    );
    assert!(
        !payments::verify_checkout(&config, &parsed, parsed.expires_at + 1),
        "a link stops verifying at its expiry",
    );
    let mut foreign = parsed.clone();
    foreign.account_id = "user-2".to_owned();
    assert!(
        !payments::verify_checkout(&config, &foreign, issued + 1),
        "the account is inside the signature",
    );

    let above_ceiling = payments::checkout_url(
        &config,
        "user-1",
        payments::CheckoutPurpose::Topup,
        "",
        60_000_000,
        issued,
    );
    assert!(
        matches!(above_ceiling, Err(BillingError::InvalidPayment)),
        "an amount above the ceiling is refused before signing",
    );

    let unconfigured = PaymentsConfig::default();
    let unavailable = payments::checkout_url(
        &unconfigured,
        "user-1",
        payments::CheckoutPurpose::Topup,
        "",
        20_000_000,
        issued,
    );
    assert!(
        matches!(unavailable, Err(BillingError::PaymentsUnavailable)),
        "an absent signing key signs nothing",
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_credit_grant_is_idempotent_on_the_operator_reference() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("payments.sqlite3")).await;
    seed(&database).await;
    let ceiling = config().max_amount_microdollars;

    let grant = |amount: i64, reference: &str| payments::CreditGrantPayload {
        reference: reference.to_owned(),
        account_id: "user-1".to_owned(),
        amount_microdollars: amount,
        purpose: "topup".to_owned(),
        plan_id: None,
        period_start: None,
        period_end: None,
    };

    let applied = payments::apply_credit_grant(&database, grant(20_000_000, "rail-1"), ceiling)
        .await
        .expect("the first confirmation applies");
    assert!(matches!(
        applied,
        payments::GrantOutcome::Applied {
            credited_microdollars: 20_000_000,
            period_id: None,
        }
    ));
    let balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(balance.prepaid_microdollars, 20_000_000);

    let replay = payments::apply_credit_grant(&database, grant(20_000_000, "rail-1"), ceiling)
        .await
        .expect("a replay answers");
    assert_eq!(replay, payments::GrantOutcome::Replayed);
    let after_replay = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(after_replay.prepaid_microdollars, 20_000_000);

    let conflict =
        payments::apply_credit_grant(&database, grant(30_000_000, "rail-1"), ceiling).await;
    assert!(matches!(conflict, Err(BillingError::GrantConflict)));
    let after_conflict = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(after_conflict.prepaid_microdollars, 20_000_000);

    for (amount, reference) in [
        (0, "rail-2"),
        (60_000_000, "rail-3"),
        (20_000_001, "rail-4"),
    ] {
        let refused =
            payments::apply_credit_grant(&database, grant(amount, reference), ceiling).await;
        assert!(
            matches!(refused, Err(BillingError::InvalidPayment)),
            "a non-whole, zero, or above-ceiling amount is refused",
        );
    }
    let unknown = payments::apply_credit_grant(
        &database,
        payments::CreditGrantPayload {
            account_id: "user-9".to_owned(),
            ..grant(20_000_000, "rail-5")
        },
        ceiling,
    )
    .await;
    assert!(matches!(unknown, Err(BillingError::UnknownAccountOrPlan)));
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_plan_grant_opens_the_rail_period_and_posts_the_frozen_quota() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("payments.sqlite3")).await;
    seed(&database).await;
    let ceiling = config().max_amount_microdollars;

    let outcome = payments::apply_credit_grant(
        &database,
        payments::CreditGrantPayload {
            reference: "rail-plan-1".to_owned(),
            account_id: "user-1".to_owned(),
            amount_microdollars: 20_000_000,
            purpose: "plan".to_owned(),
            plan_id: Some("plan-1".to_owned()),
            period_start: Some("2026-01-01 00:00:00".to_owned()),
            period_end: Some("2026-02-01 00:00:00".to_owned()),
        },
        ceiling,
    )
    .await
    .expect("the plan confirmation applies");
    let period_id = match outcome {
        payments::GrantOutcome::Applied {
            credited_microdollars: 40_000_000,
            period_id: Some(period_id),
        } => period_id,
        other => panic!("the plan confirmation applies the frozen quota: {other:?}"),
    };
    let balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(
        balance.plan_microdollars, 40_000_000,
        "the plan quota is credited, not the rail amount",
    );
    assert_eq!(balance.period_end.as_deref(), Some("2026-02-01 00:00:00"));

    let before_replay = database
        .call({
            let period_id = period_id.clone();
            move |connection| {
                let posting_state = connection.query_row(
                    "SELECT COUNT(*), COALESCE(SUM(amount_microdollars), 0)
                     FROM billing_ledger_postings
                     WHERE source_kind = 'payment' AND source_id = 'rail-plan-1'
                       AND bucket = 'plan_allowance' AND kind = 'grant'",
                    [],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )?;
                let period_count = connection.query_row(
                    "SELECT COUNT(*) FROM billing_plan_periods WHERE rail_reference = 'rail-plan-1'",
                    [],
                    |row| row.get(0),
                )?;
                let audit_count = connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit
                     WHERE actor_id = 'operator-billing' AND action = 'billing_plan_grant'
                       AND target_kind = 'billing_plan_period' AND target_id = ?1",
                    [&period_id],
                    |row| row.get(0),
                )?;
                Ok((posting_state, period_count, audit_count))
            }
        })
        .await
        .expect("plan grant posting, period, and audit snapshot");
    assert_eq!(before_replay, ((1, 40_000_000), 1, 1));

    let replay = payments::apply_credit_grant(
        &database,
        payments::CreditGrantPayload {
            reference: "rail-plan-1".to_owned(),
            account_id: "user-1".to_owned(),
            amount_microdollars: 20_000_000,
            purpose: "plan".to_owned(),
            plan_id: Some("plan-1".to_owned()),
            period_start: Some("2026-01-01 00:00:00".to_owned()),
            period_end: Some("2026-02-01 00:00:00".to_owned()),
        },
        ceiling,
    )
    .await
    .expect("same-reference, same-amount plan replay succeeds");
    assert_eq!(replay, payments::GrantOutcome::Replayed);

    let conflict = payments::apply_credit_grant(
        &database,
        payments::CreditGrantPayload {
            reference: "rail-plan-1".to_owned(),
            account_id: "user-1".to_owned(),
            amount_microdollars: 30_000_000,
            purpose: "plan".to_owned(),
            plan_id: Some("plan-1".to_owned()),
            period_start: Some("2026-01-01 00:00:00".to_owned()),
            period_end: Some("2026-02-01 00:00:00".to_owned()),
        },
        ceiling,
    )
    .await;
    assert!(
        matches!(conflict, Err(BillingError::GrantConflict)),
        "a changed rail amount must map to HTTP 409, not successful replay",
    );

    let after_conflict = database
        .call({
            let period_id = period_id.clone();
            move |connection| {
                let posting_state = connection.query_row(
                    "SELECT COUNT(*), COALESCE(SUM(amount_microdollars), 0)
                     FROM billing_ledger_postings
                     WHERE source_kind = 'payment' AND source_id = 'rail-plan-1'
                       AND bucket = 'plan_allowance' AND kind = 'grant'",
                    [],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )?;
                let period_count = connection.query_row(
                    "SELECT COUNT(*) FROM billing_plan_periods WHERE rail_reference = 'rail-plan-1'",
                    [],
                    |row| row.get(0),
                )?;
                let audit_count = connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit
                     WHERE actor_id = 'operator-billing' AND action = 'billing_plan_grant'
                       AND target_kind = 'billing_plan_period' AND target_id = ?1",
                    [&period_id],
                    |row| row.get(0),
                )?;
                Ok((posting_state, period_count, audit_count))
            }
        })
        .await
        .expect("post-conflict plan grant posting, period, and audit snapshot");
    assert_eq!(after_conflict, before_replay, "409 refusal writes nothing");
    let after_conflict_balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads after conflicting plan confirmation");
    assert_eq!(after_conflict_balance.plan_microdollars, 40_000_000);
    assert_eq!(after_conflict_balance.prepaid_microdollars, 0);
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_plan_grant_replay_uses_the_frozen_posting_after_plan_terms_change() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("payments.sqlite3")).await;
    seed(&database).await;
    let ceiling = config().max_amount_microdollars;
    let payload = |amount: i64| payments::CreditGrantPayload {
        reference: "rail-plan-replay".to_owned(),
        account_id: "user-1".to_owned(),
        amount_microdollars: amount,
        purpose: "plan".to_owned(),
        plan_id: Some("plan-1".to_owned()),
        period_start: Some("2026-01-01 00:00:00".to_owned()),
        period_end: Some("2026-02-01 00:00:00".to_owned()),
    };

    let applied = payments::apply_credit_grant(&database, payload(20_000_000), ceiling)
        .await
        .expect("the plan confirmation applies");
    assert!(matches!(
        applied,
        payments::GrantOutcome::Applied {
            credited_microdollars: 40_000_000,
            period_id: Some(_),
        }
    ));

    database
        .call(|connection| {
            connection.execute(
                "UPDATE commercial_plans
                 SET price_microdollars = 30000000, grant_microdollars = 60000000
                 WHERE id = 'plan-1'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("plan terms change after the sale");

    let replayed = payments::apply_credit_grant(&database, payload(20_000_000), ceiling)
        .await
        .expect("a replay answers from the frozen period");
    assert_eq!(replayed, payments::GrantOutcome::Replayed);
    let balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(
        balance.plan_microdollars, 40_000_000,
        "changed plan terms never reprice a frozen grant"
    );

    let conflict = payments::apply_credit_grant(&database, payload(30_000_000), ceiling).await;
    assert!(
        matches!(conflict, Err(BillingError::GrantConflict)),
        "a changed rail amount still conflicts with the frozen period price"
    );
    let postings: (i64, i64) = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*), COALESCE(SUM(amount_microdollars), 0)
                 FROM billing_ledger_postings
                 WHERE account_id = 'user-1' AND source_kind = 'payment'
                   AND source_id = 'rail-plan-replay'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
        .expect("grant posting snapshot reads");
    assert_eq!(postings, (1, 40_000_000));
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn prepaid_first_preference_requires_acknowledgement_and_a_bounded_duration() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("payments.sqlite3")).await;
    seed(&database).await;
    let service = ledger::BillingService::new(database.clone());

    for minutes in [Some(0), Some(1441)] {
        let invalid = service
            .set_spend_preference(
                "user-1",
                "user-1",
                ledger::SpendPreference::PrepaidFirst,
                minutes,
                true,
            )
            .await;
        assert!(matches!(invalid, Err(BillingError::InvalidAmount)));
    }
    let unacknowledged = service
        .set_spend_preference(
            "user-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            Some(15),
            false,
        )
        .await;
    assert!(matches!(unacknowledged, Err(BillingError::ConsentRequired)));
    let impersonated = service
        .set_spend_preference(
            "admin-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            Some(15),
            true,
        )
        .await;
    assert!(matches!(impersonated, Err(BillingError::InvalidAmount)));

    let state = service
        .set_spend_preference(
            "user-1",
            "user-1",
            ledger::SpendPreference::PrepaidFirst,
            Some(1440),
            true,
        )
        .await
        .expect("acknowledged maximum burst writes");
    assert_eq!(state.preference, ledger::SpendPreference::PrepaidFirst);
    assert_eq!(state.effective_order, ledger::SpendOrder::PrepaidFirst);
    assert!(state.until.is_some());
    assert!(state.acknowledged_at.is_some());

    let (stored_until, stored_ack, audit_count): (Option<String>, Option<String>, i64) = database
        .call(|connection| {
            let (until, acknowledged) = connection.query_row(
                "SELECT spend_preference_until, spend_preference_acknowledged_at
                 FROM billing_account_settings WHERE account_id = 'user-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let audit_count = connection.query_row(
                "SELECT COUNT(*) FROM user_admin_audit
                 WHERE action = 'billing_spend_preference_update' AND target_id = 'user-1'",
                [],
                |row| row.get(0),
            )?;
            Ok((until, acknowledged, audit_count))
        })
        .await
        .expect("preference storage and audit read");
    assert_eq!(stored_until, state.until);
    assert_eq!(stored_ack, state.acknowledged_at);
    assert_eq!(audit_count, 1, "refused writes leave no audit rows");
    let _ = database.close().await;
}

#[tokio::test(flavor = "current_thread")]
async fn automatic_top_up_needs_current_consent_and_a_reenable_cannot_bypass_it() {
    let directory = tempdir().expect("temporary directory");
    let database = open_migrated_database(&directory.path().join("payments.sqlite3")).await;
    seed(&database).await;
    let ceiling = config().max_amount_microdollars;

    let refused = payments::set_auto_topup(
        &database,
        "user-1",
        true,
        Some(20_000_000),
        Some(5_000_000),
        ceiling,
        "user-1",
    )
    .await;
    assert!(
        matches!(refused, Err(BillingError::ConsentRequired)),
        "enabling without consent is refused",
    );
    assert!(
        !payments::member_consent(&database, "user-1")
            .await
            .expect("consent reads")
    );

    payments::record_consent(&database, "user-1", "user-1", "accepted")
        .await
        .expect("consent records");
    assert!(
        payments::member_consent(&database, "user-1")
            .await
            .expect("consent reads")
    );

    payments::set_auto_topup(
        &database,
        "user-1",
        true,
        Some(20_000_000),
        Some(5_000_000),
        ceiling,
        "user-1",
    )
    .await
    .expect("consent is current, so enabling is allowed");
    let balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert!(balance.auto_topup_enabled);
    assert_eq!(balance.auto_topup_amount_microdollars, Some(20_000_000));
    assert_eq!(balance.auto_topup_threshold_microdollars, Some(5_000_000));

    // A ceiling below the requested amount is refused by the setter, so the
    // bound is enforced at the boundary rather than only in the surface.
    let too_large = payments::set_auto_topup(
        &database,
        "user-1",
        true,
        Some(60_000_000),
        Some(5_000_000),
        ceiling,
        "user-1",
    )
    .await;
    assert!(matches!(too_large, Err(BillingError::InvalidPayment)));

    // The failure rule disables the feature; an operator can restore it only
    // while the member's consent is still current.
    database
        .call(|connection| {
            connection.execute(
                "UPDATE billing_account_settings SET auto_topup_enabled = 0
                  WHERE account_id = 'user-1'",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("the failure rule writes");
    payments::reenable_auto_topup(&database, "user-1", "admin-1")
        .await
        .expect("an operator can re-enable with current consent");
    let reenabled = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert!(reenabled.auto_topup_enabled);
    let _ = database.close().await;
}

const MEMBER_PASSWORD: &str = "M014 member password for tests";
const ADMIN_PASSWORD: &str = "M014 admin password for tests";

struct MemberHttpFixture {
    _directory: tempfile::TempDir,
    database: Database,
    first_member_id: String,
    second_member_id: String,
    address: std::net::SocketAddr,
    handle: ServerRuntimeHandle,
    task: tokio::task::JoinHandle<()>,
}

async fn member_http_fixture() -> MemberHttpFixture {
    let directory = tempdir().expect("member HTTP directory");
    let database = open_migrated_database(&directory.path().join("member-http.sqlite3")).await;
    identity::mark_fresh_uninitialized(&database)
        .await
        .expect("identity is uninitialized");
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .expect("bootstrap administrator");
    identity::enable_managed(&database, &admin.id)
        .await
        .expect("managed identity enables");
    for username in ["member-one", "member-two"] {
        identity::create_member_without_profile(
            &database,
            &admin.id,
            username,
            "M014 temporary member password",
        )
        .await
        .expect("member fixture creates");
        identity::reset_password(&database, username, MEMBER_PASSWORD)
            .await
            .expect("member fixture password is ready");
    }
    let users = identity::list_users(&database)
        .await
        .expect("member fixture users list");
    let first_member_id = users
        .iter()
        .find(|user| user.username == "member-one")
        .expect("first member exists")
        .id
        .clone();
    let second_member_id = users
        .iter()
        .find(|user| user.username == "member-two")
        .expect("second member exists")
        .id
        .clone();
    ledger::BillingService::new(database.clone())
        .set_spend_preference(
            &second_member_id,
            &second_member_id,
            ledger::SpendPreference::PrepaidFirst,
            None,
            true,
        )
        .await
        .expect("second member preference is isolated fixture state");

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let mut config = Config::default();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.billing.allowance_accounting = true;
    config.models.startup_refresh = false;
    let candidate =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "billing-member-ui".into(), 1)
            .await
            .expect("member runtime generation");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfer"),
    ));
    process
        .install_initial_tasks((*manager).clone(), &config)
        .await
        .expect("runtime tasks install");
    let runtime = ServerRuntime::new(process, manager, config);
    let handle = runtime.handle();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("loopback listener binds");
    let address = listener.local_addr().expect("listener address reads");
    let task = tokio::spawn(async move {
        let _ = runtime.serve_listener(listener).await;
    });
    MemberHttpFixture {
        _directory: directory,
        database,
        first_member_id,
        second_member_id,
        address,
        handle,
        task,
    }
}

async fn http_request(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
) -> String {
    request_with_provenance(address, method, path, body, cookies, None, None).await
}

async fn browser_form_post(
    address: std::net::SocketAddr,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: &str,
    referer: &str,
) -> String {
    request_with_provenance(
        address,
        "POST",
        path,
        body,
        cookies,
        Some(origin),
        Some(referer),
    )
    .await
}

async fn request_with_provenance(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &str,
    cookies: Option<&str>,
    origin: Option<&str>,
    referer: Option<&str>,
) -> String {
    let mut stream = TcpStream::connect(address)
        .await
        .expect("connect to member HTTP fixture");
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    if !body.is_empty() {
        request.push_str(&format!(
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    if let Some(cookies) = cookies {
        request.push_str(&format!("Cookie: {cookies}\r\n"));
    }
    if let Some(origin) = origin {
        request.push_str(&format!("Origin: {origin}\r\n"));
    }
    if let Some(referer) = referer {
        request.push_str(&format!("Referer: {referer}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write member HTTP request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("read member HTTP response");
    response
}

fn response_status(response: &str) -> u16 {
    response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .expect("HTTP status is present")
}

fn response_body(response: &str) -> &str {
    response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .expect("HTTP response has a body boundary")
}

fn cookie(response: &str, name: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            let (header, value) = line.split_once(':')?;
            if !header.eq_ignore_ascii_case("set-cookie") {
                return None;
            }
            value
                .trim()
                .split(';')
                .next()?
                .strip_prefix(&format!("{name}="))
                .map(str::to_owned)
        })
        .expect("session cookie is set")
}

fn session_pair(response: &str) -> (String, String, String) {
    let session = cookie(response, "eggpool_session");
    let csrf = cookie(response, "eggpool_csrf");
    let cookies = format!("eggpool_session={session}; eggpool_csrf={csrf}");
    (session, csrf, cookies)
}

async fn member_login(fixture: &MemberHttpFixture, username: &str) -> (String, String, String) {
    let origin = format!("http://{}", fixture.address);
    let response = browser_form_post(
        fixture.address,
        "/login",
        &format!("username={username}&password=M014+member+password+for+tests"),
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert_eq!(response_status(&response), 303);
    session_pair(&response)
}

async fn admin_login(fixture: &MemberHttpFixture) -> (String, String, String) {
    let origin = format!("http://{}", fixture.address);
    let response = browser_form_post(
        fixture.address,
        "/login",
        "username=admin&password=M014+admin+password+for+tests",
        None,
        &origin,
        &format!("{origin}/login"),
    )
    .await;
    assert_eq!(response_status(&response), 303, "{response}");
    session_pair(&response)
}

/// Row counts for billing state keyed to an administrator account.
async fn admin_billing_row_counts(database: &Database) -> (i64, i64, i64) {
    database
        .call(|connection| {
            Ok((
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_account_settings
                     WHERE account_id IN (SELECT id FROM users WHERE role = 'admin')",
                    [],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_payment_consent
                     WHERE account_id IN (SELECT id FROM users WHERE role = 'admin')",
                    [],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit
                     WHERE target_id IN (SELECT id FROM users WHERE role = 'admin')
                       AND action IN ('billing_overflow_update',
                                      'billing_spend_preference_update',
                                      'billing_auto_topup_update')",
                    [],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
        .expect("admin billing row counts read")
}

async fn stop_member_server(fixture: MemberHttpFixture) {
    fixture.handle.request_shutdown(ShutdownReason::Requested);
    tokio::time::timeout(Duration::from_secs(10), fixture.task)
        .await
        .expect("member server shuts down")
        .expect("member server task joins");
    fixture
        .database
        .close()
        .await
        .expect("member database closes");
}

#[tokio::test(flavor = "current_thread")]
async fn member_spend_order_posts_each_state_refuses_missing_ack_and_keeps_legacy_equivalence() {
    let fixture = member_http_fixture().await;
    let origin = format!("http://{}", fixture.address);
    let (session, csrf, cookies) = member_login(&fixture, "member-one").await;
    let session_only = format!("eggpool_session={session}");

    let plan_only = browser_form_post(
        fixture.address,
        "/account/billing/spend-order",
        &format!("preference=plan_only&csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&plan_only), 303);
    let state = ledger::BillingService::new(fixture.database.clone())
        .spend_preference(&fixture.first_member_id)
        .await
        .expect("plan-only state reads");
    assert_eq!(state.preference, ledger::SpendPreference::PlanOnly);
    assert_eq!(state.effective_order, ledger::SpendOrder::PlanFirst);
    assert!(
        !ledger::member_balance(&fixture.database, &fixture.first_member_id)
            .await
            .expect("plan-only overflow fact reads")
            .overflow_enabled
    );

    let unacknowledged = browser_form_post(
        fixture.address,
        "/account/billing/spend-order",
        &format!("preference=prepaid_first&minutes=15&csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&unacknowledged), 400);
    assert_eq!(
        ledger::BillingService::new(fixture.database.clone())
            .spend_preference(&fixture.first_member_id)
            .await
            .expect("refused preference leaves state readable")
            .preference,
        ledger::SpendPreference::PlanOnly,
    );

    let missing_csrf_cookie = browser_form_post(
        fixture.address,
        "/account/billing/spend-order",
        &format!("preference=auto&csrf={csrf}"),
        Some(&session_only),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&missing_csrf_cookie), 403);

    let prepaid_first = browser_form_post(
        fixture.address,
        "/account/billing/spend-order",
        &format!("preference=prepaid_first&minutes=15&acknowledged=on&csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&prepaid_first), 303);
    let state = ledger::BillingService::new(fixture.database.clone())
        .spend_preference(&fixture.first_member_id)
        .await
        .expect("prepaid-first state reads");
    assert_eq!(state.preference, ledger::SpendPreference::PrepaidFirst);
    assert_eq!(state.effective_order, ledger::SpendOrder::PrepaidFirst);
    assert!(state.until.is_some());
    assert!(state.acknowledged_at.is_some());

    let automatic = browser_form_post(
        fixture.address,
        "/account/billing/spend-order",
        &format!("preference=auto&csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&automatic), 303);
    assert_eq!(
        ledger::BillingService::new(fixture.database.clone())
            .spend_preference(&fixture.first_member_id)
            .await
            .expect("automatic state reads")
            .preference,
        ledger::SpendPreference::Auto,
    );

    let legacy_enabled = browser_form_post(
        fixture.address,
        "/account/billing/overflow",
        &format!("enabled=on&csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&legacy_enabled), 303);
    let enabled_state = ledger::BillingService::new(fixture.database.clone())
        .spend_preference(&fixture.first_member_id)
        .await
        .expect("legacy-enabled state reads");
    assert_eq!(enabled_state.preference, ledger::SpendPreference::Auto);
    assert_eq!(enabled_state.effective_order, ledger::SpendOrder::PlanFirst);

    let legacy_disabled = browser_form_post(
        fixture.address,
        "/account/billing/overflow",
        &format!("csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&legacy_disabled), 303);
    let disabled_state = ledger::BillingService::new(fixture.database.clone())
        .spend_preference(&fixture.first_member_id)
        .await
        .expect("legacy-disabled state reads");
    assert_eq!(disabled_state.preference, ledger::SpendPreference::PlanOnly);
    assert_eq!(
        disabled_state.effective_order,
        ledger::SpendOrder::PlanFirst
    );
    assert!(
        !ledger::member_balance(&fixture.database, &fixture.first_member_id)
            .await
            .expect("legacy overflow fact reads")
            .overflow_enabled
    );

    let audit_counts: (i64, i64) = fixture
        .database
        .call({
            let member_id = fixture.first_member_id.clone();
            move |connection| {
                Ok((
                    connection.query_row(
                        "SELECT COUNT(*) FROM user_admin_audit
                         WHERE action = 'billing_spend_preference_update' AND target_id = ?1",
                        [&member_id],
                        |row| row.get(0),
                    )?,
                    connection.query_row(
                        "SELECT COUNT(*) FROM user_admin_audit
                         WHERE action = 'billing_overflow_update' AND target_id = ?1",
                        [&member_id],
                        |row| row.get(0),
                    )?,
                ))
            }
        })
        .await
        .expect("member preference audit counts read");
    assert_eq!(audit_counts, (3, 2), "refused writes add no audit row");
    stop_member_server(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn member_billing_page_shows_warning_and_expiry_without_leaking_another_members_state() {
    let fixture = member_http_fixture().await;
    let (_, _, first_cookies) = member_login(&fixture, "member-one").await;
    let first_page = http_request(
        fixture.address,
        "GET",
        "/my-account",
        "",
        Some(&first_cookies),
    )
    .await;
    assert_eq!(response_status(&first_page), 200);
    let first_body = response_body(&first_page);
    assert!(first_body.contains("/account/billing/spend-order"));
    assert!(first_body.contains("Prepaid is charged at the API price"));
    assert!(first_body.contains("same work may therefore cost more"));
    assert!(first_body.contains("unused plan allowance untouched"));
    assert!(first_body.contains("free model consumes neither source"));
    assert!(first_body.contains("value=\"auto\" selected"));
    assert!(!first_body.contains("value=\"prepaid_first\" selected"));

    fixture
        .database
        .call({
            let member_id = fixture.first_member_id.clone();
            let other_id = fixture.second_member_id.clone();
            move |connection| {
                connection.execute(
                    "UPDATE billing_account_settings
                     SET spend_preference = 'plan_only', spend_preference_until = NULL,
                         spend_preference_acknowledged_at = NULL, overflow_enabled = 0
                     WHERE account_id = ?1",
                    [&member_id],
                )?;
                connection.execute(
                    "UPDATE billing_account_settings
                     SET spend_preference_until = datetime('now', '-1 second')
                     WHERE account_id = ?1",
                    [&other_id],
                )?;
                Ok(())
            }
        })
        .await
        .expect("member display-isolation states prepare");

    let (_, _, second_cookies) = member_login(&fixture, "member-two").await;
    let second_page = http_request(
        fixture.address,
        "GET",
        "/my-account",
        "",
        Some(&second_cookies),
    )
    .await;
    assert_eq!(response_status(&second_page), 200);
    let second_body = response_body(&second_page);
    assert!(second_body.contains("Plan allowance first (burst ended)"));
    assert!(second_body.contains("The prepaid-first burst ended at "));
    assert!(second_body.contains("Prepaid is charged at the API price"));
    assert!(second_body.contains("value=\"prepaid_first\" selected"));
    assert!(!second_body.contains("value=\"plan_only\" selected"));
    stop_member_server(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn member_money_surfaces_stay_reachable_without_widening_administration() {
    let fixture = member_http_fixture().await;
    let origin = format!("http://{}", fixture.address);
    let (_, csrf, cookies) = member_login(&fixture, "member-one").await;

    // The legacy overflow write is the pre-existing member money surface the
    // member authorization allowlist must keep reachable. A 403 here means the
    // middleware refuses a member before the handler, not that the write is
    // administrative.
    let disables_overflow = browser_form_post(
        fixture.address,
        "/account/billing/overflow",
        &format!("csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(
        response_status(&disables_overflow),
        303,
        "a member must reach the member overflow write"
    );
    assert!(
        !ledger::member_balance(&fixture.database, &fixture.first_member_id)
            .await
            .expect("balance reads after the overflow write")
            .overflow_enabled,
        "the member write must land, not merely redirect"
    );

    let enables_overflow = browser_form_post(
        fixture.address,
        "/account/billing/overflow",
        &format!("enabled=on&csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(response_status(&enables_overflow), 303);
    assert!(
        ledger::member_balance(&fixture.database, &fixture.first_member_id)
            .await
            .expect("balance reads after the restored overflow write")
            .overflow_enabled
    );

    // The same arm must not hand a member an administrative billing write.
    let admin_write = browser_form_post(
        fixture.address,
        "/admin/billing/grant",
        &format!("csrf={csrf}"),
        Some(&cookies),
        &origin,
        &format!("{origin}/my-account"),
    )
    .await;
    assert_eq!(
        response_status(&admin_write),
        403,
        "the member allowlist arm must not widen administrative billing"
    );

    stop_member_server(fixture).await;
}

#[tokio::test(flavor = "current_thread")]
async fn administrator_account_page_and_member_money_writes_enforce_the_member_role() {
    let fixture = member_http_fixture().await;
    let origin = format!("http://{}", fixture.address);
    let (_, csrf, cookies) = admin_login(&fixture).await;
    assert_eq!(
        admin_billing_row_counts(&fixture.database).await,
        (0, 0, 0),
        "the administrator starts with no member billing rows"
    );

    // With accounting enabled an administrator keeps the console and never
    // queries the member-only spend preference behind the billing panel.
    let page = http_request(fixture.address, "GET", "/my-account", "", Some(&cookies)).await;
    assert_eq!(response_status(&page), 200, "{page}");
    let body = response_body(&page);
    assert!(body.contains("Signed in as admin"), "{body}");
    assert!(
        !body.contains("/account/billing/"),
        "an administrator sees no member billing form: {body}"
    );

    let posts = [
        (
            "/account/billing/overflow",
            format!("enabled=on&csrf={csrf}"),
        ),
        (
            "/account/billing/spend-order",
            format!("preference=auto&csrf={csrf}"),
        ),
        (
            "/account/billing/topup",
            format!("amount_dollars=5&csrf={csrf}"),
        ),
        (
            "/account/billing/plan",
            format!("plan_id=missing-plan&csrf={csrf}"),
        ),
        (
            "/account/billing/consent",
            format!("accepted=on&csrf={csrf}"),
        ),
        (
            "/account/billing/auto-topup",
            format!("enabled=on&amount_dollars=5&threshold_dollars=2&csrf={csrf}"),
        ),
    ];
    for (path, form) in posts {
        let response = browser_form_post(
            fixture.address,
            path,
            &form,
            Some(&cookies),
            &origin,
            &format!("{origin}/my-account"),
        )
        .await;
        assert_eq!(
            response_status(&response),
            403,
            "{path} must refuse a non-member session: {response}"
        );
        assert!(
            response_body(&response).contains("Member access required."),
            "{path} must name the member boundary: {response}"
        );
    }

    assert_eq!(
        admin_billing_row_counts(&fixture.database).await,
        (0, 0, 0),
        "refused member money writes leave no consent, settings, or audit row"
    );
    stop_member_server(fixture).await;
}
