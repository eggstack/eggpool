//! Operator model-info and request-cost persistence.
//!
//! Operator validation, pricing decisions, repair policy, and model-info merge
//! rules stay in crate::operations::operator; this module owns SQL, row mapping,
//! and transaction boundaries.
use crate::db::sql;

use crate::db::sql::{Error as SqliteError, OptionalExtension, params};
use serde_json::{Value, json};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec, database_utc_now,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatorOperation {
    CatalogModelsForInfo,
    RefreshModelInfoFromCatalog,
    ListModelInfo,
    ShowModelInfo,
    ListCompactModelObservations,
    ListAliases,
    SeedConfiguredAliases,
    ListModelInfoRepairRows,
    ModelLimitsForRepair,
    UpdateModelInfoRepair,
    RecomputeCostRows,
    PriceSnapshot,
    ApplyRecomputedCosts,
    RepairCostRows,
    ApplyCostRepairs,
    ExplainDashboard,
}

impl OperatorOperation {
    pub const ALL: &'static [Self] = &[
        Self::CatalogModelsForInfo,
        Self::RefreshModelInfoFromCatalog,
        Self::ListModelInfo,
        Self::ShowModelInfo,
        Self::ListCompactModelObservations,
        Self::ListAliases,
        Self::SeedConfiguredAliases,
        Self::ListModelInfoRepairRows,
        Self::ModelLimitsForRepair,
        Self::UpdateModelInfoRepair,
        Self::RecomputeCostRows,
        Self::PriceSnapshot,
        Self::ApplyRecomputedCosts,
        Self::RepairCostRows,
        Self::ApplyCostRepairs,
        Self::ExplainDashboard,
    ];
}

