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
use tokio_rusqlite::rusqlite::{OptionalExtension, params};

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
    pub interval: String,
    pub limits: Vec<CommercialPlanLimit>,
}

impl PlanDefinition {
    /// The definition as the operator wrote it, before validation.
    fn is_well_formed(&self) -> bool {
        let id = self.id.trim();
        !id.is_empty()
            && id.len() <= 64
            && !self.name.trim().is_empty()
            && self.name.len() <= 64
            && self.description.len() <= 512
            && self.price_microdollars >= 0
            && PLAN_INTERVALS.contains(&self.interval.as_str())
    }

    /// Whether the limits are well formed and unique per model and window.
    fn limits_are_well_formed(&self) -> bool {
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
enum PlanMutation {
    Done,
    InvalidPlan,
    ActorNotAdmin,
    UserUnavailable,
    UnknownPlan(String),
    PlanInUse(String),
    Conflict,
}

/// Map a transaction outcome onto the public error.
fn finish(outcome: PlanMutation) -> Result<(), CommercialPlanError> {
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
    database: Database,
    browser_admin_session: Option<crate::web_session::SessionFence>,
}

impl CommercialPlanService {
    pub fn new(database: Database) -> Self {
        Self {
            database,
            browser_admin_session: None,
        }
    }

    pub fn with_browser_admin_session(mut self, principal: &crate::web_session::Principal) -> Self {
        self.browser_admin_session =
            Some(crate::web_session::SessionFence::from_principal(principal));
        self
    }

    /// Create a plan.
    pub async fn create(
        &self,
        actor_id: &str,
        definition: &PlanDefinition,
    ) -> Result<(), CommercialPlanError> {
        if !definition.is_well_formed() || !definition.limits_are_well_formed() {
            return Err(CommercialPlanError::InvalidPlan);
        }
        let actor_id = actor_id.to_owned();
        let definition = definition.clone();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database
            .with_transaction(move |connection| {
                if !is_admin(connection, &actor_id, browser_admin_session.as_ref())? {
                    return Ok(PlanMutation::ActorNotAdmin);
                }
                if let Some(profile) = definition.policy_profile_id.as_deref()
                    && !profile_exists(connection, profile)?
                {
                    return Ok(PlanMutation::InvalidPlan);
                }
                connection.execute(
                    "INSERT INTO commercial_plans(
                        id, name, description, policy_profile_id, price_microdollars,
                        interval, version, created_by, updated_by)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
                    params![
                        definition.id,
                        definition.name,
                        definition.description,
                        definition.policy_profile_id,
                        definition.price_microdollars,
                        definition.interval,
                        actor_id,
                    ],
                )?;
                write_limits(connection, &definition.id, &definition.limits)?;
                audit(connection, &actor_id, "plan.create", &definition.id)?;
                Ok(PlanMutation::Done)
            })
            .await
            .map_err(CommercialPlanError::Database)?;
        finish(outcome)
    }

    /// Update a plan's metadata and limits.
    pub async fn update(
        &self,
        actor_id: &str,
        plan_id: &str,
        definition: &PlanDefinition,
    ) -> Result<(), CommercialPlanError> {
        if !definition.is_well_formed() || !definition.limits_are_well_formed() {
            return Err(CommercialPlanError::InvalidPlan);
        }
        let actor_id = actor_id.to_owned();
        let plan_id = plan_id.to_owned();
        let definition = definition.clone();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database
            .with_transaction(move |connection| {
                if !is_admin(connection, &actor_id, browser_admin_session.as_ref())? {
                    return Ok(PlanMutation::ActorNotAdmin);
                }
                if let Some(profile) = definition.policy_profile_id.as_deref()
                    && !profile_exists(connection, profile)?
                {
                    return Ok(PlanMutation::InvalidPlan);
                }
                let changed = connection.execute(
                    "UPDATE commercial_plans SET name = ?2, description = ?3,
                            policy_profile_id = ?4, price_microdollars = ?5, interval = ?6,
                            version = version + 1, updated_by = ?7,
                            updated_at = CURRENT_TIMESTAMP
                     WHERE id = ?1",
                    params![
                        plan_id,
                        definition.name,
                        definition.description,
                        definition.policy_profile_id,
                        definition.price_microdollars,
                        definition.interval,
                        actor_id,
                    ],
                )?;
                if changed != 1 {
                    return Ok(PlanMutation::UnknownPlan(plan_id.clone()));
                }
                connection.execute(
                    "DELETE FROM commercial_plan_limits WHERE plan_id = ?1",
                    params![plan_id],
                )?;
                write_limits(connection, &plan_id, &definition.limits)?;
                audit(connection, &actor_id, "plan.update", &plan_id)?;
                Ok(PlanMutation::Done)
            })
            .await
            .map_err(CommercialPlanError::Database)?;
        finish(outcome)
    }

    /// Every stored plan, ordered by id.
    pub async fn list(&self) -> Result<Vec<CommercialPlan>, CommercialPlanError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT id, name, description, policy_profile_id, price_microdollars,
                            interval, version, created_by, updated_by, created_at, updated_at
                     FROM commercial_plans ORDER BY id",
                )?;
                statement
                    .query_map([], |row| {
                        Ok(CommercialPlan {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            description: row.get(2)?,
                            policy_profile_id: row.get(3)?,
                            price_microdollars: row.get(4)?,
                            interval: row.get(5)?,
                            version: row.get(6)?,
                            created_by: row.get(7)?,
                            updated_by: row.get(8)?,
                            created_at: row.get(9)?,
                            updated_at: row.get(10)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(CommercialPlanError::Database)
    }

    /// One plan and its limits.
    pub async fn show(&self, plan_id: &str) -> Result<CommercialPlanDetail, CommercialPlanError> {
        let plan_id = plan_id.to_owned();
        let requested = plan_id.clone();
        let (plan, limits) = self
            .database
            .call(move |connection| {
                let plan = read_plan(connection, &plan_id)?;
                let limits = read_limits(connection, &plan_id)?;
                Ok((plan, limits))
            })
            .await
            .map_err(CommercialPlanError::Database)?;
        let plan = plan.ok_or_else(|| CommercialPlanError::UnknownPlan(requested))?;
        Ok(CommercialPlanDetail { plan, limits })
    }

    /// The assignment of one user, if any.
    pub async fn assignment(
        &self,
        user_id: &str,
    ) -> Result<Option<PlanAssignment>, CommercialPlanError> {
        let user_id = user_id.to_owned();
        self.database
            .call(move |connection| {
                let assignment = read_assignment(connection, &user_id)?;
                Ok(assignment)
            })
            .await
            .map_err(CommercialPlanError::Database)
    }

    /// Every plan assignment, ordered by user.
    pub async fn assignments(&self) -> Result<Vec<PlanAssignment>, CommercialPlanError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT user_id, plan_id, version, assigned_by, displaced_profile_id
                     FROM user_plan_assignments ORDER BY user_id",
                )?;
                statement
                    .query_map([], |row| {
                        Ok(PlanAssignment {
                            user_id: row.get(0)?,
                            plan_id: row.get(1)?,
                            version: row.get(2)?,
                            assigned_by: row.get(3)?,
                            displaced_profile_id: row.get(4)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(CommercialPlanError::Database)
    }

    /// Assign a plan to a user.
    ///
    /// The whole materialization is one transaction: a failure at any step
    /// rolls back the rules, the assignment, and the audit row together.
    /// `expected_version` is the compare-and-swap guard: a stale value
    /// fails closed with a conflict instead of overwriting a newer
    /// assignment.
    pub async fn assign(
        &self,
        actor_id: &str,
        user_id: &str,
        plan_id: &str,
        expected_version: Option<i64>,
    ) -> Result<(), CommercialPlanError> {
        let actor_id = actor_id.to_owned();
        let user_id = user_id.to_owned();
        let plan_id = plan_id.to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database
            .with_transaction(move |connection| {
                if !is_admin(connection, &actor_id, browser_admin_session.as_ref())? {
                    return Ok(PlanMutation::ActorNotAdmin);
                }
                let user_available: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND state = 'active')",
                    [&user_id],
                    |row| row.get(0),
                )?;
                if !user_available {
                    return Ok(PlanMutation::UserUnavailable);
                }
                let Some(plan) = read_plan(connection, &plan_id)? else {
                    return Ok(PlanMutation::UnknownPlan(plan_id.clone()));
                };
                let limits = read_limits(connection, &plan_id)?;
                let previous = read_assignment(connection, &user_id)?;
                let current_version = previous.as_ref().map_or(0, |row| row.version);
                if let Some(expected) = expected_version
                    && expected != current_version
                {
                    return Ok(PlanMutation::Conflict);
                }
                // The displaced profile is the operator's own ad-hoc
                // assignment that the plan overwrites. Once recorded it is
                // kept across re-assignments, so clearing the plan restores
                // the operator's original profile rather than the plan's.
                let current_profile: Option<String> = connection
                    .query_row(
                        "SELECT profile_id FROM user_profile_assignments WHERE user_id = ?1",
                        [&user_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                let displaced = previous
                    .as_ref()
                    .and_then(|row| row.displaced_profile_id.clone())
                    .or(current_profile.clone());
                let displaced = match plan.policy_profile_id.as_deref() {
                    Some(profile) if current_profile.as_deref() != Some(profile) => displaced,
                    Some(_) => previous
                        .as_ref()
                        .and_then(|row| row.displaced_profile_id.clone()),
                    None => None,
                };
                // Only the rows this plan created are removed. The operator's
                // own ad-hoc rules are never touched.
                connection.execute(
                    "DELETE FROM user_budget_rules WHERE user_id = ?1 AND source = 'plan'",
                    params![user_id],
                )?;
                for limit in &limits {
                    connection.execute(
                        "INSERT INTO user_budget_rules(
                            user_id, model_id, window, max_requests, max_tokens,
                            max_microdollars, max_concurrent, enforcement, updated_by,
                            source, plan_id)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'plan', ?10)
                         ON CONFLICT(user_id, ifnull(model_id, ''), window, source)
                         DO UPDATE SET
                            max_requests = excluded.max_requests,
                            max_tokens = excluded.max_tokens,
                            max_microdollars = excluded.max_microdollars,
                            max_concurrent = excluded.max_concurrent,
                            enforcement = excluded.enforcement,
                            version = user_budget_rules.version + 1,
                            updated_by = excluded.updated_by,
                            updated_at = CURRENT_TIMESTAMP",
                        params![
                            user_id,
                            limit.model_id,
                            limit.window.as_str(),
                            limit.max_requests,
                            limit.max_tokens,
                            limit.max_microdollars,
                            limit.max_concurrent,
                            limit.enforcement.as_str(),
                            actor_id,
                            plan_id,
                        ],
                    )?;
                }
                if let Some(profile) = plan.policy_profile_id.as_deref() {
                    connection.execute(
                        "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by)
                         VALUES (?1, ?2, ?3)
                         ON CONFLICT(user_id) DO UPDATE SET
                            profile_id = excluded.profile_id,
                            version = user_profile_assignments.version + 1,
                            assigned_by = excluded.assigned_by,
                            updated_at = CURRENT_TIMESTAMP",
                        params![user_id, profile, actor_id],
                    )?;
                }
                connection.execute(
                    "INSERT INTO user_plan_assignments(
                        user_id, plan_id, version, assigned_by, displaced_profile_id)
                     VALUES (?1, ?2, 1, ?3, ?4)
                     ON CONFLICT(user_id) DO UPDATE SET
                        plan_id = excluded.plan_id,
                        version = user_plan_assignments.version + 1,
                        assigned_by = excluded.assigned_by,
                        displaced_profile_id = excluded.displaced_profile_id,
                        updated_at = CURRENT_TIMESTAMP",
                    params![user_id, plan_id, actor_id, displaced],
                )?;
                audit(connection, &actor_id, "plan.assign", &plan_id)?;
                Ok(PlanMutation::Done)
            })
            .await
            .map_err(CommercialPlanError::Database)?;
        finish(outcome)
    }

    /// Clear a user's plan.
    ///
    /// Only the rows the plan created are removed, and the operator's own
    /// profile assignment is restored.
    pub async fn unassign(&self, actor_id: &str, user_id: &str) -> Result<(), CommercialPlanError> {
        let actor_id = actor_id.to_owned();
        let user_id = user_id.to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database
            .with_transaction(move |connection| {
                if !is_admin(connection, &actor_id, browser_admin_session.as_ref())? {
                    return Ok(PlanMutation::ActorNotAdmin);
                }
                let Some(assignment) = read_assignment(connection, &user_id)? else {
                    return Ok(PlanMutation::UnknownPlan(String::new()));
                };
                let plan = read_plan(connection, &assignment.plan_id)?;
                connection.execute(
                    "DELETE FROM user_budget_rules WHERE user_id = ?1 AND source = 'plan'",
                    params![user_id],
                )?;
                if let Some(plan) = plan
                    && plan.policy_profile_id.is_some()
                {
                    match assignment.displaced_profile_id.as_deref() {
                        Some(profile) => {
                            connection.execute(
                                "INSERT INTO user_profile_assignments(user_id, profile_id, assigned_by)
                                 VALUES (?1, ?2, ?3)
                                 ON CONFLICT(user_id) DO UPDATE SET
                                    profile_id = excluded.profile_id,
                                    version = user_profile_assignments.version + 1,
                                    assigned_by = excluded.assigned_by,
                                    updated_at = CURRENT_TIMESTAMP",
                                params![user_id, profile, actor_id],
                            )?;
                        }
                        None => {
                            connection.execute(
                                "DELETE FROM user_profile_assignments WHERE user_id = ?1",
                                params![user_id],
                            )?;
                        }
                    }
                }
                connection.execute(
                    "DELETE FROM user_plan_assignments WHERE user_id = ?1",
                    params![user_id],
                )?;
                audit(connection, &actor_id, "plan.unassign", &assignment.plan_id)?;
                Ok(PlanMutation::Done)
            })
            .await
            .map_err(CommercialPlanError::Database)?;
        finish(outcome)
    }

    /// Delete a plan.
    ///
    /// A plan that is still assigned is refused, not cascaded: clearing the
    /// assignment is an explicit operator decision.
    pub async fn remove(&self, actor_id: &str, plan_id: &str) -> Result<(), CommercialPlanError> {
        let actor_id = actor_id.to_owned();
        let plan_id = plan_id.to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database
            .with_transaction(move |connection| {
                if !is_admin(connection, &actor_id, browser_admin_session.as_ref())? {
                    return Ok(PlanMutation::ActorNotAdmin);
                }
                let assigned: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM user_plan_assignments WHERE plan_id = ?1)",
                    [&plan_id],
                    |row| row.get(0),
                )?;
                if assigned {
                    return Ok(PlanMutation::PlanInUse(plan_id.clone()));
                }
                let removed = connection.execute(
                    "DELETE FROM commercial_plans WHERE id = ?1",
                    params![plan_id],
                )?;
                if removed != 1 {
                    return Ok(PlanMutation::UnknownPlan(plan_id.clone()));
                }
                audit(connection, &actor_id, "plan.remove", &plan_id)?;
                Ok(PlanMutation::Done)
            })
            .await
            .map_err(CommercialPlanError::Database)?;
        finish(outcome)
    }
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

/// Whether the actor is an active administrator.
fn is_admin(
    connection: &tokio_rusqlite::rusqlite::Connection,
    actor_id: &str,
    fence: Option<&crate::web_session::SessionFence>,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
    if let Some(fence) = fence {
        return fence.validates_actor(connection, actor_id, true);
    }
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
        [actor_id],
        |row| row.get(0),
    )
}

