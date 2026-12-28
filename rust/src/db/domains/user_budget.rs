//! Typed user-budget and reservation persistence.
//! Budget arithmetic remains in crate::user_budget; this module owns SQL, row mapping, and command bodies.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::db::Database;
use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec, database_utc_now,
};
use crate::user_budget::*;

const WEEK_SECONDS: i64 = 604_800;
const PERSIST_USER_PERIOD: &str =
    "INSERT INTO user_budget_periods(user_id, \"window\", period_start, period_end)
                 VALUES (?1, ?2, ?3, datetime(?3, '+' || ?4 || ' seconds'))
                 ON CONFLICT(user_id, \"window\") DO UPDATE SET
                     period_start = excluded.period_start,
                     period_end = excluded.period_end
                 WHERE excluded.period_start > user_budget_periods.period_start";
const PERSIST_INSTANCE_PERIOD: &str =
    "INSERT INTO instance_budget_periods(\"window\", period_start, period_end)
                 VALUES (?1, ?2, datetime(?2, '+' || ?3 || ' seconds'))
                 ON CONFLICT(\"window\") DO UPDATE SET
                     period_start = excluded.period_start,
                     period_end = excluded.period_end
                 WHERE excluded.period_start > instance_budget_periods.period_start";
const NEXT_WEEK_BOUNDARY: &str =
    "SELECT datetime(?1, '+' || ((((unixepoch(?2) - unixepoch(?1)) / ?3) + 1) * ?3) || ' seconds')";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserBudgetOperation {
    SetRule,
    RemoveRule,
    Rules,
    AdminRules,
    Usage,
    CurrentAllowance,
    AdminUsageByWindow,
    ClaimedPeriod,
    PersistPeriod,
    CheckInitial,
    CheckRetry,
    InsertReservation,
    ExtendReservation,
    ProfileConcurrency,
    RecordAttemptUsage,
    SettleAttempt,
}

impl UserBudgetOperation {
    pub const ALL: &'static [Self] = &[
        Self::SetRule,
        Self::RemoveRule,
        Self::Rules,
        Self::AdminRules,
        Self::Usage,
        Self::CurrentAllowance,
        Self::AdminUsageByWindow,
        Self::ClaimedPeriod,
        Self::PersistPeriod,
        Self::CheckInitial,
        Self::CheckRetry,
        Self::InsertReservation,
        Self::ExtendReservation,
        Self::ProfileConcurrency,
        Self::RecordAttemptUsage,
        Self::SettleAttempt,
    ];
}

pub const fn user_budget_operation_spec(operation: UserBudgetOperation) -> OperationSpec {
    use UserBudgetOperation::*;
    match operation {
        SetRule => OperationSpec {
            name: "user_budget.set_rule",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "active actor/member checks and rule upsert",
                    "rule audit insert in same transaction",
                    "user/model/window/source unique upsert key",
                ],
            },
        },
        RemoveRule => OperationSpec {
            name: "user_budget.remove_rule",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional adhoc rule delete",
                    "previous rule version and audit row in same transaction",
                ],
            },
        },
        Rules => OperationSpec {
            name: "user_budget.rules",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AdminRules => OperationSpec {
            name: "user_budget.admin_rules",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        Usage => OperationSpec {
            name: "user_budget.usage",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CurrentAllowance => OperationSpec {
            name: "user_budget.current_allowance",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AdminUsageByWindow => OperationSpec {
            name: "user_budget.admin_usage_by_window",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ClaimedPeriod => OperationSpec {
            name: "user_budget.claimed_period",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        PersistPeriod => OperationSpec {
            name: "user_budget.persist_period",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "user/window and instance/window period unique key",
                    "period open/advance with admitted reservation in the same transaction",
                ],
            },
        },
        CheckInitial => OperationSpec {
            name: "user_budget.check_initial",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CheckRetry => OperationSpec {
            name: "user_budget.check_retry",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        InsertReservation => OperationSpec {
            name: "user_budget.insert_reservation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "user_budget_reservations.request_id unique",
                    "period claim and admitted hold inserted in publication transaction",
                ],
            },
        },
        ExtendReservation => OperationSpec {
            name: "user_budget.extend_reservation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "conditional update requires status = active",
                    "request_id identifies one reservation",
                ],
            },
        },
        ProfileConcurrency => OperationSpec {
            name: "user_budget.profile_concurrency",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        RecordAttemptUsage => OperationSpec {
            name: "user_budget.record_attempt_usage",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &["attempt_id unique idempotency key with insert-ignore semantics"],
            },
        },
        SettleAttempt => OperationSpec {
            name: "user_budget.settle_attempt",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "attempt facts, usage buckets, and conditional active-to-settled reservation update in one transaction",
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
    UserUnavailable,
}
impl UserBudgetService {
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

    pub async fn set_rule(
        &self,
        actor_id: &str,
        user_id: &str,
        model_id: Option<&str>,
        window: BudgetWindow,
        limits: BudgetLimits,
    ) -> Result<(), UserBudgetError> {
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
            return Err(UserBudgetError::InvalidRule);
        }
        let actor_id = actor_id.to_owned();
        let user_id = user_id.to_owned();
        let model_id = model_id.map(str::to_owned);
        let window = window.as_str().to_owned();
        let enforcement = limits.enforcement.as_str().to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self.database.sql_transaction_by_name("user_budget.set_rule",move |connection| {
                let actor_authorized = if let Some(fence) = browser_admin_session.as_ref() {
                    fence.validates_actor(connection, &actor_id, true)?
                } else {
                    true
                };
                let actor_lock = connection.row_lock_clause();
                let actor_query = format!(
                    "SELECT id FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active'{actor_lock}"
                );
                let actor = actor_authorized
                    && connection
                        .query_row(&actor_query, [&actor_id], |row| row.get::<_, String>(0))
                        .optional()?
                        .is_some();
                if !actor {
                    return Ok(MutationResult::ActorNotAdmin);
                }
                let user_lock = connection.row_lock_clause();
                let user_query = format!(
                    "SELECT id FROM users WHERE id = ?1 AND state = 'active'{user_lock}"
                );
                let user_exists = connection
                    .query_row(&user_query, [&user_id], |row| row.get::<_, String>(0))
                    .optional()?;
                if user_exists.is_none() {
                    return Ok(MutationResult::UserUnavailable);
                }
                connection.execute(
                    "INSERT INTO user_budget_rules(
                        user_id, model_id, \"window\", max_requests, max_tokens,
                        max_microdollars, max_concurrent, enforcement, updated_by, source)
                      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'adhoc')
                      ON CONFLICT(user_id, ifnull(model_id, ''), \"window\", source) DO UPDATE SET
                         max_requests = excluded.max_requests,
                         max_tokens = excluded.max_tokens,
                         max_microdollars = excluded.max_microdollars,
                         max_concurrent = excluded.max_concurrent,
                         enforcement = excluded.enforcement,
                         version = user_budget_rules.version + 1,
                         updated_by = excluded.updated_by,
                         updated_at = datetime('now')",
                    params![
                        user_id,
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
                    "INSERT INTO user_budget_rule_audit(
                        user_id, actor_id, model_id, \"window\", action, max_requests,
                        max_tokens, max_microdollars, max_concurrent, enforcement, rule_version)
                      SELECT user_id, updated_by, model_id, \"window\", 'set', max_requests,
                             max_tokens, max_microdollars, max_concurrent, enforcement, version
                      FROM user_budget_rules WHERE user_id = ?1 AND model_id IS NOT DISTINCT FROM ?2 AND \"window\" = ?3 AND source = 'adhoc'",
                    params![user_id, model_id, window],
                )?;
                Ok(MutationResult::Updated)
            })
            .await
            .map_err(UserBudgetError::Database)?;
        match outcome {
            MutationResult::Updated => Ok(()),
            MutationResult::ActorNotAdmin => Err(UserBudgetError::ActorNotAdmin),
            MutationResult::UserUnavailable => Err(UserBudgetError::UserUnavailable),
            MutationResult::Removed(_) => Err(UserBudgetError::InvalidRule),
        }
    }

    pub async fn remove_rule(
        &self,
        actor_id: &str,
        user_id: &str,
        model_id: Option<&str>,
        window: BudgetWindow,
    ) -> Result<bool, UserBudgetError> {
        let actor_id = actor_id.to_owned();
        let user_id = user_id.to_owned();
        let model_id = model_id.map(str::to_owned);
        let window = window.as_str().to_owned();
        let browser_admin_session = self.browser_admin_session.clone();
        let outcome = self.database.sql_transaction_by_name("user_budget.remove_rule",move |connection| {
                let actor_authorized = if let Some(fence) = browser_admin_session.as_ref() {
                    fence.validates_actor(connection, &actor_id, true)?
                } else {
                    true
                };
                let actor_lock = connection.row_lock_clause();
                let actor_query = format!(
                    "SELECT id FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active'{actor_lock}"
                );
                let actor = actor_authorized
                    && connection
                        .query_row(&actor_query, [&actor_id], |row| row.get::<_, String>(0))
                        .optional()?
                        .is_some();
                if !actor {
                    return Ok(MutationResult::ActorNotAdmin);
                }
                let user_query = format!(
                    "SELECT id FROM users WHERE id = ?1{}",
                    connection.row_lock_clause()
                );
                let _ = connection
                    .query_row(&user_query, [&user_id], |row| row.get::<_, String>(0))
                    .optional()?;
                let previous_query = format!(
                    "SELECT max_requests, max_tokens, max_microdollars, max_concurrent, enforcement, version
                     FROM user_budget_rules WHERE user_id = ?1 AND model_id IS NOT DISTINCT FROM ?2 AND \"window\" = ?3 AND source = 'adhoc'{}",
                    connection.row_lock_clause()
                );
                let previous = connection
                    .query_row(
                        &previous_query,
                        params![user_id, model_id, window],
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
                        "DELETE FROM user_budget_rules
                         WHERE user_id = ?1 AND model_id IS NOT DISTINCT FROM ?2
                           AND \"window\" = ?3 AND source = 'adhoc' AND version = ?4",
                        params![user_id, model_id, window, version],
                    )? == 1;
                    if changed {
                        connection.execute(
                            "INSERT INTO user_budget_rule_audit(
                                user_id, actor_id, model_id, \"window\", action, max_requests,
                                max_tokens, max_microdollars, max_concurrent, enforcement, rule_version)
                             VALUES (?1, ?2, ?3, ?4, 'remove', ?5, ?6, ?7, ?8, ?9, ?10)",
                            params![user_id, actor_id, model_id, window, requests, tokens, cost, concurrent, enforcement, version + 1],
                        )?;
                    }
                    changed
                } else {
                    false
                };
                Ok(MutationResult::Removed(removed))
            })
            .await
            .map_err(UserBudgetError::Database)?;
        match outcome {
            MutationResult::Removed(changed) => Ok(changed),
            MutationResult::ActorNotAdmin => Err(UserBudgetError::ActorNotAdmin),
            MutationResult::Updated | MutationResult::UserUnavailable => {
                Err(UserBudgetError::InvalidRule)
            }
        }
    }

    pub async fn rules(&self, user_id: &str) -> Result<Vec<UserBudgetRule>, UserBudgetError> {
        let user_id = user_id.to_owned();
        self.database
            .sql_call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT id, model_id, \"window\", max_requests, max_tokens,
                            max_microdollars, max_concurrent, enforcement, source, version
                      FROM user_budget_rules WHERE user_id = ?1
                      ORDER BY model_id IS NOT NULL, model_id, \"window\"",
                )?;
                statement
                    .query_map([user_id], |row| {
                        let window: String = row.get(2)?;
                        let enforcement: String = row.get(7)?;
                        let source: String = row.get(8)?;
                        Ok(UserBudgetRule {
                            id: row.get(0)?,
                            model_id: row.get(1)?,
                            window: parse_window(&window),
                            max_requests: row.get(3)?,
                            max_tokens: row.get(4)?,
                            max_microdollars: row.get(5)?,
                            max_concurrent: row.get(6)?,
                            enforcement: BudgetEnforcement::parse(&enforcement)
                                .unwrap_or(BudgetEnforcement::Estimated),
                            source: BudgetRuleSource::parse(&source)
                                .unwrap_or(BudgetRuleSource::Adhoc),
                            version: row.get(9)?,
                        })
                    })?
                    .collect()
            })
            .await
            .map_err(UserBudgetError::Database)
    }

    /// Every budget rule for the bounded admin roster in one query.
    pub async fn admin_rules(
        &self,
    ) -> Result<std::collections::BTreeMap<String, Vec<UserBudgetRule>>, UserBudgetError> {
        self.database
            .sql_snapshot_by_name("user_budget.admin_rules", |connection| {
                let mut statement = connection.prepare(
                    "SELECT user_id, id, model_id, \"window\", max_requests, max_tokens,
                            max_microdollars, max_concurrent, enforcement, source, version
                     FROM user_budget_rules
                     WHERE user_id IN (
                         SELECT id FROM users ORDER BY LOWER(username), id LIMIT 500
                     )
                     ORDER BY user_id, model_id IS NOT NULL, model_id, \"window\"",
                )?;
                let rows = statement
                    .query_map(sql::params![], |row| {
                        let user_id: String = row.get(0)?;
                        let window: String = row.get(3)?;
                        let enforcement: String = row.get(8)?;
                        let source: String = row.get(9)?;
                        Ok((
                            user_id,
                            UserBudgetRule {
                                id: row.get(1)?,
                                model_id: row.get(2)?,
                                window: parse_window(&window),
                                max_requests: row.get(4)?,
                                max_tokens: row.get(5)?,
                                max_microdollars: row.get(6)?,
                                max_concurrent: row.get(7)?,
                                enforcement: BudgetEnforcement::parse(&enforcement)
                                    .unwrap_or(BudgetEnforcement::Estimated),
                                source: BudgetRuleSource::parse(&source)
                                    .unwrap_or(BudgetRuleSource::Adhoc),
                                version: row.get(10)?,
                            },
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut grouped: std::collections::BTreeMap<String, Vec<UserBudgetRule>> =
                    std::collections::BTreeMap::new();
                for (user_id, rule) in rows {
                    grouped.entry(user_id).or_default().push(rule);
                }
                Ok(grouped)
            })
            .await
            .map_err(UserBudgetError::Database)
    }

    pub async fn usage(
        &self,
        user_id: &str,
        since_utc: &str,
        limit: u16,
    ) -> Result<Vec<UserBudgetUsage>, UserBudgetError> {
        if since_utc.len() != 10 || limit == 0 || limit > USAGE_ROW_CAP as u16 {
            return Err(UserBudgetError::InvalidRule);
        }
        let user_id = user_id.to_owned();
        let since_utc = since_utc.to_owned();
        self.database
            .sql_call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT model_id, \"window\", window_start, request_count, token_count,
                            cost_microdollars, provider_reported_microdollars,
                            local_estimated_microdollars, reservation_fallback_microdollars,
                            unknown_token_requests, unknown_cost_requests
                     FROM user_budget_usage WHERE user_id = ?1 AND window_start >= ?2
                     ORDER BY window_start DESC, model_id LIMIT ?3",
                )?;
                statement
                    .query_map(params![user_id, since_utc, i64::from(limit)], |row| {
                        let window: String = row.get(1)?;
                        Ok(UserBudgetUsage {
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
            .map_err(UserBudgetError::Database)
    }

    /// Current-window headroom for one user's own rules.
    ///
    /// Rules, settled rows, and active holds are read on one SQLite call so a
    /// concurrent settlement cannot be subtracted twice.
    pub async fn current_allowance(
        &self,
        user_id: &str,
    ) -> Result<Vec<UserBudgetAllowance>, UserBudgetError> {
        let user_id = user_id.to_owned();
        self.database
            .sql_call(move |connection| {
                let now = database_utc_now(connection)?.unix_seconds();
                let (day_start, month_start, now_text): (String, String, String) = connection
                    .query_row(
                        "SELECT strftime('%Y-%m-%d', datetime(?1, 'unixepoch')),
                                strftime('%Y-%m-01', datetime(?1, 'unixepoch')),
                                datetime(?1, 'unixepoch')",
                        params![now],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )?;
                let mut statement = connection.prepare(
                    "SELECT model_id, \"window\", max_requests, max_tokens,
                            max_microdollars, max_concurrent, source
                     FROM user_budget_rules WHERE user_id = ?1
                     ORDER BY model_id IS NOT NULL, model_id, \"window\"",
                )?;
                let rules = statement
                    .query_map([&user_id], |row| {
                        let source: String = row.get(6)?;
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<i64>>(2)?,
                            row.get::<_, Option<i64>>(3)?,
                            row.get::<_, Option<i64>>(4)?,
                            row.get::<_, Option<i64>>(5)?,
                            BudgetRuleSource::parse(&source).unwrap_or(BudgetRuleSource::Adhoc),
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                drop(statement);
                let mut allowances = Vec::with_capacity(rules.len());
                for (
                    model_id,
                    window,
                    max_requests,
                    max_tokens,
                    max_microdollars,
                    max_concurrent,
                    source,
                ) in rules
                {
                    let window = parse_window(&window);
                    let window_start = match window {
                        BudgetWindow::Day => day_start.clone(),
                        BudgetWindow::Month => month_start.clone(),
                        // An anchored rule with no current period — one that
                        // never admitted a request, or whose stored period has
                        // ended and awaits the next admission — reports the
                        // documented marker and zero usage, never a fabricated
                        // date or an expired period's stale totals.
                        BudgetWindow::FiveHour | BudgetWindow::Week => current_anchored_start(
                            connection,
                            PeriodScope::User(&user_id),
                            window,
                            &now_text,
                        )?,
                    };
                    let (settled_requests, settled_tokens, settled_cost) = settled_window(
                        connection,
                        &user_id,
                        model_id.as_deref(),
                        window.as_str(),
                        &window_start,
                    )?;
                    let (held_requests, held_tokens, held_cost, active_count) = held_window(
                        connection,
                        &user_id,
                        model_id.as_deref(),
                        window.as_str(),
                        &window_start,
                        now,
                    )?;
                    allowances.push(UserBudgetAllowance {
                        window,
                        window_start,
                        model_id,
                        source,
                        requests: dimension(max_requests, settled_requests, held_requests),
                        tokens: dimension(max_tokens, settled_tokens, held_tokens),
                        microdollars: dimension(max_microdollars, settled_cost, held_cost),
                        concurrent: dimension(max_concurrent, 0, active_count),
                    });
                }
                Ok(allowances)
            })
            .await
            .map_err(UserBudgetError::Database)
    }

    /// Usage totals grouped inside one window kind and one window start.
    pub async fn admin_usage_by_window(
        &self,
        limit: u16,
    ) -> Result<AdminUsageSnapshot, UserBudgetError> {
        if limit == 0 || limit > USAGE_ROW_CAP as u16 {
            return Err(UserBudgetError::InvalidRule);
        }
        self.database.sql_call(move |connection| {
                let (day_start, month_start): (String, String) = connection.query_row(
                    "SELECT strftime('%Y-%m-%d', 'now'), strftime('%Y-%m-01', 'now')",
                    sql::params![],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let mut statement = connection.prepare(
                    "SELECT u.username, COALESCE(b.model_id, '(all models)'), b.\"window\",
                            b.window_start, SUM(b.request_count), SUM(b.token_count),
                            SUM(b.cost_microdollars)
                     FROM user_budget_usage b JOIN users u ON u.id = b.user_id
                     GROUP BY u.id, b.model_id, b.\"window\", b.window_start
                     ORDER BY b.\"window\", b.window_start DESC, LOWER(u.username), b.model_id NULLS FIRST
                     LIMIT ?1",
                )?;
                let rows = statement
                    .query_map([i64::from(limit)], |row| {
                        let window: String = row.get(2)?;
                        Ok(AdminUsageWindowRow {
                            username: row.get(0)?,
                            model_id: row.get(1)?,
                            window: parse_window(&window),
                            window_start: row.get(3)?,
                            request_count: row.get(4)?,
                            token_count: row.get(5)?,
                            cost_microdollars: row.get(6)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(AdminUsageSnapshot {
                    day_start,
                    month_start,
                    rows,
                })
            })
            .await
            .map_err(UserBudgetError::Database)
    }
}

pub(crate) fn claimed_start(
    connection: &sql::Connection<'_>,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
    now: &str,
) -> Result<Option<String>, sql::Error> {
    if window.anchor_seconds().is_none() {
        return Ok(None);
    }
    let Some(stored) = stored_period(connection, scope, window)? else {
        return Ok(Some(now.to_owned()));
    };
    // A request inside the stored period keeps it, including after a backwards
    // clock jump: a period never moves backwards.
    if now < stored.end.as_str() {
        return Ok(Some(stored.start));
    }
    // A five-hour session restarts at this admission. A weekly period advances
    // on whole multiples of seven days from its first start, so the reset
    // instant stays stable for the life of the account.
    if matches!(window, BudgetWindow::Week) {
        next_week_boundary(connection, &stored.start, now).map(Some)
    } else {
        Ok(Some(now.to_owned()))
    }
}

/// The start of the anchored period currently in force for one scope.
///
/// A stored period is current only while the clock is strictly before its
/// end; the next admission after the end opens a new one. Reads never persist
/// or fabricate a period, so an expired one appears as not started.
fn current_anchored_start(
    connection: &sql::Connection<'_>,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
    now_text: &str,
) -> Result<String, sql::Error> {
    Ok(match stored_period(connection, scope, window)? {
        Some(period) if now_text < period.end.as_str() => period.start,
        _ => PERIOD_NOT_STARTED.to_owned(),
    })
}

fn stored_period(
    connection: &sql::Connection<'_>,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
) -> Result<Option<BudgetPeriod>, sql::Error> {
    match scope {
        PeriodScope::User(user_id) => {
            let query = format!("{READ_USER_PERIOD}{}", connection.row_lock_clause());
            crate::db::hot_statements::query_row(
                connection,
                &query,
                params![user_id, window.as_str()],
                |row| {
                    Ok(BudgetPeriod {
                        start: row.get(0)?,
                        end: row.get(1)?,
                    })
                },
            )
            .optional()
        }
        PeriodScope::Instance => {
            let query = format!("{READ_INSTANCE_PERIOD}{}", connection.row_lock_clause());
            crate::db::hot_statements::query_row(
                connection,
                &query,
                params![window.as_str()],
                |row| {
                    Ok(BudgetPeriod {
                        start: row.get(0)?,
                        end: row.get(1)?,
                    })
                },
            )
            .optional()
        }
    }
}

pub(crate) fn persist_period(
    connection: &sql::Connection<'_>,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
    start: &str,
) -> Result<(), sql::Error> {
    let Some(seconds) = window.anchor_seconds() else {
        return Ok(());
    };
    match scope {
        PeriodScope::User(user_id) => {
            crate::db::hot_statements::execute(
                connection,
                PERSIST_USER_PERIOD,
                params![user_id, window.as_str(), start, seconds],
            )?;
        }
        PeriodScope::Instance => {
            crate::db::hot_statements::execute(
                connection,
                PERSIST_INSTANCE_PERIOD,
                params![window.as_str(), start, seconds],
            )?;
        }
    }
    Ok(())
}

fn next_week_boundary(
    connection: &sql::Connection<'_>,
    anchor: &str,
    now: &str,
) -> Result<String, sql::Error> {
    crate::db::hot_statements::query_row(
        connection,
        NEXT_WEEK_BOUNDARY,
        params![anchor, now, WEEK_SECONDS],
        |row| row.get(0),
    )
}

fn settled_window(
    connection: &sql::Connection<'_>,
    user_id: &str,
    model_id: Option<&str>,
    window: &str,
    window_start: &str,
) -> Result<(i64, i64, i64), sql::Error> {
    if let Some(model_id) = model_id {
        connection.query_row(
            "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                    coalesce(sum(cost_microdollars), 0)
             FROM user_budget_usage WHERE user_id = ?1 AND model_id = ?2
               AND \"window\" = ?3 AND window_start = ?4",
            params![user_id, model_id, window, window_start],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
    } else {
        connection.query_row(
            "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                    coalesce(sum(cost_microdollars), 0)
             FROM user_budget_usage WHERE user_id = ?1 AND \"window\" = ?2 AND window_start = ?3",
            params![user_id, window, window_start],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
    }
}

fn held_window(
    connection: &sql::Connection<'_>,
    user_id: &str,
    model_id: Option<&str>,
    window: &str,
    window_start: &str,
    now_unix_seconds: i64,
) -> Result<(i64, i64, i64, i64), sql::Error> {
    let sql = if model_id.is_some() {
        "SELECT coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                  OR (?3 = 'month' AND month_start = ?4)
                                  OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                  OR (?3 = 'week' AND week_start = ?4)
                             THEN held_requests ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                  OR (?3 = 'month' AND month_start = ?4)
                                  OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                  OR (?3 = 'week' AND week_start = ?4)
                             THEN held_tokens ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                  OR (?3 = 'month' AND month_start = ?4)
                                  OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                  OR (?3 = 'week' AND week_start = ?4)
                             THEN held_microdollars ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                  OR (?3 = 'month' AND month_start = ?4)
                                  OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                  OR (?3 = 'week' AND week_start = ?4)
                             THEN 1 ELSE 0 END), 0)
         FROM user_budget_reservations WHERE user_id = ?1 AND model_id = ?2 AND status = 'active'
           AND expires_at > datetime(?5, 'unixepoch')"
    } else {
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
                             THEN held_microdollars ELSE 0 END), 0),
                coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)
                                  OR (?2 = 'month' AND month_start = ?3)
                                  OR (?2 = 'five_hour' AND five_hour_start = ?3)
                                  OR (?2 = 'week' AND week_start = ?3)
                             THEN 1 ELSE 0 END), 0)
         FROM user_budget_reservations WHERE user_id = ?1 AND status = 'active'
           AND expires_at > datetime(?4, 'unixepoch')"
    };
    if let Some(model_id) = model_id {
        connection.query_row(
            sql,
            params![user_id, model_id, window, window_start, now_unix_seconds],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
    } else {
        connection.query_row(
            sql,
            params![user_id, window, window_start, now_unix_seconds],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
    }
}

pub(crate) fn check_initial(
    connection: &mut sql::Connection<'_>,
    user_id: &str,
    model_id: &str,
    tokens: i64,
    microdollars: i64,
    proof: Option<&BudgetProof>,
) -> Result<(BudgetCheck, BudgetPermit, BudgetHold), sql::Error> {
    // One clock read per admission: every window, anchored or calendar, is
    // evaluated against the same instant.
    let user_lock = connection.row_lock_clause();
    let user_query = format!("SELECT id FROM users WHERE id = ?1 AND state = 'active'{user_lock}");
    let _: String = connection.query_row(&user_query, [user_id], |row| row.get(0))?;
    let (policy_version, day_start, month_start, now): (i64, String, String, String) =
        crate::db::hot_statements::query_row(
            connection,
            "SELECT revision, strftime('%Y-%m-%d', 'now'), strftime('%Y-%m-01', 'now'), datetime('now') \
             FROM policy_state WHERE singleton = 1",
            sql::params![],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
    let rules = load_matching_rules(connection, user_id, model_id)?;
    let five_hour_start = if rules
        .iter()
        .any(|rule| rule.window == BudgetWindow::FiveHour)
    {
        claimed_start(
            connection,
            PeriodScope::User(user_id),
            BudgetWindow::FiveHour,
            &now,
        )?
    } else {
        None
    };
    let week_start = if rules.iter().any(|rule| rule.window == BudgetWindow::Week) {
        claimed_start(
            connection,
            PeriodScope::User(user_id),
            BudgetWindow::Week,
            &now,
        )?
    } else {
        None
    };
    let permit = BudgetPermit {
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
        return Ok((BudgetCheck::NotEnforceable, permit, BudgetHold::empty()));
    };
    let exceeded = rules_exceeded(
        connection,
        BudgetCheckRequest {
            user_id,
            permit: &permit,
            new_request: true,
        },
        &rules,
        hold,
        tokens,
        microdollars,
    )?;
    Ok((
        if exceeded {
            BudgetCheck::Exceeded
        } else {
            BudgetCheck::Allowed
        },
        permit,
        hold,
    ))
}

pub(crate) fn check_retry(
    connection: &mut sql::Connection<'_>,
    request_id: i64,
    tokens: i64,
    microdollars: i64,
    proof: Option<&BudgetProof>,
) -> Result<(BudgetCheck, BudgetHold), sql::Error> {
    let reservation_query = format!(
        "SELECT user_id, model_id, policy_version, day_start, month_start,
                    five_hour_start, week_start
             FROM user_budget_reservations WHERE request_id = ?1 AND status = 'active'{}",
        connection.row_lock_clause()
    );
    let reservation =
        crate::db::hot_statements::query_row(connection, &reservation_query, [request_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })
        .optional()?;
    let Some((
        user_id,
        model_id,
        policy_version,
        day_start,
        month_start,
        five_hour_start,
        week_start,
    )) = reservation
    else {
        return Ok((BudgetCheck::Exceeded, BudgetHold::empty()));
    };
    // A retry reuses the periods the request was admitted under. A reservation
    // that recorded no anchor for a window it now needs (a row admitted before
    // the anchored windows existed) cannot be evaluated, and failing closed is
    // the only safe answer: re-claiming would silently re-account the request.
    let permit = BudgetPermit {
        policy_version,
        day_start,
        month_start,
        five_hour_start,
        week_start,
    };
    // Hard flags come from the current rules, not the original permit: a
    // rule promoted to hard after admission must still gate the retry.
    let rules = load_matching_rules(connection, &user_id, &model_id)?;
    let hard_token = rules
        .iter()
        .any(|rule| rule.enforcement == BudgetEnforcement::Hard && rule.max_tokens.is_some());
    let hard_cost = rules
        .iter()
        .any(|rule| rule.enforcement == BudgetEnforcement::Hard && rule.max_cost.is_some());
    let Some(hold) = hold_for_retry(tokens, microdollars, proof, hard_token, hard_cost) else {
        return Ok((BudgetCheck::NotEnforceable, BudgetHold::empty()));
    };
    let exceeded = rules_exceeded(
        connection,
        BudgetCheckRequest {
            user_id: &user_id,
            permit: &permit,
            new_request: false,
        },
        &rules,
        hold,
        tokens,
        microdollars,
    )?;
    Ok((
        if exceeded {
            BudgetCheck::Exceeded
        } else {
            BudgetCheck::Allowed
        },
        hold,
    ))
}

pub(crate) fn insert_reservation(
    connection: &sql::Connection<'_>,
    spec: BudgetReservationSpec<'_>,
    permit: &BudgetPermit,
) -> Result<(), sql::Error> {
    // Claim the anchored periods in this transaction, immediately before the
    // hold that depends on them. The claim is written only for an admitted
    // request: a denied request never starts a session.
    if let Some(start) = permit.five_hour_start.as_deref() {
        persist_period(
            connection,
            PeriodScope::User(spec.user_id),
            BudgetWindow::FiveHour,
            start,
        )?;
    }
    if let Some(start) = permit.week_start.as_deref() {
        persist_period(
            connection,
            PeriodScope::User(spec.user_id),
            BudgetWindow::Week,
            start,
        )?;
    }
    crate::db::hot_statements::execute(
        connection,
        "INSERT INTO user_budget_reservations(
            request_id, user_id, model_id, policy_version, day_start, month_start,
            held_tokens, held_microdollars, status, expires_at,
            enforcement, bound_tokens, bound_microdollars, price_source,
            five_hour_start, week_start)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active',
                  datetime('now', '+' || ?9 || ' seconds'), ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            spec.request_id,
            spec.user_id,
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
        "UPDATE user_budget_reservations SET held_tokens = held_tokens + ?1,
             held_microdollars = held_microdollars + ?2
         WHERE request_id = ?3 AND status = 'active'",
        params![tokens, microdollars, request_id],
    )?;
    if changed != 1 {
        return Err(sql::Error::InvalidParameterName(
            "active user budget reservation missing".to_owned(),
        ));
    }
    Ok(())
}

fn load_matching_rules(
    connection: &sql::Connection<'_>,
    user_id: &str,
    model_id: &str,
) -> Result<Vec<LoadedBudgetRule>, sql::Error> {
    let rules_query = format!(
        "SELECT model_id, \"window\", max_requests, max_tokens, max_microdollars,
                max_concurrent, enforcement
          FROM user_budget_rules WHERE user_id = ?1 AND (model_id IS NULL OR model_id = ?2)
          ORDER BY model_id IS NOT NULL, model_id, \"window\", source{}",
        connection.row_lock_clause()
    );
    let mut statement = crate::db::hot_statements::prepare(connection, &rules_query)?;
    statement
        .query_map(params![user_id, model_id], |row| {
            let enforcement: String = row.get(6)?;
            let window: String = row.get(1)?;
            Ok(LoadedBudgetRule {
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
    check: BudgetCheckRequest<'_>,
    rules: &[LoadedBudgetRule],
    hold: BudgetHold,
    estimate_tokens: i64,
    estimate_microdollars: i64,
) -> Result<bool, sql::Error> {
    let now = database_utc_now(connection)?.unix_seconds();
    for rule in rules {
        let Some(window_start) = check.permit.window_start(rule.window) else {
            // This admission claimed no period for the rule's window, so the
            // cap cannot be evaluated. Fail closed instead of skipping a limit.
            return Ok(true);
        };
        let window = rule.window.as_str();
        // A hard row enforces its token/cost caps against the worst-case
        // hold; an estimated row keeps the estimator projection even when a
        // sibling hard row reserves worst-case amounts. Request and
        // concurrency caps are strictly enforceable in both modes.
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
        let model_filter = rule.scope_model.as_deref();
        let (used_requests, used_tokens, used_cost): (i64, i64, i64) = if let Some(model) =
            model_filter
        {
            crate::db::hot_statements::query_row(
                connection,
                "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                        coalesce(sum(cost_microdollars), 0)
                 FROM user_budget_usage WHERE user_id = ?1 AND model_id = ?2
                   AND \"window\" = ?3 AND window_start = ?4",
                params![check.user_id, model, window, window_start],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?
        } else {
            crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                        coalesce(sum(cost_microdollars), 0)
                 FROM user_budget_usage WHERE user_id = ?1 AND \"window\" = ?2 AND window_start = ?3",
                    params![check.user_id, window, window_start],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
        };
        let (held_requests, held_tokens, held_cost, active_count): (i64, i64, i64, i64) =
            if let Some(model) = model_filter {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                              OR (?3 = 'month' AND month_start = ?4)
                                              OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                              OR (?3 = 'week' AND week_start = ?4)
                                         THEN held_requests ELSE 0 END), 0),
                            coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                              OR (?3 = 'month' AND month_start = ?4)
                                              OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                              OR (?3 = 'week' AND week_start = ?4)
                                         THEN held_tokens ELSE 0 END), 0),
                            coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)
                                              OR (?3 = 'month' AND month_start = ?4)
                                              OR (?3 = 'five_hour' AND five_hour_start = ?4)
                                              OR (?3 = 'week' AND week_start = ?4)
                                         THEN held_microdollars ELSE 0 END), 0), count(*)
                     FROM user_budget_reservations WHERE user_id = ?1 AND model_id = ?2
                       AND status = 'active' AND expires_at > datetime(?5, 'unixepoch')",
                    params![check.user_id, model, window, window_start, now],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )?
            } else {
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
                     FROM user_budget_reservations WHERE user_id = ?1 AND status = 'active'
                       AND expires_at > datetime(?4, 'unixepoch')",
                    params![check.user_id, window, window_start, now],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )?
            };
        let request_hold = i64::from(check.new_request);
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
                .is_some_and(|limit| exceeds(limit, active_count, i64::from(check.new_request), 0))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn profile_concurrency_exceeded(
    connection: &mut sql::Connection<'_>,
    user_id: &str,
    limit: Option<i64>,
) -> Result<bool, sql::Error> {
    let Some(limit) = limit else {
        return Ok(false);
    };
    let user_lock = connection.row_lock_clause();
    let user_query = format!("SELECT id FROM users WHERE id = ?1{user_lock}");
    let _: String = connection.query_row(&user_query, [user_id], |row| row.get(0))?;
    let now = database_utc_now(connection)?.unix_seconds();
    let active_count: i64 = crate::db::hot_statements::query_row(
        connection,
        "SELECT COUNT(*) FROM user_budget_reservations \
         WHERE user_id = ?1 AND status = 'active'
           AND expires_at > datetime(?2, 'unixepoch')",
        params![user_id, now],
        |row| row.get(0),
    )?;
    Ok(exceeds(limit, active_count, 1, 0))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn record_attempt_usage(
    connection: &sql::Connection<'_>,
    request_id: i64,
    attempt_id: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost_microdollars: i64,
    provider_reported_microdollars: Option<i64>,
    local_estimated_microdollars: Option<i64>,
    tokens_known: bool,
    cost_known: bool,
) -> Result<(), sql::Error> {
    let provider_cost = provider_reported_microdollars.unwrap_or(0).max(0);
    let local_cost = local_estimated_microdollars
        .or_else(|| {
            (provider_reported_microdollars.is_none() && cost_microdollars > 0)
                .then_some(cost_microdollars)
        })
        .unwrap_or(0)
        .max(0);
    let cost_source = if provider_reported_microdollars.is_some() {
        "provider_reported"
    } else if local_cost > 0 {
        "local_estimated"
    } else {
        "unknown"
    };
    crate::db::hot_statements::execute(
        connection,
        "INSERT INTO user_budget_attempt_usage(
            attempt_id, request_id, input_tokens, output_tokens, cost_microdollars,
            provider_reported_microdollars, local_estimated_microdollars,
            cost_source, tokens_known, cost_known)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
          ON CONFLICT DO NOTHING",
        params![
            attempt_id,
            request_id,
            input_tokens.max(0),
            output_tokens.max(0),
            cost_microdollars.max(0),
            provider_cost,
            local_cost,
            cost_source,
            i64::from(tokens_known),
            i64::from(cost_known),
        ],
    )?;
    Ok(())
}

pub(crate) fn record_attempt_and_maybe_settle(
    connection: &sql::Connection<'_>,
    settlement: BudgetAttemptSettlement,
) -> Result<(), sql::Error> {
    let BudgetAttemptSettlement {
        request_id,
        attempt_id,
        attempt_transitioned,
        terminalize_request,
        input_tokens,
        output_tokens,
        cost_microdollars,
        provider_reported_microdollars,
        local_estimated_microdollars,
        tokens_known,
        cost_known,
    } = settlement;
    // Per-attempt usage facts are request-scoped and recorded even without a
    // user reservation, allowing instance-global settlement to include
    // unattributed requests. Only the usage-bucket fold below is user-gated.
    if attempt_transitioned {
        record_attempt_usage(
            connection,
            request_id,
            attempt_id,
            input_tokens,
            output_tokens,
            cost_microdollars,
            provider_reported_microdollars,
            local_estimated_microdollars,
            tokens_known,
            cost_known,
        )?;
    }
    let reservation_query = format!(
        "SELECT user_id, model_id, day_start, month_start, held_tokens,
                    held_microdollars, status, five_hour_start, week_start
             FROM user_budget_reservations WHERE request_id = ?1{}",
        connection.row_lock_clause()
    );
    let reservation =
        crate::db::hot_statements::query_row(connection, &reservation_query, [request_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })
        .optional()?;
    let Some((
        user_id,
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
            "unknown user budget reservation state".to_owned(),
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
    // Anchored buckets are written only when this request actually recorded an
    // anchor, so a rule-free or day/month-only workload writes exactly the two
    // rows it wrote before.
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
            "INSERT INTO user_budget_usage(
                user_id, model_id, \"window\", window_start, request_count, token_count,
                cost_microdollars, provider_reported_microdollars,
                local_estimated_microdollars, reservation_fallback_microdollars,
                unknown_token_requests, unknown_cost_requests)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(user_id, model_id, \"window\", window_start) DO UPDATE SET
                request_count = user_budget_usage.request_count + 1,
                token_count = user_budget_usage.token_count + excluded.token_count,
                cost_microdollars = user_budget_usage.cost_microdollars + excluded.cost_microdollars,
                provider_reported_microdollars = user_budget_usage.provider_reported_microdollars + excluded.provider_reported_microdollars,
                local_estimated_microdollars = user_budget_usage.local_estimated_microdollars + excluded.local_estimated_microdollars,
                reservation_fallback_microdollars = user_budget_usage.reservation_fallback_microdollars + excluded.reservation_fallback_microdollars,
                unknown_token_requests = user_budget_usage.unknown_token_requests + excluded.unknown_token_requests,
                unknown_cost_requests = user_budget_usage.unknown_cost_requests + excluded.unknown_cost_requests,
                updated_at = datetime('now')",
            params![
                user_id,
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
        "UPDATE user_budget_reservations SET status = 'settled', settled_at = datetime('now'),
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

pub(crate) struct BudgetPeriod {
    pub start: String,
    pub end: String,
}

pub(crate) enum PeriodScope<'a> {
    User(&'a str),
    Instance,
}

struct BudgetCheckRequest<'a> {
    user_id: &'a str,
    permit: &'a BudgetPermit,
    new_request: bool,
}

struct LoadedBudgetRule {
    scope_model: Option<String>,
    window: BudgetWindow,
    max_requests: Option<i64>,
    max_tokens: Option<i64>,
    max_cost: Option<i64>,
    max_concurrent: Option<i64>,
    enforcement: BudgetEnforcement,
}

const READ_USER_PERIOD: &str = "SELECT period_start, period_end FROM user_budget_periods
                 WHERE user_id = ?1 AND \"window\" = ?2";

const READ_INSTANCE_PERIOD: &str =
    "SELECT period_start, period_end FROM instance_budget_periods WHERE \"window\" = ?1";
