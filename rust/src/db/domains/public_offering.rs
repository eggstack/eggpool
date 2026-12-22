//! Typed persistence operations for the declared public model offering.
use crate::db::sql;

use std::collections::BTreeSet;

use crate::db::sql::params;

use crate::db::Database;
use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::public_offering::{PUBLIC_OFFERING_MODEL_LIMIT, PublicOfferingError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicOfferingOperation {
    ReadDeclared,
    AddModel,
    RemoveModel,
    SetOrder,
    AddAllServed,
}

impl PublicOfferingOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadDeclared,
        Self::AddModel,
        Self::RemoveModel,
        Self::SetOrder,
        Self::AddAllServed,
    ];
}

pub const fn public_offering_operation_spec(operation: PublicOfferingOperation) -> OperationSpec {
    use PublicOfferingOperation::*;
    match operation {
        ReadDeclared => OperationSpec {
            name: "public_offering.read_declared",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AddModel | RemoveModel | SetOrder | AddAllServed => OperationSpec {
            name: match operation {
                AddModel => "public_offering.add_model",
                RemoveModel => "public_offering.remove_model",
                SetOrder => "public_offering.set_order",
                AddAllServed => "public_offering.add_all_served",
                ReadDeclared => unreachable!(),
            },
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "serialize declaration changes by locking public_site_state.singleton",
                    "position updates, declaration rows, and audit row commit atomically",
                    "public_model_offering.model_id primary key remains unique",
                ],
            },
        },
    }
}

pub async fn read_declared(database: &Database) -> Result<Vec<String>, PublicOfferingError> {
    let model_ids = database
        .sql_call(|connection| read_declared_on_connection(connection))
        .await?;
    ensure_within_bound(model_ids.len())?;
    Ok(model_ids)
}

pub async fn add_model(
    database: &Database,
    actor_id: &str,
    model_id: &str,
) -> Result<(), PublicOfferingError> {
    let actor_id = actor_id.to_owned();
    let model_id = model_id.to_owned();
    database
        .sql_transaction_by_name(
            "public_offering.add_model",
            move |connection| -> sql::Result<Result<(), PublicOfferingError>> {
                lock_offering_state(connection)?;
                let ids = read_declared_on_connection(connection)?;
                if ids.len() > PUBLIC_OFFERING_MODEL_LIMIT {
                    return Ok(Err(PublicOfferingError::TooManyModels {
                        attempted: ids.len(),
                        limit: PUBLIC_OFFERING_MODEL_LIMIT,
                    }));
                }
                if ids.contains(&model_id) {
                    return Ok(Ok(()));
                }
                if ids.len() >= PUBLIC_OFFERING_MODEL_LIMIT {
                    return Ok(Err(PublicOfferingError::TooManyModels {
                        attempted: ids.len() + 1,
                        limit: PUBLIC_OFFERING_MODEL_LIMIT,
                    }));
                }
                connection.execute(
                    "INSERT INTO public_model_offering(model_id, position) VALUES (?1, ?2)",
                    params![model_id, ids.len() as i64],
                )?;
                write_audit(
                    connection,
                    &actor_id,
                    "public_model_offering_add",
                    &model_id,
                )?;
                Ok(Ok(()))
            },
        )
        .await?
}

pub async fn remove_model(
    database: &Database,
    actor_id: &str,
    model_id: &str,
) -> Result<(), PublicOfferingError> {
    let actor_id = actor_id.to_owned();
    let model_id = model_id.to_owned();
    database
        .sql_transaction_by_name(
            "public_offering.remove_model",
            move |connection| -> sql::Result<Result<(), PublicOfferingError>> {
                lock_offering_state(connection)?;
                let mut ids = read_declared_on_connection(connection)?;
                if ids.len() > PUBLIC_OFFERING_MODEL_LIMIT {
                    return Ok(Err(PublicOfferingError::TooManyModels {
                        attempted: ids.len(),
                        limit: PUBLIC_OFFERING_MODEL_LIMIT,
                    }));
                }
                let Some(index) = ids.iter().position(|id| id == &model_id) else {
                    return Ok(Ok(()));
                };
                connection.execute(
                    "DELETE FROM public_model_offering WHERE model_id = ?1",
                    [&model_id],
                )?;
                ids.remove(index);
                write_positions(connection, &ids)?;
                write_audit(
                    connection,
                    &actor_id,
                    "public_model_offering_remove",
                    &model_id,
                )?;
                Ok(Ok(()))
            },
        )
        .await?
}

