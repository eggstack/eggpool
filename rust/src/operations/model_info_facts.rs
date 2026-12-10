//! The operator-owned write boundary for model facts and benchmark observations.
//!
//! Validation and the read-modify-write of the canonical detail object and
//! overrides stay here so the CLI and administrator console share one path.

use serde_json::{Map, Value, json};
use tokio_rusqlite::rusqlite::{self, OptionalExtension, params};

use crate::{
    db::{Database, DatabaseError},
    public_stats::validate_public_benchmark_row,
};

/// Maximum benchmark rows retained for one model.
pub const MAX_BENCHMARKS_PER_MODEL: usize = 32;
const MAX_BENCHMARK_NAME_CHARS: usize = 128;
const MAX_BENCHMARK_SOURCE_CHARS: usize = 128;

/// A third-party benchmark observation supplied by an operator.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchmarkInput {
    pub name: String,
    pub score: f64,
    pub source: String,
    pub observed_at: String,
}

/// The fields an operator may set on a model.
///
/// Every field is optional so one write does not replace facts the caller did
/// not ask to change. The visibility flag can be combined with fact updates in
/// one transaction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelFactsUpdate {
    pub family: Option<String>,
    pub license: Option<String>,
    pub display_name: Option<String>,
    pub operator_note: Option<String>,
    pub hide_benchmark_sources: Option<bool>,
}

