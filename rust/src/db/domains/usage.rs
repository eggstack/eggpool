//! Typed usage-window and dashboard summary reads.
use crate::db::sql;

use std::collections::BTreeMap;

use crate::db::sql::params;

use crate::db::contract::{
    ConcurrencyRequirement, OperationKind, OperationSpec, UtcTimestamp, UtcWindow,
};
use crate::db::types::{DashboardSummary, UsageSummary};
use crate::db::{Database, DatabaseError};
use crate::public_latency::LATENCY_BUCKET_COUNT;

fn database_utc_now(connection: &sql::Connection<'_>) -> Result<UtcTimestamp, sql::Error> {
    connection
        .query_row("SELECT unixepoch('now')", sql::params![], |row| {
            row.get::<_, i64>(0)
        })
        .map(UtcTimestamp::from_unix_seconds)
}

fn utc_window_ending_at(end: UtcTimestamp, span_seconds: u64) -> UtcWindow {
    let end = UtcTimestamp::from_unix_seconds(end.unix_seconds());
    let span_seconds = i64::try_from(span_seconds.max(1)).unwrap_or(i64::MAX);
    let start = UtcTimestamp::from_unix_seconds(end.unix_seconds().saturating_sub(span_seconds));
    UtcWindow::new(start, end).expect("a positive UTC span creates a non-empty window")
}

fn utc_window_bounds(window: UtcWindow) -> (i64, i64) {
    (window.start().unix_seconds(), window.end().unix_seconds())
}

fn dashboard_period_seconds(period: &str) -> u64 {
    match period {
        "1h" => 60 * 60,
        "7d" => 7 * 24 * 60 * 60,
        "30d" => 30 * 24 * 60 * 60,
        _ => 24 * 60 * 60,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageOperation {
    ReadUsageWindows,
    ReadPublicStats,
    ReadPublicPeriod,
    ReadSummary,
    ReadDashboardSummary,
    ReadBasicDashboardSummary,
}

impl UsageOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadUsageWindows,
        Self::ReadPublicStats,
        Self::ReadPublicPeriod,
        Self::ReadSummary,
        Self::ReadDashboardSummary,
        Self::ReadBasicDashboardSummary,
    ];
}

pub const fn usage_operation_spec(operation: UsageOperation) -> OperationSpec {
    OperationSpec {
        name: match operation {
            UsageOperation::ReadUsageWindows => "usage.read_usage_windows",
            UsageOperation::ReadPublicStats => "usage.read_public_stats",
            UsageOperation::ReadPublicPeriod => "usage.read_public_period",
            UsageOperation::ReadSummary => "usage.read_summary",
            UsageOperation::ReadDashboardSummary => "usage.read_dashboard_summary",
            UsageOperation::ReadBasicDashboardSummary => "usage.read_basic_dashboard_summary",
        },
        kind: OperationKind::Read,
        concurrency: ConcurrencyRequirement::SnapshotRead,
    }
}

#[derive(Debug, Clone)]
pub struct UsageRollupRepository {
    database: Database,
}

/// One account's persisted 5h/7d/30d usage values for routing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageWindowSnapshot {
    pub cost_5h: i64,
    pub cost_7d: i64,
    pub cost_30d: i64,
    pub request_count_5h: i64,
    pub request_count_7d: i64,
    pub request_count_30d: i64,
    pub token_count_5h: i64,
    pub token_count_7d: i64,
    pub token_count_30d: i64,
}

/// Read-only usage window aggregation used by quota hydration.
#[derive(Debug, Clone)]
pub struct UsageWindowRepository {
    database: Database,
}

impl UsageWindowRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }
    /// Fetch every account's three horizons in one bounded SQL read.
    pub async fn get_all_usage_windows(
        &self,
        now_iso: &str,
    ) -> Result<BTreeMap<i64, UsageWindowSnapshot>, DatabaseError> {
        let now_iso = now_iso.to_owned();
        self.database
            .sql_call(move |connection| {
                let Some(now_seconds) =
                    connection.query_row("SELECT unixepoch(?1)", [&now_iso], |row| {
                        row.get::<_, Option<i64>>(0)
                    })?
                else {
                    return Ok(BTreeMap::new());
                };
                query_usage_windows(connection, now_seconds)
            })
            .await
    }

    /// Fetch the same aggregation at the database's own wall clock.
    ///
    /// Bounded visibility refresh uses database time for the window
    /// boundaries so two nodes never disagree about which requests fall
    /// inside a horizon because their process clocks differ.
    pub async fn get_all_usage_windows_now(
        &self,
    ) -> Result<BTreeMap<i64, UsageWindowSnapshot>, DatabaseError> {
        self.database
            .sql_call(move |connection| {
                let now = database_utc_now(connection)?;
                query_usage_windows(connection, now.unix_seconds())
            })
            .await
    }
}

fn query_usage_windows(
    connection: &mut sql::Connection<'_>,
    now_seconds: i64,
) -> Result<BTreeMap<i64, UsageWindowSnapshot>, sql::Error> {
    let now = UtcTimestamp::from_unix_seconds(now_seconds);
    let five_hour_start = utc_window_ending_at(now, 5 * 60 * 60)
        .start()
        .unix_seconds();
    let seven_day_start = utc_window_ending_at(now, 7 * 24 * 60 * 60)
        .start()
        .unix_seconds();
    let thirty_day_start = utc_window_ending_at(now, 30 * 24 * 60 * 60)
        .start()
        .unix_seconds();
    let mut statement = connection.prepare(r#"
        SELECT account_id,
         COALESCE(SUM(CASE WHEN started_at >= datetime(?1, 'unixepoch') THEN CAST(cost_microdollars AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?2, 'unixepoch') THEN CAST(cost_microdollars AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CAST(cost_microdollars AS DOUBLE PRECISION)), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?3, 'unixepoch') THEN 1 ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?4, 'unixepoch') THEN 1 ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?5, 'unixepoch') THEN 1 ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?6, 'unixepoch') THEN CAST(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0) AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?7, 'unixepoch') THEN CAST(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0) AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CAST(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0) AS DOUBLE PRECISION)), 0)
         FROM requests
         WHERE status != 'pending'
           AND started_at >= datetime(?8, 'unixepoch')
         GROUP BY account_id
    "#)?;
    let rows = statement.query_map(
        params![
            five_hour_start,
            seven_day_start,
            five_hour_start,
            seven_day_start,
            thirty_day_start,
            five_hour_start,
            seven_day_start,
            thirty_day_start,
        ],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                UsageWindowSnapshot {
                    cost_5h: clamp_sqlite_aggregate(row.get::<_, f64>(1)?),
                    cost_7d: clamp_sqlite_aggregate(row.get::<_, f64>(2)?),
                    cost_30d: clamp_sqlite_aggregate(row.get::<_, f64>(3)?),
                    request_count_5h: clamp_sqlite_aggregate(row.get::<_, f64>(4)?),
                    request_count_7d: clamp_sqlite_aggregate(row.get::<_, f64>(5)?),
                    request_count_30d: clamp_sqlite_aggregate(row.get::<_, f64>(6)?),
                    token_count_5h: clamp_sqlite_aggregate(row.get::<_, f64>(7)?),
                    token_count_7d: clamp_sqlite_aggregate(row.get::<_, f64>(8)?),
                    token_count_30d: clamp_sqlite_aggregate(row.get::<_, f64>(9)?),
                },
            ))
        },
    )?;
    rows.collect()
}

/// Fetch one account's three horizons at a database-time snapshot.
///
/// `now_seconds` is supplied by the caller's database clock so a shared
/// quota reservation check and its usage read agree on the window boundary.
pub(crate) fn query_account_usage_windows(
    connection: &mut sql::Connection<'_>,
    account_id: i64,
    now_seconds: i64,
) -> Result<UsageWindowSnapshot, sql::Error> {
    let now = UtcTimestamp::from_unix_seconds(now_seconds);
    let five_hour_start = utc_window_ending_at(now, 5 * 60 * 60)
        .start()
        .unix_seconds();
    let seven_day_start = utc_window_ending_at(now, 7 * 24 * 60 * 60)
        .start()
        .unix_seconds();
    let thirty_day_start = utc_window_ending_at(now, 30 * 24 * 60 * 60)
        .start()
        .unix_seconds();
    connection.query_row(
        r#"SELECT
         COALESCE(SUM(CASE WHEN started_at >= datetime(?1, 'unixepoch') THEN CAST(cost_microdollars AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?2, 'unixepoch') THEN CAST(cost_microdollars AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CAST(cost_microdollars AS DOUBLE PRECISION)), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?3, 'unixepoch') THEN 1 ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?4, 'unixepoch') THEN 1 ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?5, 'unixepoch') THEN 1 ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?6, 'unixepoch') THEN CAST(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0) AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CASE WHEN started_at >= datetime(?7, 'unixepoch') THEN CAST(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0) AS DOUBLE PRECISION) ELSE 0 END), 0),
         COALESCE(SUM(CAST(COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) + COALESCE(cache_write_tokens, 0) AS DOUBLE PRECISION)), 0)
         FROM requests
         WHERE account_id = ?9
           AND status != 'pending'
           AND started_at >= datetime(?8, 'unixepoch')"#,
        params![
            five_hour_start, seven_day_start, five_hour_start, seven_day_start,
            thirty_day_start, five_hour_start, seven_day_start, thirty_day_start,
            account_id,
        ],
        |row| {
            Ok(UsageWindowSnapshot {
                cost_5h: clamp_sqlite_aggregate(row.get::<_, f64>(0)?),
                cost_7d: clamp_sqlite_aggregate(row.get::<_, f64>(1)?),
                cost_30d: clamp_sqlite_aggregate(row.get::<_, f64>(2)?),
                request_count_5h: clamp_sqlite_aggregate(row.get::<_, f64>(3)?),
                request_count_7d: clamp_sqlite_aggregate(row.get::<_, f64>(4)?),
                request_count_30d: clamp_sqlite_aggregate(row.get::<_, f64>(5)?),
                token_count_5h: clamp_sqlite_aggregate(row.get::<_, f64>(6)?),
                token_count_7d: clamp_sqlite_aggregate(row.get::<_, f64>(7)?),
                token_count_30d: clamp_sqlite_aggregate(row.get::<_, f64>(8)?),
            })
        },
    )
}

fn clamp_sqlite_aggregate(value: f64) -> i64 {
    if !value.is_finite() || value <= 0.0 {
        0
    } else {
        value.min(i64::MAX as f64) as i64
    }
}

/// The public 24-hour totals query. Keep its selected columns disclosure-safe.
pub(crate) const PUBLIC_STATS_TOTALS_SQL: &str = r#"
WITH ttft_ranked AS (
  SELECT first_byte_ms,
    ROW_NUMBER() OVER (ORDER BY first_byte_ms) AS rn,
    COUNT(*) OVER () AS n
  FROM requests
  WHERE streamed = 1 AND first_byte_ms IS NOT NULL
    AND started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
), ttft_summary AS (
  SELECT
    COALESCE(AVG(CASE WHEN rn IN ((n + 1) / 2, (n + 2) / 2) THEN first_byte_ms END), 0.0) AS p50_ttft_ms,
    COALESCE(MAX(CASE WHEN rn = (99 * n + 99) / 100 THEN first_byte_ms END), 0.0) AS p99_ttft_ms
  FROM ttft_ranked
)
SELECT datetime(?2, 'unixepoch'),
  COUNT(*),
  COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(CASE WHEN status = 'error' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0),
  COALESCE(AVG(upstream_latency_ms), 0.0),
  COALESCE(ttft_summary.p50_ttft_ms, 0.0),
  COALESCE(ttft_summary.p99_ttft_ms, 0.0),
  CASE
    WHEN COALESCE(SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END), 0) > 0
    THEN CAST(SUM(CASE WHEN status != 'pending' THEN COALESCE(output_tokens, 0) ELSE 0 END) AS DOUBLE PRECISION) * 1000.0
      / SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END)
    ELSE 0.0
  END,
  COUNT(DISTINCT CASE WHEN model_id != '__deprecated__' THEN model_id END)