/// Whether a policy profile exists.
fn profile_exists(
    connection: &tokio_rusqlite::rusqlite::Connection,
    profile_id: &str,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM policy_profiles WHERE id = ?1)",
        [profile_id],
        |row| row.get(0),
    )
}

/// Write the plan's limits.
fn write_limits(
    connection: &tokio_rusqlite::rusqlite::Connection,
    plan_id: &str,
    limits: &[CommercialPlanLimit],
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    for limit in limits {
        connection.execute(
            "INSERT INTO commercial_plan_limits(
                plan_id, model_id, window, max_requests, max_tokens,
                max_microdollars, max_concurrent, enforcement)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                plan_id,
                limit.model_id,
                limit.window.as_str(),
                limit.max_requests,
                limit.max_tokens,
                limit.max_microdollars,
                limit.max_concurrent,
                limit.enforcement.as_str(),
            ],
        )?;
    }
    Ok(())
}

/// Read one plan.
fn read_plan(
    connection: &tokio_rusqlite::rusqlite::Connection,
    plan_id: &str,
) -> Result<Option<CommercialPlan>, tokio_rusqlite::rusqlite::Error> {
    connection
        .query_row(
            "SELECT id, name, description, policy_profile_id, price_microdollars,
                    interval, version, created_by, updated_by, created_at, updated_at
             FROM commercial_plans WHERE id = ?1",
            params![plan_id],
            |row| {
                Ok(CommercialPlan {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    policy_profile_id: row.get(3)?,
                    price_microdollars: row.get(4)?,
                    interval: row.get(5)?,
                    version: row.get(6)?,
                    created_by: row.get(7)?,
                    updated_by: row.get(8)?,
                    created_at: row.get(9)?,
                    updated_at: row.get(10)?,
                })
            },
        )
        .optional()
}

