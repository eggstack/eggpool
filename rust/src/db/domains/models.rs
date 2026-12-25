//! Typed model reads; SQL and SQLite row mapping stay in this adapter.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::types::Model;
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelOperation {
    List,
    Get,
}

impl ModelOperation {
    pub const ALL: &'static [Self] = &[Self::List, Self::Get];
}

pub const fn model_operation_spec(operation: ModelOperation) -> OperationSpec {
    OperationSpec {
        name: match operation {
            ModelOperation::List => "models.list",
            ModelOperation::Get => "models.get",
        },
        kind: OperationKind::Read,
        concurrency: ConcurrencyRequirement::SnapshotRead,
    }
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
            .sql_call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT model_id, display_name, protocol, provider_id, resolution_status\n\
                 FROM models\n\
                 WHERE (CAST(?1 AS TEXT) IS NULL OR provider_id = CAST(?1 AS TEXT))\n\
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
            .sql_call(move |connection| {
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

fn model_from_row(row: &sql::Row<'_>) -> sql::Result<Model> {
    Ok(Model {
        model_id: row.get(0)?,
        display_name: row.get(1)?,
        protocol: row.get(2)?,
        provider_id: row.get(3)?,
        resolution_status: row.get(4)?,
    })
}
