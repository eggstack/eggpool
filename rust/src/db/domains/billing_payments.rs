//! The operator payment boundary: signed checkout, credit grants, consent, and
//! auto top-up.
//!
//! EggPool never holds a payment instrument, a cardholder datum, or a processor
//! credential. A browser is sent to the operator's service with a short-lived
//! signed link; money becomes balance only when that service presents an
//! authenticated grant naming its own payment reference (ADR-0015 decision 4).
//!
//! Nothing here runs on the request path. A top-up that cannot be requested
//! leaves the balance unchanged and never fails a request.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::billing::BillingError;
use crate::billing::ledger::{Bucket, PostingKind, RAIL_REFERENCE_MAX};
pub use crate::billing::payments::{
    CheckoutParameters, CheckoutPurpose, CreditGrantPayload, GRANT_PAYLOAD_MAX, GrantOutcome,
    PAYMENT_ACTOR, TERMS_VERSION, TopupDeliveryClient, checkout_payload, checkout_url,
    credential_matches, hmac_sha256, run_topup_pass, verify_checkout,
};
use crate::billing::payments::{DueTopup, MICRODOLLARS_PER_DOLLAR, TopupClass};

use crate::db::domains::billing_ledger as ledger;
use crate::db::{
    Database,
    contract::{ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingPaymentsOperation {
    ApplyCreditGrant,
    RecordConsent,
    MemberConsent,
    SetAutoTopup,
    MaybeEnqueueTopup,
    ReadDueTopups,
    DisableAutoTopup,
    RecordTopupResult,
    TopupAdminRows,
    ReenableAutoTopup,
}
impl BillingPaymentsOperation {
    pub const ALL: &'static [Self] = &[
        Self::ApplyCreditGrant,
        Self::RecordConsent,
        Self::MemberConsent,
        Self::SetAutoTopup,
        Self::MaybeEnqueueTopup,
        Self::ReadDueTopups,
        Self::DisableAutoTopup,
        Self::RecordTopupResult,
        Self::TopupAdminRows,
        Self::ReenableAutoTopup,
    ];
}
pub const fn billing_payments_operation_spec(operation: BillingPaymentsOperation) -> OperationSpec {
    use BillingPaymentsOperation::*;
    match operation {
        MemberConsent | ReadDueTopups | TopupAdminRows => OperationSpec {
            name: match operation {
                MemberConsent => "billing_payments.member_consent",
                ReadDueTopups => "billing_payments.read_due_topups",
                TopupAdminRows => "billing_payments.topup_admin_rows",
                _ => "billing_payments.read",
            },
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ApplyCreditGrant => OperationSpec {
            name: "billing_payments.apply_credit_grant",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "idx_billing_ledger_postings_source unique index is the payment rail replay key",
                    "idx_billing_plan_periods_rail_reference unique index is the plan replay key",
                    "same-amount replay is a no-op; changed-amount conflict precedes posting, period, audit, or balance writes",
                ],
            },
        },
        RecordConsent => OperationSpec {
            name: "billing_payments.record_consent",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "billing_payment_consent(account_id, terms_version) unique key prevents duplicate consent rows",
                    "consent record is atomic",
                ],
            },
        },
        SetAutoTopup | ReenableAutoTopup | DisableAutoTopup => OperationSpec {
            name: match operation {
                SetAutoTopup => "billing_payments.set_auto_topup",
                ReenableAutoTopup => "billing_payments.reenable_auto_topup",
                _ => "billing_payments.disable_auto_topup",
            },
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock account settings and check current consent in command",
                    "settings transition and required audit row are atomic",
                ],
            },
        },
        MaybeEnqueueTopup => OperationSpec {
            name: "billing_payments.maybe_enqueue_topup",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "billing_topup_requests unique (account_id, posting_id) prevents duplicate crossing enqueue",
                ],
            },
        },
        RecordTopupResult => OperationSpec {
            name: "billing_payments.record_topup_result",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional pending-state transition; result and disable audit are atomic",
                ],
            },
        },
    }
}

fn account_exists(connection: &sql::Connection<'_>, account_id: &str) -> Result<bool, sql::Error> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1)",
        [account_id],
        |row| row.get(0),
    )
}

