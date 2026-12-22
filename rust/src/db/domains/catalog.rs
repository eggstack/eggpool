//! Typed catalog reads; SQL and SQLite row mapping stay in this adapter.
use crate::db::sql;

use std::collections::{BTreeMap, BTreeSet};

use crate::db::sql::params;
use serde_json::Value;

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::types::{
    AccountModelSupport, CatalogModel, CatalogPersistenceBatch, CatalogRefreshState,
    ProviderModelMetadata,
};
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogOperation {
    ListModels,
    ListProviderModels,
    ListAccountModelSupport,
    ListRefreshState,
    ApplyPersistenceBatch,
    SeedStaticPersistence,
}

impl CatalogOperation {
    pub const ALL: &'static [Self] = &[
        Self::ListModels,
        Self::ListProviderModels,
        Self::ListAccountModelSupport,
        Self::ListRefreshState,
        Self::ApplyPersistenceBatch,
        Self::SeedStaticPersistence,
    ];
}

pub const fn catalog_operation_spec(operation: CatalogOperation) -> OperationSpec {
    match operation {
        CatalogOperation::ListModels => OperationSpec {
            name: "catalog.list_models",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CatalogOperation::ListProviderModels => OperationSpec {
            name: "catalog.list_provider_models",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CatalogOperation::ListAccountModelSupport => OperationSpec {
            name: "catalog.list_account_model_support",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CatalogOperation::ListRefreshState => OperationSpec {
            name: "catalog.list_refresh_state",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CatalogOperation::ApplyPersistenceBatch => OperationSpec {
            name: "catalog.apply_persistence_batch",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: crate::db::contract::LockingRequirement::SerializedTransaction,
                constraints: &[
                    "PostgreSQL catalog refreshes serialize on the models table",
                    "comparison snapshots are reread and row-locked in the write transaction",
                    "catalog refresh batch is one atomic transaction",
                ],
            },
        },
        CatalogOperation::SeedStaticPersistence => OperationSpec {
            name: "catalog.seed_static_persistence",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: crate::db::contract::LockingRequirement::UniqueConstraint,
                constraints: &[
                    "static model and provider metadata seeds use their declared unique keys with DO NOTHING",
                ],
            },
        },
    }
}

pub async fn read_models(database: &Database) -> Result<Vec<CatalogModel>, DatabaseError> {
    database
        .sql_call(|connection| read_models_on_connection(connection))
        .await
}

/// Read catalog rows inside a larger one-acquisition read operation.
pub(crate) fn read_models_on_connection(
    connection: &sql::Connection<'_>,
) -> sql::Result<Vec<CatalogModel>> {
    let mut statement = connection.prepare(
        "SELECT model_id, display_name, protocol, capabilities, source_metadata, protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status, provider_id FROM models ORDER BY model_id",
    )?;
    statement
        .query_map(sql::params![], catalog_model_from_row)?
        .collect()
}

fn catalog_model_from_row(row: &sql::Row<'_>) -> sql::Result<CatalogModel> {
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
        self.database.sql_call(|connection| {
            let mut statement = connection.prepare(
                    "SELECT model_id, provider_id, display_name, protocol, capabilities, source_metadata,\n\
                        protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status\n\
                 FROM provider_model_metadata ORDER BY model_id, provider_id",
            )?;
            statement.query_map(sql::params![], provider_model_from_row)?.collect()
        }).await
    }

    pub async fn list_account_model_support(
        &self,
    ) -> Result<Vec<AccountModelSupport>, DatabaseError> {
        self.database
            .sql_call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT account_id, model_id, enabled FROM account_models\n\
                 ORDER BY account_id, model_id",
                )?;
                statement
                    .query_map(sql::params![], account_model_support_from_row)?
                    .collect()
            })
            .await
    }

    pub async fn list_refresh_state(&self) -> Result<Vec<CatalogRefreshState>, DatabaseError> {
        self.database.sql_call(|connection| {
            let mut statement = connection.prepare(
                "SELECT account_id, provider_id, CAST(last_successful_refresh_at AS TEXT), last_outcome, model_count\n\
                 FROM catalog_refresh_state ORDER BY account_id",
            )?;
            statement.query_map(sql::params![], refresh_state_from_row)?.collect()
        }).await
    }

    /// Apply one catalog refresh's semantic state in a single schema-54
    /// transaction. The snapshot parameters are retained for the repository
    /// API, but comparison uses freshly read, locked rows from this transaction
    /// so PostgreSQL sessions cannot act on a stale preflight snapshot.
    pub async fn apply_persistence_batch(
        &self,
        _existing_models: Vec<CatalogModel>,
        _existing_provider_models: Vec<ProviderModelMetadata>,
        _existing_support: Vec<AccountModelSupport>,
        batch: CatalogPersistenceBatch,
    ) -> Result<(), DatabaseError> {
        self.database.sql_transaction_by_name("catalog.apply_persistence_batch",move |connection| {
            // A row lock cannot serialize an empty catalog. The PostgreSQL
            // table lock is transaction-scoped; SQLite retains its existing
            // single-writer transaction behavior.
            let row_lock = connection.row_lock_clause();
            if !row_lock.is_empty() {
                connection.execute_batch(
                    "LOCK TABLE models IN SHARE ROW EXCLUSIVE MODE",
                )?;
            }
            let models_sql = format!(
                "SELECT model_id, display_name, protocol, capabilities, source_metadata, protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status, provider_id FROM models ORDER BY model_id{row_lock}"
            );
            let existing_models = {
                let mut statement = connection.prepare(&models_sql)?;
                statement
                    .query_map(sql::params![], catalog_model_from_row)?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let provider_models_sql = format!(
                "SELECT model_id, provider_id, display_name, protocol, capabilities, source_metadata, protocol_source, CAST(first_seen_at AS TEXT), CAST(last_seen_at AS TEXT), resolution_status FROM provider_model_metadata ORDER BY model_id, provider_id{row_lock}"
            );
            let existing_provider_models = {
                let mut statement = connection.prepare(&provider_models_sql)?;
                statement
                    .query_map(sql::params![], provider_model_from_row)?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let support_sql = format!(
                "SELECT account_id, model_id, enabled FROM account_models ORDER BY account_id, model_id{row_lock}"
            );
            let existing_support = {
                let mut statement = connection.prepare(&support_sql)?;
                statement
                    .query_map(sql::params![], account_model_support_from_row)?
                    .collect::<Result<Vec<_>, _>>()?
            };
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
                    "INSERT INTO models (model_id, display_name, protocol, resolution_status, provider_id) VALUES ('__deprecated__', 'Deprecated models', 'openai', 'resolved', 'opencode-go') ON CONFLICT DO NOTHING",
                    sql::params![],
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

    /// Insert configured static models additively. A multi-instance
    /// generation builds its catalog in memory without a refresh, so this
    /// seed supplies the durable `models` row a request insert references.
    /// Existing rows are never updated, withdrawn, or deleted: a static seed
    /// is not an authoritative refresh and must not rewrite another node's
    /// persisted catalog or the refresh state.
    pub async fn seed_static_persistence(
        &self,
        batch: CatalogPersistenceBatch,
    ) -> Result<(), DatabaseError> {
        self.database
            .sql_transaction_by_name("catalog.seed_static_persistence",move |connection| {
                for row in &batch.models {
                    let capabilities = canonical_json(&row.capabilities);
                    let source_metadata = canonical_json(&row.source_metadata);
                    connection.execute(
                        "INSERT INTO models (model_id, display_name, protocol, capabilities, source_metadata, first_seen_at, last_seen_at, protocol_source, resolution_status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'resolved') ON CONFLICT(model_id) DO NOTHING",
                        params![row.model_id, row.display_name, row.protocol, capabilities, source_metadata, timestamp(row.first_seen_at), timestamp(row.last_seen_at), row.protocol_source.as_deref().filter(|value| *value != "unresolved")],
                    )?;
                }
                for row in &batch.provider_models {
                    let capabilities = canonical_json(&row.capabilities);
                    let source_metadata = canonical_json(&row.source_metadata);
                    connection.execute(
                        "INSERT INTO provider_model_metadata (model_id, provider_id, display_name, protocol, capabilities, source_metadata, protocol_source, first_seen_at, last_seen_at, resolution_status) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) ON CONFLICT(model_id, provider_id) DO NOTHING",
                        params![row.model_id, row.provider_id, row.display_name, row.protocol, capabilities, source_metadata, row.protocol_source, timestamp(row.first_seen_at), timestamp(row.last_seen_at), row.resolution_status],
                    )?;
                }
                for (account_id, model_id) in &batch.support {
                    connection.execute(
                        "INSERT INTO account_models (account_id, model_id, enabled) VALUES (?1, ?2, 1) ON CONFLICT(account_id, model_id) DO UPDATE SET enabled = 1",
                        params![account_id, model_id],
                    )?;
                }
                Ok(())
            })
            .await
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

fn provider_model_from_row(row: &sql::Row<'_>) -> sql::Result<ProviderModelMetadata> {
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

fn account_model_support_from_row(row: &sql::Row<'_>) -> sql::Result<AccountModelSupport> {
    Ok(AccountModelSupport {
        account_id: row.get(0)?,
        model_id: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
    })
}

fn refresh_state_from_row(row: &sql::Row<'_>) -> sql::Result<CatalogRefreshState> {
    Ok(CatalogRefreshState {
        account_id: row.get(0)?,
        provider_id: row.get(1)?,
        last_successful_refresh_at: row.get(2)?,
        last_outcome: row.get(3)?,
        model_count: row.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::{read_models, read_models_on_connection};
    use crate::db::sql;
    use crate::db::{CatalogModel, CatalogRepository, Database, DatabaseConfig, MigrationRunner};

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
            .sql_call(|connection| {
                for model_id in ["zeta-model", "alpha-model"] {
                    connection.execute(
                        "INSERT INTO models(model_id, display_name, protocol, capabilities, \
                         source_metadata, first_seen_at, last_seen_at) \
                         VALUES (?1, ?2, 'openai', '{\"context\":8}', '{}', 1700, 1800)",
                        sql::params![model_id, format!("{model_id} display")],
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
            .sql_call(|connection| read_models_on_connection(connection))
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
