//! Typed dashboard read operations; SQL and row mapping stay in this domain adapter.
use crate::db::sql;

use std::collections::{BTreeMap, BTreeSet};

use crate::db::sql::params;
use serde_json::Value;

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec, database_utc_now};
use crate::db::types::{
    DashboardAccountRow, DashboardCacheSummary, DashboardData, DashboardEventRow, DashboardIpRow,
    DashboardLatencyPercentileRow, DashboardModelRow, DashboardOperationalEventRow,
    DashboardOperationalSummaryRow, DashboardRequestRow, DashboardRetryRow, DashboardRoutingRow,
    DashboardRoutingSelectionRow, DashboardTimeseriesRow, DashboardTokenActivityRow, Ping,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardOperation {
    TranscodingSummary,
    Timeseries,
    GroupedTimeseries,
    ObservabilityStats,
    Load,
}

impl DashboardOperation {
    pub const ALL: &'static [Self] = &[
        Self::TranscodingSummary,
        Self::Timeseries,
        Self::GroupedTimeseries,
        Self::ObservabilityStats,
        Self::Load,
    ];
}

pub const fn dashboard_operation_spec(operation: DashboardOperation) -> OperationSpec {
    OperationSpec {
        name: match operation {
            DashboardOperation::TranscodingSummary => "dashboard.transcoding_summary",
            DashboardOperation::Timeseries => "dashboard.timeseries",
            DashboardOperation::GroupedTimeseries => "dashboard.grouped_timeseries",
            DashboardOperation::ObservabilityStats => "dashboard.observability_stats",
            DashboardOperation::Load => "dashboard.load",
        },
        kind: OperationKind::Read,
        concurrency: ConcurrencyRequirement::SnapshotRead,
    }
}

/// Query every bounded dashboard slice from the canonical schema.  Keeping
/// the page data in one repository makes the Rust read plane auditable and
/// prevents page handlers from drifting into ad-hoc SQL.
#[derive(Debug, Clone)]
pub struct DashboardRepository {
    database: Database,
}

/// Normalize one optional dashboard filter.
///
/// The filter forms submit their `(any …)` option as an empty value, which
/// deserializes to `Some("")`. The SQL guards are written as
/// `?N IS NULL OR column = ?N`, so a blank value skips the `IS NULL`
/// short-circuit and matches nothing: the page reports "no data" for a filter
/// the operator never set. Treat blank as absent, the way the models page
/// already does.
fn dashboard_filter(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

fn dashboard_period_bounds(now_seconds: i64, period: &str) -> (i64, i64) {
    let span_seconds = match period {
        "1h" => 60 * 60,
        "7d" => 7 * 24 * 60 * 60,
        "30d" => 30 * 24 * 60 * 60,
        _ => 24 * 60 * 60,
    };
    (now_seconds.saturating_sub(span_seconds), now_seconds)
}

fn database_period_bounds(
    connection: &mut sql::Connection<'_>,
    period: &str,
) -> Result<(i64, i64), sql::Error> {
    let now = database_utc_now(connection)?;
    Ok(dashboard_period_bounds(now.unix_seconds(), period))
}

fn ping_from_row(row: &sql::Row<'_>) -> sql::Result<Ping> {
    Ok(Ping {
        provider_id: row.get(0)?,
        account_name: row.get(1)?,
        probed_at: row.get(2)?,
        latency_ms: row.get(3)?,
        status_code: row.get(4)?,
        error: row.get(5)?,
        model_count: row.get(6)?,
    })
}

fn dashboard_sql(sql: &str) -> String {
    // Rust's continuation-string syntax removes newlines and indentation.
    // Keep the query text readable while restoring token boundaries before
    // handing it to SQLite.
    let query = sql
        .replace("SELECT", "SELECT ")
        .replace("UNION ALL", " UNION ALL ");
    [
        "LEFT JOIN",
        "FROM",
        "WHERE",
        "AND",
        "WHEN",
        "ELSE",
        "END",
        "GROUP BY",
        "ORDER BY",
        "LIMIT",
    ]
    .into_iter()
    .fold(query, |query, keyword| {
        query.replace(keyword, &format!(" {keyword}"))
    })
}

fn cache_status_breakdown(
    connection: &mut sql::Connection<'_>,
    start_seconds: i64,
    end_seconds: i64,
    dimension: &str,
) -> Result<Value, sql::Error> {
    let sql = format!(
        "SELECT {dimension}, COALESCE(cache_counter_status,'not_reported'), COUNT(*), \
         COALESCE(SUM(CASE WHEN cache_counter_status='reported' THEN COALESCE(cached_input_tokens,0) ELSE 0 END),0) \
         FROM requests WHERE started_at >= datetime(?1, 'unixepoch') \
         AND started_at < datetime(?2, 'unixepoch') AND status!='pending' \
         GROUP BY {dimension}, cache_counter_status ORDER BY COUNT(*) DESC, {dimension} LIMIT 100"
    );
    let mut statement = connection.prepare(&sql)?;
    let mut output = serde_json::Map::new();
    for row in statement.query_map(params![start_seconds, end_seconds], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?
                .unwrap_or_else(|| "unknown".to_owned()),
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })? {
        let (key, raw_status, count, cached) = row?;
        let status = match raw_status.as_str() {
            "reported" | "not_reported" | "unknown_format" => raw_status,
            _ => "unknown_format".to_owned(),
        };
        let key = key.chars().take(160).collect::<String>();
        let entry = output.entry(key).or_insert_with(|| {
            serde_json::json!({
                "reported": 0, "not_reported": 0, "unknown_format": 0,
                "total_requests": 0, "total_cached_input_tokens": 0
            })
        });
        entry[&status] =
            serde_json::json!(entry[&status].as_i64().unwrap_or(0).saturating_add(count));
        entry["total_requests"] = serde_json::json!(
            entry["total_requests"]
                .as_i64()
                .unwrap_or(0)
                .saturating_add(count)
        );
        entry["total_cached_input_tokens"] = serde_json::json!(
            entry["total_cached_input_tokens"]
                .as_i64()
                .unwrap_or(0)
                .saturating_add(cached)
        );
    }
    Ok(Value::Object(output))
}

/// The explicit half-open UTC window every transcoding aggregate shares.
const TRANSCODING_PERIOD_FILTER: &str = "started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch') AND status!='pending'";

/// A request is transcoded when the protocol the client spoke differs from
/// the protocol it was finally sent with. The persisted `transcoded` column
/// is a materialized copy of this predicate, so both spellings agree for
/// every request the coordinator finalized; the predicate is the definition
/// and the column is the redundant copy.
const TRANSCODED_PREDICATE: &str =
    "upstream_protocol IS NOT NULL AND protocol != upstream_protocol";

/// The complement of [`TRANSCODED_PREDICATE`]: the request was forwarded with
/// the protocol its client already spoke.
const NATIVE_PREDICATE: &str = "protocol = COALESCE(upstream_protocol, protocol)";

/// The single owner of the transcoding derivation.
///
/// `eggpool stats transcoding` and the dashboard's `/api/stats/transcoding`
/// report the same facts, so both consume this one derivation instead of
/// carrying their own SQL. The population is the finalized requests of the
/// selected period: a pending request has no upstream protocol yet, so it is
/// neither a native nor a transcoded observation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscodingSummary {
    /// Finalized requests in the period.
    pub total: i64,
    /// Requests forwarded under a protocol other than the client's.
    pub transcoded: i64,
    /// Transcoded requests per `client→upstream` direction.
    pub per_direction: BTreeMap<String, i64>,
}

impl TranscodingSummary {
    /// Requests forwarded without changing the client's protocol.
    pub fn native(&self) -> i64 {
        self.total.saturating_sub(self.transcoded)
    }

    /// The published transcoding projection. The CLI command and the HTTP
    /// endpoint return this same object.
    pub fn to_projection(&self) -> Value {
        serde_json::json!({
            "native_count": self.native(),
            "per_direction": self.per_direction,
            "top_loss_warnings": [],
            "total": self.total,
            "transcoded_count": self.transcoded,
        })
    }
}

