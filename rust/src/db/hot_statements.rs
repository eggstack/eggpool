//! Bounded statement cache for publication and finalization SQL.
//!
//! These statements run through the backend-neutral SQL facade. SQL text and
//! bound parameters stay the same on both backends; the SQLite adapter keeps
//! its worker connection's own statement handling, and the PostgreSQL adapter
//! prepares against the leased client. The census remains the gate that keeps
//! the publication and finalization SQL set bounded and explicit.

use crate::db::sql::{self, Connection, Params, Row};

/// Distinct statements prepared inside `TransactionKind::Publication` and
/// `TransactionKind::Finalization`, including user and instance budget SQL.
/// `hot_statement_census_fits_the_cache` fails when a newly listed statement
/// would exceed this constant.
pub(crate) const HOT_STATEMENT_CACHE_CAPACITY: usize = 64;

pub(crate) const HOT_STATEMENTS: &[&str] = &[
    "INSERT INTO instance_budget_periods(\"window\", period_start, period_end)\n                 VALUES (?1, ?2, datetime(?2, '+' || ?3 || ' seconds'))\n                 ON CONFLICT(\"window\") DO UPDATE SET\n                     period_start = excluded.period_start,\n                     period_end = excluded.period_end\n                 WHERE excluded.period_start > instance_budget_periods.period_start",
    "INSERT INTO instance_budget_reservations(\n            request_id, model_id, policy_version, day_start, month_start,\n            held_tokens, held_microdollars, status, expires_at,\n            enforcement, bound_tokens, bound_microdollars, price_source,\n            five_hour_start, week_start)\n          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active',\n                  datetime('now', '+' || ?8 || ' seconds'), ?9, ?10, ?11, ?12, ?13, ?14)",
    "INSERT INTO instance_budget_usage(\n                model_id, \"window\", window_start, request_count, token_count,\n                cost_microdollars, provider_reported_microdollars,\n                local_estimated_microdollars, reservation_fallback_microdollars,\n                unknown_token_requests, unknown_cost_requests)\n              VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9, ?10)\n              ON CONFLICT(model_id, \"window\", window_start) DO UPDATE SET\n                 request_count = instance_budget_usage.request_count + 1,\n                 token_count = instance_budget_usage.token_count + excluded.token_count,\n                 cost_microdollars = instance_budget_usage.cost_microdollars + excluded.cost_microdollars,\n                 provider_reported_microdollars = instance_budget_usage.provider_reported_microdollars + excluded.provider_reported_microdollars,\n                 local_estimated_microdollars = instance_budget_usage.local_estimated_microdollars + excluded.local_estimated_microdollars,\n                 reservation_fallback_microdollars = instance_budget_usage.reservation_fallback_microdollars + excluded.reservation_fallback_microdollars,\n                 unknown_token_requests = instance_budget_usage.unknown_token_requests + excluded.unknown_token_requests,\n                 unknown_cost_requests = instance_budget_usage.unknown_cost_requests + excluded.unknown_cost_requests,\n                 updated_at = datetime('now')",
    "INSERT INTO request_attempts\n(request_id, attempt_number, account_id, provider_id, model_id, protocol, streamed)\nVALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    "INSERT INTO requests\n(account_id, model_id, status, protocol, streamed,\nreserved_microdollars, proxy_request_id, provider_id, first_attempt_at,\nuser_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id, client_country)\nVALUES (?1, ?2, 'pending', ?3, ?4, ?5, ?6, ?7,\nCASE WHEN ?8 = 1 THEN datetime('now') ELSE NULL END,\n?9, ?10, ?11, ?12, ?13, ?14, ?15)",
    "INSERT INTO reservations\n(request_id, account_id, model_id, reserved_microdollars,\nestimated_tokens, expires_at)\nVALUES (?1, ?2, ?3, ?4, ?5, datetime('now', ?6))",
    "INSERT INTO routing_decisions\n(request_id, attempt_number, model_id, provider_id, protocol,\nselected_account_id, selected_account_name, selected_tier, selected_score,\neligible_count, scored_count, attempted_excluded_count, top_score,\ntop_score_account_name, exclude_reasons_json, score_components_json)\nVALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
    "INSERT INTO user_budget_periods(user_id, \"window\", period_start, period_end)\n                 VALUES (?1, ?2, ?3, datetime(?3, '+' || ?4 || ' seconds'))\n                 ON CONFLICT(user_id, \"window\") DO UPDATE SET\n                     period_start = excluded.period_start,\n                     period_end = excluded.period_end\n                 WHERE excluded.period_start > user_budget_periods.period_start",
    "INSERT INTO user_budget_reservations(\n            request_id, user_id, model_id, policy_version, day_start, month_start,\n            held_tokens, held_microdollars, status, expires_at,\n            enforcement, bound_tokens, bound_microdollars, price_source,\n            five_hour_start, week_start)\n          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active',\n                  datetime('now', '+' || ?9 || ' seconds'), ?10, ?11, ?12, ?13, ?14, ?15)",
    "INSERT INTO user_budget_usage(\n                user_id, model_id, \"window\", window_start, request_count, token_count,\n                cost_microdollars, provider_reported_microdollars,\n                local_estimated_microdollars, reservation_fallback_microdollars,\n                unknown_token_requests, unknown_cost_requests)\n             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8, ?9, ?10, ?11)\n             ON CONFLICT(user_id, model_id, \"window\", window_start) DO UPDATE SET\n                request_count = user_budget_usage.request_count + 1,\n                token_count = user_budget_usage.token_count + excluded.token_count,\n                cost_microdollars = user_budget_usage.cost_microdollars + excluded.cost_microdollars,\n                provider_reported_microdollars = user_budget_usage.provider_reported_microdollars + excluded.provider_reported_microdollars,\n                local_estimated_microdollars = user_budget_usage.local_estimated_microdollars + excluded.local_estimated_microdollars,\n                reservation_fallback_microdollars = user_budget_usage.reservation_fallback_microdollars + excluded.reservation_fallback_microdollars,\n                unknown_token_requests = user_budget_usage.unknown_token_requests + excluded.unknown_token_requests,\n                unknown_cost_requests = user_budget_usage.unknown_cost_requests + excluded.unknown_cost_requests,\n                updated_at = datetime('now')",
    "INSERT INTO user_budget_attempt_usage(\n            attempt_id, request_id, input_tokens, output_tokens, cost_microdollars,\n            provider_reported_microdollars, local_estimated_microdollars,\n            cost_source, tokens_known, cost_known)\n          VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)\n          ON CONFLICT DO NOTHING",
    "SELECT 1 FROM user_credentials WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > datetime('now'))",
    "SELECT 1 FROM web_sessions WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL AND expires_at > datetime('now') AND last_used_at > datetime('now', '-12 hours')",
    "SELECT completed_at, account_id, model_id\n                             FROM request_attempts WHERE request_id = ?1 AND attempt_number = ?2\n                             ORDER BY id DESC LIMIT 1",
    "SELECT id, account_id, provider_id, model_id, protocol\n                         FROM request_attempts WHERE request_id = ?1 AND attempt_number = ?2\n                         ORDER BY id DESC LIMIT 1",
    "SELECT id FROM reservations WHERE request_id = ?1 AND account_id = ?2 AND model_id = ?3 ORDER BY id DESC LIMIT 1",
    "SELECT status FROM reservations WHERE request_id = ?1 AND account_id = ?2 AND model_id = ?3 ORDER BY id DESC LIMIT 1",
    "SELECT account_id, model_id, provider_id, protocol, streamed, status,\n                            user_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id\n                     FROM requests WHERE id = ?1",
    "SELECT COUNT(*) FROM user_budget_reservations \
         WHERE user_id = ?1 AND status = 'active'
           AND expires_at > datetime(?2, 'unixepoch')",
    "SELECT coalesce(sum(CASE WHEN (?1 = 'day' AND day_start = ?2)\n                                              OR (?1 = 'month' AND month_start = ?2)\n                                              OR (?1 = 'five_hour' AND five_hour_start = ?2)\n                                              OR (?1 = 'week' AND week_start = ?2)\n                                         THEN held_requests ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?1 = 'day' AND day_start = ?2)\n                                              OR (?1 = 'month' AND month_start = ?2)\n                                              OR (?1 = 'five_hour' AND five_hour_start = ?2)\n                                              OR (?1 = 'week' AND week_start = ?2)\n                                         THEN held_tokens ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?1 = 'day' AND day_start = ?2)\n                                              OR (?1 = 'month' AND month_start = ?2)\n                                              OR (?1 = 'five_hour' AND five_hour_start = ?2)\n                                              OR (?1 = 'week' AND week_start = ?2)\n                                         THEN held_microdollars ELSE 0 END), 0), count(*)\n                      FROM instance_budget_reservations WHERE status = 'active'
                        AND expires_at > datetime(?3, 'unixepoch')",
    "SELECT coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)\n                                              OR (?2 = 'month' AND month_start = ?3)\n                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)\n                                              OR (?2 = 'week' AND week_start = ?3)\n                                         THEN held_requests ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)\n                                              OR (?2 = 'month' AND month_start = ?3)\n                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)\n                                              OR (?2 = 'week' AND week_start = ?3)\n                                         THEN held_tokens ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)\n                                              OR (?2 = 'month' AND month_start = ?3)\n                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)\n                                              OR (?2 = 'week' AND week_start = ?3)\n                                         THEN held_microdollars ELSE 0 END), 0), count(*)\n                      FROM instance_budget_reservations WHERE model_id = ?1\n                        AND status = 'active'\n                        AND expires_at > datetime(?4, 'unixepoch')",
    "SELECT coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)\n                                              OR (?2 = 'month' AND month_start = ?3)\n                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)\n                                              OR (?2 = 'week' AND week_start = ?3)\n                                         THEN held_requests ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)\n                                              OR (?2 = 'month' AND month_start = ?3)\n                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)\n                                              OR (?2 = 'week' AND week_start = ?3)\n                                         THEN held_tokens ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?2 = 'day' AND day_start = ?3)\n                                              OR (?2 = 'month' AND month_start = ?3)\n                                              OR (?2 = 'five_hour' AND five_hour_start = ?3)\n                                              OR (?2 = 'week' AND week_start = ?3)\n                                         THEN held_microdollars ELSE 0 END), 0), count(*)\n                     FROM user_budget_reservations WHERE user_id = ?1 AND status = 'active'
                       AND expires_at > datetime(?4, 'unixepoch')",
    "SELECT coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)\n                                              OR (?3 = 'month' AND month_start = ?4)\n                                              OR (?3 = 'five_hour' AND five_hour_start = ?4)\n                                              OR (?3 = 'week' AND week_start = ?4)\n                                         THEN held_requests ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)\n                                              OR (?3 = 'month' AND month_start = ?4)\n                                              OR (?3 = 'five_hour' AND five_hour_start = ?4)\n                                              OR (?3 = 'week' AND week_start = ?4)\n                                         THEN held_tokens ELSE 0 END), 0),\n                            coalesce(sum(CASE WHEN (?3 = 'day' AND day_start = ?4)\n                                              OR (?3 = 'month' AND month_start = ?4)\n                                              OR (?3 = 'five_hour' AND five_hour_start = ?4)\n                                              OR (?3 = 'week' AND week_start = ?4)\n                                         THEN held_microdollars ELSE 0 END), 0), count(*)\n                     FROM user_budget_reservations WHERE user_id = ?1 AND model_id = ?2\n                       AND status = 'active'\n                       AND expires_at > datetime(?5, 'unixepoch')",
    "SELECT coalesce(sum(input_tokens + output_tokens), 0),\n                    coalesce(sum(cost_microdollars), 0),\n                    coalesce(sum(provider_reported_microdollars), 0),\n                    coalesce(sum(local_estimated_microdollars), 0),\n                    coalesce(sum(CASE WHEN tokens_known = FALSE THEN 1 ELSE 0 END), 0),\n                    coalesce(sum(CASE WHEN cost_known = FALSE THEN 1 ELSE 0 END), 0)\n              FROM user_budget_attempt_usage WHERE request_id = ?1",
    "SELECT coalesce(sum(input_tokens + output_tokens), 0),\n                    coalesce(sum(cost_microdollars), 0),\n                    coalesce(sum(provider_reported_microdollars), 0),\n                    coalesce(sum(local_estimated_microdollars), 0),\n                    coalesce(sum(CASE WHEN tokens_known = FALSE THEN 1 ELSE 0 END), 0),\n                    coalesce(sum(CASE WHEN cost_known = FALSE THEN 1 ELSE 0 END), 0)\n             FROM user_budget_attempt_usage WHERE request_id = ?1",
    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),\n                        coalesce(sum(cost_microdollars), 0)\n                  FROM instance_budget_usage WHERE model_id = ?1\n                    AND \"window\" = ?2 AND window_start = ?3",
    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),\n                        coalesce(sum(cost_microdollars), 0)\n                  FROM instance_budget_usage WHERE \"window\" = ?1 AND window_start = ?2",
    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),\n                        coalesce(sum(cost_microdollars), 0)\n                 FROM user_budget_usage WHERE user_id = ?1 AND model_id = ?2\n                   AND \"window\" = ?3 AND window_start = ?4",
    "SELECT coalesce(sum(request_count), 0), coalesce(sum(token_count), 0),\n                        coalesce(sum(cost_microdollars), 0)\n                 FROM user_budget_usage WHERE user_id = ?1 AND \"window\" = ?2 AND window_start = ?3",
    "SELECT completed_at FROM request_attempts WHERE id = ?1",
    "SELECT datetime(?1, '+' || ((((unixepoch(?2) - unixepoch(?1)) / ?3) + 1) * ?3) || ' seconds')",
    "SELECT id, account_id, model_id, provider_id, protocol, streamed, status,\nuser_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id\nFROM requests WHERE proxy_request_id = ?1",
    "SELECT model_id, day_start, month_start, held_tokens,\n                    held_microdollars, status, five_hour_start, week_start\n             FROM instance_budget_reservations WHERE request_id = ?1",
    "SELECT model_id, policy_version, day_start, month_start,\n                    five_hour_start, week_start\n             FROM instance_budget_reservations WHERE request_id = ?1 AND status = 'active'",
    "SELECT model_id, \"window\", max_requests, max_tokens, max_microdollars,\n                max_concurrent, enforcement\n          FROM instance_budget_rules WHERE model_id IS NULL OR model_id = ?1\n          ORDER BY model_id IS NOT NULL, model_id, \"window\"",
    "SELECT model_id, \"window\", max_requests, max_tokens, max_microdollars,\n                max_concurrent, enforcement\n          FROM user_budget_rules WHERE user_id = ?1 AND (model_id IS NULL OR model_id = ?2)\n          ORDER BY model_id IS NOT NULL, model_id, \"window\", source",
    "SELECT name FROM accounts WHERE id = ?1",
    "SELECT period_start, period_end FROM instance_budget_periods WHERE \"window\" = ?1",
    "SELECT period_start, period_end FROM user_budget_periods\n                 WHERE user_id = ?1 AND \"window\" = ?2",
    "SELECT request_id, account_id, model_id, status FROM reservations WHERE id = ?1",
    "SELECT request_id, account_id, provider_id, model_id, protocol,\n                            completed_at, status_code, error_class\n                     FROM request_attempts WHERE id = ?1",
    "SELECT revision, strftime('%Y-%m-%d', 'now'), strftime('%Y-%m-01', 'now'), datetime('now') FROM policy_state WHERE singleton = 1",
    "SELECT state, auth_epoch FROM users WHERE id = ?1",
    "SELECT status FROM requests WHERE id = ?1",
    "SELECT status FROM reservations WHERE id = ?1",
    "SELECT user_id, model_id, day_start, month_start, held_tokens,\n                    held_microdollars, status, five_hour_start, week_start\n             FROM user_budget_reservations WHERE request_id = ?1",
    "SELECT user_id, model_id, policy_version, day_start, month_start,\n                    five_hour_start, week_start\n             FROM user_budget_reservations WHERE request_id = ?1 AND status = 'active'",
    "UPDATE instance_budget_reservations SET held_tokens = held_tokens + ?1,\n             held_microdollars = held_microdollars + ?2\n          WHERE request_id = ?3 AND status = 'active'",
    "UPDATE instance_budget_reservations SET status = 'settled', settled_at = datetime('now'),\n              observed_tokens = ?1, observed_microdollars = ?2,\n              token_usage_complete = ?3, cost_usage_complete = ?4\n          WHERE request_id = ?5 AND status = 'active'",
    "UPDATE request_attempts SET completed_at = datetime('now'),\n                 status_code = ?1, error_class = ?2, error_detail = ?3,\n                 release_reason = ?4, bytes_received = ?5, bytes_emitted = ?6,\n                 latency_ms = ?7, upstream_request_id = ?8,\n                 retry_category = ?10, is_retry_outcome = ?11\n                 WHERE id = ?9 AND completed_at IS NULL",
    "UPDATE request_attempts SET error_class = 'PublicationInterrupted',\nrelease_reason = 'publication_interrupted',\ncompleted_at = datetime('now')\nWHERE id = ?1 AND completed_at IS NULL",
    "UPDATE requests SET account_id = ?, reserved_microdollars = ?,\nprovider_id = ? WHERE id = ? AND status = 'pending'",
    "UPDATE requests SET status = ?1, completed_at = datetime('now'),\n                         input_tokens = ?2, output_tokens = ?3, cost_microdollars = ?4,\n                         status_code = ?5, error_class = ?6, error_detail = ?7,\n                         upstream_request_id = ?8, last_attempt_id = ?9,\n                         cache_read_tokens = ?11, cache_write_tokens = ?12,\n                         reasoning_tokens = ?13, thinking_characters = ?14,\n                         upstream_latency_ms = ?15, first_byte_ms = ?16,\n                         bytes_received = ?17, bytes_emitted = ?18,\n                         upstream_connect_ms = ?19, upstream_read_ms = ?20,\n                         coordinator_overhead_ms = ?21,\n                         cache_counter_status = ?22, cached_input_tokens = ?23,\n                         cache_read_input_tokens = ?24,\n                         cache_creation_input_tokens = ?25,\n                         cache_write_input_tokens = ?26,\n                         cache_write_input_reported = ?27,\n                         input_tokens_reported = ?28, output_tokens_reported = ?29,\n                         total_tokens_reported = ?30, transcoded = ?31,\n                         provider_cost_microdollars = ?32,\n                         provider_cost_source = ?33,\n                         local_cost_microdollars = ?34,\n                         local_cost_exactness = ?35,\n                         upstream_protocol = ?36 WHERE id = ?10\n                         AND status NOT IN ('completed','client_error','cancelled','error',\n                         'interrupted','failed','client_disconnected')",
    "UPDATE reservations SET status = 'released',\nreleased_at = datetime('now'),\nrelease_reason = 'publication_interrupted'\nWHERE id = ?1 AND status = 'active'",
    "UPDATE reservations SET status = 'released', released_at = datetime('now'),\n                     release_reason = ?1 WHERE id = ?2 AND status = 'active'",
    "UPDATE user_budget_reservations SET held_tokens = held_tokens + ?1,\n             held_microdollars = held_microdollars + ?2\n         WHERE request_id = ?3 AND status = 'active'",
    "UPDATE user_budget_reservations SET status = 'settled', settled_at = datetime('now'),\n             observed_tokens = ?1, observed_microdollars = ?2,\n             token_usage_complete = ?3, cost_usage_complete = ?4\n         WHERE request_id = ?5 AND status = 'active'",
    BILLING_TARIFF_SNAPSHOT_SQL,
    BILLING_PLAN_ASSIGNMENT_SQL,
    BILLING_REQUEST_INSERT_SQL,
    BILLING_FINALIZATION_REQUEST_SQL,
    BILLING_SETTLEMENT_PRICE_SQL,
    BILLING_SETTLEMENT_INSERT_SQL,
    BILLING_DELIVERY_INSERT_SQL,
];

