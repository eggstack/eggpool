use crate::db::{Account, AccountConfig, AccountRepository, Database, DatabaseError};

use super::{
    AccountOperation, AccountOperations, BackendKind, BoxFuture, Persistence,
    PersistenceCapabilities, PersistenceError, UtcTimestamp,
};

/// SQLite implementation of the shared persistence contract.
///
/// It wraps the existing `Database` and its single connection/gate/worker. No
/// second connection, pool, or transaction path is introduced here.
#[derive(Debug, Clone)]
pub struct SqlitePersistence {
    database: Database,
    accounts: SqliteAccountOperations,
}

impl SqlitePersistence {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
            accounts: SqliteAccountOperations::new(database),
        }
    }
}

impl Persistence for SqlitePersistence {
    fn backend(&self) -> BackendKind {
        BackendKind::Sqlite
    }

    fn capabilities(&self) -> PersistenceCapabilities {
        PersistenceCapabilities::sqlite()
    }

    fn account_operations(&self) -> &dyn AccountOperations {
        &self.accounts
    }

    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>> {
        Box::pin(async move {
            let seconds = self
                .database
                .call(|connection| {
                    connection.query_row("SELECT unixepoch('now')", [], |row| row.get::<_, i64>(0))
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            Ok(UtcTimestamp::from_unix_seconds(seconds))
        })
    }
}

#[derive(Debug, Clone)]
pub struct SqliteAccountOperations {
    repository: AccountRepository,
}

impl SqliteAccountOperations {
    fn new(database: &Database) -> Self {
        Self {
            repository: AccountRepository::new(database),
        }
    }
}

impl AccountOperations for SqliteAccountOperations {
    fn spec(&self, operation: AccountOperation) -> super::OperationSpec {
        super::operation::account_operation_spec(operation)
    }

    fn get_by_name<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Account>, PersistenceError>> {
        Box::pin(async move {
            self.repository
                .get_by_name(name)
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn list_enabled<'a>(&'a self) -> BoxFuture<'a, Result<Vec<Account>, PersistenceError>> {
        Box::pin(async move {
            self.repository
                .list_enabled()
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn list_all<'a>(&'a self) -> BoxFuture<'a, Result<Vec<Account>, PersistenceError>> {
        Box::pin(async move {
            self.repository
                .list_all()
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn sync_from_config<'a>(
        &'a self,
        accounts: Vec<AccountConfig>,
    ) -> BoxFuture<'a, Result<Vec<(String, i64)>, PersistenceError>> {
        Box::pin(async move {
            self.repository
                .sync_from_config(accounts)
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }
}

impl From<DatabaseError> for PersistenceError {
    fn from(error: DatabaseError) -> Self {
        Self::from_database_error(error)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::{Database, DatabaseConfig, MigrationRunner};

    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn sqlite_adapter_serves_typed_accounts_and_rolls_back_failed_transactions() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("in-memory database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("migrations apply");
        let persistence = SqlitePersistence::new(&database);
        assert_eq!(persistence.backend(), BackendKind::Sqlite);
        assert_eq!(
            persistence.capabilities(),
            PersistenceCapabilities::sqlite()
        );
        assert!(
            persistence
                .database_now()
                .await
                .expect("database clock")
                .unix_seconds()
                > 0
        );

        let accounts = persistence.account_operations();
        let synced = accounts
            .sync_from_config(vec![AccountConfig::new(
                "contract-unit",
                "CONTRACT_UNIT_KEY",
            )])
            .await
            .expect("account sync succeeds");
        assert_eq!(synced.len(), 1);
        assert!(synced[0].1 > 0);
        let account = accounts
            .get_by_name("contract-unit")
            .await
            .expect("account read succeeds")
            .expect("account exists");
        assert_eq!(account.api_key_env, "CONTRACT_UNIT_KEY");
        assert_eq!(
            accounts.list_enabled().await.expect("enabled list").len(),
            1
        );

        database
            .call(|connection| {
                connection
                    .execute_batch("CREATE TEMP TABLE contract_tx_probe (id INTEGER PRIMARY KEY)")
            })
            .await
            .expect("probe table creates");
        let failed = database
            .with_transaction(|connection| {
                connection.execute("INSERT INTO contract_tx_probe (id) VALUES (1)", [])?;
                connection.query_row(
                    "SELECT id FROM contract_missing_rollback_table",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                Ok(())
            })
            .await;
        assert!(failed.is_err());
        let count = database
            .call(|connection| {
                connection.query_row("SELECT COUNT(*) FROM contract_tx_probe", [], |row| {
                    row.get::<_, i64>(0)
                })
            })
            .await
            .expect("rollback probe count");
        assert_eq!(count, 0);
    }
}