/// Declared consistency and concurrency requirements for operator SQL.
pub const fn operator_operation_spec(operation: OperatorOperation) -> OperationSpec {
    match operation {
        OperatorOperation::CatalogModelsForInfo => OperationSpec {
            name: "operator.catalog_models_for_info",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::RefreshModelInfoFromCatalog => OperationSpec {
            name: "operator.refresh_model_info_from_catalog",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "model_info_canonical.model_id unique upsert; lock existing canonical rows",
                    "model_info_overrides.model_id unique lookup inside the same transaction",
                ],
            },
        },
        OperatorOperation::ListModelInfo => OperationSpec {
            name: "operator.list_model_info",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::ShowModelInfo => OperationSpec {
            name: "operator.show_model_info",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::ListCompactModelObservations => OperationSpec {
            name: "operator.list_compact_model_observations",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::ListAliases => OperationSpec {
            name: "operator.list_aliases",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::SeedConfiguredAliases => OperationSpec {
            name: "operator.seed_configured_aliases",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "model_info_aliases(provider_id,alias,source) unique ON CONFLICT key",
                    "configured alias loop commits atomically",
                ],
            },
        },
        OperatorOperation::ListModelInfoRepairRows => OperationSpec {
            name: "operator.list_model_info_repair_rows",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::ModelLimitsForRepair => OperationSpec {
            name: "operator.model_limits_for_repair",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::UpdateModelInfoRepair => OperationSpec {
            name: "operator.update_model_info_repair",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["model_info_canonical.model_id identifies the updated row"],
            },
        },
        OperatorOperation::RecomputeCostRows => OperationSpec {
            name: "operator.recompute_cost_rows",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::PriceSnapshot => OperationSpec {
            name: "operator.price_snapshot",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::ApplyRecomputedCosts => OperationSpec {
            name: "operator.apply_recomputed_costs",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["all selected requests.id rows update in one transaction"],
            },
        },
        OperatorOperation::RepairCostRows => OperationSpec {
            name: "operator.repair_cost_rows",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        OperatorOperation::ApplyCostRepairs => OperationSpec {
            name: "operator.apply_cost_repairs",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "requests.id update and request_cost_repairs audit insert share one transaction",
                    "request_cost_repairs.request_id foreign key references requests.id",
                ],
            },
        },
        OperatorOperation::ExplainDashboard => OperationSpec {
            name: "operator.explain_dashboard",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

/// Reproduce the previous rusqlite InvalidParameterName classification for
/// domain validation failures without exposing the driver type to the domain.
pub(crate) fn invalid_parameter_error(operation: &str, message: String) -> DatabaseError {
    DatabaseError::Query {
        operation: operation.to_owned(),
        source: Box::new(SqliteError::InvalidParameterName(message)),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct CatalogInfoModel {
    pub model_id: String,
    pub display_name: Option<String>,
    pub protocol: String,
    pub capabilities: String,
    pub source_metadata: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ExistingModelInfo {
    pub detail_json: String,
    pub provenance_json: String,
    pub status: String,
    pub conflicts_json: String,
    pub within_sparse_new_accelerated_window: bool,
}

#[derive(Debug)]
pub(crate) struct ModelInfoCanonicalWrite {
    pub model_id: String,
    pub summary: String,
    pub detail_json: String,
    pub provenance_json: String,
    pub status: String,
    pub sparse: bool,
    pub next_refresh_ttl_s: u64,
}

const EFFECTIVE_MODEL_INFO_STATUS_SQL: &str = "(CASE WHEN status IN ('fresh','partial','sparse_new') AND next_refresh_at IS NOT NULL AND datetime(next_refresh_at) <= datetime('now') THEN 'stale' ELSE status END)";

pub(crate) async fn list_catalog_models_for_info(
    database: &Database,
    limit: i64,
) -> Result<Vec<CatalogInfoModel>, DatabaseError> {
    database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT model_id, display_name, protocol, capabilities, source_metadata FROM models WHERE model_id != '__deprecated__' ORDER BY model_id LIMIT ?1",
            )?;
            statement
                .query_map([limit], |row| {
                    Ok(CatalogInfoModel {
                        model_id: row.get(0)?,
                        display_name: row.get(1)?,
                        protocol: row.get(2)?,
                        capabilities: row.get(3)?,
                        source_metadata: row.get(4)?,
                    })
                })?
                .collect()
        })
        .await
}

/// Select only catalog rows that have no canonical row or whose recorded
/// refresh time is due. Missing rows come first, then rows with no recorded
/// refresh time, then the earliest due time; the model id breaks ties.
pub(crate) async fn list_due_catalog_models_for_info(
    database: &Database,
    limit: i64,
) -> Result<Vec<CatalogInfoModel>, DatabaseError> {
    database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT m.model_id, m.display_name, m.protocol, m.capabilities, m.source_metadata \
                 FROM models m LEFT JOIN model_info_canonical c ON c.model_id = m.model_id \
                 WHERE m.model_id != '__deprecated__' \
                   AND (c.model_id IS NULL OR c.next_refresh_at IS NULL OR datetime(c.next_refresh_at) <= datetime('now')) \
                 ORDER BY CASE WHEN c.model_id IS NULL THEN 0 WHEN c.next_refresh_at IS NULL THEN 1 ELSE 2 END ASC, c.next_refresh_at ASC, m.model_id ASC \
                 LIMIT ?1",
            )?;
            statement
                .query_map([limit], |row| {
                    Ok(CatalogInfoModel {
                        model_id: row.get(0)?,
                        display_name: row.get(1)?,
                        protocol: row.get(2)?,
                        capabilities: row.get(3)?,
                        source_metadata: row.get(4)?,
                    })
                })?
                .collect()
        })
        .await
}

/// Keep catalog row reads, canonical/override reads, pure merge callbacks, and
/// canonical writes in the same transaction after the initial catalog snapshot.
pub(crate) async fn refresh_model_info_from_catalog<F>(
    database: &Database,
    rows: Vec<CatalogInfoModel>,
    sparse_new_accelerated_days: u64,
    mut merge: F,
) -> Result<(usize, usize), DatabaseError>
where
    F: FnMut(
            CatalogInfoModel,
            Option<ExistingModelInfo>,
            Option<String>,
        ) -> ModelInfoCanonicalWrite
        + Send
        + 'static,
{
    let sparse_window_modifier = format!("+{sparse_new_accelerated_days} days");
    database.sql_transaction_by_name("operator.refresh_model_info_from_catalog",move |connection| {
            let lock = connection.row_lock_clause();
            let mut created = 0;
            let mut updated = 0;
            for row in &rows {
                let canonical_query = format!(
                    "SELECT detail_json, provenance_json, status, conflicts_json, \
                            CASE WHEN datetime(first_seen_at, ?2) >= datetime('now') THEN 1 ELSE 0 END \
                     FROM model_info_canonical WHERE model_id = ?1{lock}"
                );
                let existing: Option<ExistingModelInfo> = connection
                    .query_row(
                        &canonical_query,
                        params![&row.model_id, &sparse_window_modifier],
                        |stored| {
                            Ok(ExistingModelInfo {
                                detail_json: stored.get(0)?,
                                provenance_json: stored.get(1)?,
                                status: stored.get(2)?,
                                conflicts_json: stored.get(3)?,
                                within_sparse_new_accelerated_window: stored.get::<_, i64>(4)? != 0,
                            })
                        },
                    )
                    .optional()?;
                let is_new = existing.is_none();
                let override_query = format!(
                    "SELECT display_name FROM model_info_overrides WHERE model_id = ?1{lock}"
                );
                let database_display_name: Option<String> = connection
                    .query_row(
                        &override_query,
                        [&row.model_id],
                        |stored| stored.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten();
                let write = merge(row.clone(), existing, database_display_name);
                let ttl_modifier = format!("+{} seconds", write.next_refresh_ttl_s);
                connection.execute(
                    "INSERT INTO model_info_canonical (model_id,status,summary,detail_json,provenance_json,conflicts_json,sparse,first_seen_at,last_seen_at,last_refreshed_at,next_refresh_at) \
                     VALUES (?1,?2,?3,?4,?5,'{}',?6,datetime('now'),datetime('now'),datetime('now'),datetime('now', ?7)) \
                     ON CONFLICT(model_id) DO UPDATE SET \
                        status=excluded.status, summary=excluded.summary, \
                        detail_json=excluded.detail_json, provenance_json=excluded.provenance_json, \
                        sparse=excluded.sparse, last_seen_at=excluded.last_seen_at, \
                        last_refreshed_at=excluded.last_refreshed_at, next_refresh_at=excluded.next_refresh_at",
                    params![
                        write.model_id,
                        write.status,
                        write.summary,
                        write.detail_json,
                        write.provenance_json,
                        i64::from(write.sparse),
                        ttl_modifier
                    ],
                )?;
                if is_new {
                    created += 1;
                } else {
                    updated += 1;
                }
            }
            Ok((created, updated))
        })
        .await
}

pub(crate) async fn list_model_info(
    database: &Database,
    status: Option<String>,
    limit: i64,
) -> Result<Vec<Value>, DatabaseError> {
    let query = format!(
        "SELECT model_id,{EFFECTIVE_MODEL_INFO_STATUS_SQL} AS status,summary,detail_json,provenance_json,conflicts_json,sparse,first_seen_at,last_seen_at,last_refreshed_at,next_refresh_at \
         FROM model_info_canonical \
         WHERE (CAST(?1 AS TEXT) IS NULL OR {EFFECTIVE_MODEL_INFO_STATUS_SQL} = CAST(?1 AS TEXT)) \
         ORDER BY {EFFECTIVE_MODEL_INFO_STATUS_SQL}, model_id LIMIT ?2"
    );
    database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(&query)?;
            statement
                .query_map(params![status, limit], model_info_value)?
                .collect()
        })
        .await
}

pub(crate) async fn show_model_info(
    database: &Database,
    model_id: String,
) -> Result<Option<Value>, DatabaseError> {
    let query = format!(
        "SELECT model_id,{EFFECTIVE_MODEL_INFO_STATUS_SQL} AS status,summary,detail_json,provenance_json,conflicts_json,sparse,first_seen_at,last_seen_at,last_refreshed_at,next_refresh_at \
         FROM model_info_canonical WHERE lower(model_id)=lower(?1)"
    );
    database
        .sql_call(move |connection| {
            connection
                .query_row(&query, [model_id], model_info_value)
                .optional()
        })
        .await
}

/// Whether a non-withdrawn catalog row exists for this model identifier.
pub(crate) async fn catalog_model_exists(
    database: &Database,
    model_id: String,
) -> Result<bool, DatabaseError> {
    database.sql_call(move |connection| {
        Ok(connection
            .query_row(
                "SELECT 1 FROM models WHERE lower(model_id)=lower(?1) AND model_id != '__deprecated__' LIMIT 1",
                [model_id],
                |_row| Ok(()),
            )
            .optional()?
            .is_some())
    })
    .await
}

/// The operator override fields the console facts form prefills from.
#[derive(Debug, Clone, Default)]
pub(crate) struct ModelInfoOverrideFacts {
    pub family: Option<String>,
    pub display_name: Option<String>,
    pub notes: Option<String>,
}

/// Read the stored operator overrides for one existing model, when a row exists.
///
/// This is one bounded row read with no catalog data: the console never
/// synthesizes an operator value from a catalog display name.
pub(crate) async fn show_model_info_override_facts(
    database: &Database,
    model_id: String,
) -> Result<Option<ModelInfoOverrideFacts>, DatabaseError> {
    database
        .sql_call(move |connection| {
            connection
                .query_row(
                    "SELECT family, display_name, notes FROM model_info_overrides WHERE lower(model_id)=lower(?1) LIMIT 1",
                    [model_id],
                    |row| {
                        Ok(ModelInfoOverrideFacts {
                            family: row.get(0)?,
                            display_name: row.get(1)?,
                            notes: row.get(2)?,
                        })
                    },
                )
                .optional()
        })
        .await
}

/// Return newest bounded, metadata-only observations; raw upstream payloads
/// and hashes never leave persistence.
pub(crate) async fn list_compact_model_observations(
    database: &Database,
    model_id: String,
) -> Result<Vec<Value>, DatabaseError> {
    database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                r#"SELECT o.source, o.source_model_id, o.provider_id, o.observed_at,
                      o.confidence, o.normalized_json
               FROM model_info_observations o
               INNER JOIN (
                   SELECT source, MAX(observed_at) AS max_observed
                   FROM model_info_observations
                   WHERE lower(model_id)=lower(?1)
                   GROUP BY source
               ) latest
                 ON o.source=latest.source AND o.observed_at=latest.max_observed
               WHERE lower(o.model_id)=lower(?1)
               ORDER BY o.source, o.confidence DESC LIMIT 50"#,
            )?;
            let mut observations = statement
                .query_map([&model_id], |row| {
                    let normalized: String = row.get(5)?;
                    let normalized = serde_json::from_str::<Value>(&normalized).unwrap_or_else(
                        |error| {
                            tracing::warn!(
                                error = %error,
                                "operator model observation has corrupt normalized JSON; using empty object"
                            );
                            json!({})
                        },
                    );
                    Ok(json!({
                        "source": row.get::<_, String>(0)?,
                        "source_model_id": row.get::<_, String>(1)?,
                        "provider_id": row.get::<_, Option<String>>(2)?,
                        "observed_at": row.get::<_, String>(3)?,
                        "confidence": row.get::<_, f64>(4)?,
                        "display_name": normalized.get("display_name"),
                        "context_window": normalized.get("context_window"),
                        "max_output_tokens": normalized.get("max_output_tokens"),
                        "modalities": normalized.get("modalities"),
                    }))
                })?
                .collect::<Result<Vec<_>, _>>()?;

            // The authoritative catalog observation is projected only when
            // canonical provenance explicitly records the provider catalog.
            let provenance = connection
                .query_row(
                    "SELECT provenance_json FROM model_info_canonical WHERE lower(model_id)=lower(?1)",
                    [&model_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let has_provider_catalog = provenance
                .as_deref()
                .and_then(|value| serde_json::from_str::<Value>(value).ok())
                .is_some_and(|value| {
                    let sources = value.get("sources").unwrap_or(&value);
                    sources.as_array().is_some_and(|items| {
                        items.iter().any(|item| item.as_str() == Some("provider_catalog"))
                    }) || sources
                        .as_object()
                        .is_some_and(|items| items.contains_key("provider_catalog"))
                });
            if has_provider_catalog
                && !observations
                    .iter()
                    .any(|row| row["source"].as_str() == Some("provider_catalog"))
            {
                let mut statement = connection.prepare(
                    "SELECT model_id, provider_id, display_name, last_seen_at FROM models WHERE lower(model_id)=lower(?1) LIMIT 1",
                )?;
                if let Some((source_model_id, provider_id, display_name, observed_at)) = statement
                    .query_row([&model_id], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    })
                    .optional()?
                {
                    observations.push(json!({
                        "source": "provider_catalog",
                        "source_model_id": source_model_id,
                        "provider_id": provider_id,
                        "observed_at": observed_at,
                        "confidence": 1.0,
                        "display_name": display_name,
                        "context_window": Value::Null,
                        "max_output_tokens": Value::Null,
                        "modalities": Value::Null,
                    }));
                }
            }
            observations.sort_by(|left, right| {
                left["source"]
                    .as_str()
                    .cmp(&right["source"].as_str())
                    .then_with(|| {
                        right["confidence"]
                            .as_f64()
                            .partial_cmp(&left["confidence"].as_f64())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            });
            observations.truncate(50);
            Ok(observations)
        })
        .await
}

pub(crate) async fn list_aliases(
    database: &Database,
    model_id: String,
    source: Option<String>,
    limit: i64,
) -> Result<Vec<Value>, DatabaseError> {
    database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT source,alias,provider_id,confidence,active,last_seen_at FROM model_info_aliases WHERE lower(model_id)=lower(?1) AND (CAST(?2 AS TEXT) IS NULL OR source=CAST(?2 AS TEXT)) ORDER BY source,last_seen_at DESC LIMIT ?3",
            )?;
            statement
                .query_map(params![model_id, source, limit], |row| {
                    Ok(json!({
                        "source": row.get::<_, String>(0)?,
                        "alias": row.get::<_, String>(1)?,
                        "provider_id": row.get::<_, Option<String>>(2)?,
                        "confidence": row.get::<_, Option<f64>>(3)?,
                        "active": row.get::<_, i64>(4)? != 0,
                        "last_seen_at": row.get::<_, Option<String>>(5)?,
                    }))
                })?
                .collect()
        })
        .await
}

