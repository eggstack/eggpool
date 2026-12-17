//! Disclosure-safe public statistics, caching, and per-peer read budgeting.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio_rusqlite::rusqlite::{self, Connection, params_from_iter};

use crate::db::Database;
use crate::public_latency::{
    LATENCY_BUCKET_COUNT, LATENCY_RESOLUTION_MS, latency_bucket_is_open,
    latency_bucket_upper_bound_ms,
};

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

const PUBLIC_BENCHMARK_MODEL_LIMIT: usize = 25;
const PUBLIC_BENCHMARK_OVERRIDE_SQL: &str =
    "SELECT model_id FROM model_info_overrides WHERE hide_benchmark_sources <> 0 AND model_id IN";
const PUBLIC_BENCHMARK_METADATA_SQL: &str =
    "SELECT model_id, detail_json FROM model_info_canonical WHERE model_id IN";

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

/// The closed vocabulary of public trailing statistics periods.
pub const PUBLIC_PERIODS: [&str; 8] = ["1h", "6h", "12h", "24h", "2d", "7d", "14d", "30d"];

/// A validated, code-owned public statistics period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PublicPeriod {
    OneHour,
    SixHours,
    TwelveHours,
    Day,
    TwoDays,
    Week,
    TwoWeeks,
    Month,
}

/// A refused public statistics period token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicPeriodError {
    Empty,
    Malformed,
    Unknown,
    OutOfRange,
}

impl PublicPeriod {
    /// The stable token used in the query string and cache key.
    pub const fn token(self) -> &'static str {
        match self {
            Self::OneHour => "1h",
            Self::SixHours => "6h",
            Self::TwelveHours => "12h",
            Self::Day => "24h",
            Self::TwoDays => "2d",
            Self::Week => "7d",
            Self::TwoWeeks => "14d",
            Self::Month => "30d",
        }
    }

    /// Parse a supplied token without coercing refused values to a default.
    pub fn from_token(token: &str) -> Result<Self, PublicPeriodError> {
        if token.is_empty() {
            return Err(PublicPeriodError::Empty);
        }
        let bytes = token.as_bytes();
        if !(2..=4).contains(&bytes.len())
            || !matches!(bytes.last(), Some(b'h' | b'd'))
            || bytes[..bytes.len() - 1]
                .iter()
                .any(|byte| !byte.is_ascii_digit())
        {
            return Err(PublicPeriodError::Malformed);
        }
        let count = token[..token.len() - 1]
            .parse::<u32>()
            .map_err(|_| PublicPeriodError::Malformed)?;
        let unit_seconds = match bytes[bytes.len() - 1] {
            b'h' => 60 * 60,
            b'd' => 24 * 60 * 60,
            _ => return Err(PublicPeriodError::Malformed),
        };
        if count == 0 || u64::from(count) * unit_seconds > PUBLIC_MONTH_WINDOW_SECONDS {
            return Err(PublicPeriodError::OutOfRange);
        }
        match token {
            "1h" => Ok(Self::OneHour),
            "6h" => Ok(Self::SixHours),
            "12h" => Ok(Self::TwelveHours),
            "24h" => Ok(Self::Day),
            "2d" => Ok(Self::TwoDays),
            "7d" => Ok(Self::Week),
            "14d" => Ok(Self::TwoWeeks),
            "30d" => Ok(Self::Month),
            _ => Err(PublicPeriodError::Unknown),
        }
    }

    /// The exact trailing span represented by this period.
    pub fn span(self) -> Duration {
        Duration::from_secs(match self {
            Self::OneHour => 60 * 60,
            Self::SixHours => 6 * 60 * 60,
            Self::TwelveHours => 12 * 60 * 60,
            Self::Day => 24 * 60 * 60,
            Self::TwoDays => 2 * 24 * 60 * 60,
            Self::Week => 7 * 24 * 60 * 60,
            Self::TwoWeeks => 14 * 24 * 60 * 60,
            Self::Month => 30 * 24 * 60 * 60,
        })
    }

    /// Whether the request log, rather than aggregate rollups, answers this period.
    pub const fn is_request_backed(self) -> bool {
        matches!(
            self,
            Self::OneHour | Self::SixHours | Self::TwelveHours | Self::Day
        )
    }

    /// The unchanged no-parameter period shown by the public statistics page.
    pub const fn default_period() -> Self {
        Self::Week
    }

    const fn cache_index(self) -> usize {
        match self {
            Self::OneHour => 0,
            Self::SixHours => 1,
            Self::TwelveHours => 2,
            Self::Day => 3,
            Self::TwoDays => 4,
            Self::Week => 5,
            Self::TwoWeeks => 6,
            Self::Month => 7,
        }
    }
}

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

/// The source selected for one caller-chosen period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicPeriodSource {
    Requests,
    UsageRollups,
}

/// The bucket size used by the selected period's series.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicPeriodGranularity {
    Hour,
    Day,
}

/// Aggregate totals for one selected public period.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicPeriodTotals {
    pub requests: i64,
    pub successes: i64,
    pub errors: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub avg_latency_ms: f64,
    pub tokens_per_second: f64,
    pub distinct_models: i64,
    /// Exact only for the 24-hour request-backed period; estimated month values live separately.
    pub p50_ttft_ms: Option<f64>,
    /// Exact only for the 24-hour request-backed period; estimated month values live separately.
    pub p99_ttft_ms: Option<f64>,
    pub cache_read_share_pct: f64,
}

/// One model row in the selected period, grouped by model identifier alone.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicPeriodModel {
    pub model_id: String,
    pub requests: i64,
    pub errors: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub avg_latency_ms: f64,
    pub request_share_pct: f64,
    pub token_share_pct: f64,
    /// The tokens of this model in the window one period earlier.
    ///
    /// A model with no traffic in the preceding window has no change to
    /// report, so the figure is absent rather than a percentage of zero.
    pub token_change_pct: Option<f64>,
    /// Cache reads as a share of the input plus cache-read tokens of the
    /// model, in percent.
    pub cache_read_share_pct: f64,
    /// Exact only for the 24-hour request-backed period.
    pub p50_ttft_ms: Option<f64>,
    /// Exact only for the 24-hour request-backed period.
    pub p99_ttft_ms: Option<f64>,
}

/// One model's traffic in one hour or day of a selected period.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicPeriodSeriesPoint {
    pub bucket: String,
    pub model_id: String,
    pub requests: i64,
    pub errors: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

/// Distinct-member count for its separately fixed request-backed window.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicMemberCount {
    pub window_label: &'static str,
    pub window_seconds: u64,
    /// Absent when fewer than five distinct members were present.
    pub distinct_members: Option<i64>,
    pub withheld: bool,
    /// Shared-key requests with NULL user_id are excluded from this count.
    pub shared_key_traffic_excluded: bool,
}

/// Retention over its separately fixed trailing thirty-day request window.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicWeeklyRetention {
    pub window_label: &'static str,
    pub window_seconds: u64,
    pub cohort_days: u32,
    /// Absent when the cohort contains fewer than five members.
    pub retention_pct: Option<f64>,
    /// Absent together with the percentage when the cohort is too small.
    pub cohort_members: Option<i64>,
    /// Absent together with the percentage when the cohort is too small.
    pub retained_members: Option<i64>,
    pub withheld: bool,
}

