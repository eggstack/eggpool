//! Commercial plans as durable policy bundles.
//!
//! A plan bundles model authorization with per-window limits. Assigning a
//! plan to a user materializes ordinary budget rules and a policy-profile
//! assignment in one transaction, so admission keeps exactly one evaluator:
//! the existing one. Nothing here is a second evaluator, and nothing here
//! charges anybody.
//!
//! Three rules decide the shape of that materialization:
//!
//! * A plan can only *tighten*. The plan-sourced rules and the operator's
//!   own ad-hoc rules coexist for the same model and window, and the
//!   evaluator denies when any applicable cap is exceeded. The tighter cap
//!   therefore decides, exactly like an instance ceiling intersects a user
//!   rule today.
//! * An ad-hoc rule is never destroyed by a plan operation. Assigning a plan
//!   adds rows; clearing it removes only the rows the plan created.
//! * The price and the interval on a plan are display metadata. Nothing in
//!   admission, settlement, or diagnostics treats them as money owed
//!   (ADR-0013 decision 5).
//!
//! This module is the only writer of `source = 'plan'` rows.

use thiserror::Error;

use crate::{
    db::{Database, DatabaseError},
    user_budget::{BudgetEnforcement, BudgetWindow},
};

/// The billing interval a plan is quoted on. It is display metadata only.
pub const PLAN_INTERVALS: [&str; 4] = ["none", "day", "week", "month"];

/// One limit a plan grants, scoped to a model (or to every model) and a
/// window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommercialPlanLimit {
    pub model_id: Option<String>,
    pub window: BudgetWindow,
    pub max_requests: Option<i64>,
    pub max_tokens: Option<i64>,
    pub max_microdollars: Option<i64>,
    pub max_concurrent: Option<i64>,
    pub enforcement: BudgetEnforcement,
}

impl CommercialPlanLimit {
    /// Whether the limit grants at least one cap.
    fn has_a_cap(&self) -> bool {
        self.max_requests.is_some()
            || self.max_tokens.is_some()
            || self.max_microdollars.is_some()
            || self.max_concurrent.is_some()
    }

    /// Whether every declared cap is a positive number.
    fn caps_are_positive(&self) -> bool {
        [
            self.max_requests,
            self.max_tokens,
            self.max_microdollars,
            self.max_concurrent,
        ]
        .into_iter()
        .flatten()
        .all(|value| value > 0)
    }
}

/// The definition of a plan: its identity, its display metadata, and its
/// limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanDefinition {
    pub id: String,
    pub name: String,
    pub description: String,
    pub policy_profile_id: Option<String>,
    pub price_microdollars: i64,
    /// The frozen dollar allowance the plan grants when a period opens, in
    /// microdollars. Zero leaves the allowance to `grant_multiplier_bps`.
    pub grant_microdollars: i64,
    /// An optional basis-point multiplier over the price, used only when
    /// `grant_microdollars` is zero. It describes the allowance; it is not the
    /// authority (ADR-0015 decision 3).
    pub grant_multiplier_bps: Option<i64>,
    pub interval: String,
    pub limits: Vec<CommercialPlanLimit>,
}

impl PlanDefinition {
    /// The definition as the operator wrote it, before validation.
    pub(crate) fn is_well_formed(&self) -> bool {
        let id = self.id.trim();
        !id.is_empty()
            && id.len() <= 64
            && !self.name.trim().is_empty()
            && self.name.len() <= 64
            && self.description.len() <= 512
            && self.price_microdollars >= 0
            && self.grant_microdollars >= 0
            && self.grant_multiplier_bps.is_none_or(|bps| bps > 0)
            && PLAN_INTERVALS.contains(&self.interval.as_str())
    }

    /// Whether the limits are well formed and unique per model and window.
    pub(crate) fn limits_are_well_formed(&self) -> bool {
        let mut seen: Vec<(String, &'static str)> = Vec::new();
        for limit in &self.limits {
            if !limit.has_a_cap() || !limit.caps_are_positive() {
                return false;
            }
            if limit
                .model_id
                .as_deref()
                .is_some_and(|model| model.is_empty() || model.trim() != model)
            {
                return false;
            }
            let key = (
                limit.model_id.clone().unwrap_or_default(),
                limit.window.as_str(),
            );
            if seen.contains(&key) {
                return false;
            }
            seen.push(key);
        }
        true
    }
}

/// A stored plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommercialPlan {
    pub id: String,
    pub name: String,
    pub description: String,
    pub policy_profile_id: Option<String>,
    pub price_microdollars: i64,
    pub grant_microdollars: i64,
    pub grant_multiplier_bps: Option<i64>,
    pub interval: String,
    pub version: i64,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// A plan together with its limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommercialPlanDetail {
    pub plan: CommercialPlan,
    pub limits: Vec<CommercialPlanLimit>,
}