FROM requests CROSS JOIN ttft_summary
WHERE started_at >= datetime(?1, 'unixepoch')
  AND started_at < datetime(?2, 'unixepoch')
"#;

/// The public per-model query groups and partitions by model ID alone.
pub(crate) const PUBLIC_STATS_MODELS_SQL: &str = r#"
WITH model_ttft_ranked AS (
  SELECT model_id, first_byte_ms,
    ROW_NUMBER() OVER (PARTITION BY model_id ORDER BY first_byte_ms) AS rn,
    COUNT(*) OVER (PARTITION BY model_id) AS n
  FROM requests
  WHERE streamed = 1 AND first_byte_ms IS NOT NULL
    AND started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
), model_ttft AS (
  SELECT model_id,
    COALESCE(AVG(CASE WHEN rn IN ((n + 1) / 2, (n + 2) / 2) THEN first_byte_ms END), 0.0) AS p50_ttft_ms,
    COALESCE(MAX(CASE WHEN rn = (99 * n + 99) / 100 THEN first_byte_ms END), 0.0) AS p99_ttft_ms
  FROM model_ttft_ranked
  GROUP BY model_id
)
SELECT r.model_id, COUNT(*),
  COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),
  COALESCE(AVG(r.upstream_latency_ms), 0.0),
  COALESCE(model_ttft.p50_ttft_ms, 0.0),
  COALESCE(model_ttft.p99_ttft_ms, 0.0)
FROM requests AS r
LEFT JOIN model_ttft ON model_ttft.model_id = r.model_id
WHERE r.started_at >= datetime(?1, 'unixepoch')
  AND r.started_at < datetime(?2, 'unixepoch')
  AND r.model_id != '__deprecated__'
GROUP BY r.model_id
ORDER BY COUNT(*) DESC
LIMIT 25
"#;

/// The public hourly series query.
///
/// It aggregates the same fixed 24-hour window as the totals and the
/// per-model projection, so no request can widen the scan. The series is
/// bounded by the same busiest-model set the per-model projection publishes,
/// so the page cannot turn into a per-model row dump: at most 25 models over
/// 24 hours.
pub(crate) const PUBLIC_STATS_SERIES_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id
  FROM requests
  WHERE started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id
  ORDER BY COUNT(*) DESC
  LIMIT 25
)
SELECT strftime('%Y-%m-%d %H:00:00', r.started_at),
  r.model_id,
  COUNT(*),
  COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(r.input_tokens), 0),
  COALESCE(SUM(r.output_tokens), 0)
FROM requests AS r
JOIN top_models ON top_models.model_id = r.model_id
WHERE r.started_at >= datetime(?1, 'unixepoch')
  AND r.started_at < datetime(?2, 'unixepoch')
GROUP BY strftime('%Y-%m-%d %H:00:00', r.started_at), r.model_id
ORDER BY strftime('%Y-%m-%d %H:00:00', r.started_at), COUNT(*) DESC
"#;

/// The public week's totals, read from the aggregate store.
///
/// The rollup counters are additive, so a sum over every provider and account
/// is the safe direction: the week reveals less than any per-provider row.
pub(crate) const PUBLIC_WEEK_TOTALS_SQL: &str = r#"
SELECT datetime(?2, 'unixepoch'),
  COALESCE(SUM(request_count), 0),
  COALESCE(SUM(error_count), 0),
  COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0),
  COALESCE(SUM(cache_read_tokens), 0),
  COALESCE(SUM(cache_write_tokens), 0),
  CASE
    WHEN COALESCE(SUM(latency_ms_sum), 0) > 0
    THEN CAST(SUM(output_tokens) AS DOUBLE PRECISION) * 1000.0 / SUM(latency_ms_sum)
    ELSE 0.0
  END,
  COUNT(DISTINCT CASE WHEN model_id != '__deprecated__' THEN model_id END)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
"#;

/// The public per-model week query. It groups by model ID alone, so no
/// provider or account dimension can reach the page.
///
/// The cache counters and the latency sum it selects are the ones ADR-0024
/// already allows the week projection to carry, so a model can publish its
/// own cache share and its own mean latency without widening the
/// projection's allowlist.
pub(crate) const PUBLIC_WEEK_MODELS_SQL: &str = r#"
SELECT model_id,
  COALESCE(SUM(request_count), 0),
  COALESCE(SUM(error_count), 0),
  COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0),
  COALESCE(SUM(cache_read_tokens), 0),
  COALESCE(SUM(cache_write_tokens), 0),
  COALESCE(SUM(latency_ms_sum), 0)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
  AND model_id != '__deprecated__'
GROUP BY model_id
ORDER BY SUM(request_count) DESC
LIMIT 25
"#;

/// The public per-model query for the period before the published week.
///
/// It reads the same aggregate store over the seven-day window one period
/// earlier, and it is bounded by the same busiest-model set the published
/// rows carry, so the comparison a model is given is against a figure of the
/// same model in the same bounded set. The window is fixed: no request can
/// move it, and it accepts no parameter.
pub(crate) const PUBLIC_WEEK_PREVIOUS_MODELS_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id
  FROM usage_rollups
  WHERE bucket_start >= datetime(?1, 'unixepoch')
    AND bucket_start < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id
  ORDER BY SUM(request_count) DESC
  LIMIT 25
)
SELECT u.model_id,
  COALESCE(SUM(u.input_tokens), 0),
  COALESCE(SUM(u.output_tokens), 0)
FROM usage_rollups AS u
JOIN top_models ON top_models.model_id = u.model_id
WHERE u.bucket_start >= datetime(?3, 'unixepoch')
  AND u.bucket_start < datetime(?1, 'unixepoch')
GROUP BY u.model_id
"#;

/// The public daily series over the week.
///
/// A daily bucket is derived from `bucket_start` with `strftime('%Y-%m-%d', ...)`, so the
/// writer's bucket size is never assumed. The series is bounded by the same
/// busiest-model set the per-model rows publish.
pub(crate) const PUBLIC_WEEK_SERIES_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id
  FROM usage_rollups
  WHERE bucket_start >= datetime(?1, 'unixepoch')
    AND bucket_start < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id
  ORDER BY SUM(request_count) DESC
  LIMIT 25
)
SELECT strftime('%Y-%m-%d', u.bucket_start), u.model_id,
  COALESCE(SUM(u.request_count), 0),
  COALESCE(SUM(u.error_count), 0),
  COALESCE(SUM(u.input_tokens), 0),
  COALESCE(SUM(u.output_tokens), 0)
FROM usage_rollups AS u
JOIN top_models ON top_models.model_id = u.model_id
WHERE u.bucket_start >= datetime(?1, 'unixepoch')
  AND u.bucket_start < datetime(?2, 'unixepoch')
GROUP BY strftime('%Y-%m-%d', u.bucket_start), u.model_id
ORDER BY strftime('%Y-%m-%d', u.bucket_start), SUM(u.request_count) DESC
"#;
/// The public month's totals, read from the aggregate store.
///
/// The month is the published week over a longer fixed span, so the same
/// counters are summed over thirty days. The window is fixed: no request
/// can move it, and it accepts no parameter.
pub(crate) const PUBLIC_MONTH_TOTALS_SQL: &str = r#"
SELECT datetime(?2, 'unixepoch'),
  COALESCE(SUM(request_count), 0),
  COALESCE(SUM(error_count), 0),
  COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0),
  COALESCE(SUM(cache_read_tokens), 0),
  COALESCE(SUM(cache_write_tokens), 0),
  CASE
    WHEN COALESCE(SUM(latency_ms_sum), 0) > 0
    THEN CAST(SUM(output_tokens) AS DOUBLE PRECISION) * 1000.0 / SUM(latency_ms_sum)
    ELSE 0.0
  END,
  COUNT(DISTINCT CASE WHEN model_id != '__deprecated__' THEN model_id END)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
"#;

/// The public per-model month query. It groups by model ID alone, so no
/// provider or account dimension can reach the page.
///
/// The counters it selects are the ones the week projection already
/// selects, over a longer fixed span, so the month publishes each model's
/// own figures without widening the projection's allowlist.
pub(crate) const PUBLIC_MONTH_MODELS_SQL: &str = r#"
SELECT model_id,
  COALESCE(SUM(request_count), 0),
  COALESCE(SUM(error_count), 0),
  COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0),
  COALESCE(SUM(cache_read_tokens), 0),
  COALESCE(SUM(cache_write_tokens), 0),
  COALESCE(SUM(latency_ms_sum), 0)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
  AND model_id != '__deprecated__'
GROUP BY model_id
ORDER BY SUM(request_count) DESC
LIMIT 25
"#;

/// The public daily series over the month.
///
/// A daily bucket is derived from `bucket_start` with `strftime('%Y-%m-%d', ...)`, so the
/// writer's bucket size is never assumed. The series is bounded by the same
/// busiest-model set the per-model rows publish.
pub(crate) const PUBLIC_MONTH_SERIES_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id
  FROM usage_rollups
  WHERE bucket_start >= datetime(?1, 'unixepoch')
    AND bucket_start < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id
  ORDER BY SUM(request_count) DESC
  LIMIT 25
)
SELECT strftime('%Y-%m-%d', u.bucket_start), u.model_id,
  COALESCE(SUM(u.request_count), 0),
  COALESCE(SUM(u.error_count), 0),
  COALESCE(SUM(u.input_tokens), 0),
  COALESCE(SUM(u.output_tokens), 0)
FROM usage_rollups AS u
JOIN top_models ON top_models.model_id = u.model_id
WHERE u.bucket_start >= datetime(?1, 'unixepoch')
  AND u.bucket_start < datetime(?2, 'unixepoch')
GROUP BY strftime('%Y-%m-%d', u.bucket_start), u.model_id
ORDER BY strftime('%Y-%m-%d', u.bucket_start), SUM(u.request_count) DESC
"#;

/// Public period query over requests. The modifier is always bound after typed parsing.
pub(crate) const PUBLIC_PERIOD_REQUEST_TOTALS_SQL: &str = r#"
WITH ttft_ranked AS (
  SELECT first_byte_ms,
    ROW_NUMBER() OVER (ORDER BY first_byte_ms) AS rn,
    COUNT(*) OVER () AS n
  FROM requests
  WHERE streamed = 1 AND first_byte_ms IS NOT NULL
    AND started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
), ttft_summary AS (
  SELECT
    COALESCE(AVG(CASE WHEN rn IN ((n + 1) / 2, (n + 2) / 2) THEN first_byte_ms END), 0.0) AS p50_ttft_ms,
    COALESCE(MAX(CASE WHEN rn = (99 * n + 99) / 100 THEN first_byte_ms END), 0.0) AS p99_ttft_ms
  FROM ttft_ranked
)
SELECT datetime(?2, 'unixepoch'), COUNT(*),
  COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(CASE WHEN status = 'error' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0),
  COALESCE(SUM(cache_read_tokens), 0),
  COALESCE(SUM(cache_write_tokens), 0),
  COALESCE(AVG(upstream_latency_ms), 0.0),
  COALESCE(ttft_summary.p50_ttft_ms, 0.0),
  COALESCE(ttft_summary.p99_ttft_ms, 0.0),
  CASE
    WHEN COALESCE(SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END), 0) > 0
    THEN CAST(SUM(CASE WHEN status != 'pending' THEN COALESCE(output_tokens, 0) ELSE 0 END) AS DOUBLE PRECISION) * 1000.0
      / SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END)
    ELSE 0.0
  END,
  COUNT(DISTINCT CASE WHEN model_id != '__deprecated__' THEN model_id END)
FROM requests CROSS JOIN ttft_summary
WHERE started_at >= datetime(?1, 'unixepoch')
  AND started_at < datetime(?2, 'unixepoch')
