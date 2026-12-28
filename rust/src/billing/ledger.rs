//! Pure billing ledger policy and public persistence operation facade.

use crate::billing::BillingError;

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

/// Non-negative whole dollars to microdollars for an automatic top-up
/// threshold.
///
/// Zero is a valid threshold, unlike a top-up amount: the configuration and
/// the account setting both allow it, so the form parser must accept it too.
pub fn threshold_dollars_to_microdollars(dollars: i64) -> Result<i64, BillingError> {
    if !(0..=MAX_GRANT_MICRODOLLARS / MICRODOLLARS_PER_DOLLAR).contains(&dollars) {
        return Err(BillingError::InvalidAmount);
    }
    dollars
        .checked_mul(MICRODOLLARS_PER_DOLLAR)
        .ok_or(BillingError::InvalidAmount)
}

/// Signed whole dollars to microdollars for an operator adjustment.
///
/// A negative amount debits the bucket; zero or a magnitude outside the
/// adjustment bound is refused instead of rounded.
pub fn adjustment_dollars_to_microdollars(dollars: i64) -> Result<i64, BillingError> {
    let magnitude = dollars.checked_abs().ok_or(BillingError::InvalidAmount)?;
    if !(1..=MAX_ADJUSTMENT_MICRODOLLARS / MICRODOLLARS_PER_DOLLAR).contains(&magnitude) {
        return Err(BillingError::InvalidAmount);
    }
    let microdollars = magnitude
        .checked_mul(MICRODOLLARS_PER_DOLLAR)
        .ok_or(BillingError::InvalidAmount)?;
    Ok(if dollars < 0 {
        -microdollars
    } else {
        microdollars
    })
}

pub(crate) fn valid_source(kind: &str, id: &str) -> bool {
    !kind.trim().is_empty()
        && kind.len() <= 32
        && !id.trim().is_empty()
        && id.len() <= RAIL_REFERENCE_MAX
}

pub use crate::db::domains::billing_ledger::{
    AccountBalanceRow, BillingLedgerOperation, BillingService, MemberBalance, PlanGrantOutcome,
    PlanGrantRequest, PostingRow, ReconciliationRow, apply_adjustment, balances,
    billing_ledger_operation_spec, expire_due_periods, member_balance, open_plan_period,
    posting_history, reconciliation, set_overflow,
};
