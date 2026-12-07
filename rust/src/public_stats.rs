//! Disclosure-safe public statistics, caching, and per-peer read budgeting.

use std::collections::BTreeMap;
use std::future::Future;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

/// Length of the fixed trailing statistics window, in seconds.
pub const PUBLIC_STATS_WINDOW_SECONDS: u64 = 24 * 60 * 60;

/// Length of the fixed trailing week the rollup projection covers, in seconds.
pub const PUBLIC_WEEK_WINDOW_SECONDS: u64 = 7 * 24 * 60 * 60;

/// Length of the fixed trailing month the rollup projection covers, in
/// seconds.
///
/// The month is the third window ADR-0029 decision 6 deferred and ADR-0030
/// took. It is a fixed span beside the week, never a period a caller
/// chooses, and it is read from the same aggregate store.
pub const PUBLIC_MONTH_WINDOW_SECONDS: u64 = 30 * 24 * 60 * 60;

/// The number of models the published week series covers.
///
/// The week series query bounds its model set, so the figures the public
/// page publishes from that series, including the aligned table's Total
/// column, cover at most this many models. The page states the bound so a
/// reader cannot take a series total for the window total, and a unit test
/// pins it against the query's own limit.
pub(crate) const PUBLIC_WEEK_SERIES_MODEL_LIMIT: usize = 25;

/// Maximum reads admitted for one peer during a budget window.
///
/// The page is cache-backed, so sixty reads per minute permits ordinary
/// navigation and a modest burst while bounding sustained reads to one per
/// second for a single peer.
pub const PUBLIC_STATS_READ_LIMIT: u32 = 60;

/// Maximum peer buckets retained by the public read budget.
///
/// 2,048 buckets matches the established bounded unauthenticated-route
/// profile; unknown peers are refused at capacity rather than displacing a
/// live peer's budget.
pub const PUBLIC_STATS_BUCKET_LIMIT: usize = 2048;

/// Fixed window each public stats read bucket counts over.
pub const PUBLIC_STATS_READ_WINDOW: Duration = Duration::from_secs(60);

const CACHE_TTL: Duration = Duration::from_secs(60);

/// Aggregate totals safe for the unauthenticated public stats page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicStatsTotals {
    /// Total requests in the fixed window.
    pub requests: i64,
    /// Successful requests in the fixed window.
    pub successes: i64,
    /// Error requests in the fixed window.
    pub errors: i64,
    /// Total input tokens in the fixed window.
    pub input_tokens: i64,
    /// Total output tokens in the fixed window.
    pub output_tokens: i64,
    /// Average upstream latency in milliseconds.
    pub avg_latency_ms: f64,
    /// Median time-to-first-token in milliseconds.
    pub p50_ttft_ms: f64,
    /// 99th-percentile time-to-first-token in milliseconds.
    pub p99_ttft_ms: f64,
    /// Aggregate output-token throughput in tokens per second.
    pub tokens_per_second: f64,
    /// Distinct model count in the fixed window.
    pub distinct_models: i64,
}

/// Public statistics for the fixed trailing 24-hour window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicStats {
    /// Length of the reported window in seconds.
    pub window_seconds: u64,
    /// Database timestamp at which the totals were generated.
    pub generated_at: String,
    /// Aggregate totals for the reported window.
    pub totals: PublicStatsTotals,
    /// At most 25 per-model rows, ordered by request count descending.
    pub models: Vec<PublicModelStat>,
    /// The hourly series over the same window, bounded by the same busiest
    /// models the per-model rows publish.
    pub series: Vec<PublicSeriesPoint>,
    /// The rollup-backed week published beside the request-backed day.
    pub week: PublicWeek,
    /// The rollup-backed month published beside the other two windows.
    pub month: PublicMonth,
}

/// Public aggregate for one model, with no provider or account dimensions.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicModelStat {
    /// Model identifier.
    pub model_id: String,
    /// Requests for this model in the fixed window.
    pub requests: i64,
    /// Error requests for this model in the fixed window.
    pub errors: i64,
    /// Average upstream latency in milliseconds.
    pub avg_latency_ms: f64,
    /// Median time-to-first-token in milliseconds.
    pub p50_ttft_ms: f64,
    /// 99th-percentile time-to-first-token in milliseconds.
    pub p99_ttft_ms: f64,
}

