//! Durable downstream-user budgets, reservations, and bounded usage reads.

use thiserror::Error;
use tokio_rusqlite::rusqlite::{OptionalExtension, params};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MutationResult {
    Updated,
    Removed(bool),
    ActorNotAdmin,
    UserUnavailable,
}

#[derive(Debug, Clone)]
pub struct UserBudgetService {
    database: Database,
    browser_admin_session: Option<crate::web_session::SessionFence>,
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
        let outcome = self.database
            .with_transaction(move |connection| {
                let actor = if let Some(fence) = browser_admin_session.as_ref() {
                    fence.validates_actor(connection, &actor_id, true)?
                } else {
                    connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
                        [&actor_id],
                        |row| row.get(0),
                    )?
                };
                if !actor {
                    return Ok(MutationResult::ActorNotAdmin);
                }
                let user_exists: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND state = 'active')",
                    [&user_id],
                    |row| row.get(0),
                )?;
                if !user_exists {
                    return Ok(MutationResult::UserUnavailable);
                }
                connection.execute(
                    "INSERT INTO user_budget_rules(
                        user_id, model_id, window, max_requests, max_tokens,
                        max_microdollars, max_concurrent, enforcement, updated_by, source)
                      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'adhoc')
                      ON CONFLICT(user_id, ifnull(model_id, ''), window, source) DO UPDATE SET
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
                        user_id, actor_id, model_id, window, action, max_requests,
                        max_tokens, max_microdollars, max_concurrent, enforcement, rule_version)
                      SELECT user_id, updated_by, model_id, window, 'set', max_requests,
                             max_tokens, max_microdollars, max_concurrent, enforcement, version
                      FROM user_budget_rules WHERE user_id = ?1 AND model_id IS ?2 AND window = ?3 AND source = 'adhoc'",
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
        let outcome = self.database
            .with_transaction(move |connection| {
                let actor = if let Some(fence) = browser_admin_session.as_ref() {
                    fence.validates_actor(connection, &actor_id, true)?
                } else {
                    connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND role = 'admin' AND state = 'active')",
                        [&actor_id],
                        |row| row.get(0),
                    )?
                };
                if !actor {
                    return Ok(MutationResult::ActorNotAdmin);
                }
                let previous = connection
                    .query_row(
                        "SELECT max_requests, max_tokens, max_microdollars, max_concurrent, enforcement, version
                          FROM user_budget_rules WHERE user_id = ?1 AND model_id IS ?2 AND window = ?3 AND source = 'adhoc'",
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
                let removed = connection.execute(
                    "DELETE FROM user_budget_rules WHERE user_id = ?1 AND model_id IS ?2 AND window = ?3 AND source = 'adhoc'",
                    params![user_id, model_id, window],
                )? == 1;
                if let Some((requests, tokens, cost, concurrent, enforcement, version)) = previous {
                    connection.execute(
                        "INSERT INTO user_budget_rule_audit(
                            user_id, actor_id, model_id, window, action, max_requests,
                            max_tokens, max_microdollars, max_concurrent, enforcement, rule_version)
                          VALUES (?1, ?2, ?3, ?4, 'remove', ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            user_id,
                            actor_id,
                            model_id,
                            window,
                            requests,
                            tokens,
                            cost,
                            concurrent,
                            enforcement,
                            version + 1,
                        ],
                    )?;
                }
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
            .call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT id, model_id, window, max_requests, max_tokens,
                            max_microdollars, max_concurrent, enforcement, source, version
                      FROM user_budget_rules WHERE user_id = ?1
                      ORDER BY model_id IS NOT NULL, model_id, window",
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
            .call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT model_id, window, window_start, request_count, token_count,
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
            .call(move |connection| {
                let (day_start, month_start): (String, String) = connection.query_row(
                    "SELECT date('now'), strftime('%Y-%m-01', 'now')",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let mut statement = connection.prepare(
                    "SELECT model_id, window, max_requests, max_tokens,
                            max_microdollars, max_concurrent, source
                     FROM user_budget_rules WHERE user_id = ?1
                     ORDER BY model_id IS NOT NULL, model_id, window",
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
                        // An anchored rule that never admitted a request has no
                        // period yet: show that, never a fabricated date.
                        BudgetWindow::FiveHour | BudgetWindow::Week => {
                            stored_period(connection, PeriodScope::User(&user_id), window)?
                                .map_or_else(
                                    || PERIOD_NOT_STARTED.to_owned(),
                                    |period| period.start,
                                )
                        }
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
        self.database
            .call(move |connection| {
                let (day_start, month_start): (String, String) = connection.query_row(
                    "SELECT date('now'), strftime('%Y-%m-01', 'now')",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let mut statement = connection.prepare(
                    "SELECT u.username, COALESCE(b.model_id, '(all models)'), b.window,
                            b.window_start, SUM(b.request_count), SUM(b.token_count),
                            SUM(b.cost_microdollars)
                     FROM user_budget_usage b JOIN users u ON u.id = b.user_id
                     GROUP BY u.id, b.model_id, b.window, b.window_start
                     ORDER BY b.window, b.window_start DESC, u.username COLLATE NOCASE, b.model_id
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

fn dimension(ceiling: Option<i64>, settled: i64, held: i64) -> BudgetDimensionAllowance {
    BudgetDimensionAllowance {
        remaining: ceiling.map(|limit| limit.saturating_sub(settled).saturating_sub(held)),
        ceiling,
        settled,
        held,
    }
}

fn settled_window(
    connection: &tokio_rusqlite::rusqlite::Connection,
    user_id: &str,
    model_id: Option<&str>,
    window: &str,
    window_start: &str,
) -> Result<(i64, i64, i64), tokio_rusqlite::rusqlite::Error> {
    if let Some(model_id) = model_id {
        connection.query_row(
            "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                    coalesce(sum(cost_microdollars), 0)
             FROM user_budget_usage WHERE user_id = ?1 AND model_id = ?2
               AND window = ?3 AND window_start = ?4",
            params![user_id, model_id, window, window_start],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
    } else {
        connection.query_row(
            "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                    coalesce(sum(cost_microdollars), 0)
             FROM user_budget_usage WHERE user_id = ?1 AND window = ?2 AND window_start = ?3",
            params![user_id, window, window_start],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
    }
}

fn held_window(
    connection: &tokio_rusqlite::rusqlite::Connection,
    user_id: &str,
    model_id: Option<&str>,
    window: &str,
    window_start: &str,
) -> Result<(i64, i64, i64, i64), tokio_rusqlite::rusqlite::Error> {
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
         FROM user_budget_reservations WHERE user_id = ?1 AND model_id = ?2 AND status = 'active'"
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
         FROM user_budget_reservations WHERE user_id = ?1 AND status = 'active'"
    };
    if let Some(model_id) = model_id {
        connection.query_row(
            sql,
            params![user_id, model_id, window, window_start],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
    } else {
        connection.query_row(sql, params![user_id, window, window_start], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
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

/// One anchored window period, as stored or as it would be claimed now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BudgetPeriod {
    pub start: String,
    pub end: String,
}

/// Which durable period table an anchored window is read from.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PeriodScope<'a> {
    User(&'a str),
    Instance,
}

/// The period start an admission at `now` belongs to. Reads only: the claim
/// is persisted by [`persist_period`] in the same transaction once the request
/// is admitted, so a denied request never starts a session.
pub(crate) fn claimed_start(
    connection: &tokio_rusqlite::rusqlite::Connection,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
    now: &str,
) -> Result<Option<String>, tokio_rusqlite::rusqlite::Error> {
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

const READ_USER_PERIOD: &str = "SELECT period_start, period_end FROM user_budget_periods
                 WHERE user_id = ?1 AND window = ?2";
const READ_INSTANCE_PERIOD: &str =
    "SELECT period_start, period_end FROM instance_budget_periods WHERE window = ?1";

fn stored_period(
    connection: &tokio_rusqlite::rusqlite::Connection,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
) -> Result<Option<BudgetPeriod>, tokio_rusqlite::rusqlite::Error> {
    match scope {
        PeriodScope::User(user_id) => crate::db::hot_statements::query_row(
            connection,
            READ_USER_PERIOD,
            params![user_id, window.as_str()],
            |row| {
                Ok(BudgetPeriod {
                    start: row.get(0)?,
                    end: row.get(1)?,
                })
            },
        )
        .optional(),
        PeriodScope::Instance => crate::db::hot_statements::query_row(
            connection,
            READ_INSTANCE_PERIOD,
            params![window.as_str()],
            |row| {
                Ok(BudgetPeriod {
                    start: row.get(0)?,
                    end: row.get(1)?,
                })
            },
        )
        .optional(),
    }
}

/// The period end is derived in SQLite from the start it is stored with, so
/// the persisted row and the arithmetic that produced the start can never
/// disagree.
const PERSIST_USER_PERIOD: &str =
    "INSERT INTO user_budget_periods(user_id, window, period_start, period_end)
                 VALUES (?1, ?2, ?3, datetime(?3, '+' || ?4 || ' seconds'))
                 ON CONFLICT(user_id, window) DO UPDATE SET
                     period_start = excluded.period_start,
                     period_end = excluded.period_end
                 WHERE excluded.period_start > user_budget_periods.period_start";
const PERSIST_INSTANCE_PERIOD: &str =
    "INSERT INTO instance_budget_periods(window, period_start, period_end)
                 VALUES (?1, ?2, datetime(?2, '+' || ?3 || ' seconds'))
                 ON CONFLICT(window) DO UPDATE SET
                     period_start = excluded.period_start,
                     period_end = excluded.period_end
                 WHERE excluded.period_start > instance_budget_periods.period_start";

/// Persist the period this admission was evaluated against.
///
/// The guard keeps the stored start monotonic: a concurrent or repeated
/// claimant can never move a period backwards, and the row that won the race
/// is the one every later read sees.
pub(crate) fn persist_period(
    connection: &tokio_rusqlite::rusqlite::Connection,
    scope: PeriodScope<'_>,
    window: BudgetWindow,
    start: &str,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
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

/// The smallest `anchor + k*7d` strictly after `now`, as one SQLite modifier.
///
/// The whole offset is parenthesized before concatenating the unit: `||`
/// binds tighter than `*`, so an unparenthesized product would fold the
/// `' seconds'` unit into the multiplication and leave a bare number that
/// `datetime()` rejects, returning NULL.
const NEXT_WEEK_BOUNDARY: &str =
    "SELECT datetime(?1, '+' || ((CAST((julianday(?2) - julianday(?1)) * 86400 / ?3
                             AS INTEGER) + 1) * ?3) || ' seconds')";

/// The smallest `anchor + k*7d` strictly after `now`. Computed in SQLite so
/// the database stays the only clock and calendar authority.
fn next_week_boundary(
    connection: &tokio_rusqlite::rusqlite::Connection,
    anchor: &str,
    now: &str,
) -> Result<String, tokio_rusqlite::rusqlite::Error> {
    crate::db::hot_statements::query_row(
        connection,
        NEXT_WEEK_BOUNDARY,
        params![anchor, now, WEEK_SECONDS],
        |row| row.get(0),
    )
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

pub(crate) fn check_initial(
    connection: &tokio_rusqlite::rusqlite::Connection,
    user_id: &str,
    model_id: &str,
    tokens: i64,
    microdollars: i64,
    proof: Option<&BudgetProof>,
) -> Result<(BudgetCheck, BudgetPermit, BudgetHold), tokio_rusqlite::rusqlite::Error> {
    // One clock read per admission: every window, anchored or calendar, is
    // evaluated against the same instant.
    let (policy_version, day_start, month_start, now): (i64, String, String, String) =
        crate::db::hot_statements::query_row(
            connection,
            "SELECT revision, date('now'), strftime('%Y-%m-01', 'now'), datetime('now') \
             FROM policy_state WHERE singleton = 1",
            [],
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

pub(crate) fn check_retry(
    connection: &tokio_rusqlite::rusqlite::Connection,
    request_id: i64,
    tokens: i64,
    microdollars: i64,
    proof: Option<&BudgetProof>,
) -> Result<(BudgetCheck, BudgetHold), tokio_rusqlite::rusqlite::Error> {
    let reservation = crate::db::hot_statements::query_row(
        connection,
        "SELECT user_id, model_id, policy_version, day_start, month_start,
                    five_hour_start, week_start
             FROM user_budget_reservations WHERE request_id = ?1 AND status = 'active'",
        [request_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        },
    )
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
    connection: &tokio_rusqlite::rusqlite::Connection,
    spec: BudgetReservationSpec<'_>,
    permit: &BudgetPermit,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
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
    connection: &tokio_rusqlite::rusqlite::Connection,
    request_id: i64,
    tokens: i64,
    microdollars: i64,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
    let changed = crate::db::hot_statements::execute(
        connection,
        "UPDATE user_budget_reservations SET held_tokens = held_tokens + ?1,
             held_microdollars = held_microdollars + ?2
         WHERE request_id = ?3 AND status = 'active'",
        params![tokens, microdollars, request_id],
    )?;
    if changed != 1 {
        return Err(tokio_rusqlite::rusqlite::Error::InvalidParameterName(
            "active user budget reservation missing".to_owned(),
        ));
    }
    Ok(())
}

fn load_matching_rules(
    connection: &tokio_rusqlite::rusqlite::Connection,
    user_id: &str,
    model_id: &str,
) -> Result<Vec<LoadedBudgetRule>, tokio_rusqlite::rusqlite::Error> {
    let mut statement = crate::db::hot_statements::prepare(
        connection,
        "SELECT model_id, window, max_requests, max_tokens, max_microdollars,
                max_concurrent, enforcement
          FROM user_budget_rules WHERE user_id = ?1 AND (model_id IS NULL OR model_id = ?2)",
    )?;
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
    connection: &tokio_rusqlite::rusqlite::Connection,
    check: BudgetCheckRequest<'_>,
    rules: &[LoadedBudgetRule],
    hold: BudgetHold,
    estimate_tokens: i64,
    estimate_microdollars: i64,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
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
        let (used_requests, used_tokens, used_cost): (i64, i64, i64) =
            if let Some(model) = model_filter {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                        coalesce(sum(cost_microdollars), 0)
                 FROM user_budget_usage WHERE user_id = ?1 AND model_id = ?2
                   AND window = ?3 AND window_start = ?4",
                    params![check.user_id, model, window, window_start],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?
            } else {
                crate::db::hot_statements::query_row(
                    connection,
                    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),
                        coalesce(sum(cost_microdollars), 0)
                 FROM user_budget_usage WHERE user_id = ?1 AND window = ?2 AND window_start = ?3",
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
                       AND status = 'active'",
                    params![check.user_id, model, window, window_start],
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
                     FROM user_budget_reservations WHERE user_id = ?1 AND status = 'active'",
                    params![check.user_id, window, window_start],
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

/// The member's profile concurrency ceiling over one pool: every active
/// reservation counts, whatever window or model produced it. Admitted after
/// the funding split so a prepaid-first request runs at its own ceiling, and
/// still inside the admission transaction, so a refusal leaves no row.
pub(crate) fn profile_concurrency_exceeded(
    connection: &tokio_rusqlite::rusqlite::Connection,
    user_id: &str,
    limit: Option<i64>,
) -> Result<bool, tokio_rusqlite::rusqlite::Error> {
    let Some(limit) = limit else {
        return Ok(false);
    };
    let active_count: i64 = crate::db::hot_statements::query_row(
        connection,
        "SELECT COUNT(*) FROM user_budget_reservations \
         WHERE user_id = ?1 AND status = 'active'",
        [user_id],
        |row| row.get(0),
    )?;
    Ok(exceeds(limit, active_count, 1, 0))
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
    limit: Option<u32>,
    limiter: Option<&crate::request::TokenRateLimiter>,
    user_id: Option<&str>,
    proof: Option<&BudgetProof>,
) -> TokenRateOutcome {
    let (Some(limit), Some(limiter), Some(user_id)) = (limit, limiter, user_id) else {
        return TokenRateOutcome::Disabled;
    };
    let Some(tokens) = proof.and_then(single_attempt_worst_tokens) else {
        return TokenRateOutcome::NotEnforceable;
    };
    match limiter.admit_at(
        limit,
        user_id,
        tokens,
        limiter.max_tracked_principals(),
        std::time::Instant::now(),
    ) {
        crate::request::TokenRateDecision::Allowed { .. } => TokenRateOutcome::Allowed,
        crate::request::TokenRateDecision::Limited { .. } => TokenRateOutcome::Exceeded,
    }
}

/// Record one transitioned attempt's usage facts idempotently. The attempt
/// table is keyed by attempt/request only, so both user and instance-global
/// settlement fold the same rows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_attempt_usage(
    connection: &tokio_rusqlite::rusqlite::Connection,
    request_id: i64,
    attempt_id: i64,
    input_tokens: i64,
    output_tokens: i64,
    cost_microdollars: i64,
    provider_reported_microdollars: Option<i64>,
    local_estimated_microdollars: Option<i64>,
    tokens_known: bool,
    cost_known: bool,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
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
        "INSERT OR IGNORE INTO user_budget_attempt_usage(
            attempt_id, request_id, input_tokens, output_tokens, cost_microdollars,
            provider_reported_microdollars, local_estimated_microdollars,
            cost_source, tokens_known, cost_known)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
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
    connection: &tokio_rusqlite::rusqlite::Connection,
    settlement: BudgetAttemptSettlement,
) -> Result<(), tokio_rusqlite::rusqlite::Error> {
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
    let reservation = crate::db::hot_statements::query_row(
        connection,
        "SELECT user_id, model_id, day_start, month_start, held_tokens,
                    held_microdollars, status, five_hour_start, week_start
             FROM user_budget_reservations WHERE request_id = ?1",
        [request_id],
        |row| {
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
        },
    )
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
        return Err(tokio_rusqlite::rusqlite::Error::InvalidParameterName(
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
                    coalesce(sum(CASE WHEN tokens_known = 0 THEN 1 ELSE 0 END), 0),
                    coalesce(sum(CASE WHEN cost_known = 0 THEN 1 ELSE 0 END), 0)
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
                user_id, model_id, window, window_start, request_count, token_count,
                cost_microdollars, provider_reported_microdollars,
                local_estimated_microdollars, reservation_fallback_microdollars,
                unknown_token_requests, unknown_cost_requests)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(user_id, model_id, window, window_start) DO UPDATE SET
                request_count = user_budget_usage.request_count + 1,
                token_count = user_budget_usage.token_count + excluded.token_count,
                cost_microdollars = user_budget_usage.cost_microdollars + excluded.cost_microdollars,
                provider_reported_microdollars = user_budget_usage.provider_reported_microdollars + excluded.provider_reported_microdollars,
                local_estimated_microdollars = user_budget_usage.local_estimated_microdollars + excluded.local_estimated_microdollars,
                reservation_fallback_microdollars = user_budget_usage.reservation_fallback_microdollars + excluded.reservation_fallback_microdollars,
                unknown_token_requests = user_budget_usage.unknown_token_requests + excluded.unknown_token_requests,
                unknown_cost_requests = user_budget_usage.unknown_cost_requests + excluded.unknown_cost_requests,
                updated_at = CURRENT_TIMESTAMP",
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
        "UPDATE user_budget_reservations SET status = 'settled', settled_at = CURRENT_TIMESTAMP,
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
    use crate::request::TokenRateLimiter;

    fn proof(tokens: i64) -> BudgetProof {
        BudgetProof {
            input_worst_case_tokens: 0,
            requested_output_tokens: Some(tokens),
            tariff_microdollars_per_million_tokens: None,
        }
    }

    #[test]
    fn a_profile_ceiling_charges_the_worst_case_proof_once_per_request() {
        let limiter = TokenRateLimiter::default().with_max_tracked_principals(2);
        assert_eq!(
            admit_token_rate(
                Some(600),
                Some(&limiter),
                Some("member-a"),
                Some(&proof(600))
            ),
            TokenRateOutcome::Allowed
        );
        assert_eq!(
            admit_token_rate(
                Some(600),
                Some(&limiter),
                Some("member-a"),
                Some(&proof(600))
            ),
            TokenRateOutcome::Exceeded
        );
        assert_eq!(
            admit_token_rate(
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
        let limiter = TokenRateLimiter::default();
        assert_eq!(
            admit_token_rate(Some(1000), Some(&limiter), Some("member-a"), None),
            TokenRateOutcome::NotEnforceable
        );
        let unbounded_output = BudgetProof {
            input_worst_case_tokens: 10,
            requested_output_tokens: None,
            tariff_microdollars_per_million_tokens: None,
        };
        assert_eq!(
            admit_token_rate(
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
        let limiter = TokenRateLimiter::default();
        assert_eq!(
            admit_token_rate(None, Some(&limiter), Some("member-a"), Some(&proof(10))),
            TokenRateOutcome::Disabled
        );
        assert_eq!(
            admit_token_rate(Some(1000), None, Some("member-a"), Some(&proof(10))),
            TokenRateOutcome::Disabled
        );
        assert_eq!(
            admit_token_rate(Some(1000), Some(&limiter), None, Some(&proof(10))),
            TokenRateOutcome::Disabled
        );
    }
}
