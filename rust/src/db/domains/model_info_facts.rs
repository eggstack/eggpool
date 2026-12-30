//! Atomic model-info facts, visibility, and audit persistence.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelInfoFactsOperation {
    Mutate,
}

impl ModelInfoFactsOperation {
    pub const ALL: &'static [Self] = &[Self::Mutate];
}

pub const fn model_info_facts_operation_spec(operation: ModelInfoFactsOperation) -> OperationSpec {
    match operation {
        ModelInfoFactsOperation::Mutate => OperationSpec {
            name: "model_info_facts.mutate",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "catalog existence, canonical facts, visibility overrides, and audit row commit in one transaction",
                ],
            },
        },
    }
}

#[derive(Debug, Clone)]
pub struct CanonicalFactsRow {
    pub detail_json: String,
    pub provenance_json: String,
}

#[derive(Debug, Clone)]
pub struct CanonicalFactsWrite {
    pub detail_json: String,
    pub provenance_json: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModelInfoOverridesWrite {
    pub family: Option<String>,
    pub display_name: Option<String>,
    pub notes: Option<String>,
    pub hide_benchmark_sources: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ModelInfoFactsWrite {
    pub canonical: Option<CanonicalFactsWrite>,
    pub overrides: Option<ModelInfoOverridesWrite>,
    pub audit_action: String,
}

/// Read, transform, and conditionally write facts under one transaction.
/// The transform is owner-side policy and receives only typed rows and time.
pub async fn mutate<T, E, F>(
    database: &Database,
    model_id: String,
    actor_id: String,
    read_canonical: bool,
    mut transform: F,
) -> Result<Result<T, E>, DatabaseError>
where
    T: Send + 'static,
    E: Send + 'static,
    F: FnMut(
            bool,
            Option<CanonicalFactsRow>,
            String,
        ) -> Result<(T, Option<ModelInfoFactsWrite>), E>
        + Send
        + 'static,
{
    database.sql_transaction_by_name("model_info_facts.mutate",move |connection| {
            let lock = connection.row_lock_clause();
            let model_query = format!(
                "SELECT model_id FROM models WHERE model_id=?1{lock}"
            );
            let exists = connection
                .query_row(&model_query, [&model_id], |row| row.get::<_, String>(0))
                .optional()?
                .is_some();
            let canonical = if exists && read_canonical {
                read_canonical_row(connection, &model_id)?
            } else {
                None
            };
            let updated_at = if exists {
                connection.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", sql::params![], |row| {
                    row.get::<_, String>(0)
                })?
            } else {
                String::new()
            };
            match transform(exists, canonical.clone(), updated_at) {
                Err(error) => Ok(Err(error)),
                Ok((result, None)) => Ok(Ok(result)),
                Ok((result, Some(write))) => {
                    if let Some(canonical_write) = write.canonical {
                        write_canonical(
                            connection,
                            &model_id,
                            canonical.is_some(),
                            &canonical_write,
                        )?;
                    }
                    if let Some(overrides) = write.overrides {
                        write_overrides(connection, &model_id, &overrides)?;
                    }
                    connection.execute(
                        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, ?2, 'model_info', ?3)",
                        params![actor_id, write.audit_action, model_id],
                    )?;
                    Ok(Ok(result))
                }
            }
        })
        .await
}

fn read_canonical_row(
    connection: &sql::Connection,
    model_id: &str,
) -> sql::Result<Option<CanonicalFactsRow>> {
    let lock = connection.row_lock_clause();
    let query = format!(
        "SELECT detail_json, provenance_json FROM model_info_canonical WHERE model_id=?1{lock}"
    );
    connection
        .query_row(&query, [model_id], |row| {
            Ok(CanonicalFactsRow {
                detail_json: row.get(0)?,
                provenance_json: row.get(1)?,
            })
        })
        .optional()
}

fn write_canonical(
    connection: &sql::Connection,
    model_id: &str,
    exists: bool,
    write: &CanonicalFactsWrite,
) -> sql::Result<()> {
    if exists {
        connection.execute(
            "UPDATE model_info_canonical SET detail_json=?1, provenance_json=?2 WHERE model_id=?3",
            params![write.detail_json, write.provenance_json, model_id],
        )?;
    } else {
        connection.execute(
            "INSERT INTO model_info_canonical (model_id, status, detail_json, provenance_json, conflicts_json, sparse) \
             VALUES (?1, 'manual_override', ?2, ?3, '{}', 0) \
             ON CONFLICT(model_id) DO UPDATE SET \
                 status='manual_override', detail_json=excluded.detail_json, \
                 provenance_json=excluded.provenance_json",
            params![model_id, write.detail_json, write.provenance_json],
        )?;
    }
    Ok(())
}

fn write_overrides(
    connection: &sql::Connection,
    model_id: &str,
    write: &ModelInfoOverridesWrite,
) -> sql::Result<()> {
    connection.execute(
        "INSERT INTO model_info_overrides (model_id) VALUES (?1) ON CONFLICT DO NOTHING",
        [model_id],
    )?;
    if let Some(value) = write.family.as_deref() {
        connection.execute(
            "UPDATE model_info_overrides SET family=?1, updated_at=datetime('now') WHERE model_id=?2",
            params![value, model_id],
        )?;
    }
    if let Some(value) = write.display_name.as_deref() {
        connection.execute(
            "UPDATE model_info_overrides SET display_name=?1, updated_at=datetime('now') WHERE model_id=?2",
            params![value, model_id],
        )?;
    }
    if let Some(value) = write.notes.as_deref() {
        connection.execute(
            "UPDATE model_info_overrides SET notes=?1, updated_at=datetime('now') WHERE model_id=?2",
            params![value, model_id],
        )?;
    }
    if let Some(hidden) = write.hide_benchmark_sources {
        connection.execute(
            "UPDATE model_info_overrides SET hide_benchmark_sources=?1, updated_at=datetime('now') WHERE model_id=?2",
            params![i64::from(hidden), model_id],
        )?;
    }
    Ok(())
}