"#;

/// Busiest 25 models in a request-backed selected period, grouped by model alone.
pub(crate) const PUBLIC_PERIOD_REQUEST_MODELS_SQL: &str = r#"
WITH model_ttft_ranked AS (
  SELECT model_id, first_byte_ms,
    ROW_NUMBER() OVER (PARTITION BY model_id ORDER BY first_byte_ms) AS rn,
    COUNT(*) OVER (PARTITION BY model_id) AS n
  FROM requests
  WHERE streamed = 1 AND first_byte_ms IS NOT NULL
    AND started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
), model_ttft AS (
  SELECT model_id,
    COALESCE(AVG(CASE WHEN rn IN ((n + 1) / 2, (n + 2) / 2) THEN first_byte_ms END), 0.0) AS p50_ttft_ms,
    COALESCE(MAX(CASE WHEN rn = (99 * n + 99) / 100 THEN first_byte_ms END), 0.0) AS p99_ttft_ms
  FROM model_ttft_ranked
  GROUP BY model_id
)
SELECT r.model_id, COUNT(*),
  COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(r.input_tokens), 0), COALESCE(SUM(r.output_tokens), 0),
  COALESCE(SUM(r.cache_read_tokens), 0), COALESCE(SUM(r.cache_write_tokens), 0),
  COALESCE(AVG(r.upstream_latency_ms), 0.0),
  COALESCE(model_ttft.p50_ttft_ms, 0.0), COALESCE(model_ttft.p99_ttft_ms, 0.0)
FROM requests AS r
LEFT JOIN model_ttft ON model_ttft.model_id = r.model_id
WHERE r.started_at >= datetime(?1, 'unixepoch')
  AND r.started_at < datetime(?2, 'unixepoch')
  AND r.model_id != '__deprecated__'
GROUP BY r.model_id
ORDER BY COUNT(*) DESC
LIMIT 25
"#;

/// Hourly request-backed series for the same selected window and busiest models.
pub(crate) const PUBLIC_PERIOD_REQUEST_SERIES_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id FROM requests
  WHERE started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id ORDER BY COUNT(*) DESC LIMIT 25
)
SELECT strftime('%Y-%m-%d %H:00:00', r.started_at), r.model_id, COUNT(*),
  COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),
  COALESCE(SUM(r.input_tokens), 0), COALESCE(SUM(r.output_tokens), 0)
FROM requests AS r JOIN top_models ON top_models.model_id = r.model_id
WHERE r.started_at >= datetime(?1, 'unixepoch')
  AND r.started_at < datetime(?2, 'unixepoch')
GROUP BY strftime('%Y-%m-%d %H:00:00', r.started_at), r.model_id
ORDER BY strftime('%Y-%m-%d %H:00:00', r.started_at), COUNT(*) DESC
"#;

/// Public period totals over the aggregate store, with no provider dimension.
pub(crate) const PUBLIC_PERIOD_ROLLUP_TOTALS_SQL: &str = r#"
SELECT datetime(?2, 'unixepoch'), COALESCE(SUM(request_count), 0),
  COALESCE(SUM(request_count), 0) - COALESCE(SUM(error_count), 0),
  COALESCE(SUM(error_count), 0), COALESCE(SUM(input_tokens), 0),
  COALESCE(SUM(output_tokens), 0), COALESCE(SUM(cache_read_tokens), 0),
  COALESCE(SUM(cache_write_tokens), 0),
  CASE WHEN COALESCE(SUM(request_count), 0) > 0
    THEN CAST(SUM(latency_ms_sum) AS DOUBLE PRECISION) / SUM(request_count) ELSE 0.0 END,
  0.0, 0.0,
  CASE WHEN COALESCE(SUM(latency_ms_sum), 0) > 0
    THEN CAST(SUM(output_tokens) AS DOUBLE PRECISION) * 1000.0 / SUM(latency_ms_sum) ELSE 0.0 END,
  COUNT(DISTINCT CASE WHEN model_id != '__deprecated__' THEN model_id END)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
"#;

/// Busiest 25 rollup models in a selected period, grouped by model alone.
pub(crate) const PUBLIC_PERIOD_ROLLUP_MODELS_SQL: &str = r#"
SELECT model_id, COALESCE(SUM(request_count), 0), COALESCE(SUM(error_count), 0),
  COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0),
  COALESCE(SUM(cache_read_tokens), 0), COALESCE(SUM(cache_write_tokens), 0),
  CASE WHEN COALESCE(SUM(request_count), 0) > 0
    THEN CAST(SUM(latency_ms_sum) AS DOUBLE PRECISION) / SUM(request_count) ELSE 0.0 END,
  0.0, 0.0
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
  AND model_id != '__deprecated__'
GROUP BY model_id ORDER BY SUM(request_count) DESC LIMIT 25
"#;

/// The per-model tokens in the window one period before the selected one.
///
/// It reads the same aggregate store over the window of the same length
/// immediately before the published one, and it is bounded by the same
/// busiest-model set the published rows carry, so the comparison a model is
/// given is against a figure of the same model in the same bounded set. The
/// window is fixed by the selected period and accepts no request parameter.
pub(crate) const PUBLIC_PERIOD_ROLLUP_PREVIOUS_MODELS_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id
  FROM usage_rollups
  WHERE bucket_start >= datetime(?1, 'unixepoch')
    AND bucket_start < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id
  ORDER BY SUM(request_count) DESC
  LIMIT 25
)
SELECT u.model_id,
  COALESCE(SUM(u.input_tokens), 0),
  COALESCE(SUM(u.output_tokens), 0)
FROM usage_rollups AS u
JOIN top_models ON top_models.model_id = u.model_id
WHERE u.bucket_start >= datetime(?3, 'unixepoch')
  AND u.bucket_start < datetime(?1, 'unixepoch')
GROUP BY u.model_id
"#;

/// The per-model tokens in the window one period before the selected one,
/// read from the request log.
///
/// It answers the same comparison as the aggregate variant, over the same
/// bounded model set, and it never reaches a provider, an account, a
/// member, or a cost column.
pub(crate) const PUBLIC_PERIOD_REQUEST_PREVIOUS_MODELS_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id FROM requests
  WHERE started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id ORDER BY COUNT(*) DESC LIMIT 25
)
SELECT r.model_id,
  COALESCE(SUM(r.input_tokens), 0),
  COALESCE(SUM(r.output_tokens), 0)
FROM requests AS r JOIN top_models ON top_models.model_id = r.model_id
WHERE r.started_at >= datetime(?3, 'unixepoch')
  AND r.started_at < datetime(?1, 'unixepoch')
GROUP BY r.model_id
"#;

/// Daily rollup series for the selected period and busiest models.
pub(crate) const PUBLIC_PERIOD_ROLLUP_SERIES_SQL: &str = r#"
WITH top_models AS (
  SELECT model_id FROM usage_rollups
  WHERE bucket_start >= datetime(?1, 'unixepoch')
    AND bucket_start < datetime(?2, 'unixepoch')
    AND model_id != '__deprecated__'
  GROUP BY model_id ORDER BY SUM(request_count) DESC LIMIT 25
)
SELECT strftime('%Y-%m-%d', u.bucket_start), u.model_id, COALESCE(SUM(u.request_count), 0),
  COALESCE(SUM(u.error_count), 0), COALESCE(SUM(u.input_tokens), 0),
  COALESCE(SUM(u.output_tokens), 0)
FROM usage_rollups AS u JOIN top_models ON top_models.model_id = u.model_id
WHERE u.bucket_start >= datetime(?1, 'unixepoch')
  AND u.bucket_start < datetime(?2, 'unixepoch')
GROUP BY strftime('%Y-%m-%d', u.bucket_start), u.model_id
ORDER BY strftime('%Y-%m-%d', u.bucket_start), SUM(u.request_count) DESC
"#;

/// The sole public query selecting provider_id; results are aggregate shares only.
pub(crate) const PUBLIC_PERIOD_PROVIDER_SHARES_SQL: &str = r#"
SELECT COALESCE(provider_id, 'Unknown provider'), COALESCE(SUM(request_count), 0)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
GROUP BY provider_id ORDER BY SUM(request_count) DESC
"#;

/// Internal model counts for projection through the injected author map.
pub(crate) const PUBLIC_PERIOD_REQUEST_AUTHOR_COUNTS_SQL: &str = r#"
SELECT model_id, COUNT(*) FROM requests
WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')
GROUP BY model_id
"#;

/// Internal model counts for projection through the injected author map.
pub(crate) const PUBLIC_PERIOD_ROLLUP_AUTHOR_COUNTS_SQL: &str = r#"
SELECT model_id, COALESCE(SUM(request_count), 0) FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch') AND bucket_start < datetime(?2, 'unixepoch')
GROUP BY model_id
"#;

/// Geography query; no raw address is read or returned.
pub(crate) const PUBLIC_PERIOD_GEOGRAPHY_SQL: &str = r#"
SELECT COALESCE(client_country, 'Unknown country'), COUNT(*)
FROM requests
WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')
GROUP BY client_country ORDER BY COUNT(*) DESC
"#;

/// Fixed request-backed unique-member count; NULL shared-key identities are excluded.
pub(crate) const PUBLIC_STATS_MEMBER_COUNT_SQL: &str = r#"
SELECT COUNT(DISTINCT user_id) FROM requests
WHERE started_at >= datetime(?1, 'unixepoch')
  AND started_at < datetime(?2, 'unixepoch')
"#;

/// Fixed thirty-day request-backed cohort retention, returning aggregate counts only.
pub(crate) const PUBLIC_STATS_WEEKLY_RETENTION_SQL: &str = r#"
WITH members AS (
  SELECT user_id, MIN(started_at) AS first_started_at, COUNT(*) AS request_count
  FROM requests
  WHERE user_id IS NOT NULL
    AND started_at >= datetime(?1, 'unixepoch')
    AND started_at < datetime(?2, 'unixepoch')
  GROUP BY user_id
), cohort AS (
  SELECT request_count FROM members
  WHERE first_started_at >= datetime(?1, 'unixepoch')
    AND first_started_at < datetime(?3, 'unixepoch')
)
SELECT COUNT(*), COALESCE(SUM(CASE WHEN request_count > 1 THEN 1 ELSE 0 END), 0)
FROM cohort
"#;

/// The fixed thirty-day histogram projection; never scans the request log.
pub(crate) const PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL: &str = r#"
SELECT COALESCE(SUM(first_byte_ms_bucket_0), 0),
  COALESCE(SUM(first_byte_ms_bucket_1), 0),
  COALESCE(SUM(first_byte_ms_bucket_2), 0),
  COALESCE(SUM(first_byte_ms_bucket_3), 0),
  COALESCE(SUM(first_byte_ms_bucket_4), 0),
  COALESCE(SUM(first_byte_ms_bucket_5), 0),
  COALESCE(SUM(first_byte_ms_bucket_6), 0),
  COALESCE(SUM(first_byte_ms_bucket_7), 0),
  COALESCE(SUM(first_byte_ms_bucket_8), 0),
  COALESCE(SUM(first_byte_ms_bucket_9), 0),
  COALESCE(SUM(first_byte_ms_bucket_10), 0)
FROM usage_rollups
WHERE bucket_start >= datetime(?1, 'unixepoch')
  AND bucket_start < datetime(?2, 'unixepoch')
"#;

#[derive(Debug)]
struct PublicStatsTotalsRow {
    generated_at: String,
    requests: i64,
    successes: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    avg_latency_ms: f64,
    p50_ttft_ms: f64,
    p99_ttft_ms: f64,
    tokens_per_second: f64,
    distinct_models: i64,
}

#[derive(Debug)]
struct PublicStatsSeriesRow {
    hour: String,
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
}

#[derive(Debug)]
struct PublicWeekTotalsRow {
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    tokens_per_second: f64,
    distinct_models: i64,
}