/// A named provider's request share, or the aggregated other-provider row.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicProviderShare {
    pub provider_id: String,
    pub requests: i64,
    pub share_pct: f64,
}

/// A configured model author, with None representing the unmapped bucket.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicAuthorShare {
    pub author: Option<String>,
    pub requests: i64,
    pub share_pct: f64,
}

/// A country request share, including the aggregated other-countries row.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicGeographyShare {
    pub country: String,
    pub requests: i64,
    pub share_pct: f64,
}

/// One third-party benchmark score published for a model.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicBenchmark {
    /// The benchmark's name.
    pub name: String,
    /// The score value.
    pub score: f64,
    /// The party that produced the score.
    pub source: String,
    /// The observation timestamp as stored.
    pub observed_at: String,
    /// The human-readable age of the observation.
    pub observed_age: String,
}

/// The published benchmark projection for one model.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicModelBenchmarks {
    pub model_id: String,
    pub benchmarks: Vec<PublicBenchmark>,
    /// True when the operator hid this model's benchmark sources. The
    /// `benchmarks` list is then empty and the panel states the empty state.
    pub sources_hidden: bool,
}

/// One published quantile estimate read from the latency histogram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicQuantileEstimate {
    /// The published figure, in milliseconds.
    pub ms: u64,
    /// True when the quantile's rank falls in the histogram's open-ended
    /// band, which has no upper bound. The figure is then that band's lower
    /// edge, so it is a floor and the resolution does not bound it.
    pub lower_bound_only: bool,
}

/// Estimated p50/p99 from the thirty-day aggregate latency histogram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicLatencyPercentiles {
    pub p50: PublicQuantileEstimate,
    pub p99: PublicQuantileEstimate,
    pub resolution_ms: u64,
}

/// A one-window public statistics projection with its disclosure-family aggregates.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicPeriodStats {
    pub period: PublicPeriod,
    pub source: PublicPeriodSource,
    pub window_seconds: u64,
    pub generated_at: String,
    pub granularity: PublicPeriodGranularity,
    pub totals: PublicPeriodTotals,
    pub models: Vec<PublicPeriodModel>,
    pub series: Vec<PublicPeriodSeriesPoint>,
    pub distinct_members: PublicMemberCount,
    pub weekly_retention: PublicWeeklyRetention,
    pub provider_shares: Vec<PublicProviderShare>,
    pub author_shares: Vec<PublicAuthorShare>,
    pub geography_shares: Vec<PublicGeographyShare>,
    /// Present only for 30d and only when the histogram contains observations.
    pub histogram_percentiles: Option<PublicLatencyPercentiles>,
}

/// A part as a percentage of a whole, rounded to one decimal place.
/// A zero or negative whole yields zero rather than an undefined ratio, so an
/// empty window renders as zero instead of as a division error.
pub fn share_pct(part: i64, whole: i64) -> f64 {
    if whole <= 0 || part < 0 {
        return 0.0;
    }
    let pct = part as f64 * 100.0 / whole as f64;
    (pct * 10.0).round() / 10.0
}

pub(crate) fn project_provider_shares(
    rows: Vec<(String, i64)>,
    total_requests: i64,
) -> Vec<PublicProviderShare> {
    if total_requests <= 0 {
        return Vec::new();
    }
    let mut other_requests = 0_i64;
    let mut shares = Vec::with_capacity(rows.len());
    for (provider_id, requests) in rows {
        let requests = requests.max(0);
        if i128::from(requests) * 100 < i128::from(total_requests) {
            other_requests = other_requests.saturating_add(requests);
        } else {
            shares.push(PublicProviderShare {
                provider_id,
                requests,
                share_pct: share_pct(requests, total_requests),
            });
        }
    }
    if other_requests > 0 {
        shares.push(PublicProviderShare {
            provider_id: "Other providers".to_owned(),
            requests: other_requests,
            share_pct: share_pct(other_requests, total_requests),
        });
    }
    shares
}

pub(crate) fn project_author_shares(
    model_requests: Vec<(String, i64)>,
    total_requests: i64,
    model_authors: &BTreeMap<String, String>,
) -> Vec<PublicAuthorShare> {
    if total_requests <= 0 {
        return Vec::new();
    }
    let mut requests_by_author = BTreeMap::<Option<String>, i64>::new();
    for (model_id, requests) in model_requests {
        let author = model_authors.get(&model_id).cloned();
        let entry = requests_by_author.entry(author).or_default();
        *entry = entry.saturating_add(requests.max(0));
    }
    requests_by_author
        .into_iter()
        .filter(|(_, requests)| *requests > 0)
        .map(|(author, requests)| PublicAuthorShare {
            author,
            requests,
            share_pct: share_pct(requests, total_requests),
        })
        .collect()
}

pub(crate) fn project_geography_shares(
    rows: Vec<(String, i64)>,
    total_requests: i64,
) -> Vec<PublicGeographyShare> {
    if total_requests <= 0 {
        return Vec::new();
    }
    let mut other_requests = 0_i64;
    let mut shares = Vec::with_capacity(rows.len());
    for (country, requests) in rows {
        let requests = requests.max(0);
        if requests < 5 {
            other_requests = other_requests.saturating_add(requests);
        } else {
            shares.push(PublicGeographyShare {
                country,
                requests,
                share_pct: share_pct(requests, total_requests),
            });
        }
    }
    if other_requests > 0 {
        shares.push(PublicGeographyShare {
            country: "Other countries".to_owned(),
            requests: other_requests,
            share_pct: share_pct(other_requests, total_requests),
        });
    }
    shares
}

/// Derive the estimated p50 and p99 from the code-owned bucket counts.
///
/// A quantile whose rank falls in a bounded band is that band's upper
/// bound, and the histogram's resolution bounds its error. A quantile whose
/// rank falls in the open-ended band has no upper bound, so its figure is
/// the band's lower edge and is published as a floor.
#[must_use]
pub fn latency_histogram_percentiles(
    buckets: &[i64; LATENCY_BUCKET_COUNT],
) -> Option<PublicLatencyPercentiles> {
    let total = buckets
        .iter()
        .map(|count| u64::try_from((*count).max(0)).unwrap_or_default())
        .fold(0_u64, u64::saturating_add);
    if total == 0 {
        return None;
    }
    let target = |percentile: u64| total.saturating_mul(percentile).saturating_add(99) / 100;
    let estimate = |rank: u64| {
        let mut cumulative = 0_u64;
        buckets.iter().enumerate().find_map(|(index, count)| {
            cumulative =
                cumulative.saturating_add(u64::try_from((*count).max(0)).unwrap_or_default());
            (cumulative >= rank).then(|| PublicQuantileEstimate {
                ms: latency_bucket_upper_bound_ms(index),
                lower_bound_only: latency_bucket_is_open(index),
            })
        })
    };
    Some(PublicLatencyPercentiles {
        p50: estimate(target(50))?,
        p99: estimate(target(99))?,
        resolution_ms: LATENCY_RESOLUTION_MS,
    })
}

