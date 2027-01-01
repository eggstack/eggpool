//! O007 operator-facing services.
//!
//! These functions are deliberately presentation-light: SQL, catalog refresh,
//! routing eligibility, pricing, and model-info mutation stay behind reusable
//! operation boundaries so the CLI is only an adapter.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::db::domains::operator::CostRow;

use crate::{
    Config,
    db::{Database, DatabaseError, domains::operator as operator_persistence},
    routing::RoutingRequestFacts,
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory},
};

pub const VALID_PERIODS: [&str; 4] = ["1h", "24h", "7d", "30d"];
pub const VALID_BUCKETS: [&str; 2] = ["hour", "day"];
pub const VALID_GROUPS: [&str; 4] = ["provider", "model", "provider_model", "account"];
pub const VALID_MODEL_INFO_STATUSES: [&str; 6] = [
    "fresh",
    "partial",
    "sparse_new",
    "stale",
    "conflicting",
    "unmatched",
];
pub const MAX_OPERATOR_ROWS: u32 = 10_000;
pub const COST_REPRICING_BOUNDARY: &str = "An OpenAI-family or Gemini row with a positive cache read and a reported prompt count equal to stored input is treated as pre-change: stored input includes the cache read, so it is subtracted; missing or inconsistent facts default to canonical uncached input.";

pub fn account_list(config: &Config) -> Vec<Value> {
    account_list_near(config, None)
}

pub fn account_list_near(config: &Config, config_path: Option<&Path>) -> Vec<Value> {
    config
        .providers
        .iter()
        .flat_map(|(provider_id, provider)| {
            let provider_id = provider_id.clone();
            provider.accounts.iter().map(move |account| {
                let credential_configured = account
                    .api_key
                    .as_ref()
                    .is_some_and(|key| !key.expose_secret().trim().is_empty())
                    || crate::config::secret_from_env(config_path, &account.api_key_env)
                        .is_some_and(|key| !key.trim().is_empty());
                json!({
                    "name": account.name,
                    "provider": provider_id,
                    "routing_priority": provider.routing_priority,
                    "enabled": account.enabled,
                    "weight": account.weight,
                    "credential_configured": credential_configured,
                    "api_key_env": account.api_key_env,
                })
            })
        })
        .collect()
}

pub fn account_status(config: &Config) -> Vec<Value> {
    account_status_near(config, None)
}

