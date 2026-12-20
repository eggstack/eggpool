//! Durable downstream-user budgets, reservations, and bounded usage reads.

use thiserror::Error;

use crate::db::{Database, DatabaseError};

/// The most rows a usage query returns.
///
/// The query refuses a larger limit, and every surface that shows usage
/// derives its truncation disclosure from this same number, so the console
/// and the member surface disclose one limit rather than two.
pub const USAGE_ROW_CAP: usize = 500;

/// Durable downstream limit period.
///
/// `day` and `month` are UTC calendar periods derived from one clock read.
/// `five_hour` and `week` are anchored periods kept in
/// `user_budget_periods`/`instance_budget_periods`: the five-hour period is
/// session-anchored (it starts at the first admitted request of a new
/// session), and the weekly period preserves a stable per-account reset
/// instant. An anchored window is deliberately *not* rolling — a rolling
/// window answers "remaining" differently at the boundary and would silently
/// change admission outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetWindow {
    Day,
    FiveHour,
    Week,
    Month,
}

impl BudgetWindow {
    /// Every accepted value, in parsing order.
    pub const ALL: [Self; 4] = [Self::Day, Self::FiveHour, Self::Week, Self::Month];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::FiveHour => "five_hour",
            Self::Week => "week",
            Self::Month => "month",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|window| window.as_str() == value)
    }

    /// Period length for an anchored window; `None` for the calendar windows
    /// whose start comes from SQLite's date projection.
    pub const fn anchor_seconds(self) -> Option<i64> {
        match self {
            Self::FiveHour => Some(FIVE_HOUR_SECONDS),
            Self::Week => Some(WEEK_SECONDS),
            Self::Day | Self::Month => None,
        }
    }

    pub const fn is_anchored(self) -> bool {
        self.anchor_seconds().is_some()
    }
}

/// Five hours, matching the provider session convention this period models.
const FIVE_HOUR_SECONDS: i64 = 18_000;
const WEEK_SECONDS: i64 = 604_800;

/// Displayed when an anchored rule has never admitted a request, so no period
/// exists yet. It is a window-start placeholder, never a stored period.
pub const PERIOD_NOT_STARTED: &str = "(not started)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetEnforcement {
    Hard,
    #[default]
    Estimated,
}

impl BudgetEnforcement {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hard => "hard",
            Self::Estimated => "estimated",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hard" => Some(Self::Hard),
            "estimated" => Some(Self::Estimated),
            _ => None,
        }
    }
}

/// Where a budget rule came from.
///
/// The two sources intersect: a plan-sourced cap and an ad-hoc cap for the
/// same model and window are both evaluated, and the tighter one decides. A
/// plan can therefore only tighten an operator's own rule, never loosen it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetRuleSource {
    /// Written directly by an operator.
    Adhoc,
    /// Materialized from an assigned plan.
    Plan,
}