/// One point of the public statistics series: one model's traffic in one
/// hour of the fixed window.
///
/// The point carries no provider or account dimension, exactly like the
/// per-model rows it accompanies.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicSeriesPoint {
    /// The hour the point covers, as a UTC YYYY-MM-DD HH:00:00 stamp.
    pub hour: String,
    /// The model the traffic belongs to.
    pub model_id: String,
    /// Requests in this hour.
    pub requests: i64,
    /// Error requests in this hour.
    pub errors: i64,
    /// Input tokens in this hour.
    pub input_tokens: i64,
    /// Output tokens in this hour.
    pub output_tokens: i64,
}

/// Aggregate totals of the rollup-backed week.
///
/// The week carries no latency distribution, because the aggregate store keeps
/// sums and counts rather than per-request rows. The day beside it keeps the
/// percentiles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicWeekTotals {
    /// Total requests in the week.
    pub requests: i64,
    /// Error requests in the week.
    pub errors: i64,
    /// Total input tokens in the week.
    pub input_tokens: i64,
    /// Total output tokens in the week.
    pub output_tokens: i64,
    /// Tokens served from a provider cache.
    pub cache_read_tokens: i64,
    /// Tokens written to a provider cache.
    pub cache_write_tokens: i64,
    /// Output tokens per second of summed upstream latency.
    pub tokens_per_second: f64,
    /// Distinct model count in the week.
    pub distinct_models: i64,
    /// Cache reads as a share of input plus cache reads, in percent.
    pub cache_read_share_pct: f64,
}

/// One model over the week, with its share of the week's requests.
///
/// The row carries the model's own figures and nothing else: no provider,
/// no account, and no member.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicWeekModel {
    /// Model identifier.
    pub model_id: String,
    /// Requests for this model in the week.
    pub requests: i64,
    /// Error requests for this model in the week.
    pub errors: i64,
    /// Input tokens for this model in the week.
    pub input_tokens: i64,
    /// Output tokens for this model in the week.
    pub output_tokens: i64,
    /// Tokens served from a provider cache.
    pub cache_read_tokens: i64,
    /// Tokens written to a provider cache.
    pub cache_write_tokens: i64,
    /// The model's tokens in the week: input plus output.
    ///
    /// The cache counters stay beside this figure rather than inside it,
    /// because a provider's input count may already contain the reads it
    /// served from a cache.
    pub tokens: i64,
    /// This model's tokens in the seven-day window one period earlier.
    pub previous_tokens: i64,
    /// The change in this model's tokens against the preceding window, in
    /// percent.
    ///
    /// A model with no traffic in the preceding window has no change to
    /// report, so the figure is absent rather than a percentage of zero.
    pub token_change_pct: Option<f64>,
    /// This model's share of the week's requests, in percent.
    pub share_pct: f64,
    /// This model's share of the week's tokens, in percent.
    pub token_share_pct: f64,
    /// Cache reads as a share of this model's input plus cache reads, in
    /// percent.
    pub cache_read_share_pct: f64,
    /// The model's mean upstream latency per request, in milliseconds.
    pub avg_latency_ms: f64,
}

/// One model's traffic on one day of the published week.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicWeekDay {
    /// The UTC day, as YYYY-MM-DD.
    pub day: String,
    /// The model the traffic belongs to.
    pub model_id: String,
    /// Requests on this day.
    pub requests: i64,
    /// Error requests on this day.
    pub errors: i64,
    /// Input tokens on this day.
    pub input_tokens: i64,
    /// Output tokens on this day.
    pub output_tokens: i64,
}

/// The public week read from the aggregate store.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicWeek {
    /// Length of the reported week in seconds.
    pub window_seconds: u64,
    /// Aggregate totals for the week.
    pub totals: PublicWeekTotals,
    /// At most 25 per-model rows, ordered by request count descending.
    pub models: Vec<PublicWeekModel>,
    /// The daily series, bounded by the same busiest models.
    pub series: Vec<PublicWeekDay>,
}