pub fn account_status_near(config: &Config, config_path: Option<&Path>) -> Vec<Value> {
    account_list_near(config, config_path)
        .into_iter()
        .map(|mut row| {
            let status = if !row["enabled"].as_bool().unwrap_or(false) {
                "disabled"
            } else if !row["credential_configured"].as_bool().unwrap_or(false) {
                "missing_credential"
            } else {
                "configured"
            };
            row["status"] = Value::String(status.into());
            row
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogRefreshSummary {
    pub model_count: usize,
    pub new_model_count: usize,
    pub withdrawn_model_count: usize,
    pub successful_accounts: usize,
    pub failed_accounts: usize,
    pub skipped_accounts: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CostChange {
    pub request_id: i64,
    pub model_id: String,
    pub provider_id: String,
    pub old_cost: i64,
    pub new_cost: i64,
    pub old_exactness: String,
    pub new_exactness: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CostSummary {
    pub scanned: usize,
    pub updated: usize,
    pub skipped: usize,
    pub skipped_no_snapshot: usize,
    pub skipped_missing_tokens: usize,
    pub old_total: i64,
    pub new_total: i64,
    pub pre_change_inclusive_rows: usize,
    pub canonical_uncached_input_rows: usize,
    pub input_convention_boundary: &'static str,
    pub changes: Vec<CostChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairSummary {
    pub scanned: usize,
    pub suspicious: usize,
    pub repaired: usize,
    pub skipped_provider_reported: usize,
    pub unchanged: usize,
    pub old_total: i64,
    pub proposed_total: i64,
    pub changes: Vec<CostChange>,
    pub breakdown: Vec<RepairBreakdown>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairBreakdown {
    pub provider_id: String,
    pub account_name: Option<String>,
    pub model_id: String,
    pub rows: usize,
    pub old_total: i64,
    pub new_total: i64,
    pub delta: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExplainQuery {
    pub name: String,
    pub plan: Vec<String>,
}

pub fn validate_period(period: &str) -> Result<(), String> {
    VALID_PERIODS
        .contains(&period)
        .then_some(())
        .ok_or_else(|| format!("invalid period {period:?}; expected 1h, 24h, 7d, or 30d"))
}

pub fn validate_dashboard_options(
    period: &str,
    bucket: &str,
    group_by: &str,
) -> Result<(), String> {
    validate_period(period)?;
    VALID_BUCKETS
        .contains(&bucket)
        .then_some(())
        .ok_or_else(|| format!("invalid bucket {bucket:?}; expected hour or day"))?;
    VALID_GROUPS
        .contains(&group_by)
        .then_some(())
        .ok_or_else(|| format!("invalid group-by {group_by:?}"))
}

pub fn validate_model_info_status(status: &str) -> Result<(), String> {
    VALID_MODEL_INFO_STATUSES
        .contains(&status)
        .then_some(())
        .ok_or_else(|| format!("invalid model-info status {status:?}"))
}

pub async fn refresh_catalog(
    config: &Config,
    config_path: &Path,
    database: &Database,
) -> Result<CatalogRefreshSummary, String> {
    let process = operator_process_runtime(database, config, Some(config_path))?;
    let prepared =
        RuntimeGenerationFactory::prepare(&process, config.clone(), "operator".to_owned(), 1)
            .await
            .map_err(|error| error.to_string())?;
    let Some(generation) = prepared.generation() else {
        return Err("operator generation unavailable".into());
    };
    let Some(service) = generation.inference().catalog_service() else {
        return Err("catalog service unavailable".into());
    };
    let result = service.refresh().await.map_err(|error| error.to_string());
    let summary = result.map(|result| {
        let successful_accounts = result
            .outcomes
            .values()
            .filter(|outcome| {
                matches!(
                    outcome,
                    crate::catalog::RefreshOutcome::SuccessEmpty
                        | crate::catalog::RefreshOutcome::SuccessPartial
                        | crate::catalog::RefreshOutcome::SuccessAuthoritative
                )
            })
            .count();
        let failed_accounts = result
            .outcomes
            .values()
            .filter(|outcome| matches!(outcome, crate::catalog::RefreshOutcome::Failed))
            .count();
        let skipped_accounts = result
            .outcomes
            .values()
            .filter(|outcome| matches!(outcome, crate::catalog::RefreshOutcome::Skipped))
            .count();
        CatalogRefreshSummary {
            model_count: result.live_model_ids.len(),
            new_model_count: result.new_model_ids.len(),
            withdrawn_model_count: result.withdrawn_model_ids.len(),
            successful_accounts,
            failed_accounts,
            skipped_accounts,
        }
    });
    let _ = prepared.abort().await;
    summary
}

/// Build the short-lived process runtime used by operator commands. A config
/// path is threaded through so the generation resolves config-adjacent secret
/// references from the same env file the running server reads.
fn operator_process_runtime(
    database: &Database,
    config: &Config,
    config_path: Option<&Path>,
) -> Result<ProcessRuntime, String> {
    let result = match config_path {
        Some(path) => ProcessRuntime::with_config_path_and_config_without_backup(
            database.clone(),
            path,
            config,
        ),
        None => ProcessRuntime::new_with_config(database.clone(), config),
    };
    result.map_err(|error| error.to_string())
}

pub async fn explain_accounts(
    config: &Config,
    database: &Database,
    model_id: &str,
    provider_id: Option<&str>,
    protocol: Option<&str>,
    include_scores: bool,
    include_gates: bool,
) -> Result<Value, String> {
    explain_accounts_near(
        config,
        None,
        database,
        model_id,
        provider_id,
        protocol,
        include_scores,
        include_gates,
    )
    .await
}

/// Path-aware variant of [`explain_accounts`]. The query keeps the same
/// seven inputs plus the config path needed to resolve the adjacent env file.
#[allow(clippy::too_many_arguments)]
pub async fn explain_accounts_near(
    config: &Config,
    config_path: Option<&Path>,
    database: &Database,
    model_id: &str,
    provider_id: Option<&str>,
    protocol: Option<&str>,
    include_scores: bool,
    include_gates: bool,
) -> Result<Value, String> {
    let process = operator_process_runtime(database, config, config_path)?;
    let prepared = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "operator-explain".to_owned(),
        1,
    )
    .await
    .map_err(|error| error.to_string())?;
    let Some(generation) = prepared.generation() else {
        return Err("operator generation unavailable".into());
    };
    let known_providers: BTreeSet<String> = config.providers.keys().cloned().collect();
    let router = generation.inference().router_handle();
    let (canonical_model_id, resolved_provider) =
        router.resolve_model_reference(model_id, &known_providers);
    let mut facts = RoutingRequestFacts::new(canonical_model_id);
    facts.provider_id = provider_id.map(str::to_owned).or(resolved_provider);
    facts.requested_protocol = protocol.map(str::to_owned);
    facts.client_protocol = protocol.map(str::to_owned);
    facts.now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .map_err(|_| "system clock is before Unix epoch".to_owned())?;
    let plan = router.build_routing_plan(&facts);
    let eligible = plan
        .candidates
        .iter()
        .map(|candidate| candidate.account_name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let exclusions = plan
        .exclusions
        .iter()
        .map(|exclusion| {
            (
                exclusion.account_name.as_str(),
                exclusion.reason_code.as_str(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let accounts = account_status_near(config, config_path)
        .into_iter()
        .map(|mut account| {
            let name = account["name"].as_str().unwrap_or_default().to_owned();
            let is_eligible = eligible.contains(name.as_str());
            let reason = exclusions.get(name.as_str()).copied().unwrap_or(if is_eligible {
                "eligible"
            } else {
                "not_eligible"
            });
            account["eligible"] = Value::Bool(is_eligible);
            account["reason_code"] = Value::String(reason.into());
            if include_gates {
                account["gates"] = json!({
                    "config_enabled": account["enabled"],
                    "credentials_usable": account["credential_configured"],
                    "provider_match": provider_id.is_none_or(|provider| account["provider"] == provider),
                    "protocol_match": protocol.map_or(Value::Null, |requested| Value::Bool(plan.candidates.iter().any(|candidate| candidate.account_name == name && candidate.protocol.as_deref().is_none_or(|value| value == requested)))),
                    "final_eligible": is_eligible,
                });
            }
            account
        })
        .collect::<Vec<_>>();
    let mut result = json!({
        "model_id": model_id,
        "provider": provider_id,
        "protocol": protocol,
        "accounts": accounts,
        "candidates": plan.candidates,
        "exclusions": plan.exclusions,
        "fairness": plan.fairness,
        "catalog_version": plan.catalog_version,
        "health_version": plan.health_version,
    });
    if !include_scores
        && let Some(candidates) = result.get_mut("candidates").and_then(Value::as_array_mut)
    {
        for candidate in candidates {
            if let Some(object) = candidate.as_object_mut() {
                object.remove("score");
            }
        }
    }
    if !include_gates {
        result
            .as_object_mut()
            .map(|object| object.remove("fairness"));
    }
    let _ = prepared.abort().await;
    Ok(result)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelInfoLifecycleSummary {
    pub enabled: bool,
    pub provider_catalog_enabled: bool,
    pub canonical_created: usize,
    pub canonical_updated: usize,
    pub aliases_seeded: usize,
}

#[derive(Debug, Clone, Copy)]
struct ModelInfoRefreshPolicy {
    known_ttl_s: u64,
    partial_ttl_s: u64,
    sparse_new_initial_ttl_s: u64,
    sparse_new_later_ttl_s: u64,
    conflict_ttl_s: u64,
    provider_catalog_ttl_floor_s: u64,
}

impl ModelInfoRefreshPolicy {
    fn from_config(config: &Config) -> Self {
        Self {
            known_ttl_s: config.model_info.known_ttl_s,
            partial_ttl_s: config.model_info.partial_ttl_s,
            sparse_new_initial_ttl_s: config.model_info.sparse_new_initial_ttl_s,
            sparse_new_later_ttl_s: config.model_info.sparse_new_later_ttl_s,
            conflict_ttl_s: config.model_info.conflict_ttl_s,
            provider_catalog_ttl_floor_s: config.model_info.sources.provider_catalog.ttl_seconds,
        }
    }

    fn effective_ttl_s(self, status: &str, within_sparse_new_accelerated_window: bool) -> u64 {
        let selected = match status {
            "fresh" => self.known_ttl_s,
            "partial" => self.partial_ttl_s,
            "sparse_new" if within_sparse_new_accelerated_window => self.sparse_new_initial_ttl_s,
            "sparse_new" => self.sparse_new_later_ttl_s,
            "conflicting" => self.conflict_ttl_s,
            _ => self.partial_ttl_s,
        };
        selected.max(self.provider_catalog_ttl_floor_s)
    }
}

/// Run the bounded automatic local model-info pass shared by startup and the
/// generation-leased catalog-refresh callback. No external source is fetched.
pub async fn run_automatic_model_info_lifecycle(
    config: &Config,
    database: &Database,
) -> Result<ModelInfoLifecycleSummary, DatabaseError> {
    let enabled = config.model_info.enabled;
    let provider_catalog_enabled = config.model_info.sources.provider_catalog.enabled;
    let mut summary = ModelInfoLifecycleSummary {
        enabled,
        provider_catalog_enabled,
        ..ModelInfoLifecycleSummary::default()
    };
    if !enabled {
        return Ok(summary);
    }
    if provider_catalog_enabled {
        let limit = config
            .model_info
            .max_models_per_cycle
            .min(u64::from(MAX_OPERATOR_ROWS)) as i64;
        let rows = operator_persistence::list_due_catalog_models_for_info(database, limit).await?;
        let (created, updated) = materialize_catalog_model_info(config, database, rows).await?;
        summary.canonical_created = created;
        summary.canonical_updated = updated;
    }
    summary.aliases_seeded = seed_configured_aliases(config, database).await?;
    Ok(summary)
}

pub async fn refresh_model_info_from_catalog(
    config: &Config,
    database: &Database,
) -> Result<(usize, usize), DatabaseError> {
    let rows =
        operator_persistence::list_catalog_models_for_info(database, i64::from(MAX_OPERATOR_ROWS))
            .await?;
    materialize_catalog_model_info(config, database, rows).await
}

async fn materialize_catalog_model_info(
    config: &Config,
    database: &Database,
    rows: Vec<operator_persistence::CatalogInfoModel>,
) -> Result<(usize, usize), DatabaseError> {
    let configured_display_names = config
        .model_info
        .overrides
        .iter()
        .filter_map(|(model_id, override_)| {
            override_
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(|name| (model_id.clone(), name.to_owned()))
        })
        .collect::<BTreeMap<_, _>>();
    let policy = ModelInfoRefreshPolicy::from_config(config);
    operator_persistence::refresh_model_info_from_catalog(
        database,
        rows,
        config.model_info.sparse_new_accelerated_days,
        move |row, existing, database_display_name| {
            merge_catalog_model_info(
                row,
                existing,
                database_display_name,
                &configured_display_names,
                policy,
            )
        },
    )
    .await
}

fn merge_catalog_model_info(
    row: operator_persistence::CatalogInfoModel,
    existing: Option<operator_persistence::ExistingModelInfo>,
    database_display_name: Option<String>,
    configured_display_names: &BTreeMap<String, String>,
    policy: ModelInfoRefreshPolicy,
) -> operator_persistence::ModelInfoCanonicalWrite {
    let supplied_substantive_facts = catalog_row_substantive_fact_count(&row);
    let existing_status = existing.as_ref().map(|existing| existing.status.clone());
    let conflicts = existing
        .as_ref()
        .is_some_and(|existing| model_info_conflicts_present(&existing.conflicts_json));
    let within_sparse_new_accelerated_window = existing
        .as_ref()
        .is_none_or(|existing| existing.within_sparse_new_accelerated_window);
    let (mut detail, mut provenance) = existing
        .map(|existing| {
            (
                object_from_text(&existing.detail_json),
                object_from_text(&existing.provenance_json),
            )
        })
        .unwrap_or_default();
    let mut provider_fields = source_provenance_fields(&provenance, "provider_catalog");
    let operator_fields = source_provenance_fields(&provenance, "operator");
    let capabilities = object_from_text(&row.capabilities);
    let source = object_from_text(&row.source_metadata);

    for (key, value) in capabilities {
        if provenance_field_source(&operator_fields, &key) == Some("operator") {
            provider_fields.remove(&key);
            continue;
        }
        detail.insert(key.clone(), value);
        provider_fields.insert(key, json!({"source":"provider_catalog"}));
    }
    set_catalog_fact(
        &mut detail,
        &mut provider_fields,
        &operator_fields,
        "protocol",
        Some(Value::String(row.protocol)),
    );
    set_catalog_fact(
        &mut detail,
        &mut provider_fields,
        &operator_fields,
        "source_metadata",
        Some(Value::Object(source.clone())),
    );

    let database_display_name = database_display_name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let declared_display_name =
        database_display_name.or_else(|| configured_display_names.get(&row.model_id).cloned());
    if let Some(display_name) = declared_display_name {
        detail.insert("display_name".into(), Value::String(display_name));
        provider_fields.remove("display_name");
    } else if provenance_field_source(&operator_fields, "display_name") == Some("operator") {
        provider_fields.remove("display_name");
    } else {
        set_catalog_fact(
            &mut detail,
            &mut provider_fields,
            &operator_fields,
            "display_name",
            row.display_name.map(Value::String),
        );
    }

    let input_modalities = source
        .get(crate::public_model_facts::INPUT_MODALITIES_KEY)
        .filter(|value| !value.is_null())
        .cloned();
    set_catalog_fact(
        &mut detail,
        &mut provider_fields,
        &operator_fields,
        crate::public_model_facts::INPUT_MODALITIES_KEY,
        input_modalities,
    );
    let license = source
        .get("license")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| Value::String(value.to_owned()));
    set_catalog_fact(
        &mut detail,
        &mut provider_fields,
        &operator_fields,
        "license",
        license,
    );
    let created_at = source
        .get("created_at")
        .or_else(|| source.get("created"))
        .filter(|value| !value.is_null())
        .cloned();
    set_catalog_fact(
        &mut detail,
        &mut provider_fields,
        &operator_fields,
        "first_listed_at",
        created_at,
    );

    let status = classify_model_info_status(
        &detail,
        &provider_fields,
        existing_status.as_deref(),
        conflicts,
        supplied_substantive_facts,
    );
    let sparse = status == "sparse_new";
    let next_refresh_ttl_s = policy.effective_ttl_s(status, within_sparse_new_accelerated_window);

    let sources = provenance
        .entry("sources")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !sources.is_object() {
        *sources = Value::Object(serde_json::Map::new());
    }
    let sources = sources.as_object_mut().expect("sources object created");
    let provider_catalog = sources
        .entry("provider_catalog")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !provider_catalog.is_object() {
        *provider_catalog = Value::Object(serde_json::Map::new());
    }
    let provider_catalog = provider_catalog
        .as_object_mut()
        .expect("provider catalog object created");
    provider_catalog.insert("source".into(), Value::String("provider_catalog".into()));
    provider_catalog.insert("fields".into(), Value::Object(provider_fields));

    let detail_json = serde_json::to_string(&Value::Object(detail)).unwrap_or_else(|_| "{}".into());
    let provenance_json =
        serde_json::to_string(&Value::Object(provenance)).unwrap_or_else(|_| "{}".into());
    let model_id = row.model_id;
    operator_persistence::ModelInfoCanonicalWrite {
        summary: format!("Provider catalog model {model_id}"),
        model_id,
        detail_json,
        provenance_json,
        status: status.to_owned(),
        sparse,
        next_refresh_ttl_s,
    }
}

pub async fn list_model_info(
    database: &Database,
    status: Option<&str>,
) -> Result<Vec<Value>, DatabaseError> {
    operator_persistence::list_model_info(
        database,
        status.map(str::to_owned),
        i64::from(MAX_OPERATOR_ROWS),
    )
    .await
}

pub async fn show_model_info(
    database: &Database,
    model_id: &str,
) -> Result<Option<Value>, DatabaseError> {
    operator_persistence::show_model_info(database, model_id.to_owned()).await
}

/// Whether a non-withdrawn catalog model exists for this identifier.
pub async fn catalog_model_exists(
    database: &Database,
    model_id: &str,
) -> Result<bool, DatabaseError> {
    operator_persistence::catalog_model_exists(database, model_id.to_owned()).await
}

/// The operator override fields the console facts form prefills from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelInfoOverrideFacts {
    pub family: Option<String>,
    pub display_name: Option<String>,
    pub notes: Option<String>,
}

/// Read the stored operator overrides for one existing model, when a row exists.
pub async fn show_model_info_override_facts(
    database: &Database,
    model_id: &str,
) -> Result<Option<ModelInfoOverrideFacts>, DatabaseError> {
    let row =
        operator_persistence::show_model_info_override_facts(database, model_id.to_owned()).await?;
    Ok(row.map(|row| ModelInfoOverrideFacts {
        family: row.family,
        display_name: row.display_name,
        notes: row.notes,
    }))
}

/// Return the newest bounded, metadata-only model observations for dashboard
/// and API presentation. Raw upstream payloads and hashes stay private.
pub async fn list_compact_model_observations(
    database: &Database,
    model_id: &str,
) -> Result<Vec<Value>, DatabaseError> {
    operator_persistence::list_compact_model_observations(database, model_id.to_owned()).await
}

pub async fn list_aliases(
    database: &Database,
    model_id: &str,
    source: Option<&str>,
) -> Result<Vec<Value>, DatabaseError> {
    operator_persistence::list_aliases(
        database,
        model_id.to_owned(),
        source.map(str::to_owned),
        i64::from(MAX_OPERATOR_ROWS),
    )
    .await
}

pub async fn seed_configured_aliases(
    config: &Config,
    database: &Database,
) -> Result<usize, DatabaseError> {
    let aliases = config
        .model_info
        .aliases
        .iter()
        .filter(|alias| {
            !alias.model_id.trim().is_empty()
                && !alias.source.trim().is_empty()
                && !alias.source_model_id.trim().is_empty()
        })
        .map(|alias| operator_persistence::ConfiguredAliasWrite {
            model_id: alias.model_id.clone(),
            provider_id: alias.provider_id.clone(),
            alias: alias.source_model_id.clone(),
            source: alias.source.clone(),
            notes: alias.notes.clone(),
        })
        .collect();
    operator_persistence::seed_configured_aliases(database, aliases).await
}

pub async fn repair_model_info(
    database: &Database,
    limit: u32,
) -> Result<(usize, usize, usize, usize), DatabaseError> {
    let limit = i64::from(limit.min(MAX_OPERATOR_ROWS));
    let rows = operator_persistence::list_model_info_repair_rows(database, limit).await?;
    let mut upgraded = 0;
    let mut skipped = 0;
    let mut errors = 0;
    for row in &rows {
        let model_id = &row.model_id;
        let Ok(mut detail) = serde_json::from_str::<Value>(&row.detail_json) else {
            errors += 1;
            continue;
        };
        let Some(object) = detail.as_object_mut() else {
            errors += 1;
            continue;
        };
        if object.get("limits").is_some() {
            skipped += 1;
            continue;
        }
        let limits =
            operator_persistence::model_limits_for_repair(database, model_id.clone()).await?;
        if let Some(limits) = limits.and_then(|text| serde_json::from_str(&text).ok()) {
            object.insert("limits".into(), limits);
        }
        let serialized = serde_json::to_string(&detail).unwrap_or_else(|_| "{}".into());
        operator_persistence::update_model_info_repair(database, model_id.clone(), serialized)
            .await?;
        upgraded += 1;
    }
    Ok((rows.len(), upgraded, skipped, errors))
}

pub async fn transcoding_stats(database: &Database, period: &str) -> Result<Value, DatabaseError> {
    validate_period(period)
        .map_err(|error| operator_persistence::invalid_parameter_error("validate period", error))?;
    // The dashboard repository owns the transcoding derivation so the CLI and
    // the HTTP endpoint report the same counts and the same per-direction
    // breakdown instead of each carrying its own SQL.
    crate::db::domains::dashboard::DashboardRepository::new(database)
        .transcoding_summary(period)
        .await
}

pub async fn recompute_costs(
    database: &Database,
    limit: Option<u32>,
    apply: bool,
) -> Result<CostSummary, DatabaseError> {
    let limit = limit.map(|value| i64::from(value.min(MAX_OPERATOR_ROWS)));
    let rows = operator_persistence::recompute_cost_rows(database, limit).await?;
    let mut summary = CostSummary {
        scanned: rows.len(),
        updated: 0,
        skipped: 0,
        skipped_no_snapshot: 0,
        skipped_missing_tokens: 0,
        old_total: 0,
        new_total: 0,
        pre_change_inclusive_rows: 0,
        canonical_uncached_input_rows: 0,
        input_convention_boundary: COST_REPRICING_BOUNDARY,
        changes: Vec::new(),
    };
    let mut updates = Vec::new();
    for row in rows {
        summary.old_total = summary.old_total.saturating_add(row.old_cost);
        if row.provider_cost.is_some() {
            summary.new_total = summary.new_total.saturating_add(row.old_cost);
            summary.skipped += 1;
            continue;
        }
        if row.tokens() == 0 {
            summary.skipped_missing_tokens += 1;
            summary.new_total = summary.new_total.saturating_add(row.old_cost);
            continue;
        }
        let Some((new_cost, exactness, convention)) = price_cost(database, &row).await? else {
            summary.skipped_no_snapshot += 1;
            summary.new_total = summary.new_total.saturating_add(row.old_cost);
            continue;
        };
        match convention {
            CostInputConvention::PreChangeInclusivePrompt => summary.pre_change_inclusive_rows += 1,
            CostInputConvention::CanonicalUncached => summary.canonical_uncached_input_rows += 1,
        }
        summary.new_total = summary.new_total.saturating_add(new_cost);
        if new_cost == row.old_cost && row.exactness != "estimated" && row.exactness != "unknown" {
            summary.skipped += 1;
            continue;
        }
        summary.updated += 1;
        summary.changes.push(CostChange {
            request_id: row.id,
            model_id: row.model_id.clone(),
            provider_id: row.provider_id.clone(),
            old_cost: row.old_cost,
            new_cost,
            old_exactness: row.exactness.clone(),
            new_exactness: exactness.clone(),
            reason: None,
        });
        updates.push(operator_persistence::RequestCostUpdate {
            id: row.id,
            cost: new_cost,
            exactness,
        });
    }
    if apply && !updates.is_empty() {
        operator_persistence::apply_recomputed_costs(database, updates).await?;
    }
    Ok(summary)
}

pub async fn repair_costs(
    database: &Database,
    provider: Option<&str>,
    since: Option<&str>,
    limit: Option<u32>,
    apply: bool,
) -> Result<RepairSummary, DatabaseError> {
    let provider = provider.map(str::to_owned);
    let since = since.map(str::to_owned);
    let limit = limit.map(|value| i64::from(value.min(MAX_OPERATOR_ROWS)));
    let rows =
        operator_persistence::repair_cost_rows(database, provider.clone(), since.clone(), limit)
            .await?;
    let mut summary = RepairSummary {
        scanned: rows.len(),
        suspicious: 0,
        repaired: 0,
        skipped_provider_reported: 0,
        unchanged: 0,
        old_total: 0,
        proposed_total: 0,
        changes: Vec::new(),
        breakdown: Vec::new(),
    };
    let mut updates = Vec::new();
    let mut grouped: BTreeMap<(String, Option<String>, String), RepairBreakdown> = BTreeMap::new();
    for row in rows {
        summary.old_total = summary.old_total.saturating_add(row.old_cost);
        summary.proposed_total = summary.proposed_total.saturating_add(row.old_cost);
        if row.provider_cost.is_some() {
            summary.skipped_provider_reported += 1;
            continue;
        }
        let reason = repair_reason(&row);
        let Some(reason) = reason else {
            continue;
        };
        summary.suspicious += 1;
        let convention = decide_cost_input_convention(
            row.upstream_protocol.as_deref(),
            row.input_tokens,
            row.cache_read,
            row.input_tokens_reported,
        )
        .convention;
        // A stored local estimate for a pre-change row used the same prompt
        // count convention, so recompute it rather than carrying the double
        // count into this repair path.
        let local = match (convention, row.local_cost, row.local_exactness.clone()) {
            (CostInputConvention::PreChangeInclusivePrompt, _, _) | (_, None, _) | (_, _, None) => {
                price_cost(database, &row)
                    .await?
                    .map(|(cost, exactness, _)| (cost, exactness))
            }
            (_, Some(cost), Some(exactness)) => Some((cost, exactness)),
        };
        let Some((local_cost, local_exactness)) = local else {
            continue;
        };
        let (new_cost, exactness) = repaired_cost(&row, local_cost, &local_exactness);
        if new_cost == row.old_cost && exactness == row.exactness {
            summary.unchanged += 1;
            continue;
        }
        summary.repaired += 1;
        summary.proposed_total = summary
            .proposed_total
            .saturating_add(new_cost - row.old_cost);
        let change = CostChange {
            request_id: row.id,
            model_id: row.model_id.clone(),
            provider_id: row.provider_id.clone(),
            old_cost: row.old_cost,
            new_cost,
            old_exactness: row.exactness.clone(),
            new_exactness: exactness.clone(),
            reason: Some(reason),
        };
        summary.changes.push(change);
        updates.push((row.id, new_cost, exactness));
        let key = (
            row.provider_id.clone(),
            row.account_name.clone(),
            row.model_id.clone(),
        );
        let item = grouped.entry(key.clone()).or_insert(RepairBreakdown {
            provider_id: key.0.clone(),
            account_name: key.1.clone(),
            model_id: key.2.clone(),
            rows: 0,
            old_total: 0,
            new_total: 0,
            delta: 0,
        });
        item.rows += 1;
        item.old_total += row.old_cost;
        item.new_total += new_cost;
        item.delta += new_cost - row.old_cost;
    }
    summary.breakdown = grouped.into_values().collect();
    summary
        .changes
        .sort_by_key(|change| std::cmp::Reverse((change.new_cost - change.old_cost).abs()));
    if apply && !updates.is_empty() {
        let audit_changes = summary.changes.clone();
        let repair_writes = updates
            .into_iter()
            .map(|(id, cost, exactness)| {
                let audit = audit_changes.iter().find(|change| change.request_id == id);
                let (old_cost, old_exactness, reason) = audit
                    .map(|change| {
                        (
                            change.old_cost,
                            change.old_exactness.clone(),
                            change.reason.clone().unwrap_or_else(|| "repair".into()),
                        )
                    })
                    .unwrap_or((0, "unknown".into(), "repair".into()));
                operator_persistence::RequestCostRepairWrite {
                    id,
                    cost,
                    exactness,
                    old_cost,
                    old_exactness,
                    reason,
                }
            })
            .collect();
        operator_persistence::apply_cost_repairs(
            database,
            repair_writes,
            provider.clone(),
            since.clone(),
        )
        .await?;
    }
    Ok(summary)
}

pub async fn explain_dashboard(
    database: &Database,
    period: &str,
    bucket: &str,
    group_by: &str,
) -> Result<Vec<ExplainQuery>, DatabaseError> {
    validate_dashboard_options(period, bucket, group_by).map_err(|error| {
        operator_persistence::invalid_parameter_error("validate dashboard options", error)
    })?;
    let plans = operator_persistence::explain_dashboard(
        database,
        period_modifier(period),
        bucket.to_owned(),
        group_by.to_owned(),
    )
    .await?;
    Ok(plans
        .into_iter()
        .map(|(name, plan)| ExplainQuery { name, plan })
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CostInputConvention {
    PreChangeInclusivePrompt,
    CanonicalUncached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CostInputDecision {
    regular_input_tokens: i64,
    convention: CostInputConvention,
}

/// Decide the regular-input counter from persisted protocol and usage facts.
/// Missing or inconsistent facts default to canonical uncached input (the
/// stored input is unchanged). Anthropic is always canonical because its
/// stored input never included cache reads; the OpenAI-family and Gemini
/// protocols share an inclusive reported prompt count, so a pre-change row of
/// either kind is priced with the cache read subtracted.
fn decide_cost_input_convention(
    upstream_protocol: Option<&str>,
    input_tokens: i64,
    cache_read_tokens: i64,
    input_tokens_reported: Option<i64>,
) -> CostInputDecision {
    let input_tokens = input_tokens.max(0);
    let cache_read_tokens = cache_read_tokens.max(0);
    let reported_matches_canonical = input_tokens_reported.is_some_and(|reported| {
        reported >= 0 && reported == input_tokens.saturating_add(cache_read_tokens)
    });
    let is_pre_change_inclusive = matches!(upstream_protocol, Some("openai" | "gemini"))
        && cache_read_tokens > 0
        && !reported_matches_canonical
        && input_tokens_reported == Some(input_tokens);

    if is_pre_change_inclusive {
        CostInputDecision {
            regular_input_tokens: input_tokens.saturating_sub(cache_read_tokens),
            convention: CostInputConvention::PreChangeInclusivePrompt,
        }
    } else {
        CostInputDecision {
            regular_input_tokens: input_tokens,
            convention: CostInputConvention::CanonicalUncached,
        }
    }
}

async fn price_cost(
    database: &Database,
    row: &CostRow,
) -> Result<Option<(i64, String, CostInputConvention)>, DatabaseError> {
    let snapshot = operator_persistence::price_snapshot(
        database,
        row.model_id.clone(),
        row.provider_id.clone(),
    )
    .await?;
    let decision = decide_cost_input_convention(
        row.upstream_protocol.as_deref(),
        row.input_tokens,
        row.cache_read,
        row.input_tokens_reported,
    );
    let Some((input, output, cache_read, cache_write)) = snapshot else {
        // A row with no price snapshot is not priced at all. That is the
        // pre-existing behaviour and this milestone does not change it: a row
        // written after the convention change keeps the amount it had.
        return Ok(None);
    };
    let regular_input = decision.regular_input_tokens;
    let mut cost = 0_i64;
    let categories = [
        (regular_input, input, 3_000_000_i64),
        (row.output_tokens.max(row.reasoning), output, 15_000_000_i64),
        (row.cache_read, cache_read, 300_000_i64),
        (row.cache_write, cache_write, 3_750_000_i64),
    ];
    let priced = categories
        .iter()
        .filter(|(tokens, rate, _)| *tokens > 0 && rate.is_some())
        .count();
    let nonzero = categories
        .iter()
        .filter(|(tokens, _, _)| *tokens > 0)
        .count();
    if nonzero > 0 && priced == 0 {
        return Ok(Some((
            fallback_cost(regular_input, row.output_tokens.max(row.reasoning)),
            "estimated".into(),
            decision.convention,
        )));
    }
    let mut partial = false;
    for (tokens, rate, fallback) in categories {
        if tokens <= 0 {
            continue;
        }
        let rate = rate.unwrap_or_else(|| {
            partial = true;
            fallback
        });
        cost = cost.saturating_add(
            ((tokens as i128).saturating_mul(rate as i128) / 1_000_000).min(250_000_000_i128)
                as i64,
        );
    }
    Ok(Some((
        cost.min(250_000_000),
        if partial { "partial" } else { "derived" }.into(),
        decision.convention,
    )))
}

fn fallback_cost(input_tokens: i64, output_tokens: i64) -> i64 {
    (((input_tokens.max(0) as i128 * 3_000_000_i128)
        + (output_tokens.max(0) as i128 * 15_000_000_i128))
        / 1_000_000)
        .min(250_000_000_i128) as i64
}

fn repair_reason(row: &CostRow) -> Option<String> {
    const CAP: i64 = 225_000_000;
    if row.old_cost >= CAP {
        return Some("near_request_cap".into());
    }
    let tokens = row.tokens();
    if tokens > 0 && row.old_cost / tokens.max(1) > 10_000 {
        return Some("implausible_cost_per_token".into());
    }
    if row.exactness == "estimated"
        && row.reserved > 0
        && row.old_cost > row.reserved.saturating_mul(4)
    {
        return Some("estimated_far_above_reservation".into());
    }
    if row.exactness == "estimated"
        && row.reserved > 0
        && row.old_cost == row.reserved
        && row
            .local_cost
            .is_some_and(|local| local > 0 && local < row.old_cost)
    {
        return Some("reservation_fallback_overrode_lower_local_estimate".into());
    }
    None
}

fn repaired_cost(row: &CostRow, local_cost: i64, local_exactness: &str) -> (i64, String) {
    if matches!(local_exactness, "derived" | "partial" | "exact") {
        return (local_cost.max(0), local_exactness.to_owned());
    }
    if row.tokens() <= 0 && row.old_cost <= 0 && row.reserved <= 0 {
        return (0, "unknown".into());
    }
    let tokens = row.tokens().max(1);
    let local_plausible = local_cost > 0 && local_cost <= tokens.saturating_mul(100);
    let reservation = (row.reserved > 0 && row.reserved <= 1_000_000)
        .then_some(row.reserved)
        .filter(|value| *value <= tokens.saturating_mul(100));
    let cost = match (local_plausible, reservation) {
        (true, Some(reservation)) => local_cost.min(reservation),
        (true, None) => local_cost,
        (false, Some(reservation)) => reservation,
        (false, None) => tokens.saturating_mul(5).clamp(1, 250_000_000),
    };
    (cost, "estimated".into())
}

impl CostRow {
    fn tokens(&self) -> i64 {
        self.input_tokens.max(0)
            + self.output_tokens.max(self.reasoning).max(0)
            + self.cache_read.max(0)
            + self.cache_write.max(0)
    }
}

fn catalog_row_substantive_fact_count(row: &operator_persistence::CatalogInfoModel) -> usize {
    let capabilities = object_from_text(&row.capabilities);
    let source_metadata = object_from_text(&row.source_metadata);
    let capability_facts = capabilities
        .iter()
        .filter(|(key, value)| provider_fact_value_is_substantive(key, value))
        .count();
    let source_facts = usize::from(source_metadata.values().any(value_is_nonempty));
    capability_facts + source_facts
}

fn materialized_substantive_provider_fact_count(
    detail: &Map<String, Value>,
    provider_fields: &Map<String, Value>,
) -> usize {
    provider_fields
        .keys()
        .filter(|key| key.as_str() != "protocol" && key.as_str() != "display_name")
        .filter(|key| {
            detail
                .get(key.as_str())
                .is_some_and(|value| provider_fact_value_is_substantive(key, value))
        })
        .count()
}

fn classify_model_info_status(
    detail: &Map<String, Value>,
    provider_fields: &Map<String, Value>,
    existing_status: Option<&str>,
    conflicts: bool,
    supplied_substantive_fact_count: usize,
) -> &'static str {
    if conflicts {
        return "conflicting";
    }
    let has_provider_materialization = provider_fields
        .keys()
        .any(|key| provider_fact_materialized(key, detail));
    if existing_status == Some("manual_override") && !has_provider_materialization {
        return "manual_override";
    }
    let has_display_name = detail
        .get("display_name")
        .and_then(Value::as_str)
        .is_some_and(|name| !name.trim().is_empty());
    let materialized_count = materialized_substantive_provider_fact_count(detail, provider_fields);
    let all_supplied_materialized = supplied_substantive_fact_count == 0
        || materialized_count >= supplied_substantive_fact_count;
    if has_display_name && materialized_count > 0 && all_supplied_materialized {
        return "fresh";
    }
    if has_display_name || materialized_count > 0 || supplied_substantive_fact_count > 0 {
        return "partial";
    }
    "sparse_new"
}

fn provider_fact_materialized(key: &str, detail: &Map<String, Value>) -> bool {
    let Some(value) = detail.get(key) else {
        return false;
    };
    match key {
        "protocol" | "display_name" => value.as_str().is_some_and(|text| !text.trim().is_empty()),
        _ => provider_fact_value_is_substantive(key, value),
    }
}

fn provider_fact_value_is_substantive(key: &str, value: &Value) -> bool {
    match key {
        "supports_tools" | "supports_vision" => value.as_bool().is_some(),
        "thinking" => thinking_fact_is_substantive(value),
        "source_metadata" => value.is_object() && value_is_nonempty(value),
        _ => value_is_nonempty(value),
    }
}

fn thinking_fact_is_substantive(value: &Value) -> bool {
    let Some(thinking) = value.as_object() else {
        return value_is_nonempty(value);
    };
    let non_unknown_status = thinking
        .get("status")
        .and_then(Value::as_str)
        .is_some_and(|status| !matches!(status.to_ascii_lowercase().as_str(), "unknown" | ""));
    let non_unknown_source = thinking
        .get("source")
        .and_then(Value::as_str)
        .is_some_and(|source| !matches!(source.to_ascii_lowercase().as_str(), "unknown" | ""));
    let non_empty_lists = ["native_protocols", "supported_efforts"].iter().any(|key| {
        thinking
            .get(*key)
            .and_then(Value::as_array)
            .is_some_and(|values| !values.is_empty())
    });
    let set_controls = ["toggle", "effort", "budget"].iter().any(|key| {
        thinking
            .get(*key)
            .and_then(Value::as_str)
            .is_some_and(|status| !matches!(status.to_ascii_lowercase().as_str(), "unknown" | ""))
    });
    let configured_budgets = ["budget_tokens_min", "budget_tokens_max"]
        .iter()
        .any(|key| thinking.get(*key).is_some_and(|value| !value.is_null()));
    non_unknown_status
        || non_unknown_source
        || non_empty_lists
        || set_controls
        || configured_budgets
}

fn value_is_nonempty(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(object) => object.values().any(value_is_nonempty),
        Value::Bool(_) | Value::Number(_) => true,
    }
}

fn model_info_conflicts_present(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "[]" || trimmed == "null" {
        return false;
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Object(conflicts)) => !conflicts.is_empty(),
        Ok(Value::Array(conflicts)) => !conflicts.is_empty(),
        Ok(Value::Null) => false,
        Ok(_) | Err(_) => true,
    }
}

fn object_from_text(text: &str) -> serde_json::Map<String, Value> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}
fn source_provenance_fields(provenance: &Map<String, Value>, source: &str) -> Map<String, Value> {
    provenance
        .get("sources")
        .and_then(Value::as_object)
        .and_then(|sources| sources.get(source))
        .and_then(Value::as_object)
        .and_then(|entry| entry.get("fields"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}
fn provenance_field_source<'a>(fields: &'a Map<String, Value>, field: &str) -> Option<&'a str> {
    fields
        .get(field)
        .and_then(Value::as_object)
        .and_then(|fact| fact.get("source"))
        .and_then(Value::as_str)
}
fn set_catalog_fact(
    detail: &mut Map<String, Value>,
    catalog_fields: &mut Map<String, Value>,
    operator_fields: &Map<String, Value>,
    key: &str,
    value: Option<Value>,
) {
    if provenance_field_source(operator_fields, key) == Some("operator") {
        catalog_fields.remove(key);
        return;
    }
    if let Some(value) = value {
        detail.insert(key.to_owned(), value);
        catalog_fields.insert(key.to_owned(), json!({"source":"provider_catalog"}));
    } else {
        if provenance_field_source(catalog_fields, key) == Some("provider_catalog") {
            detail.remove(key);
        }
        catalog_fields.remove(key);
    }
}
fn period_modifier(period: &str) -> &'static str {
    match period {
        "1h" => "-1 hour",
        "7d" => "-7 days",
        "30d" => "-30 days",
        _ => "-24 hours",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AccountConfig, ProviderConfig};

    fn provider_with_env_account(env_name: &str) -> Config {
        let mut config = Config::default();
        config.providers.insert(
            "provider".to_owned(),
            ProviderConfig {
                id: "provider".to_owned(),
                base_url: "https://provider.invalid/v1".to_owned(),
                protocols: vec!["openai".to_owned()],
                accounts: vec![AccountConfig {
                    name: "account".to_owned(),
                    enabled: true,
                    api_key_env: env_name.to_owned(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        config
    }

    #[test]
    fn account_status_resolves_the_adjacent_env_file_and_rejects_an_empty_value() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let root = directory.path();
        let config_path = root.join("config.toml");
        std::fs::write(
            root.join(".env"),
            "EGGPOOL_OPERATOR_STATUS_TEST=secret-value\nEGGPOOL_OPERATOR_EMPTY_TEST=\n",
        )
        .expect("env file writes");

        let configured = provider_with_env_account("EGGPOOL_OPERATOR_STATUS_TEST");
        let status = account_status_near(&configured, Some(&config_path));
        assert_eq!(status[0]["credential_configured"], Value::Bool(true));
        assert_eq!(status[0]["status"], Value::String("configured".to_owned()));

        let empty = provider_with_env_account("EGGPOOL_OPERATOR_EMPTY_TEST");
        let status = account_status_near(&empty, Some(&config_path));
        assert_eq!(status[0]["credential_configured"], Value::Bool(false));
        assert_eq!(
            status[0]["status"],
            Value::String("missing_credential".to_owned())
        );
    }

    #[tokio::test]
    async fn operator_process_runtime_carries_the_config_path() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(crate::db::DatabaseConfig {
            path: directory
                .path()
                .join("usage.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..crate::db::DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        let config_path = directory.path().join("config.toml");
        let process = operator_process_runtime(&database, &Config::default(), Some(&config_path))
            .expect("operator process runtime");
        assert_eq!(process.config_path(), Some(config_path.as_path()));
        database.close().await.expect("database closes");
    }
}
