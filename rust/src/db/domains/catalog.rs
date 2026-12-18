//! Typed catalog reads; SQL and SQLite row mapping stay in this adapter.

use tokio_rusqlite::rusqlite::{self, Connection};

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::{CatalogModel, Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogOperation {
    ListModels,
}

impl CatalogOperation {
    pub const ALL: &'static [Self] = &[Self::ListModels];
}

pub const fn catalog_operation_spec(operation: CatalogOperation) -> OperationSpec {
    match operation {
        CatalogOperation::ListModels => OperationSpec {
            name: "catalog.list_models",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

pub async fn read_models(database: &Database) -> Result<Vec<CatalogModel>, DatabaseError> {
    database
        .call(|connection| read_models_on_connection(connection))
        .await
}

/// Read catalog rows inside a larger one-acquisition read operation.
pub(crate) fn read_models_on_connection(
    connection: &Connection,
) -> rusqlite::Result<Vec<CatalogModel>> {
    let mut statement = connection.prepare(
        "SELECT model_id, display_name, protocol, capabilities, source_metadata, protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status, provider_id FROM models ORDER BY model_id",
    )?;
    statement.query_map([], catalog_model_from_row)?.collect()
}

fn catalog_model_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CatalogModel> {
    Ok(CatalogModel {
        model_id: row.get(0)?,
        display_name: row.get(1)?,
        protocol: row.get(2)?,
        capabilities: row.get(3)?,
        source_metadata: row.get(4)?,
        protocol_source: row.get(5)?,
        first_seen_at: row.get(6)?,
        last_seen_at: row.get(7)?,
        resolution_status: row.get(8)?,
        provider_id: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::{read_models, read_models_on_connection};
    use crate::db::{CatalogModel, CatalogRepository, Database, DatabaseConfig, MigrationRunner};
    use tokio_rusqlite::rusqlite;

    #[tokio::test(flavor = "current_thread")]
    async fn connection_read_matches_the_catalog_repository_read() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("catalog-reads.sqlite3")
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
        database
            .call(|connection| {
                for model_id in ["zeta-model", "alpha-model"] {
                    connection.execute(
                        "INSERT INTO models(model_id, display_name, protocol, capabilities, \
                         source_metadata, first_seen_at, last_seen_at) \
                         VALUES (?1, ?2, 'openai', '{\"context\":8}', '{}', 1700, 1800)",
                        rusqlite::params![model_id, format!("{model_id} display")],
                    )?;
                }
                Ok(())
            })
            .await
            .expect("the catalog rows insert");

        let repository = CatalogRepository::new(&database)
            .list_models()
            .await
            .expect("the repository reads");
        let direct = read_models(&database).await.expect("the domain reads");
        let composed = database
            .call(|connection| read_models_on_connection(connection))
            .await
            .expect("the connection reads");

        assert_eq!(direct, repository);
        assert_eq!(composed, repository);
        assert_eq!(
            composed
                .iter()
                .map(|model: &CatalogModel| model.model_id.as_str())
                .collect::<Vec<_>>(),
            ["__deprecated__", "alpha-model", "zeta-model"]
        );
        let _ = database.close().await;
    }
}