/// Aggregate totals of the rollup-backed month.
///
/// The month carries no latency distribution, because the aggregate store
/// keeps sums and counts rather than per-request rows, and the day beside
/// it keeps the percentiles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicMonthTotals {
    /// Total requests in the month.
    pub requests: i64,
    /// Error requests in the month.
    pub errors: i64,
    /// Total input tokens in the month.
    pub input_tokens: i64,
    /// Total output tokens in the month.
    pub output_tokens: i64,
    /// Tokens served from a provider cache.
    pub cache_read_tokens: i64,
    /// Tokens written to a provider cache.
    pub cache_write_tokens: i64,
    /// Output tokens per second of summed upstream latency.
    pub tokens_per_second: f64,
    /// Distinct model count in the month.
    pub distinct_models: i64,
    /// Cache reads as a share of input plus cache reads, in percent.
    pub cache_read_share_pct: f64,
}

/// One model over the month, with its share of the month's requests.
///
/// The row carries the model's own figures and nothing else: no provider,
/// no account, and no member. The month publishes no change against a
/// preceding period, because the change belongs to the published week.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicMonthModel {
    /// Model identifier.
    pub model_id: String,
    /// Requests for this model in the month.
    pub requests: i64,
    /// Error requests for this model in the month.
    pub errors: i64,
    /// Input tokens for this model in the month.
    pub input_tokens: i64,
    /// Output tokens for this model in the month.
    pub output_tokens: i64,
    /// Tokens served from a provider cache.
    pub cache_read_tokens: i64,
    /// Tokens written to a provider cache.
    pub cache_write_tokens: i64,
    /// The model's tokens in the month: input plus output.
    pub tokens: i64,
    /// This model's share of the month's requests, in percent.
    pub share_pct: f64,
    /// This model's share of the month's tokens, in percent.
    pub token_share_pct: f64,
    /// Cache reads as a share of this model's input plus cache reads, in
    /// percent.
    pub cache_read_share_pct: f64,
    /// The model's mean upstream latency per request, in milliseconds.
    pub avg_latency_ms: f64,
}

/// One model's traffic on one day of the published month.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicMonthDay {
    /// The UTC day, as YYYY-MM-DD.
    pub day: String,
    /// The model the traffic belongs to.
    pub model_id: String,
    /// Requests on this day.
    pub requests: i64,
    /// Error requests on this day.
    pub errors: i64,
    /// Input tokens on this day.
    pub input_tokens: i64,
    /// Output tokens on this day.
    pub output_tokens: i64,
}

/// The public month read from the aggregate store.
///
/// It is the published week read over a longer fixed span, so it carries the
/// same figures over thirty days instead of seven.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicMonth {
    /// Length of the reported month in seconds.
    pub window_seconds: u64,
    /// Aggregate totals for the month.
    pub totals: PublicMonthTotals,
    /// At most 25 per-model rows, ordered by request count descending.
    pub models: Vec<PublicMonthModel>,
    /// The daily series, bounded by the same busiest models.
    pub series: Vec<PublicMonthDay>,
}

/// A part as a percentage of a whole, rounded to one decimal place.
///
/// A zero or negative whole yields zero rather than an undefined ratio, so an
/// empty week renders as zero instead of as a division error.
pub fn share_pct(part: i64, whole: i64) -> f64 {
    if whole <= 0 || part < 0 {
        return 0.0;
    }
    let pct = part as f64 * 100.0 / whole as f64;
    (pct * 10.0).round() / 10.0
}

/// Cache reads as a share of input plus cache reads, rounded to one decimal.
///
/// The denominator adds the two because providers disagree about whether an
/// input count already contains a cache read. This is the ratio the page
/// states, and it is never called a hit rate.
pub fn cache_read_share_pct(cache_read: i64, input: i64) -> f64 {
    let total = input.max(0).saturating_add(cache_read.max(0));
    share_pct(cache_read.max(0), total)
}