/// Cache reads as a share of prompt tokens, rounded to one decimal.
///
/// Newly stored `input_tokens` excludes cache reads, so prompt size is
/// uncached input plus cache reads. Historical rows keep their original
/// counter meaning and therefore understate this share for their portion of a
/// mixed window. The figure is never called a hit rate.
pub fn cache_read_share_pct(cache_read: i64, input: i64) -> f64 {
    crate::wire::ir::CanonicalUsage::cache_read_share_pct_for_counts(
        u64::try_from(input.max(0)).unwrap_or_default(),
        u64::try_from(cache_read.max(0)).unwrap_or_default(),
    )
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
    /// The database the entry was fetched from.
    ///
    /// The cache is process-local and one process serves one database, so
    /// the identity always matches in production. It keeps two databases in
    /// one process - two test instances - from answering each other's read.
    database: String,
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
    async fn get_or_refresh<E, F, Fut>(
        &self,
        database: &str,
        fetch: F,
    ) -> Result<Arc<PublicStats>, E>
    where
        E: Send,
        F: FnOnce() -> Fut + Send,
        Fut: Future<Output = Result<PublicStats, E>> + Send,
    {
        let mut entry = self.entry.lock().await;
        if let Some(cached) = entry.as_ref()
            && cached.database == database
            && Instant::now().duration_since(cached.fetched_at) < self.ttl
        {
            return Ok(Arc::clone(&cached.stats));
        }

        self.refreshes.fetch_add(1, Ordering::Relaxed);
        let stats = Arc::new(fetch().await?);
        *entry = Some(CachedEntry {
            fetched_at: Instant::now(),
            database: database.to_owned(),
            stats: Arc::clone(&stats),
        });
        Ok(stats)
    }
}

const PERIOD_CACHE_SIZE: usize = PUBLIC_PERIODS.len();

struct PeriodCachedEntry {
    fetched_at: Instant,
    /// The database the entry was fetched from.
    ///
    /// One process serves one database, so the identity always matches in
    /// production. It keeps two databases in one process - two test
    /// instances - from answering each other's read.
    database: String,
    /// The operator mapping used to derive this projection's author shares.
    ///
    /// This stays on the entry, not the period slot: a reader that waited for
    /// an older refresh rechecks the completed entry under its own mapping.
    model_authors: Arc<BTreeMap<String, String>>,
    stats: Arc<PublicPeriodStats>,
}

/// One bounded cache slot per member of the closed period vocabulary.
///
/// Each slot owns its lock, so a slow refresh for one period neither answers
/// nor blocks a different period. The fixed array also bounds retained cache
/// entries to the eight code-owned periods.
struct PeriodSingleFlightCache {
    entries: [Mutex<Option<PeriodCachedEntry>>; PERIOD_CACHE_SIZE],
    refreshes: [AtomicUsize; PERIOD_CACHE_SIZE],
    ttl: Duration,
}

impl Default for PeriodSingleFlightCache {
    fn default() -> Self {
        Self {
            entries: std::array::from_fn(|_| Mutex::new(None)),
            refreshes: std::array::from_fn(|_| AtomicUsize::new(0)),
            ttl: CACHE_TTL,
        }
    }
}

impl PeriodSingleFlightCache {
    async fn get_or_refresh<E, F, Fut>(
        &self,
        period: PublicPeriod,
        database: &str,
        model_authors: Arc<BTreeMap<String, String>>,
        fetch: F,
    ) -> Result<Arc<PublicPeriodStats>, E>
    where
        E: Send,
        F: FnOnce() -> Fut + Send,
        Fut: Future<Output = Result<PublicPeriodStats, E>> + Send,
    {
        let index = period.cache_index();
        let mut entry = self.entries[index].lock().await;
        // The slot lock spans fetch; checking the exact mapping after acquiring
        // it makes an older in-flight refresh a miss for a caller with a new map.
        if let Some(cached) = entry.as_ref()
            && cached.database == database
            && cached.model_authors.as_ref() == model_authors.as_ref()
            && Instant::now().duration_since(cached.fetched_at) < self.ttl
        {
            return Ok(Arc::clone(&cached.stats));
        }

        self.refreshes[index].fetch_add(1, Ordering::Relaxed);
        let stats = Arc::new(fetch().await?);
        *entry = Some(PeriodCachedEntry {
            fetched_at: Instant::now(),
            database: database.to_owned(),
            model_authors: Arc::clone(&model_authors),
            stats: Arc::clone(&stats),
        });
        Ok(stats)
    }
}

fn process_cache() -> &'static SingleFlightCache {
    static CACHE: OnceLock<SingleFlightCache> = OnceLock::new();
    CACHE.get_or_init(SingleFlightCache::default)
}

fn process_period_cache() -> &'static PeriodSingleFlightCache {
    static CACHE: OnceLock<PeriodSingleFlightCache> = OnceLock::new();
    CACHE.get_or_init(PeriodSingleFlightCache::default)
}

fn model_id_query(sql_prefix: &str, model_count: usize) -> String {
    let placeholders = (1..=model_count)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{sql_prefix} ({placeholders})")
}

fn current_epoch_nanos() -> Option<i128> {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    i128::from(elapsed.as_secs())
        .checked_mul(1_000_000_000)?
        .checked_add(i128::from(elapsed.subsec_nanos()))
}

fn parse_decimal_component(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() || !bytes.iter().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn parse_observed_timestamp_nanos(value: &str) -> Option<i128> {
    let value = value.trim();
    let bytes = value.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }

    let year = parse_decimal_component(&bytes[0..4])?;
    let month = parse_decimal_component(&bytes[5..7])?;
    let day = parse_decimal_component(&bytes[8..10])?;
    let hour = parse_decimal_component(&bytes[11..13])?;
    let minute = parse_decimal_component(&bytes[14..16])?;
    let second = parse_decimal_component(&bytes[17..19])?;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.rem_euclid(4) == 0
            && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0) =>
        {
            29
        }
        2 => 28,
        _ => return None,
    };
    if !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }

    let mut cursor = 19;
    let mut fractional_nanos = 0_i128;
    if bytes.get(cursor) == Some(&b'.') {
        cursor += 1;
        let start = cursor;
        while bytes.get(cursor).is_some_and(|byte| byte.is_ascii_digit()) {
            cursor += 1;
        }
        let digits = &bytes[start..cursor];
        if digits.is_empty() {
            return None;
        }
        let used_digits = digits.len().min(9);
        let fraction = digits
            .iter()
            .take(used_digits)
            .fold(0_i128, |value, digit| {
                value * 10 + i128::from(*digit - b'0')
            });
        fractional_nanos = fraction * 10_i128.pow((9 - used_digits) as u32);
    }

    let suffix = &bytes[cursor..];
    let offset_seconds = if suffix.is_empty() || suffix == b"Z" || suffix == b"z" {
        0
    } else {
        let (&sign, offset) = suffix.split_first()?;
        let direction = match sign {
            b'+' => 1_i64,
            b'-' => -1_i64,
            _ => return None,
        };
        let (hours, minutes) = if offset.len() == 5 && offset[2] == b':' {
            (
                parse_decimal_component(&offset[0..2])?,
                parse_decimal_component(&offset[3..5])?,
            )
        } else if offset.len() == 4 {
            (
                parse_decimal_component(&offset[0..2])?,
                parse_decimal_component(&offset[2..4])?,
            )
        } else {
            return None;
        };
        if hours > 23 || minutes > 59 {
            return None;
        }
        direction * (hours * 3_600 + minutes * 60)
    };

    let shifted_year = year - i64::from(month <= 2);
    let era = if shifted_year >= 0 {
        shifted_year / 400
    } else {
        (shifted_year - 399) / 400
    };
    let year_of_era = shifted_year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days_since_epoch = era * 146_097 + day_of_era - 719_468;
    let local_seconds = days_since_epoch * 86_400 + hour * 3_600 + minute * 60 + second;
    let utc_seconds = local_seconds.checked_sub(offset_seconds)?;
    i128::from(utc_seconds)
        .checked_mul(1_000_000_000)?
        .checked_add(fractional_nanos)
}