/// Read the transcoding summary for the selected period.
fn query_transcoding_summary(
    connection: &mut sql::Connection<'_>,
    start_seconds: i64,
    end_seconds: i64,
) -> Result<TranscodingSummary, sql::Error> {
    let (total, transcoded) = connection.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN {TRANSCODED_PREDICATE} THEN 1 ELSE 0 END),0) \
             FROM requests WHERE {TRANSCODING_PERIOD_FILTER}"
        ),
        params![start_seconds, end_seconds],
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    let mut statement = connection.prepare(&format!(
        "SELECT protocol, upstream_protocol, COUNT(*) FROM requests \
         WHERE {TRANSCODING_PERIOD_FILTER} AND {TRANSCODED_PREDICATE} \
         GROUP BY protocol, upstream_protocol \
         ORDER BY COUNT(*) DESC, protocol, upstream_protocol NULLS FIRST"
    ))?;
    let mut per_direction = BTreeMap::new();
    let rows = statement.query_map(params![start_seconds, end_seconds], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (client, upstream, count) = row?;
        per_direction.insert(format!("{client}→{upstream}"), count);
    }
    Ok(TranscodingSummary {
        total,
        transcoded,
        per_direction,
    })
}

/// The routing capabilities the dashboard reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutingCapability {
    /// Provider cache counters consumed by routing.
    CacheMetrics,
    /// Compression or segmentation metrics consumed by routing.
    CompressionMetrics,
    /// A stable-prefix hash consumed by routing.
    StablePrefixHash,
    /// A compression policy consumed by routing.
    CompressionPolicy,
}

/// The score-component name fragments that identify a routing capability.
///
/// The fragments are ordered from the most specific to the least: a
/// component that names a compression policy is a policy component, not a
/// compression metric.
const ROUTING_CAPABILITY_FRAGMENTS: &[(RoutingCapability, &[&str])] = &[
    (RoutingCapability::CacheMetrics, &["cache"]),
    (
        RoutingCapability::CompressionPolicy,
        &["compression_policy"],
    ),
    (RoutingCapability::CompressionMetrics, &["compression"]),
    (
        RoutingCapability::StablePrefixHash,
        &["stable_prefix_hash", "prefix_hash"],
    ),
];

/// The routing module's own reported capability surface.
///
/// The dashboard reports whether routing consumes cache metrics, compression
/// metrics, a stable-prefix hash, or a compression policy. Those are
/// statements about the routing implementation, not about configuration, so
/// they are derived from the routing module's own reported score: every
/// signal the scorer produces is a component of the routing score it
/// reports. A capability that does not exist cannot appear there, and adding
/// one later changes the derived value without touching the dashboard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutingCapabilitySurface {
    components: BTreeSet<String>,
}

impl RoutingCapabilitySurface {
    /// Read the surface from the routing module's own reported score.
    pub fn current() -> Self {
        // Score an account the estimator does not know so the surface comes
        // from the routing module's reported score rather than from a
        // hand-written list of its fields.
        let estimator = crate::quota::QuotaEstimator::default();
        let scores = crate::quota::QuotaFairScorer::new(crate::quota::ScoringPolicy::default())
            .score_accounts(
                &estimator,
                &[String::from("routing-capability-surface")],
                &BTreeMap::new(),
                &BTreeMap::new(),
                &BTreeMap::new(),
                0.0,
            );
        let components = scores
            .first()
            .and_then(|score| serde_json::to_value(score).ok())
            .and_then(|value| value.as_object().cloned())
            .map(|object| object.keys().cloned().collect())
            .unwrap_or_default();
        Self { components }
    }

    /// Build a surface from an explicit component list.
    pub fn from_components<I>(components: I) -> Self
    where
        I: IntoIterator<Item = String>,
    {
        Self {
            components: components.into_iter().collect(),
        }
    }

    /// The score components the routing module reports.
    pub fn components(&self) -> &BTreeSet<String> {
        &self.components
    }

    /// Whether the routing module reports a signal for this capability.
    pub fn uses(&self, capability: RoutingCapability) -> bool {
        self.components.iter().any(|component| {
            ROUTING_CAPABILITY_FRAGMENTS
                .iter()
                .find(|(_, fragments)| {
                    fragments
                        .iter()
                        .any(|fragment| component.contains(fragment))
                })
                .is_some_and(|(matched, _)| *matched == capability)
        })
    }
}

/// The routing-policy facts the dashboard reports, derived from the routing
/// module's own capability surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutingPolicyFacts {
    /// `reporting_only` while no routing capability consumes a cache or
    /// compression signal.
    pub mode: &'static str,
    /// Whether routing consumes provider cache counters.
    pub uses_cache_metrics: bool,
    /// Whether routing consumes compression or segmentation metrics.
    pub uses_compression_metrics: bool,
    /// Whether routing consumes a stable-prefix hash.
    pub uses_stable_prefix_hash: bool,
    /// Whether routing consumes a compression policy.
    pub uses_compression_policy: bool,
}

impl RoutingPolicyFacts {
    /// Whether routing stays isolated from the reported cache and compression
    /// signals.
    pub fn routing_isolated(&self) -> bool {
        !(self.uses_cache_metrics
            || self.uses_compression_metrics
            || self.uses_stable_prefix_hash
            || self.uses_compression_policy)
    }
}

/// Derive the routing-policy facts from the routing module's own reported
/// capability surface.
pub fn routing_policy_facts() -> RoutingPolicyFacts {
    routing_policy_facts_for(&RoutingCapabilitySurface::current())
}

/// Derive the routing-policy facts from an explicit capability surface.
pub fn routing_policy_facts_for(surface: &RoutingCapabilitySurface) -> RoutingPolicyFacts {
    let uses_cache_metrics = surface.uses(RoutingCapability::CacheMetrics);
    let uses_compression_metrics = surface.uses(RoutingCapability::CompressionMetrics);
    let uses_stable_prefix_hash = surface.uses(RoutingCapability::StablePrefixHash);
    let uses_compression_policy = surface.uses(RoutingCapability::CompressionPolicy);
    let isolated = !(uses_cache_metrics
        || uses_compression_metrics
        || uses_stable_prefix_hash
        || uses_compression_policy);
    RoutingPolicyFacts {
        mode: if isolated {
            "reporting_only"
        } else {
            "routing_aware"
        },
        uses_cache_metrics,
        uses_compression_metrics,
        uses_stable_prefix_hash,
        uses_compression_policy,
    }
}

/// Guard against drift between the reported routing-policy facts and the
/// routing module's own capability surface.
///
/// `reported` is the `request_shaping` projection. The guard returns a
/// description of the first divergence, or `None` while the reported facts
/// still match the source.
pub fn routing_policy_guard(reported: &Value, facts: &RoutingPolicyFacts) -> Option<String> {
    let mut divergences = Vec::new();
    let mode = reported["mode"]["routing"].as_str().unwrap_or_default();
    if mode != facts.mode {
        divergences.push(format!(
            "request_shaping.mode.routing reports {mode:?} but the routing module reports {:?}",
            facts.mode
        ));
    }
    let guardrails = &reported["guardrails"];
    let reported_cache_metrics = guardrails["routing_uses_cache_metrics"].as_bool();
    if reported_cache_metrics != Some(facts.uses_cache_metrics) {
        divergences.push(format!(
            "request_shaping.guardrails.routing_uses_cache_metrics reports {reported_cache_metrics:?} but the routing module reports {}",
            facts.uses_cache_metrics
        ));
    }
    let reported_stable_prefix_hash = guardrails["routing_uses_stable_prefix_hash"].as_bool();
    if reported_stable_prefix_hash != Some(facts.uses_stable_prefix_hash) {
        divergences.push(format!(
            "request_shaping.guardrails.routing_uses_stable_prefix_hash reports {reported_stable_prefix_hash:?} but the routing module reports {}",
            facts.uses_stable_prefix_hash
        ));
    }
    if divergences.is_empty() {
        return None;
    }
    Some(divergences.join("; "))
}

fn canonical_cache_read_ratio(cache_read_tokens: i64, input_tokens: i64) -> Option<f64> {
    if cache_read_tokens <= 0 && input_tokens <= 0 {
        return None;
    }
    Some(crate::public_stats::cache_read_share_pct(cache_read_tokens, input_tokens) / 100.0)
}

