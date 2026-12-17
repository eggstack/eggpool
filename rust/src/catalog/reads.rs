//! Connection-level catalog reads for composed page reads.
//!
//! `CatalogRepository` owns the catalog's async read plane. This module is its
//! connection-level arm: a page handler that already holds the one gate
//! acquisition reads the same durable rows inside it rather than taking a
//! second acquisition for them.
//!
//! The statement and the row mapping are the repository's own, and the drift
//! test below reads both and fails when the two disagree.

use tokio_rusqlite::rusqlite;

use crate::db::repositories::CatalogModel;

/// Read the durable global catalog rows on one gate connection.
pub(crate) fn read_catalog_models(
    connection: &rusqlite::Connection,
) -> rusqlite::Result<Vec<CatalogModel>> {
    let mut statement = connection.prepare(
        "SELECT model_id, display_name, protocol, capabilities, source_metadata,\n\
                protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status, provider_id\n\
         FROM models ORDER BY model_id",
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
    use super::read_catalog_models;
    use crate::db::{Database, DatabaseConfig, MigrationRunner, repositories::CatalogRepository};
    use tokio_rusqlite::rusqlite;

    #[tokio::test(flavor = "current_thread")]
    async fn the_connection_read_matches_the_repository_read() {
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
        let connection = database
            .call(|connection| read_catalog_models(connection))
            .await
            .expect("the connection reads");

        assert_eq!(
            connection, repository,
            "the connection-level arm must read exactly what the repository reads"
        );
        // Migration 0023 seeds the shared `__deprecated__` placeholder row,
        // so the catalog holds it ahead of the two test rows.
        assert_eq!(
            connection
                .iter()
                .map(|model| model.model_id.as_str())
                .collect::<Vec<_>>(),
            ["__deprecated__", "alpha-model", "zeta-model"]
        );
        let _ = database.close().await;
    }
}