fn observed_age(observed_at: &str, now_nanos: Option<i128>) -> Option<String> {
    let now_nanos = now_nanos?;
    let observed_nanos = parse_observed_timestamp_nanos(observed_at)?;
    let elapsed_nanos = now_nanos.checked_sub(observed_nanos)?;
    if elapsed_nanos < 0 {
        return None;
    }
    let elapsed_seconds = elapsed_nanos / 1_000_000_000;
    if elapsed_seconds < 60 {
        return Some("just now".to_owned());
    }
    let (count, unit) = if elapsed_seconds < 60 * 60 {
        (elapsed_seconds / 60, "minute")
    } else if elapsed_seconds < 24 * 60 * 60 {
        (elapsed_seconds / (60 * 60), "hour")
    } else {
        (elapsed_seconds / (24 * 60 * 60), "day")
    };
    let plural = if count == 1 { "" } else { "s" };
    Some(format!("{count} {unit}{plural} ago"))
}

/// Validate one benchmark observation with the public reader's own rules.
///
/// The public reader is the authority on what a publishable row is, so a
/// writer calls this instead of duplicating the rules: the row is rendered
/// through `parse_public_benchmarks` and rejected when that reader would
/// drop it. A row the writer accepts is therefore a row the page publishes.
pub(crate) fn validate_public_benchmark_row(
    name: &str,
    score: f64,
    source: &str,
    observed_at: &str,
) -> Result<(), String> {
    if !score.is_finite() {
        return Err("benchmark score must be a finite number".to_owned());
    }
    if name.trim().is_empty() {
        return Err("benchmark name must not be empty".to_owned());
    }
    if source.trim().is_empty() {
        return Err("benchmark source must not be empty".to_owned());
    }
    let row = json!({
        "name": name.trim(),
        "score": score,
        "source": source.trim(),
        "observed_at": observed_at,
    });
    let envelope = json!({ "benchmarks": [row] });
    let serialized = serde_json::to_string(&envelope)
        .map_err(|error| format!("benchmark row is not serializable: {error}"))?;
    if parse_public_benchmarks(&serialized, current_epoch_nanos()).is_empty() {
        return Err("benchmark row is not publishable".to_owned());
    }
    Ok(())
}

fn parse_public_benchmarks(detail_json: &str, now_nanos: Option<i128>) -> Vec<PublicBenchmark> {
    let Ok(detail) = serde_json::from_str::<Value>(detail_json) else {
        return Vec::new();
    };
    let Some(rows) = detail.get("benchmarks").and_then(Value::as_array) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let name = row
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| row.get("benchmark").and_then(Value::as_str))?
                .trim();
            if name.is_empty() {
                return None;
            }
            let score = row
                .get("score")
                .and_then(Value::as_f64)
                .filter(|score| score.is_finite())?;
            let source = row.get("source").and_then(Value::as_str)?.trim();
            if source.is_empty() {
                return None;
            }
            let observed_at = row.get("observed_at").and_then(Value::as_str)?;
            let observed_age = observed_age(observed_at, now_nanos)?;
            Some(PublicBenchmark {
                name: name.to_owned(),
                score,
                source: source.to_owned(),
                observed_at: observed_at.to_owned(),
                observed_age,
            })
        })
        .collect()
}

/// The raw benchmark inputs a bounded list of model ids reads.
///
/// The connection-level reader fills this inside an existing gate
/// acquisition; parsing the stored metadata JSON happens afterwards, outside
/// the gate, so a composed page read never holds the gate across parsing.
pub(crate) struct PublicBenchmarkInputs {
    model_ids: Vec<String>,
    configured_hidden: BTreeSet<String>,
    stored_hidden: BTreeSet<String>,
    metadata_rows: Vec<(String, String)>,
}

impl PublicBenchmarkInputs {
    /// Prepare the inputs for one bounded model list.
    pub(crate) fn new(model_ids: &[String], hidden_sources: &BTreeSet<String>) -> Self {
        let configured_hidden = model_ids
            .iter()
            .filter(|model_id| hidden_sources.contains(*model_id))
            .cloned()
            .collect::<BTreeSet<_>>();
        Self {
            model_ids: model_ids.to_vec(),
            configured_hidden,
            stored_hidden: BTreeSet::new(),
            metadata_rows: Vec::new(),
        }
    }

    /// Build the published projection for the prepared model list.
    pub(crate) fn into_groups(self) -> Vec<PublicModelBenchmarks> {
        let metadata_by_model = self.metadata_rows.into_iter().collect::<BTreeMap<_, _>>();
        let now_nanos = current_epoch_nanos();
        self.model_ids
            .iter()
            .map(|model_id| {
                let sources_hidden = self.configured_hidden.contains(model_id)
                    || self.stored_hidden.contains(model_id);
                let benchmarks = if sources_hidden {
                    Vec::new()
                } else {
                    metadata_by_model
                        .get(model_id)
                        .map(|detail| parse_public_benchmarks(detail, now_nanos))
                        .unwrap_or_default()
                };
                PublicModelBenchmarks {
                    model_id: model_id.clone(),
                    benchmarks,
                    sources_hidden,
                }
            })
            .collect()
    }
}

/// Read the benchmark tables for a prepared, bounded model list on a
/// connection an existing acquisition already holds.
///
/// A list above the leaderboard bound, or an empty one, queries neither
/// metadata table. A query failure leaves the stored inputs empty, exactly as
/// the standalone reader's fail-closed fallback does, so a page composing this
/// read keeps its published set when the benchmark projection is unavailable.
pub(crate) fn read_public_benchmarks_on_connection(
    connection: &Connection,
    mut inputs: PublicBenchmarkInputs,
) -> PublicBenchmarkInputs {
    if inputs.model_ids.is_empty() || inputs.model_ids.len() > PUBLIC_BENCHMARK_MODEL_LIMIT {
        return inputs;
    }
    let override_sql = model_id_query(PUBLIC_BENCHMARK_OVERRIDE_SQL, inputs.model_ids.len());
    let stored_hidden = (|| -> rusqlite::Result<BTreeSet<String>> {
        let mut statement = connection.prepare(&override_sql)?;
        let rows = statement.query_map(params_from_iter(inputs.model_ids.iter()), |row| {
            row.get::<_, String>(0)
        })?;
        rows.collect::<Result<BTreeSet<_>, _>>()
    })();
    let Ok(stored_hidden) = stored_hidden else {
        return inputs;
    };
    inputs.stored_hidden = stored_hidden;
    let readable_ids = inputs
        .model_ids
        .iter()
        .filter(|model_id| {
            !inputs.configured_hidden.contains(*model_id)
                && !inputs.stored_hidden.contains(*model_id)
        })
        .cloned()
        .collect::<Vec<_>>();
    if readable_ids.is_empty() {
        return inputs;
    }
    let metadata_sql = model_id_query(PUBLIC_BENCHMARK_METADATA_SQL, readable_ids.len());
    let Ok(mut statement) = connection.prepare(&metadata_sql) else {
        return inputs;
    };
    let Ok(rows) = statement.query_map(params_from_iter(readable_ids.iter()), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) else {
        return inputs;
    };
    inputs.metadata_rows = rows.collect::<Result<Vec<_>, _>>().unwrap_or_default();
    inputs
}

