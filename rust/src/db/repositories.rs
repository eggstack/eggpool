//! Typed repositories for the first Rust read-plane and compatibility writes.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use tokio_rusqlite::rusqlite::{OptionalExtension, params};

use super::{Database, DatabaseError};

pub use super::domains::dashboard::DashboardRepository;
pub use super::domains::request::{Request, RequestRepository};
pub use super::domains::usage::{
    UsageRollupRepository, UsageWindowRepository, UsageWindowSnapshot,
};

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

#[derive(Debug, Clone)]
pub struct ModelRepository {
    database: Database,
}

impl ModelRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn list(&self, provider_id: Option<&str>) -> Result<Vec<Model>, DatabaseError> {
        let provider_id = provider_id.map(str::to_owned);
        self.database
            .call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT model_id, display_name, protocol, provider_id, resolution_status\n\
                 FROM models\n\
                 WHERE (?1 IS NULL OR provider_id = ?1)\n\
                 ORDER BY model_id, provider_id",
                )?;
                statement
                    .query_map([provider_id], model_from_row)?
                    .collect()
            })
            .await
    }

    pub async fn get(
        &self,
        model_id: &str,
        provider_id: &str,
    ) -> Result<Option<Model>, DatabaseError> {
        let model_id = model_id.to_owned();
        let provider_id = provider_id.to_owned();
        self.database
            .call(move |connection| {
                connection
                    .query_row(
                        "SELECT model_id, display_name, protocol, provider_id, resolution_status\n\
                 FROM models WHERE model_id = ?1 AND provider_id = ?2",
                        params![model_id, provider_id],
                        model_from_row,
                    )
                    .optional()
            })
            .await
    }
}

/// Read-plane access to the existing catalog tables. No migration is owned by
/// this repository; all SQL targets the canonical schema-54 tables.
#[derive(Debug, Clone)]
pub struct CatalogRepository {
    database: Database,
}

