//! M009 prepaid ledger integration tests.
//!
//! These cover the public ledger surface: a grant, an operator adjustment, the
//! reconciliation view, the member view, and the posting history. The
//! admission split, the finalization debit, and the expiry pass are internal
//! to the crate and are covered by `billing::write_path_tests`, which executes
//! those statements against a migrated database.

use std::path::Path;

use eggpool::{
    billing::{BillingError, ledger},
    db::{Database, DatabaseConfig, MigrationRunner},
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