/// Read the published benchmark projection for the given model ids.
///
/// The result contains one entry per requested model id, in the order given.
/// Callers must keep the list within the 25-model leaderboard bound. An
/// oversized list fails closed without querying either metadata table.
pub async fn public_benchmarks(
    database: &Database,
    model_ids: &[String],
    hidden_sources: &BTreeSet<String>,
) -> Vec<PublicModelBenchmarks> {
    if model_ids.is_empty() {
        return Vec::new();
    }
    let prepared = PublicBenchmarkInputs::new(model_ids, hidden_sources);
    if model_ids.len() > PUBLIC_BENCHMARK_MODEL_LIMIT {
        return prepared.into_groups();
    }
    let requested_ids = model_ids.to_vec();
    let hidden_sources = hidden_sources.clone();
    let query_result = database
        .call(move |connection| {
            let inputs = PublicBenchmarkInputs::new(&requested_ids, &hidden_sources);
            Ok(read_public_benchmarks_on_connection(connection, inputs))
        })
        .await;
    match query_result {
        Ok(inputs) => inputs.into_groups(),
        Err(_) => prepared.into_groups(),
    }
}

/// Read one selected public period through its process-local 60-second single-flight cache.
pub async fn cached_for_period(
    database: &crate::db::Database,
    period: PublicPeriod,
    model_authors: &BTreeMap<String, String>,
) -> Result<Arc<PublicPeriodStats>, crate::db::DatabaseError> {
    let repository = crate::db::UsageRollupRepository::new(database);
    let model_authors = Arc::new(model_authors.clone());
    let database_identity = database.config().path.clone();
    process_period_cache()
        .get_or_refresh(
            period,
            &database_identity,
            Arc::clone(&model_authors),
            move || async move {
                repository
                    .public_stats_for_period(period, &model_authors)
                    .await
            },
        )
        .await
}