/// The change of one figure against the same figure a period earlier.
///
/// A period with nothing to compare against has no change to report, so the
/// figure is absent rather than a percentage of zero.
pub fn change_pct(current: i64, previous: i64) -> Option<f64> {
    if previous <= 0 {
        return None;
    }
    let change = (current - previous) as f64 * 100.0 / previous as f64;
    Some((change * 10.0).round() / 10.0)
}

/// Verdict for one public stats read-budget check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicStatsReadVerdict {
    /// The request is within budget, or no peer address was supplied.
    Admitted,
    /// The peer has exhausted its fixed-window read limit.
    Exceeded,
    /// A new peer cannot be tracked because the bounded map is full.
    AtCapacity,
}

struct BudgetBucket {
    started: Instant,
    count: u32,
}

/// Bounded, fail-closed per-peer budget for the unauthenticated stats read.
///
/// Like the registration throttle, this budget never evicts a live bucket to
/// admit a new peer. Expired buckets are removed before capacity is checked.
#[derive(Default)]
pub struct PublicStatsReadBudget {
    buckets: std::sync::Mutex<BTreeMap<IpAddr, BudgetBucket>>,
}

impl PublicStatsReadBudget {
    /// Create an empty per-peer read budget.
    pub fn new() -> Self {
        Self::default()
    }

    /// Count one public stats read and return its admission verdict.
    ///
    /// An absent peer address cannot be bucketed, so it is admitted without
    /// consuming retained capacity.
    pub fn check(&self, peer: Option<IpAddr>) -> PublicStatsReadVerdict {
        let Some(peer) = peer else {
            return PublicStatsReadVerdict::Admitted;
        };
        let now = Instant::now();
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        buckets.retain(|_, bucket| now.duration_since(bucket.started) < PUBLIC_STATS_READ_WINDOW);
        match buckets.get_mut(&peer) {
            Some(bucket) => {
                if bucket.count >= PUBLIC_STATS_READ_LIMIT {
                    PublicStatsReadVerdict::Exceeded
                } else {
                    bucket.count += 1;
                    PublicStatsReadVerdict::Admitted
                }
            }
            None => {
                if buckets.len() >= PUBLIC_STATS_BUCKET_LIMIT {
                    return PublicStatsReadVerdict::AtCapacity;
                }
                buckets.insert(
                    peer,
                    BudgetBucket {
                        started: now,
                        count: 1,
                    },
                );
                PublicStatsReadVerdict::Admitted
            }
        }
    }

    #[cfg(test)]
    fn retained(&self) -> usize {
        self.buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }
}

struct CachedEntry {
    fetched_at: Instant,
    stats: Arc<PublicStats>,
}

struct SingleFlightCache {
    entry: Mutex<Option<CachedEntry>>,
    refreshes: AtomicUsize,
    ttl: Duration,
}

impl Default for SingleFlightCache {
    fn default() -> Self {
        Self {
            entry: Mutex::new(None),
            refreshes: AtomicUsize::new(0),
            ttl: CACHE_TTL,
        }
    }
}

impl SingleFlightCache {
    async fn get_or_refresh<E, F, Fut>(&self, fetch: F) -> Result<Arc<PublicStats>, E>
    where
        E: Send,
        F: FnOnce() -> Fut + Send,
        Fut: Future<Output = Result<PublicStats, E>> + Send,
    {
        let mut entry = self.entry.lock().await;
        if let Some(cached) = entry.as_ref()
            && Instant::now().duration_since(cached.fetched_at) < self.ttl
        {
            return Ok(Arc::clone(&cached.stats));
        }

        self.refreshes.fetch_add(1, Ordering::Relaxed);
        let stats = Arc::new(fetch().await?);
        *entry = Some(CachedEntry {
            fetched_at: Instant::now(),
            stats: Arc::clone(&stats),
        });
        Ok(stats)
    }
}

fn process_cache() -> &'static SingleFlightCache {
    static CACHE: OnceLock<SingleFlightCache> = OnceLock::new();
    CACHE.get_or_init(SingleFlightCache::default)
}

/// Read public statistics through a process-local 60-second single-flight cache.
pub async fn cached(
    database: &crate::db::Database,
) -> Result<Arc<PublicStats>, crate::db::DatabaseError> {
    let repository = crate::db::UsageRollupRepository::new(database);
    process_cache()
        .get_or_refresh(move || async move { repository.public_stats().await })
        .await
}

