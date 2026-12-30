//! Shared public data-transfer shapes owned by the persistence boundary.

use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub api_key_env: String,
    pub enabled: bool,
    pub weight: f64,
    pub provider_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccountConfig {
    pub name: String,
    pub api_key_env: String,
    pub enabled: bool,
    pub weight: f64,
    pub provider_id: String,
}

impl AccountConfig {
    pub fn new(name: impl Into<String>, api_key_env: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            api_key_env: api_key_env.into(),
            enabled: true,
            weight: 1.0,
            provider_id: "opencode-go".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub model_id: String,
    pub display_name: Option<String>,
    pub protocol: String,
    pub provider_id: String,
    pub resolution_status: String,
}

/// Raw durable global catalog identity. JSON remains advisory and is parsed
/// by the catalog boundary, not by the SQL row mapper.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogModel {
    pub model_id: String,
    pub display_name: Option<String>,
    pub protocol: String,
    pub capabilities: String,
    pub source_metadata: String,
    pub protocol_source: Option<String>,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub resolution_status: String,
    pub provider_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderModelMetadata {
    pub model_id: String,
    pub provider_id: String,
    pub display_name: Option<String>,
    pub protocol: Option<String>,
    pub capabilities: String,
    pub source_metadata: String,
    pub protocol_source: Option<String>,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub resolution_status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccountModelSupport {
    pub account_id: i64,
    pub model_id: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatalogRefreshState {
    pub account_id: i64,
    pub provider_id: String,
    pub last_successful_refresh_at: String,
    pub last_outcome: String,
    pub model_count: i64,
}

#[derive(Debug, Clone)]
pub struct CatalogModelWrite {
    pub model_id: String,
    pub display_name: Option<String>,
    pub protocol: String,
    pub capabilities: Value,
    pub source_metadata: Value,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub protocol_source: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProviderModelWrite {
    pub model_id: String,
    pub provider_id: String,
    pub display_name: Option<String>,
    pub protocol: Option<String>,
    pub capabilities: Value,
    pub source_metadata: Value,
    pub protocol_source: Option<String>,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub resolution_status: String,
}

#[derive(Debug, Clone)]
pub struct CatalogRefreshWrite {
    pub account_id: i64,
    pub provider_id: String,
    pub refreshed_at: i64,
    pub outcome: String,
    pub model_count: i64,
}

#[derive(Debug, Clone)]
pub struct CatalogPingWrite {
    pub provider_id: String,
    pub account_name: String,
    pub latency_ms: i64,
    pub status_code: Option<i64>,
    pub error: Option<String>,
    pub model_count: i64,
}

#[derive(Debug, Clone, Default)]
pub struct CatalogPersistenceBatch {
    pub models: Vec<CatalogModelWrite>,
    pub provider_models: Vec<ProviderModelWrite>,
    pub support: BTreeSet<(i64, String)>,
    pub refresh: Vec<CatalogRefreshWrite>,
    pub pings: Vec<CatalogPingWrite>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ping {
    pub provider_id: String,
    pub account_name: String,
    pub probed_at: String,
    pub latency_ms: Option<i64>,
    pub status_code: Option<i64>,
    pub error: Option<String>,
    pub model_count: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageSummary {
    pub total_requests: i64,
    pub error_requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_microdollars: i64,
    pub streamed_requests: i64,
    pub avg_latency_ms: f64,
}

/// The stable, read-only summary shape used by the first dashboard API slice.
/// Values intentionally mirror Python's `/api/stats/summary` fields; future
/// dashboard pages can extend this boundary without reaching into SQL.
#[derive(Debug, Clone, PartialEq)]
pub struct DashboardSummary {
    pub total_requests: i64,
    pub successful_requests: i64,
    pub error_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_microdollars: i64,
    pub avg_latency_ms: f64,
    pub total_cache_read_tokens: i64,
    pub total_cache_write_tokens: i64,
    pub total_reasoning_tokens: i64,
    pub streamed_requests: i64,
    pub non_streamed_requests: i64,
    pub exact_count: i64,
    pub derived_count: i64,
    pub partial_count: i64,
    pub estimated_count: i64,
    pub unknown_count: i64,
    pub provider_reported_count: i64,
    pub provider_reported_cost_microdollars: i64,
    pub estimated_cost_sum_microdollars: i64,
    pub reservation_fallback_rows: i64,
    pub reservation_fallback_excess_microdollars: i64,
    pub total_bytes_received: i64,
    pub total_bytes_emitted: i64,
    pub total_providers: i64,
    pub avg_ttft_ms: f64,
    pub tokens_per_second: f64,
    pub p50_ttft_ms: f64,
    pub p99_ttft_ms: f64,
}

/// Bounded, read-only rows used by the dashboard pages.  These deliberately
/// contain display-safe aggregates and identifiers only; request bodies,
/// credentials, and raw provider payloads never cross this boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct DashboardAccountRow {
    pub name: String,
    pub provider_id: String,
    pub enabled: bool,
    pub requests: i64,
    pub errors: i64,
    pub cost_microdollars: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub exact_count: i64,
    pub derived_count: i64,
    pub partial_count: i64,
    pub estimated_count: i64,
    pub unknown_count: i64,
    pub provider_reported_count: i64,
    pub avg_latency_ms: f64,
    pub reserved_microdollars: i64,
    pub active_reservations: i64,
    pub bytes_received: i64,
    pub bytes_emitted: i64,
    pub estimated_cost_fraction: f64,
    pub cache_read_ratio: Option<f64>,
    pub cache_write_ratio: Option<f64>,
    pub reasoning_output_ratio: Option<f64>,
    pub avg_cost_per_request: Option<i64>,
    pub avg_cost_per_1k_tokens: Option<i64>,
    pub utilization_5h: i64,
    pub utilization_7d: i64,
    pub utilization_30d: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardModelRow {
    pub model_id: String,
    pub provider_id: String,
    pub resolution_status: String,
    pub requests: i64,
    pub errors: i64,
    pub cost_microdollars: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub avg_latency_ms: f64,
    pub ttft_requests: i64,
    pub avg_ttft_ms: f64,
    pub exact_count: i64,
    pub derived_count: i64,
    pub partial_count: i64,
    pub estimated_count: i64,
    pub unknown_count: i64,
    pub provider_reported_count: i64,
    pub estimated_cost_fraction: f64,
    pub cache_read_ratio: Option<f64>,
    pub cache_write_ratio: Option<f64>,
    pub reasoning_output_ratio: Option<f64>,
    pub avg_cost_per_request: Option<i64>,
    pub avg_cost_per_1k_tokens: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardLatencyPercentileRow {
    pub provider_id: String,
    /// Empty means provider-level aggregate; otherwise this is the model ID.
    pub model_id: String,
    pub request_count: i64,
    pub p50_ttft_ms: f64,
    pub p99_ttft_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardRequestRow {
    pub started_at: String,
    pub account_name: String,
    pub provider_id: String,
    pub model_id: String,
    pub status: String,
    pub status_code: Option<i64>,
    pub latency_ms: Option<f64>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub error_class: Option<String>,
    pub error_message: Option<String>,
    pub protocol: String,
    pub proxy_request_id: Option<String>,
    pub reasoning_tokens: i64,
    pub thinking_characters: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardEventRow {
    pub created_at: String,
    pub account_name: String,
    pub event_type: String,
    pub details: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardOperationalSummaryRow {
    pub event_type: String,
    pub event_count: i64,
    pub last_seen: String,
    pub interrupted_requests: i64,
    pub released_reservations: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardOperationalEventRow {
    pub occurred_at: String,
    pub event_type: String,
    pub details: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardRetryRow {
    pub category: String,
    pub attempts: i64,
    pub retry_outcomes: i64,
    pub successes: i64,
    pub failures: i64,
    pub avg_latency_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardRoutingRow {
    pub model_id: String,
    pub provider_id: String,
    pub decisions: i64,
    pub avg_eligible: f64,
    pub avg_scored: f64,
    pub avg_excluded: f64,
    pub avg_score: f64,
    pub distinct_accounts: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardRoutingSelectionRow {
    pub account_name: String,
    pub provider_id: String,
    pub selection_count: i64,
    pub avg_selected_tier: f64,
    pub avg_selected_score: f64,
    pub avg_eligible_count: f64,
    pub last_selected_score: Option<f64>,
    pub last_selected_tier: Option<i64>,
    pub last_selected_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardTimeseriesRow {
    pub bucket: String,
    pub series: String,
    pub provider_id: String,
    pub model_id: String,
    pub requests: i64,
    pub cost_microdollars: i64,
    pub errors: i64,
    pub total_tokens: i64,
    pub avg_latency_ms: f64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub reasoning_tokens: i64,
    pub bytes_received: i64,
    pub bytes_emitted: i64,
    pub avg_ttft_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardIpRow {
    pub client_ip: String,
    pub requests: i64,
    pub cost_microdollars: i64,
    pub avg_latency_ms: f64,
    pub errors: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub unique_models: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardTokenActivityRow {
    pub day: String,
    pub total_tokens: i64,
    pub requests: i64,
    pub bytes_received: i64,
    pub bytes_emitted: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DashboardCacheSummary {
    pub rows_with_read: i64,
    pub rows_with_write: i64,
    pub rows_with_reasoning: i64,
    pub total_bytes_received: i64,
    pub total_bytes_emitted: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DashboardData {
    pub pending_requests: i64,
    pub active_reservations: i64,
    pub active_reserved_microdollars: i64,
    pub finalizer_cleaned_24h: i64,
    pub crash_recovery_24h: i64,
    pub accounts: Vec<DashboardAccountRow>,
    pub models: Vec<DashboardModelRow>,
    pub latency_percentiles: Vec<DashboardLatencyPercentileRow>,
    pub requests: Vec<DashboardRequestRow>,
    pub events: Vec<DashboardEventRow>,
    pub operational_summary: Vec<DashboardOperationalSummaryRow>,
    pub recent_operational_events: Vec<DashboardOperationalEventRow>,
    pub pings: Vec<Ping>,
    pub retries: Vec<DashboardRetryRow>,
    pub routing: Vec<DashboardRoutingRow>,
    pub routing_selection: Vec<DashboardRoutingSelectionRow>,
    pub timeseries: Vec<DashboardTimeseriesRow>,
    pub ip_stats: Vec<DashboardIpRow>,
    pub token_activity: Vec<DashboardTokenActivityRow>,
    pub cache: DashboardCacheSummary,
}