/// Read public statistics through a process-local 60-second single-flight cache.
pub async fn cached(
    database: &crate::db::Database,
) -> Result<Arc<PublicStats>, crate::db::DatabaseError> {
    let repository = crate::db::UsageRollupRepository::new(database);
    let database_identity = database.config().path.clone();
    process_cache()
        .get_or_refresh(&database_identity, move || async move {
            repository.public_stats().await
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::PUBLIC_WEEK_SERIES_MODEL_LIMIT;
    use super::{
        CACHE_TTL, PUBLIC_PERIODS, PUBLIC_STATS_BUCKET_LIMIT, PUBLIC_STATS_READ_LIMIT,
        PeriodSingleFlightCache, PublicAuthorShare, PublicGeographyShare, PublicMemberCount,
        PublicModelStat, PublicMonth, PublicPeriod, PublicPeriodError, PublicPeriodGranularity,
        PublicPeriodSource, PublicPeriodStats, PublicPeriodTotals, PublicStats,
        PublicStatsReadBudget, PublicStatsReadVerdict, PublicStatsTotals, PublicWeek,
        PublicWeeklyRetention, SingleFlightCache, cache_read_share_pct, change_pct,
        latency_histogram_percentiles, project_author_shares, project_geography_shares,
        project_provider_shares, share_pct,
    };
    use crate::db::repositories::{
        PUBLIC_MONTH_MODELS_SQL, PUBLIC_MONTH_SERIES_SQL, PUBLIC_MONTH_TOTALS_SQL,
        PUBLIC_STATS_MODELS_SQL, PUBLIC_STATS_SERIES_SQL, PUBLIC_STATS_TOTALS_SQL,
        PUBLIC_WEEK_MODELS_SQL, PUBLIC_WEEK_PREVIOUS_MODELS_SQL, PUBLIC_WEEK_SERIES_SQL,
        PUBLIC_WEEK_TOTALS_SQL,
    };
    use std::collections::BTreeMap;
    use std::net::{IpAddr, Ipv6Addr};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::{Barrier, oneshot};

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

    fn period_stats_fixture(period: PublicPeriod) -> PublicPeriodStats {
        PublicPeriodStats {
            period,
            source: if period.is_request_backed() {
                PublicPeriodSource::Requests
            } else {
                PublicPeriodSource::UsageRollups
            },
            window_seconds: period.span().as_secs(),
            generated_at: period.token().to_owned(),
            granularity: if period.is_request_backed() {
                PublicPeriodGranularity::Hour
            } else {
                PublicPeriodGranularity::Day
            },
            totals: PublicPeriodTotals::default(),
            models: Vec::new(),
            series: Vec::new(),
            distinct_members: PublicMemberCount {
                window_label: "24h",
                window_seconds: super::PUBLIC_STATS_WINDOW_SECONDS,
                distinct_members: None,
                withheld: true,
                shared_key_traffic_excluded: true,
            },
            weekly_retention: PublicWeeklyRetention {
                window_label: "30d",
                window_seconds: super::PUBLIC_MONTH_WINDOW_SECONDS,
                cohort_days: 7,
                retention_pct: None,
                cohort_members: None,
                retained_members: None,
                withheld: true,
            },
            provider_shares: Vec::new(),
            author_shares: Vec::new(),
            geography_shares: Vec::new(),
            histogram_percentiles: None,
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
    fn period_tokens_are_a_closed_grammar_with_typed_refusals() {
        let expected = [
            ("1h", PublicPeriod::OneHour),
            ("6h", PublicPeriod::SixHours),
            ("12h", PublicPeriod::TwelveHours),
            ("24h", PublicPeriod::Day),
            ("2d", PublicPeriod::TwoDays),
            ("7d", PublicPeriod::Week),
            ("14d", PublicPeriod::TwoWeeks),
            ("30d", PublicPeriod::Month),
        ];
        assert_eq!(PUBLIC_PERIODS, expected.map(|(token, _)| token));
        for (token, period) in expected {
            assert_eq!(PublicPeriod::from_token(token), Ok(period));
            assert_eq!(period.token(), token);
        }
        assert_eq!(PublicPeriod::default_period(), PublicPeriod::Week);
        assert_eq!(PublicPeriod::from_token(""), Err(PublicPeriodError::Empty));
        for token in ["1H", "1", "h", "1234h", "1.5d", "+1d"] {
            assert_eq!(
                PublicPeriod::from_token(token),
                Err(PublicPeriodError::Malformed),
                "{token:?} is not in the token grammar"
            );
        }
        for token in ["2h", "1d", "3d"] {
            assert_eq!(
                PublicPeriod::from_token(token),
                Err(PublicPeriodError::Unknown)
            );
        }
        for token in ["0h", "0d", "31d"] {
            assert_eq!(
                PublicPeriod::from_token(token),
                Err(PublicPeriodError::OutOfRange)
            );
        }
        assert_eq!(PublicPeriod::OneHour.span().as_secs(), 3_600);
        assert!(PublicPeriod::Day.is_request_backed());
        assert!(!PublicPeriod::TwoDays.is_request_backed());
    }

    #[test]
    fn histogram_percentiles_use_cumulative_bucket_upper_bounds() {
        let mut buckets = [0_i64; crate::public_latency::LATENCY_BUCKET_COUNT];
        buckets[1] = 1;
        buckets[7] = 1;
        let percentiles = latency_histogram_percentiles(&buckets).expect("observations exist");
        assert_eq!(percentiles.p50.ms, 25);
        assert_eq!(percentiles.p99.ms, 2_000);
        assert!(!percentiles.p50.lower_bound_only);
        assert!(!percentiles.p99.lower_bound_only);
        assert_eq!(
            percentiles.resolution_ms,
            crate::public_latency::LATENCY_RESOLUTION_MS
        );
        assert_eq!(
            latency_histogram_percentiles(&[0; crate::public_latency::LATENCY_BUCKET_COUNT]),
            None
        );
        let mut negative_only = [0_i64; crate::public_latency::LATENCY_BUCKET_COUNT];
        negative_only[0] = -4;
        assert_eq!(latency_histogram_percentiles(&negative_only), None);
    }

    #[test]
    fn an_open_ended_quantile_is_published_as_a_floor() {
        let mut buckets = [0_i64; crate::public_latency::LATENCY_BUCKET_COUNT];
        buckets[3] = 95;
        buckets[10] = 5;
        let percentiles = latency_histogram_percentiles(&buckets).expect("observations exist");
        assert_eq!(percentiles.p50.ms, 100);
        assert!(!percentiles.p50.lower_bound_only);
        assert_eq!(percentiles.p99.ms, 10_000);
        assert!(percentiles.p99.lower_bound_only);
    }

    #[test]
    fn share_projections_keep_denominators_and_suppress_small_groups() {
        let providers = project_provider_shares(
            vec![
                ("small".to_owned(), 9),
                ("one-percent".to_owned(), 10),
                ("large".to_owned(), 981),
            ],
            1_000,
        );
        assert_eq!(providers.len(), 3);
        assert_eq!(providers[0].provider_id, "one-percent");
        assert_eq!(providers[0].requests, 10);
        assert_eq!(providers[0].share_pct, 1.0);
        assert_eq!(providers[1].provider_id, "large");
        assert_eq!(providers[1].share_pct, 98.1);
        assert_eq!(providers[2].provider_id, "Other providers");
        assert_eq!(providers[2].requests, 9);
        assert_eq!(providers[2].share_pct, 0.9);

        let authors = BTreeMap::from([
            ("mapped-a".to_owned(), "Author A".to_owned()),
            ("mapped-b".to_owned(), "Author B".to_owned()),
        ]);
        let author_shares = project_author_shares(
            vec![
                ("mapped-a".to_owned(), 40),
                ("mapped-b".to_owned(), 10),
                ("unmapped".to_owned(), 50),
            ],
            100,
            &authors,
        );
        assert_eq!(author_shares.len(), 3);
        let author_a = author_shares
            .iter()
            .find(|share| share.author.as_deref() == Some("Author A"))
            .expect("mapped author A is retained");
        assert_eq!(author_a.share_pct, 40.0);
        let author_b = author_shares
            .iter()
            .find(|share| share.author.as_deref() == Some("Author B"))
            .expect("mapped author B is retained");
        assert_eq!(author_b.share_pct, 10.0);
        let unmapped = author_shares
            .iter()
            .find(|share| share.author.is_none())
            .expect("unmapped traffic remains separate");
        assert_eq!(unmapped.requests, 50);

        let geography =
            project_geography_shares(vec![("US".to_owned(), 5), ("GB".to_owned(), 4)], 9);
        assert_eq!(
            geography,
            vec![
                PublicGeographyShare {
                    country: "US".to_owned(),
                    requests: 5,
                    share_pct: 55.6
                },
                PublicGeographyShare {
                    country: "Other countries".to_owned(),
                    requests: 4,
                    share_pct: 44.4
                },
            ]
        );
        let empty: Vec<PublicAuthorShare> = project_author_shares(Vec::new(), 0, &authors);
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn period_cache_isolates_entries_and_single_flights_each_period() {
        const READERS: usize = 16;
        let cache = Arc::new(PeriodSingleFlightCache::default());
        let start = Arc::new(Barrier::new(READERS + 1));
        let fetches = Arc::new(AtomicUsize::new(0));
        let mut readers = Vec::with_capacity(READERS);
        for _ in 0..READERS {
            let cache = Arc::clone(&cache);
            let start = Arc::clone(&start);
            let fetches = Arc::clone(&fetches);
            readers.push(tokio::spawn(async move {
                start.wait().await;
                cache
                    .get_or_refresh(
                        PublicPeriod::Week,
                        "test-database",
                        Arc::new(BTreeMap::new()),
                        move || async move {
                            fetches.fetch_add(1, Ordering::Relaxed);
                            Ok::<_, ()>(period_stats_fixture(PublicPeriod::Week))
                        },
                    )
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
        .expect("same-period cache readers finish within the bound");
        assert_eq!(fetches.load(Ordering::Relaxed), 1);
        assert_eq!(
            cache.refreshes[PublicPeriod::Week.cache_index()].load(Ordering::Relaxed),
            1
        );

        let month = cache
            .get_or_refresh(
                PublicPeriod::Month,
                "test-database",
                Arc::new(BTreeMap::new()),
                || async { Ok::<_, ()>(period_stats_fixture(PublicPeriod::Month)) },
            )
            .await
            .expect("month refresh succeeds");
        let week = cache
            .get_or_refresh::<(), _, _>(
                PublicPeriod::Week,
                "test-database",
                Arc::new(BTreeMap::new()),
                || async { panic!("fresh week entry must not refresh") },
            )
            .await
            .expect("cached week read succeeds");
        assert_eq!(month.period, PublicPeriod::Month);
        assert_eq!(week.period, PublicPeriod::Week);
        assert_eq!(
            cache.refreshes[PublicPeriod::Month.cache_index()].load(Ordering::Relaxed),
            1
        );
        assert!(!Arc::ptr_eq(&month, &week));
    }

    #[tokio::test]
    async fn period_cache_reuses_unchanged_mapping_and_refreshes_changed_mapping() {
        let cache = PeriodSingleFlightCache::default();
        let period = PublicPeriod::Week;
        let authors = Arc::new(BTreeMap::from([(
            "model-a".to_owned(),
            "Original Author".to_owned(),
        )]));
        let first = cache
            .get_or_refresh(period, "test-database", Arc::clone(&authors), || async {
                let mut stats = period_stats_fixture(period);
                stats.generated_at = "original mapping".to_owned();
                Ok::<_, ()>(stats)
            })
            .await
            .expect("first mapping refresh succeeds");
        let same = cache
            .get_or_refresh::<(), _, _>(
                period,
                "test-database",
                Arc::new(BTreeMap::from([(
                    "model-a".to_owned(),
                    "Original Author".to_owned(),
                )])),
                || async { panic!("an unchanged mapping must reuse its entry") },
            )
            .await
            .expect("unchanged mapping is a cache hit");
        assert!(Arc::ptr_eq(&first, &same));
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            1,
            "an unchanged mapping must not trigger a second refresh"
        );

        let changed = cache
            .get_or_refresh(
                period,
                "test-database",
                Arc::new(BTreeMap::from([(
                    "model-a".to_owned(),
                    "Corrected Author".to_owned(),
                )])),
                || async {
                    let mut stats = period_stats_fixture(period);
                    stats.generated_at = "corrected mapping".to_owned();
                    Ok::<_, ()>(stats)
                },
            )
            .await
            .expect("changed mapping refresh succeeds");
        assert_eq!(changed.generated_at, "corrected mapping");
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            2
        );
    }

    #[tokio::test]
    async fn mapping_change_during_in_flight_refresh_rechecks_the_completed_entry() {
        let cache = Arc::new(PeriodSingleFlightCache::default());
        let period = PublicPeriod::Week;
        let old_authors = Arc::new(BTreeMap::from([(
            "model-a".to_owned(),
            "Old Author".to_owned(),
        )]));
        let new_authors = Arc::new(BTreeMap::from([(
            "model-a".to_owned(),
            "New Author".to_owned(),
        )]));
        let (refresh_started_tx, refresh_started_rx) = oneshot::channel();
        let (release_refresh_tx, release_refresh_rx) = oneshot::channel();
        let old_reader = {
            let cache = Arc::clone(&cache);
            let old_authors = Arc::clone(&old_authors);
            tokio::spawn(async move {
                cache
                    .get_or_refresh(period, "test-database", old_authors, move || async move {
                        refresh_started_tx
                            .send(())
                            .expect("the test is waiting for the refresh boundary");
                        release_refresh_rx
                            .await
                            .expect("the test releases the old refresh");
                        let mut stats = period_stats_fixture(period);
                        stats.generated_at = "old mapping".to_owned();
                        Ok::<_, ()>(stats)
                    })
                    .await
            })
        };
        tokio::time::timeout(Duration::from_secs(2), refresh_started_rx)
            .await
            .expect("old mapping refresh starts within the bound")
            .expect("old refresh start signal is sent");

        let (new_reader_started_tx, new_reader_started_rx) = oneshot::channel();
        let new_reader = {
            let cache = Arc::clone(&cache);
            tokio::spawn(async move {
                new_reader_started_tx
                    .send(())
                    .expect("the test waits for the new reader to reach the cache");
                cache
                    .get_or_refresh(period, "test-database", new_authors, || async {
                        let mut stats = period_stats_fixture(period);
                        stats.generated_at = "new mapping".to_owned();
                        Ok::<_, ()>(stats)
                    })
                    .await
            })
        };
        tokio::time::timeout(Duration::from_secs(2), new_reader_started_rx)
            .await
            .expect("new mapping reader reaches the cache within the bound")
            .expect("new reader start signal is sent");
        // The new reader continues directly to the locked slot and waits there
        // before this task resumes and releases the old mapping's refresh.
        release_refresh_tx
            .send(())
            .expect("the old refresh is still waiting to be released");

        let (old, new) = tokio::time::timeout(Duration::from_secs(2), async {
            (
                old_reader.await.expect("old reader joins"),
                new_reader.await.expect("new reader joins"),
            )
        })
        .await
        .expect("both mapping reads finish within the bound");
        assert_eq!(
            old.expect("old mapping refresh succeeds").generated_at,
            "old mapping"
        );
        assert_eq!(
            new.expect("new mapping refresh succeeds").generated_at,
            "new mapping"
        );
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            2,
            "the reader waiting behind the old refresh must refresh under its mapping"
        );
    }

    #[tokio::test]
    async fn failed_old_mapping_refresh_does_not_serve_its_cached_entry_to_new_mapping() {
        let period = PublicPeriod::Week;
        let old_authors = Arc::new(BTreeMap::from([(
            "model-a".to_owned(),
            "Old Author".to_owned(),
        )]));
        let mut cache = PeriodSingleFlightCache::default();
        let old = cache
            .get_or_refresh(
                period,
                "test-database",
                Arc::clone(&old_authors),
                || async {
                    let mut stats = period_stats_fixture(period);
                    stats.generated_at = "old cached mapping".to_owned();
                    Ok::<_, ()>(stats)
                },
            )
            .await
            .expect("old mapping is cached");
        assert_eq!(old.generated_at, "old cached mapping");
        cache.ttl = Duration::ZERO;
        let cache = Arc::new(cache);
        let (refresh_started_tx, refresh_started_rx) = oneshot::channel();
        let (release_refresh_tx, release_refresh_rx) = oneshot::channel();
        let old_refresh = {
            let cache = Arc::clone(&cache);
            tokio::spawn(async move {
                cache
                    .get_or_refresh(period, "test-database", old_authors, move || async move {
                        refresh_started_tx
                            .send(())
                            .expect("the test is waiting for the failing refresh");
                        release_refresh_rx
                            .await
                            .expect("the test releases the failing refresh");
                        Err::<PublicPeriodStats, _>("old mapping refresh failed")
                    })
                    .await
            })
        };
        tokio::time::timeout(Duration::from_secs(2), refresh_started_rx)
            .await
            .expect("old mapping refresh starts within the bound")
            .expect("old refresh start signal is sent");
        let new_authors = Arc::new(BTreeMap::from([(
            "model-a".to_owned(),
            "New Author".to_owned(),
        )]));
        release_refresh_tx
            .send(())
            .expect("the old refresh is still waiting to be released");
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), old_refresh)
                .await
                .expect("failed old refresh finishes within the bound")
                .expect("old refresh task joins"),
            Err("old mapping refresh failed")
        );

        // Restore the normal lifetime while retaining the old entry left by
        // the failed refresh; only mapping identity should make it a miss.
        let mut cache = Arc::try_unwrap(cache)
            .ok()
            .expect("no cache readers remain after the failed refresh");
        cache.ttl = CACHE_TTL;
        let cache = Arc::new(cache);
        let new = cache
            .get_or_refresh(period, "test-database", new_authors, || async {
                let mut stats = period_stats_fixture(period);
                stats.generated_at = "new mapping".to_owned();
                Ok::<_, ()>(stats)
            })
            .await
            .expect("new mapping refresh succeeds rather than serving the old entry");
        assert_eq!(new.generated_at, "new mapping");
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            3
        );
    }

    #[tokio::test]
    async fn different_periods_refresh_independently() {
        let cache = Arc::new(PeriodSingleFlightCache::default());
        let rendezvous = Arc::new(Barrier::new(2));
        let left = {
            let cache = Arc::clone(&cache);
            let rendezvous = Arc::clone(&rendezvous);
            tokio::spawn(async move {
                cache
                    .get_or_refresh(
                        PublicPeriod::OneHour,
                        "test-database",
                        Arc::new(BTreeMap::new()),
                        move || async move {
                            rendezvous.wait().await;
                            Ok::<_, ()>(period_stats_fixture(PublicPeriod::OneHour))
                        },
                    )
                    .await
            })
        };
        let right = {
            let cache = Arc::clone(&cache);
            let rendezvous = Arc::clone(&rendezvous);
            tokio::spawn(async move {
                cache
                    .get_or_refresh(
                        PublicPeriod::Month,
                        "test-database",
                        Arc::new(BTreeMap::new()),
                        move || async move {
                            rendezvous.wait().await;
                            Ok::<_, ()>(period_stats_fixture(PublicPeriod::Month))
                        },
                    )
                    .await
            })
        };
        let (left, right) = tokio::time::timeout(Duration::from_secs(2), async {
            (
                left.await.expect("left joins"),
                right.await.expect("right joins"),
            )
        })
        .await
        .expect("different period refreshes must not block each other");
        assert_eq!(left.expect("left succeeds").period, PublicPeriod::OneHour);
        assert_eq!(right.expect("right succeeds").period, PublicPeriod::Month);
    }

    #[tokio::test]
    async fn period_cache_ttl_and_failed_refresh_leave_the_entry_retryable() {
        let mut cache = PeriodSingleFlightCache::default();
        assert_eq!(cache.ttl, CACHE_TTL);
        let period = PublicPeriod::Week;
        assert_eq!(
            cache
                .get_or_refresh(
                    period,
                    "test-database",
                    Arc::new(BTreeMap::new()),
                    || async { Err::<PublicPeriodStats, _>("failed") }
                )
                .await,
            Err("failed")
        );
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            1
        );
        let first = cache
            .get_or_refresh(
                period,
                "test-database",
                Arc::new(BTreeMap::new()),
                || async { Ok::<_, &str>(period_stats_fixture(period)) },
            )
            .await
            .expect("a failed read can be retried");
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            2
        );

        cache.ttl = Duration::ZERO;
        assert_eq!(
            cache
                .get_or_refresh(
                    period,
                    "test-database",
                    Arc::new(BTreeMap::new()),
                    || async { Err::<PublicPeriodStats, _>("failed again") }
                )
                .await,
            Err("failed again")
        );
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            3
        );
        let second = cache
            .get_or_refresh(
                period,
                "test-database",
                Arc::new(BTreeMap::new()),
                || async { Ok::<_, &str>(period_stats_fixture(period)) },
            )
            .await
            .expect("an expired failed refresh is retried rather than served stale");
        assert_eq!(
            cache.refreshes[period.cache_index()].load(Ordering::Relaxed),
            4
        );
        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn share_and_cache_ratios_are_defined_at_zero_and_non_zero_denominators() {
        assert_eq!(share_pct(0, 0), 0.0);
        assert_eq!(share_pct(5, 0), 0.0);
        assert_eq!(share_pct(0, 10), 0.0);
        assert_eq!(share_pct(10, 10), 100.0);
        assert_eq!(share_pct(1, 3), 33.3);
        assert_eq!(share_pct(-1, 10), 0.0);
        // Cache reads are divided by the canonical prompt size: uncached
        // input plus cache reads.
        assert_eq!(cache_read_share_pct(0, 0), 0.0);
        assert_eq!(cache_read_share_pct(50, 50), 50.0);
        assert_eq!(cache_read_share_pct(25, 75), 25.0);
        assert_eq!(cache_read_share_pct(-5, 0), 0.0);
    }

    #[tokio::test]
    async fn the_period_cache_separates_one_database_from_another() {
        let cache = PeriodSingleFlightCache::default();
        let first = cache
            .get_or_refresh(
                PublicPeriod::Month,
                "database-one",
                Arc::new(BTreeMap::new()),
                || async { Ok::<_, ()>(period_stats_fixture(PublicPeriod::Month)) },
            )
            .await
            .expect("the first refresh succeeds");
        let same = cache
            .get_or_refresh(
                PublicPeriod::Month,
                "database-one",
                Arc::new(BTreeMap::new()),
                || async { Ok::<_, &str>(period_stats_fixture(PublicPeriod::Month)) },
            )
            .await
            .expect("the same database is answered from the cache");
        assert_eq!(first, same);
        assert_eq!(
            cache.refreshes[PublicPeriod::Month.cache_index()].load(Ordering::Relaxed),
            1,
            "the same database must be answered from the cache"
        );

        let other = cache
            .get_or_refresh(
                PublicPeriod::Month,
                "database-two",
                Arc::new(BTreeMap::new()),
                || async { Ok::<_, &str>(period_stats_fixture(PublicPeriod::Month)) },
            )
            .await
            .expect("another database refreshes rather than reusing the entry");
        assert_eq!(
            cache.refreshes[PublicPeriod::Month.cache_index()].load(Ordering::Relaxed),
            2,
            "an entry read from another database must be treated as a miss"
        );
        assert_eq!(first, other);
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
                    .get_or_refresh("test-database", || async { Ok::<_, ()>(stats_fixture()) })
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
            cache.get_or_refresh("test-database", || async { Ok::<_, ()>(stats_fixture()) }),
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

#[cfg(test)]
mod benchmark_projection_tests {
    use super::{
        PUBLIC_BENCHMARK_METADATA_SQL, PUBLIC_BENCHMARK_MODEL_LIMIT, PUBLIC_BENCHMARK_OVERRIDE_SQL,
        model_id_query, observed_age, parse_observed_timestamp_nanos,
    };

    #[test]
    fn benchmark_queries_use_only_bounded_parameterized_model_id_reads() {
        assert_eq!(PUBLIC_BENCHMARK_MODEL_LIMIT, 25);
        let override_sql =
            model_id_query(PUBLIC_BENCHMARK_OVERRIDE_SQL, PUBLIC_BENCHMARK_MODEL_LIMIT);
        let metadata_sql =
            model_id_query(PUBLIC_BENCHMARK_METADATA_SQL, PUBLIC_BENCHMARK_MODEL_LIMIT);
        for sql in [&override_sql, &metadata_sql] {
            assert_eq!(sql.matches('?').count(), PUBLIC_BENCHMARK_MODEL_LIMIT);
            assert!(sql.ends_with("?25)"));
            assert!(!sql.contains("SELECT *"));
        }
        assert!(override_sql.starts_with("SELECT model_id FROM model_info_overrides"));
        assert!(metadata_sql.starts_with("SELECT model_id, detail_json FROM model_info_canonical"));
        assert!(!metadata_sql.contains("provider_id"));
        assert!(!metadata_sql.contains("account_id"));
        assert!(!metadata_sql.contains("cost_microdollars"));
    }

    #[test]
    fn benchmark_observation_age_parses_utc_and_offsets_and_rejects_invalid_or_future_values() {
        let utc = parse_observed_timestamp_nanos("2026-09-01T00:00:00Z")
            .expect("the UTC observation parses");
        let offset = parse_observed_timestamp_nanos("2026-09-01T02:00:00+02:00")
            .expect("the offset observation parses");
        assert_eq!(utc, offset);
        assert_eq!(
            observed_age(
                "2026-09-01T00:00:00Z",
                Some(utc + 3 * 60 * 60 * 1_000_000_000)
            ),
            Some("3 hours ago".to_owned())
        );
        assert_eq!(
            observed_age("2026-02-30T00:00:00Z", Some(utc)),
            None,
            "an invalid calendar date is not publishable"
        );
        assert_eq!(
            observed_age("2026-09-01T00:00:01Z", Some(utc)),
            None,
            "a future observation has no computable age"
        );
    }
}
