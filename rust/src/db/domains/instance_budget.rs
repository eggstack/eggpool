//! Typed instance-budget and reservation persistence.
//! The instance ceiling domain keeps limit math and refusal policy; this module owns SQL, row mapping, and command bodies.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::db::Database;
use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec, database_utc_now,
};
use crate::db::domains::user_budget::{PeriodScope, claimed_start, persist_period};
use crate::instance_budget::*;
use crate::user_budget::{
    BudgetAttemptSettlement, BudgetCheck, BudgetEnforcement, BudgetHold, BudgetLimits,
    BudgetPriceSource, BudgetProof, BudgetWindow, exceeds, hold_for_admission, hold_for_retry,
    parse_window,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceBudgetOperation {
    SetRule,
    RemoveRule,
    Rules,
    Usage,
    ClaimedPeriod,
    PersistPeriod,
    CheckInitial,
    CheckRetry,
    InsertReservation,
    ExtendReservation,
    SettleAttempt,
}

impl InstanceBudgetOperation {
    pub const ALL: &'static [Self] = &[
        Self::SetRule,
        Self::RemoveRule,
        Self::Rules,
        Self::Usage,
        Self::ClaimedPeriod,
        Self::PersistPeriod,
        Self::CheckInitial,
        Self::CheckRetry,
        Self::InsertReservation,
        Self::ExtendReservation,
        Self::SettleAttempt,
    ];
}

pub const fn instance_budget_operation_spec(operation: InstanceBudgetOperation) -> OperationSpec {
    use InstanceBudgetOperation::*;
    match operation {
        SetRule => OperationSpec {
            name: "instance_budget.set_rule",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "active administrator check and rule upsert",
                    "instance rule audit insert in same transaction",
                    "model/window unique upsert key",
                ],
            },
        },
        RemoveRule => OperationSpec {
            name: "instance_budget.remove_rule",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional rule delete by model/\"window\"",
                    "previous version and audit row in same transaction",
                ],
            },
        },
        Rules => OperationSpec {
            name: "instance_budget.rules",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        Usage => OperationSpec {
            name: "instance_budget.usage",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ClaimedPeriod => OperationSpec {
            name: "instance_budget.claimed_period",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        PersistPeriod => OperationSpec {
            name: "instance_budget.persist_period",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "instance/window period unique key",
                    "period open/advance with admitted reservation in same transaction",
                ],
            },
        },
        CheckInitial => OperationSpec {
            name: "instance_budget.check_initial",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CheckRetry => OperationSpec {
            name: "instance_budget.check_retry",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        InsertReservation => OperationSpec {
            name: "instance_budget.insert_reservation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "instance_budget_reservations.request_id unique",
                    "period claim and admitted hold inserted in publication transaction",
                ],
            },
        },
        ExtendReservation => OperationSpec {
            name: "instance_budget.extend_reservation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional update requires status = active",
                    "request_id identifies one reservation",
                ],
            },
        },
        SettleAttempt => OperationSpec {
            name: "instance_budget.settle_attempt",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "attempt usage fold and conditional active-to-settled reservation update in one transaction",
                    "usage bucket composite unique key upsert",
                ],
            },
        },
    }
}

#[derive(Debug)]
enum MutationResult {
    Updated,
    Removed(bool),
    ActorNotAdmin,
}
impl InstanceBudgetService {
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

