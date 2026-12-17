//! Operator-declared public model offering and its servable projection.
//!
//! This module owns a bounded ordered declaration, its catalog validation,
//! audited mutations, and the published-set projection. Publication is not
//! admission: omitting a model here never affects whether it can be called.
//!
//! Public API:
//! - read_declared returns the operator's ordered declaration.
//! - read_published returns that declaration, its ordered published
//!   intersection with caller-supplied servable ids, and disagreements.
//! - add_model, remove_model, and set_order mutate the declaration.
//! - add_all_served is a bounded, idempotent bootstrap from the current
//!   servable projection.
//! - PUBLIC_OFFERING_MODEL_LIMIT is the code-owned declaration bound.
//! - PublicOfferingError describes store and validation failures.

use std::collections::BTreeSet;

use thiserror::Error;
use tokio_rusqlite::rusqlite::{self, params};

use crate::db::{Database, DatabaseError, repositories::CatalogRepository};

/// Maximum number of model ids the operator can declare.
pub const PUBLIC_OFFERING_MODEL_LIMIT: usize = 100;

/// A failed public-model-offering read or mutation.
#[derive(Debug, Error)]
pub enum PublicOfferingError {
    /// The database could not complete the operation.
    #[error(transparent)]
    Database(#[from] DatabaseError),
    /// The model id is not present in the durable catalog.
    #[error("unknown catalog model: {0}")]
    UnknownModel(String),
    /// A write would make the offering exceed its code-owned bound.
    #[error("public offering has {attempted} models; the limit is {limit}")]
    TooManyModels { attempted: usize, limit: usize },
    /// The requested ordering repeats a model id.
    #[error("requested order repeats model id: {0}")]
    DuplicateModel(String),
    /// The requested order does not contain exactly the declared model ids.
    #[error("requested order must contain exactly the currently declared model ids")]
    OrderMismatch,
}

/// One consistent ordered read of the declaration and its public projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedOffering {
    /// Every declared id, including temporarily unservable ids, in operator order.
    pub declared_model_ids: Vec<String>,
    /// Declared ids that are currently servable, preserving operator order.
    pub published_model_ids: Vec<String>,
    /// Declared ids absent from the servable input, preserving operator order.
    pub disagreements: Vec<String>,
}

/// Read the complete ordered declaration, failing if the store is unavailable.
pub async fn read_declared(database: &Database) -> Result<Vec<String>, PublicOfferingError> {
    let model_ids = database
        .call(|connection| read_declared_on_connection(connection))
        .await?;
    ensure_within_bound(model_ids.len())?;
    Ok(model_ids)
}

/// Read the declaration and publish only its intersection with servable model ids.
///
/// Models missing from the caller-supplied servable set are retained in the
/// declaration and returned in disagreements; servable but undeclared ids
/// are not published.
pub async fn read_published(
    database: &Database,
    servable_model_ids: &[String],
) -> Result<PublishedOffering, PublicOfferingError> {
    let declared_model_ids = read_declared(database).await?;
    published_from_declared(declared_model_ids, servable_model_ids)
}

/// Project one bounded declaration onto the caller's servable set.
///
/// The bound is re-checked here, so a declaration read through the
/// connection-level arm cannot be projected beyond it. The projection is the
/// one the async entry point above performs, so a composed page read and a
/// standalone read publish the same set.
pub(crate) fn published_from_declared(
    declared_model_ids: Vec<String>,
    servable_model_ids: &[String],
) -> Result<PublishedOffering, PublicOfferingError> {
    ensure_within_bound(declared_model_ids.len())?;
    let servable: BTreeSet<&str> = servable_model_ids.iter().map(String::as_str).collect();
    let mut published_model_ids = Vec::new();
    let mut disagreements = Vec::new();
    for model_id in &declared_model_ids {
        if servable.contains(model_id.as_str()) {
            published_model_ids.push(model_id.clone());
        } else {
            disagreements.push(model_id.clone());
        }
    }
    Ok(PublishedOffering {
        declared_model_ids,
        published_model_ids,
        disagreements,
    })
}

/// Add one catalog model to the end of the declaration, auditing a change.
pub async fn add_model(
    database: &Database,
    actor_id: &str,
    model_id: &str,
) -> Result<(), PublicOfferingError> {
    let model_id = model_id.to_owned();
    validate_catalog_ids(database, std::slice::from_ref(&model_id)).await?;
    let actor_id = actor_id.to_owned();
    database
        .with_transaction(
            move |connection| -> rusqlite::Result<Result<(), PublicOfferingError>> {
                let mut ids = read_declared_on_connection(connection)?;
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
                ids.push(model_id);
                Ok(Ok(()))
            },
        )
        .await?
}

/// Remove one model id from the declaration and close the resulting position gap.
pub async fn remove_model(
    database: &Database,
    actor_id: &str,
    model_id: &str,
) -> Result<(), PublicOfferingError> {
    let model_id = model_id.to_owned();
    let actor_id = actor_id.to_owned();
    database
        .with_transaction(
            move |connection| -> rusqlite::Result<Result<(), PublicOfferingError>> {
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

/// Set the order of exactly the currently declared catalog model ids.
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
    validate_catalog_ids(database, model_ids).await?;
    let model_ids = model_ids.to_vec();
    let actor_id = actor_id.to_owned();
    database
        .with_transaction(
            move |connection| -> rusqlite::Result<Result<(), PublicOfferingError>> {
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

/// Append every currently served id, preserving input order and adding no duplicates.
///
/// Repeating the same input is idempotent. All candidate ids must still be
/// known to the durable catalog and the final declaration must fit the bound.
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
    validate_catalog_ids(database, &candidates).await?;
    let actor_id = actor_id.to_owned();
    database
        .with_transaction(
            move |connection| -> rusqlite::Result<Result<(), PublicOfferingError>> {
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

/// Read the ordered declaration on one gate connection.
///
/// The rows and their bound are the owner's own. A composed page read gets
/// the same rows inside the acquisition it already holds, and the async
/// entry points below are this same read with the acquisition around them.
pub(crate) fn read_declared_on_connection(
    connection: &rusqlite::Connection,
) -> rusqlite::Result<Vec<String>> {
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

async fn validate_catalog_ids(
    database: &Database,
    model_ids: &[String],
) -> Result<(), PublicOfferingError> {
    let catalog = CatalogRepository::new(database).list_models().await?;
    let known: BTreeSet<&str> = catalog
        .iter()
        .map(|model| model.model_id.as_str())
        .collect();
    if let Some(unknown) = model_ids
        .iter()
        .find(|model_id| !known.contains(model_id.as_str()))
    {
        return Err(PublicOfferingError::UnknownModel(unknown.clone()));
    }
    Ok(())
}

fn write_positions(
    connection: &mut rusqlite::Connection,
    model_ids: &[String],
) -> rusqlite::Result<()> {
    for (position, model_id) in model_ids.iter().enumerate() {
        connection.execute(
            "UPDATE public_model_offering SET position = ?1 WHERE model_id = ?2",
            params![position as i64, model_id],
        )?;
    }
    Ok(())
}

fn write_audit(
    connection: &mut rusqlite::Connection,
    actor_id: &str,
    action: &str,
    target_id: &str,
) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id)          VALUES (?1, ?2, 'public_model_offering', ?3)",
        params![actor_id, action, target_id],
    )?;
    Ok(())
}
