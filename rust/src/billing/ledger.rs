//! Append-only ledger postings, cached bucket balances, and admission splits.
//!
//! A balance is derived, never stored as authority: `billing_balance_cache` is
//! maintained from postings by a trigger in the same transaction, and the
//! reconciliation view recomputes it instead of repairing it. Every posting is
//! integer microdollars and idempotent on its source, so a replay writes
//! nothing and a duplicate settlement cannot debit twice.

use tokio_rusqlite::rusqlite::{Connection, OptionalExtension, params};

use super::BillingError;
use crate::db::Database;

/// The plan allowance bucket: one period's frozen dollar grant.
pub const PLAN_BUCKET: &str = "plan_allowance";
/// The prepaid bucket: service credit the account holds.
pub const PREPAID_BUCKET: &str = "prepaid";

/// Longest accepted operator payment reference.
pub const RAIL_REFERENCE_MAX: usize = 128;
/// Largest single operator adjustment, in microdollars (10,000 USD).
pub const MAX_ADJUSTMENT_MICRODOLLARS: i64 = 10_000_000_000;
/// Largest plan grant accepted for one period, in microdollars (100,000 USD).
pub const MAX_GRANT_MICRODOLLARS: i64 = 100_000_000_000;

const MICRODOLLARS_PER_DOLLAR: i64 = 1_000_000;
const BASIS_POINTS: i64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendOrder {
    PlanFirst,
    PrepaidFirst,
}

impl SpendOrder {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlanFirst => "plan_first",
            Self::PrepaidFirst => "prepaid_first",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plan_first" => Some(Self::PlanFirst),
            "prepaid_first" => Some(Self::PrepaidFirst),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendPreference {
    Auto,
    PlanOnly,
    PrepaidFirst,
}

impl SpendPreference {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PlanOnly => "plan_only",
            Self::PrepaidFirst => "prepaid_first",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "plan_only" => Some(Self::PlanOnly),
            "prepaid_first" => Some(Self::PrepaidFirst),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpendPreferenceState {
    pub preference: SpendPreference,
    pub until: Option<String>,
    pub acknowledged_at: Option<String>,
    pub effective_order: SpendOrder,
}

#[must_use]
pub fn effective_spend_order(
    preference: Option<&str>,
    until: Option<&str>,
    now: &str,
) -> SpendOrder {
    match preference.and_then(SpendPreference::parse) {
        Some(SpendPreference::PrepaidFirst) if until.is_some_and(|expiry| expiry <= now) => {
            SpendOrder::PlanFirst
        }
        Some(SpendPreference::PrepaidFirst) => SpendOrder::PrepaidFirst,
        Some(SpendPreference::Auto | SpendPreference::PlanOnly) | None => SpendOrder::PlanFirst,
    }
}

#[must_use]
pub fn preference_enables_overflow(preference: Option<&str>) -> bool {
    !matches!(
        preference.and_then(SpendPreference::parse),
        Some(SpendPreference::PlanOnly)
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    PlanAllowance,
    Prepaid,
}

impl Bucket {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PlanAllowance => PLAN_BUCKET,
            Self::Prepaid => PREPAID_BUCKET,
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            PLAN_BUCKET => Some(Self::PlanAllowance),
            PREPAID_BUCKET => Some(Self::Prepaid),
            _ => None,
        }
    }
}

/// Posting kinds. The vocabulary is complete at creation so the payment
/// boundary adds no migration just to name a `topup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostingKind {
    Grant,
    Topup,
    Usage,
    Expiry,
    Refund,
    Chargeback,
    Adjustment,
}

impl PostingKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grant => "grant",
            Self::Topup => "topup",
            Self::Usage => "usage",
            Self::Expiry => "expiry",
            Self::Refund => "refund",
            Self::Chargeback => "chargeback",
            Self::Adjustment => "adjustment",
        }
    }
}

/// One admission snapshot: the funds a request may draw and where they came
/// from. The split is fixed before the request row exists and never recomputed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionSplit {
    pub plan_microdollars: i64,
    pub prepaid_microdollars: i64,
    pub period_id: Option<String>,
    pub overflow_enabled: bool,
    pub spend_order: SpendOrder,
    pub topup_hint_microdollars: Option<i64>,
    pub funded: bool,
}