#[derive(Debug)]
struct PublicWeekModelRow {
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    latency_ms_sum: i64,
}

#[derive(Debug)]
struct PublicWeekPreviousModelRow {
    model_id: String,
    input_tokens: i64,
    output_tokens: i64,
}

#[derive(Debug)]
struct PublicWeekDayRow {
    day: String,
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
}

#[derive(Debug)]
struct PublicMonthTotalsRow {
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    tokens_per_second: f64,
    distinct_models: i64,
}

#[derive(Debug)]
struct PublicMonthModelRow {
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    latency_ms_sum: i64,
}

#[derive(Debug)]
struct PublicMonthDayRow {
    day: String,
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
}

#[derive(Debug)]
struct PublicStatsModelRow {
    model_id: String,
    requests: i64,
    errors: i64,
    avg_latency_ms: f64,
    p50_ttft_ms: f64,
    p99_ttft_ms: f64,
}

#[derive(Debug)]
struct PublicPeriodTotalsRow {
    generated_at: String,
    requests: i64,
    successes: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    avg_latency_ms: f64,
    p50_ttft_ms: f64,
    p99_ttft_ms: f64,
    tokens_per_second: f64,
    distinct_models: i64,
}

#[derive(Debug)]
struct PublicPeriodModelRow {
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
    cache_read_tokens: i64,
    cache_write_tokens: i64,
    avg_latency_ms: f64,
    p50_ttft_ms: f64,
    p99_ttft_ms: f64,
}

#[derive(Debug)]
struct PublicPeriodSeriesRow {
    bucket: String,
    model_id: String,
    requests: i64,
    errors: i64,
    input_tokens: i64,
    output_tokens: i64,
}