#[derive(Debug, Clone)]
pub(crate) struct ConfiguredAliasWrite {
    pub model_id: String,
    pub provider_id: String,
    pub alias: String,
    pub source: String,
    pub notes: Option<String>,
}

pub(crate) async fn seed_configured_aliases(
    database: &Database,
    aliases: Vec<ConfiguredAliasWrite>,
) -> Result<usize, DatabaseError> {
    database.sql_transaction_by_name("operator.seed_configured_aliases",move |connection| {
            let mut count = 0;
            for alias in &aliases {
                let changed = connection.execute(
                    "INSERT INTO model_info_aliases (model_id,provider_id,alias,source,confidence,active,notes) VALUES (?1,?2,?3,?4,1.0,1,?5) ON CONFLICT(provider_id,alias,source) DO UPDATE SET model_id=excluded.model_id,confidence=excluded.confidence,active=1,last_seen_at=datetime('now'),notes=excluded.notes",
                    params![alias.model_id, alias.provider_id, alias.alias, alias.source, alias.notes],
                )?;
                count += usize::from(changed > 0);
            }
            Ok(count)
        })
        .await
}

#[derive(Debug, Clone)]
pub(crate) struct ModelInfoRepairRow {
    pub model_id: String,
    pub detail_json: String,
}

pub(crate) async fn list_model_info_repair_rows(
    database: &Database,
    limit: i64,
) -> Result<Vec<ModelInfoRepairRow>, DatabaseError> {
    database
        .sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT model_id,detail_json FROM model_info_canonical ORDER BY model_id LIMIT ?1",
            )?;
            statement
                .query_map([limit], |row| {
                    Ok(ModelInfoRepairRow {
                        model_id: row.get(0)?,
                        detail_json: row.get(1)?,
                    })
                })?
                .collect()
        })
        .await
}

