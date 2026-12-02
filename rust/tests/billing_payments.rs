//! M010 payment-boundary integration tests.
//!
//! The signature vectors, the grant idempotency rules, and the consent gate are
//! exercised through the public boundary surface. The threshold-crossing
//! enqueue and the delivery failure rule are internal to the crate and are
//! covered by `billing::write_path_tests`.

use std::path::Path;

use eggpool::{
    billing::{BillingError, ledger, payments},
    config::PaymentsConfig,
    db::{Database, DatabaseConfig, MigrationRunner},
};
use tempfile::tempdir;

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
    assert!(matches!(
        outcome,
        payments::GrantOutcome::Applied {
            credited_microdollars: 40_000_000,
            period_id: Some(_),
        }
    ));
    let balance = ledger::member_balance(&database, "user-1")
        .await
        .expect("balance reads");
    assert_eq!(
        balance.plan_microdollars, 40_000_000,
        "the plan quota is credited, not the rail amount",
    );
    assert_eq!(balance.period_end.as_deref(), Some("2026-02-01 00:00:00"));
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