impl AdmissionSplit {
    /// The part of the hold this split funds.
    ///
    /// Saturating because it only ever reports; the funded check compares the
    /// same sum against the hold and never lets an overflow wrap into a false
    /// success.
    #[must_use]
    pub fn total(&self) -> i64 {
        self.plan_microdollars
            .saturating_add(self.prepaid_microdollars)
    }
}

/// Allocate one hold across the two buckets in the snapshotted order.
/// Pure so the order is unit-testable without a database.
#[must_use]
pub fn split_hold(
    hold_microdollars: i64,
    plan_available_microdollars: i64,
    prepaid_available_microdollars: i64,
    overflow_enabled: bool,
    spend_order: SpendOrder,
) -> AdmissionSplit {
    let hold = hold_microdollars.max(0);
    let (plan, prepaid) = match spend_order {
        SpendOrder::PlanFirst => {
            let plan = hold.min(plan_available_microdollars.max(0));
            let remaining = hold.saturating_sub(plan);
            let prepaid = if overflow_enabled {
                remaining.min(prepaid_available_microdollars.max(0))
            } else {
                0
            };
            (plan, prepaid)
        }
        SpendOrder::PrepaidFirst => {
            let prepaid = if overflow_enabled {
                hold.min(prepaid_available_microdollars.max(0))
            } else {
                0
            };
            let remaining = hold.saturating_sub(prepaid);
            let plan = remaining.min(plan_available_microdollars.max(0));
            (plan, prepaid)
        }
    };
    AdmissionSplit {
        plan_microdollars: plan,
        prepaid_microdollars: prepaid,
        period_id: None,
        overflow_enabled,
        spend_order,
        topup_hint_microdollars: None,
        funded: plan.saturating_add(prepaid) >= hold,
    }
}

/// Resolve one plan's frozen dollar grant from its stored quota and the
/// multiplier an admin may have used to express it.
///
/// The absolute quota wins because a zero-price plan cannot express a grant any
/// other way; the multiplier is only how an admin described the quota, not the
/// authority (ADR-0015 decision 3).
pub fn resolve_grant(
    price_microdollars: i64,
    grant_microdollars: i64,
    multiplier_bps: Option<i64>,
) -> Result<i64, BillingError> {
    if price_microdollars < 0 || grant_microdollars < 0 {
        return Err(BillingError::InvalidAmount);
    }
    let grant = if grant_microdollars > 0 {
        grant_microdollars
    } else {
        let Some(multiplier_bps) = multiplier_bps else {
            return Err(BillingError::InvalidAmount);
        };
        if multiplier_bps <= 0 || price_microdollars == 0 {
            return Err(BillingError::InvalidAmount);
        }
        let numerator = i128::from(price_microdollars) * i128::from(multiplier_bps);
        i64::try_from(numerator / i128::from(BASIS_POINTS))
            .map_err(|_| BillingError::InvalidAmount)?
    };
    if grant <= 0 || grant > MAX_GRANT_MICRODOLLARS {
        return Err(BillingError::InvalidAmount);
    }
    Ok(grant)
}

/// Whole dollars to microdollars for an operator-entered amount.
pub fn dollars_to_microdollars(dollars: i64) -> Result<i64, BillingError> {
    if !(1..=MAX_GRANT_MICRODOLLARS / MICRODOLLARS_PER_DOLLAR).contains(&dollars) {
        return Err(BillingError::InvalidAmount);
    }
    dollars
        .checked_mul(MICRODOLLARS_PER_DOLLAR)
        .ok_or(BillingError::InvalidAmount)
}

fn valid_source(kind: &str, id: &str) -> bool {
    !kind.trim().is_empty()
        && kind.len() <= 32
        && !id.trim().is_empty()
        && id.len() <= RAIL_REFERENCE_MAX
}