pub async fn set_order(
    database: &Database,
    actor_id: &str,
    model_ids: &[String],
) -> Result<(), PublicOfferingError> {
    ensure_within_bound(model_ids.len())?;
    let mut seen = BTreeSet::new();
    for model_id in model_ids {
        if !seen.insert(model_id.as_str()) {
            return Err(PublicOfferingError::DuplicateModel(model_id.clone()));
        }
    }
    let actor_id = actor_id.to_owned();
    let model_ids = model_ids.to_vec();
    database
        .sql_transaction_by_name(
            "public_offering.set_order",
            move |connection| -> sql::Result<Result<(), PublicOfferingError>> {
                lock_offering_state(connection)?;
                let current_ids = read_declared_on_connection(connection)?;
                if current_ids.len() > PUBLIC_OFFERING_MODEL_LIMIT {
                    return Ok(Err(PublicOfferingError::TooManyModels {
                        attempted: current_ids.len(),
                        limit: PUBLIC_OFFERING_MODEL_LIMIT,
                    }));
                }
                let current: BTreeSet<&str> = current_ids.iter().map(String::as_str).collect();
                let requested: BTreeSet<&str> = model_ids.iter().map(String::as_str).collect();
                if current != requested {
                    return Ok(Err(PublicOfferingError::OrderMismatch));
                }
                write_positions(connection, &model_ids)?;
                write_audit(
                    connection,
                    &actor_id,
                    "public_model_offering_reorder",
                    "declaration",
                )?;
                Ok(Ok(()))
            },
        )
        .await?
}

pub async fn add_all_served(
    database: &Database,
    actor_id: &str,
    servable_model_ids: &[String],
) -> Result<(), PublicOfferingError> {
    let mut seen = BTreeSet::new();
    let candidates = servable_model_ids
        .iter()
        .filter(|model_id| seen.insert(model_id.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    let actor_id = actor_id.to_owned();
    database
        .sql_transaction_by_name(
            "public_offering.add_all_served",
            move |connection| -> sql::Result<Result<(), PublicOfferingError>> {
                lock_offering_state(connection)?;
                let mut declared = read_declared_on_connection(connection)?;
                if declared.len() > PUBLIC_OFFERING_MODEL_LIMIT {
                    return Ok(Err(PublicOfferingError::TooManyModels {
                        attempted: declared.len(),
                        limit: PUBLIC_OFFERING_MODEL_LIMIT,
                    }));
                }
                let existing: BTreeSet<String> = declared.iter().cloned().collect();
                let additions = candidates
                    .iter()
                    .filter(|model_id| !existing.contains(model_id.as_str()))
                    .collect::<Vec<_>>();
                let attempted = declared.len() + additions.len();
                if attempted > PUBLIC_OFFERING_MODEL_LIMIT {
                    return Ok(Err(PublicOfferingError::TooManyModels {
                        attempted,
                        limit: PUBLIC_OFFERING_MODEL_LIMIT,
                    }));
                }
                if additions.is_empty() {
                    return Ok(Ok(()));
                }
                for model_id in additions {
                    let position = declared.len() as i64;
                    connection.execute(
                        "INSERT INTO public_model_offering(model_id, position) VALUES (?1, ?2)",
                        params![model_id, position],
                    )?;
                    declared.push(model_id.clone());
                }
                write_audit(
                    connection,
                    &actor_id,
                    "public_model_offering_bootstrap",
                    "all_served",
                )?;
                Ok(Ok(()))
            },
        )
        .await?
}

fn lock_offering_state(connection: &sql::Connection<'_>) -> sql::Result<()> {
    let query = format!(
        "SELECT singleton FROM public_site_state WHERE singleton = 1{}",
        connection.row_lock_clause()
    );
    connection.query_row(&query, sql::params![], |row| row.get::<_, i64>(0))?;
    Ok(())
}

pub(crate) fn read_declared_on_connection(
    connection: &sql::Connection,
) -> sql::Result<Vec<String>> {
    let read_limit = (PUBLIC_OFFERING_MODEL_LIMIT + 1) as i64;
    let mut statement = connection.prepare(
        "SELECT model_id FROM public_model_offering ORDER BY position, model_id LIMIT ?1",
    )?;
    statement
        .query_map([read_limit], |row| row.get(0))?
        .collect()
}

fn ensure_within_bound(count: usize) -> Result<(), PublicOfferingError> {
    if count > PUBLIC_OFFERING_MODEL_LIMIT {
        return Err(PublicOfferingError::TooManyModels {
            attempted: count,
            limit: PUBLIC_OFFERING_MODEL_LIMIT,
        });
    }
    Ok(())
}

fn write_positions(connection: &mut sql::Connection, model_ids: &[String]) -> sql::Result<()> {
    for (position, model_id) in model_ids.iter().enumerate() {
        connection.execute(
            "UPDATE public_model_offering SET position = ?1 WHERE model_id = ?2",
            params![position as i64, model_id],
        )?;
    }
    Ok(())
}

fn write_audit(
    connection: &sql::Connection,
    actor_id: &str,
    action: &str,
    target_id: &str,
) -> sql::Result<()> {
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) VALUES (?1, ?2, 'public_model_offering', ?3)",
        params![actor_id, action, target_id],
    )?;
    Ok(())
}