/// Apply one authenticated credit confirmation.
///
/// Same reference and same amount is a successful no-op; the same reference
/// with a different amount is a conflict and posts nothing. A plan credits the
/// plan's frozen quota, never the amount the rail charged, because the quota is
/// what the plan promises.
pub async fn apply_credit_grant(
    database: &Database,
    payload: CreditGrantPayload,
    max_amount_microdollars: i64,
) -> Result<GrantOutcome, BillingError> {
    let CreditGrantPayload {
        reference,
        account_id,
        amount_microdollars,
        purpose,
        plan_id,
        period_start,
        period_end,
    } = payload;
    let purpose = CheckoutPurpose::parse(purpose.trim()).ok_or(BillingError::InvalidPayment)?;
    if reference.trim().is_empty()
        || reference.len() > RAIL_REFERENCE_MAX
        || account_id.trim().is_empty()
        || amount_microdollars <= 0
        || amount_microdollars > max_amount_microdollars
        || amount_microdollars % MICRODOLLARS_PER_DOLLAR != 0
    {
        return Err(BillingError::InvalidPayment);
    }
    match purpose {
        CheckoutPurpose::Topup => {
            let account_id = account_id.clone();
            let reference = reference.clone();
            database.sql_transaction_by_name("billing_payments.apply_credit_grant",move |connection| {
                    let guard = ledger::lock_account_guard(connection, &account_id)?;
                    if !guard.exists() {
                        return Ok(Err(BillingError::UnknownAccountOrPlan));
                    }
                    let existing_query = format!(
                        "SELECT amount_microdollars FROM billing_ledger_postings
                         WHERE account_id = ?1 AND source_kind = 'payment' AND source_id = ?2
                           AND bucket = 'prepaid' AND kind = 'topup'{}",
                        connection.row_lock_clause()
                    );
                    let existing: Option<i64> = connection
                        .query_row(&existing_query, params![account_id, reference], |row| row.get(0))
                        .optional()?;
                    if let Some(credited) = existing {
                        if credited == amount_microdollars {
                            return Ok(Ok(GrantOutcome::Replayed));
                        }
                        return Ok(Err(BillingError::GrantConflict));
                    }
                    let posted = guard.insert_posting(
                        connection,
                        Bucket::Prepaid,
                        PostingKind::Topup,
                        amount_microdollars,
                        "payment",
                        &reference,
                        None,
                        None,
                        Some(PAYMENT_ACTOR),
                    )?;
                    if posted.is_none() {
                        let raced_amount: Option<i64> = connection
                            .query_row(
                                "SELECT amount_microdollars FROM billing_ledger_postings
                                 WHERE account_id = ?1 AND source_kind = 'payment' AND source_id = ?2
                                   AND bucket = 'prepaid' AND kind = 'topup'",
                                params![account_id, reference],
                                |row| row.get(0),
                            )
                            .optional()?;
                        if raced_amount == Some(amount_microdollars) {
                            return Ok(Ok(GrantOutcome::Replayed));
                        }
                        return Ok(Err(BillingError::GrantConflict));
                    }
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                         VALUES (?1, 'billing_credit_grant', 'billing_payment', ?2, datetime('now'))",
                        params![PAYMENT_ACTOR, reference],
                    )?;
                    Ok(Ok(GrantOutcome::Applied {
                        period_id: None,
                        credited_microdollars: amount_microdollars,
                    }))
                })
                .await?
        }
        CheckoutPurpose::Plan => {
            let plan_id = plan_id.clone().ok_or(BillingError::InvalidPayment)?;
            let period_start = period_start.ok_or(BillingError::InvalidPayment)?;
            let period_end = period_end.ok_or(BillingError::InvalidPayment)?;
            if !account_exists_pooled(database, &account_id).await? {
                return Err(BillingError::UnknownAccountOrPlan);
            }
            let outcome = ledger::open_plan_period(
                database,
                ledger::PlanGrantRequest {
                    account_id: &account_id,
                    plan_id: &plan_id,
                    actor: PAYMENT_ACTOR,
                    period_start: &period_start,
                    period_end: &period_end,
                    rail_reference: Some(&reference),
                    rail_amount_microdollars: Some(amount_microdollars),
                },
            )
            .await?;
            if outcome.replayed {
                let reference = reference.clone();
                let credited_amount: Option<i64> = database
                    .sql_call(move |connection| {
                        connection
                            .query_row(
                                "SELECT price_microdollars FROM billing_plan_periods
                                 WHERE account_id = ?1 AND rail_reference = ?2",
                                params![account_id.as_str(), reference.as_str()],
                                |row| row.get(0),
                            )
                            .optional()
                    })
                    .await?;
                if credited_amount != Some(amount_microdollars) {
                    return Err(BillingError::GrantConflict);
                }
                Ok(GrantOutcome::Replayed)
            } else {
                Ok(GrantOutcome::Applied {
                    period_id: Some(outcome.period_id),
                    credited_microdollars: outcome.grant_microdollars,
                })
            }
        }
    }
}