pub(crate) async fn model_limits_for_repair(
    database: &Database,
    model_id: String,
) -> Result<Option<String>, DatabaseError> {
    database
        .sql_call(move |connection| {
            let row: Option<(String, String)> = connection
                .query_row(
                    "SELECT capabilities, source_metadata FROM models WHERE model_id=?1",
                    [model_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((capabilities, source_metadata)) = row else {
                return Ok(None);
            };
            let parse = |raw: String| {
                serde_json::from_str::<Value>(&raw).map_err(|_| sql::Error::Backend {
                    detail: "model metadata is not valid JSON".to_owned(),
                })
            };
            let capabilities = parse(capabilities)?;
            let source_metadata = parse(source_metadata)?;
            let extract =
                |document: &Value, key: &str| document.get(key).cloned().unwrap_or(Value::Null);
            let limits = json!({
                "effective_context": extract(&capabilities, "context_tokens"),
                "external_context": extract(&source_metadata, "context_window_external"),
                "effective_output": extract(&capabilities, "max_output_tokens"),
                "external_output": extract(&source_metadata, "max_output_tokens"),
            });
            Ok(Some(limits.to_string()))
        })
        .await
}

pub(crate) async fn update_model_info_repair(
    database: &Database,
    model_id: String,
    detail_json: String,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("operator.update_model_info_repair",move |connection| {
            let lock = connection.row_lock_clause();
            let query = format!("SELECT provenance_json FROM model_info_canonical WHERE model_id=?1{lock}");
            let provenance: Option<String> = connection
                .query_row(&query, [&model_id], |row| row.get(0))
                .optional()?;
            let Some(provenance) = provenance else {
                return Ok(());
            };
            let mut document: Value =
                serde_json::from_str(&provenance).map_err(|_| sql::Error::Backend {
                    detail: "model provenance is not valid JSON".to_owned(),
                })?;
            let Some(object) = document.as_object_mut() else {
                return Err(sql::Error::Backend {
                    detail: "model provenance is not a JSON object".to_owned(),
                });
            };
            object.insert("backfilled_limits".to_owned(), Value::Bool(true));
            let provenance = document.to_string();
            connection
                .execute(
                    "UPDATE model_info_canonical SET detail_json=?1,provenance_json=?2 WHERE model_id=?3",
                    params![detail_json, provenance, model_id],
                )
                .map(|_| ())
        })
        .await
}

#[derive(Debug)]
pub(crate) struct CostRow {
    pub id: i64,
    pub model_id: String,
    pub provider_id: String,
    pub exactness: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub reasoning: i64,
    pub old_cost: i64,
    pub provider_cost: Option<i64>,
    pub reserved: i64,
    pub input_tokens_reported: Option<i64>,
    pub upstream_protocol: Option<String>,
    pub local_cost: Option<i64>,
    pub local_exactness: Option<String>,
    pub account_name: Option<String>,
}

impl CostRow {
    fn from_row(row: &sql::Row<'_>) -> Result<Self, SqliteError> {
        Ok(Self {
            id: row.get(0)?,
            model_id: row.get(1)?,
            provider_id: row
                .get::<_, Option<String>>(2)?
                .unwrap_or_else(|| "opencode-go".into()),
            exactness: row
                .get::<_, Option<String>>(3)?
                .unwrap_or_else(|| "unknown".into()),
            input_tokens: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            output_tokens: row.get::<_, Option<i64>>(5)?.unwrap_or(0),
            cache_read: row.get::<_, Option<i64>>(6)?.unwrap_or(0),
            cache_write: row.get::<_, Option<i64>>(7)?.unwrap_or(0),
            reasoning: row.get::<_, Option<i64>>(8)?.unwrap_or(0),
            old_cost: row.get::<_, Option<i64>>(9)?.unwrap_or(0),
            provider_cost: row.get(10)?,
            reserved: row.get::<_, Option<i64>>(11)?.unwrap_or(0),
            input_tokens_reported: row.get(12)?,
            upstream_protocol: row.get(13)?,
            local_cost: None,
            local_exactness: None,
            account_name: None,
        })
    }

    fn from_repair_row(row: &sql::Row<'_>) -> Result<Self, SqliteError> {
        let mut value = Self::from_row(row)?;
        value.local_cost = row.get(14)?;
        value.local_exactness = row.get(15)?;
        value.account_name = row.get(16)?;
        Ok(value)
    }
}

pub(crate) async fn recompute_cost_rows(
    database: &Database,
    limit: Option<i64>,
) -> Result<Vec<CostRow>, DatabaseError> {
    database.sql_call(move |connection| {
            let sql = "SELECT id,model_id,provider_id,exactness,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,reasoning_tokens,cost_microdollars,provider_cost_microdollars,reserved_microdollars,input_tokens_reported,upstream_protocol FROM requests WHERE status!='pending' ORDER BY started_at DESC,id DESC";
            let sql = if limit.is_some() {
                format!("{sql} LIMIT ?1")
            } else {
                sql.into()
            };
            let mut statement = connection.prepare(&sql)?;
            match limit {
                Some(limit) => statement
                    .query_map([limit], CostRow::from_row)?
                    .collect(),
                None => statement.query_map(sql::params![], CostRow::from_row)?.collect(),
            }
        })
        .await
}

pub(crate) async fn repair_cost_rows(
    database: &Database,
    provider: Option<String>,
    since: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<CostRow>, DatabaseError> {
    database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT r.id,r.model_id,r.provider_id,r.exactness,r.input_tokens,r.output_tokens,r.cache_read_tokens,r.cache_write_tokens,r.reasoning_tokens,r.cost_microdollars,r.provider_cost_microdollars,r.reserved_microdollars,r.input_tokens_reported,r.upstream_protocol,r.local_cost_microdollars,r.local_cost_exactness,a.name FROM requests r LEFT JOIN accounts a ON a.id=r.account_id WHERE r.status!='pending' AND (CAST(?1 AS TEXT) IS NULL OR LOWER(COALESCE(r.provider_id,'')) LIKE LOWER('%'||CAST(?1 AS TEXT)||'%') OR LOWER(COALESCE(a.name,'')) LIKE LOWER('%'||CAST(?1 AS TEXT)||'%')) AND (CAST(?2 AS TEXT) IS NULL OR r.started_at >= CAST(?2 AS TEXT)) ORDER BY r.cost_microdollars DESC NULLS LAST,r.started_at DESC,r.id DESC LIMIT COALESCE(?3,9223372036854775807)",
            )?;
            statement
                .query_map(params![provider, since, limit], CostRow::from_repair_row)?
                .collect()
        })
        .await
}