impl CatalogRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn list_models(&self) -> Result<Vec<CatalogModel>, DatabaseError> {
        crate::db::domains::catalog::read_models(&self.database).await
    }

    pub async fn list_provider_models(&self) -> Result<Vec<ProviderModelMetadata>, DatabaseError> {
        self.database.call(|connection| {
            let mut statement = connection.prepare(
                    "SELECT model_id, provider_id, display_name, protocol, capabilities, source_metadata,\n\
                        protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status\n\
                 FROM provider_model_metadata ORDER BY model_id, provider_id",
            )?;
            statement.query_map([], provider_model_from_row)?.collect()
        }).await
    }

    pub async fn list_account_model_support(
        &self,
    ) -> Result<Vec<AccountModelSupport>, DatabaseError> {
        self.database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT account_id, model_id, enabled FROM account_models\n\
                 ORDER BY account_id, model_id",
                )?;
                statement
                    .query_map([], account_model_support_from_row)?
                    .collect()
            })
            .await
    }

    pub async fn list_refresh_state(&self) -> Result<Vec<CatalogRefreshState>, DatabaseError> {
        self.database.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id, provider_id, CAST(last_successful_refresh_at AS TEXT), last_outcome, model_count\n\
                 FROM catalog_refresh_state ORDER BY account_id",
            )?;
            statement.query_map([], refresh_state_from_row)?.collect()
        }).await
    }

    /// Apply one catalog refresh's semantic state in a single schema-54
    /// transaction. The caller supplies the already-hydrated durable rows so
    /// semantic comparison remains outside the transaction while all writes
    /// stay behind the typed catalog repository boundary.
    pub async fn apply_persistence_batch(
        &self,
        existing_models: Vec<CatalogModel>,
        existing_provider_models: Vec<ProviderModelMetadata>,
        existing_support: Vec<AccountModelSupport>,
        batch: CatalogPersistenceBatch,
    ) -> Result<(), DatabaseError> {
        self.database.with_transaction(move |connection| {
            let desired_model_ids: BTreeSet<String> = batch
                .models
                .iter()
                .map(|row| row.model_id.clone())
                .collect();
            let desired_provider_keys: BTreeSet<(String, String)> = batch
                .provider_models
                .iter()
                .map(|row| (row.model_id.clone(), row.provider_id.clone()))
                .collect();
            let existing_model_ids: BTreeSet<String> = existing_models
                .iter()
                .map(|row| row.model_id.clone())
                .filter(|id| id != "__deprecated__")
                .collect();
            let existing_provider_keys: BTreeSet<(String, String)> = existing_provider_models
                .iter()
                .map(|row| (row.model_id.clone(), row.provider_id.clone()))
                .collect();
            let existing_model_map: BTreeMap<_, _> = existing_models
                .into_iter()
                .map(|row| (row.model_id.clone(), row))
                .collect();
            for row in &batch.models {
                let capabilities = canonical_json(&row.capabilities);
                let source_metadata = canonical_json(&row.source_metadata);
                match existing_model_map.get(&row.model_id) {
                    None => {
                        connection.execute(
                            "INSERT INTO models (model_id, display_name, protocol, capabilities, source_metadata, first_seen_at, last_seen_at, protocol_source, resolution_status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'resolved')",
                            params![row.model_id, row.display_name, row.protocol, capabilities, source_metadata, timestamp(row.first_seen_at), timestamp(row.last_seen_at), row.protocol_source.as_deref().filter(|value| *value != "unresolved")],
                        )?;
                    }
                    Some(old)
                        if (
                            old.display_name.as_ref(),
                            old.protocol.as_str(),
                            canonical_stored(&old.capabilities),
                            canonical_stored(&old.source_metadata),
                            old.protocol_source.as_deref(),
                            old.resolution_status.as_str(),
                        ) != (
                            row.display_name.as_ref(),
                            row.protocol.as_str(),
                            capabilities.clone(),
                            source_metadata.clone(),
                            // Compared against the same stored projection the
                            // write applies, so a persistently unresolved source
                            // is not rewritten as a permanent no-op update.
                            row.protocol_source.as_deref().filter(|value| *value != "unresolved"),
                            "resolved",
                        ) =>
                    {
                        connection.execute(
                            "UPDATE models SET display_name = ?1, protocol = ?2, capabilities = ?3, source_metadata = ?4, last_seen_at = ?5, protocol_source = ?6, resolution_status = 'resolved' WHERE model_id = ?7",
                            params![row.display_name, row.protocol, capabilities, source_metadata, timestamp(row.last_seen_at), row.protocol_source.as_deref().filter(|value| *value != "unresolved"), row.model_id],
                        )?;
                    }
                    _ => {}
                }
            }
            let existing_provider_map: BTreeMap<_, _> = existing_provider_models
                .into_iter()
                .map(|row| ((row.model_id.clone(), row.provider_id.clone()), row))
                .collect();
            for row in &batch.provider_models {
                let capabilities = canonical_json(&row.capabilities);
                let source_metadata = canonical_json(&row.source_metadata);
                if let Some(old) = existing_provider_map
                    .get(&(row.model_id.clone(), row.provider_id.clone()))
                {
                    let old_key = (
                        old.display_name.as_ref(),
                        old.protocol.as_ref(),
                        canonical_stored(&old.capabilities),
                        canonical_stored(&old.source_metadata),
                        old.protocol_source.as_ref(),
                        old.resolution_status.as_str(),
                    );
                    let new_key = (
                        row.display_name.as_ref(),
                        row.protocol.as_ref(),
                        capabilities.clone(),
                        source_metadata.clone(),
                        row.protocol_source.as_ref(),
                        row.resolution_status.as_str(),
                    );
                    if old_key != new_key {
                        connection.execute(
                            "UPDATE provider_model_metadata SET display_name = ?1, protocol = ?2, capabilities = ?3, source_metadata = ?4, protocol_source = ?5, last_seen_at = ?6, resolution_status = ?7 WHERE model_id = ?8 AND provider_id = ?9",
                            params![row.display_name, row.protocol, capabilities, source_metadata, row.protocol_source, timestamp(row.last_seen_at), row.resolution_status, row.model_id, row.provider_id],
                        )?;
                    }
                } else {
                    connection.execute(
                        "INSERT INTO provider_model_metadata (model_id, provider_id, display_name, protocol, capabilities, source_metadata, protocol_source, first_seen_at, last_seen_at, resolution_status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![row.model_id, row.provider_id, row.display_name, row.protocol, capabilities, source_metadata, row.protocol_source, timestamp(row.first_seen_at), timestamp(row.last_seen_at), row.resolution_status],
                    )?;
                }
            }
            let old_support: BTreeSet<(i64, String)> = existing_support
                .into_iter()
                .filter(|row| row.enabled)
                .map(|row| (row.account_id, row.model_id))
                .collect();
            for (account_id, model_id) in batch.support.difference(&old_support) {
                connection.execute(
                    "INSERT INTO account_models (account_id, model_id, enabled) VALUES (?1, ?2, 1) ON CONFLICT(account_id, model_id) DO UPDATE SET enabled = 1",
                    params![account_id, model_id],
                )?;
            }
            for (account_id, model_id) in old_support.difference(&batch.support) {
                connection.execute(
                    "UPDATE account_models SET enabled = 0 WHERE account_id = ?1 AND model_id = ?2 AND enabled = 1",
                    params![account_id, model_id],
                )?;
            }
            for refresh in &batch.refresh {
                connection.execute(
                    "INSERT INTO catalog_refresh_state (account_id, provider_id, last_successful_refresh_at, last_outcome, model_count) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(account_id) DO UPDATE SET provider_id = excluded.provider_id, last_successful_refresh_at = excluded.last_successful_refresh_at, last_outcome = excluded.last_outcome, model_count = excluded.model_count",
                    params![refresh.account_id, refresh.provider_id, timestamp(refresh.refreshed_at), refresh.outcome, refresh.model_count],
                )?;
            }
            for ping in &batch.pings {
                connection.execute(
                    "INSERT INTO provider_pings (provider_id, account_name, latency_ms, status_code, error, model_count) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![ping.provider_id, ping.account_name, ping.latency_ms, ping.status_code, ping.error, ping.model_count],
                )?;
            }
            let stale_models = existing_model_ids
                .difference(&desired_model_ids)
                .cloned()
                .collect::<Vec<_>>();
            if !stale_models.is_empty() {
                connection.execute(
                    "INSERT OR IGNORE INTO models (model_id, display_name, protocol, resolution_status, provider_id) VALUES ('__deprecated__', 'Deprecated models', 'openai', 'resolved', 'opencode-go')",
                    [],
                )?;
                for model_id in stale_models {
                    connection.execute(
                        "UPDATE requests SET original_model_id = model_id, model_id = '__deprecated__' WHERE model_id = ?1",
                        [&model_id],
                    )?;
                    connection.execute(
                        "UPDATE reservations SET original_model_id = model_id, model_id = '__deprecated__' WHERE model_id = ?1",
                        [&model_id],
                    )?;
                    connection.execute("DELETE FROM account_models WHERE model_id = ?1", [&model_id])?;
                    connection.execute(
                        "DELETE FROM provider_model_metadata WHERE model_id = ?1",
                        [&model_id],
                    )?;
                    // `model_price_snapshots.model_id` is NO ACTION, so the
                    // withdraw deletes the snapshots of a model that no longer
                    // exists instead of failing the whole persistence batch.
                    connection.execute(
                        "DELETE FROM model_price_snapshots WHERE model_id = ?1",
                        [&model_id],
                    )?;
                    connection.execute("DELETE FROM models WHERE model_id = ?1", [&model_id])?;
                }
            }
            for (model_id, provider_id) in existing_provider_keys.difference(&desired_provider_keys) {
                connection.execute(
                    "DELETE FROM provider_model_metadata WHERE model_id = ?1 AND provider_id = ?2",
                    params![model_id, provider_id],
                )?;
            }
            Ok(())
        }).await
    }
}