/// Failures from validating or writing operator-supplied model facts.
#[derive(Debug, thiserror::Error)]
pub enum ModelInfoFactsError {
    #[error("model-info database operation failed: {0}")]
    Database(#[from] DatabaseError),
    #[error("model id must be non-empty and at most 128 characters")]
    InvalidModelId,
    #[error("audit actor id must not be empty")]
    InvalidActor,
    #[error("model was not found in the catalog")]
    ModelNotFound,
    #[error("benchmark row is not publishable")]
    InvalidBenchmark,
    #[error("benchmark name or source exceeds its 128-character limit")]
    BenchmarkLabelTooLong,
    #[error("benchmark name and source must both be supplied to clear one row")]
    InvalidBenchmarkSelector,
    #[error("model has reached the {limit}-benchmark limit")]
    BenchmarkLimitExceeded { limit: usize },
    #[error("at least one model fact or visibility setting is required")]
    EmptyUpdate,
    #[error("{field} must not be empty")]
    EmptyFact { field: &'static str },
    #[error("stored model-info {field} is not a JSON object")]
    InvalidStoredJson { field: &'static str },
}

/// Set or replace one benchmark observation and audit the write.
pub async fn set_benchmark(
    database: &Database,
    actor_id: &str,
    model_id: &str,
    input: BenchmarkInput,
) -> Result<(), ModelInfoFactsError> {
    let actor_id = validate_actor(actor_id)?;
    let model_id = validate_model_id(model_id)?;
    let name = input.name.trim().to_owned();
    let source = input.source.trim().to_owned();
    if name.chars().count() > MAX_BENCHMARK_NAME_CHARS
        || source.chars().count() > MAX_BENCHMARK_SOURCE_CHARS
    {
        return Err(ModelInfoFactsError::BenchmarkLabelTooLong);
    }
    validate_public_benchmark_row(&name, input.score, &source, &input.observed_at)
        .map_err(|_| ModelInfoFactsError::InvalidBenchmark)?;
    let row = json!({
        "name": name,
        "score": input.score,
        "source": source,
        "observed_at": input.observed_at,
    });

    database
        .with_transaction(move |connection| {
            if !model_exists(connection, &model_id)? {
                return Ok(Err(ModelInfoFactsError::ModelNotFound));
            }
            let existing = read_canonical(connection, &model_id)?;
            let (mut detail, mut provenance) = match existing.as_ref() {
                Some((detail, provenance)) => match (
                    parse_object(detail, "detail"),
                    parse_object(provenance, "provenance"),
                ) {
                    (Ok(detail), Ok(provenance)) => (detail, provenance),
                    (Err(error), _) | (_, Err(error)) => return Ok(Err(error)),
                },
                None => (Map::new(), Map::new()),
            };
            let mut rows = detail
                .get("benchmarks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let before = rows.len();
            rows.retain(|existing| {
                let existing_name = existing
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| existing.get("benchmark").and_then(Value::as_str));
                existing_name.map(str::trim) != Some(name.as_str())
                    || existing
                        .get("source")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        != Some(source.as_str())
            });
            if rows.len() == before && rows.len() >= MAX_BENCHMARKS_PER_MODEL {
                return Ok(Err(ModelInfoFactsError::BenchmarkLimitExceeded {
                    limit: MAX_BENCHMARKS_PER_MODEL,
                }));
            }
            rows.push(row);
            detail.insert("benchmarks".into(), Value::Array(rows));
            let updated_at = database_timestamp(connection)?;
            mark_operator_provenance(&mut provenance, "benchmarks", &updated_at, false);
            let detail_json = json_object(&detail);
            let provenance_json = json_object(&provenance);
            write_canonical(
                connection,
                &model_id,
                existing.is_some(),
                &detail_json,
                &provenance_json,
            )?;
            write_audit(connection, &actor_id, "model_info_benchmark_set", &model_id)?;
            Ok(Ok(()))
        })
        .await??;
    Ok(())
}

/// Clear one benchmark row by its name and source, or clear all rows for a model.
pub async fn clear_benchmarks(
    database: &Database,
    actor_id: &str,
    model_id: &str,
    name: Option<&str>,
    source: Option<&str>,
) -> Result<usize, ModelInfoFactsError> {
    let actor_id = validate_actor(actor_id)?;
    let model_id = validate_model_id(model_id)?;
    let selector = match (name, source) {
        (None, None) => None,
        (Some(name), Some(source))
            if !name.trim().is_empty()
                && !source.trim().is_empty()
                && name.chars().count() <= MAX_BENCHMARK_NAME_CHARS
                && source.chars().count() <= MAX_BENCHMARK_SOURCE_CHARS =>
        {
            Some((name.trim().to_owned(), source.trim().to_owned()))
        }
        _ => return Err(ModelInfoFactsError::InvalidBenchmarkSelector),
    };
    let outcome = database
        .with_transaction(move |connection| {
            if !model_exists(connection, &model_id)? {
                return Ok(Err(ModelInfoFactsError::ModelNotFound));
            }
            let Some((detail_text, provenance_text)) = read_canonical(connection, &model_id)?
            else {
                return Ok(Ok(0));
            };
            let mut detail = match parse_object(&detail_text, "detail") {
                Ok(detail) => detail,
                Err(error) => return Ok(Err(error)),
            };
            let mut provenance = match parse_object(&provenance_text, "provenance") {
                Ok(provenance) => provenance,
                Err(error) => return Ok(Err(error)),
            };
            let Some(rows) = detail.get("benchmarks").and_then(Value::as_array) else {
                return Ok(Ok(0));
            };
            let before = rows.len();
            let rows = rows
                .iter()
                .filter(|row| {
                    let matches_selector = selector.as_ref().is_none_or(|(name, source)| {
                        let row_name = row
                            .get("name")
                            .and_then(Value::as_str)
                            .or_else(|| row.get("benchmark").and_then(Value::as_str));
                        row_name.map(str::trim) == Some(name.as_str())
                            && row.get("source").and_then(Value::as_str).map(str::trim)
                                == Some(source.as_str())
                    });
                    !matches_selector
                })
                .cloned()
                .collect::<Vec<_>>();
            let removed = before - rows.len();
            if removed == 0 {
                return Ok(Ok(0));
            }
            if rows.is_empty() {
                detail.remove("benchmarks");
            } else {
                detail.insert("benchmarks".into(), Value::Array(rows));
            }
            let updated_at = database_timestamp(connection)?;
            mark_operator_provenance(&mut provenance, "benchmarks", &updated_at, true);
            write_canonical(
                connection,
                &model_id,
                true,
                &json_object(&detail),
                &json_object(&provenance),
            )?;
            write_audit(
                connection,
                &actor_id,
                "model_info_benchmarks_cleared",
                &model_id,
            )?;
            Ok(Ok(removed))
        })
        .await??;
    Ok(outcome)
}

/// Set any requested per-model facts, optionally changing benchmark visibility in the same transaction.
pub async fn set_facts(
    database: &Database,
    actor_id: &str,
    model_id: &str,
    update: &ModelFactsUpdate,
) -> Result<(), ModelInfoFactsError> {
    let actor_id = validate_actor(actor_id)?;
    let model_id = validate_model_id(model_id)?;
    let update = ModelFactsUpdate {
        family: normalize_fact(update.family.as_deref(), "family")?,
        license: normalize_fact(update.license.as_deref(), "license")?,
        display_name: normalize_fact(update.display_name.as_deref(), "display name")?,
        operator_note: normalize_fact(update.operator_note.as_deref(), "operator note")?,
        hide_benchmark_sources: update.hide_benchmark_sources,
    };
    if update.family.is_none()
        && update.license.is_none()
        && update.display_name.is_none()
        && update.operator_note.is_none()
        && update.hide_benchmark_sources.is_none()
    {
        return Err(ModelInfoFactsError::EmptyUpdate);
    }
    let has_detail_updates = update.family.is_some()
        || update.license.is_some()
        || update.display_name.is_some()
        || update.operator_note.is_some();

    database
        .with_transaction(move |connection| {
            if !model_exists(connection, &model_id)? {
                return Ok(Err(ModelInfoFactsError::ModelNotFound));
            }
            let existing = if has_detail_updates {
                read_canonical(connection, &model_id)?
            } else {
                None
            };
            let (mut detail, mut provenance) = match existing.as_ref() {
                Some((detail, provenance)) => match (parse_object(detail, "detail"), parse_object(provenance, "provenance")) {
                    (Ok(detail), Ok(provenance)) => (detail, provenance),
                    (Err(error), _) | (_, Err(error)) => return Ok(Err(error)),
                },
                None => (Map::new(), Map::new()),
            };
            let updated_at = database_timestamp(connection)?;
            if let Some(value) = update.family.as_deref() {
                detail.insert("family".into(), Value::String(value.into()));
                mark_operator_provenance(&mut provenance, "family", &updated_at, false);
            }
            if let Some(value) = update.license.as_deref() {
                detail.insert("license".into(), Value::String(value.into()));
                mark_operator_provenance(&mut provenance, "license", &updated_at, false);
            }
            if let Some(value) = update.display_name.as_deref() {
                detail.insert("display_name".into(), Value::String(value.into()));
                mark_operator_provenance(&mut provenance, "display_name", &updated_at, false);
            }
            if let Some(value) = update.operator_note.as_deref() {
                detail.insert("operator_note".into(), Value::String(value.into()));
                mark_operator_provenance(&mut provenance, "operator_note", &updated_at, false);
            }
            if has_detail_updates {
                let detail_json = json_object(&detail);
                let provenance_json = json_object(&provenance);
                write_canonical(connection, &model_id, existing.is_some(), &detail_json, &provenance_json)?;
            }
            if update.family.is_some()
                || update.display_name.is_some()
                || update.operator_note.is_some()
                || update.hide_benchmark_sources.is_some()
            {
                connection.execute(
                    "INSERT OR IGNORE INTO model_info_overrides (model_id) VALUES (?1)",
                    [&model_id],
                )?;
                if let Some(value) = update.family.as_deref() {
                    connection.execute(
                        "UPDATE model_info_overrides SET family=?1, updated_at=CURRENT_TIMESTAMP WHERE model_id=?2",
                        params![value, model_id],
                    )?;
                }
                if let Some(value) = update.display_name.as_deref() {
                    connection.execute(
                        "UPDATE model_info_overrides SET display_name=?1, updated_at=CURRENT_TIMESTAMP WHERE model_id=?2",
                        params![value, model_id],
                    )?;
                }
                if let Some(value) = update.operator_note.as_deref() {
                    connection.execute(
                        "UPDATE model_info_overrides SET notes=?1, updated_at=CURRENT_TIMESTAMP WHERE model_id=?2",
                        params![value, model_id],
                    )?;
                }
                if let Some(hidden) = update.hide_benchmark_sources {
                    connection.execute(
                        "UPDATE model_info_overrides SET hide_benchmark_sources=?1, updated_at=CURRENT_TIMESTAMP WHERE model_id=?2",
                        params![i64::from(hidden), model_id],
                    )?;
                }
            }
            let action = if update.hide_benchmark_sources.is_some() && !has_detail_updates {
                "model_info_benchmarks_visibility_set"
            } else {
                "model_info_facts_set"
            };
            write_audit(connection, &actor_id, action, &model_id)?;
            Ok(Ok(()))
        })
        .await??;
    Ok(())
}

/// Set whether public benchmark sources are hidden for a model.
pub async fn set_hide_benchmark_sources(
    database: &Database,
    actor_id: &str,
    model_id: &str,
    hidden: bool,
) -> Result<(), ModelInfoFactsError> {
    set_facts(
        database,
        actor_id,
        model_id,
        &ModelFactsUpdate {
            hide_benchmark_sources: Some(hidden),
            ..ModelFactsUpdate::default()
        },
    )
    .await
}

fn mark_operator_provenance(
    provenance: &mut Map<String, Value>,
    field: &str,
    updated_at: &str,
    cleared: bool,
) {
    // The operator's provenance lives under `sources`, beside the
    // provider catalog's own entry. The refresh reads it from that scope, so
    // a write that placed it anywhere else would be invisible to the merge.
    let sources = provenance
        .entry("sources")
        .or_insert_with(|| Value::Object(Map::new()));
    if !sources.is_object() {
        *sources = Value::Object(Map::new());
    }
    let sources = sources.as_object_mut().expect("sources object");
    let key = if sources.get("operator").is_none_or(Value::is_object) {
        "operator"
    } else {
        "operator_updates"
    };
    let entry = sources
        .entry(key)
        .or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    let entry = entry.as_object_mut().expect("operator provenance object");
    entry.insert("source".into(), Value::String("operator".into()));
    entry.insert("updated_at".into(), Value::String(updated_at.into()));
    let fields = entry
        .entry("fields")
        .or_insert_with(|| Value::Object(Map::new()));
    if !fields.is_object() {
        *fields = Value::Object(Map::new());
    }
    let mut field_record = Map::new();
    field_record.insert("source".into(), Value::String("operator".into()));
    field_record.insert("updated_at".into(), Value::String(updated_at.into()));
    if cleared {
        field_record.insert("cleared".into(), Value::Bool(true));
    }
    fields
        .as_object_mut()
        .expect("operator provenance fields object")
        .insert(field.into(), Value::Object(field_record));
}

fn normalize_fact(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<String>, ModelInfoFactsError> {
    value
        .map(|value| {
            let value = value.trim();
            if value.is_empty() {
                Err(ModelInfoFactsError::EmptyFact { field })
            } else {
                Ok(value.to_owned())
            }
        })
        .transpose()
}

fn validate_model_id(model_id: &str) -> Result<String, ModelInfoFactsError> {
    let model_id = model_id.trim();
    if model_id.is_empty() || model_id.chars().count() > 128 {
        Err(ModelInfoFactsError::InvalidModelId)
    } else {
        Ok(model_id.to_owned())
    }
}

fn validate_actor(actor_id: &str) -> Result<String, ModelInfoFactsError> {
    let actor_id = actor_id.trim();
    if actor_id.is_empty() {
        Err(ModelInfoFactsError::InvalidActor)
    } else {
        Ok(actor_id.to_owned())
    }
}

fn model_exists(connection: &rusqlite::Connection, model_id: &str) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM models WHERE model_id=?1)",
        [model_id],
        |row| row.get(0),
    )
}

fn read_canonical(
    connection: &rusqlite::Connection,
    model_id: &str,
) -> rusqlite::Result<Option<(String, String)>> {
    connection
        .query_row(
            "SELECT detail_json, provenance_json FROM model_info_canonical WHERE model_id=?1",
            [model_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}

fn parse_object(
    text: &str,
    field: &'static str,
) -> Result<Map<String, Value>, ModelInfoFactsError> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .ok_or(ModelInfoFactsError::InvalidStoredJson { field })
}

fn json_object(object: &Map<String, Value>) -> String {
    serde_json::to_string(&Value::Object(object.clone())).expect("a JSON object is serializable")
}

fn database_timestamp(connection: &rusqlite::Connection) -> rusqlite::Result<String> {
    connection.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |row| {
        row.get(0)
    })
}

fn write_canonical(
    connection: &rusqlite::Connection,
    model_id: &str,
    exists: bool,
    detail_json: &str,
    provenance_json: &str,
) -> rusqlite::Result<()> {
    if exists {
        connection.execute(
            "UPDATE model_info_canonical SET detail_json=?1, provenance_json=?2 WHERE model_id=?3",
            params![detail_json, provenance_json, model_id],
        )?;
    } else {
        connection.execute(
            "INSERT INTO model_info_canonical              (model_id, status, detail_json, provenance_json, conflicts_json, sparse)              VALUES (?1, 'manual_override', ?2, ?3, '{}', 0)",
            params![model_id, detail_json, provenance_json],
        )?;
    }
    Ok(())
}

fn write_audit(
    connection: &rusqlite::Connection,
    actor_id: &str,
    action: &str,
    model_id: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id)          VALUES (?1, ?2, 'model_info', ?3)",
        params![actor_id, action, model_id],
    )?;
    Ok(())
}