type PriceSnapshotRow = (
    Option<i64>,
    Option<f64>,
    Option<i64>,
    Option<f64>,
    Option<i64>,
    Option<i64>,
);

pub(crate) async fn price_snapshot(
    database: &Database,
    model_id: String,
    provider_id: String,
) -> Result<Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)>, DatabaseError> {
    database.sql_call(move |connection| {
            let row: Option<PriceSnapshotRow> = connection
                .query_row(
                    "SELECT input_per_million_microdollars,input_price_per_1k,output_per_million_microdollars,output_price_per_1k,cache_read_per_million_microdollars,cache_write_per_million_microdollars FROM model_price_snapshots WHERE model_id=?1 AND provider_id=?2 ORDER BY captured_at DESC,id DESC LIMIT 1",
                    params![model_id, provider_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
                )
                .optional()?;
            Ok(row.map(
                |(input_million, input_1k, output_million, output_1k, cache_read, cache_write)| {
                    (
                        input_million.or_else(|| {
                            input_1k.map(|price| (price * 1_000_000_000.0) as i64)
                        }),
                        output_million.or_else(|| {
                            output_1k.map(|price| (price * 1_000_000_000.0) as i64)
                        }),
                        cache_read,
                        cache_write,
                    )
                },
            ))
        })
        .await
}

#[derive(Debug)]
pub(crate) struct RequestCostUpdate {
    pub id: i64,
    pub cost: i64,
    pub exactness: String,
}

pub(crate) async fn apply_recomputed_costs(
    database: &Database,
    updates: Vec<RequestCostUpdate>,
) -> Result<(), DatabaseError> {
    database
        .sql_transaction_by_name("operator.apply_recomputed_costs", move |connection| {
            for update in &updates {
                connection.execute(
                    "UPDATE requests SET cost_microdollars=?1,exactness=?2 WHERE id=?3",
                    params![update.cost, update.exactness, update.id],
                )?;
            }
            Ok(())
        })
        .await
}

#[derive(Debug)]
pub(crate) struct RequestCostRepairWrite {
    pub id: i64,
    pub cost: i64,
    pub exactness: String,
    pub old_cost: i64,
    pub old_exactness: String,
    pub reason: String,
}

pub(crate) async fn apply_cost_repairs(
    database: &Database,
    updates: Vec<RequestCostRepairWrite>,
    provider: Option<String>,
    since: Option<String>,
) -> Result<(), DatabaseError> {
    database.sql_transaction_by_name("operator.apply_cost_repairs",move |connection| {
            let lock = connection.row_lock_clause();
            for update in &updates {
                let query = format!(
                    "SELECT COALESCE(cost_microdollars, 0), COALESCE(exactness, 'unknown') FROM requests WHERE id = ?1{lock}"
                );
                let current: Option<(i64, String)> = connection
                    .query_row(&query, [update.id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?;
                let Some((old_cost, old_exactness)) = current else {
                    continue;
                };
                if old_cost != update.old_cost || old_exactness != update.old_exactness {
                    continue;
                }
                connection.execute(
                    "UPDATE requests SET cost_microdollars=?1,exactness=?2 WHERE id=?3",
                    params![update.cost, update.exactness, update.id],
                )?;
                connection.execute(
                    "INSERT INTO request_cost_repairs (request_id,old_cost_microdollars,new_cost_microdollars,old_exactness,new_exactness,reason,provider_filter,since_date) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![update.id, update.old_cost, update.cost, update.old_exactness, update.exactness, update.reason, provider, since],
                )?;
            }
            Ok(())
        })
        .await
}

fn operator_period_bounds(now_seconds: i64, modifier: &str) -> (i64, i64) {
    let span_seconds = match modifier {
        "-1 hour" => 60 * 60,
        "-7 days" => 7 * 24 * 60 * 60,
        "-30 days" => 30 * 24 * 60 * 60,
        _ => 24 * 60 * 60,
    };
    (now_seconds.saturating_sub(span_seconds), now_seconds)
}

pub(crate) async fn explain_dashboard(
    database: &Database,
    modifier: &'static str,
    bucket: String,
    group_by: String,
) -> Result<Vec<(String, Vec<String>)>, DatabaseError> {
    let group_expr = match group_by.as_str() {
        "provider" => "r.provider_id",
        "model" => "r.model_id",
        "account" => "CAST(r.account_id AS TEXT)",
        _ => "r.provider_id || '/' || r.model_id",
    };
    let end_seconds = database.sql_call(database_utc_now).await?.unix_seconds();
    let (start_seconds, end_seconds) = operator_period_bounds(end_seconds, modifier);
    let bucket_expr = if bucket == "day" {
        "strftime('%Y-%m-%d 00:00:00',r.started_at)"
    } else {
        "strftime('%Y-%m-%d %H:00:00',r.started_at)"
    };
    let queries = vec![
        (
            "fetch_timeseries",
            format!(
                "SELECT {bucket_expr},COUNT(*) FROM requests r WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch') GROUP BY 1"
            ),
        ),
        (
            "fetch_grouped_timeseries",
            format!(
                "SELECT {bucket_expr},{group_expr},COUNT(*) FROM requests r WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch') GROUP BY 1,2"
            ),
        ),
        (
            "fetch_summary",
            "SELECT COUNT(*),SUM(input_tokens),SUM(output_tokens),SUM(cost_microdollars) FROM requests r WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch')".to_owned(),
        ),
        (
            "fetch_account_stats",
            "SELECT r.account_id,COUNT(*) FROM requests r WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch') GROUP BY r.account_id".to_owned(),
        ),
        (
            "fetch_model_stats",
            "SELECT r.model_id,COUNT(*) FROM requests r WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch') GROUP BY r.model_id".to_owned(),
        ),
        (
            "fetch_bandwidth_timeseries",
            format!(
                "SELECT {bucket_expr},SUM(bytes_received),SUM(bytes_emitted) FROM requests r WHERE r.started_at >= datetime(?1, 'unixepoch') AND r.started_at < datetime(?2, 'unixepoch') GROUP BY 1"
            ),
        ),
    ];
    let mut result = Vec::with_capacity(queries.len());
    for (name, sql) in queries {
        let plan = database
            .sql_call({
                let sql = sql.clone();
                move |connection| {
                    let mut statement = connection.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
                    statement
                        .query_map(sql::params![start_seconds, end_seconds], |row| row.get(3))?
                        .collect()
                }
            })
            .await?;
        result.push((name.into(), plan));
    }
    Ok(result)
}
fn model_info_value(row: &sql::Row<'_>) -> Result<Value, SqliteError> {
    let detail: String = row.get(3)?;
    let provenance: String = row.get(4)?;
    let conflicts: String = row.get(5)?;
    let parse_or_empty = |text: &str| {
        serde_json::from_str::<Value>(text).unwrap_or_else(|error| {
            tracing::warn!(
                error = %error,
                "operator model_info has corrupt JSON column; using empty object"
            );
            json!({})
        })
    };
    Ok(json!({
        "model_id": row.get::<_, String>(0)?,
        "status": row.get::<_, String>(1)?,
        "summary": row.get::<_, Option<String>>(2)?,
        "detail": parse_or_empty(&detail),
        "provenance": parse_or_empty(&provenance),
        "conflicts": parse_or_empty(&conflicts),
        "sparse": row.get::<_, i64>(6)? != 0,
        "first_seen_at": row.get::<_, String>(7)?,
        "last_seen_at": row.get::<_, String>(8)?,
        "last_refreshed_at": row.get::<_, Option<String>>(9)?,
        "next_refresh_at": row.get::<_, Option<String>>(10)?,
    }))
}

#[cfg(test)]
mod period_tests {
    use super::operator_period_bounds;
    use crate::db::contract::{UtcTimestamp, UtcWindow};

    #[test]
    fn operator_period_bounds_preserve_spans_and_half_open_edges() {
        const NOW: i64 = 1_700_000_000;
        for (modifier, span) in [
            ("-1 hour", 60 * 60),
            ("-7 days", 7 * 24 * 60 * 60),
            ("-30 days", 30 * 24 * 60 * 60),
            ("-24 hours", 24 * 60 * 60),
            ("unknown", 24 * 60 * 60),
        ] {
            let (start, end) = operator_period_bounds(NOW, modifier);
            assert_eq!((start, end), (NOW - span, NOW));
        }

        let (start, end) = operator_period_bounds(NOW, "-7 days");
        let window = UtcWindow::new(
            UtcTimestamp::from_unix_seconds(start),
            UtcTimestamp::from_unix_seconds(end),
        )
        .expect("positive operator period creates a window");
        assert!(window.contains(UtcTimestamp::from_unix_seconds(start)));
        assert!(window.contains(UtcTimestamp::from_unix_seconds(end - 1)));
        assert!(!window.contains(UtcTimestamp::from_unix_seconds(end)));
    }
}
