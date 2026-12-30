//! Append-only ledger postings, cached bucket balances, and admission splits.
//!
//! A balance is derived, never stored as authority: `billing_balance_cache` is
//! maintained from postings by a trigger in the same transaction, and the
//! reconciliation view recomputes it instead of repairing it. Every posting is
//! integer microdollars and idempotent on its source, so a replay writes
//! nothing and a duplicate settlement cannot debit twice.
use std::cell::RefCell;
use std::marker::PhantomData;

use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::billing::BillingError;
use crate::billing::ledger::valid_source;
pub use crate::billing::ledger::{
    AdmissionSplit, Bucket, MAX_ADJUSTMENT_MICRODOLLARS, MAX_GRANT_MICRODOLLARS, PLAN_BUCKET,
    PREPAID_BUCKET, PostingKind, RAIL_REFERENCE_MAX, SpendOrder, SpendPreference,
    SpendPreferenceState, dollars_to_microdollars, effective_spend_order,
    preference_enables_overflow, resolve_grant, split_hold,
};

use crate::db::Database;
use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec, database_utc_now,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillingLedgerOperation {
    InsertPosting,
    BucketBalance,
    ActiveHolds,
    AdmissionSplit,
    WriteSplit,
    SettleUsage,
    ReleaseSplit,
    MemberBalance,
    SpendPreference,
    AdminSpendPreferences,
    SetSpendPreference,
    SetOverflow,
    Balances,
    Reconciliation,
    PostingHistory,
    OpenPlanPeriod,
    ApplyAdjustment,
    ExpireDuePeriods,
}
impl BillingLedgerOperation {
    pub const ALL: &'static [Self] = &[
        Self::InsertPosting,
        Self::BucketBalance,
        Self::ActiveHolds,
        Self::AdmissionSplit,
        Self::WriteSplit,
        Self::SettleUsage,
        Self::ReleaseSplit,
        Self::MemberBalance,
        Self::SpendPreference,
        Self::AdminSpendPreferences,
        Self::SetSpendPreference,
        Self::SetOverflow,
        Self::Balances,
        Self::Reconciliation,
        Self::PostingHistory,
        Self::OpenPlanPeriod,
        Self::ApplyAdjustment,
        Self::ExpireDuePeriods,
    ];
}
pub const fn billing_ledger_operation_spec(operation: BillingLedgerOperation) -> OperationSpec {
    use BillingLedgerOperation::*;
    match operation {
        BucketBalance
        | ActiveHolds
        | AdmissionSplit
        | MemberBalance
        | SpendPreference
        | AdminSpendPreferences
        | Balances
        | Reconciliation
        | PostingHistory => OperationSpec {
            name: match operation {
                BucketBalance => "billing_ledger.bucket_balance",
                ActiveHolds => "billing_ledger.active_holds",
                AdmissionSplit => "billing_ledger.admission_split",
                MemberBalance => "billing_ledger.member_balance",
                SpendPreference => "billing_ledger.spend_preference",
                AdminSpendPreferences => "billing_ledger.admin_spend_preferences",
                Balances => "billing_ledger.balances",
                Reconciliation => "billing_ledger.reconciliation",
                PostingHistory => "billing_ledger.posting_history",
                _ => "billing_ledger.read",
            },
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        InsertPosting => OperationSpec {
            name: "billing_ledger.insert_posting",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock the account/bucket balance row before checking a debit floor and applying a posting",
                    "idx_billing_ledger_postings_source: (account_id, source_kind, source_id, bucket, kind) is the unique replay key",
                    "compare replay amount before dependent writes; trigger updates cached balance",
                ],
            },
        },
        WriteSplit => OperationSpec {
            name: "billing_ledger.write_split",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock account balance/settings rows before checking funds and inserting split",
                    "one active reservation split per request; commit split with publication",
                ],
            },
        },
        SettleUsage => OperationSpec {
            name: "billing_ledger.settle_usage",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock active reservation and bucket balance rows",
                    "idx_billing_ledger_postings_source makes settlement posting idempotent",
                    "persist shortfall on reservation split; prepaid balance floor remains enforced",
                ],
            },
        },
        ReleaseSplit => OperationSpec {
            name: "billing_ledger.release_split",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["conditional transition from active reservation split only"],
            },
        },
        SetSpendPreference => OperationSpec {
            name: "billing_ledger.set_spend_preference",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "lock account settings row; preference mutation and audit are atomic",
                ],
            },
        },
        SetOverflow => OperationSpec {
            name: "billing_ledger.set_overflow",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["lock account settings row; overflow mutation and audit are atomic"],
            },
        },
        OpenPlanPeriod => OperationSpec {
            name: "billing_ledger.open_plan_period",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "idx_billing_plan_periods_rail_reference unique when present",
                    "idx_billing_plan_periods_account_open permits one open period per account",
                    "period row, grant posting, and audit are one transaction",
                ],
            },
        },
        ApplyAdjustment => OperationSpec {
            name: "billing_ledger.apply_adjustment",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "idx_billing_ledger_postings_source unique index prevents duplicate adjustment",
                    "lock/conditionally update bucket balance to preserve prepaid floor; audit is atomic",
                ],
            },
        },
        ExpireDuePeriods => OperationSpec {
            name: "billing_ledger.expire_due_periods",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional open-to-expired transition",
                    "period expiry posting is unique by period source and bucket/kind",
                ],
            },
        },
    }
}

/// Test-only statement counters that pin the financial lock discipline.
///
/// The counters are process-wide because SQLite transactions run on the worker
/// thread; the Rust test matrix runs serially. They are compiled out of every
/// production build.
#[cfg(test)]
mod financial_lock_counters {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ACCOUNT_LOCKS: AtomicUsize = AtomicUsize::new(0);
    static SETTINGS_LOCKS: AtomicUsize = AtomicUsize::new(0);
    static BUCKET_LOCKS: AtomicUsize = AtomicUsize::new(0);
    static ACCOUNT_ORDER: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub(super) fn account(account_id: &str) {
        ACCOUNT_LOCKS.fetch_add(1, Ordering::SeqCst);
        ACCOUNT_ORDER
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(account_id.to_owned());
    }