impl BudgetRuleSource {
    /// Every accepted value, in parsing order.
    pub const ALL: [Self; 2] = [Self::Adhoc, Self::Plan];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Adhoc => "adhoc",
            Self::Plan => "plan",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "adhoc" => Some(Self::Adhoc),
            "plan" => Some(Self::Plan),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UserBudgetRule {
    pub id: i64,
    pub model_id: Option<String>,
    pub window: BudgetWindow,
    pub max_requests: Option<i64>,
    pub max_tokens: Option<i64>,
    pub max_microdollars: Option<i64>,
    pub max_concurrent: Option<i64>,
    pub enforcement: BudgetEnforcement,
    /// Whether this rule was written directly or materialized from a plan.
    pub source: BudgetRuleSource,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BudgetDimensionAllowance {
    pub ceiling: Option<i64>,
    pub settled: i64,
    pub held: i64,
    pub remaining: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UserBudgetAllowance {
    pub model_id: Option<String>,
    pub window: BudgetWindow,
    /// Whether the ceiling came from an ad-hoc rule or from a plan.
    pub source: BudgetRuleSource,
    pub window_start: String,
    pub requests: BudgetDimensionAllowance,
    pub tokens: BudgetDimensionAllowance,
    pub microdollars: BudgetDimensionAllowance,
    pub concurrent: BudgetDimensionAllowance,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUsageWindowRow {
    pub username: String,
    pub model_id: String,
    pub window: BudgetWindow,
    pub window_start: String,
    pub request_count: i64,
    pub token_count: i64,
    pub cost_microdollars: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUsageSnapshot {
    pub day_start: String,
    pub month_start: String,
    pub rows: Vec<AdminUsageWindowRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UserBudgetUsage {
    pub model_id: String,
    pub window: BudgetWindow,
    pub window_start: String,
    pub request_count: i64,
    pub token_count: i64,
    pub cost_microdollars: i64,
    pub provider_reported_microdollars: i64,
    pub local_estimated_microdollars: i64,
    pub reservation_fallback_microdollars: i64,
    pub unknown_token_requests: i64,
    pub unknown_cost_requests: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BudgetLimits {
    pub requests: Option<i64>,
    pub tokens: Option<i64>,
    pub microdollars: Option<i64>,
    pub concurrent: Option<i64>,
    pub enforcement: BudgetEnforcement,
}

#[derive(Debug, Error)]
pub enum UserBudgetError {
    #[error("invalid user budget rule")]
    InvalidRule,
    #[error("an active administrator is required")]
    ActorNotAdmin,
    #[error("user does not exist or is unavailable")]
    UserUnavailable,
    #[error("user budget database operation failed: {0}")]
    Database(#[from] DatabaseError),
}

#[derive(Debug, Clone)]
pub struct UserBudgetService {
    pub(crate) database: Database,
    pub(crate) browser_admin_session: Option<crate::web_session::SessionFence>,
}

pub(crate) fn dimension(ceiling: Option<i64>, settled: i64, held: i64) -> BudgetDimensionAllowance {
    BudgetDimensionAllowance {
        remaining: ceiling.map(|limit| limit.saturating_sub(settled).saturating_sub(held)),
        ceiling,
        settled,
        held,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct BudgetPermit {
    pub policy_version: i64,
    pub day_start: String,
    pub month_start: String,
    /// Anchored period starts claimed by this admission. `None` means no
    /// matching rule uses that window, so the reservation records NULL and the
    /// projection treats it as "not applicable", never as "epoch".
    pub five_hour_start: Option<String>,
    pub week_start: Option<String>,
}

impl BudgetPermit {
    /// The period start a rule's window is evaluated in.
    ///
    /// `None` means this admission claimed no period for that window, so the
    /// cap cannot be evaluated. Callers fail closed instead of skipping it.
    pub(crate) fn window_start(&self, window: BudgetWindow) -> Option<&str> {
        match window {
            BudgetWindow::Day => Some(&self.day_start),
            BudgetWindow::Month => Some(&self.month_start),
            BudgetWindow::FiveHour => self.five_hour_start.as_deref(),
            BudgetWindow::Week => self.week_start.as_deref(),
        }
    }
}

/// Conservative price provenance recorded with each held reservation.
/// Only the operator tariff is ever recorded; estimated holds keep a NULL
/// price source so estimates can never be mistaken for a hard price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BudgetPriceSource {
    OperatorTariff,
}

impl BudgetPriceSource {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::OperatorTariff => "operator_tariff",
        }
    }
}

/// Per-request worst-case proof assembled by the coordinator from admission
/// facts (input/output bounds), the operator tariff snapshot for the selected
/// provider, and nothing else. Every value is an immutable request property;
/// the publication transaction only decides against it, so there is no
/// check-then-dispatch gap.
///
/// Formal accounting assumptions:
/// - `input_worst_case_tokens` is a byte-length upper bound on input tokens
///   (every token encodes at least one ingress byte), never an average.
/// - `requested_output_tokens` is the caller's explicit compatible output cap
///   for the request surface; `None` means unbounded or unusable.
/// - One attempt can bill at most `input + output`. The initial hold covers
///   two attempt-equivalents (the concrete attempt plus one selector/overhead
///   equivalent, because selector dispatch is unattributed by design); each
///   retry extends by one equivalent after re-checking.
/// - Hard USD converts worst-case tokens through the operator-configured
///   provider tariff only. Estimator fallbacks (EWMA/family/global generic)
///   are never a hard price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetProof {
    pub input_worst_case_tokens: i64,
    pub requested_output_tokens: Option<i64>,
    pub tariff_microdollars_per_million_tokens: Option<i64>,
}

/// Initial hard-mode hold covers two single-attempt equivalents; each retry
/// extends by one equivalent after re-checking limits.
pub(crate) const HARD_HOLD_INITIAL_EQUIVALENTS: i128 = 2;
pub(crate) const HARD_HOLD_RETRY_EQUIVALENTS: i128 = 1;
const MICRODOLLARS_PER_MILLION_TOKENS: i128 = 1_000_000;

/// Token/cost amounts the publication transaction must hold, plus the
/// auditable worst-case facts recorded with the reservation row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BudgetHold {
    pub tokens: i64,
    pub microdollars: i64,
    pub enforcement: BudgetEnforcement,
    pub bound_tokens: i64,
    pub bound_microdollars: i64,
    pub price_source: Option<BudgetPriceSource>,
}

/// Worst-case tokens billable by one attempt under a hard rule, or `None`
/// when no conservative bound exists (unbounded output, negative input,
/// non-positive or overflowing total). `None` always fails closed.
pub(crate) fn single_attempt_worst_tokens(proof: &BudgetProof) -> Option<i64> {
    let output = proof.requested_output_tokens.filter(|value| *value > 0)?;
    if proof.input_worst_case_tokens < 0 {
        return None;
    }
    let single = i128::from(proof.input_worst_case_tokens) + i128::from(output);
    if single <= 0 || single > i128::from(i64::MAX) {
        return None;
    }
    Some(single as i64)
}

/// Worst-case microdollars for `tokens` at the operator tariff, or `None`
/// when the tariff is unknown/negative or the conversion overflows.
pub(crate) fn tariff_cost_microdollars(
    tokens: i64,
    tariff_per_million: Option<i64>,
) -> Option<i64> {
    let tariff = tariff_per_million.filter(|value| *value >= 0)?;
    if tokens < 0 {
        return None;
    }
    let numerator = i128::from(tokens) * i128::from(tariff);
    let cost = numerator / MICRODOLLARS_PER_MILLION_TOKENS
        + i128::from(numerator % MICRODOLLARS_PER_MILLION_TOKENS != 0);
    if cost > i128::from(i64::MAX) {
        return None;
    }
    Some(cost as i64)
}

pub(crate) struct BudgetReservationSpec<'a> {
    pub request_id: i64,
    pub user_id: &'a str,
    pub model_id: &'a str,
    pub tokens: i64,
    pub microdollars: i64,
    pub ttl_seconds: i64,
    pub hold: BudgetHold,
}

pub(crate) struct BudgetAttemptSettlement {
    pub request_id: i64,
    pub attempt_id: i64,
    pub attempt_transitioned: bool,
    pub terminalize_request: bool,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_microdollars: i64,
    pub provider_reported_microdollars: Option<i64>,
    pub local_estimated_microdollars: Option<i64>,
    pub tokens_known: bool,
    pub cost_known: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BudgetCheck {
    Allowed,
    Exceeded,
    /// A hard rule applies but its worst case is unprovable (unbounded
    /// output, unknown tariff, overflow). Callers must deny before any
    /// upstream submission; this is never coerced into an estimate.
    NotEnforceable,
}

/// Resolve the amounts a new logical request must hold. Hard dimensions use
/// the proof's worst case; estimated dimensions keep the estimator's
/// projection. Returns `None` when a hard dimension is unprovable.
pub(crate) fn hold_for_admission(
    estimate_tokens: i64,
    estimate_microdollars: i64,
    proof: Option<&BudgetProof>,
    hard_token: bool,
    hard_cost: bool,
) -> Option<BudgetHold> {
    let single = proof.and_then(single_attempt_worst_tokens);
    let hold_tokens = if hard_token {
        let single = single?;
        checked_mul(single, HARD_HOLD_INITIAL_EQUIVALENTS)?
    } else {
        estimate_tokens.max(0)
    };
    let hold_microdollars = if hard_cost {
        let tariff = proof.and_then(|proof| proof.tariff_microdollars_per_million_tokens);
        // A hard cost cap still needs a conservative token proof when token
        // count itself is estimated. Estimates can be below the raw-body
        // bound or capped for resource reasons, so they cannot justify a hard
        // monetary reservation.
        let cost_tokens = checked_mul(single?, HARD_HOLD_INITIAL_EQUIVALENTS)?;
        tariff_cost_microdollars(cost_tokens, tariff)?
    } else {
        estimate_microdollars.max(0)
    };
    let enforcement = if hard_token || hard_cost {
        BudgetEnforcement::Hard
    } else {
        BudgetEnforcement::Estimated
    };
    Some(BudgetHold {
        tokens: hold_tokens,
        microdollars: hold_microdollars,
        enforcement,
        bound_tokens: if hard_token { hold_tokens } else { 0 },
        bound_microdollars: if hard_cost { hold_microdollars } else { 0 },
        price_source: if hard_cost {
            Some(BudgetPriceSource::OperatorTariff)
        } else {
            None
        },
    })
}

/// Resolve the additional amounts one retry attempt must extend. The initial
/// hold already covers two equivalents, so each retry adds one single-attempt
/// equivalent under hard rules after re-checking limits.
pub(crate) fn hold_for_retry(
    estimate_tokens: i64,
    estimate_microdollars: i64,
    proof: Option<&BudgetProof>,
    hard_token: bool,
    hard_cost: bool,
) -> Option<BudgetHold> {
    let single = proof.and_then(single_attempt_worst_tokens);
    let extra_tokens = if hard_token {
        let single = single?;
        checked_mul(single, HARD_HOLD_RETRY_EQUIVALENTS)?
    } else {
        estimate_tokens.max(0)
    };
    let extra_microdollars = if hard_cost {
        let tariff = proof.and_then(|proof| proof.tariff_microdollars_per_million_tokens);
        let cost_tokens = checked_mul(single?, HARD_HOLD_RETRY_EQUIVALENTS)?;
        tariff_cost_microdollars(cost_tokens, tariff)?
    } else {
        estimate_microdollars.max(0)
    };
    let enforcement = if hard_token || hard_cost {
        BudgetEnforcement::Hard
    } else {
        BudgetEnforcement::Estimated
    };
    Some(BudgetHold {
        tokens: extra_tokens,
        microdollars: extra_microdollars,
        enforcement,
        bound_tokens: if hard_token { extra_tokens } else { 0 },
        bound_microdollars: if hard_cost { extra_microdollars } else { 0 },
        price_source: if hard_cost {
            Some(BudgetPriceSource::OperatorTariff)
        } else {
            None
        },
    })
}

pub(crate) fn checked_mul(value: i64, factor: i128) -> Option<i64> {
    let product = i128::from(value) * factor;
    if product < 0 || product > i128::from(i64::MAX) {
        return None;
    }
    Some(product as i64)
}

impl BudgetHold {
    pub(crate) fn empty() -> Self {
        Self {
            tokens: 0,
            microdollars: 0,
            enforcement: BudgetEnforcement::Estimated,
            bound_tokens: 0,
            bound_microdollars: 0,
            price_source: None,
        }
    }
}

/// The requested-tokens-per-second admission result for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenRateOutcome {
    Disabled,
    Allowed,
    Exceeded,
    NotEnforceable,
}

/// Charge one request's conservative worst-case token proof against the
/// member's process-local second bucket. A declared ceiling with no proof is
/// not enforceable and is refused, never admitted unpriced.
pub(crate) fn admit_token_rate(
    connection: Option<&mut crate::db::sql::Connection<'_>>,
    limit: Option<u32>,
    limiter: Option<&crate::request::TokenRateAdmission>,
    user_id: Option<&str>,
    proof: Option<&BudgetProof>,
) -> Result<TokenRateOutcome, crate::db::sql::Error> {
    let (Some(limit), Some(limiter), Some(user_id)) = (limit, limiter, user_id) else {
        return Ok(TokenRateOutcome::Disabled);
    };
    let Some(tokens) = proof.and_then(single_attempt_worst_tokens) else {
        return Ok(TokenRateOutcome::NotEnforceable);
    };
    match limiter {
        crate::request::TokenRateAdmission::Local(limiter) => {
            match limiter.admit_at(
                limit,
                user_id,
                tokens,
                limiter.max_tracked_principals(),
                std::time::Instant::now(),
            ) {
                crate::request::TokenRateDecision::Allowed { .. } => Ok(TokenRateOutcome::Allowed),
                crate::request::TokenRateDecision::Limited { .. } => Ok(TokenRateOutcome::Exceeded),
            }
        }
        crate::request::TokenRateAdmission::Shared {
            max_tracked_principals,
            node_id,
        } => match crate::coordination::consume_token_rate(
            connection.ok_or(crate::db::sql::Error::InvalidQuery)?,
            node_id,
            limit,
            user_id,
            tokens,
            *max_tracked_principals,
        )? {
            crate::request::TokenRateDecision::Allowed { .. } => Ok(TokenRateOutcome::Allowed),
            crate::request::TokenRateDecision::Limited { .. } => Ok(TokenRateOutcome::Exceeded),
        },
    }
}

pub(crate) fn exceeds(limit: i64, first: i64, second: i64, third: i64) -> bool {
    i128::from(first) + i128::from(second) + i128::from(third) > i128::from(limit)
}

/// Database rows are constrained by a CHECK vocabulary, so an unknown value
/// can only come from a row this build cannot interpret. Keep the historical
/// day projection rather than inventing a period.
pub(crate) fn parse_window(value: &str) -> BudgetWindow {
    BudgetWindow::parse(value).unwrap_or(BudgetWindow::Day)
}

#[cfg(test)]
mod hard_cost_tests {
    use super::*;

    #[test]
    fn hard_cost_holds_round_up_for_initial_and_retry_attempts() {
        let proof = BudgetProof {
            input_worst_case_tokens: 0,
            requested_output_tokens: Some(1),
            tariff_microdollars_per_million_tokens: Some(1),
        };

        assert_eq!(tariff_cost_microdollars(1, Some(1)), Some(1));
        assert_eq!(tariff_cost_microdollars(0, Some(1)), Some(0));
        let initial = hold_for_admission(1, 0, Some(&proof), false, true)
            .expect("known hard tariff is provable");
        assert_eq!(initial.microdollars, 1);
        assert_eq!(initial.bound_microdollars, 1);

        let retry = hold_for_retry(1, 0, Some(&proof), false, true)
            .expect("known retry tariff is provable");
        assert_eq!(retry.microdollars, 1);
        assert_eq!(retry.bound_microdollars, 1);

        let combined = hold_for_admission(1, 0, Some(&proof), true, true)
            .expect("hard token and cost bounds are provable");
        assert_eq!(combined.tokens, 2);
        assert_eq!(combined.microdollars, 1);
    }

    #[test]
    fn cost_hard_holds_require_and_use_conservative_proof_tokens() {
        let proof = BudgetProof {
            input_worst_case_tokens: 100_000,
            requested_output_tokens: Some(100_000),
            tariff_microdollars_per_million_tokens: Some(1_000_000),
        };

        let initial = hold_for_admission(1, 0, Some(&proof), false, true)
            .expect("hard cost requires a usable token proof");
        assert_eq!(initial.tokens, 1);
        assert_eq!(initial.microdollars, 400_000);
        assert_eq!(initial.bound_microdollars, 400_000);

        let retry = hold_for_retry(1, 0, Some(&proof), false, true)
            .expect("retry cost uses the single-attempt proof bound");
        assert_eq!(retry.tokens, 1);
        assert_eq!(retry.microdollars, 200_000);
        assert_eq!(retry.bound_microdollars, 200_000);

        let unbounded = BudgetProof {
            requested_output_tokens: None,
            ..proof
        };
        assert!(hold_for_admission(1, 0, Some(&unbounded), false, true).is_none());
        assert!(hold_for_retry(1, 0, Some(&unbounded), false, true).is_none());
    }
}

#[cfg(test)]
mod token_rate_tests {
    use super::*;
    use crate::request::{TokenRateAdmission, TokenRateLimiter};

    fn proof(tokens: i64) -> BudgetProof {
        BudgetProof {
            input_worst_case_tokens: 0,
            requested_output_tokens: Some(tokens),
            tariff_microdollars_per_million_tokens: None,
        }
    }

    fn admit(
        limit: Option<u32>,
        limiter: Option<&TokenRateAdmission>,
        user_id: Option<&str>,
        proof: Option<&BudgetProof>,
    ) -> TokenRateOutcome {
        admit_token_rate(None, limit, limiter, user_id, proof)
            .expect("the local token-rate decision does not use SQL")
    }

    fn local(limiter: &TokenRateLimiter) -> TokenRateAdmission {
        TokenRateAdmission::Local(limiter.clone())
    }

    #[test]
    fn a_profile_ceiling_charges_the_worst_case_proof_once_per_request() {
        let limiter = TokenRateLimiter::default().with_max_tracked_principals(2);
        let limiter = local(&limiter);
        assert_eq!(
            admit(
                Some(600),
                Some(&limiter),
                Some("member-a"),
                Some(&proof(600))
            ),
            TokenRateOutcome::Allowed
        );
        assert_eq!(
            admit(
                Some(600),
                Some(&limiter),
                Some("member-a"),
                Some(&proof(600))
            ),
            TokenRateOutcome::Exceeded
        );
        assert_eq!(
            admit(
                Some(600),
                Some(&limiter),
                Some("member-b"),
                Some(&proof(600))
            ),
            TokenRateOutcome::Allowed,
            "each member owns a separate bucket"
        );
    }

    #[test]
    fn a_declared_ceiling_without_a_proof_fails_closed() {
        let limiter = local(&TokenRateLimiter::default());
        assert_eq!(
            admit(Some(1000), Some(&limiter), Some("member-a"), None),
            TokenRateOutcome::NotEnforceable
        );
        let unbounded_output = BudgetProof {
            input_worst_case_tokens: 10,
            requested_output_tokens: None,
            tariff_microdollars_per_million_tokens: None,
        };
        assert_eq!(
            admit(
                Some(1000),
                Some(&limiter),
                Some("member-a"),
                Some(&unbounded_output)
            ),
            TokenRateOutcome::NotEnforceable
        );
    }

    #[test]
    fn an_absent_ceiling_limiter_or_principal_admits_nothing_to_charge() {
        let limiter = local(&TokenRateLimiter::default());
        assert_eq!(
            admit(None, Some(&limiter), Some("member-a"), Some(&proof(10))),
            TokenRateOutcome::Disabled
        );
        assert_eq!(
            admit(Some(1000), None, Some("member-a"), Some(&proof(10))),
            TokenRateOutcome::Disabled
        );
        assert_eq!(
            admit(Some(1000), Some(&limiter), None, Some(&proof(10))),
            TokenRateOutcome::Disabled
        );
    }
}