    /// Create or replace the instance rule for one model scope and window.
    /// Only active admins may mutate; ordinary member/API tokens cannot.
    pub async fn set_rule(
        &self,
        actor_id: &str,
        model_id: Option<&str>,
        window: BudgetWindow,
        limits: BudgetLimits,
    ) -> Result<(), InstanceBudgetError> {
        if model_id.is_some_and(|value| value.is_empty() || value.trim() != value)
            || [
                limits.requests,
                limits.tokens,
                limits.microdollars,
                limits.concurrent,
            ]
            .into_iter()
            .flatten()
            .any(|value| value <= 0)
            || [
                limits.requests,
                limits.tokens,
                limits.microdollars,
                limits.concurrent,
            ]
            .into_iter()
            .all(|value| value.is_none())
        {
            return Err(InstanceBudgetError::InvalidRule);
        }
        let actor_id = actor_id.to_owned();
        let model_id = model_id.map(str::to_owned);
        let window = window.as_str().to_owned();
        let enforcement = limits.enforcement.as_str().to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database.sql_transaction_by_name("instance_budget.set_rule",move |connection| {
                let actor_authorized = if let Some(fence) = browser_admin_session.as_ref() {
                    fence.validates_actor(connection, &actor_id, true)?
                } else {
                    true
                };
                let actor_query = format!(
                    "SELECT id FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active'{}",
                    connection.row_lock_clause()
                );
                let actor = actor_authorized
                    && connection
                        .query_row(&actor_query, [&actor_id], |row| row.get::<_, String>(0))
                        .optional()?
                        .is_some();
                if !actor {
                    return Ok(MutationResult::ActorNotAdmin);
                }
                let policy_query = format!(
                    "SELECT singleton FROM policy_state WHERE singleton = 1{}",
                    connection.row_lock_clause()
                );
                let _: i64 = connection.query_row(&policy_query, params![], |row| row.get(0))?;
                connection.execute(
                    "INSERT INTO instance_budget_rules(
                        model_id, \"window\", max_requests, max_tokens,
                        max_microdollars, max_concurrent, enforcement, updated_by)
                      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                      ON CONFLICT(ifnull(model_id, ''), \"window\") DO UPDATE SET
                         max_requests = excluded.max_requests,
                         max_tokens = excluded.max_tokens,
                         max_microdollars = excluded.max_microdollars,
                         max_concurrent = excluded.max_concurrent,
                         enforcement = excluded.enforcement,
                         version = instance_budget_rules.version + 1,
                         updated_by = excluded.updated_by,
                         updated_at = datetime('now')",
                    params![
                        model_id,
                        window,
                        limits.requests,
                        limits.tokens,
                        limits.microdollars,
                        limits.concurrent,
                        enforcement,
                        actor_id,
                    ],
                )?;
                connection.execute(
                    "INSERT INTO instance_budget_rule_audit(
                        actor_id, model_id, \"window\", action, max_requests,
                        max_tokens, max_microdollars, max_concurrent, enforcement, rule_version)
                      SELECT updated_by, model_id, \"window\", 'set', max_requests,
                             max_tokens, max_microdollars, max_concurrent, enforcement, version
                      FROM instance_budget_rules WHERE model_id IS NOT DISTINCT FROM ?1 AND \"window\" = ?2",
                    params![model_id, window],
                )?;
                Ok(MutationResult::Updated)
            })
            .await
            .map_err(InstanceBudgetError::Database)?;
        match outcome {
            MutationResult::Updated => Ok(()),
            MutationResult::ActorNotAdmin => Err(InstanceBudgetError::ActorNotAdmin),
            MutationResult::Removed(_) => Err(InstanceBudgetError::InvalidRule),
        }
    }

    pub async fn remove_rule(
        &self,
        actor_id: &str,
        model_id: Option<&str>,
        window: BudgetWindow,
    ) -> Result<bool, InstanceBudgetError> {
        let actor_id = actor_id.to_owned();
        let model_id = model_id.map(str::to_owned);
        let window = window.as_str().to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self
            .database.sql_transaction_by_name("instance_budget.remove_rule",move |connection| {
                let actor_authorized = if let Some(fence) = browser_admin_session.as_ref() {
                    fence.validates_actor(connection, &actor_id, true)?
                } else {
                    true
                };
                let actor_query = format!(
                    "SELECT id FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active'{}",
                    connection.row_lock_clause()
                );
                let actor = actor_authorized
                    && connection
                        .query_row(&actor_query, [&actor_id], |row| row.get::<_, String>(0))
                        .optional()?
                        .is_some();
                if !actor {
                    return Ok(MutationResult::ActorNotAdmin);
                }
                let policy_query = format!(
                    "SELECT singleton FROM policy_state WHERE singleton = 1{}",
                    connection.row_lock_clause()
                );
                let _: i64 = connection.query_row(&policy_query, params![], |row| row.get(0))?;
                let previous_query = format!(
                    "SELECT max_requests, max_tokens, max_microdollars, max_concurrent, enforcement, version
                     FROM instance_budget_rules WHERE model_id IS NOT DISTINCT FROM ?1 AND \"window\" = ?2{}",
                    connection.row_lock_clause()
                );
                let previous = connection
                    .query_row(
                        &previous_query,
                        params![model_id, window],
                        |row| {
                            Ok((
                                row.get::<_, Option<i64>>(0)?,
                                row.get::<_, Option<i64>>(1)?,
                                row.get::<_, Option<i64>>(2)?,
                                row.get::<_, Option<i64>>(3)?,
                                row.get::<_, String>(4)?,
                                row.get::<_, i64>(5)?,
                            ))
                        },
                    )
                    .optional()?;
                let removed = if let Some((requests, tokens, cost, concurrent, enforcement, version)) = previous {
                    let changed = connection.execute(
                        "DELETE FROM instance_budget_rules
                         WHERE model_id IS NOT DISTINCT FROM ?1 AND \"window\" = ?2 AND version = ?3",
                        params![model_id, window, version],
                    )? == 1;
                    if changed {
                        connection.execute(
                            "INSERT INTO instance_budget_rule_audit(
                                actor_id, model_id, \"window\", action, max_requests,
                                max_tokens, max_microdollars, max_concurrent, enforcement, rule_version)
                             VALUES (?1, ?2, ?3, 'remove', ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![actor_id, model_id, window, requests, tokens, cost, concurrent, enforcement, version + 1],
                        )?;
                    }
                    changed
                } else {
                    false
                };
                Ok(MutationResult::Removed(removed))
            })
            .await
            .map_err(InstanceBudgetError::Database)?;
        match outcome {
            MutationResult::Removed(changed) => Ok(changed),
            MutationResult::ActorNotAdmin => Err(InstanceBudgetError::ActorNotAdmin),
            MutationResult::Updated => Err(InstanceBudgetError::InvalidRule),
        }
    }

    pub async fn rules(&self) -> Result<Vec<InstanceBudgetRule>, InstanceBudgetError> {
        self.database
            .sql_call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT id, model_id, \"window\", max_requests, max_tokens,
                            max_microdollars, max_concurrent, enforcement, version
                      FROM instance_budget_rules
                      ORDER BY model_id IS NOT NULL, model_id, \"window\"",
                )?;
                statement
                    .query_map(sql::params![], |row| {
                        let window: String = row.get(2)?;
                        let enforcement: String = row.get(7)?;
                        Ok(InstanceBudgetRule {
                            id: row.get(0)?,
                            model_id: row.get(1)?,
                            window: parse_window(&window),
                            max_requests: row.get(3)?,
                            max_tokens: row.get(4)?,
                            max_microdollars: row.get(5)?,
                            max_concurrent: row.get(6)?,
                            enforcement: BudgetEnforcement::parse(&enforcement)
                                .unwrap_or(BudgetEnforcement::Estimated),
                            version: row.get(8)?,
                        })
                    })?
                    .collect()
            })
            .await
            .map_err(InstanceBudgetError::Database)
    }

    pub async fn usage(
        &self,
        since_utc: &str,
        limit: u16,
    ) -> Result<Vec<InstanceBudgetUsage>, InstanceBudgetError> {
        if since_utc.len() != 10 || limit == 0 || limit > 500 {
            return Err(InstanceBudgetError::InvalidRule);
        }
        let since_utc = since_utc.to_owned();
        self.database
            .sql_call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT model_id, \"window\", window_start, request_count, token_count,
                            cost_microdollars, provider_reported_microdollars,
                            local_estimated_microdollars, reservation_fallback_microdollars,
                            unknown_token_requests, unknown_cost_requests
                      FROM instance_budget_usage WHERE window_start >= ?1
                      ORDER BY window_start DESC, model_id LIMIT ?2",
                )?;
                statement
                    .query_map(params![since_utc, i64::from(limit)], |row| {
                        let window: String = row.get(1)?;
                        Ok(InstanceBudgetUsage {
                            model_id: row.get(0)?,
                            window: parse_window(&window),
                            window_start: row.get(2)?,
                            request_count: row.get(3)?,
                            token_count: row.get(4)?,
                            cost_microdollars: row.get(5)?,
                            provider_reported_microdollars: row.get(6)?,
                            local_estimated_microdollars: row.get(7)?,
                            reservation_fallback_microdollars: row.get(8)?,
                            unknown_token_requests: row.get(9)?,
                            unknown_cost_requests: row.get(10)?,
                        })
                    })?
                    .collect()
            })
            .await
            .map_err(InstanceBudgetError::Database)
    }
}