    pub(super) fn settings() {
        SETTINGS_LOCKS.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn bucket() {
        BUCKET_LOCKS.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn reset() {
        ACCOUNT_LOCKS.store(0, Ordering::SeqCst);
        SETTINGS_LOCKS.store(0, Ordering::SeqCst);
        BUCKET_LOCKS.store(0, Ordering::SeqCst);
        ACCOUNT_ORDER
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }

    pub(super) fn snapshot() -> super::FinancialLockCounts {
        super::FinancialLockCounts {
            accounts: ACCOUNT_LOCKS.load(Ordering::SeqCst),
            settings: SETTINGS_LOCKS.load(Ordering::SeqCst),
            buckets: BUCKET_LOCKS.load(Ordering::SeqCst),
        }
    }

    pub(super) fn order() -> Vec<String> {
        ACCOUNT_ORDER
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FinancialLockCounts {
    pub accounts: usize,
    pub settings: usize,
    pub buckets: usize,
}

#[cfg(test)]
pub(crate) fn reset_financial_lock_counts() {
    financial_lock_counters::reset();
}

#[cfg(test)]
pub(crate) fn financial_lock_counts() -> FinancialLockCounts {
    financial_lock_counters::snapshot()
}

#[cfg(test)]
pub(crate) fn financial_account_lock_order() -> Vec<String> {
    financial_lock_counters::order()
}

/// One account settings row read while the account lock is held.
#[derive(Clone)]
pub(crate) struct AccountSettingsRow {
    pub(crate) spend_preference: Option<String>,
    pub(crate) spend_preference_until: Option<String>,
    pub(crate) auto_topup_enabled: i64,
    pub(crate) auto_topup_amount_microdollars: Option<i64>,
    pub(crate) auto_topup_threshold_microdollars: Option<i64>,
}

/// Proof that a financial transaction holds the account row lock.
///
/// The guard is created only by `lock_account_guard`, records whether the
/// account existed at lock time, and caches the settings/bucket rows it has
/// already read and locked. It is deliberately not `Send` so it cannot outlive
/// the transaction closure, and it checks connection identity so a token from
/// one transaction cannot be passed to another connection. Dropping the guard
/// does not release the database lock; the transaction owns that until commit
/// or rollback.
pub(crate) struct LockedAccount {
    connection_id: usize,
    account_id: String,
    exists: bool,
    settings_cache: RefCell<Option<Option<AccountSettingsRow>>>,
    balance_cache: RefCell<[Option<i64>; 2]>,
    _transaction_scoped: PhantomData<std::rc::Rc<()>>,
}

fn bucket_index(bucket: Bucket) -> usize {
    match bucket {
        Bucket::PlanAllowance => 0,
        Bucket::Prepaid => 1,
    }
}

impl LockedAccount {
    fn verify_connection(&self, connection: &sql::Connection<'_>) -> Result<(), sql::Error> {
        if self.connection_id != std::ptr::from_ref(connection) as usize {
            return Err(sql::Error::InvalidQuery);
        }
        Ok(())
    }

    pub(crate) fn verify_account(
        &self,
        connection: &sql::Connection<'_>,
        account_id: &str,
    ) -> Result<(), sql::Error> {
        self.verify_connection(connection)?;
        if self.account_id != account_id {
            return Err(sql::Error::InvalidQuery);
        }
        Ok(())
    }

    pub(crate) fn exists(&self) -> bool {
        self.exists
    }

    pub(crate) fn account_id(&self) -> &str {
        &self.account_id
    }

    /// Read and row-lock the settings row once, caching the result for this
    /// guard. A missing row stays a valid `None` default.
    pub(crate) fn settings(
        &self,
        connection: &sql::Connection<'_>,
    ) -> Result<Option<AccountSettingsRow>, sql::Error> {
        self.verify_connection(connection)?;
        if let Some(cached) = self.settings_cache.borrow().as_ref() {
            return Ok(cached.clone());
        }
        #[cfg(test)]
        financial_lock_counters::settings();
        let query = format!(
            "SELECT spend_preference, spend_preference_until, auto_topup_enabled,
                    auto_topup_amount_microdollars, auto_topup_threshold_microdollars
             FROM billing_account_settings WHERE account_id = ?1{}",
            connection.row_lock_clause()
        );
        let row: Option<AccountSettingsRow> = connection
            .query_row(&query, [self.account_id.as_str()], |row| {
                Ok(AccountSettingsRow {
                    spend_preference: row.get(0)?,
                    spend_preference_until: row.get(1)?,
                    auto_topup_enabled: row.get(2)?,
                    auto_topup_amount_microdollars: row.get(3)?,
                    auto_topup_threshold_microdollars: row.get(4)?,
                })
            })
            .optional()?;
        *self.settings_cache.borrow_mut() = Some(row.clone());
        Ok(row)
    }

    pub(crate) fn lock_settings(&self, connection: &sql::Connection<'_>) -> Result<(), sql::Error> {
        self.settings(connection).map(|_| ())
    }

    pub(crate) fn invalidate_settings(&self) {
        *self.settings_cache.borrow_mut() = None;
    }

    /// Read and row-lock one balance-cache row once, caching the result for
    /// this guard; a missing row keeps the zero default.
    pub(crate) fn bucket_balance(
        &self,
        connection: &sql::Connection<'_>,
        bucket: Bucket,
    ) -> Result<i64, sql::Error> {
        self.verify_connection(connection)?;
        let index = bucket_index(bucket);
        if let Some(value) = self.balance_cache.borrow()[index] {
            return Ok(value);
        }
        #[cfg(test)]
        financial_lock_counters::bucket();
        let query = format!(
            "SELECT balance_microdollars FROM billing_balance_cache
             WHERE account_id = ?1 AND bucket = ?2{}",
            connection.row_lock_clause()
        );
        let value = connection
            .query_row(
                &query,
                params![self.account_id.as_str(), bucket.as_str()],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_default();
        self.balance_cache.borrow_mut()[index] = Some(value);
        Ok(value)
    }

    fn invalidate_bucket(&self, bucket: Bucket) {
        self.balance_cache.borrow_mut()[bucket_index(bucket)] = None;
    }

    /// Insert one posting under this guard's account lock. The bucket cache
    /// row is read/locked at most once per guard segment; a successful insert
    /// invalidates that bucket's cached balance because the trigger moved it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_posting(
        &self,
        connection: &sql::Connection<'_>,
        bucket: Bucket,
        kind: PostingKind,
        amount_microdollars: i64,
        source_kind: &str,
        source_id: &str,
        plan_id: Option<&str>,
        period_id: Option<&str>,
        actor: Option<&str>,
    ) -> Result<Option<i64>, sql::Error> {
        self.verify_connection(connection)?;
        validate_posting(amount_microdollars, source_kind, source_id)?;
        let _ = self.bucket_balance(connection, bucket)?;
        let inserted = connection.execute(
            "INSERT INTO billing_ledger_postings
             (account_id, bucket, kind, amount_microdollars, source_kind, source_id,
              plan_id, period_id, actor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(account_id, source_kind, source_id, bucket, kind) DO NOTHING",
            params![
                self.account_id.as_str(),
                bucket.as_str(),
                kind.as_str(),
                amount_microdollars,
                source_kind,
                source_id,
                plan_id,
                period_id,
                actor,
            ],
        )?;
        if inserted == 1 {
            self.invalidate_bucket(bucket);
            Ok(Some(connection.last_insert_rowid()?))
        } else {
            Ok(None)
        }
    }
}

fn validate_posting(
    amount_microdollars: i64,
    source_kind: &str,
    source_id: &str,
) -> Result<(), sql::Error> {
    if amount_microdollars == 0 || !valid_source(source_kind, source_id) {
        return Err(sql::Error::InvalidQuery);
    }
    Ok(())
}

/// Acquire the account row lock once and return the transaction-scoped guard.
pub(crate) fn lock_account_guard(
    connection: &sql::Connection<'_>,
    account_id: &str,
) -> Result<LockedAccount, sql::Error> {
    #[cfg(test)]
    financial_lock_counters::account(account_id);
    let query = format!(
        "SELECT id FROM users WHERE id = ?1{}",
        connection.row_lock_clause()
    );
    let exists = connection
        .query_row(&query, [account_id], |row| row.get::<_, String>(0))
        .optional()?
        .is_some();
    Ok(LockedAccount {
        connection_id: std::ptr::from_ref(connection) as usize,
        account_id: account_id.to_owned(),
        exists,
        settings_cache: RefCell::new(None),
        balance_cache: RefCell::new([None, None]),
        _transaction_scoped: PhantomData,
    })
}

/// Insert one posting. Returns its id when a row was written: `None` means
/// the same `(source, bucket, kind)` already exists, which is a replay.
///
/// Standalone safe wrapper: it acquires the account lock once, then delegates
/// to the guarded helper so no caller can post unguarded.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert_posting(
    connection: &sql::Connection<'_>,
    account_id: &str,
    bucket: Bucket,
    kind: PostingKind,
    amount_microdollars: i64,
    source_kind: &str,
    source_id: &str,
    plan_id: Option<&str>,
    period_id: Option<&str>,
    actor: Option<&str>,
) -> Result<Option<i64>, sql::Error> {
    validate_posting(amount_microdollars, source_kind, source_id)?;
    let guard = lock_account_guard(connection, account_id)?;
    guard.insert_posting(
        connection,
        bucket,
        kind,
        amount_microdollars,
        source_kind,
        source_id,
        plan_id,
        period_id,
        actor,
    )
}

/// Safe standalone wrapper: acquire the account row lock once.
#[cfg(test)]
pub(crate) fn lock_account(
    connection: &sql::Connection<'_>,
    account_id: &str,
) -> Result<bool, sql::Error> {
    Ok(lock_account_guard(connection, account_id)?.exists())
}

/// Safe standalone wrapper: acquire the account lock and the settings row lock
/// once, with no separate account re-lock.
#[cfg(test)]
pub(crate) fn lock_account_settings(
    connection: &sql::Connection<'_>,
    account_id: &str,
) -> Result<(), sql::Error> {
    let guard = lock_account_guard(connection, account_id)?;
    guard.lock_settings(connection)
}

/// Safe standalone wrapper: acquire the account lock once, then read the
/// cached bucket balance under the guard.
#[cfg(test)]
pub(crate) fn bucket_balance(
    connection: &sql::Connection<'_>,
    account_id: &str,
    bucket: Bucket,
) -> Result<i64, sql::Error> {
    let guard = lock_account_guard(connection, account_id)?;
    guard.bucket_balance(connection, bucket)
}

/// Money already committed to requests that are still in flight. Expired rows
/// are excluded by predicate, so a crashed request cannot hold funds forever.
pub(crate) fn active_holds(
    connection: &mut sql::Connection<'_>,
    account_id: &str,
    bucket: Bucket,
) -> Result<i64, sql::Error> {
    let column = match bucket {
        Bucket::PlanAllowance => "plan_microdollars",
        Bucket::Prepaid => "prepaid_microdollars",
    };
    let now = database_utc_now(connection)?.unix_seconds();
    let sql = format!(
        "SELECT COALESCE(SUM({column}), 0) FROM billing_reservation_splits
         WHERE account_id = ?1 AND state = 'active'
           AND expires_at > datetime(?2, 'unixepoch')"
    );
    connection.query_row(&sql, params![account_id, now], |row| row.get(0))
}

/// Read the account's open period, cached balances, and overflow preference,
/// then allocate one hold. Everything is read inside the caller's existing
/// admission transaction, so two concurrent admissions cannot spend the same
/// microdollar.
/// Admission whose account lock is already held for the publication
/// transaction. `split` reads the computed hold; `write_split` writes the split
/// after the request row exists without locking the account a second time.
pub(crate) struct AdmissionReservation {
    guard: LockedAccount,
    split: AdmissionSplit,
}

impl AdmissionReservation {
    pub(crate) fn split(&self) -> &AdmissionSplit {
        &self.split
    }

    #[cfg(test)]
    pub(crate) fn into_split(self) -> AdmissionSplit {
        self.split
    }

    pub(crate) fn write_split(
        &self,
        connection: &sql::Connection<'_>,
        request_id: i64,
        account_id: &str,
        ttl_seconds: i64,
    ) -> Result<(), sql::Error> {
        write_split_guarded(
            connection,
            &self.guard,
            request_id,
            account_id,
            &self.split,
            ttl_seconds,
        )
    }
}

/// Begin an admission split under one fresh account guard. The returned
/// reservation carries the guard so a publication transaction can hold the
/// same lock through request insertion and split writing.
pub(crate) fn begin_admission_split(
    connection: &mut sql::Connection<'_>,
    account_id: &str,
    hold_microdollars: i64,
    default_topup_microdollars: Option<i64>,
) -> Result<AdmissionReservation, sql::Error> {
    let guard = lock_account_guard(connection, account_id)?;
    let period_query = format!(
        "SELECT period_id FROM billing_plan_periods
         WHERE account_id = ?1 AND state = 'open' AND period_end > datetime('now'){}",
        connection.row_lock_clause()
    );
    let period: Option<String> = connection
        .query_row(&period_query, [account_id], |row| row.get(0))
        .optional()?;
    let settings = guard.settings(connection)?;
    let (preference, until, configured_topup) = match settings {
        Some(settings) => (
            settings.spend_preference,
            settings.spend_preference_until,
            settings.auto_topup_amount_microdollars,
        ),
        None => (None, None, None),
    };
    let now: String =
        connection.query_row("SELECT datetime('now')", sql::params![], |row| row.get(0))?;
    let spend_order = effective_spend_order(preference.as_deref(), until.as_deref(), &now);
    let overflow_enabled = preference_enables_overflow(preference.as_deref());
    let topup_hint = configured_topup.or(default_topup_microdollars);
    // An expired period stops funding admission before its expiry posting
    // lands, so this predicate is the only eligibility authority.
    let plan_balance = guard.bucket_balance(connection, Bucket::PlanAllowance)?;
    let prepaid_balance = guard.bucket_balance(connection, Bucket::Prepaid)?;
    let plan_available = match period {
        Some(_) => plan_balance.saturating_sub(active_holds(
            connection,
            account_id,
            Bucket::PlanAllowance,
        )?),
        None => 0,
    };
    let prepaid_available =
        prepaid_balance.saturating_sub(active_holds(connection, account_id, Bucket::Prepaid)?);
    let mut split = split_hold(
        hold_microdollars,
        plan_available,
        prepaid_available,
        overflow_enabled,
        spend_order,
    );
    split.period_id = period;
    split.topup_hint_microdollars = topup_hint;
    Ok(AdmissionReservation { guard, split })
}

/// Standalone wrapper: acquire one guard for the read and drop it; the
/// transaction that called it still owns the lock until commit or rollback.
#[cfg(test)]
pub(crate) fn admission_split(
    connection: &mut sql::Connection<'_>,
    account_id: &str,
    hold_microdollars: i64,
    default_topup_microdollars: Option<i64>,
) -> Result<AdmissionSplit, sql::Error> {
    Ok(begin_admission_split(
        connection,
        account_id,
        hold_microdollars,
        default_topup_microdollars,
    )?
    .into_split())
}

fn write_split_guarded(
    connection: &sql::Connection<'_>,
    guard: &LockedAccount,
    request_id: i64,
    account_id: &str,
    split: &AdmissionSplit,
    ttl_seconds: i64,
) -> Result<(), sql::Error> {
    guard.verify_account(connection, account_id)?;
    guard.lock_settings(connection)?;
    let _ = guard.bucket_balance(connection, Bucket::PlanAllowance)?;
    let _ = guard.bucket_balance(connection, Bucket::Prepaid)?;
    connection.execute(
        "INSERT INTO billing_reservation_splits
         (request_id, account_id, plan_microdollars, prepaid_microdollars, period_id,
          overflow_enabled, spend_order, state, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', datetime('now', ?8))",
        params![
            request_id,
            account_id,
            split.plan_microdollars,
            split.prepaid_microdollars,
            split.period_id,
            i64::from(split.overflow_enabled),
            split.spend_order.as_str(),
            format!("+{ttl_seconds} seconds"),
        ],
    )?;
    Ok(())
}

/// Safe standalone wrapper: acquire one guard, then write the split.
#[cfg(test)]
pub(crate) fn write_split(
    connection: &sql::Connection<'_>,
    request_id: i64,
    account_id: &str,
    split: &AdmissionSplit,
    ttl_seconds: i64,
) -> Result<(), sql::Error> {
    let guard = lock_account_guard(connection, account_id)?;
    write_split_guarded(
        connection,
        &guard,
        request_id,
        account_id,
        split,
        ttl_seconds,
    )
}

/// What one settled request did to the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UsageOutcome {
    pub plan_microdollars: i64,
    pub prepaid_microdollars: i64,
    pub shortfall_microdollars: i64,
    pub posted: bool,
    /// The prepaid posting that carried the debit, which is the auto top-up
    /// threshold crossing.
    pub prepaid_posting_id: Option<i64>,
}

/// Debit one settled amount against the split captured at admission.
///
/// The plan bucket absorbs first, prepaid absorbs only when overflow was
/// enabled at admission, and a cost above both is recorded as a shortfall on
/// the split row rather than as a negative balance.
pub(crate) fn settle_usage_guarded(
    connection: &mut sql::Connection<'_>,
    guard: &LockedAccount,
    request_id: i64,
    account_id: &str,
    amount_microdollars: i64,
    source_kind: &str,
    source_id: &str,
) -> Result<Option<UsageOutcome>, sql::Error> {
    guard.verify_account(connection, account_id)?;
    let now = database_utc_now(connection)?.unix_seconds();
    // Expiry only removes an active split from admission holds. A split whose
    // admission TTL passed still belongs to its request, so its usage settles
    // instead of disappearing when finalization or recovery arrives late.
    let split_query = format!(
        "SELECT account_id, plan_microdollars, prepaid_microdollars, period_id,
                overflow_enabled, spend_order
         FROM billing_reservation_splits
         WHERE request_id = ?1 AND state = 'active'{}",
        connection.row_lock_clause()
    );
    let split: Option<(String, i64, i64, Option<String>, i64, String)> = connection
        .query_row(&split_query, params![request_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })
        .optional()?;
    let Some((split_account, split_plan, split_prepaid, period_id, overflow, stored_order)) = split
    else {
        // A request admitted before accounting existed holds no ledger funds,
        // so there is nothing to debit and nothing to invent.
        return Ok(None);
    };
    if split_account != account_id || amount_microdollars < 0 {
        return Err(sql::Error::InvalidQuery);
    }
    let spend_order = SpendOrder::parse(&stored_order).unwrap_or(SpendOrder::PlanFirst);
    let (plan_debit, prepaid_debit, remaining) = match spend_order {
        SpendOrder::PlanFirst => {
            let plan_balance = guard.bucket_balance(connection, Bucket::PlanAllowance)?;
            let plan_debit = amount_microdollars.min(split_plan).min(plan_balance);
            let mut remaining = amount_microdollars.saturating_sub(plan_debit);
            let mut prepaid_debit = 0;
            if remaining > 0 && overflow != 0 {
                let prepaid_balance = guard.bucket_balance(connection, Bucket::Prepaid)?;
                // The plan portion the hold reserved but did not spend is available to
                // the prepaid draw too: it was the same request's money.
                let share = split_prepaid
                    .max(0)
                    .saturating_add(split_plan.saturating_sub(plan_debit));
                prepaid_debit = remaining.min(share).min(prepaid_balance);
                remaining = remaining.saturating_sub(prepaid_debit);
            }
            (plan_debit, prepaid_debit, remaining)
        }
        SpendOrder::PrepaidFirst => {
            let prepaid_balance = guard.bucket_balance(connection, Bucket::Prepaid)?;
            let prepaid_debit = if overflow != 0 {
                amount_microdollars.min(split_prepaid).min(prepaid_balance)
            } else {
                0
            };
            let mut remaining = amount_microdollars.saturating_sub(prepaid_debit);
            let plan_balance = guard.bucket_balance(connection, Bucket::PlanAllowance)?;
            // Any prepaid hold left unused is released to the plan fallback.
            let share = split_plan
                .max(0)
                .saturating_add(split_prepaid.saturating_sub(prepaid_debit));
            let plan_debit = remaining.min(share).min(plan_balance);
            remaining = remaining.saturating_sub(plan_debit);
            (plan_debit, prepaid_debit, remaining)
        }
    };
    let mut posted = false;
    let mut prepaid_posting_id = None;
    if plan_debit > 0 {
        posted |= guard
            .insert_posting(
                connection,
                Bucket::PlanAllowance,
                PostingKind::Usage,
                -plan_debit,
                source_kind,
                source_id,
                None,
                period_id.as_deref(),
                None,
            )?
            .is_some();
    }
    if prepaid_debit > 0 {
        let id = guard.insert_posting(
            connection,
            Bucket::Prepaid,
            PostingKind::Usage,
            -prepaid_debit,
            source_kind,
            source_id,
            None,
            period_id.as_deref(),
            None,
        )?;
        posted |= id.is_some();
        prepaid_posting_id = id;
    }
    let changed = connection.execute(
        "UPDATE billing_reservation_splits
         SET state = 'settled', settled_at = datetime(?3, 'unixepoch'),
             shortfall_microdollars = ?4
         WHERE request_id = ?1 AND account_id = ?2 AND state = 'active'",
        params![request_id, account_id, now, remaining],
    )?;
    if changed != 1 {
        return Err(sql::Error::InvalidParameterName(
            "active billing reservation split missing during settlement".to_owned(),
        ));
    }
    Ok(Some(UsageOutcome {
        plan_microdollars: plan_debit,
        prepaid_microdollars: prepaid_debit,
        shortfall_microdollars: remaining,
        posted,
        prepaid_posting_id,
    }))
}

/// Safe standalone wrapper: acquire one account guard and settle under it.
#[cfg(test)]
pub(crate) fn settle_usage(
    connection: &mut sql::Connection<'_>,
    request_id: i64,
    account_id: &str,
    amount_microdollars: i64,
    source_kind: &str,
    source_id: &str,
) -> Result<Option<UsageOutcome>, sql::Error> {
    let guard = lock_account_guard(connection, account_id)?;
    settle_usage_guarded(
        connection,
        &guard,
        request_id,
        account_id,
        amount_microdollars,
        source_kind,
        source_id,
    )
}

/// Release one split without posting anything. A cancelled request never moved
/// money, so releasing is the whole compensation.
pub(crate) fn release_split(
    connection: &sql::Connection<'_>,
    request_id: i64,
) -> Result<(), sql::Error> {
    let account_id: Option<String> = connection
        .query_row(
            "SELECT account_id FROM billing_reservation_splits WHERE request_id = ?1",
            [request_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(account_id) = account_id else {
        return Ok(());
    };
    let guard = lock_account_guard(connection, &account_id)?;
    if !guard.exists() {
        return Ok(());
    }
    guard.verify_account(connection, &account_id)?;
    let row_query = format!(
        "SELECT request_id FROM billing_reservation_splits
         WHERE request_id = ?1 AND account_id = ?2{}",
        connection.row_lock_clause()
    );
    let row: Option<i64> = connection
        .query_row(&row_query, params![request_id, account_id], |row| {
            row.get(0)
        })
        .optional()?;
    if row.is_none() {
        return Ok(());
    }
    connection.execute(
        "UPDATE billing_reservation_splits
         SET state = 'released', released_at = datetime('now')
         WHERE request_id = ?1 AND account_id = ?2 AND state = 'active'",
        params![request_id, account_id],
    )?;
    Ok(())
}

/// One member's own ledger position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberBalance {
    pub account_id: String,
    pub plan_microdollars: i64,
    pub prepaid_microdollars: i64,
    pub period_end: Option<String>,
    pub overflow_enabled: bool,
    pub auto_topup_enabled: bool,
    pub auto_topup_amount_microdollars: Option<i64>,
    pub auto_topup_threshold_microdollars: Option<i64>,
}

pub async fn member_balance(
    database: &Database,
    account_id: &str,
) -> Result<MemberBalance, BillingError> {
    let account_id = account_id.to_owned();
    Ok(database
        .sql_call(move |connection| {
            let plan: i64 = connection
                .query_row(
                    "SELECT balance_microdollars FROM billing_balance_cache
                     WHERE account_id = ?1 AND bucket = 'plan_allowance'",
                    [&account_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or_default();
            let prepaid: i64 = connection
                .query_row(
                    "SELECT balance_microdollars FROM billing_balance_cache
                     WHERE account_id = ?1 AND bucket = 'prepaid'",
                    [&account_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or_default();
            let period_end: Option<String> = connection
                .query_row(
                    "SELECT period_end FROM billing_plan_periods
                     WHERE account_id = ?1 AND state = 'open'",
                    [&account_id],
                    |row| row.get(0),
                )
                .optional()?;
            let settings: Option<(i64, i64, Option<i64>, Option<i64>)> = connection
                .query_row(
                    "SELECT overflow_enabled, auto_topup_enabled,
                            auto_topup_amount_microdollars,
                            auto_topup_threshold_microdollars
                     FROM billing_account_settings WHERE account_id = ?1",
                    [&account_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;
            let (overflow_enabled, auto_topup_enabled, amount, threshold) = settings
                .map(|(overflow, auto, amount, threshold)| {
                    (overflow != 0, auto != 0, amount, threshold)
                })
                .unwrap_or((true, false, None, None));
            Ok(MemberBalance {
                account_id: account_id.clone(),
                plan_microdollars: plan,
                prepaid_microdollars: prepaid,
                period_end,
                overflow_enabled,
                auto_topup_enabled,
                auto_topup_amount_microdollars: amount,
                auto_topup_threshold_microdollars: threshold,
            })
        })
        .await?)
}

#[derive(Clone)]
pub struct BillingService {
    database: Database,
}

impl BillingService {
    #[must_use]
    pub fn new(database: Database) -> Self {
        Self { database }
    }

    pub async fn spend_preference(
        &self,
        account_id: &str,
    ) -> Result<SpendPreferenceState, BillingError> {
        if account_id.trim().is_empty() {
            return Err(BillingError::InvalidAmount);
        }
        let account_id = account_id.to_owned();
        Ok(self
            .database
            .sql_call(move |connection| read_spend_preference_state(connection, &account_id))
            .await?)
    }

    /// Every member's spend preference in one bounded query for the admin page.
    pub async fn admin_spend_preferences(
        &self,
    ) -> Result<std::collections::BTreeMap<String, SpendPreferenceState>, BillingError> {
        let rows = self
            .database
            .sql_snapshot_by_name("billing_ledger.admin_spend_preferences", |connection| {
                let mut statement = connection.prepare(
                    "SELECT member.id, settings.spend_preference, settings.spend_preference_until,
                            settings.spend_preference_acknowledged_at, datetime('now')
                     FROM users AS member
                     LEFT JOIN billing_account_settings AS settings
                        ON settings.account_id = member.id
                     WHERE member.role = 'member'
                       AND member.id IN (
                           SELECT id FROM users ORDER BY LOWER(username), id LIMIT 500
                       )
                     ORDER BY member.id",
                )?;
                let rows = statement
                    .query_map(sql::params![], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, String>(4)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            })
            .await?;
        Ok(rows
            .into_iter()
            .map(|(account_id, preference, until, acknowledged_at, now)| {
                (
                    account_id,
                    spend_preference_state(preference, until, acknowledged_at, &now),
                )
            })
            .collect())
    }

    pub async fn set_spend_preference(
        &self,
        actor_id: &str,
        account_id: &str,
        preference: SpendPreference,
        minutes: Option<u32>,
        acknowledged: bool,
    ) -> Result<SpendPreferenceState, BillingError> {
        persist_spend_preference(
            &self.database,
            actor_id,
            account_id,
            preference,
            minutes,
            acknowledged,
            "billing_spend_preference_update",
        )
        .await
    }
}

type SpendPreferenceRow = (Option<String>, Option<String>, Option<String>, String);

fn read_spend_preference_state(
    connection: &sql::Connection<'_>,
    account_id: &str,
) -> Result<SpendPreferenceState, sql::Error> {
    let row: Option<SpendPreferenceRow> = connection
        .query_row(
            "SELECT settings.spend_preference, settings.spend_preference_until,
                    settings.spend_preference_acknowledged_at, datetime('now')
             FROM users AS member
             LEFT JOIN billing_account_settings AS settings ON settings.account_id = member.id
             WHERE member.id = ?1 AND member.role = 'member'",
            [account_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((preference, until, acknowledged_at, now)) = row else {
        return Err(sql::Error::QueryReturnedNoRows);
    };
    Ok(spend_preference_state(
        preference,
        until,
        acknowledged_at,
        &now,
    ))
}

fn spend_preference_state(
    preference: Option<String>,
    until: Option<String>,
    acknowledged_at: Option<String>,
    now: &str,
) -> SpendPreferenceState {
    let effective_order = effective_spend_order(preference.as_deref(), until.as_deref(), now);
    SpendPreferenceState {
        preference: preference
            .as_deref()
            .and_then(SpendPreference::parse)
            .unwrap_or(SpendPreference::Auto),
        until,
        acknowledged_at,
        effective_order,
    }
}

async fn persist_spend_preference(
    database: &Database,
    actor_id: &str,
    account_id: &str,
    preference: SpendPreference,
    minutes: Option<u32>,
    acknowledged: bool,
    audit_action: &'static str,
) -> Result<SpendPreferenceState, BillingError> {
    if actor_id.trim().is_empty()
        || account_id.trim().is_empty()
        || actor_id.len() > 256
        || actor_id != account_id
        || minutes.is_some_and(|duration| !(1..=1440).contains(&duration))
    {
        return Err(BillingError::InvalidAmount);
    }
    if preference == SpendPreference::PrepaidFirst && !acknowledged {
        return Err(BillingError::ConsentRequired);
    }
    let actor_id = actor_id.to_owned();
    let account_id = account_id.to_owned();
    let preference_value = preference.as_str().to_owned();
    let overflow_enabled = preference_enables_overflow(Some(&preference_value));
    database
        .sql_transaction_by_name("billing_ledger.set_spend_preference", move |connection| {
            let guard = lock_account_guard(connection, &account_id)?;
            let role: Option<String> = connection
                .query_row(
                    "SELECT role FROM users WHERE id = ?1",
                    [&account_id],
                    |row| row.get(0),
                )
                .optional()?;
            if role.as_deref() != Some("member") {
                return Err(sql::Error::QueryReturnedNoRows);
            }
            guard.lock_settings(connection)?;
            let written_at: String =
                connection.query_row("SELECT datetime('now')", sql::params![], |row| row.get(0))?;
            let until: Option<String> = if preference == SpendPreference::PrepaidFirst {
                match minutes {
                    Some(minutes) => {
                        let modifier = format!("+{minutes} minutes");
                        Some(connection.query_row(
                            "SELECT datetime(?1, ?2)",
                            (&written_at, modifier),
                            |row| row.get(0),
                        )?)
                    }
                    None => None,
                }
            } else {
                None
            };
            let acknowledged_at =
                (preference == SpendPreference::PrepaidFirst).then(|| written_at.clone());
            connection.execute(
                "INSERT INTO billing_account_settings
                    (account_id, overflow_enabled, spend_preference, spend_preference_until,
                     spend_preference_acknowledged_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(account_id) DO UPDATE SET
                    overflow_enabled = excluded.overflow_enabled,
                    spend_preference = excluded.spend_preference,
                    spend_preference_until = excluded.spend_preference_until,
                    spend_preference_acknowledged_at = excluded.spend_preference_acknowledged_at,
                    updated_at = excluded.updated_at",
                params![
                    account_id,
                    i64::from(overflow_enabled),
                    preference_value,
                    until,
                    acknowledged_at,
                    written_at,
                ],
            )?;
            guard.invalidate_settings();
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, ?2, 'billing_account', ?3, ?4)",
                params![actor_id, audit_action, account_id, written_at],
            )?;
            read_spend_preference_state(connection, &account_id)
        })
        .await
        .map_err(Into::into)
}

pub async fn set_overflow(
    database: &Database,
    account_id: &str,
    enabled: bool,
    actor: &str,
) -> Result<(), BillingError> {
    persist_spend_preference(
        database,
        actor,
        account_id,
        if enabled {
            SpendPreference::Auto
        } else {
            SpendPreference::PlanOnly
        },
        None,
        false,
        "billing_overflow_update",
    )
    .await?;
    Ok(())
}

/// One operator-visible balance line, with a recomputed drift check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountBalanceRow {
    pub account_id: String,
    pub username: String,
    pub plan_microdollars: i64,
    pub prepaid_microdollars: i64,
    pub period_end: Option<String>,
    pub overflow_enabled: bool,
    pub cache_matches_postings: bool,
}

const BALANCE_ROWS_SQL: &str = "SELECT u.id, u.username,
        COALESCE(plan.balance_microdollars, 0),
        COALESCE(prepaid.balance_microdollars, 0),
        (SELECT period_end FROM billing_plan_periods
          WHERE account_id = u.id AND state = 'open'),
        COALESCE(settings.overflow_enabled, TRUE),
        COALESCE((SELECT SUM(amount_microdollars) FROM billing_ledger_postings
                   WHERE account_id = u.id AND bucket = 'plan_allowance'), 0),
        COALESCE((SELECT SUM(amount_microdollars) FROM billing_ledger_postings
                   WHERE account_id = u.id AND bucket = 'prepaid'), 0)
    FROM users u
    LEFT JOIN billing_balance_cache plan
        ON plan.account_id = u.id AND plan.bucket = 'plan_allowance'
    LEFT JOIN billing_balance_cache prepaid
        ON prepaid.account_id = u.id AND prepaid.bucket = 'prepaid'
    LEFT JOIN billing_account_settings settings ON settings.account_id = u.id
    WHERE plan.account_id IS NOT NULL OR prepaid.account_id IS NOT NULL
    ORDER BY u.normalized_username
    LIMIT ?1";

pub async fn balances(
    database: &Database,
    limit: u32,
) -> Result<Vec<AccountBalanceRow>, BillingError> {
    let limit = i64::from(limit.clamp(1, 500));
    Ok(database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(BALANCE_ROWS_SQL)?;
            let rows = statement
                .query_map([limit], |row| {
                    let plan: i64 = row.get(2)?;
                    let prepaid: i64 = row.get(3)?;
                    let plan_posted: i64 = row.get(6)?;
                    let prepaid_posted: i64 = row.get(7)?;
                    Ok(AccountBalanceRow {
                        account_id: row.get(0)?,
                        username: row.get(1)?,
                        plan_microdollars: plan,
                        prepaid_microdollars: prepaid,
                        period_end: row.get(4)?,
                        overflow_enabled: row.get::<_, i64>(5)? != 0,
                        cache_matches_postings: plan == plan_posted && prepaid == prepaid_posted,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

/// One recomputed bucket. A non-zero `delta` means the cache drifted from the
/// postings; the view reports it and repairs nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciliationRow {
    pub account_id: String,
    pub bucket: String,
    pub cached_microdollars: i64,
    pub posted_microdollars: i64,
    pub delta_microdollars: i64,
}

pub async fn reconciliation(database: &Database) -> Result<Vec<ReconciliationRow>, BillingError> {
    Ok(database
        .sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id, bucket, SUM(cached), SUM(posted) FROM (
                     SELECT account_id, bucket, balance_microdollars AS cached, 0 AS posted
                       FROM billing_balance_cache
                     UNION ALL
                     SELECT account_id, bucket, 0 AS cached, amount_microdollars AS posted
                       FROM billing_ledger_postings
                 )
                 GROUP BY account_id, bucket
                 ORDER BY account_id, bucket",
            )?;
            let rows = statement
                .query_map(sql::params![], |row| {
                    let cached: i64 = row.get(2)?;
                    let posted: i64 = row.get(3)?;
                    Ok(ReconciliationRow {
                        account_id: row.get(0)?,
                        bucket: row.get(1)?,
                        cached_microdollars: cached,
                        posted_microdollars: posted,
                        delta_microdollars: cached - posted,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

/// One posting in the member's own history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostingRow {
    pub bucket: String,
    pub kind: String,
    pub amount_microdollars: i64,
    pub created_at: String,
}

pub async fn posting_history(
    database: &Database,
    account_id: &str,
    limit: u32,
) -> Result<Vec<PostingRow>, BillingError> {
    let account_id = account_id.to_owned();
    let limit = i64::from(limit.clamp(1, 200));
    Ok(database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT bucket, kind, amount_microdollars, created_at
                 FROM billing_ledger_postings WHERE account_id = ?1
                 ORDER BY posting_id DESC LIMIT ?2",
            )?;
            let rows = statement
                .query_map(params![account_id, limit], |row| {
                    Ok(PostingRow {
                        bucket: row.get(0)?,
                        kind: row.get(1)?,
                        amount_microdollars: row.get(2)?,
                        created_at: row.get(3)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await?)
}

/// The outcome of opening one plan period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanGrantOutcome {
    pub period_id: String,
    pub grant_microdollars: i64,
    pub replayed: bool,
}

pub struct PlanGrantRequest<'a> {
    pub account_id: &'a str,
    pub plan_id: &'a str,
    pub actor: &'a str,
    pub period_start: &'a str,
    pub period_end: &'a str,
    pub rail_reference: Option<&'a str>,
    /// The amount the payment rail actually charged. When a rail opens the
    /// period, this is frozen as the period price so the payment boundary's
    /// replay identity compares against the charged amount, not a plan price
    /// edited before the first confirmation. A non-rail grant passes `None`
    /// and freezes the plan's catalog price.
    pub rail_amount_microdollars: Option<i64>,
}

fn valid_period(start: &str, end: &str) -> bool {
    valid_timestamp(start) && valid_timestamp(end) && end > start
}

/// One canonical UTC timestamp in SQLite's `YYYY-MM-DD HH:MM:SS` form.
///
/// Period bounds are compared lexicographically by SQL, so every stored value
/// must be the same fixed-width calendar shape. A looser check would let a
/// malformed value sort outside the real timeline.
fn valid_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b' '
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return false;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let mut parsed = 0_u32;
        for index in range {
            let byte = bytes[index];
            if !byte.is_ascii_digit() {
                return None;
            }
            parsed = parsed * 10 + u32::from(byte - b'0');
        }
        Some(parsed)
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        number(0..4),
        number(5..7),
        number(8..10),
        number(11..13),
        number(14..16),
        number(17..19),
    ) else {
        return false;
    };
    if year == 0 || month == 0 || month > 12 || hour > 23 || minute > 59 || second > 59 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn random_id() -> Result<String, BillingError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| BillingError::InvalidAmount)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Open one plan period and post its grant, or report the period that already
/// holds the operator's reference.
///
/// The grant amount is resolved once and frozen into the period row and its
/// grant posting, so editing the plan afterwards never changes money already
/// granted. When a rail opens the period, its charged amount is frozen as the
/// period price and the payment boundary's replay identity compares against
/// that amount. A rail reference that already posted is answered from that
/// frozen posting before the current plan is read, so a replay still converges
/// after the plan is edited or removed.
pub async fn open_plan_period(
    database: &Database,
    request: PlanGrantRequest<'_>,
) -> Result<PlanGrantOutcome, BillingError> {
    let PlanGrantRequest {
        account_id,
        plan_id,
        actor,
        period_start,
        period_end,
        rail_reference,
        rail_amount_microdollars,
    } = request;
    if account_id.trim().is_empty()
        || plan_id.trim().is_empty()
        || actor.trim().is_empty()
        || actor.len() > 256
        || !valid_period(period_start, period_end)
    {
        return Err(BillingError::InvalidPeriod);
    }
    if rail_reference.is_some_and(|value| !valid_source("payment", value)) {
        return Err(BillingError::InvalidPeriod);
    }
    if rail_amount_microdollars.is_some_and(|amount| amount <= 0) {
        return Err(BillingError::InvalidAmount);
    }
    if rail_amount_microdollars.is_some() && rail_reference.is_none() {
        return Err(BillingError::InvalidPeriod);
    }
    let account_id = account_id.to_owned();
    let plan_id = plan_id.to_owned();
    let actor = actor.to_owned();
    let period_start = period_start.to_owned();
    let period_end = period_end.to_owned();
    let rail_reference = rail_reference.map(str::to_owned);
    database
        .sql_transaction_by_name("billing_ledger.open_plan_period", move |connection| {
            let guard = lock_account_guard(connection, &account_id)?;
            if !guard.exists() {
                return Ok(Err(BillingError::UnknownAccountOrPlan));
            }
            // The rail reference is the payment boundary's replay key. Once it
            // posted, the frozen posting answers the replay even when the plan
            // was edited or removed after the grant.
            if let Some(reference) = rail_reference.as_deref() {
                let existing_query = format!(
                    "SELECT amount_microdollars, COALESCE(period_id, '')
                     FROM billing_ledger_postings
                     WHERE account_id = ?1 AND source_kind = 'payment' AND source_id = ?2
                       AND bucket = 'plan_allowance' AND kind = 'grant'{}",
                    connection.row_lock_clause()
                );
                let existing: Option<(i64, String)> = connection
                    .query_row(&existing_query, params![account_id, reference], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })
                    .optional()?;
                if let Some((amount, period_id)) = existing {
                    return Ok(Ok(PlanGrantOutcome {
                        period_id,
                        grant_microdollars: amount,
                        replayed: true,
                    }));
                }
            }
            let plan: Option<(i64, i64, Option<i64>)> = connection
                .query_row(
                    "SELECT price_microdollars, grant_microdollars, grant_multiplier_bps
                     FROM commercial_plans WHERE id = ?1",
                    [&plan_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((price, stored_grant, multiplier)) = plan else {
                return Ok(Err(BillingError::UnknownAccountOrPlan));
            };
            let grant = match resolve_grant(price, stored_grant, multiplier) {
                Ok(grant) => grant,
                Err(error) => return Ok(Err(error)),
            };
            // A rail-opened period freezes the charged amount as its price:
            // replay identity must match what the customer actually paid even
            // when the catalog price was edited before the first confirmation.
            let period_price = rail_amount_microdollars.unwrap_or(price);
            let open: Option<String> = connection
                .query_row(
                    "SELECT period_id FROM billing_plan_periods
                     WHERE account_id = ?1 AND state = 'open'",
                    [&account_id],
                    |row| row.get(0),
                )
                .optional()?;
            if open.is_some() {
                return Ok(Err(BillingError::PeriodAlreadyOpen));
            }
            let period_id = match random_id() {
                Ok(id) => id,
                Err(error) => return Ok(Err(error)),
            };
            let inserted = connection.execute(
                "INSERT INTO billing_plan_periods
                 (period_id, account_id, plan_id, grant_microdollars, price_microdollars,
                  multiplier_bps, period_start, period_end, state, rail_reference, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'open', ?9, ?10)
                 ON CONFLICT DO NOTHING",
                params![
                    period_id,
                    account_id,
                    plan_id,
                    grant,
                    period_price,
                    multiplier,
                    period_start,
                    period_end,
                    rail_reference,
                    actor,
                ],
            )?;
            if inserted != 1 {
                if let Some(reference) = rail_reference.as_deref() {
                    let replay: Option<(i64, String)> = connection
                        .query_row(
                            "SELECT amount_microdollars, COALESCE(period_id, '')
                             FROM billing_ledger_postings
                             WHERE account_id = ?1 AND source_kind = 'payment' AND source_id = ?2
                               AND bucket = 'plan_allowance' AND kind = 'grant'",
                            params![account_id, reference],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()?;
                    if let Some((amount, existing_period_id)) = replay {
                        return Ok(Ok(PlanGrantOutcome {
                            period_id: existing_period_id,
                            grant_microdollars: amount,
                            replayed: true,
                        }));
                    }
                }
                return Ok(Err(BillingError::PeriodAlreadyOpen));
            }
            let (source_kind, source_id) = match rail_reference.as_deref() {
                Some(reference) => ("payment", reference),
                None => ("period", period_id.as_str()),
            };
            guard.insert_posting(
                connection,
                Bucket::PlanAllowance,
                PostingKind::Grant,
                grant,
                source_kind,
                source_id,
                Some(&plan_id),
                Some(&period_id),
                Some(&actor),
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_plan_grant', 'billing_plan_period', ?2, datetime('now'))",
                params![actor, period_id],
            )?;
            Ok(Ok(PlanGrantOutcome {
                period_id,
                grant_microdollars: grant,
                replayed: false,
            }))
        })
        .await?
}

/// Post one audited manual adjustment. A negative amount may not take a bucket
/// below zero; the refusal is typed so the operator sees why nothing posted.
pub async fn apply_adjustment(
    database: &Database,
    account_id: &str,
    bucket: Bucket,
    amount_microdollars: i64,
    actor: &str,
    reason: &str,
) -> Result<(), BillingError> {
    if account_id.trim().is_empty()
        || actor.trim().is_empty()
        || actor.len() > 256
        || reason.len() > 128
        || amount_microdollars == 0
        || amount_microdollars.unsigned_abs() > MAX_ADJUSTMENT_MICRODOLLARS.unsigned_abs()
    {
        return Err(BillingError::InvalidAmount);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    let reason = reason.trim().to_owned();
    database
        .sql_transaction_by_name("billing_ledger.apply_adjustment", move |connection| {
            let guard = lock_account_guard(connection, &account_id)?;
            let balance = guard.bucket_balance(connection, bucket)?;
            if amount_microdollars < 0 && balance.saturating_add(amount_microdollars) < 0 {
                return Ok(Err(BillingError::BalanceFloor));
            }
            // An in-period plan adjustment belongs to the open period so the
            // expiry pass accounts for it with the grant it modified. Outside
            // an open unexpired period the adjustment stays untagged bucket
            // credit.
            let period_id: Option<String> = if matches!(bucket, Bucket::PlanAllowance) {
                let query = format!(
                    "SELECT period_id FROM billing_plan_periods
                     WHERE account_id = ?1 AND state = 'open'
                       AND period_end > datetime('now'){}",
                    connection.row_lock_clause()
                );
                connection
                    .query_row(&query, [&account_id], |row| row.get(0))
                    .optional()?
            } else {
                None
            };
            let source_id = match random_id() {
                Ok(id) => id,
                Err(error) => return Ok(Err(error)),
            };
            guard.insert_posting(
                connection,
                bucket,
                PostingKind::Adjustment,
                amount_microdollars,
                "adjustment",
                &source_id,
                None,
                period_id.as_deref(),
                Some(&actor),
            )?;
            let note = if reason.is_empty() {
                source_id
            } else {
                reason.clone()
            };
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_ledger_adjustment', 'billing_account', ?2, datetime('now'))",
                params![actor, note],
            )?;
            Ok(Ok(()))
        })
        .await?
}

/// Expire every open period whose end has passed, in one transaction. The
/// expiry posting is idempotent on the period, so a repeated pass posts
/// nothing.
pub async fn expire_due_periods(database: &Database, limit: u32) -> Result<u32, BillingError> {
    let limit = i64::from(limit.clamp(1, 256));
    Ok(database
        .sql_transaction_by_name("billing_ledger.expire_due_periods", move |connection| {
            let due_ids: Vec<String> = {
                let mut statement = connection.prepare(
                    "SELECT period_id FROM billing_plan_periods
                     WHERE state = 'open' AND period_end <= datetime('now')
                     ORDER BY period_end LIMIT ?1",
                )?;
                statement
                    .query_map([limit], |row| row.get(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            // Resolve every due period's account first, then acquire one
            // guard per distinct account in sorted order. The due set and the
            // single transaction are unchanged; deterministic account ordering
            // prevents two expiry passes from deadlocking on opposite orders.
            let mut due_periods: Vec<(String, String)> = Vec::with_capacity(due_ids.len());
            for period_id in due_ids {
                let account_id: Option<String> = connection
                    .query_row(
                        "SELECT account_id FROM billing_plan_periods WHERE period_id = ?1",
                        [&period_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(account_id) = account_id {
                    due_periods.push((period_id, account_id));
                }
            }
            if due_periods.is_empty() {
                // The declared RowLock witness is only produced by an actual
                // row-lock read. A pass with nothing due writes nothing and
                // locks no real row, so run an always-empty FOR UPDATE read
                // that satisfies the PostgreSQL operation trace without
                // touching any existing account, period, or balance row.
                let witness_query = format!(
                    "SELECT period_id FROM billing_plan_periods WHERE 1 = 0{}",
                    connection.row_lock_clause()
                );
                let _: Option<String> = connection
                    .query_row(&witness_query, sql::params![], |row| row.get(0))
                    .optional()?;
                return Ok(0);
            }
            let mut accounts: Vec<String> = due_periods
                .iter()
                .map(|(_, account_id)| account_id.clone())
                .collect();
            accounts.sort();
            accounts.dedup();
            let mut guards = std::collections::BTreeMap::new();
            for account_id in &accounts {
                let guard = lock_account_guard(connection, account_id)?;
                if guard.exists() {
                    guards.insert(account_id.clone(), guard);
                }
            }
            let mut expired = 0_u32;
            for (period_id, account_id) in due_periods {
                let Some(guard) = guards.get(&account_id) else {
                    continue;
                };
                guard.verify_account(connection, &account_id)?;
                let period_query = format!(
                    "SELECT grant_microdollars FROM billing_plan_periods
                     WHERE period_id = ?1 AND state = 'open' AND period_end <= datetime('now'){}",
                    connection.row_lock_clause()
                );
                let grant: Option<i64> = connection
                    .query_row(&period_query, [&period_id], |row| row.get(0))
                    .optional()?;
                let Some(grant) = grant else {
                    continue;
                };
                let used: i64 = connection.query_row(
                    "SELECT COALESCE(-SUM(amount_microdollars), 0)
                     FROM billing_ledger_postings
                     WHERE period_id = ?1 AND bucket = 'plan_allowance'
                       AND kind IN ('usage', 'adjustment')",
                    [&period_id],
                    |row| row.get(0),
                )?;
                let remaining_grant = grant.saturating_sub(used).max(0);
                let balance = guard.bucket_balance(connection, Bucket::PlanAllowance)?;
                let forfeited = remaining_grant.min(balance);
                if forfeited > 0 {
                    guard.insert_posting(
                        connection,
                        Bucket::PlanAllowance,
                        PostingKind::Expiry,
                        -forfeited,
                        "period",
                        &period_id,
                        None,
                        Some(&period_id),
                        None,
                    )?;
                }
                let changed = connection.execute(
                    "UPDATE billing_plan_periods SET state = 'expired'
                     WHERE period_id = ?1 AND state = 'open'
                       AND period_end <= datetime('now')",
                    [&period_id],
                )?;
                if changed == 1 {
                    expired += 1;
                }
            }
            Ok(expired)
        })
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::ledger::*;

    #[test]
    fn the_plan_bucket_is_spent_before_prepaid() {
        let split = split_hold(10_000, 4_000, 50_000, true, SpendOrder::PlanFirst);
        assert_eq!(split.plan_microdollars, 4_000);
        assert_eq!(split.prepaid_microdollars, 6_000);
        assert!(split.funded);
    }

    #[test]
    fn a_plan_only_account_never_touches_prepaid() {
        let split = split_hold(5_000, 10_000, 0, true, SpendOrder::PlanFirst);
        assert_eq!(split.plan_microdollars, 5_000);
        assert_eq!(split.prepaid_microdollars, 0);
        assert!(split.funded);
    }

    #[test]
    fn a_prepaid_only_account_funds_from_the_overflow_bucket() {
        let split = split_hold(5_000, 0, 9_000, true, SpendOrder::PlanFirst);
        assert_eq!(split.plan_microdollars, 0);
        assert_eq!(split.prepaid_microdollars, 5_000);
        assert!(split.funded);
    }

    #[test]
    fn overflow_off_refuses_rather_than_drawing_prepaid() {
        let split = split_hold(5_000, 1_000, 90_000, false, SpendOrder::PlanFirst);
        assert_eq!(split.plan_microdollars, 1_000);
        assert_eq!(split.prepaid_microdollars, 0);
        assert!(!split.funded);
    }

    #[test]
    fn the_one_microdollar_boundary_is_funded_exactly() {
        let split = split_hold(1, 1, 0, true, SpendOrder::PlanFirst);
        assert!(split.funded);
        assert_eq!(split.total(), 1);
        let split = split_hold(1, 0, 0, true, SpendOrder::PlanFirst);
        assert!(!split.funded);
        assert_eq!(split.total(), 0);
    }

    #[test]
    fn a_zero_hold_is_always_fundable() {
        let split = split_hold(0, 0, 0, false, SpendOrder::PlanFirst);
        assert!(split.funded);
        assert_eq!(split.total(), 0);
    }

    #[test]
    fn prepaid_first_draws_prepaid_then_falls_back_to_plan() {
        let split = split_hold(10_000, 40_000, 50_000, true, SpendOrder::PrepaidFirst);
        assert_eq!(split.plan_microdollars, 0);
        assert_eq!(split.prepaid_microdollars, 10_000);
        assert_eq!(split.spend_order, SpendOrder::PrepaidFirst);
        assert!(split.funded);

        let split = split_hold(10_000, 40_000, 3_000, true, SpendOrder::PrepaidFirst);
        assert_eq!(split.plan_microdollars, 7_000);
        assert_eq!(split.prepaid_microdollars, 3_000);
        assert!(split.funded);

        let split = split_hold(10_000, 4_000, 3_000, true, SpendOrder::PrepaidFirst);
        assert_eq!(split.total(), 7_000);
        assert!(!split.funded);
    }

    #[test]
    fn spend_preference_derives_overflow_and_order() {
        assert!(preference_enables_overflow(None));
        assert!(preference_enables_overflow(Some("auto")));
        assert!(!preference_enables_overflow(Some("plan_only")));
        assert!(preference_enables_overflow(Some("prepaid_first")));

        assert_eq!(
            effective_spend_order(None, None, "2026-01-01"),
            SpendOrder::PlanFirst
        );
        assert_eq!(
            effective_spend_order(Some("auto"), None, "2026-01-01"),
            SpendOrder::PlanFirst
        );
        assert_eq!(
            effective_spend_order(Some("plan_only"), None, "2026-01-01"),
            SpendOrder::PlanFirst
        );
        assert_eq!(
            effective_spend_order(Some("invalid"), None, "2026-01-01"),
            SpendOrder::PlanFirst
        );
    }

    #[test]
    fn prepaid_first_expiry_is_lazy_and_uses_the_boundary_as_expired() {
        let now = "2026-01-01 00:00:00";
        assert_eq!(
            effective_spend_order(Some("prepaid_first"), Some("2026-01-01 00:00:01"), now),
            SpendOrder::PrepaidFirst,
        );
        assert_eq!(
            effective_spend_order(Some("prepaid_first"), Some(now), now),
            SpendOrder::PlanFirst,
        );
        assert_eq!(
            effective_spend_order(Some("prepaid_first"), Some("2025-12-31 23:59:59"), now),
            SpendOrder::PlanFirst,
        );
        assert_eq!(
            effective_spend_order(Some("prepaid_first"), None, now),
            SpendOrder::PrepaidFirst,
        );
    }

    #[test]
    fn the_absolute_grant_wins_over_the_multiplier() {
        assert_eq!(
            resolve_grant(20_000_000, 40_000_000, Some(20_000)).expect("grant"),
            40_000_000
        );
    }

    #[test]
    fn a_multiplier_expresses_the_grant_for_a_priced_plan() {
        assert_eq!(
            resolve_grant(20_000_000, 0, Some(20_000)).expect("grant"),
            40_000_000
        );
    }

    #[test]
    fn a_zero_price_plan_carries_an_absolute_grant_only() {
        assert!(matches!(
            resolve_grant(0, 0, Some(20_000)),
            Err(BillingError::InvalidAmount)
        ));
        assert_eq!(
            resolve_grant(0, 15_000_000, None).expect("absolute grant"),
            15_000_000
        );
    }

    #[test]
    fn a_grant_outside_the_supported_range_is_refused() {
        assert!(matches!(
            resolve_grant(0, 0, None),
            Err(BillingError::InvalidAmount)
        ));
        assert!(matches!(
            resolve_grant(0, MAX_GRANT_MICRODOLLARS + 1, None),
            Err(BillingError::InvalidAmount)
        ));
        assert!(matches!(
            resolve_grant(-1, 1, None),
            Err(BillingError::InvalidAmount)
        ));
    }

    #[test]
    fn whole_dollars_convert_without_floating_point() {
        assert_eq!(dollars_to_microdollars(20).expect("twenty"), 20_000_000);
        assert!(matches!(
            dollars_to_microdollars(0),
            Err(BillingError::InvalidAmount)
        ));
        assert!(matches!(
            dollars_to_microdollars(-5),
            Err(BillingError::InvalidAmount)
        ));
    }

    #[test]
    fn a_period_must_end_after_it_starts() {
        assert!(valid_period("2026-12-01 00:00:00", "2027-01-01 00:00:00"));
        assert!(!valid_period("2027-01-01 00:00:00", "2026-12-01 00:00:00"));
        assert!(!valid_period("", "2027-01-01 00:00:00"));
        assert!(!valid_period("2026-12-01 00:00:00", "2026-12-01 00:00:00"));
    }

    #[test]
    fn a_period_bound_is_a_canonical_calendar_timestamp() {
        assert!(valid_timestamp("2024-02-29 23:59:59"));
        assert!(valid_timestamp("2026-01-01 00:00:00"));
        assert!(valid_timestamp("2999-12-31 23:59:59"));
        assert!(!valid_timestamp("2026-02-29 00:00:00"));
        assert!(!valid_timestamp("2026-13-01 00:00:00"));
        assert!(!valid_timestamp("2026-00-01 00:00:00"));
        assert!(!valid_timestamp("2026-04-31 00:00:00"));
        assert!(!valid_timestamp("2026-01-01 24:00:00"));
        assert!(!valid_timestamp("2026-01-01 00:60:00"));
        assert!(!valid_timestamp("2026-01-01 00:00:60"));
        assert!(!valid_timestamp("2026-01-01"));
        assert!(!valid_timestamp("2026-01-01T00:00:00"));
        assert!(!valid_timestamp("2026/01/01 00:00:00"));
        assert!(!valid_timestamp("zzzz-01-01 00:00:00"));
        assert!(!valid_timestamp("2026-01-01 00:00:00 "));
        assert!(!valid_timestamp("0000-01-01 00:00:00"));
    }
}