fn canonical_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

fn canonical_stored(value: &str) -> String {
    serde_json::from_str::<Value>(value)
        .map_or_else(|_| value.to_owned(), |value| canonical_json(&value))
}

fn timestamp(value: i64) -> String {
    value.to_string()
}

#[derive(Debug, Clone)]
pub struct PingRepository {
    database: Database,
}

impl PingRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn recent(
        &self,
        provider_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Ping>, DatabaseError> {
        let provider_id = provider_id.map(str::to_owned);
        let limit = i64::from(limit.min(1_000));
        self.database.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT provider_id, account_name, probed_at, latency_ms, status_code, error, model_count\n\
                 FROM provider_pings WHERE (?1 IS NULL OR provider_id = ?1)\n\
                 ORDER BY probed_at DESC, id DESC LIMIT ?2",
            )?;
            statement.query_map(params![provider_id, limit], ping_from_row)?.collect()
        }).await
    }

    /// Return the latest ping per `(provider_id, account_name)` pair.
    /// One row per configured account at most, so the result stays bounded
    /// without loading ping history. Raw `error` text stays in the row and
    /// must be classified to a bounded category before display.
    pub async fn latest_grouped(&self) -> Result<BTreeMap<(String, String), Ping>, DatabaseError> {
        let rows: Vec<Ping> = self
            .database
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT provider_id, account_name, probed_at, latency_ms, status_code, error, model_count\n\
                     FROM provider_pings WHERE id IN\n\
                     (SELECT MAX(id) FROM provider_pings GROUP BY provider_id, account_name)",
                )?;
                statement.query_map([], ping_from_row)?.collect()
            })
            .await?;
        Ok(rows
            .into_iter()
            .map(|ping| ((ping.provider_id.clone(), ping.account_name.clone()), ping))
            .collect())
    }

    pub async fn record(
        &self,
        provider_id: String,
        account_name: String,
        latency_ms: Option<i64>,
        status_code: Option<i64>,
        error: Option<String>,
        model_count: i64,
    ) -> Result<i64, DatabaseError> {
        self.database
            .with_transaction(move |connection| {
                connection.execute(
                    "INSERT INTO provider_pings\n\
                 (provider_id, account_name, latency_ms, status_code, error, model_count)\n\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        provider_id,
                        account_name,
                        latency_ms,
                        status_code,
                        error,
                        model_count
                    ],
                )?;
                Ok(connection.last_insert_rowid())
            })
            .await
    }
}