/// Insert one posting. Returns its id when a row was written: `None` means
/// the same `(source, bucket, kind)` already exists, which is a replay.
///
/// Ten positional arguments are one posting row: account, bucket, kind, amount,
/// source kind, source id, plan, period, and actor. A struct here would rename
/// the same ten facts at every call site without removing one of them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert_posting(
    connection: &Connection,
    account_id: &str,
    bucket: Bucket,
    kind: PostingKind,
    amount_microdollars: i64,
    source_kind: &str,
    source_id: &str,
    plan_id: Option<&str>,
    period_id: Option<&str>,
    actor: Option<&str>,
) -> Result<Option<i64>, tokio_rusqlite::rusqlite::Error> {
    if amount_microdollars == 0 || !valid_source(source_kind, source_id) {
        return Err(tokio_rusqlite::rusqlite::Error::InvalidQuery);
    }
    let inserted = connection.execute(
        "INSERT INTO billing_ledger_postings
         (account_id, bucket, kind, amount_microdollars, source_kind, source_id,
          plan_id, period_id, actor)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(source_kind, source_id, bucket, kind) DO NOTHING",
        params![
            account_id,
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
    Ok((inserted == 1).then(|| connection.last_insert_rowid()))
}

pub(crate) fn bucket_balance(
    connection: &Connection,
    account_id: &str,
    bucket: Bucket,
) -> Result<i64, tokio_rusqlite::rusqlite::Error> {
    connection
        .query_row(
            "SELECT balance_microdollars FROM billing_balance_cache
             WHERE account_id = ?1 AND bucket = ?2",
            params![account_id, bucket.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map(Option::unwrap_or_default)
}

/// Money already committed to requests that are still in flight. Expired rows
/// are excluded by predicate, so a crashed request cannot hold funds forever.
pub(crate) fn active_holds(
    connection: &Connection,
    account_id: &str,
    bucket: Bucket,
) -> Result<i64, tokio_rusqlite::rusqlite::Error> {
    let column = match bucket {
        Bucket::PlanAllowance => "plan_microdollars",
        Bucket::Prepaid => "prepaid_microdollars",
    };
    let sql = format!(
        "SELECT COALESCE(SUM({column}), 0) FROM billing_reservation_splits
         WHERE account_id = ?1 AND state = 'active'
           AND expires_at > datetime('now')"
    );
    connection.query_row(&sql, [account_id], |row| row.get(0))
}

/// Read the account's open period, cached balances, and overflow preference,
/// then allocate one hold. Everything is read inside the caller's existing
/// admission transaction, so two concurrent admissions cannot spend the same
/// microdollar.
pub(crate) fn admission_split(
    connection: &Connection,
    account_id: &str,
    hold_microdollars: i64,
    default_topup_microdollars: Option<i64>,
) -> Result<AdmissionSplit, tokio_rusqlite::rusqlite::Error> {
    let period: Option<String> = connection
        .query_row(
            "SELECT period_id FROM billing_plan_periods
             WHERE account_id = ?1 AND state = 'open' AND period_end > datetime('now')",
            [account_id],
            |row| row.get(0),
        )
        .optional()?;
    let settings: Option<(Option<String>, Option<String>, Option<i64>)> = connection
        .query_row(
            "SELECT spend_preference, spend_preference_until, auto_topup_amount_microdollars
             FROM billing_account_settings WHERE account_id = ?1",
            [account_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let (preference, until, configured_topup) = settings.unwrap_or((None, None, None));
    let now: String = connection.query_row("SELECT datetime('now')", [], |row| row.get(0))?;
    let spend_order = effective_spend_order(preference.as_deref(), until.as_deref(), &now);
    let overflow_enabled = preference_enables_overflow(preference.as_deref());
    let topup_hint = configured_topup.or(default_topup_microdollars);
    // An expired period stops funding admission before its expiry posting
    // lands, so this predicate is the only eligibility authority.
    let plan_available = match period {
        Some(_) => bucket_balance(connection, account_id, Bucket::PlanAllowance)?
            .saturating_sub(active_holds(connection, account_id, Bucket::PlanAllowance)?),
        None => 0,
    };
    let prepaid_available = bucket_balance(connection, account_id, Bucket::Prepaid)?
        .saturating_sub(active_holds(connection, account_id, Bucket::Prepaid)?);
    let mut split = split_hold(
        hold_microdollars,
        plan_available,
        prepaid_available,
        overflow_enabled,
        spend_order,
    );
    split.period_id = period;
    split.topup_hint_microdollars = topup_hint;
    Ok(split)
}

pub(crate) fn write_split(
    connection: &Connection,
    request_id: i64,
    account_id: &str,
    split: &AdmissionSplit,
    ttl_seconds: i64,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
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
pub(crate) fn settle_usage(
    connection: &Connection,
    request_id: i64,
    account_id: &str,
    amount_microdollars: i64,
    source_kind: &str,
    source_id: &str,
) -> Result<Option<UsageOutcome>, tokio_rusqlite::rusqlite::Error> {
    let split: Option<(String, i64, i64, Option<String>, i64, String)> = connection
        .query_row(
            "SELECT account_id, plan_microdollars, prepaid_microdollars, period_id,
                    overflow_enabled, spend_order
             FROM billing_reservation_splits WHERE request_id = ?1",
            [request_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()?;
    let Some((split_account, split_plan, split_prepaid, period_id, overflow, stored_order)) = split
    else {
        // A request admitted before accounting existed holds no ledger funds,
        // so there is nothing to debit and nothing to invent.
        return Ok(None);
    };
    if split_account != account_id || amount_microdollars < 0 {
        return Err(tokio_rusqlite::rusqlite::Error::InvalidQuery);
    }
    let spend_order = SpendOrder::parse(&stored_order).unwrap_or(SpendOrder::PlanFirst);
    let (plan_debit, prepaid_debit, remaining) = match spend_order {
        SpendOrder::PlanFirst => {
            let plan_balance = bucket_balance(connection, account_id, Bucket::PlanAllowance)?;
            let plan_debit = amount_microdollars.min(split_plan).min(plan_balance);
            let mut remaining = amount_microdollars.saturating_sub(plan_debit);
            let mut prepaid_debit = 0;
            if remaining > 0 && overflow != 0 {
                let prepaid_balance = bucket_balance(connection, account_id, Bucket::Prepaid)?;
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
            let prepaid_balance = bucket_balance(connection, account_id, Bucket::Prepaid)?;
            let prepaid_debit = if overflow != 0 {
                amount_microdollars.min(split_prepaid).min(prepaid_balance)
            } else {
                0
            };
            let mut remaining = amount_microdollars.saturating_sub(prepaid_debit);
            let plan_balance = bucket_balance(connection, account_id, Bucket::PlanAllowance)?;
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
        posted |= insert_posting(
            connection,
            account_id,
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
        let id = insert_posting(
            connection,
            account_id,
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
    connection.execute(
        "UPDATE billing_reservation_splits
         SET state = 'settled', settled_at = CURRENT_TIMESTAMP,
             shortfall_microdollars = ?2
         WHERE request_id = ?1",
        params![request_id, remaining],
    )?;
    Ok(Some(UsageOutcome {
        plan_microdollars: plan_debit,
        prepaid_microdollars: prepaid_debit,
        shortfall_microdollars: remaining,
        posted,
        prepaid_posting_id,
    }))
}

/// Release one split without posting anything. A cancelled request never moved
/// money, so releasing is the whole compensation.
pub(crate) fn release_split(
    connection: &Connection,
    request_id: i64,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    connection.execute(
        "UPDATE billing_reservation_splits
         SET state = 'released', released_at = CURRENT_TIMESTAMP
         WHERE request_id = ?1 AND state = 'active'",
        [request_id],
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
        .call(move |connection| {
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
            .call(move |connection| read_spend_preference_state(connection, &account_id))
            .await?)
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
    connection: &Connection,
    account_id: &str,
) -> Result<SpendPreferenceState, tokio_rusqlite::rusqlite::Error> {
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
        return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
    };
    let effective_order = effective_spend_order(preference.as_deref(), until.as_deref(), &now);
    Ok(SpendPreferenceState {
        preference: preference
            .as_deref()
            .and_then(SpendPreference::parse)
            .unwrap_or(SpendPreference::Auto),
        until,
        acknowledged_at,
        effective_order,
    })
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
        .with_transaction(move |connection| {
            let member: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'member')",
                [&account_id],
                |row| row.get(0),
            )?;
            if !member {
                return Err(tokio_rusqlite::rusqlite::Error::QueryReturnedNoRows);
            }
            let written_at: String =
                connection.query_row("SELECT datetime('now')", [], |row| row.get(0))?;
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
        COALESCE(settings.overflow_enabled, 1),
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
        .call(move |connection| {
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
        .call(|connection| {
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
                .query_map([], |row| {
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
        .call(move |connection| {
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
}

fn valid_period(start: &str, end: &str) -> bool {
    !start.trim().is_empty()
        && start.len() <= 32
        && !end.trim().is_empty()
        && end.len() <= 32
        && end > start
}

fn random_id() -> Result<String, BillingError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| BillingError::InvalidAmount)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Open one plan period and post its grant, or report the period that already
/// holds the operator's reference.
///
/// The amount is resolved once and frozen into the period row, so editing the
/// plan afterwards never changes money already granted.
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
    let account_id = account_id.to_owned();
    let plan_id = plan_id.to_owned();
    let actor = actor.to_owned();
    let period_start = period_start.to_owned();
    let period_end = period_end.to_owned();
    let rail_reference = rail_reference.map(str::to_owned);
    database
        .with_transaction(move |connection| {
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
            if let Some(reference) = rail_reference.as_deref() {
                let existing: Option<(i64, String)> = connection
                    .query_row(
                        "SELECT amount_microdollars, COALESCE(period_id, '')
                         FROM billing_ledger_postings
                         WHERE source_kind = 'payment' AND source_id = ?1
                           AND bucket = 'plan_allowance' AND kind = 'grant'",
                        [reference],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                if let Some((amount, period_id)) = existing {
                    if amount == grant {
                        return Ok(Ok(PlanGrantOutcome {
                            period_id,
                            grant_microdollars: grant,
                            replayed: true,
                        }));
                    }
                    return Ok(Err(BillingError::GrantConflict));
                }
            }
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
            connection.execute(
                "INSERT INTO billing_plan_periods
                 (period_id, account_id, plan_id, grant_microdollars, price_microdollars,
                  multiplier_bps, period_start, period_end, state, rail_reference, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'open', ?9, ?10)",
                params![
                    period_id,
                    account_id,
                    plan_id,
                    grant,
                    price,
                    multiplier,
                    period_start,
                    period_end,
                    rail_reference,
                    actor,
                ],
            )?;
            let (source_kind, source_id) = match rail_reference.as_deref() {
                Some(reference) => ("payment", reference),
                None => ("period", period_id.as_str()),
            };
            insert_posting(
                connection,
                &account_id,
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
                 VALUES (?1, 'billing_plan_grant', 'billing_plan_period', ?2, CURRENT_TIMESTAMP)",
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
        || amount_microdollars.abs() > MAX_ADJUSTMENT_MICRODOLLARS
    {
        return Err(BillingError::InvalidAmount);
    }
    let account_id = account_id.to_owned();
    let actor = actor.to_owned();
    let reason = reason.trim().to_owned();
    database
        .with_transaction(move |connection| {
            let balance = bucket_balance(connection, &account_id, bucket)?;
            if amount_microdollars < 0 && balance.saturating_add(amount_microdollars) < 0 {
                return Ok(Err(BillingError::BalanceFloor));
            }
            let source_id = match random_id() {
                Ok(id) => id,
                Err(error) => return Ok(Err(error)),
            };
            insert_posting(
                connection,
                &account_id,
                bucket,
                PostingKind::Adjustment,
                amount_microdollars,
                "adjustment",
                &source_id,
                None,
                None,
                Some(&actor),
            )?;
            let note = if reason.is_empty() { source_id } else { reason };
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id, created_at)
                 VALUES (?1, 'billing_ledger_adjustment', 'billing_account', ?2, CURRENT_TIMESTAMP)",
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
        .with_transaction(move |connection| {
            let due: Vec<(String, String, i64)> = {
                let mut statement = connection.prepare(
                    "SELECT period_id, account_id, grant_microdollars
                     FROM billing_plan_periods
                     WHERE state = 'open' AND period_end <= datetime('now')
                     ORDER BY period_end LIMIT ?1",
                )?;
                statement
                    .query_map([limit], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let mut expired = 0_u32;
            for (period_id, account_id, grant) in due {
                let used: i64 = connection.query_row(
                    "SELECT COALESCE(-SUM(amount_microdollars), 0)
                     FROM billing_ledger_postings
                     WHERE period_id = ?1 AND bucket = 'plan_allowance'
                       AND kind IN ('usage', 'adjustment')",
                    [&period_id],
                    |row| row.get(0),
                )?;
                let remaining_grant = grant.saturating_sub(used).max(0);
                let balance = bucket_balance(connection, &account_id, Bucket::PlanAllowance)?;
                let forfeited = remaining_grant.min(balance);
                if forfeited > 0 {
                    insert_posting(
                        connection,
                        &account_id,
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
                connection.execute(
                    "UPDATE billing_plan_periods SET state = 'expired'
                     WHERE period_id = ?1 AND state = 'open'",
                    [&period_id],
                )?;
                expired += 1;
            }
            Ok(expired)
        })
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(valid_period("2026-12-01", "2027-01-01"));
        assert!(!valid_period("2027-01-01", "2026-12-01"));
        assert!(!valid_period("", "2027-01-01"));
        assert!(!valid_period("2026-12-01", "2026-12-01"));
    }
}