/// Read a plan's limits.
fn read_limits(
    connection: &tokio_rusqlite::rusqlite::Connection,
    plan_id: &str,
) -> Result<Vec<CommercialPlanLimit>, tokio_rusqlite::rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT model_id, window, max_requests, max_tokens, max_microdollars,
                max_concurrent, enforcement
         FROM commercial_plan_limits WHERE plan_id = ?1
         ORDER BY model_id IS NOT NULL, model_id, window",
    )?;
    let limits = statement
        .query_map(params![plan_id], |row| {
            let window: String = row.get(1)?;
            let enforcement: String = row.get(6)?;
            Ok(CommercialPlanLimit {
                model_id: row.get(0)?,
                window: BudgetWindow::parse(&window).unwrap_or(BudgetWindow::Day),
                max_requests: row.get(2)?,
                max_tokens: row.get(3)?,
                max_microdollars: row.get(4)?,
                max_concurrent: row.get(5)?,
                enforcement: BudgetEnforcement::parse(&enforcement)
                    .unwrap_or(BudgetEnforcement::Estimated),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(limits)
}

/// Read one user's plan assignment.
fn read_assignment(
    connection: &tokio_rusqlite::rusqlite::Connection,
    user_id: &str,
) -> Result<Option<PlanAssignment>, tokio_rusqlite::rusqlite::Error> {
    connection
        .query_row(
            "SELECT user_id, plan_id, version, assigned_by, displaced_profile_id
             FROM user_plan_assignments WHERE user_id = ?1",
            params![user_id],
            |row| {
                Ok(PlanAssignment {
                    user_id: row.get(0)?,
                    plan_id: row.get(1)?,
                    version: row.get(2)?,
                    assigned_by: row.get(3)?,
                    displaced_profile_id: row.get(4)?,
                })
            },
        )
        .optional()
}

/// Append one audit row. Audit rows are append-only: re-assignment adds
/// history and never edits it.
fn audit(
    connection: &tokio_rusqlite::rusqlite::Connection,
    actor_id: &str,
    action: &str,
    plan_id: &str,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id)
         VALUES (?1, ?2, 'plan', ?3)",
        params![actor_id, action, plan_id],
    )?;
    Ok(())
}
