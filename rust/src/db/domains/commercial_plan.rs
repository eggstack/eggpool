//! Typed commercial-plan persistence.
//! Plan validation and public error mapping remain in crate::commercial_plan; this module owns SQL and atomic materialization.

use tokio_rusqlite::rusqlite::{OptionalExtension, params};

use crate::commercial_plan::*;
use crate::db::Database;
use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::user_budget::{BudgetEnforcement, BudgetWindow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommercialPlanOperation {
    Create,
    Update,
    List,
    Show,
    Assignment,
    Assignments,
    Assign,
    Unassign,
    Remove,
}

impl CommercialPlanOperation {
    pub const ALL: &'static [Self] = &[
        Self::Create,
        Self::Update,
        Self::List,
        Self::Show,
        Self::Assignment,
        Self::Assignments,
        Self::Assign,
        Self::Unassign,
        Self::Remove,
    ];
}

pub const fn commercial_plan_operation_spec(operation: CommercialPlanOperation) -> OperationSpec {
    use CommercialPlanOperation::*;
    match operation {
        Create => OperationSpec {
            name: "commercial_plan.create",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "commercial_plans.id unique",
                    "limit materialization and audit row in same transaction",
                ],
            },
        },
        Update => OperationSpec {
            name: "commercial_plan.update",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "plan row locked by id",
                    "metadata, limit replacement, and audit row in same transaction",
                ],
            },
        },
        List => OperationSpec {
            name: "commercial_plan.list",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        Show => OperationSpec {
            name: "commercial_plan.show",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        Assignment => OperationSpec {
            name: "commercial_plan.assignment",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        Assignments => OperationSpec {
            name: "commercial_plan.assignments",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        Assign => OperationSpec {
            name: "commercial_plan.assign",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "user_plan_assignments.user_id unique and row locked for compare-and-swap",
                    "expected version conflict checked before mutation",
                    "plan budget rules, profile assignment, plan assignment, and audit in same transaction",
                ],
            },
        },
        Unassign => OperationSpec {
            name: "commercial_plan.unassign",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "user_plan_assignments.user_id conditional delete",
                    "plan rules and displaced profile restore with audit in same transaction",
                ],
            },
        },
        Remove => OperationSpec {
            name: "commercial_plan.remove",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "assigned-plan existence check and delete in same transaction",
                    "plan audit insert in same transaction",
                ],
            },
        },
    }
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