#[cfg(test)]
mod tests {
    use super::PUBLIC_WEEK_SERIES_MODEL_LIMIT;
    use super::{
        CACHE_TTL, PUBLIC_STATS_BUCKET_LIMIT, PUBLIC_STATS_READ_LIMIT, PublicModelStat,
        PublicMonth, PublicStats, PublicStatsReadBudget, PublicStatsReadVerdict, PublicStatsTotals,
        PublicWeek, SingleFlightCache, cache_read_share_pct, change_pct, share_pct,
    };
    use crate::db::repositories::{
        PUBLIC_MONTH_MODELS_SQL, PUBLIC_MONTH_SERIES_SQL, PUBLIC_MONTH_TOTALS_SQL,
        PUBLIC_STATS_MODELS_SQL, PUBLIC_STATS_SERIES_SQL, PUBLIC_STATS_TOTALS_SQL,
        PUBLIC_WEEK_MODELS_SQL, PUBLIC_WEEK_PREVIOUS_MODELS_SQL, PUBLIC_WEEK_SERIES_SQL,
        PUBLIC_WEEK_TOTALS_SQL,
    };
    use std::net::{IpAddr, Ipv6Addr};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::Barrier;

    /// The model bound a published series query carries.
    ///
    /// The bound is read out of the query itself rather than repeated here,
    /// so the test compares two live values instead of two copies of a
    /// number.
    fn query_model_limit(sql: &str) -> usize {
        sql.lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix("LIMIT "))
            .and_then(|limit| limit.trim().parse::<usize>().ok())
            .expect("the published series query bounds its model set")
    }

    fn stats_fixture() -> PublicStats {
        PublicStats {
            window_seconds: super::PUBLIC_STATS_WINDOW_SECONDS,
            generated_at: "2026-12-03 00:00:00".to_owned(),
            totals: PublicStatsTotals::default(),
            models: vec![PublicModelStat {
                model_id: "model".to_owned(),
                requests: 1,
                errors: 0,
                avg_latency_ms: 1.0,
                p50_ttft_ms: 0.0,
                p99_ttft_ms: 0.0,
            }],
            series: Vec::new(),
            week: PublicWeek::default(),
            month: PublicMonth::default(),
        }
    }

    #[test]
    fn public_projection_sql_omits_every_forbidden_column() {
        let forbidden = [
            "provider_id",
            "account_id",
            "account_name",
            "cost_microdollars",
            "provider_cost_microdollars",
            "local_cost_microdollars",
            "bytes_received",
            "bytes_emitted",
            "error_class",
            "error_message",
            "proxy_request_id",
            "request_id",
            "requests.id",
            "r.id",
        ];
        for sql in [
            PUBLIC_STATS_TOTALS_SQL,
            PUBLIC_STATS_MODELS_SQL,
            PUBLIC_STATS_SERIES_SQL,
        ] {
            let sql = sql.to_ascii_lowercase();
            for column in forbidden {
                assert!(
                    !sql.contains(column),
                    "public stats SQL must not contain forbidden column {column}"
                );
            }
            assert!(sql.contains("datetime('now', '-24 hours')"));
            assert!(sql.contains("datetime('now')"));
        }
        assert!(PUBLIC_STATS_MODELS_SQL.contains("GROUP BY r.model_id"));
        assert!(PUBLIC_STATS_MODELS_SQL.contains("LIMIT 25"));
        // The hourly series aggregates the same fixed window, so no
        // request can widen the scan, and it accepts no parameter.
        assert!(
            !PUBLIC_STATS_SERIES_SQL.contains('?'),
            "the public series accepts no caller-supplied parameter"
        );
        assert!(PUBLIC_STATS_SERIES_SQL.contains("LIMIT 25"));
        assert!(
            PUBLIC_STATS_SERIES_SQL
                .contains("GROUP BY strftime('%Y-%m-%d %H:00:00', r.started_at), r.model_id")
        );
        assert!(PUBLIC_STATS_SERIES_SQL.contains("model_id != '__deprecated__'"));
    }

    #[test]
    fn the_week_projection_reads_the_aggregate_store_and_omits_every_forbidden_column() {
        let forbidden = [
            "provider_id",
            "account_id",
            "account_name",
            "cost_microdollars",
            "error_message",
            "request_id",
            "bucket_size_s",
            "protocol",
            "streamed",
            "account",
        ];
        for sql in [
            PUBLIC_WEEK_TOTALS_SQL,
            PUBLIC_WEEK_MODELS_SQL,
            PUBLIC_WEEK_SERIES_SQL,
            PUBLIC_WEEK_PREVIOUS_MODELS_SQL,
        ] {
            let sql = sql.to_ascii_lowercase();
            for column in forbidden {
                assert!(
                    !sql.contains(column),
                    "public week SQL must not contain forbidden column {column}"
                );
            }
            assert!(sql.contains("from usage_rollups") || sql.contains("join usage_rollups"));
            assert!(sql.contains("datetime('now', '-7 days')"));
            assert!(
                !sql.contains('?'),
                "the public week accepts no caller-supplied parameter"
            );
        }
        assert!(PUBLIC_WEEK_MODELS_SQL.contains("GROUP BY model_id"));
        assert!(PUBLIC_WEEK_SERIES_SQL.contains("date(u.bucket_start)"));
        // The page states the model coverage of the published series, so the
        // sentence a reader sees and the bound the query carries are one
        // number and cannot drift apart. The per-model rows publish the same
        // selection, so they carry the same bound.
        assert_eq!(
            query_model_limit(PUBLIC_WEEK_SERIES_SQL),
            PUBLIC_WEEK_SERIES_MODEL_LIMIT,
            "the stated coverage and the series query's bound must be the same number"
        );
        assert_eq!(
            query_model_limit(PUBLIC_WEEK_MODELS_SQL),
            PUBLIC_WEEK_SERIES_MODEL_LIMIT,
            "the per-model rows and the series must cover the same models"
        );
        // The day keeps its own source, so the percentiles survive.
        assert!(PUBLIC_STATS_TOTALS_SQL.contains("FROM requests"));
    }

    #[test]
    fn the_change_against_a_preceding_period_is_defined_at_every_denominator() {
        // A period with nothing to compare against has no change to report,
        // so the figure is absent rather than a percentage of zero.
        assert_eq!(change_pct(1500, 1200), Some(25.0));
        assert_eq!(change_pct(600, 450), Some(33.3));
        assert_eq!(change_pct(450, 600), Some(-25.0));
        assert_eq!(change_pct(100, 100), Some(0.0));
        assert_eq!(change_pct(100, 0), None);
        assert_eq!(change_pct(0, 100), Some(-100.0));
        assert_eq!(change_pct(0, 0), None);
    }

    #[test]
    fn the_preceding_period_is_a_fixed_window_beside_the_published_one() {
        let sql = PUBLIC_WEEK_PREVIOUS_MODELS_SQL;
        // The comparison ends where the published week begins, so the two
        // periods share a boundary rather than overlapping.
        assert!(sql.contains("datetime('now', '-14 days')"));
        assert!(sql.contains("datetime('now', '-7 days')"));
        // It accepts no caller-supplied parameter, so no request can move
        // the period it compares against.
        assert!(!sql.contains('?'));
        // It is bounded by the same published model set the rows carry.
        assert!(sql.contains("LIMIT 25"));
        assert_eq!(
            query_model_limit(PUBLIC_WEEK_PREVIOUS_MODELS_SQL),
            PUBLIC_WEEK_SERIES_MODEL_LIMIT,
            "the preceding period must cover the same models the rows publish"
        );
    }

    #[test]
    fn the_month_window_is_the_span_it_names() {
        assert_eq!(super::PUBLIC_MONTH_WINDOW_SECONDS, 30 * 24 * 60 * 60);
        assert_eq!(super::PUBLIC_MONTH_WINDOW_SECONDS / 86_400, 30);
    }

    #[test]
    fn the_month_projection_reads_the_aggregate_store_and_omits_every_forbidden_column() {
        let forbidden = [
            "provider_id",
            "account_id",
            "account_name",
            "cost_microdollars",
            "error_message",
            "request_id",
            "bucket_size_s",
            "protocol",
            "streamed",
            "account",
        ];
        for sql in [
            PUBLIC_MONTH_TOTALS_SQL,
            PUBLIC_MONTH_MODELS_SQL,
            PUBLIC_MONTH_SERIES_SQL,
        ] {
            let sql = sql.to_ascii_lowercase();
            for column in forbidden {
                assert!(
                    !sql.contains(column),
                    "public month SQL must not contain forbidden column {column}"
                );
            }
            assert!(sql.contains("from usage_rollups") || sql.contains("join usage_rollups"));
            assert!(sql.contains("datetime('now', '-30 days')"));
            assert!(
                !sql.contains('?'),
                "the public month accepts no caller-supplied parameter"
            );
        }
        assert!(PUBLIC_MONTH_MODELS_SQL.contains("GROUP BY model_id"));
        assert!(PUBLIC_MONTH_SERIES_SQL.contains("date(u.bucket_start)"));
        // The month covers the same models the published series covers, so
        // the stated coverage and the query's own bound stay one number.
        assert_eq!(
            query_model_limit(PUBLIC_MONTH_MODELS_SQL),
            PUBLIC_WEEK_SERIES_MODEL_LIMIT,
            "the per-model rows and the series must cover the same models"
        );
    }

    #[test]
    fn share_and_cache_ratios_are_defined_at_zero_and_non_zero_denominators() {
        assert_eq!(share_pct(0, 0), 0.0);
        assert_eq!(share_pct(5, 0), 0.0);
        assert_eq!(share_pct(0, 10), 0.0);
        assert_eq!(share_pct(10, 10), 100.0);
        assert_eq!(share_pct(1, 3), 33.3);
        assert_eq!(share_pct(-1, 10), 0.0);
        // Cache reads are compared with input plus cache reads, not with
        // input alone: providers disagree about whether input already
        // contains a cache read.
        assert_eq!(cache_read_share_pct(0, 0), 0.0);
        assert_eq!(cache_read_share_pct(50, 50), 50.0);
        assert_eq!(cache_read_share_pct(25, 75), 25.0);
        assert_eq!(cache_read_share_pct(-5, 0), 0.0);
    }

    #[tokio::test]
    async fn cache_refresh_is_single_flight_and_ttl_expiry_refreshes_once() {
        const READERS: usize = 16;
        let mut cache = Arc::new(SingleFlightCache::default());
        let start = Arc::new(Barrier::new(READERS + 1));
        let mut readers = Vec::with_capacity(READERS);

        for _ in 0..READERS {
            let cache = Arc::clone(&cache);
            let start = Arc::clone(&start);
            readers.push(tokio::spawn(async move {
                start.wait().await;
                cache
                    .get_or_refresh(|| async { Ok::<_, ()>(stats_fixture()) })
                    .await
            }));
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            start.wait().await;
            for reader in readers {
                reader
                    .await
                    .expect("cache reader task should join")
                    .expect("fetch succeeds");
            }
        })
        .await
        .expect("concurrent cache readers should finish within the bound");
        assert_eq!(
            cache.refreshes.load(std::sync::atomic::Ordering::Relaxed),
            1
        );

        assert_eq!(CACHE_TTL, Duration::from_secs(60));
        // Expire deterministically without sleeping or backdating the clock.
        Arc::get_mut(&mut cache)
            .expect("concurrent readers released the cache")
            .ttl = Duration::ZERO;
        tokio::time::timeout(
            Duration::from_secs(2),
            cache.get_or_refresh(|| async { Ok::<_, ()>(stats_fixture()) }),
        )
        .await
        .expect("expired cache refresh should finish within the bound")
        .expect("refresh succeeds");
        assert_eq!(
            cache.refreshes.load(std::sync::atomic::Ordering::Relaxed),
            2
        );
    }

    #[test]
    fn read_budget_denies_new_peers_at_capacity_without_evicting_live_buckets() {
        let budget = PublicStatsReadBudget::new();
        let live_peer = IpAddr::from([127, 0, 0, 1]);
        for _ in 0..PUBLIC_STATS_READ_LIMIT {
            assert_eq!(
                budget.check(Some(live_peer)),
                PublicStatsReadVerdict::Admitted
            );
        }
        for index in 1..PUBLIC_STATS_BUCKET_LIMIT {
            let segment = u16::try_from(index).expect("bucket index fits in u16");
            let peer = IpAddr::V6(Ipv6Addr::from(u128::from(segment)));
            assert_eq!(budget.check(Some(peer)), PublicStatsReadVerdict::Admitted);
        }
        assert_eq!(budget.retained(), PUBLIC_STATS_BUCKET_LIMIT);
        assert_eq!(
            budget.check(Some(IpAddr::from([192, 0, 2, 1]))),
            PublicStatsReadVerdict::AtCapacity
        );
        assert_eq!(
            budget.check(Some(live_peer)),
            PublicStatsReadVerdict::Exceeded
        );
    }

    #[test]
    fn absent_peer_is_admitted_without_consuming_a_bucket() {
        let budget = PublicStatsReadBudget::new();
        assert_eq!(budget.check(None), PublicStatsReadVerdict::Admitted);
        assert_eq!(budget.retained(), 0);
    }

    /// The catalog rewrites a withdrawn model's historical rows into the
    /// shared `__deprecated__` bucket. That bucket is not a model a visitor
    /// can ask for, so it must not appear in the per-model table and it must
    /// not inflate the distinct-model count, while the traffic it carries
    /// still counts in the published totals.
    #[tokio::test]
    async fn the_public_projection_omits_the_deprecated_bucket_but_keeps_its_traffic() {
        use crate::db::repositories::UsageRollupRepository;
        use crate::db::{Database, DatabaseConfig, MigrationRunner};
        use tokio_rusqlite::rusqlite::params;

        let directory = tempfile::TempDir::new().expect("a temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("public-stats.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("the database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("the schema migrates");

        database
            .call(|connection| {
                connection.execute(
                    "INSERT INTO accounts(name, api_key_env, provider_id)
                     VALUES ('m015-account-name', 'M015_PROBE_KEY', 'm015-secret-provider')",
                    [],
                )?;
                let account_id = connection.query_row(
                    "SELECT id FROM accounts WHERE name = 'm015-account-name'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES ('m015-real-model', 'M015 real model', 'm015-secret-provider')",
                    [],
                )?;
                connection.execute(
                    "INSERT OR IGNORE INTO models(model_id, display_name, provider_id)
                     VALUES ('__deprecated__', 'Deprecated models', 'm015-secret-provider')",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms)
                     VALUES (?1, 'm015-real-model', 'completed', 100, 40, 10.0,
                        'm015-secret-provider', datetime('now', '-1 hour'), 1, 5)",
                    params![account_id],
                )?;
                connection.execute(
                    "INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms)
                     VALUES (?1, '__deprecated__', 'completed', 70, 30, 20.0,
                        'm015-secret-provider', datetime('now', '-1 hour'), 1, 8)",
                    params![account_id],
                )?;
                Ok(())
            })
            .await
            .expect("the fixture rows are inserted");

        let stats = UsageRollupRepository::new(&database)
            .public_stats()
            .await
            .expect("the projection runs");

        // The deprecated bucket is not a model, so it is neither published as
        // a per-model row nor counted as a distinct model.
        assert_eq!(
            stats.models.len(),
            1,
            "the deprecated bucket is not a per-model row: {:?}",
            stats.models
        );
        assert_eq!(stats.models[0].model_id, "m015-real-model");
        assert_eq!(stats.totals.distinct_models, 1);
        assert!(
            !stats
                .models
                .iter()
                .any(|model| model.model_id == "__deprecated__"),
            "the deprecated bucket is never published: {:?}",
            stats.models
        );

        // The traffic it carried is still real traffic, so the published
        // totals keep counting it.
        assert_eq!(stats.totals.requests, 2);
        assert_eq!(stats.totals.successes, 2);
        assert_eq!(stats.totals.input_tokens, 170);
        assert_eq!(stats.totals.output_tokens, 70);
    }
}