fn model_from_row(
    row: &tokio_rusqlite::rusqlite::Row<'_>,
) -> tokio_rusqlite::rusqlite::Result<Model> {
    Ok(Model {
        model_id: row.get(0)?,
        display_name: row.get(1)?,
        protocol: row.get(2)?,
        provider_id: row.get(3)?,
        resolution_status: row.get(4)?,
    })
}

fn provider_model_from_row(
    row: &tokio_rusqlite::rusqlite::Row<'_>,
) -> tokio_rusqlite::rusqlite::Result<ProviderModelMetadata> {
    Ok(ProviderModelMetadata {
        model_id: row.get(0)?,
        provider_id: row.get(1)?,
        display_name: row.get(2)?,
        protocol: row.get(3)?,
        capabilities: row.get(4)?,
        source_metadata: row.get(5)?,
        protocol_source: row.get(6)?,
        first_seen_at: row.get(7)?,
        last_seen_at: row.get(8)?,
        resolution_status: row.get(9)?,
    })
}

fn account_model_support_from_row(
    row: &tokio_rusqlite::rusqlite::Row<'_>,
) -> tokio_rusqlite::rusqlite::Result<AccountModelSupport> {
    Ok(AccountModelSupport {
        account_id: row.get(0)?,
        model_id: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
    })
}

fn refresh_state_from_row(
    row: &tokio_rusqlite::rusqlite::Row<'_>,
) -> tokio_rusqlite::rusqlite::Result<CatalogRefreshState> {
    Ok(CatalogRefreshState {
        account_id: row.get(0)?,
        provider_id: row.get(1)?,
        last_successful_refresh_at: row.get(2)?,
        last_outcome: row.get(3)?,
        model_count: row.get(4)?,
    })
}

fn ping_from_row(
    row: &tokio_rusqlite::rusqlite::Row<'_>,
) -> tokio_rusqlite::rusqlite::Result<Ping> {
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

#[cfg(test)]
mod public_stats_repository_tests {
    use super::super::domains::usage::{
        PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL, PUBLIC_PERIOD_REQUEST_TOTALS_SQL,
        PUBLIC_PERIOD_ROLLUP_TOTALS_SQL, PUBLIC_STATS_MEMBER_COUNT_SQL, PUBLIC_STATS_TOTALS_SQL,
        PUBLIC_STATS_WEEKLY_RETENTION_SQL,
    };
    use super::UsageRollupRepository;
    use crate::db::{Database, DatabaseConfig, MigrationRunner};
    use crate::public_stats::{PublicPeriod, PublicPeriodSource};
    use std::collections::BTreeMap;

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

        assert!(PUBLIC_STATS_MEMBER_COUNT_SQL.contains("datetime('now', '-24 hours')"));
        assert!(PUBLIC_STATS_MEMBER_COUNT_SQL.contains("COUNT(DISTINCT user_id)"));
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("datetime('now', '-30 days')"));
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("datetime('now', '-23 days')"));
        assert!(PUBLIC_STATS_WEEKLY_RETENTION_SQL.contains("user_id IS NOT NULL"));
    }

    #[test]
    fn rollup_period_and_month_histogram_queries_stay_on_their_bounded_store() {
        assert!(PUBLIC_PERIOD_REQUEST_TOTALS_SQL.contains("FROM requests"));
        assert!(PUBLIC_PERIOD_REQUEST_TOTALS_SQL.contains("datetime('now', ?1)"));
        assert!(PUBLIC_PERIOD_ROLLUP_TOTALS_SQL.contains("FROM usage_rollups"));
        assert!(PUBLIC_PERIOD_ROLLUP_TOTALS_SQL.contains("datetime('now', ?1)"));
        assert!(PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL.contains("FROM usage_rollups"));
        assert!(PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL.contains("datetime('now', '-30 days')"));
        assert!(!PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL.contains("FROM requests"));
        assert!(!PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL.contains('?'));
    }

    #[tokio::test]
    async fn public_stats_returns_zero_totals_and_percentiles_when_requests_are_empty() {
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
            .call(|connection| {
                connection.query_row(PUBLIC_STATS_TOTALS_SQL, [], |row| {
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
                })
            })
            .await
            .expect("the empty totals query returns a numeric row");
        println!("empty PUBLIC_STATS_TOTALS_SQL row: {totals:?}");
    }
}