impl UsageRollupRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    /// Read the disclosure-safe aggregate for the fixed trailing 24 hours.
    pub async fn public_stats(&self) -> Result<crate::public_stats::PublicStats, DatabaseError> {
        self.database
            .sql_call(move |connection| {
                let now = database_utc_now(connection)?;
                let day_window =
                    utc_window_ending_at(now, crate::public_stats::PUBLIC_STATS_WINDOW_SECONDS);
                let week_window =
                    utc_window_ending_at(now, crate::public_stats::PUBLIC_WEEK_WINDOW_SECONDS);
                let previous_week_window = utc_window_ending_at(
                    week_window.start(),
                    crate::public_stats::PUBLIC_WEEK_WINDOW_SECONDS,
                );
                let month_window =
                    utc_window_ending_at(now, crate::public_stats::PUBLIC_MONTH_WINDOW_SECONDS);
                let (day_start, day_end) = utc_window_bounds(day_window);
                let (week_start, week_end) = utc_window_bounds(week_window);
                let (previous_week_start, _) = utc_window_bounds(previous_week_window);
                let (month_start, month_end) = utc_window_bounds(month_window);

                let totals = connection.query_row(
                    PUBLIC_STATS_TOTALS_SQL,
                    params![day_start, day_end],
                    |row| {
                        Ok(PublicStatsTotalsRow {
                            generated_at: row.get(0)?,
                            requests: row.get(1)?,
                            successes: row.get(2)?,
                            errors: row.get(3)?,
                            input_tokens: row.get(4)?,
                            output_tokens: row.get(5)?,
                            avg_latency_ms: row.get(6)?,
                            p50_ttft_ms: row.get(7)?,
                            p99_ttft_ms: row.get(8)?,
                            tokens_per_second: row.get(9)?,
                            distinct_models: row.get(10)?,
                        })
                    },
                )?;
                let mut statement = connection.prepare(PUBLIC_STATS_MODELS_SQL)?;
                let model_rows = statement
                    .query_map(params![day_start, day_end], |row| {
                        Ok(PublicStatsModelRow {
                            model_id: row.get(0)?,
                            requests: row.get(1)?,
                            errors: row.get(2)?,
                            avg_latency_ms: row.get(3)?,
                            p50_ttft_ms: row.get(4)?,
                            p99_ttft_ms: row.get(5)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut series_statement = connection.prepare(PUBLIC_STATS_SERIES_SQL)?;
                let series = series_statement
                    .query_map(params![day_start, day_end], |row| {
                        Ok(PublicStatsSeriesRow {
                            hour: row.get(0)?,
                            model_id: row.get(1)?,
                            requests: row.get(2)?,
                            errors: row.get(3)?,
                            input_tokens: row.get(4)?,
                            output_tokens: row.get(5)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let week_totals = connection.query_row(
                    PUBLIC_WEEK_TOTALS_SQL,
                    params![week_start, week_end],
                    |row| {
                        Ok(PublicWeekTotalsRow {
                            requests: row.get(1)?,
                            errors: row.get(2)?,
                            input_tokens: row.get(3)?,
                            output_tokens: row.get(4)?,
                            cache_read_tokens: row.get(5)?,
                            cache_write_tokens: row.get(6)?,
                            tokens_per_second: row.get(7)?,
                            distinct_models: row.get(8)?,
                        })
                    },
                )?;
                let mut week_model_statement = connection.prepare(PUBLIC_WEEK_MODELS_SQL)?;
                let week_models = week_model_statement
                    .query_map(params![week_start, week_end], |row| {
                        Ok(PublicWeekModelRow {
                            model_id: row.get(0)?,
                            requests: row.get(1)?,
                            errors: row.get(2)?,
                            input_tokens: row.get(3)?,
                            output_tokens: row.get(4)?,
                            cache_read_tokens: row.get(5)?,
                            cache_write_tokens: row.get(6)?,
                            latency_ms_sum: row.get(7)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut week_previous_statement =
                    connection.prepare(PUBLIC_WEEK_PREVIOUS_MODELS_SQL)?;
                let week_previous = week_previous_statement
                    .query_map(params![week_start, week_end, previous_week_start], |row| {
                        Ok(PublicWeekPreviousModelRow {
                            model_id: row.get(0)?,
                            input_tokens: row.get(1)?,
                            output_tokens: row.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .map(|row| {
                        (
                            row.model_id,
                            row.input_tokens.saturating_add(row.output_tokens),
                        )
                    })
                    .collect::<std::collections::BTreeMap<String, i64>>();
                let mut week_series_statement = connection.prepare(PUBLIC_WEEK_SERIES_SQL)?;
                let week_series = week_series_statement
                    .query_map(params![week_start, week_end], |row| {
                        Ok(PublicWeekDayRow {
                            day: row.get(0)?,
                            model_id: row.get(1)?,
                            requests: row.get(2)?,
                            errors: row.get(3)?,
                            input_tokens: row.get(4)?,
                            output_tokens: row.get(5)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let month_totals = connection.query_row(
                    PUBLIC_MONTH_TOTALS_SQL,
                    params![month_start, month_end],
                    |row| {
                        Ok(PublicMonthTotalsRow {
                            requests: row.get(1)?,
                            errors: row.get(2)?,
                            input_tokens: row.get(3)?,
                            output_tokens: row.get(4)?,
                            cache_read_tokens: row.get(5)?,
                            cache_write_tokens: row.get(6)?,
                            tokens_per_second: row.get(7)?,
                            distinct_models: row.get(8)?,
                        })
                    },
                )?;
                let mut month_model_statement = connection.prepare(PUBLIC_MONTH_MODELS_SQL)?;
                let month_models = month_model_statement
                    .query_map(params![month_start, month_end], |row| {
                        Ok(PublicMonthModelRow {
                            model_id: row.get(0)?,
                            requests: row.get(1)?,
                            errors: row.get(2)?,
                            input_tokens: row.get(3)?,
                            output_tokens: row.get(4)?,
                            cache_read_tokens: row.get(5)?,
                            cache_write_tokens: row.get(6)?,
                            latency_ms_sum: row.get(7)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut month_series_statement = connection.prepare(PUBLIC_MONTH_SERIES_SQL)?;
                let month_series = month_series_statement
                    .query_map(params![month_start, month_end], |row| {
                        Ok(PublicMonthDayRow {
                            day: row.get(0)?,
                            model_id: row.get(1)?,
                            requests: row.get(2)?,
                            errors: row.get(3)?,
                            input_tokens: row.get(4)?,
                            output_tokens: row.get(5)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(crate::public_stats::PublicStats {
                    window_seconds: crate::public_stats::PUBLIC_STATS_WINDOW_SECONDS,
                    generated_at: totals.generated_at,
                    totals: crate::public_stats::PublicStatsTotals {
                        requests: totals.requests,
                        successes: totals.successes,
                        errors: totals.errors,
                        input_tokens: totals.input_tokens,
                        output_tokens: totals.output_tokens,
                        avg_latency_ms: totals.avg_latency_ms,
                        p50_ttft_ms: totals.p50_ttft_ms,
                        p99_ttft_ms: totals.p99_ttft_ms,
                        tokens_per_second: totals.tokens_per_second,
                        distinct_models: totals.distinct_models,
                    },
                    models: model_rows
                        .into_iter()
                        .map(|model| crate::public_stats::PublicModelStat {
                            model_id: model.model_id,
                            requests: model.requests,
                            errors: model.errors,
                            avg_latency_ms: model.avg_latency_ms,
                            p50_ttft_ms: model.p50_ttft_ms,
                            p99_ttft_ms: model.p99_ttft_ms,
                        })
                        .collect(),
                    series: series
                        .into_iter()
                        .map(|point| crate::public_stats::PublicSeriesPoint {
                            hour: point.hour,
                            model_id: point.model_id,
                            requests: point.requests,
                            errors: point.errors,
                            input_tokens: point.input_tokens,
                            output_tokens: point.output_tokens,
                        })
                        .collect(),
                    week: crate::public_stats::PublicWeek {
                        window_seconds: crate::public_stats::PUBLIC_WEEK_WINDOW_SECONDS,
                        totals: crate::public_stats::PublicWeekTotals {
                            requests: week_totals.requests,
                            errors: week_totals.errors,
                            input_tokens: week_totals.input_tokens,
                            output_tokens: week_totals.output_tokens,
                            cache_read_tokens: week_totals.cache_read_tokens,
                            cache_write_tokens: week_totals.cache_write_tokens,
                            tokens_per_second: week_totals.tokens_per_second,
                            distinct_models: week_totals.distinct_models,
                            cache_read_share_pct: crate::public_stats::cache_read_share_pct(
                                week_totals.cache_read_tokens,
                                week_totals.input_tokens,
                            ),
                        },
                        models: week_models
                            .into_iter()
                            .map(|model| {
                                // The model's recorded input and output are
                                // its published token total. Cache counters
                                // stay separate: newly stored input is
                                // uncached, while historical input retains
                                // its earlier convention.
                                let tokens = model.input_tokens.saturating_add(model.output_tokens);
                                let window_tokens = week_totals
                                    .input_tokens
                                    .saturating_add(week_totals.output_tokens);
                                // The preceding period is a fixed window
                                // beside the published one, read from the
                                // same store, so the change a model is
                                // given is against its own figure in that
                                // window and not against a window the
                                // visitor chose.
                                let previous_tokens = week_previous
                                    .get(model.model_id.as_str())
                                    .copied()
                                    .unwrap_or_default();
                                crate::public_stats::PublicWeekModel {
                                    token_change_pct: crate::public_stats::change_pct(
                                        tokens,
                                        previous_tokens,
                                    ),
                                    previous_tokens,
                                    share_pct: crate::public_stats::share_pct(
                                        model.requests,
                                        week_totals.requests,
                                    ),
                                    token_share_pct: crate::public_stats::share_pct(
                                        tokens,
                                        window_tokens,
                                    ),
                                    cache_read_share_pct: crate::public_stats::cache_read_share_pct(
                                        model.cache_read_tokens,
                                        model.input_tokens,
                                    ),
                                    avg_latency_ms: if model.requests > 0 {
                                        model.latency_ms_sum as f64 / model.requests as f64
                                    } else {
                                        0.0
                                    },
                                    model_id: model.model_id,
                                    requests: model.requests,
                                    errors: model.errors,
                                    input_tokens: model.input_tokens,
                                    output_tokens: model.output_tokens,
                                    cache_read_tokens: model.cache_read_tokens,
                                    cache_write_tokens: model.cache_write_tokens,
                                    tokens,
                                }
                            })
                            .collect(),
                        series: week_series
                            .into_iter()
                            .map(|day| crate::public_stats::PublicWeekDay {
                                day: day.day,
                                model_id: day.model_id,
                                requests: day.requests,
                                errors: day.errors,
                                input_tokens: day.input_tokens,
                                output_tokens: day.output_tokens,
                            })
                            .collect(),
                    },
                    month: crate::public_stats::PublicMonth {
                        window_seconds: crate::public_stats::PUBLIC_MONTH_WINDOW_SECONDS,
                        totals: crate::public_stats::PublicMonthTotals {
                            requests: month_totals.requests,
                            errors: month_totals.errors,
                            input_tokens: month_totals.input_tokens,
                            output_tokens: month_totals.output_tokens,
                            cache_read_tokens: month_totals.cache_read_tokens,
                            cache_write_tokens: month_totals.cache_write_tokens,
                            tokens_per_second: month_totals.tokens_per_second,
                            distinct_models: month_totals.distinct_models,
                            cache_read_share_pct: crate::public_stats::cache_read_share_pct(
                                month_totals.cache_read_tokens,
                                month_totals.input_tokens,
                            ),
                        },
                        models: month_models
                            .into_iter()
                            .map(|model| {
                                // A model's tokens are its input plus its
                                // output tokens, and the cache counters
                                // stay beside them rather than inside
                                // them, for the reason the week gives.
                                let tokens = model.input_tokens.saturating_add(model.output_tokens);
                                let window_tokens = month_totals
                                    .input_tokens
                                    .saturating_add(month_totals.output_tokens);
                                crate::public_stats::PublicMonthModel {
                                    model_id: model.model_id,
                                    requests: model.requests,
                                    errors: model.errors,
                                    input_tokens: model.input_tokens,
                                    output_tokens: model.output_tokens,
                                    cache_read_tokens: model.cache_read_tokens,
                                    cache_write_tokens: model.cache_write_tokens,
                                    tokens,
                                    share_pct: crate::public_stats::share_pct(
                                        model.requests,
                                        month_totals.requests,
                                    ),
                                    token_share_pct: crate::public_stats::share_pct(
                                        tokens,
                                        window_tokens,
                                    ),
                                    cache_read_share_pct: crate::public_stats::cache_read_share_pct(
                                        model.cache_read_tokens,
                                        model.input_tokens,
                                    ),
                                    avg_latency_ms: if model.requests > 0 {
                                        model.latency_ms_sum as f64 / model.requests as f64
                                    } else {
                                        0.0
                                    },
                                }
                            })
                            .collect(),
                        series: month_series
                            .into_iter()
                            .map(|day| crate::public_stats::PublicMonthDay {
                                day: day.day,
                                model_id: day.model_id,
                                requests: day.requests,
                                errors: day.errors,
                                input_tokens: day.input_tokens,
                                output_tokens: day.output_tokens,
                            })
                            .collect(),
                    },
                })
            })
            .await
    }

    /// Read one validated period from its span-selected store and return only its public aggregates.
    pub async fn public_stats_for_period(
        &self,
        period: crate::public_stats::PublicPeriod,
        model_authors: &BTreeMap<String, String>,
    ) -> Result<crate::public_stats::PublicPeriodStats, DatabaseError> {
        let model_authors = model_authors.clone();
        self.database
            .sql_call(move |connection| {
                let now = database_utc_now(connection)?;
                let window = utc_window_ending_at(now, period.span().as_secs());
                let previous_window = utc_window_ending_at(window.start(), period.span().as_secs());
                let day_window =
                    utc_window_ending_at(now, crate::public_stats::PUBLIC_STATS_WINDOW_SECONDS);
                let month_window =
                    utc_window_ending_at(now, crate::public_stats::PUBLIC_MONTH_WINDOW_SECONDS);
                let retention_cohort_end = utc_window_ending_at(now, 23 * 24 * 60 * 60)
                    .start()
                    .unix_seconds();
                let (window_start, window_end) = utc_window_bounds(window);
                let (previous_window_start, _) = utc_window_bounds(previous_window);
                let (day_start, day_end) = utc_window_bounds(day_window);
                let (month_start, month_end) = utc_window_bounds(month_window);

                use crate::public_stats::{
                    PublicMemberCount, PublicPeriodGranularity, PublicPeriodModel,
                    PublicPeriodSeriesPoint, PublicPeriodSource, PublicPeriodStats,
                    PublicPeriodTotals, PublicWeeklyRetention, cache_read_share_pct, share_pct,
                };

                let (
                    generated_at,
                    totals,
                    model_rows,
                    series_rows,
                    author_counts,
                    provider_counts,
                    previous_models,
                    histogram_percentiles,
                ) = if period.is_request_backed() {
                    let totals = connection.query_row(
                        PUBLIC_PERIOD_REQUEST_TOTALS_SQL,
                        params![window_start, window_end],
                        |row| {
                            Ok(PublicPeriodTotalsRow {
                                generated_at: row.get(0)?,
                                requests: row.get(1)?,
                                successes: row.get(2)?,
                                errors: row.get(3)?,
                                input_tokens: row.get(4)?,
                                output_tokens: row.get(5)?,
                                cache_read_tokens: row.get(6)?,
                                cache_write_tokens: row.get(7)?,
                                avg_latency_ms: row.get(8)?,
                                p50_ttft_ms: row.get(9)?,
                                p99_ttft_ms: row.get(10)?,
                                tokens_per_second: row.get(11)?,
                                distinct_models: row.get(12)?,
                            })
                        },
                    )?;
                    let mut model_statement =
                        connection.prepare(PUBLIC_PERIOD_REQUEST_MODELS_SQL)?;
                    let models = model_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok(PublicPeriodModelRow {
                                model_id: row.get(0)?,
                                requests: row.get(1)?,
                                errors: row.get(2)?,
                                input_tokens: row.get(3)?,
                                output_tokens: row.get(4)?,
                                cache_read_tokens: row.get(5)?,
                                cache_write_tokens: row.get(6)?,
                                avg_latency_ms: row.get(7)?,
                                p50_ttft_ms: row.get(8)?,
                                p99_ttft_ms: row.get(9)?,
                            })
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut previous_statement =
                        connection.prepare(PUBLIC_PERIOD_REQUEST_PREVIOUS_MODELS_SQL)?;
                    let previous_models = previous_statement
                        .query_map(
                            params![window_start, window_end, previous_window_start],
                            |row| {
                                let input: i64 = row.get(1)?;
                                let output: i64 = row.get(2)?;
                                Ok((row.get::<_, String>(0)?, input.saturating_add(output)))
                            },
                        )?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut series_statement =
                        connection.prepare(PUBLIC_PERIOD_REQUEST_SERIES_SQL)?;
                    let series = series_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok(PublicPeriodSeriesRow {
                                bucket: row.get(0)?,
                                model_id: row.get(1)?,
                                requests: row.get(2)?,
                                errors: row.get(3)?,
                                input_tokens: row.get(4)?,
                                output_tokens: row.get(5)?,
                            })
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut author_statement =
                        connection.prepare(PUBLIC_PERIOD_REQUEST_AUTHOR_COUNTS_SQL)?;
                    let authors = author_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let totals_projection = PublicPeriodTotals {
                        requests: totals.requests,
                        successes: totals.successes,
                        errors: totals.errors,
                        input_tokens: totals.input_tokens,
                        output_tokens: totals.output_tokens,
                        cache_read_tokens: totals.cache_read_tokens,
                        cache_write_tokens: totals.cache_write_tokens,
                        avg_latency_ms: totals.avg_latency_ms,
                        tokens_per_second: totals.tokens_per_second,
                        distinct_models: totals.distinct_models,
                        p50_ttft_ms: (period == crate::public_stats::PublicPeriod::Day)
                            .then_some(totals.p50_ttft_ms),
                        p99_ttft_ms: (period == crate::public_stats::PublicPeriod::Day)
                            .then_some(totals.p99_ttft_ms),
                        cache_read_share_pct: cache_read_share_pct(
                            totals.cache_read_tokens,
                            totals.input_tokens,
                        ),
                    };
                    (
                        totals.generated_at,
                        totals_projection,
                        models,
                        series,
                        authors,
                        Vec::new(),
                        previous_models,
                        None,
                    )
                } else {
                    let totals = connection.query_row(
                        PUBLIC_PERIOD_ROLLUP_TOTALS_SQL,
                        params![window_start, window_end],
                        |row| {
                            Ok(PublicPeriodTotalsRow {
                                generated_at: row.get(0)?,
                                requests: row.get(1)?,
                                successes: row.get(2)?,
                                errors: row.get(3)?,
                                input_tokens: row.get(4)?,
                                output_tokens: row.get(5)?,
                                cache_read_tokens: row.get(6)?,
                                cache_write_tokens: row.get(7)?,
                                avg_latency_ms: row.get(8)?,
                                p50_ttft_ms: row.get(9)?,
                                p99_ttft_ms: row.get(10)?,
                                tokens_per_second: row.get(11)?,
                                distinct_models: row.get(12)?,
                            })
                        },
                    )?;
                    let mut model_statement =
                        connection.prepare(PUBLIC_PERIOD_ROLLUP_MODELS_SQL)?;
                    let models = model_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok(PublicPeriodModelRow {
                                model_id: row.get(0)?,
                                requests: row.get(1)?,
                                errors: row.get(2)?,
                                input_tokens: row.get(3)?,
                                output_tokens: row.get(4)?,
                                cache_read_tokens: row.get(5)?,
                                cache_write_tokens: row.get(6)?,
                                avg_latency_ms: row.get(7)?,
                                p50_ttft_ms: row.get(8)?,
                                p99_ttft_ms: row.get(9)?,
                            })
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut previous_statement =
                        connection.prepare(PUBLIC_PERIOD_ROLLUP_PREVIOUS_MODELS_SQL)?;
                    let previous_models = previous_statement
                        .query_map(
                            params![window_start, window_end, previous_window_start],
                            |row| {
                                let input: i64 = row.get(1)?;
                                let output: i64 = row.get(2)?;
                                Ok((row.get::<_, String>(0)?, input.saturating_add(output)))
                            },
                        )?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut series_statement =
                        connection.prepare(PUBLIC_PERIOD_ROLLUP_SERIES_SQL)?;
                    let series = series_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok(PublicPeriodSeriesRow {
                                bucket: row.get(0)?,
                                model_id: row.get(1)?,
                                requests: row.get(2)?,
                                errors: row.get(3)?,
                                input_tokens: row.get(4)?,
                                output_tokens: row.get(5)?,
                            })
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut author_statement =
                        connection.prepare(PUBLIC_PERIOD_ROLLUP_AUTHOR_COUNTS_SQL)?;
                    let authors = author_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut provider_statement =
                        connection.prepare(PUBLIC_PERIOD_PROVIDER_SHARES_SQL)?;
                    let providers = provider_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    let histogram = if period == crate::public_stats::PublicPeriod::Month {
                        let buckets = connection.query_row(
                            PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL,
                            params![month_start, month_end],
                            |row| {
                                let mut buckets = [0_i64; LATENCY_BUCKET_COUNT];
                                for (index, bucket) in buckets.iter_mut().enumerate() {
                                    *bucket = row.get(index)?;
                                }
                                Ok(buckets)
                            },
                        )?;
                        crate::public_stats::latency_histogram_percentiles(&buckets)
                    } else {
                        None
                    };
                    let totals_projection = PublicPeriodTotals {
                        requests: totals.requests,
                        successes: totals.successes,
                        errors: totals.errors,
                        input_tokens: totals.input_tokens,
                        output_tokens: totals.output_tokens,
                        cache_read_tokens: totals.cache_read_tokens,
                        cache_write_tokens: totals.cache_write_tokens,
                        avg_latency_ms: totals.avg_latency_ms,
                        tokens_per_second: totals.tokens_per_second,
                        distinct_models: totals.distinct_models,
                        p50_ttft_ms: None,
                        p99_ttft_ms: None,
                        cache_read_share_pct: cache_read_share_pct(
                            totals.cache_read_tokens,
                            totals.input_tokens,
                        ),
                    };
                    (
                        totals.generated_at,
                        totals_projection,
                        models,
                        series,
                        authors,
                        providers,
                        previous_models,
                        histogram,
                    )
                };

                let member_count = connection.query_row(
                    PUBLIC_STATS_MEMBER_COUNT_SQL,
                    params![day_start, day_end],
                    |row| row.get::<_, i64>(0),
                )?;
                let distinct_members = member_count >= 5;
                let (cohort_members, retained_members) = connection.query_row(
                    PUBLIC_STATS_WEEKLY_RETENTION_SQL,
                    params![month_start, month_end, retention_cohort_end],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )?;
                let retention_available = cohort_members >= 5;
                // Geography is a request-backed fact: the country is stored on the
                // request row and the aggregate store carries no country
                // dimension. The share is therefore published only for a
                // request-backed period, where the numerator and the
                // denominator come from the same store and the same window.
                let geography_rows = if period.is_request_backed() {
                    let mut geography_statement =
                        connection.prepare(PUBLIC_PERIOD_GEOGRAPHY_SQL)?;
                    geography_statement
                        .query_map(params![window_start, window_end], |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                        })?
                        .collect::<Result<Vec<_>, _>>()?
                } else {
                    Vec::new()
                };

                let exact_ttft = period == crate::public_stats::PublicPeriod::Day;
                let previous_tokens: BTreeMap<String, i64> = previous_models.into_iter().collect();
                let models = model_rows
                    .into_iter()
                    .map(|model| {
                        let tokens = model.input_tokens.saturating_add(model.output_tokens);
                        let previous = previous_tokens
                            .get(&model.model_id)
                            .copied()
                            .unwrap_or_default();
                        PublicPeriodModel {
                            request_share_pct: share_pct(model.requests, totals.requests),
                            token_change_pct: crate::public_stats::change_pct(tokens, previous),
                            cache_read_share_pct: cache_read_share_pct(
                                model.cache_read_tokens,
                                model.input_tokens,
                            ),
                            token_share_pct: share_pct(
                                tokens,
                                totals.input_tokens.saturating_add(totals.output_tokens),
                            ),
                            p50_ttft_ms: exact_ttft.then_some(model.p50_ttft_ms),
                            p99_ttft_ms: exact_ttft.then_some(model.p99_ttft_ms),
                            model_id: model.model_id,
                            requests: model.requests,
                            errors: model.errors,
                            input_tokens: model.input_tokens,
                            output_tokens: model.output_tokens,
                            cache_read_tokens: model.cache_read_tokens,
                            cache_write_tokens: model.cache_write_tokens,
                            avg_latency_ms: model.avg_latency_ms,
                        }
                    })
                    .collect();
                let series = series_rows
                    .into_iter()
                    .map(|point| PublicPeriodSeriesPoint {
                        bucket: point.bucket,
                        model_id: point.model_id,
                        requests: point.requests,
                        errors: point.errors,
                        input_tokens: point.input_tokens,
                        output_tokens: point.output_tokens,
                    })
                    .collect();
                let author_shares = crate::public_stats::project_author_shares(
                    author_counts,
                    totals.requests,
                    &model_authors,
                );
                let provider_shares =
                    crate::public_stats::project_provider_shares(provider_counts, totals.requests);
                let geography_shares =
                    crate::public_stats::project_geography_shares(geography_rows, totals.requests);
                let weekly_retention = PublicWeeklyRetention {
                    window_label: "30d",
                    window_seconds: crate::public_stats::PUBLIC_MONTH_WINDOW_SECONDS,
                    cohort_days: 7,
                    retention_pct: retention_available
                        .then(|| share_pct(retained_members, cohort_members)),
                    cohort_members: retention_available.then_some(cohort_members),
                    retained_members: retention_available.then_some(retained_members),
                    withheld: !retention_available,
                };
                Ok(PublicPeriodStats {
                    period,
                    source: if period.is_request_backed() {
                        PublicPeriodSource::Requests
                    } else {
                        PublicPeriodSource::UsageRollups
                    },
                    window_seconds: period.span().as_secs(),
                    generated_at,
                    granularity: if period.is_request_backed() {
                        PublicPeriodGranularity::Hour
                    } else {
                        PublicPeriodGranularity::Day
                    },
                    totals,
                    models,
                    series,
                    distinct_members: PublicMemberCount {
                        window_label: "24h",
                        window_seconds: crate::public_stats::PUBLIC_STATS_WINDOW_SECONDS,
                        distinct_members: distinct_members.then_some(member_count),
                        withheld: !distinct_members,
                        shared_key_traffic_excluded: true,
                    },
                    weekly_retention,
                    provider_shares,
                    author_shares,
                    geography_shares,
                    histogram_percentiles,
                })
            })
            .await
    }

    pub async fn summary(&self, window: UtcWindow) -> Result<UsageSummary, DatabaseError> {
        self.database.sql_call(move |connection| {
                connection.query_row(
                    "SELECT COALESCE(SUM(request_count), 0), COALESCE(SUM(error_count), 0),\n\
                 COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0),\n\
                 COALESCE(SUM(cost_microdollars), 0),\n\
                 COALESCE(SUM(CASE WHEN streamed = 1 THEN request_count ELSE 0 END), 0),\n\
                 CASE WHEN COALESCE(SUM(request_count), 0) > 0\n\
                   THEN CAST(SUM(latency_ms_sum) AS DOUBLE PRECISION) / SUM(request_count) ELSE 0 END\n\
                 FROM usage_rollups WHERE bucket_start >= datetime(?1, 'unixepoch') AND bucket_start < datetime(?2, 'unixepoch')",
                    params![window.start().unix_seconds(), window.end().unix_seconds()],
                    |row| {
                        Ok(UsageSummary {
                            total_requests: row.get(0)?,
                            error_requests: row.get(1)?,
                            input_tokens: row.get(2)?,
                            output_tokens: row.get(3)?,
                            cost_microdollars: row.get(4)?,
                            streamed_requests: row.get(5)?,
                            avg_latency_ms: row.get(6)?,
                        })
                    },
                )
            })
            .await
    }

    pub async fn dashboard_summary(
        &self,
        window: UtcWindow,
    ) -> Result<DashboardSummary, DatabaseError> {
        self.database.sql_call(move |connection| {
                connection.query_row(
                    "SELECT COUNT(*),\
                     COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN status = 'error' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0),\
                     COALESCE(SUM(cost_microdollars), 0), COALESCE(AVG(upstream_latency_ms), 0),\
                     COALESCE(SUM(cache_read_tokens), 0), COALESCE(SUM(cache_write_tokens), 0),\
                     COALESCE(SUM(reasoning_tokens), 0),\
                     COALESCE(SUM(CASE WHEN streamed = 1 THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN streamed = 0 THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'exact' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'derived' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'partial' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'estimated' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'unknown' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'provider_reported' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'provider_reported' THEN cost_microdollars ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'estimated' THEN cost_microdollars ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'estimated'\
                       AND reserved_microdollars IS NOT NULL\
                       AND cost_microdollars = reserved_microdollars\
                       AND local_cost_microdollars IS NOT NULL\
                       AND local_cost_microdollars > 0\
                       AND local_cost_microdollars < cost_microdollars THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN exactness = 'estimated'\
                       AND reserved_microdollars IS NOT NULL\
                       AND cost_microdollars = reserved_microdollars\
                       AND local_cost_microdollars IS NOT NULL\
                       AND local_cost_microdollars > 0\
                       AND local_cost_microdollars < cost_microdollars\
                       THEN cost_microdollars - local_cost_microdollars ELSE 0 END), 0),\
                     COALESCE(SUM(bytes_received), 0), COALESCE(SUM(bytes_emitted), 0),\
                     (SELECT COUNT(DISTINCT provider_id) FROM accounts),\
                     COALESCE(AVG(CASE WHEN streamed = 1 THEN first_byte_ms END), 0),\
                     CASE WHEN COALESCE(SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END), 0) > 0\
                       THEN CAST(SUM(CASE WHEN status != 'pending' THEN output_tokens ELSE 0 END) AS DOUBLE PRECISION) * 1000.0\
                         / SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END)\
                       ELSE 0 END, 0, 0\
                     FROM requests\n\
                     WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')",
                    params![window.start().unix_seconds(), window.end().unix_seconds()],
                    |row| {
                        let total_requests: i64 = row.get(0)?;
                        let error_requests: i64 = row.get(2)?;
                        let input_tokens: i64 = row.get(3)?;
                        let output_tokens: i64 = row.get(4)?;
                        let cache_read: i64 = row.get(7)?;
                        let cache_write: i64 = row.get(8)?;
                        Ok(DashboardSummary {
                            total_requests,
                            successful_requests: row.get(1)?,
                            error_requests,
                            total_input_tokens: input_tokens,
                            total_output_tokens: output_tokens,
                            total_cost_microdollars: row.get(5)?,
                            avg_latency_ms: row.get(6)?,
                            total_cache_read_tokens: cache_read,
                            total_cache_write_tokens: cache_write,
                            total_reasoning_tokens: row.get(9)?,
                            streamed_requests: row.get(10)?,
                            non_streamed_requests: row.get(11)?,
                            exact_count: row.get(12)?,
                            derived_count: row.get(13)?,
                            partial_count: row.get(14)?,
                            estimated_count: row.get(15)?,
                            unknown_count: row.get(16)?,
                            provider_reported_count: row.get(17)?,
                            provider_reported_cost_microdollars: row.get(18)?,
                            estimated_cost_sum_microdollars: row.get(19)?,
                            reservation_fallback_rows: row.get(20)?,
                            reservation_fallback_excess_microdollars: row.get(21)?,
                            total_bytes_received: row.get(22)?,
                            total_bytes_emitted: row.get(23)?,
                            total_providers: row.get(24)?,
                            avg_ttft_ms: row.get(25)?,
                            tokens_per_second: row.get(26)?,
                            p50_ttft_ms: row.get(27)?,
                            p99_ttft_ms: row.get(28)?,
                        })
                    },
                )
            })
            .await
    }

    /// Read the compact request summary without depending on optional,
    /// newer observability columns. The full compatibility shape is returned
    /// with zeroes for dimensions not part of the F004 repository contract.
    pub async fn dashboard_summary_basic(
        &self,
        period: &str,
    ) -> Result<DashboardSummary, DatabaseError> {
        let period = period.to_owned();
        self.database.sql_call(move |connection| {
                let now = database_utc_now(connection)?;
                let window = utc_window_ending_at(now, dashboard_period_seconds(&period));
                let (window_start, window_end) = utc_window_bounds(window);
                let ttft_predicate = "streamed = 1 AND first_byte_ms IS NOT NULL AND started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')";
                let ttft_count: i64 = connection.query_row(
                    &format!("SELECT COUNT(*) FROM requests WHERE {ttft_predicate}"),
                    params![window_start, window_end],
                    |row| row.get(0),
                )?;
                let (p50_ttft_ms, p99_ttft_ms) = if ttft_count >= 50_000 {
                    let (lower_ttft, upper_ttft, p99_ttft): (
                        Option<f64>,
                        Option<f64>,
                        Option<f64>,
                    ) = connection.query_row(
                        "WITH histogram AS (SELECT first_byte_ms, COUNT(*) AS frequency FROM requests WHERE streamed = 1 AND first_byte_ms IS NOT NULL AND started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch') GROUP BY first_byte_ms), ranked AS (SELECT first_byte_ms, frequency, CAST(SUM(frequency) OVER (ORDER BY first_byte_ms ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS BIGINT) AS cumulative_count, CAST(SUM(frequency) OVER () AS BIGINT) AS total_count FROM histogram) SELECT MAX(CASE WHEN cumulative_count >= (total_count + 1) / 2 AND cumulative_count - frequency < (total_count + 1) / 2 THEN first_byte_ms END), MAX(CASE WHEN cumulative_count >= (total_count + 2) / 2 AND cumulative_count - frequency < (total_count + 2) / 2 THEN first_byte_ms END), MAX(CASE WHEN cumulative_count >= (99 * total_count + 99) / 100 AND cumulative_count - frequency < (99 * total_count + 99) / 100 THEN first_byte_ms END) FROM ranked",
                        params![window_start, window_end],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )?;
                    (
                        lower_ttft
                            .zip(upper_ttft)
                            .map_or(0.0, |(lower, upper)| f64::midpoint(lower, upper)),
                        p99_ttft.unwrap_or(0.0),
                    )
                } else if ttft_count == 0 {
                    (0.0, 0.0)
                } else {
                    let at = |offset: i64| -> Result<f64, sql::Error> {
                        connection.query_row(
                            &format!("SELECT first_byte_ms FROM requests WHERE {ttft_predicate} ORDER BY first_byte_ms LIMIT 1 OFFSET ?3"),
                            params![window_start, window_end, offset],
                            |row| row.get(0),
                        )
                    };
                    let lower = at((ttft_count - 1) / 2)?;
                    let upper = at(ttft_count / 2)?;
                    let p99_offset = (99 * ttft_count + 99) / 100 - 1;
                    (f64::midpoint(lower, upper), at(p99_offset)?)
                };
                connection.query_row(
                    "SELECT COUNT(*), COALESCE(SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN status = 'error' THEN 1 ELSE 0 END), 0), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0), COALESCE(SUM(cost_microdollars), 0), COALESCE(AVG(upstream_latency_ms), 0), COALESCE(SUM(cache_read_tokens), 0), COALESCE(SUM(cache_write_tokens), 0), COALESCE(SUM(reasoning_tokens), 0), COALESCE(SUM(CASE WHEN streamed = 1 THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN streamed = 0 THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'exact' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'derived' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'partial' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'estimated' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'unknown' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'provider_reported' THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'provider_reported' THEN cost_microdollars ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'estimated' THEN cost_microdollars ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'estimated' AND reserved_microdollars IS NOT NULL AND cost_microdollars = reserved_microdollars AND local_cost_microdollars IS NOT NULL AND local_cost_microdollars > 0 AND local_cost_microdollars < cost_microdollars THEN 1 ELSE 0 END), 0), COALESCE(SUM(CASE WHEN exactness = 'estimated' AND reserved_microdollars IS NOT NULL AND cost_microdollars = reserved_microdollars AND local_cost_microdollars IS NOT NULL AND local_cost_microdollars > 0 AND local_cost_microdollars < cost_microdollars THEN cost_microdollars - local_cost_microdollars ELSE 0 END), 0), COALESCE(SUM(bytes_received), 0), COALESCE(SUM(bytes_emitted), 0), (SELECT COUNT(DISTINCT provider_id) FROM accounts), COALESCE(AVG(CASE WHEN streamed = 1 THEN first_byte_ms END), 0), CASE WHEN COALESCE(SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END), 0) > 0 THEN CAST(SUM(CASE WHEN status != 'pending' THEN output_tokens ELSE 0 END) AS DOUBLE PRECISION) * 1000.0 / SUM(CASE WHEN status != 'pending' THEN upstream_latency_ms ELSE 0 END) ELSE 0 END, ?3, ?4 FROM requests WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')",
                    params![window_start, window_end, p50_ttft_ms, p99_ttft_ms],
                    |row| {
                        Ok(DashboardSummary {
                            total_requests: row.get(0)?,
                            successful_requests: row.get(1)?,
                            error_requests: row.get(2)?,
                            total_input_tokens: row.get(3)?,
                            total_output_tokens: row.get(4)?,
                            total_cost_microdollars: row.get(5)?,
                            avg_latency_ms: row.get(6)?,
                            total_cache_read_tokens: row.get(7)?,
                            total_cache_write_tokens: row.get(8)?,
                            total_reasoning_tokens: row.get(9)?,
                            streamed_requests: row.get(10)?,
                            non_streamed_requests: row.get(11)?,
                            exact_count: row.get(12)?,
                            derived_count: row.get(13)?,
                            partial_count: row.get(14)?,
                            estimated_count: row.get(15)?,
                            unknown_count: row.get(16)?,
                            provider_reported_count: row.get(17)?,
                            provider_reported_cost_microdollars: row.get(18)?,
                            estimated_cost_sum_microdollars: row.get(19)?,
                            reservation_fallback_rows: row.get(20)?,
                            reservation_fallback_excess_microdollars: row.get(21)?,
                            total_bytes_received: row.get(22)?,
                            total_bytes_emitted: row.get(23)?,
                            total_providers: row.get(24)?,
                            avg_ttft_ms: row.get(25)?,
                            tokens_per_second: row.get(26)?,
                            p50_ttft_ms: row.get(27)?,
                            p99_ttft_ms: row.get(28)?,
                        })
                    },
                )
            })
            .await
    }
}

#[cfg(test)]
mod time_window_tests {
    use super::{UtcTimestamp, utc_window_bounds, utc_window_ending_at};
    use tokio_rusqlite::rusqlite::{Connection, params};

    #[test]
    fn explicit_utc_window_queries_are_inclusive_at_start_and_exclusive_at_end() {
        let window = utc_window_ending_at(UtcTimestamp::from_unix_seconds(172_800), 86_400);
        let (start, end) = utc_window_bounds(window);
        let connection = Connection::open_in_memory().expect("in-memory database");
        connection
            .execute_batch(
                "CREATE TABLE events (started_at TEXT NOT NULL);
                 INSERT INTO events VALUES
                   ('1970-01-01 23:59:59'),
                   ('1970-01-02 00:00:00'),
                   ('1970-01-02 12:00:00'),
                   ('1970-01-03 00:00:00');",
            )
            .expect("boundary rows insert");
        let included = connection
            .query_row(
                "SELECT COUNT(*) FROM events WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')",
                params![start, end],
                |row| row.get::<_, i64>(0),
            )
            .expect("window count reads");
        assert_eq!(included, 2);
    }
}

#[cfg(test)]
mod public_stats_repository_tests {
    use super::UsageRollupRepository;
    use super::{
        PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL, PUBLIC_PERIOD_REQUEST_TOTALS_SQL,
        PUBLIC_PERIOD_ROLLUP_TOTALS_SQL, PUBLIC_STATS_MEMBER_COUNT_SQL, PUBLIC_STATS_TOTALS_SQL,
        PUBLIC_STATS_WEEKLY_RETENTION_SQL, database_utc_now, utc_window_bounds,
        utc_window_ending_at,
    };
    use crate::db::{Database, DatabaseConfig, MigrationRunner};
    use crate::public_stats::{PublicPeriod, PublicPeriodSource};
    use std::collections::{BTreeMap, BTreeSet};

    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("public-period.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        (directory, database)
    }

    fn sql_placeholders(sql: &str) -> BTreeSet<String> {
        sql.match_indices('?')
            .filter_map(|(index, _)| {
                let digits: String = sql[index + 1..]
                    .chars()
                    .take_while(|character| character.is_ascii_digit())
                    .collect();
                if digits.is_empty() {
                    None
                } else {
                    Some(format!("?{digits}"))
                }
            })
            .collect()
    }

    fn placeholders_for(indices: &[u8]) -> BTreeSet<String> {
        indices.iter().map(|index| format!("?{index}")).collect()
    }

    #[tokio::test]
    async fn selected_periods_use_their_store_and_preserve_fixed_window_figures() {
        use tokio_rusqlite::rusqlite::params;

        let (_directory, database) = migrated_database().await;
        database
            .call(|connection| {
                connection.execute(
                    "INSERT INTO accounts(name, api_key_env, provider_id)
                     VALUES ('period-account', 'PERIOD_TEST_KEY', 'period-provider')",
                    [],
                )?;
                let account_id = connection.query_row(
                    "SELECT id FROM accounts WHERE name = 'period-account'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES ('period-model', 'Period model', 'period-provider')",
                    [],
                )?;
                connection.execute(
                    r#"INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms, client_country)
                     VALUES (?1, 'period-model', 'completed', 10, 4, 10.0,
                        'request-provider', datetime('now', '-2 hours'), 1, 12, 'US')"#,
                    params![account_id],
                )?;
                connection.execute(
                    r#"INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms, client_country)
                     VALUES (?1, 'period-model', 'error', 20, 6, 20.0,
                        'request-provider', datetime('now', '-2 hours'), 1, 30, 'GB')"#,
                    params![account_id],
                )?;
                connection.execute(
                    r#"INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms, client_country)
                     VALUES (?1, 'period-model', 'completed', 2, 1, 5.0,
                        'request-provider', datetime('now', '-30 minutes'), 1, 8, 'US')"#,
                    params![account_id],
                )?;

                for (provider, requests, errors, input, output, cache_read, cache_write, latency, bucket_3, bucket_6) in [
                    ("provider-a", 990_i64, 90_i64, 10_000_i64, 5_000_i64, 1_000_i64, 200_i64, 99_000_i64, 5_i64, 0_i64),
                    ("provider-b", 10_i64, 0_i64, 100_i64, 50_i64, 10_i64, 2_i64, 1_000_i64, 0_i64, 5_i64),
                ] {
                    connection.execute(
                        r#"INSERT INTO usage_rollups(
                            bucket_start, bucket_size_s, provider_id, model_id, account_id,
                            protocol, streamed, status, request_count, error_count, input_tokens,
                            output_tokens, cache_read_tokens, cache_write_tokens, latency_ms_sum,
                            first_byte_ms_sum, first_byte_ms_count, first_byte_ms_bucket_3,
                            first_byte_ms_bucket_6)
                         VALUES (datetime('now', '-2 hours'), 300, ?1, 'period-model', ?2,
                            'openai', 1, 'completed', ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, ?10, ?11)"#,
                        params![provider, account_id, requests, errors, input, output, cache_read, cache_write, latency, bucket_3, bucket_6],
                    )?;
                }
                connection.execute(
                    r#"INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count, input_tokens,
                        output_tokens, cache_read_tokens, cache_write_tokens, latency_ms_sum)
                     VALUES (datetime('now', '-9 days'), 300, 'provider-c', 'month-only-model', ?1,
                        'openai', 0, 'completed', 1, 0, 7, 9, 4, 2, 10)"#,
                    params![account_id],
                )?;
                Ok(())
            })
            .await
            .expect("the request and rollup fixtures insert");

        let repository = UsageRollupRepository::new(&database);
        let authors = BTreeMap::new();
        let fixed = repository
            .public_stats()
            .await
            .expect("fixed snapshot reads");
        let day = repository
            .public_stats_for_period(PublicPeriod::Day, &authors)
            .await
            .expect("24-hour period reads");
        assert_eq!(day.source, PublicPeriodSource::Requests);
        assert_eq!(day.totals.requests, fixed.totals.requests);
        assert_eq!(day.totals.successes, fixed.totals.successes);
        assert_eq!(day.totals.errors, fixed.totals.errors);
        assert_eq!(day.totals.input_tokens, fixed.totals.input_tokens);
        assert_eq!(day.totals.output_tokens, fixed.totals.output_tokens);
        assert_eq!(day.totals.avg_latency_ms, fixed.totals.avg_latency_ms);
        assert_eq!(day.totals.p50_ttft_ms, Some(fixed.totals.p50_ttft_ms));
        assert_eq!(day.totals.p99_ttft_ms, Some(fixed.totals.p99_ttft_ms));
        assert_eq!(day.series.len(), fixed.series.len());
        assert_eq!(day.series[0].bucket, fixed.series[0].hour);
        assert_eq!(day.series[0].requests, fixed.series[0].requests);

        let one_hour = repository
            .public_stats_for_period(PublicPeriod::OneHour, &authors)
            .await
            .expect("one-hour period reads");
        assert_eq!(one_hour.source, PublicPeriodSource::Requests);
        assert_eq!(one_hour.totals.requests, 1);

        let two_days = repository
            .public_stats_for_period(PublicPeriod::TwoDays, &authors)
            .await
            .expect("two-day period reads");
        assert_eq!(two_days.source, PublicPeriodSource::UsageRollups);
        assert_eq!(two_days.totals.requests, 1_000);
        assert_eq!(
            two_days.granularity,
            crate::public_stats::PublicPeriodGranularity::Day
        );
        assert_eq!(two_days.provider_shares.len(), 2);
        assert_eq!(two_days.provider_shares[0].provider_id, "provider-a");
        assert_eq!(two_days.provider_shares[1].provider_id, "provider-b");
        assert_eq!(two_days.provider_shares[1].share_pct, 1.0);

        let week = repository
            .public_stats_for_period(PublicPeriod::Week, &authors)
            .await
            .expect("week period reads");
        assert_eq!(week.totals.requests, fixed.week.totals.requests);
        assert_eq!(week.totals.errors, fixed.week.totals.errors);
        assert_eq!(week.totals.input_tokens, fixed.week.totals.input_tokens);
        assert_eq!(week.totals.output_tokens, fixed.week.totals.output_tokens);
        assert_eq!(week.series.len(), fixed.week.series.len());
        assert_eq!(week.series[0].bucket, fixed.week.series[0].day);
        assert_eq!(week.series[0].requests, fixed.week.series[0].requests);
        assert_eq!(week.totals.p50_ttft_ms, None);
        assert_eq!(week.totals.p99_ttft_ms, None);

        let month = repository
            .public_stats_for_period(PublicPeriod::Month, &authors)
            .await
            .expect("month period reads");
        assert_eq!(month.totals.requests, fixed.month.totals.requests);
        assert_eq!(month.totals.errors, fixed.month.totals.errors);
        assert_eq!(month.totals.input_tokens, fixed.month.totals.input_tokens);
        assert_eq!(month.totals.output_tokens, fixed.month.totals.output_tokens);
        assert_eq!(month.series.len(), fixed.month.series.len());
        assert_eq!(month.series[0].bucket, fixed.month.series[0].day);
        assert_eq!(month.series[0].requests, fixed.month.series[0].requests);
        let histogram = month
            .histogram_percentiles
            .expect("aggregate histogram has observations");
        assert_eq!((histogram.p50.ms, histogram.p99.ms), (100, 1_000));
        assert_eq!(week.histogram_percentiles, None);
        assert_eq!(month.totals.p50_ttft_ms, None);
        assert_eq!(month.totals.p99_ttft_ms, None);
    }

    #[tokio::test]
    async fn member_count_and_retention_use_their_fixed_windows_and_withhold_small_cohorts() {
        use tokio_rusqlite::rusqlite::params;

        let (_directory, database) = migrated_database().await;
        database
            .call(|connection| {
                connection.execute(
                    "INSERT INTO accounts(name, api_key_env, provider_id)
                     VALUES ('member-account', 'MEMBER_TEST_KEY', 'member-provider')",
                    [],
                )?;
                let account_id = connection.query_row(
                    "SELECT id FROM accounts WHERE name = 'member-account'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES ('member-model', 'Member model', 'member-provider')",
                    [],
                )?;
                let insert_member =
                    |member_id: &str,
                     modifiers: &[&str]|
                     -> Result<(), tokio_rusqlite::rusqlite::Error> {
                        connection.execute(
                        "INSERT INTO users(id, username, normalized_username, role, password_hash)
                         VALUES (?1, ?1, ?1, 'member', 'test-hash')",
                        params![member_id],
                    )?;
                        for modifier in modifiers {
                            connection.execute(
                            "INSERT INTO requests(account_id, model_id, status, user_id, started_at)
                             VALUES (?1, 'member-model', 'completed', ?2, datetime('now', ?3))",
                            params![account_id, member_id, modifier],
                        )?;
                        }
                        Ok(())
                    };
                for index in 0..4 {
                    let member_id = format!("stats-member-{index}");
                    insert_member(&member_id, &["-28 days", "-2 days", "-1 hour"])?;
                }
                connection.execute(
                    "INSERT INTO requests(account_id, model_id, status, started_at)
                     VALUES (?1, 'member-model', 'completed', datetime('now', '-1 hour'))",
                    params![account_id],
                )?;
                Ok(())
            })
            .await
            .expect("small member/cohort fixture inserts");

        let repository = UsageRollupRepository::new(&database);
        let authors = BTreeMap::new();
        let under_threshold = repository
            .public_stats_for_period(PublicPeriod::OneHour, &authors)
            .await
            .expect("one-hour read includes separately fixed disclosures");
        assert_eq!(under_threshold.distinct_members.window_label, "24h");
        assert_eq!(
            under_threshold.distinct_members.window_seconds,
            24 * 60 * 60
        );
        assert_eq!(under_threshold.distinct_members.distinct_members, None);
        assert!(under_threshold.distinct_members.withheld);
        assert!(under_threshold.distinct_members.shared_key_traffic_excluded);
        assert_eq!(under_threshold.weekly_retention.window_label, "30d");
        assert_eq!(under_threshold.weekly_retention.retention_pct, None);
        assert_eq!(under_threshold.weekly_retention.cohort_members, None);
        assert!(under_threshold.weekly_retention.withheld);

        database
            .call(|connection| {
                let account_id = connection.query_row(
                    "SELECT id FROM accounts WHERE name = 'member-account'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                for (member_id, modifiers) in [
                    ("stats-member-4", vec!["-29 days", "-2 days", "-1 hour"]),
                    ("stats-member-5", vec!["-25 days"]),
                ] {
                    connection.execute(
                        "INSERT INTO users(id, username, normalized_username, role, password_hash)
                         VALUES (?1, ?1, ?1, 'member', 'test-hash')",
                        params![member_id],
                    )?;
                    for modifier in modifiers {
                        connection.execute(
                            "INSERT INTO requests(account_id, model_id, status, user_id, started_at)
                             VALUES (?1, 'member-model', 'completed', ?2, datetime('now', ?3))",
                            params![account_id, member_id, modifier],
                        )?;
                    }
                }
                Ok(())
            })
            .await
            .expect("threshold-crossing cohort fixture inserts");
        let published = repository
            .public_stats_for_period(PublicPeriod::OneHour, &authors)
            .await
            .expect("fixed disclosure windows read");
        assert_eq!(published.distinct_members.distinct_members, Some(5));
        assert!(!published.distinct_members.withheld);
        assert_eq!(published.weekly_retention.cohort_members, Some(6));
        assert_eq!(published.weekly_retention.retained_members, Some(5));
        assert_eq!(published.weekly_retention.retention_pct, Some(83.3));
        assert!(!published.weekly_retention.withheld);

        assert!(PUBLIC_STATS_MEMBER_COUNT_SQL.contains("datetime(?1, 'unixepoch')"));
        assert!(PUBLIC_STATS_MEMBER_COUNT_SQL.contains("datetime(?2, 'unixepoch')"));
        assert!(PUBLIC_STATS_MEMBER_COUNT_SQL.contains("COUNT(DISTINCT user_id)"));
        assert_eq!(
            sql_placeholders(PUBLIC_STATS_MEMBER_COUNT_SQL),
            placeholders_for(&[1, 2]),
            "the member count accepts only its internally generated bounds"
        );
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("datetime(?1, 'unixepoch')"));
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("datetime(?2, 'unixepoch')"));
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("datetime(?3, 'unixepoch')"));
        assert!(
            PUBLIC_STATS_WEEKLY_RETENTION_SQL
                .contains("first_started_at < datetime(?3, 'unixepoch')")
        );
        assert_eq!(
            sql_placeholders(PUBLIC_STATS_WEEKLY_RETENTION_SQL),
            placeholders_for(&[1, 2, 3]),
            "the retention cohort accepts only its internally generated bounds"
        );
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("user_id IS NOT NULL"));
    }

    #[test]
    fn rollup_period_and_month_histogram_queries_stay_on_their_bounded_store() {
        assert!(PUBLIC_PERIOD_REQUEST_TOTALS_SQL.contains("FROM requests"));
        assert!(PUBLIC_PERIOD_ROLLUP_TOTALS_SQL.contains("FROM usage_rollups"));
        assert!(PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL.contains("FROM usage_rollups"));
        assert!(!PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL.contains("FROM requests"));
        for sql in [
            PUBLIC_PERIOD_REQUEST_TOTALS_SQL,
            PUBLIC_PERIOD_ROLLUP_TOTALS_SQL,
            PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL,
        ] {
            assert!(sql.contains("datetime(?1, 'unixepoch')"));
            assert!(sql.contains("datetime(?2, 'unixepoch')"));
            assert_eq!(
                sql_placeholders(sql),
                placeholders_for(&[1, 2]),
                "the bounded period query accepts only its internally generated window"
            );
        }
    }

    #[tokio::test]
    async fn public_stats_returns_zero_totals_and_percentiles_when_requests_are_empty() {
        use crate::db::sql::params;

        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("eggpool.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");

        let stats = UsageRollupRepository::new(&database)
            .public_stats()
            .await
            .expect("an empty request window is a valid public stats snapshot");
        assert_eq!(stats.totals.requests, 0);
        assert_eq!(stats.totals.successes, 0);
        assert_eq!(stats.totals.errors, 0);
        assert_eq!(stats.totals.input_tokens, 0);
        assert_eq!(stats.totals.output_tokens, 0);
        assert_eq!(stats.totals.avg_latency_ms, 0.0);
        assert_eq!(stats.totals.p50_ttft_ms, 0.0);
        assert_eq!(stats.totals.p99_ttft_ms, 0.0);
        assert_eq!(stats.totals.tokens_per_second, 0.0);
        assert_eq!(stats.totals.distinct_models, 0);
        assert!(stats.models.is_empty());
        assert!(stats.series.is_empty());
        assert_eq!(stats.week.totals.requests, 0);
        assert_eq!(stats.week.totals.errors, 0);
        assert_eq!(stats.week.totals.input_tokens, 0);
        assert_eq!(stats.week.totals.output_tokens, 0);
        assert_eq!(stats.week.totals.cache_read_tokens, 0);
        assert_eq!(stats.week.totals.cache_write_tokens, 0);
        assert_eq!(stats.week.totals.tokens_per_second, 0.0);
        assert_eq!(stats.week.totals.distinct_models, 0);
        assert!(stats.week.models.is_empty());
        assert!(stats.week.series.is_empty());

        let totals = database
            .sql_call(|connection| {
                let now = database_utc_now(connection)?;
                let window =
                    utc_window_ending_at(now, crate::public_stats::PUBLIC_STATS_WINDOW_SECONDS);
                let (day_start, day_end) = utc_window_bounds(window);
                connection.query_row(
                    PUBLIC_STATS_TOTALS_SQL,
                    params![day_start, day_end],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)?,
                            row.get::<_, i64>(3)?,
                            row.get::<_, i64>(4)?,
                            row.get::<_, i64>(5)?,
                            row.get::<_, f64>(6)?,
                            row.get::<_, f64>(7)?,
                            row.get::<_, f64>(8)?,
                            row.get::<_, f64>(9)?,
                            row.get::<_, i64>(10)?,
                        ))
                    },
                )
            })
            .await
            .expect("the empty totals query returns a numeric row");
        println!("empty PUBLIC_STATS_TOTALS_SQL row: {totals:?}");
    }
}