pub(crate) fn check_initial(
    connection: &mut sql::Connection<'_>,
    model_id: &str,
    tokens: i64,
    microdollars: i64,
    proof: Option<&BudgetProof>,
) -> Result<(BudgetCheck, Option<InstancePermit>, BudgetHold), sql::Error> {
    // One clock read per admission; the instance scope shares the same
    // instant as the user scope in the same transaction.
    let policy_query = format!(
        "SELECT revision, strftime('%Y-%m-%d', 'now'), strftime('%Y-%m-01', 'now'), datetime('now')
         FROM policy_state WHERE singleton = 1{}",
        connection.row_lock_clause()
    );
    let (policy_version, day_start, month_start, now): (i64, String, String, String) =
        crate::db::hot_statements::query_row(connection, &policy_query, sql::params![], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
    let rules = load_matching_rules(connection, model_id)?;
    if rules.is_empty() {
        return Ok((BudgetCheck::Allowed, None, BudgetHold::empty()));
    }
    let five_hour_start = if rules
        .iter()
        .any(|rule| rule.window == BudgetWindow::FiveHour)
    {
        claimed_start(
            connection,
            PeriodScope::Instance,
            BudgetWindow::FiveHour,
            &now,
        )?
    } else {
        None
    };
    let week_start = if rules.iter().any(|rule| rule.window == BudgetWindow::Week) {
        claimed_start(connection, PeriodScope::Instance, BudgetWindow::Week, &now)?
    } else {
        None
    };
    let permit = InstancePermit {
        policy_version,
        day_start,
        month_start,
        five_hour_start,
        week_start,
    };
    let hard_token = rules
        .iter()
        .any(|rule| rule.enforcement == BudgetEnforcement::Hard && rule.max_tokens.is_some());
    let hard_cost = rules
        .iter()
        .any(|rule| rule.enforcement == BudgetEnforcement::Hard && rule.max_cost.is_some());
    let Some(hold) = hold_for_admission(tokens, microdollars, proof, hard_token, hard_cost) else {
        return Ok((BudgetCheck::NotEnforceable, None, BudgetHold::empty()));
    };
    let exceeded = rules_exceeded(
        connection,
        &permit,
        &rules,
        hold,
        tokens,
        microdollars,
        true,
    )?;
    Ok((
        if exceeded {
            BudgetCheck::Exceeded
        } else {
            BudgetCheck::Allowed
        },
        Some(permit),
        hold,
    ))
}

pub(crate) fn check_retry(
    connection: &mut sql::Connection<'_>,
    request_id: i64,
    tokens: i64,
    microdollars: i64,
    proof: Option<&BudgetProof>,
) -> Result<(BudgetCheck, Option<BudgetHold>), sql::Error> {
    let policy_query = format!(
        "SELECT singleton FROM policy_state WHERE singleton = 1{}",
        connection.row_lock_clause()
    );
    let _: i64 = connection.query_row(&policy_query, params![], |row| row.get(0))?;
    let reservation_query = format!(
        "SELECT model_id, policy_version, day_start, month_start,
                    five_hour_start, week_start
             FROM instance_budget_reservations WHERE request_id = ?1 AND status = 'active'{}",
        connection.row_lock_clause()
    );
    let reservation =
        crate::db::hot_statements::query_row(connection, &reservation_query, [request_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .optional()?;
    let Some((model_id, policy_version, day_start, month_start, five_hour_start, week_start)) =
        reservation
    else {
        return Ok((BudgetCheck::Allowed, None));
    };
    // Reuse the periods the request was admitted under; a missing anchor for a
    // window the rules now need fails closed inside `rules_exceeded`.
    let permit = InstancePermit {
        policy_version,
        day_start,
        month_start,
        five_hour_start,
        week_start,
    };
    let rules = load_matching_rules(connection, &model_id)?;
    let hard_token = rules
        .iter()
        .any(|rule| rule.enforcement == BudgetEnforcement::Hard && rule.max_tokens.is_some());
    let hard_cost = rules
        .iter()
        .any(|rule| rule.enforcement == BudgetEnforcement::Hard && rule.max_cost.is_some());
    let Some(hold) = hold_for_retry(tokens, microdollars, proof, hard_token, hard_cost) else {
        return Ok((BudgetCheck::NotEnforceable, None));
    };
    let exceeded = rules_exceeded(
        connection,
        &permit,
        &rules,
        hold,
        tokens,
        microdollars,
        false,
    )?;
    Ok((
        if exceeded {
            BudgetCheck::Exceeded
        } else {
            BudgetCheck::Allowed
        },
        Some(hold),
    ))
}

pub(crate) fn insert_reservation(
    connection: &sql::Connection<'_>,
    spec: InstanceReservationSpec<'_>,
    permit: &InstancePermit,
) -> Result<(), sql::Error> {
    // Claim the anchored periods only for an admitted request.
    if let Some(start) = permit.five_hour_start.as_deref() {
        persist_period(
            connection,
            PeriodScope::Instance,
            BudgetWindow::FiveHour,
            start,
        )?;
    }
    if let Some(start) = permit.week_start.as_deref() {
        persist_period(connection, PeriodScope::Instance, BudgetWindow::Week, start)?;
    }
    crate::db::hot_statements::execute(
        connection,
        "INSERT INTO instance_budget_reservations(
            request_id, model_id, policy_version, day_start, month_start,
            held_tokens, held_microdollars, status, expires_at,
            enforcement, bound_tokens, bound_microdollars, price_source,
            five_hour_start, week_start)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active',
                  datetime('now', '+' || ?8 || ' seconds'), ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            spec.request_id,
            spec.model_id,
            permit.policy_version,
            permit.day_start,
            permit.month_start,
            spec.tokens,
            spec.microdollars,
            spec.ttl_seconds,
            spec.hold.enforcement.as_str(),
            spec.hold.bound_tokens,
            spec.hold.bound_microdollars,
            spec.hold.price_source.map(BudgetPriceSource::as_str),
            permit.five_hour_start,
            permit.week_start,
        ],
    )?;
    Ok(())
}

pub(crate) fn extend_reservation(
    connection: &sql::Connection<'_>,
    request_id: i64,
    tokens: i64,
    microdollars: i64,
) -> Result<(), sql::Error> {
    let changed = crate::db::hot_statements::execute(
        connection,
        "UPDATE instance_budget_reservations SET held_tokens = held_tokens + ?1,
             held_microdollars = held_microdollars + ?2
          WHERE request_id = ?3 AND status = 'active'",
        params![tokens, microdollars, request_id],
    )?;
    if changed != 1 {
        return Err(sql::Error::InvalidParameterName(
            "active instance budget reservation missing".to_owned(),
        ));
    }
    Ok(())
}

fn load_matching_rules(
    connection: &sql::Connection<'_>,
    model_id: &str,
) -> Result<Vec<LoadedInstanceRule>, sql::Error> {
    let rules_query = format!(
        "SELECT model_id, \"window\", max_requests, max_tokens, max_microdollars,
                max_concurrent, enforcement
          FROM instance_budget_rules WHERE model_id IS NULL OR model_id = ?1
          ORDER BY model_id IS NOT NULL, model_id, \"window\"{}",
        connection.row_lock_clause()
    );
    let mut statement = crate::db::hot_statements::prepare(connection, &rules_query)?;
    statement
        .query_map(params![model_id], |row| {
            let enforcement: String = row.get(6)?;
            let window: String = row.get(1)?;
            Ok(LoadedInstanceRule {
                scope_model: row.get(0)?,
                window: parse_window(&window),
                max_requests: row.get(2)?,
                max_tokens: row.get(3)?,
                max_cost: row.get(4)?,
                max_concurrent: row.get(5)?,
                enforcement: BudgetEnforcement::parse(&enforcement)
                    .unwrap_or(BudgetEnforcement::Estimated),
            })
        })?
        .collect()
}

fn rules_exceeded(
    connection: &mut sql::Connection<'_>,
    permit: &InstancePermit,
    rules: &[LoadedInstanceRule],
    hold: BudgetHold,
    estimate_tokens: i64,
    estimate_microdollars: i64,
    new_request: bool,
) -> Result<bool, sql::Error> {
    let now = database_utc_now(connection)?.unix_seconds();
    for rule in rules {
        let Some(window_start) = permit.window_start(rule.window) else {
            // No period was claimed for this window, so the ceiling cannot be
            // evaluated. Fail closed rather than skip an instance cap.
            return Ok(true);
        };
        let window = rule.window.as_str();
        let token_add = if rule.enforcement == BudgetEnforcement::Hard && rule.max_tokens.is_some()
        {
            hold.tokens
        } else {
            estimate_tokens.max(0)
        };
        let cost_add = if rule.enforcement == BudgetEnforcement::Hard && rule.max_cost.is_some() {
            hold.microdollars
        } else {
            estimate_microdollars.max(0)
        };
        let (used_requests, used_tokens, used_cost): (i64, i64, i64) =
            if let Some(model) = rule.scope_model.as_deref() {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                        coalesce(sum(cost_microdollars), 0)
                  FROM instance_budget_usage WHERE model_id = ?1
                    AND \"window\" = ?2 AND window_start = ?3",
                    params![model, window, window_start],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
            } else {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                        coalesce(sum(cost_microdollars), 0)
                  FROM instance_budget_usage WHERE \"window\" = ?1 AND window_start = ?2",
                    params![window, window_start],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
            };
        // Active holds use the same window-case projection as the user scope
        // so requests straddling a UTC reset still occupy their slot, while
        // the concurrency count spans windows. All aggregates are bounded
        // indexed lookups; no full history scan runs under the writer gate.
        let (held_requests, held_tokens, held_cost, active_count): (i64, i64, i64, i64) =
            if let Some(model) = rule.scope_model.as_deref() {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)
                                              OR (?2 = 'month' AND month_start = ?3)
                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)
                                              OR (?2 = 'week' AND week_start = ?3)
                                         THEN held_requests ELSE 0 END), 0),
                            coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)
                                              OR (?2 = 'month' AND month_start = ?3)
                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)
                                              OR (?2 = 'week' AND week_start = ?3)
                                         THEN held_tokens ELSE 0 END), 0),
                            coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)
                                              OR (?2 = 'month' AND month_start = ?3)
                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)
                                              OR (?2 = 'week' AND week_start = ?3)
                                         THEN held_microdollars ELSE 0 END), 0), count(*)
                      FROM instance_budget_reservations WHERE model_id = ?1
                        AND status = 'active' AND expires_at > datetime(?4, 'unixepoch')",
                    params![model, window, window_start, now],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )?
            } else {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(CASE WHEN (?1 = 'day' AND day_start = ?2)
                                              OR (?1 = 'month' AND month_start = ?2)
                                              OR (?1 = 'five_hour' AND five_hour_start = ?2)
                                              OR (?1 = 'week' AND week_start = ?2)
                                         THEN held_requests ELSE 0 END), 0),
                            coalesce(sum(CASE WHEN (?1 = 'day' AND day_start = ?2)
                                              OR (?1 = 'month' AND month_start = ?2)
                                              OR (?1 = 'five_hour' AND five_hour_start = ?2)
                                              OR (?1 = 'week' AND week_start = ?2)
                                         THEN held_tokens ELSE 0 END), 0),
                            coalesce(sum(CASE WHEN (?1 = 'day' AND day_start = ?2)
                                              OR (?1 = 'month' AND month_start = ?2)
                                              OR (?1 = 'five_hour' AND five_hour_start = ?2)
                                              OR (?1 = 'week' AND week_start = ?2)
                                         THEN held_microdollars ELSE 0 END), 0), count(*)
                      FROM instance_budget_reservations WHERE status = 'active'
                        AND expires_at > datetime(?3, 'unixepoch')",
                    params![window, window_start, now],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )?
            };
        // Retries extend the one logical hold: like the user scope, they
        // consume no additional request or concurrency slot.
        let request_hold = i64::from(new_request);
        if rule
            .max_requests
            .is_some_and(|limit| exceeds(limit, used_requests, held_requests, request_hold))
            || rule
                .max_tokens
                .is_some_and(|limit| exceeds(limit, used_tokens, held_tokens, token_add))
            || rule
                .max_cost
                .is_some_and(|limit| exceeds(limit, used_cost, held_cost, cost_add))
            || rule
                .max_concurrent
                .is_some_and(|limit| exceeds(limit, active_count, request_hold, 0))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn record_attempt_and_maybe_settle(
    connection: &sql::Connection<'_>,
    settlement: BudgetAttemptSettlement,
) -> Result<(), sql::Error> {
    let BudgetAttemptSettlement {
        request_id,
        terminalize_request,
        ..
    } = settlement;
    let reservation_query = format!(
        "SELECT model_id, day_start, month_start, held_tokens,
                    held_microdollars, status, five_hour_start, week_start
             FROM instance_budget_reservations WHERE request_id = ?1{}",
        connection.row_lock_clause()
    );
    let reservation =
        crate::db::hot_statements::query_row(connection, &reservation_query, [request_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
            ))
        })
        .optional()?;
    let Some((
        model_id,
        day_start,
        month_start,
        held_tokens,
        held_cost,
        status,
        five_hour_start,
        week_start,
    )) = reservation
    else {
        return Ok(());
    };
    if !terminalize_request || status == "settled" || status == "released" {
        return Ok(());
    }
    if status != "active" {
        return Err(sql::Error::InvalidParameterName(
            "unknown instance budget reservation state".to_owned(),
        ));
    }
    let (observed_tokens, observed_cost, provider_cost, local_cost, token_unknown, cost_unknown): (
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = crate::db::hot_statements::query_row(
        connection,
        "SELECT coalesce(sum(input_tokens + output_tokens), 0),
                    coalesce(sum(cost_microdollars), 0),
                    coalesce(sum(provider_reported_microdollars), 0),
                    coalesce(sum(local_estimated_microdollars), 0),
                    coalesce(sum(CASE WHEN tokens_known = FALSE THEN 1 ELSE 0 END), 0),
                    coalesce(sum(CASE WHEN cost_known = FALSE THEN 1 ELSE 0 END), 0)
              FROM user_budget_attempt_usage WHERE request_id = ?1",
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
    )?;
    let charged_tokens = if token_unknown > 0 {
        held_tokens.max(observed_tokens)
    } else {
        observed_tokens
    };
    let charged_cost = if cost_unknown > 0 {
        held_cost.max(observed_cost)
    } else {
        observed_cost
    };
    let fallback_cost = (charged_cost - provider_cost - local_cost).max(0);
    let mut windows = vec![
        (BudgetWindow::Day, day_start.as_str()),
        (BudgetWindow::Month, month_start.as_str()),
    ];
    if let Some(start) = five_hour_start.as_deref() {
        windows.push((BudgetWindow::FiveHour, start));
    }
    if let Some(start) = week_start.as_deref() {
        windows.push((BudgetWindow::Week, start));
    }
    for (window, start) in windows {
        crate::db::hot_statements::execute(connection,
            "INSERT INTO instance_budget_usage(
                model_id, \"window\", window_start, request_count, token_count,
                cost_microdollars, provider_reported_microdollars,
                local_estimated_microdollars, reservation_fallback_microdollars,
                unknown_token_requests, unknown_cost_requests)
              VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
              ON CONFLICT(model_id, \"window\", window_start) DO UPDATE SET
                 request_count = instance_budget_usage.request_count + 1,
                 token_count = instance_budget_usage.token_count + excluded.token_count,
                 cost_microdollars = instance_budget_usage.cost_microdollars + excluded.cost_microdollars,
                 provider_reported_microdollars = instance_budget_usage.provider_reported_microdollars + excluded.provider_reported_microdollars,
                 local_estimated_microdollars = instance_budget_usage.local_estimated_microdollars + excluded.local_estimated_microdollars,
                 reservation_fallback_microdollars = instance_budget_usage.reservation_fallback_microdollars + excluded.reservation_fallback_microdollars,
                 unknown_token_requests = instance_budget_usage.unknown_token_requests + excluded.unknown_token_requests,
                 unknown_cost_requests = instance_budget_usage.unknown_cost_requests + excluded.unknown_cost_requests,
                 updated_at = datetime('now')",
            params![
                model_id,
                window.as_str(),
                start,
                charged_tokens,
                charged_cost,
                provider_cost,
                local_cost,
                fallback_cost,
                i64::from(token_unknown > 0),
                i64::from(cost_unknown > 0),
            ],
        )?;
    }
    crate::db::hot_statements::execute(
        connection,
        "UPDATE instance_budget_reservations SET status = 'settled', settled_at = datetime('now'),
              observed_tokens = ?1, observed_microdollars = ?2,
              token_usage_complete = ?3, cost_usage_complete = ?4
          WHERE request_id = ?5 AND status = 'active'",
        params![
            observed_tokens,
            observed_cost,
            i64::from(token_unknown == 0),
            i64::from(cost_unknown == 0),
            request_id,
        ],
    )?;
    Ok(())
}

struct LoadedInstanceRule {
    scope_model: Option<String>,
    window: BudgetWindow,
    max_requests: Option<i64>,
    max_tokens: Option<i64>,
    max_cost: Option<i64>,
    max_concurrent: Option<i64>,
    enforcement: BudgetEnforcement,
}