pub(crate) const BILLING_TARIFF_SNAPSHOT_SQL: &str = "SELECT s.revision, t.input_price, t.output_price, t.cache_read_price, t.cache_write_price, t.free FROM billing_tariff_state AS s LEFT JOIN billing_tariff_revisions AS t ON t.revision = s.revision AND t.provider_id = ?1 AND t.model_id = ?2 WHERE s.id = 1";
pub(crate) const BILLING_PLAN_ASSIGNMENT_SQL: &str =
    "SELECT plan_id, version FROM user_plan_assignments WHERE user_id = ?1";
pub(crate) const BILLING_REQUEST_INSERT_SQL: &str = "INSERT INTO requests (account_id, model_id, status, protocol, streamed, reserved_microdollars, proxy_request_id, provider_id, first_attempt_at, user_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id, tariff_revision, plan_id, plan_assignment_version, client_country) VALUES (?1, ?2, 'pending', ?3, ?4, ?5, ?6, ?7, CASE WHEN ?8 = 1 THEN datetime('now') ELSE NULL END, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)";
pub(crate) const BILLING_FINALIZATION_REQUEST_SQL: &str = "SELECT account_id, model_id, provider_id, protocol, streamed, status, user_id, credential_id, auth_epoch, principal_kind, request_kind, parent_proxy_request_id, tariff_revision, plan_id, plan_assignment_version FROM requests WHERE id = ?1";
pub(crate) const BILLING_SETTLEMENT_PRICE_SQL: &str = "SELECT input_price, output_price, cache_read_price, cache_write_price, free FROM billing_tariff_revisions WHERE revision = ?1 AND provider_id = ?2 AND model_id = ?3";
pub(crate) const BILLING_SETTLEMENT_INSERT_SQL: &str = "INSERT INTO billing_settlements (settlement_id, request_id, user_id, plan_id, plan_assignment_version, tariff_revision, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens, input_price, output_price, cache_read_price, cache_write_price, amount_microdollars, currency, free, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 'USD', ?17, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) ON CONFLICT(request_id) DO NOTHING";
pub(crate) const BILLING_DELIVERY_INSERT_SQL: &str = "INSERT INTO billing_settlement_delivery (settlement_id, state, attempts, cycle_started_at, next_attempt_at) VALUES (?1, 'pending', 0, datetime('now'), datetime('now'))";