impl DashboardRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    /// The published transcoding projection. The CLI command and the
    /// dashboard endpoint both read this one derivation.
    pub async fn transcoding_summary(&self, period: &str) -> Result<Value, DatabaseError> {
        let period = period.to_owned();
        self.database
            .sql_call(move |connection| {
                let (start_seconds, end_seconds) = database_period_bounds(connection, &period)?;
                Ok(
                    query_transcoding_summary(connection, start_seconds, end_seconds)?
                        .to_projection(),
                )
            })
            .await
    }

    /// Return the compatibility API's bounded, bucketed request series.
    /// All filters are bound values and the bucket expression comes from a
    /// closed enum at the server boundary.
    pub async fn timeseries_json(
        &self,
        period: String,
        bucket: String,
        account: Option<String>,
        model: Option<String>,
    ) -> Result<Vec<Value>, DatabaseError> {
        let account = dashboard_filter(account);
        let model = dashboard_filter(model);
        self.database.sql_call(move |connection| {
                let (start_seconds, end_seconds) = database_period_bounds(connection, &period)?;
                let format = if bucket == "day" {
                    "%Y-%m-%d 00:00:00"
                } else {
                    "%Y-%m-%d %H:00:00"
                };
                let sql = dashboard_sql(&format!(
                    "SELECT strftime('{format}', r.started_at), COUNT(*),\
                    COALESCE(SUM(r.input_tokens),0), COALESCE(SUM(r.output_tokens),0),\
                    COALESCE(SUM(r.input_tokens),0)+COALESCE(SUM(r.output_tokens),0),\
                    COALESCE(SUM(r.cost_microdollars),0),\
                    COALESCE(SUM(CASE WHEN r.status='error' THEN 1 ELSE 0 END),0),\
                    COALESCE(SUM(r.bytes_received),0), COALESCE(SUM(r.bytes_emitted),0),\
                    COALESCE(AVG(CASE WHEN r.streamed=1 THEN r.first_byte_ms END),0)\
                    FROM requests r JOIN accounts a ON a.id=r.account_id\
                    WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch')\
                    AND (CAST(?3 AS TEXT) IS NULL OR a.name=CAST(?3 AS TEXT))\
                    AND (CAST(?4 AS TEXT) IS NULL OR r.model_id=CAST(?4 AS TEXT) OR r.original_model_id=CAST(?4 AS TEXT))\
                    GROUP BY 1 ORDER BY 1 LIMIT 2048"
                ));
                let mut statement = connection.prepare(&sql)?;
                statement
                    .query_map(params![start_seconds, end_seconds, account, model], |row| {
                        Ok(serde_json::json!({
                            "bucket": row.get::<_, String>(0)?,
                            "request_count": row.get::<_, i64>(1)?,
                            "input_tokens": row.get::<_, i64>(2)?,
                            "output_tokens": row.get::<_, i64>(3)?,
                            "total_tokens": row.get::<_, i64>(4)?,
                            "cost_microdollars": row.get::<_, i64>(5)?,
                            "error_count": row.get::<_, i64>(6)?,
                            "bytes_received": row.get::<_, i64>(7)?,
                            "bytes_emitted": row.get::<_, i64>(8)?,
                            "avg_ttft_ms": row.get::<_, f64>(9)?,
                        }))
                    })?
                    .collect()
            })
            .await
    }

    /// Return raw rows for the server's bounded top-N grouped timeseries
    /// compatibility projection. Identifiers and SQL expressions are chosen
    /// only from the server's validated grouping enum.
    ///
    /// The rows always come from the raw request table, so the grouped and
    /// the ungrouped timeseries read the same storage layer over the same
    /// streamed-row population. The returned flag reports whether a rollup
    /// supplied the rows; it is `false` because the projection no longer
    /// prefers the rollup table.
    pub async fn grouped_timeseries_json(
        &self,
        period: String,
        bucket: String,
        group_by: String,
        account: Option<String>,
        model: Option<String>,
    ) -> Result<(Vec<Value>, bool), DatabaseError> {
        let account = dashboard_filter(account);
        let model = dashboard_filter(model);
        self.database.sql_call(move |connection| {
                let (start_seconds, end_seconds) = database_period_bounds(connection, &period)?;
                let format = if bucket == "day" {
                    "%Y-%m-%d 00:00:00"
                } else {
                    "%Y-%m-%d %H:00:00"
                };
                let (key, label) = match group_by.as_str() {
                    "provider" => ("r.provider_id", "r.provider_id"),
                    "model" => ("r.model_id", "r.model_id"),
                    "account" => ("CAST(r.account_id AS TEXT)", "CAST(r.account_id AS TEXT)"),
                    _ => ("r.provider_id || '/' || r.model_id", "r.provider_id || ' / ' || r.model_id"),
                };
                // The grouped projection reads the raw request table: the same
                // storage layer and the same streamed-row population the
                // ungrouped timeseries reads, so both endpoints report the
                // same average first-byte value whether or not a rollup has
                // been written yet. The rollup table is a lossy aggregate
                // flushed on its own schedule, so reading it here made the
                // reported average change as soon as a rollup appeared.
                let sql = dashboard_sql(&format!(
                    "SELECT strftime('{format}',r.started_at), {key}, {label}, r.provider_id,\
                    COALESCE(r.original_model_id,r.model_id), a.name, COUNT(*),\
                    COALESCE(SUM(CASE WHEN r.status='error' THEN 1 ELSE 0 END),0),\
                    COALESCE(SUM(r.input_tokens),0), COALESCE(SUM(r.output_tokens),0),\
                    COALESCE(SUM(r.cache_read_tokens),0), COALESCE(SUM(r.cache_write_tokens),0),\
                    COALESCE(SUM(r.reasoning_tokens),0),\
                    COALESCE(SUM(r.input_tokens),0)+COALESCE(SUM(r.output_tokens),0),\
                    COALESCE(SUM(r.cost_microdollars),0), COALESCE(SUM(r.bytes_received),0),\
                    COALESCE(SUM(r.bytes_emitted),0), COALESCE(AVG(r.upstream_latency_ms),0),\
                    COALESCE(AVG(CASE WHEN r.streamed=1 THEN r.first_byte_ms END),0),\
                    COUNT(CASE WHEN r.streamed=1 THEN r.first_byte_ms END)\
                    FROM requests r JOIN accounts a ON a.id=r.account_id\
                    WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch')\
                    AND (CAST(?3 AS TEXT) IS NULL OR a.name=CAST(?3 AS TEXT))\
                    AND (CAST(?4 AS TEXT) IS NULL OR r.model_id=CAST(?4 AS TEXT) OR r.original_model_id=CAST(?4 AS TEXT))\
                    GROUP BY 1,2,3,4,5,6 ORDER BY 1,2 LIMIT 5000"
                ));
                let mut statement = connection.prepare(&sql)?;
                statement
                    .query_map(params![start_seconds, end_seconds, account, model], |row| {
                        Ok(serde_json::json!({
                            "bucket": row.get::<_, String>(0)?,
                            "raw_series_key": row.get::<_, String>(1)?,
                            "raw_series_label": row.get::<_, String>(2)?,
                            "provider_id": row.get::<_, Option<String>>(3)?,
                            "model_id": row.get::<_, Option<String>>(4)?,
                            "account_name": row.get::<_, Option<String>>(5)?,
                            "request_count": row.get::<_, i64>(6)?,
                            "error_count": row.get::<_, i64>(7)?,
                            "input_tokens": row.get::<_, i64>(8)?,
                            "output_tokens": row.get::<_, i64>(9)?,
                            "cache_read_tokens": row.get::<_, i64>(10)?,
                            "cache_write_tokens": row.get::<_, i64>(11)?,
                            "reasoning_tokens": row.get::<_, i64>(12)?,
                            "total_tokens": row.get::<_, i64>(13)?,
                            "cost_microdollars": row.get::<_, i64>(14)?,
                            "bytes_received": row.get::<_, i64>(15)?,
                            "bytes_emitted": row.get::<_, i64>(16)?,
                            "avg_latency_ms": row.get::<_, f64>(17)?,
                            "avg_ttft_ms": row.get::<_, f64>(18)?,
                            "ttft_count": row.get::<_, i64>(19)?,
                        }))
                    })?
                    .collect::<Result<Vec<_>, _>>()
                    .map(|rows| (rows, false))
            })
            .await
    }

    /// Bounded compatibility projections for the historical runtime/cache
    /// stats endpoints. Raw request content and hashes are never selected.
    pub async fn observability_stats(&self, period: &str) -> Result<Value, DatabaseError> {
        let period = period.to_owned();
        self.database.sql_call(move |connection| {
                let (start_seconds, end_seconds) = database_period_bounds(connection, &period)?;
            let sql = format!("SELECT COALESCE(SUM(CASE WHEN cache_counter_status='reported' THEN cache_read_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN cache_counter_status='reported' THEN cache_write_tokens ELSE 0 END),0), COALESCE(SUM(CASE WHEN cache_counter_status='reported' THEN COALESCE(cached_input_tokens,0) ELSE 0 END),0), COALESCE(SUM(CASE WHEN cache_counter_status='reported' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN cache_counter_status='not_reported' OR cache_counter_status IS NULL THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN cache_counter_status='unknown_format' OR (cache_counter_status IS NOT NULL AND cache_counter_status NOT IN ('reported','not_reported','unknown_format')) THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN segmentation_status='segmented' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN segmentation_status='not_collected' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN segmentation_status='parse_failure' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN segmentation_status='empty_request' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN stable_prefix_bytes>0 THEN 1 ELSE 0 END),0), COALESCE(SUM(COALESCE(stable_prefix_estimated_tokens,0)),0), COALESCE(SUM(COALESCE(semi_stable_estimated_tokens,0)),0), COALESCE(SUM(COALESCE(volatile_estimated_tokens,0)),0), COALESCE(SUM(COALESCE(stable_prefix_bytes,0)),0), COALESCE(SUM(COALESCE(semi_stable_bytes,0)),0), COALESCE(SUM(COALESCE(volatile_bytes,0)),0), COALESCE(SUM(CASE WHEN compression_status='observed' THEN 1 ELSE 0 END),0), COALESCE(SUM(compression_candidate_count),0), COALESCE(SUM(compression_eligible_candidate_count),0), COALESCE(SUM(compression_suppressed_candidate_count),0), COALESCE(SUM(CASE WHEN volatile_bytes>0 THEN 1 ELSE 0 END),0), COALESCE(SUM(input_tokens),0), COALESCE(SUM(output_tokens),0), COALESCE(SUM(CASE WHEN cache_counter_status='reported' AND {NATIVE_PREDICATE} THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN cache_read_tokens>0 THEN 1 ELSE 0 END),0) FROM requests WHERE {TRANSCODING_PERIOD_FILTER}");
            let values = connection.query_row(&sql, params![start_seconds, end_seconds], |row| (0..26).map(|index| row.get::<_, i64>(index)).collect::<Result<Vec<_>, _>>())?;
            debug_assert_eq!(values.len(), 26);
            let cell = |index: usize| values.get(index).copied().unwrap_or(0);
            let read=cell(0); let write=cell(1); let cached=cell(2);
            let reported=cell(3); let not_reported=cell(4); let unknown=cell(5);
            let segmented=cell(6); let not_collected=cell(7); let parse_failure=cell(8); let empty_request=cell(9);
            let protected=cell(10);
            let stable_tokens=cell(11); let semi_tokens=cell(12); let volatile_tokens=cell(13);
            let stable_bytes=cell(14); let semi_bytes=cell(15); let volatile_bytes=cell(16);
            let compression_observed=cell(17); let compression_candidates=cell(18); let compression_eligible=cell(19); let compression_suppressed=cell(20);
            let compressible_candidates=cell(21);
            let input_tokens=cell(22); let output_tokens=cell(23);
            let native_cache_observed=cell(24); let cache_read_rows=cell(25);
            let prompt_tokens = input_tokens.max(0).saturating_add(read.max(0));
            let cache_read_share = if prompt_tokens == 0 {
                Value::Null
            } else {
                serde_json::json!(crate::public_stats::cache_read_share_pct(
                    read, input_tokens
                ))
            };
            // The transcoding counts and the per-direction breakdown come from
            // the single owner the CLI command also reads, so the dashboard
            // and `eggpool stats transcoding` never report two derivations.
            let transcoding_summary = query_transcoding_summary(connection, start_seconds, end_seconds)?;
            let total = transcoding_summary.total;
            let transcoded = transcoding_summary.transcoded;
            let known=reported+not_reported+unknown;
            let ratio=|numerator:i64, denominator:i64| if denominator==0 { Value::Null } else { serde_json::json!(numerator as f64/denominator as f64) };
            let per_account_status = cache_status_breakdown(connection, start_seconds, end_seconds, "CAST(account_id AS TEXT)")?;
            let per_model_cache_status = cache_status_breakdown(connection, start_seconds, end_seconds, "model_id")?;
            let per_protocol_status = cache_status_breakdown(connection, start_seconds, end_seconds, "COALESCE(provider_id,'unknown') || '->' || COALESCE(upstream_protocol,'unknown')")?;
            let cache=serde_json::json!({"by_status":{"not_reported":not_reported,"reported":reported,"unknown_format":unknown},"cache_benefited_request_rate":ratio(cache_read_rows,total),"cache_benefited_requests":cache_read_rows,"cache_counter_coverage_rate":ratio(reported,total),"cache_counter_not_reported_requests":not_reported,"cache_counter_reported_requests":reported,"cache_counter_unknown_requests":unknown,"cache_eligible_input_tokens":prompt_tokens,"cache_eligible_requests":reported,"cache_read_share_pct":cache_read_share,"cache_read_tokens_canonical":read,"cache_write_rate":ratio(write,read+write),"cache_write_tokens_canonical":write,"inconsistent_cache_counter_rows":0,"input_tokens_total":input_tokens,"output_tokens_total":output_tokens,"per_account_status":per_account_status,"per_model_status":per_model_cache_status,"per_protocol_status":per_protocol_status,"requests_total":total,"total_cache_creation_input_tokens":write,"total_cache_read_input_tokens":read,"total_cache_write_input_tokens":write,"total_cached_input_tokens":cached,"total_requests":total,"transcoded_requests":transcoded});
            let mut per_model = serde_json::Map::new();
            // One row per model with the status split pivoted into columns.
            // Grouping by `(model_id, segmentation_status)` and applying the
            // row limit to those groups truncates a model whose statuses
            // straddle the cutoff and reports partial totals for it; limiting
            // whole models keeps every retained model complete.
            let mut model_query = connection.prepare("SELECT model_id, COUNT(*), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request')='segmented' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request')='not_collected' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request')='empty_request' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request') NOT IN ('segmented','not_collected','empty_request') THEN 1 ELSE 0 END),0), COALESCE(SUM(COALESCE(stable_prefix_estimated_tokens,0)),0), COALESCE(SUM(COALESCE(volatile_estimated_tokens,0)),0) FROM requests WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch') AND status!='pending' GROUP BY model_id ORDER BY COUNT(*) DESC, model_id LIMIT 100")?;
            for row in model_query.query_map(params![start_seconds, end_seconds], |row| Ok((row.get::<_,String>(0)?,row.get::<_,i64>(1)?,row.get::<_,i64>(2)?,row.get::<_,i64>(3)?,row.get::<_,i64>(4)?,row.get::<_,i64>(5)?,row.get::<_,i64>(6)?,row.get::<_,i64>(7)?)))? {
                let (model,total,segmented,not_collected,empty_request,parse_failure,stable,volatile)=row?;
                per_model.insert(model.chars().take(128).collect::<String>(), serde_json::json!({"segmented":segmented,"not_collected":not_collected,"empty_request":empty_request,"parse_failure":parse_failure,"total_requests":total,"stable_prefix_estimated_tokens":stable,"volatile_estimated_tokens":volatile}));
            }
            drop(model_query);
            let mut per_provider = serde_json::Map::new();
            let mut provider_query = connection.prepare("SELECT COALESCE(provider_id,'unknown'), COALESCE(upstream_protocol,'unknown'), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request')='segmented' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request')='not_collected' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request')='empty_request' THEN 1 ELSE 0 END),0), COALESCE(SUM(CASE WHEN COALESCE(segmentation_status,'empty_request') NOT IN ('segmented','not_collected','empty_request') THEN 1 ELSE 0 END),0) FROM requests WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch') AND status!='pending' GROUP BY provider_id, upstream_protocol ORDER BY COUNT(*) DESC, provider_id, upstream_protocol LIMIT 100")?;
            for row in provider_query.query_map(params![start_seconds, end_seconds], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,i64>(2)?,row.get::<_,i64>(3)?,row.get::<_,i64>(4)?,row.get::<_,i64>(5)?)))? {
                let (provider,protocol,segmented,not_collected,empty_request,parse_failure)=row?;
                let key=format!("{}->{}",provider.chars().take(128).collect::<String>(),protocol.chars().take(32).collect::<String>());
                per_provider.insert(key, serde_json::json!({"segmented":segmented,"not_collected":not_collected,"empty_request":empty_request,"parse_failure":parse_failure}));
            }
            let segmentation=serde_json::json!({"total_requests":total,"by_status":{"segmented":segmented,"not_collected":not_collected,"parse_failure":parse_failure,"empty_request":empty_request},"compressible_candidate_requests":compressible_candidates,"protected_requests":protected,"byte_totals":{"all":stable_bytes+semi_bytes+volatile_bytes,"semi_stable":semi_bytes,"stable_prefix":stable_bytes,"volatile":volatile_bytes},"token_totals":{"all":stable_tokens+semi_tokens+volatile_tokens,"semi_stable":semi_tokens,"stable_prefix":stable_tokens,"volatile":volatile_tokens},"per_model_status":per_model,"per_provider_status":per_provider});
            let transcoding=transcoding_summary.to_projection();
            let stability=serde_json::json!({"notes":"Cache-stability tracking is per-request and in-memory on TranscodeContext.cache_boundary_tracker; durable summary counts are reported-only.","transcoded_request_count":transcoded});
            let routing_policy = routing_policy_facts();
            let shaping=serde_json::json!({"cache":{"cache_counter_known_rows":known,"cache_counter_reported_rate":ratio(reported,total),"cache_counter_reported_rows":reported,"cache_read_tokens":read,"cache_write_tokens":write,"cached_input_tokens":cached,"native_cache_observed_requests":native_cache_observed},"guardrails":{"routing_uses_cache_metrics":routing_policy.uses_cache_metrics,"routing_uses_stable_prefix_hash":routing_policy.uses_stable_prefix_hash},"mode":{"routing":routing_policy.mode},"period":period,"segmentation":{"compressible_candidate_requests":compressible_candidates,"protected_requests":protected,"requests_empty_request":empty_request,"requests_not_collected":not_collected,"requests_parse_failure":parse_failure,"requests_segmented":segmented}});
            Ok(serde_json::json!({"transcoding":transcoding,"cache_observability":cache,"canonical_request_segmentation":segmentation,"cache_stability":stability,"request_shaping":shaping,"compression_summary":{"observed_requests":compression_observed,"candidate_count":compression_candidates,"eligible_candidate_count":compression_eligible,"suppressed_candidate_count":compression_suppressed}}))
        }).await
    }

    pub async fn load(&self, period: &str) -> Result<DashboardData, DatabaseError> {
        let period = period.to_owned();
        self.database.sql_call(move |connection| {
                let (start_seconds, end_seconds) = database_period_bounds(connection, &period)?;
                let five_hour_start = end_seconds.saturating_sub(5 * 60 * 60);
                let seven_day_start = end_seconds.saturating_sub(7 * 24 * 60 * 60);
                let thirty_day_start = end_seconds.saturating_sub(30 * 24 * 60 * 60);
                let token_activity_start = end_seconds.saturating_sub(180 * 24 * 60 * 60);
                let last_day_start = end_seconds.saturating_sub(24 * 60 * 60);
                let mut accounts = connection.prepare(&dashboard_sql(
                    "SELECT a.name, a.provider_id, a.enabled,\
                     COUNT(r.id),\
                     COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(r.cost_microdollars), 0),\
                     COALESCE(SUM(r.input_tokens), 0),\
                     COALESCE(SUM(r.output_tokens), 0),\
                     COALESCE(SUM(CASE WHEN r.exactness='exact' THEN 1 ELSE 0 END),0),\
                     COALESCE(SUM(CASE WHEN r.exactness='derived' THEN 1 ELSE 0 END),0),\
                     COALESCE(SUM(CASE WHEN r.exactness='partial' THEN 1 ELSE 0 END),0),\
                     COALESCE(SUM(CASE WHEN r.exactness='estimated' THEN 1 ELSE 0 END),0),\
                     COALESCE(SUM(CASE WHEN r.exactness='unknown' THEN 1 ELSE 0 END),0),\
                     COALESCE(SUM(CASE WHEN r.exactness='provider_reported' THEN 1 ELSE 0 END),0),\
                     COALESCE(AVG(r.upstream_latency_ms), 0),\
                     COALESCE((SELECT SUM(res.reserved_microdollars) FROM reservations res WHERE res.account_id = a.id AND res.status = 'active' AND res.released_at IS NULL), 0),\
                     (SELECT COUNT(*) FROM reservations res WHERE res.account_id = a.id AND res.status = 'active' AND res.released_at IS NULL),\
                     COALESCE(SUM(r.bytes_received), 0), COALESCE(SUM(r.bytes_emitted), 0),\
                     CASE WHEN COUNT(r.id) > 0 THEN CAST(COALESCE(SUM(CASE WHEN r.exactness = 'estimated' THEN 1 ELSE 0 END), 0) AS DOUBLE PRECISION) / COUNT(r.id) ELSE 0 END,\
                     NULL,\
                     CASE WHEN SUM(COALESCE(r.input_tokens,0) + COALESCE(r.cache_read_tokens,0) + COALESCE(r.cache_write_tokens,0)) > 0 THEN CAST(SUM(COALESCE(r.cache_write_tokens,0)) AS DOUBLE PRECISION) / SUM(COALESCE(r.input_tokens,0) + COALESCE(r.cache_read_tokens,0) + COALESCE(r.cache_write_tokens,0)) END,\
                     CASE WHEN SUM(COALESCE(r.output_tokens,0)) > 0 THEN CAST(SUM(COALESCE(r.reasoning_tokens,0)) AS DOUBLE PRECISION) / SUM(COALESCE(r.output_tokens,0)) END,\
                     CASE WHEN COUNT(r.id) > 0 THEN CAST(SUM(COALESCE(r.cost_microdollars,0)) AS DOUBLE PRECISION) / COUNT(r.id) END,\
                     CASE WHEN SUM(COALESCE(r.input_tokens,0) + COALESCE(r.output_tokens,0)) > 0 THEN CAST(SUM(COALESCE(r.cost_microdollars,0)) AS DOUBLE PRECISION) * 1000.0 / SUM(COALESCE(r.input_tokens,0) + COALESCE(r.output_tokens,0)) END,\
                     COALESCE((SELECT CAST(SUM(w.cost_microdollars) AS BIGINT) / 5 FROM requests w WHERE w.account_id = a.id AND w.status != 'pending' AND w.started_at >= datetime(?3, 'unixepoch') AND w.started_at < datetime(?2, 'unixepoch')), 0),\
                     COALESCE((SELECT CAST(SUM(w.cost_microdollars) AS BIGINT) / 168 FROM requests w WHERE w.account_id = a.id AND w.status != 'pending' AND w.started_at >= datetime(?4, 'unixepoch') AND w.started_at < datetime(?2, 'unixepoch')), 0),\
                     COALESCE((SELECT CAST(SUM(w.cost_microdollars) AS BIGINT) / 720 FROM requests w WHERE w.account_id = a.id AND w.status != 'pending' AND w.started_at >= datetime(?5, 'unixepoch') AND w.started_at < datetime(?2, 'unixepoch')), 0),\
                     COALESCE(SUM(r.input_tokens),0), COALESCE(SUM(r.cache_read_tokens),0)\
                     FROM accounts a\
                     LEFT JOIN requests r ON r.account_id = a.id\
                       AND r.started_at >= datetime(?1, 'unixepoch')\
                       AND r.started_at < datetime(?2, 'unixepoch')\
                     GROUP BY a.id, a.name, a.provider_id, a.enabled ORDER BY a.id",
                ))?;
                let accounts = accounts
                    .query_map(params![start_seconds, end_seconds, five_hour_start, seven_day_start, thirty_day_start], |row| {
                        Ok(DashboardAccountRow {
                            name: row.get(0)?,
                            provider_id: row.get(1)?,
                            enabled: row.get::<_, i64>(2)? != 0,
                            requests: row.get(3)?,
                            errors: row.get(4)?,
                            cost_microdollars: row.get(5)?,
                            input_tokens: row.get(6)?,
                            output_tokens: row.get(7)?,
                            exact_count: row.get(8)?,
                            derived_count: row.get(9)?,
                            partial_count: row.get(10)?,
                            estimated_count: row.get(11)?,
                            unknown_count: row.get(12)?,
                            provider_reported_count: row.get(13)?,
                            avg_latency_ms: row.get(14)?,
                            reserved_microdollars: row.get(15)?,
                            active_reservations: row.get(16)?,
                            bytes_received: row.get(17)?,
                            bytes_emitted: row.get(18)?,
                            estimated_cost_fraction: row.get(19)?,
                            cache_read_ratio: canonical_cache_read_ratio(row.get(29)?, row.get(28)?),
                            cache_write_ratio: row.get(21)?,
                            reasoning_output_ratio: row.get(22)?,
                            avg_cost_per_request: row.get::<_, Option<f64>>(23)?.map(|value| value as i64),
                            avg_cost_per_1k_tokens: row.get::<_, Option<f64>>(24)?.map(|value| value as i64),
                            utilization_5h: row.get(25)?,
                            utilization_7d: row.get(26)?,
                            utilization_30d: row.get(27)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut models = connection.prepare(&dashboard_sql(
                    "SELECT m.model_id, m.provider_id, m.resolution_status,\
                     COUNT(r.id),\
                     COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(r.cost_microdollars), 0),\
                     COALESCE(SUM(r.input_tokens), 0),\
                     COALESCE(SUM(r.output_tokens), 0),\
                     COALESCE(AVG(r.upstream_latency_ms), 0),\
                     COALESCE(SUM(CASE WHEN r.streamed = 1 THEN 1 ELSE 0 END), 0),\
                     COALESCE(AVG(CASE WHEN r.streamed = 1 THEN r.first_byte_ms END), 0)\
                     ,COALESCE(SUM(CASE WHEN r.exactness='exact' THEN 1 ELSE 0 END),0)\
                     ,COALESCE(SUM(CASE WHEN r.exactness='derived' THEN 1 ELSE 0 END),0)\
                     ,COALESCE(SUM(CASE WHEN r.exactness='partial' THEN 1 ELSE 0 END),0)\
                     ,COALESCE(SUM(CASE WHEN r.exactness='estimated' THEN 1 ELSE 0 END),0)\
                     ,COALESCE(SUM(CASE WHEN r.exactness='unknown' THEN 1 ELSE 0 END),0)\
                     ,COALESCE(SUM(CASE WHEN r.exactness='provider_reported' THEN 1 ELSE 0 END),0)\
                     ,CASE WHEN COUNT(r.id) > 0 THEN CAST(COALESCE(SUM(CASE WHEN r.exactness='estimated' THEN 1 ELSE 0 END), 0) AS DOUBLE PRECISION) / COUNT(r.id) ELSE 0 END\
                     ,NULL\
                     ,CASE WHEN SUM(COALESCE(r.input_tokens,0) + COALESCE(r.cache_read_tokens,0) + COALESCE(r.cache_write_tokens,0)) > 0 THEN CAST(SUM(COALESCE(r.cache_write_tokens,0)) AS DOUBLE PRECISION) / SUM(COALESCE(r.input_tokens,0) + COALESCE(r.cache_read_tokens,0) + COALESCE(r.cache_write_tokens,0)) END\
                     ,CASE WHEN SUM(COALESCE(r.output_tokens,0)) > 0 THEN CAST(SUM(COALESCE(r.reasoning_tokens,0)) AS DOUBLE PRECISION) / SUM(COALESCE(r.output_tokens,0)) END\
                     ,CASE WHEN COUNT(r.id) > 0 THEN CAST(SUM(COALESCE(r.cost_microdollars,0)) AS DOUBLE PRECISION) / COUNT(r.id) END\
                     ,CASE WHEN SUM(COALESCE(r.input_tokens,0) + COALESCE(r.output_tokens,0)) > 0 THEN CAST(SUM(COALESCE(r.cost_microdollars,0)) AS DOUBLE PRECISION) * 1000.0 / SUM(COALESCE(r.input_tokens,0) + COALESCE(r.output_tokens,0)) END,\
                     COALESCE(SUM(r.input_tokens),0), COALESCE(SUM(r.cache_read_tokens),0)\
                     FROM models m\
                     LEFT JOIN requests r ON r.model_id = m.model_id\
                       AND r.started_at >= datetime(?1, 'unixepoch')\
                       AND r.started_at < datetime(?2, 'unixepoch')\
                     GROUP BY m.model_id, m.provider_id, m.resolution_status\
                     ORDER BY m.model_id, m.provider_id",
                ))?;
                let models = models
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardModelRow {
                            model_id: row.get(0)?,
                            provider_id: row.get(1)?,
                            resolution_status: row.get(2)?,
                            requests: row.get(3)?,
                            errors: row.get(4)?,
                            cost_microdollars: row.get(5)?,
                            input_tokens: row.get(6)?,
                            output_tokens: row.get(7)?,
                            avg_latency_ms: row.get(8)?,
                            ttft_requests: row.get(9)?,
                            avg_ttft_ms: row.get(10)?,
                            exact_count: row.get(11)?,
                            derived_count: row.get(12)?,
                            partial_count: row.get(13)?,
                            estimated_count: row.get(14)?,
                            unknown_count: row.get(15)?,
                            provider_reported_count: row.get(16)?,
                            estimated_cost_fraction: row.get(17)?,
                            cache_read_ratio: canonical_cache_read_ratio(row.get(24)?, row.get(23)?),
                            cache_write_ratio: row.get(19)?,
                            reasoning_output_ratio: row.get(20)?,
                            avg_cost_per_request: row.get::<_, Option<f64>>(21)?.map(|value| value as i64),
                            avg_cost_per_1k_tokens: row.get::<_, Option<f64>>(22)?.map(|value| value as i64),
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut latency_percentiles = connection.prepare(&dashboard_sql(
                    "WITH provider_ranked AS (\
                       SELECT provider_id, first_byte_ms,\
                         ROW_NUMBER() OVER (PARTITION BY provider_id ORDER BY first_byte_ms) AS rn,\
                         COUNT(*) OVER (PARTITION BY provider_id) AS n\
                       FROM requests WHERE streamed = 1 AND first_byte_ms IS NOT NULL\
                         AND started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')\
                     ), model_ranked AS (\
                       SELECT provider_id, model_id, first_byte_ms,\
                         ROW_NUMBER() OVER (PARTITION BY provider_id, model_id ORDER BY first_byte_ms) AS rn,\
                         COUNT(*) OVER (PARTITION BY provider_id, model_id) AS n\
                       FROM requests WHERE streamed = 1 AND first_byte_ms IS NOT NULL\
                         AND started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')\
                     )\
                     SELECT provider_id, '', COUNT(*),\
                       AVG(CASE WHEN rn IN ((n + 1) / 2, (n + 2) / 2) THEN first_byte_ms END),\
                       MAX(CASE WHEN rn = (99 * n + 99) / 100 THEN first_byte_ms END)\
                     FROM provider_ranked GROUP BY provider_id\
                     UNION ALL\
                     SELECT provider_id, model_id, COUNT(*),\
                       AVG(CASE WHEN rn IN ((n + 1) / 2, (n + 2) / 2) THEN first_byte_ms END),\
                       MAX(CASE WHEN rn = (99 * n + 99) / 100 THEN first_byte_ms END)\
                     FROM model_ranked GROUP BY provider_id, model_id\
                     ORDER BY 1, 2 LIMIT 400",
                ))?;
                let latency_percentiles = latency_percentiles
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardLatencyPercentileRow {
                            provider_id: row.get(0)?,
                            model_id: row.get(1)?,
                            request_count: row.get(2)?,
                            p50_ttft_ms: row.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                            p99_ttft_ms: row.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut requests = connection.prepare(&dashboard_sql(
                    "SELECT r.started_at, COALESCE(a.name, ''), COALESCE(r.provider_id, a.provider_id),\
                     r.model_id, r.status, r.status_code, r.upstream_latency_ms,\
                     COALESCE(r.input_tokens, 0), COALESCE(r.output_tokens, 0),\
                     r.error_class, r.error_message, COALESCE(r.protocol, 'openai'),\
                     r.proxy_request_id, COALESCE(r.reasoning_tokens, 0),\
                     COALESCE(r.thinking_characters, 0)\
                     FROM requests r LEFT JOIN accounts a ON a.id = r.account_id\
                     WHERE r.started_at >= datetime(?1, 'unixepoch')\
                       AND r.started_at < datetime(?2, 'unixepoch')\
                     ORDER BY r.started_at DESC, r.id DESC LIMIT 500",
                ))?;
                let requests = requests
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardRequestRow {
                            started_at: row.get(0)?,
                            account_name: row.get(1)?,
                            provider_id: row.get(2)?,
                            model_id: row.get(3)?,
                            status: row.get(4)?,
                            status_code: row.get(5)?,
                            latency_ms: row.get(6)?,
                            input_tokens: row.get(7)?,
                            output_tokens: row.get(8)?,
                            error_class: row.get(9)?,
                            error_message: row.get(10)?,
                            protocol: row.get(11)?,
                            proxy_request_id: row.get(12)?,
                            reasoning_tokens: row.get(13)?,
                            thinking_characters: row.get(14)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut events = connection.prepare(&dashboard_sql(
                    "SELECT e.created_at, COALESCE(a.name, ''), e.event_type, e.details\
                     FROM account_events e LEFT JOIN accounts a ON a.id = e.account_id\
                     ORDER BY e.created_at DESC, e.id DESC LIMIT 100",
                ))?;
                let events = events
                    .query_map(sql::params![], |row| {
                        Ok(DashboardEventRow {
                            created_at: row.get(0)?,
                            account_name: row.get(1)?,
                            event_type: row.get(2)?,
                            details: row.get(3)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut operational_summary = connection.prepare(&dashboard_sql(
                    "SELECT event_type, COUNT(*), MAX(occurred_at),\
                     COALESCE(SUM(CAST(json_extract(CASE WHEN json_valid(details_json) THEN details_json ELSE '{}' END, '$.interrupted_requests') AS INTEGER)), 0),\
                     COALESCE(SUM(CAST(json_extract(CASE WHEN json_valid(details_json) THEN details_json ELSE '{}' END, '$.released_reservations') AS INTEGER)), 0)\
                     FROM operational_events WHERE occurred_at >= datetime(?1, 'unixepoch') AND occurred_at < datetime(?2, 'unixepoch')\
                     GROUP BY event_type ORDER BY COUNT(*) DESC LIMIT 25",
                ))?;
                let operational_summary = operational_summary
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardOperationalSummaryRow {
                            event_type: row.get(0)?, event_count: row.get(1)?, last_seen: row.get(2)?,
                            interrupted_requests: row.get(3)?, released_reservations: row.get(4)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut recent_operational_events = connection.prepare(&dashboard_sql(
                    "SELECT occurred_at, event_type, details_json FROM operational_events\
                     WHERE occurred_at >= datetime(?1, 'unixepoch') AND occurred_at < datetime(?2, 'unixepoch')\
                     ORDER BY occurred_at DESC, id DESC LIMIT 25",
                ))?;
                let recent_operational_events = recent_operational_events
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardOperationalEventRow { occurred_at: row.get(0)?, event_type: row.get(1)?, details: row.get(2)? })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut pings = connection.prepare(&dashboard_sql(
                    "SELECT provider_id, account_name, probed_at, latency_ms, status_code, error, model_count\
                     FROM provider_pings WHERE probed_at >= datetime(?1, 'unixepoch') AND probed_at < datetime(?2, 'unixepoch')\
                     ORDER BY probed_at DESC, id DESC LIMIT 100",
                ))?;
                let pings = pings
                    .query_map(params![start_seconds, end_seconds], ping_from_row)?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut retries = connection.prepare(&dashboard_sql(
                    "SELECT COALESCE(retry_category, 'unknown'), COUNT(*),\
                     COALESCE(SUM(is_retry_outcome), 0),\
                     COALESCE(SUM(CASE WHEN status_code >= 200 AND status_code < 300 THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN status_code IS NOT NULL AND (status_code < 200 OR status_code >= 300) THEN 1 ELSE 0 END), 0),\
                     COALESCE(AVG(latency_ms), 0)\
                     FROM request_attempts\
                     WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')\
                     GROUP BY COALESCE(retry_category, 'unknown')\
                     ORDER BY CASE COALESCE(retry_category, 'unknown')\
                       WHEN 'initial' THEN 0 WHEN 'success' THEN 1\
                       WHEN 'provider_error' THEN 2 WHEN 'failover' THEN 3 ELSE 4 END",
                ))?;
                let retries = retries
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardRetryRow {
                            category: row.get(0)?,
                            attempts: row.get(1)?,
                            retry_outcomes: row.get(2)?,
                            successes: row.get(3)?,
                            failures: row.get(4)?,
                            avg_latency_ms: row.get(5)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut routing = connection.prepare(&dashboard_sql(
                    "SELECT model_id, COALESCE(provider_id, ''), COUNT(*),\
                     COALESCE(AVG(eligible_count), 0), COALESCE(AVG(scored_count), 0),\
                     COALESCE(AVG(attempted_excluded_count), 0), COALESCE(AVG(selected_score), 0),\
                     COUNT(DISTINCT selected_account_name)\
                     FROM routing_decisions\
                     WHERE decision_made_at >= datetime(?1, 'unixepoch') AND decision_made_at < datetime(?2, 'unixepoch')\
                     GROUP BY model_id, provider_id ORDER BY model_id, provider_id NULLS FIRST",
                ))?;
                let routing = routing
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardRoutingRow {
                            model_id: row.get(0)?,
                            provider_id: row.get(1)?,
                            decisions: row.get(2)?,
                            avg_eligible: row.get(3)?,
                            avg_scored: row.get(4)?,
                            avg_excluded: row.get(5)?,
                            avg_score: row.get(6)?,
                            distinct_accounts: row.get(7)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut routing_selection = connection.prepare(&dashboard_sql(
                    "SELECT selected_account_name, COALESCE(provider_id, ''), COUNT(*),\
                     COALESCE(AVG(selected_tier), 0), COALESCE(AVG(selected_score), 0),\
                     COALESCE(AVG(eligible_count), 0),\
                     (SELECT latest.selected_score FROM routing_decisions latest\
                       WHERE latest.selected_account_name = routing_decisions.selected_account_name\
                         AND COALESCE(latest.provider_id, '') = COALESCE(routing_decisions.provider_id, '')\
                         AND latest.decision_made_at >= datetime(?1, 'unixepoch') AND latest.decision_made_at < datetime(?2, 'unixepoch')\
                       ORDER BY latest.decision_made_at DESC, latest.id DESC LIMIT 1),\
                     (SELECT latest.selected_tier FROM routing_decisions latest\
                       WHERE latest.selected_account_name = routing_decisions.selected_account_name\
                         AND COALESCE(latest.provider_id, '') = COALESCE(routing_decisions.provider_id, '')\
                         AND latest.decision_made_at >= datetime(?1, 'unixepoch') AND latest.decision_made_at < datetime(?2, 'unixepoch')\
                       ORDER BY latest.decision_made_at DESC, latest.id DESC LIMIT 1),\
                     MAX(decision_made_at)\
                     FROM routing_decisions\
                     WHERE decision_made_at >= datetime(?1, 'unixepoch') AND decision_made_at < datetime(?2, 'unixepoch')\
                       AND selected_account_name IS NOT NULL\
                     GROUP BY selected_account_name, provider_id\
                     ORDER BY COUNT(*) DESC, selected_account_name, provider_id NULLS FIRST LIMIT 100",
                ))?;
                let routing_selection = routing_selection
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardRoutingSelectionRow {
                            account_name: row.get(0)?,
                            provider_id: row.get(1)?,
                            selection_count: row.get(2)?,
                            avg_selected_tier: row.get(3)?,
                            avg_selected_score: row.get(4)?,
                            avg_eligible_count: row.get(5)?,
                            last_selected_score: row.get(6)?,
                            last_selected_tier: row.get(7)?,
                            last_selected_at: row.get(8)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut timeseries = connection.prepare(&dashboard_sql(
                    "SELECT strftime('%Y-%m-%d %H:00:00', r.started_at),\
                     r.provider_id || ' / ' || r.model_id, r.provider_id, r.model_id, COUNT(*),\
                     COALESCE(SUM(r.cost_microdollars), 0),\
                     COALESCE(SUM(CASE WHEN r.status = 'error' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(r.input_tokens + r.output_tokens), 0),\
                     COALESCE(AVG(r.upstream_latency_ms), 0),\
                     COALESCE(SUM(r.input_tokens), 0), COALESCE(SUM(r.output_tokens), 0),\
                     COALESCE(SUM(r.cache_read_tokens), 0), COALESCE(SUM(r.cache_write_tokens), 0),\
                     COALESCE(SUM(r.reasoning_tokens), 0), COALESCE(SUM(r.bytes_received), 0),\
                     COALESCE(SUM(r.bytes_emitted), 0), COALESCE(AVG(CASE WHEN r.streamed = 1 THEN r.first_byte_ms END), 0)\
                     FROM requests r\
                     WHERE r.started_at >= datetime(?1, 'unixepoch')\
                       AND r.started_at < datetime(?2, 'unixepoch')\
                     GROUP BY 1, 2, 3, 4 ORDER BY 1 ASC, 2 LIMIT 200",
                ))?;
                let timeseries = timeseries
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardTimeseriesRow {
                            bucket: row.get(0)?,
                            series: row.get(1)?,
                            provider_id: row.get(2)?,
                            model_id: row.get(3)?,
                            requests: row.get(4)?,
                            cost_microdollars: row.get(5)?,
                            errors: row.get(6)?,
                            total_tokens: row.get(7)?,
                            avg_latency_ms: row.get(8)?,
                            input_tokens: row.get(9)?,
                            output_tokens: row.get(10)?,
                            cache_read_tokens: row.get(11)?,
                            cache_write_tokens: row.get(12)?,
                            reasoning_tokens: row.get(13)?,
                            bytes_received: row.get(14)?,
                            bytes_emitted: row.get(15)?,
                            avg_ttft_ms: row.get(16)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut ip_stats = connection.prepare(&dashboard_sql(
                    "SELECT COALESCE(NULLIF(client_ip, ''), 'unknown'), COUNT(*),\
                     COALESCE(SUM(cost_microdollars), 0), COALESCE(AVG(upstream_latency_ms), 0),\
                     COALESCE(SUM(CASE WHEN status = 'error' THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0),\
                     COUNT(DISTINCT model_id)\
                     FROM requests WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')\
                     GROUP BY COALESCE(NULLIF(client_ip, ''), 'unknown')\
                     ORDER BY COUNT(*) DESC, COALESCE(NULLIF(client_ip, ''), 'unknown') LIMIT 10",
                ))?;
                let ip_stats = ip_stats
                    .query_map(params![start_seconds, end_seconds], |row| {
                        Ok(DashboardIpRow {
                            client_ip: row.get(0)?,
                            requests: row.get(1)?,
                            cost_microdollars: row.get(2)?,
                            avg_latency_ms: row.get(3)?,
                            errors: row.get(4)?,
                            input_tokens: row.get(5)?,
                            output_tokens: row.get(6)?,
                            unique_models: row.get(7)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let mut token_activity = connection.prepare(
                    "SELECT strftime('%Y-%m-%d', bucket_start), COALESCE(SUM(input_tokens + output_tokens + cache_read_tokens + cache_write_tokens), 0), COALESCE(SUM(request_count), 0), COALESCE(SUM(bytes_received), 0), COALESCE(SUM(bytes_emitted), 0)\
                     FROM usage_rollups WHERE bucket_start >= datetime(?1, 'unixepoch') AND bucket_start < datetime(?2, 'unixepoch')\
                     GROUP BY strftime('%Y-%m-%d', bucket_start) ORDER BY strftime('%Y-%m-%d', bucket_start) LIMIT 180",
                )?;
                let token_activity = token_activity
                    .query_map(params![token_activity_start, end_seconds], |row| {
                        Ok(DashboardTokenActivityRow {
                            day: row.get(0)?,
                            total_tokens: row.get(1)?,
                            requests: row.get(2)?,
                            bytes_received: row.get(3)?,
                            bytes_emitted: row.get(4)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;

                let cache = connection.query_row(
                    &dashboard_sql("SELECT\
                     COALESCE(SUM(CASE WHEN cache_read_tokens > 0 THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN cache_write_tokens > 0 THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(CASE WHEN reasoning_tokens > 0 THEN 1 ELSE 0 END), 0),\
                     COALESCE(SUM(bytes_received), 0), COALESCE(SUM(bytes_emitted), 0)\
                     FROM requests WHERE started_at >= datetime(?1, 'unixepoch') AND started_at < datetime(?2, 'unixepoch')"),
                    params![start_seconds, end_seconds],
                    |row| {
                        Ok(DashboardCacheSummary {
                            rows_with_read: row.get(0)?,
                            rows_with_write: row.get(1)?,
                            rows_with_reasoning: row.get(2)?,
                            total_bytes_received: row.get(3)?,
                            total_bytes_emitted: row.get(4)?,
                        })
                    },
                )?;

                let pending_requests = connection.query_row(
                    "SELECT COUNT(*) FROM requests WHERE status = 'pending'",
                    sql::params![],
                    |row| row.get(0),
                )?;
                let (active_reservations, active_reserved_microdollars) = connection.query_row(
                    "SELECT COUNT(*), COALESCE(SUM(reserved_microdollars), 0) FROM reservations WHERE status = 'active' AND released_at IS NULL",
                    sql::params![],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let finalizer_cleaned_24h = connection.query_row(
                    "SELECT COALESCE(SUM(CAST(json_extract(details_json, '$.leaked_requests') AS INTEGER)), 0) FROM operational_events WHERE event_type = 'stale_request_finalizer' AND occurred_at >= datetime(?1, 'unixepoch') AND occurred_at < datetime(?2, 'unixepoch')",
                    params![last_day_start, end_seconds],
                    |row| row.get(0),
                )?;
                let crash_recovery_24h = connection.query_row(
                    "SELECT COUNT(*) FROM operational_events WHERE event_type = 'crash_recovery' AND occurred_at >= datetime(?1, 'unixepoch') AND occurred_at < datetime(?2, 'unixepoch')",
                    params![last_day_start, end_seconds],
                    |row| row.get(0),
                )?;

                Ok(DashboardData {
                    pending_requests,
                    active_reservations,
                    active_reserved_microdollars,
                    finalizer_cleaned_24h,
                    crash_recovery_24h,
                    accounts,
                    models,
                    latency_percentiles,
                    requests,
                    events,
                    operational_summary,
                    recent_operational_events,
                    pings,
                    retries,
                    routing,
                    routing_selection,
                    timeseries,
                    ip_stats,
                    token_activity,
                    cache,
                })
            })
            .await
    }
}

#[cfg(test)]
mod dashboard_window_tests {
    use super::{cache_status_breakdown, dashboard_period_bounds};
    use crate::db::contract::{UtcTimestamp, UtcWindow};
    use crate::db::sql::params;
    use crate::db::{Database, DatabaseConfig};

    #[test]
    fn period_bounds_keep_the_supported_spans_and_half_open_edges() {
        const NOW: i64 = 1_700_000_000;
        for (period, span) in [
            ("1h", 60 * 60),
            ("7d", 7 * 24 * 60 * 60),
            ("30d", 30 * 24 * 60 * 60),
            ("24h", 24 * 60 * 60),
            ("unknown", 24 * 60 * 60),
        ] {
            let (start, end) = dashboard_period_bounds(NOW, period);
            assert_eq!((start, end), (NOW - span, NOW));
        }

        let (start, end) = dashboard_period_bounds(NOW, "1h");
        let window = UtcWindow::new(
            UtcTimestamp::from_unix_seconds(start),
            UtcTimestamp::from_unix_seconds(end),
        )
        .expect("positive period creates a window");
        assert!(window.contains(UtcTimestamp::from_unix_seconds(start)));
        assert!(window.contains(UtcTimestamp::from_unix_seconds(end - 1)));
        assert!(!window.contains(UtcTimestamp::from_unix_seconds(end)));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cache_breakdown_includes_the_start_and_excludes_the_end() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("in-memory database opens");
        let summary = database
            .sql_call(|connection| {
                connection.execute_batch(
                    "CREATE TABLE requests (model_id TEXT, cache_counter_status TEXT, cached_input_tokens INTEGER, started_at TEXT, status TEXT)",
                )?;
                for timestamp in [99_999_i64, 100_000, 199_999, 200_000] {
                    connection.execute(
                        "INSERT INTO requests (model_id, cache_counter_status, cached_input_tokens, started_at, status) VALUES ('model-a', 'reported', 1, datetime(?1, 'unixepoch'), 'completed')",
                        params![timestamp],
                    )?;
                }
                cache_status_breakdown(connection, 100_000, 200_000, "model_id")
            })
            .await
            .expect("bounded cache breakdown reads");

        assert_eq!(summary["model-a"]["reported"].as_i64(), Some(2));
        assert_eq!(summary["model-a"]["total_requests"].as_i64(), Some(2));
        assert_eq!(
            summary["model-a"]["total_cached_input_tokens"].as_i64(),
            Some(2)
        );
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use crate::db::sql::{self, params};

    use crate::db::{Database, DatabaseError};

    pub(crate) async fn seed_cache_usage_fixture(database: &Database) -> Result<(), DatabaseError> {
        database.sql_call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env) VALUES (1, 'account-a', 'KEY_A')",
                sql::params![],
            )?;
            connection.execute("INSERT INTO models (model_id) VALUES ('model-a')", sql::params![])?;
            connection.execute(
                "INSERT INTO requests (account_id, model_id, status, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cache_counter_status, started_at) \
                 VALUES (1, 'model-a', 'completed', 600, 0, 300, 100, 'reported', datetime('now','-1 minute'))",
                sql::params![],
            )?;
            Ok(())
        }).await
    }

    pub(crate) async fn seed_grouped_timeseries_fixture(
        database: &Database,
    ) -> Result<(), DatabaseError> {
        database.sql_call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env) VALUES (1, 'account-a', 'KEY_A')",
                sql::params![],
            )?;
            connection.execute("INSERT INTO models (model_id) VALUES ('model-a')", sql::params![])?;
            // Two groups distinguish request-count weighting from first-byte-observation weighting.
            for (id, provider, streamed, first_byte_ms) in [
                (1_i64, "provider-a", 1_i64, Some(100_i64)),
                (2, "provider-a", 1, Some(200)),
                (3, "provider-b", 1, Some(600)),
                (4, "provider-b", 0, None),
                (5, "provider-b", 0, None),
                (6, "provider-b", 0, None),
            ] {
                connection.execute(
                    "INSERT INTO requests (id, account_id, model_id, provider_id, status, streamed, first_byte_ms, started_at) \
                     VALUES (?1, 1, 'model-a', ?4, 'completed', ?2, ?3, datetime('now','-1 minute'))",
                    params![id, streamed, first_byte_ms, provider],
                )?;
            }
            Ok(())
        }).await
    }
}