async fn account_exists_pooled(
    database: &Database,
    account_id: &str,
) -> Result<bool, BillingError> {
    let account_id = account_id.to_owned();
    Ok(database
        .sql_call(move |connection| account_exists(connection, &account_id))
        .await?)
}

/// Record that the member accepted the terms version they were shown.
pub async fn record_consent(
    database: &Database,
    account_id: &str,
    actor: &str,
    note: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty() || actor.trim().is_empty() || note.len() > 512 {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    let note = note.trim().to_owned();
    database
        .sql_transaction_by_name("billing_payments.record_consent", move |connection| {
            let _guard = ledger::lock_account_guard(connection, &account_id)?;
            connection.execute(
                "INSERT INTO billing_payment_consent(account_id, terms_version, actor, note)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account_id, terms_version) DO NOTHING",
                params![account_id, TERMS_VERSION, actor, note],
            )?;
            Ok(())
        })
        .await?;
    Ok(())
}

fn consent_is_current(
    connection: &sql::Connection<'_>,
    account_id: &str,
) -> Result<bool, sql::Error> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM billing_payment_consent
                       WHERE account_id = ?1 AND terms_version = ?2)",
        params![account_id, TERMS_VERSION],
        |row| row.get(0),
    )
}

/// Whether the member's recorded consent covers the terms this build renders.
///
/// The member surface needs the answer, not the row: it shows the acceptance
/// control only while consent is missing, and it never renders the stored
/// note, actor, or timestamp, which could carry free text.
pub async fn member_consent(database: &Database, account_id: &str) -> Result<bool, BillingError> {
    if account_id.trim().is_empty() {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    Ok(database
        .sql_call(move |connection| consent_is_current(connection, &account_id))
        .await?)
}

/// Set the member's auto top-up preference. Enabling requires consent to the
/// terms version the surface rendered.
pub async fn set_auto_topup(
    database: &Database,
    account_id: &str,
    enabled: bool,
    amount_microdollars: Option<i64>,
    threshold_microdollars: Option<i64>,
    max_amount_microdollars: i64,
    actor: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty() || actor.trim().is_empty() || actor.len() > 256 {
        return Err(BillingError::InvalidPayment);
    }
    if let Some(amount) = amount_microdollars
        && (amount <= 0
            || amount > max_amount_microdollars
            || amount % MICRODOLLARS_PER_DOLLAR != 0)
    {
        return Err(BillingError::InvalidPayment);
    }
    if let Some(threshold) = threshold_microdollars
        && (threshold < 0 || threshold > max_amount_microdollars)
    {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    database
        .sql_transaction_by_name("billing_payments.set_auto_topup", move |connection| {
            let guard = ledger::lock_account_guard(connection, &account_id)?;
            guard.lock_settings(connection)?;
            if enabled && !consent_is_current(connection, &account_id)? {
                return Ok(Err(BillingError::ConsentRequired));
            }
            connection.execute(
                "INSERT INTO billing_account_settings
                 (account_id, auto_topup_enabled, auto_topup_amount_microdollars,
                  auto_topup_threshold_microdollars, updated_at)
                 VALUES (?1, ?2, ?3, ?4, datetime('now'))
                 ON CONFLICT(account_id) DO UPDATE SET
                     auto_topup_enabled = ?2,
                     auto_topup_amount_microdollars = ?3,
                     auto_topup_threshold_microdollars = ?4,
                     updated_at = datetime('now')",
                params![
                    account_id,
                    i64::from(enabled),
                    amount_microdollars,
                    threshold_microdollars
                ],
            )?;
            guard.invalidate_settings();
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_auto_topup_update', 'billing_account', ?2, datetime('now'))",
                params![actor, account_id],
            )?;
            Ok(Ok(()))
        })
        .await?
}

/// Enqueue one top-up when a prepaid debit leaves the bucket at or below the
/// account's threshold.
///
/// Runs inside the finalization transaction. The crossing is the posting, so a
/// repeated settlement cannot enqueue twice.
#[cfg(test)]
pub(crate) fn maybe_enqueue_topup(
    connection: &sql::Connection<'_>,
    account_id: &str,
    prepaid_posting_id: Option<i64>,
    default_amount_microdollars: i64,
    default_threshold_microdollars: i64,
) -> Result<bool, sql::Error> {
    let Some(_) = prepaid_posting_id else {
        return Ok(false);
    };
    let guard = ledger::lock_account_guard(connection, account_id)?;
    maybe_enqueue_topup_guarded(
        connection,
        &guard,
        account_id,
        prepaid_posting_id,
        default_amount_microdollars,
        default_threshold_microdollars,
    )
}

/// Guarded enqueue used by finalization: reuses the account lock acquired by
/// settlement instead of acquiring a second one in the same transaction.
pub(crate) fn maybe_enqueue_topup_guarded(
    connection: &sql::Connection<'_>,
    guard: &ledger::LockedAccount,
    account_id: &str,
    prepaid_posting_id: Option<i64>,
    default_amount_microdollars: i64,
    default_threshold_microdollars: i64,
) -> Result<bool, sql::Error> {
    guard.verify_account(connection, account_id)?;
    let Some(posting_id) = prepaid_posting_id else {
        return Ok(false);
    };
    let settings = guard.settings(connection)?;
    let Some(settings) = settings else {
        return Ok(false);
    };
    let crossing_enabled =
        settings.auto_topup_enabled != 0 && consent_is_current(connection, account_id)?;
    let amount = settings
        .auto_topup_amount_microdollars
        .unwrap_or(default_amount_microdollars);
    let threshold = settings
        .auto_topup_threshold_microdollars
        .unwrap_or(default_threshold_microdollars);
    let balance = guard.bucket_balance(connection, Bucket::Prepaid)?;
    if !crossing_enabled || amount <= 0 || balance > threshold {
        return Ok(false);
    }
    let inserted = connection.execute(
        "INSERT INTO billing_topup_requests
         (topup_request_id, account_id, posting_id, amount_microdollars, idempotency_key,
          state, attempts, cycle_started_at, next_attempt_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pending', 0, datetime('now'), datetime('now'))
         ON CONFLICT(account_id, posting_id) DO NOTHING",
        params![
            format!("topup-{posting_id}"),
            account_id,
            posting_id,
            amount,
            format!("topup-{posting_id}"),
        ],
    )?;
    Ok(inserted == 1)
}

pub(crate) async fn read_due_topups(
    database: &Database,
    limit: i64,
) -> Result<Vec<DueTopup>, BillingError> {
    Ok(database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT topup_request_id, account_id, amount_microdollars, idempotency_key,
                        attempts, created_at
                 FROM billing_topup_requests
                 WHERE state = 'pending' AND next_attempt_at <= datetime('now')
                 ORDER BY next_attempt_at, topup_request_id LIMIT ?1",
            )?;
            let rows = statement
                .query_map([limit], |row| {
                    Ok(DueTopup {
                        topup_request_id: row.get(0)?,
                        account_id: row.get(1)?,
                        amount_microdollars: row.get(2)?,
                        idempotency_key: row.get(3)?,
                        attempts: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

fn disable_auto_topup(
    connection: &sql::Connection<'_>,
    guard: &ledger::LockedAccount,
) -> Result<(), sql::Error> {
    guard.lock_settings(connection)?;
    let account_id = guard.account_id();
    connection.execute(
        "UPDATE billing_account_settings SET auto_topup_enabled = FALSE,
             updated_at = datetime('now')
         WHERE account_id = ?1",
        [account_id],
    )?;
    guard.invalidate_settings();
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
         VALUES ('system', 'billing_auto_topup_disabled', 'billing_account', ?1, datetime('now'))",
        [account_id],
    )?;
    Ok(())
}

pub(crate) async fn record_topup_result(
    database: &Database,
    row: &DueTopup,
    result: TopupClass,
) -> Result<(), BillingError> {
    let row = row.clone();
    database
        .sql_transaction_by_name("billing_payments.record_topup_result", move |connection| {
            let guard = ledger::lock_account_guard(connection, &row.account_id)?;
            if !guard.exists() {
                return Ok(());
            }
            let request_query = format!(
                "SELECT state, attempts FROM billing_topup_requests
                 WHERE topup_request_id = ?1{}",
                connection.row_lock_clause()
            );
            let current: Option<(String, i64)> = connection
                .query_row(&request_query, [&row.topup_request_id], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .optional()?;
            let Some((state, attempts)) = current else {
                return Ok(());
            };
            if state != "pending" || attempts != row.attempts {
                return Ok(());
            }
            let next_attempt = attempts.saturating_add(1);
            let terminal_by_attempts =
                next_attempt >= crate::billing::delivery::DELIVERY_MAX_ATTEMPTS;
            match result.clone() {
                TopupClass::Delivered => {
                    connection.execute(
                        "UPDATE billing_topup_requests
                         SET state = 'delivered', attempts = attempts + 1,
                             last_outcome = 'delivered', delivered_at = datetime('now'),
                             next_attempt_at = NULL, updated_at = datetime('now')
                         WHERE topup_request_id = ?1 AND state = 'pending' AND attempts = ?2",
                        params![row.topup_request_id, attempts],
                    )?;
                }
                TopupClass::Terminal(reason) => {
                    let changed = connection.execute(
                        "UPDATE billing_topup_requests
                         SET state = 'failed', attempts = attempts + 1,
                             last_outcome = ?2, failed_at = datetime('now'),
                             next_attempt_at = NULL, updated_at = datetime('now')
                         WHERE topup_request_id = ?1 AND state = 'pending' AND attempts = ?3",
                        params![row.topup_request_id, reason, attempts],
                    )?;
                    if changed == 1 {
                        disable_auto_topup(connection, &guard)?;
                    }
                }
                TopupClass::Retryable(reason) if terminal_by_attempts => {
                    let changed = connection.execute(
                        "UPDATE billing_topup_requests
                         SET state = 'failed', attempts = attempts + 1,
                             last_outcome = ?2, failed_at = datetime('now'),
                             next_attempt_at = NULL, updated_at = datetime('now')
                         WHERE topup_request_id = ?1 AND state = 'pending' AND attempts = ?3",
                        params![row.topup_request_id, reason, attempts],
                    )?;
                    if changed == 1 {
                        disable_auto_topup(connection, &guard)?;
                    }
                }
                TopupClass::Retryable(reason) => {
                    let delay = crate::billing::delivery::backoff(
                        u32::try_from(next_attempt).unwrap_or(u32::MAX),
                    )
                    .as_secs() as i64;
                    connection.execute(
                        "UPDATE billing_topup_requests
                         SET attempts = attempts + 1, last_outcome = ?2,
                             next_attempt_at = datetime('now', '+' || ?3 || ' seconds'),
                             updated_at = datetime('now')
                         WHERE topup_request_id = ?1 AND state = 'pending' AND attempts = ?4",
                        params![row.topup_request_id, reason, delay, attempts],
                    )?;
                }
            }
            Ok(())
        })
        .await?;
    Ok(())
}

/// Deliver one bounded batch of due top-up requests.
///
/// A successful delivery is not a credit: the operator confirms separately
/// through the credit-grant path. No SQLite transaction is held across network
/// I/O.
/// One operator-visible pending or failed top-up row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopupAdminRow {
    pub topup_request_id: String,
    pub account_id: String,
    pub amount_microdollars: i64,
    pub state: String,
    pub attempts: i64,
    pub last_outcome: Option<String>,
}

pub async fn topup_admin_rows(
    database: &Database,
    limit: u32,
) -> Result<Vec<TopupAdminRow>, BillingError> {
    let limit = i64::from(limit.clamp(1, 200));
    Ok(database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT topup_request_id, account_id, amount_microdollars, state, attempts,
                        last_outcome
                 FROM billing_topup_requests
                 WHERE state <> 'delivered'
                 ORDER BY created_at DESC LIMIT ?1",
            )?;
            let rows = statement
                .query_map([limit], |row| {
                    Ok(TopupAdminRow {
                        topup_request_id: row.get(0)?,
                        account_id: row.get(1)?,
                        amount_microdollars: row.get(2)?,
                        state: row.get(3)?,
                        attempts: row.get(4)?,
                        last_outcome: row.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

/// Re-enable auto top-up after an operator has addressed the failure. The
/// member's consent must still be current.
pub async fn reenable_auto_topup(
    database: &Database,
    account_id: &str,
    actor: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty() || actor.trim().is_empty() {
        return Err(BillingError::InvalidPayment);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    database.sql_transaction_by_name("billing_payments.reenable_auto_topup",move |connection| {
            let guard = ledger::lock_account_guard(connection, &account_id)?;
            guard.lock_settings(connection)?;
            if !consent_is_current(connection, &account_id)? {
                return Ok(Err(BillingError::ConsentRequired));
            }
            connection.execute(
                "UPDATE billing_account_settings SET auto_topup_enabled = TRUE,
                     updated_at = datetime('now')
                 WHERE account_id = ?1",
                [&account_id],
            )?;
            guard.invalidate_settings();
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_auto_topup_reenable', 'billing_account', ?2, datetime('now'))",
                params![actor, account_id],
            )?;
            Ok(Ok(()))
        })
        .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::payments::*;
    use crate::config::PaymentsConfig;

    fn config() -> PaymentsConfig {
        PaymentsConfig {
            checkout_base_url: "https://billing.example.test/checkout".to_owned(),
            signing_key: Some("test-signing-key".into()),
            topup_url: "https://billing.example.test/topup".to_owned(),
            grant_token: Some("test-grant-token".into()),
            ..PaymentsConfig::default()
        }
    }

    fn parameters(now: i64) -> CheckoutParameters {
        CheckoutParameters {
            account_id: "account-1".to_owned(),
            purpose: CheckoutPurpose::Topup,
            plan_id: String::new(),
            amount_microdollars: 20_000_000,
            issued_at: now,
            expires_at: now + CHECKOUT_LIFETIME_SECONDS,
            signature: String::new(),
        }
    }

    fn signed(mut parameters: CheckoutParameters, key: &str) -> CheckoutParameters {
        let payload = checkout_payload(
            &parameters.account_id,
            parameters.purpose,
            &parameters.plan_id,
            parameters.amount_microdollars,
            parameters.issued_at,
            parameters.expires_at,
        );
        parameters.signature = hex(&hmac_sha256(key.as_bytes(), payload.as_bytes()));
        parameters
    }

    #[test]
    fn rfc4231_vectors_lock_the_hmac() {
        assert_eq!(
            hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac_sha256(&[0xaa; 20], &[0xdd; 50])),
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
        );
        let long_key = [0xaa; 131];
        assert_eq!(
            hex(&hmac_sha256(
                &long_key,
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn a_signed_checkout_verifies_until_it_expires() {
        let config = config();
        let now = 1_800_000_000;
        let parameters = signed(parameters(now), "test-signing-key");
        assert!(verify_checkout(&config, &parameters, now));
        assert!(verify_checkout(&config, &parameters, now + 60));
        assert!(!verify_checkout(
            &config,
            &parameters,
            parameters.expires_at + 1
        ));
    }

    #[test]
    fn a_tampered_amount_or_account_fails_verification() {
        let config = config();
        let now = 1_800_000_000;
        let mut tampered = signed(parameters(now), "test-signing-key");
        tampered.amount_microdollars += 1_000_000;
        assert!(!verify_checkout(&config, &tampered, now));
        let mut moved = signed(parameters(now), "test-signing-key");
        moved.account_id = "account-2".to_owned();
        assert!(!verify_checkout(&config, &moved, now));
    }

    #[test]
    fn a_checkout_link_lasts_fifteen_minutes_at_most() {
        let config = config();
        let now = 1_800_000_000;
        let mut parameters = signed(parameters(now), "test-signing-key");
        parameters.expires_at = parameters.issued_at + CHECKOUT_LIFETIME_SECONDS + 1;
        assert!(!verify_checkout(&config, &parameters, now));
    }

    #[test]
    fn a_signed_checkout_is_not_valid_before_it_is_issued() {
        let config = config();
        let now = 1_800_000_000;
        let parameters = signed(parameters(now), "test-signing-key");
        assert!(!verify_checkout(&config, &parameters, now - 1));
        assert!(verify_checkout(&config, &parameters, now));
    }

    #[test]
    fn extreme_checkout_bounds_fail_verification_without_overflow() {
        let config = config();
        let mut extreme = parameters(0);
        extreme.issued_at = i64::MIN;
        extreme.expires_at = i64::MAX;
        let extreme = signed(extreme, "test-signing-key");
        assert!(!verify_checkout(&config, &extreme, 0));
    }

    #[test]
    fn an_unrepresentable_checkout_expiry_is_refused() {
        let config = config();
        assert!(matches!(
            checkout_url(
                &config,
                "account-1",
                CheckoutPurpose::Topup,
                "",
                20_000_000,
                i64::MAX,
            ),
            Err(BillingError::InvalidPayment)
        ));
    }

    #[test]
    fn the_canonical_form_is_version_prefixed_and_stable() {
        assert_eq!(
            checkout_payload(
                "account-1",
                CheckoutPurpose::Plan,
                "plan-1",
                20_000_000,
                100,
                1_000
            ),
            "v1|account-1|plan|plan-1|20000000|100|1000"
        );
    }

    #[test]
    fn the_checkout_url_carries_the_signature_and_no_secret() {
        let config = config();
        let url = checkout_url(
            &config,
            "account-1",
            CheckoutPurpose::Topup,
            "",
            20_000_000,
            1_800_000_000,
        )
        .expect("signed url");
        assert!(url.starts_with("https://billing.example.test/checkout?account=account-1"));
        assert!(url.contains("purpose=topup"));
        assert!(url.contains("sig="));
        assert!(!url.contains("test-signing-key"));
        assert!(!url.contains("test-grant-token"));
    }

    #[test]
    fn an_amount_above_the_ceiling_never_reaches_a_signature() {
        let config = config();
        assert!(matches!(
            checkout_url(
                &config,
                "account-1",
                CheckoutPurpose::Topup,
                "",
                config.max_amount_microdollars + 1,
                1_800_000_000
            ),
            Err(BillingError::InvalidPayment)
        ));
    }

    #[test]
    fn a_missing_signing_key_builds_no_link() {
        let mut config = config();
        config.signing_key = None;
        assert!(matches!(
            checkout_url(
                &config,
                "account-1",
                CheckoutPurpose::Topup,
                "",
                1_000_000,
                1
            ),
            Err(BillingError::PaymentsUnavailable)
        ));
    }

    #[test]
    fn the_grant_credential_is_compared_exactly_and_never_admits_an_empty_value() {
        let config = config();
        assert!(credential_matches(&config, Some("test-grant-token")));
        // HTTP allows optional whitespace around a field value, and the shared
        // header parser already strips it, so the comparison normalizes it
        // too. Every other difference is a refusal.
        assert!(credential_matches(&config, Some("  test-grant-token ")));
        assert!(!credential_matches(&config, Some("test-grant-token2")));
        assert!(!credential_matches(&config, Some("test-grant-toke")));
        let mut padded = "test-grant-token".to_owned();
        padded.push_str(&"\0".repeat(256));
        assert!(
            !credential_matches(&config, Some(&padded)),
            "a length difference that truncates to zero as u8 must still refuse"
        );
        assert!(!credential_matches(&config, Some("")));
        assert!(!credential_matches(&config, Some("   ")));
        assert!(!credential_matches(&config, None));
        let mut missing = config;
        missing.grant_token = None;
        assert!(!credential_matches(&missing, Some("test-grant-token")));
    }

    #[test]
    fn purposes_round_trip_and_reject_anything_else() {
        assert_eq!(CheckoutPurpose::parse("plan"), Some(CheckoutPurpose::Plan));
        assert_eq!(
            CheckoutPurpose::parse("topup"),
            Some(CheckoutPurpose::Topup)
        );
        assert_eq!(CheckoutPurpose::parse("refund"), None);
    }
}