/// The assignment of a plan to a user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanAssignment {
    pub user_id: String,
    pub plan_id: String,
    pub version: i64,
    pub assigned_by: Option<String>,
    pub displaced_profile_id: Option<String>,
}

/// Failures raised by the plan service.
#[derive(Debug, Error)]
pub enum CommercialPlanError {
    #[error("invalid commercial plan")]
    InvalidPlan,
    #[error("commercial plan {0:?} was not found")]
    UnknownPlan(String),
    #[error("commercial plan {0:?} is still assigned to a user")]
    PlanInUse(String),
    #[error("an active administrator is required")]
    ActorNotAdmin,
    #[error("user does not exist or is unavailable")]
    UserUnavailable,
    #[error("the plan assignment changed since it was read")]
    Conflict,
    #[error("commercial plan database operation failed: {0}")]
    Database(#[from] DatabaseError),
}

/// The outcome of one plan transaction.
///
/// A transaction closure can only return a database error, so the typed
/// refusals travel as this value and are mapped after the transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PlanMutation {
    Done,
    InvalidPlan,
    ActorNotAdmin,
    UserUnavailable,
    UnknownPlan(String),
    PlanInUse(String),
    Conflict,
}

/// Map a transaction outcome onto the public error.
pub(crate) fn finish(outcome: PlanMutation) -> Result<(), CommercialPlanError> {
    match outcome {
        PlanMutation::Done => Ok(()),
        PlanMutation::InvalidPlan => Err(CommercialPlanError::InvalidPlan),
        PlanMutation::ActorNotAdmin => Err(CommercialPlanError::ActorNotAdmin),
        PlanMutation::UserUnavailable => Err(CommercialPlanError::UserUnavailable),
        PlanMutation::UnknownPlan(plan_id) => Err(CommercialPlanError::UnknownPlan(plan_id)),
        PlanMutation::PlanInUse(plan_id) => Err(CommercialPlanError::PlanInUse(plan_id)),
        PlanMutation::Conflict => Err(CommercialPlanError::Conflict),
    }
}

/// The one authority for plan reads, validation, and materialization.
#[derive(Debug, Clone)]
pub struct CommercialPlanService {
    pub(crate) database: Database,
    pub(crate) browser_admin_session: Option<crate::web_session::SessionFence>,
}

/// Parse a plan's billing interval.
///
/// The interval is display metadata: nothing in admission, settlement, or
/// diagnostics treats it as money owed.
pub fn parse_interval(value: &str) -> Result<String, String> {
    if PLAN_INTERVALS.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(format!(
            "the plan interval must be one of {}",
            PLAN_INTERVALS.join(", ")
        ))
    }
}

/// Parse one limit specification.
///
/// The grammar is a comma-separated list of key=value pairs: window,
/// model_id, max_requests, max_tokens, max_microdollars, max_concurrent, and
/// enforcement. The window is required, and at least one cap is required.
pub fn parse_limit_spec(spec: &str) -> Result<CommercialPlanLimit, CommercialPlanError> {
    let mut window: Option<BudgetWindow> = None;
    let mut model_id: Option<String> = None;
    let mut max_requests: Option<i64> = None;
    let mut max_tokens: Option<i64> = None;
    let mut max_microdollars: Option<i64> = None;
    let mut max_concurrent: Option<i64> = None;
    let mut enforcement = BudgetEnforcement::Estimated;
    for pair in spec
        .split(',')
        .map(str::trim)
        .filter(|pair| !pair.is_empty())
    {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(CommercialPlanError::InvalidPlan);
        };
        match key.trim() {
            "window" => {
                window = BudgetWindow::parse(value.trim());
                if window.is_none() {
                    return Err(CommercialPlanError::InvalidPlan);
                }
            }
            "model_id" => model_id = Some(value.trim().to_owned()),
            "max_requests" => max_requests = Some(parse_cap(value)?),
            "max_tokens" => max_tokens = Some(parse_cap(value)?),
            "max_microdollars" => max_microdollars = Some(parse_cap(value)?),
            "max_concurrent" => max_concurrent = Some(parse_cap(value)?),
            "enforcement" => {
                enforcement = BudgetEnforcement::parse(value.trim())
                    .ok_or(CommercialPlanError::InvalidPlan)?;
            }
            _ => return Err(CommercialPlanError::InvalidPlan),
        }
    }
    let limit = CommercialPlanLimit {
        model_id,
        window: window.ok_or(CommercialPlanError::InvalidPlan)?,
        max_requests,
        max_tokens,
        max_microdollars,
        max_concurrent,
        enforcement,
    };
    if !limit.has_a_cap() || !limit.caps_are_positive() {
        return Err(CommercialPlanError::InvalidPlan);
    }
    Ok(limit)
}

/// Parse one positive cap.
fn parse_cap(value: &str) -> Result<i64, CommercialPlanError> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| CommercialPlanError::InvalidPlan)
}