fn census_key(sql: &str) -> String {
    let trimmed = sql.trim();
    let without_lock = trimmed.strip_suffix(" FOR UPDATE").unwrap_or(trimmed);
    without_lock
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn in_hot_statement_census(sql: &str) -> bool {
    let key = census_key(sql);
    HOT_STATEMENTS
        .iter()
        .any(|candidate| census_key(candidate) == key)
}

pub(crate) fn execute(
    connection: &Connection<'_>,
    sql: &str,
    params: impl Params,
) -> Result<usize, sql::Error> {
    debug_assert!(
        in_hot_statement_census(sql),
        "publication or finalization SQL is missing from the hot-statement census: {sql}"
    );
    connection.execute(sql, params)
}

pub(crate) fn query_row<T, P, F>(
    connection: &Connection<'_>,
    sql: &str,
    params: P,
    function: F,
) -> Result<T, sql::Error>
where
    P: Params,
    F: FnOnce(&Row<'_>) -> Result<T, sql::Error>,
{
    debug_assert!(
        in_hot_statement_census(sql),
        "publication or finalization SQL is missing from the hot-statement census: {sql}"
    );
    connection.query_row(sql, params, function)
}

/// Prepare one censused hot statement on the given connection.
pub(crate) fn prepare<'connection>(
    connection: &'connection Connection<'_>,
    sql: &str,
) -> Result<sql::Statement<'connection>, sql::Error> {
    debug_assert!(
        in_hot_statement_census(sql),
        "publication or finalization SQL is missing from the hot-statement census: {sql}"
    );
    connection.prepare(sql)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{HOT_STATEMENT_CACHE_CAPACITY, HOT_STATEMENTS, in_hot_statement_census};

    #[test]
    fn census_matches_formatted_and_lock_suffixed_sql_only() {
        let statement = HOT_STATEMENTS[0];
        assert!(in_hot_statement_census(statement));
        assert!(in_hot_statement_census(&format!("{statement} FOR UPDATE")));
        assert!(!in_hot_statement_census(
            "DELETE FROM requests WHERE id = ?1"
        ));
    }

    #[test]
    fn facade_execute_and_query_match_sqlite() {
        use crate::db::sql;
        use tokio_rusqlite::rusqlite;

        let mut connection = rusqlite::Connection::open_in_memory().expect("memory database");
        connection
            .execute_batch("CREATE TABLE sample(value TEXT NOT NULL)")
            .expect("table");
        {
            let sql_connection = sql::Connection::sqlite(&mut connection);
            sql_connection
                .execute(
                    "INSERT INTO sample(value) VALUES (?1)",
                    sql::params!["direct"],
                )
                .expect("direct insert");
            sql_connection
                .execute(
                    "INSERT INTO sample(value) VALUES (?1)",
                    sql::params!["cached"],
                )
                .expect("second insert");
            let mut statement = sql_connection
                .prepare("SELECT value FROM sample ORDER BY rowid")
                .expect("select");
            let values = statement
                .query_map(sql::params![], |row| row.get::<_, String>(0))
                .expect("rows")
                .collect::<Result<Vec<_>, _>>()
                .expect("values");
            assert_eq!(values, ["direct", "cached"]);
        }
    }

    #[test]
    fn hot_statement_census_fits_the_cache() {
        let unique: BTreeSet<&str> = HOT_STATEMENTS.iter().copied().collect();
        assert_eq!(
            unique.len(),
            HOT_STATEMENTS.len(),
            "hot statement census contains a duplicate"
        );
        assert!(
            unique.len() <= HOT_STATEMENT_CACHE_CAPACITY,
            "hot statement census ({}) exceeds cache capacity {}",
            unique.len(),
            HOT_STATEMENT_CACHE_CAPACITY
        );
    }
}
