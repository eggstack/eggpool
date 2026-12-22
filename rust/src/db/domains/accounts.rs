//! Durable account-registry persistence.
//!
//! Account identity types remain in the shared repository module; this module
//! owns the account statements used by the account registry and reload.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params, params_from_iter};

use crate::db::{Account, AccountConfig, Database, DatabaseError};

#[derive(Debug, Clone)]
pub struct AccountRepository {
    database: Database,
}

impl AccountRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn get_by_name(&self, name: &str) -> Result<Option<Account>, DatabaseError> {
        let name = name.to_owned();
        self.database
            .sql_call(move |connection| {
                connection
                    .query_row(
                        "SELECT id, name, api_key_env, enabled, weight, provider_id\n\
                 FROM accounts WHERE name = ?1",
                        [name],
                        account_from_row,
                    )
                    .optional()
            })
            .await
    }

    pub async fn list_enabled(&self) -> Result<Vec<Account>, DatabaseError> {
        self.database
            .sql_call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT id, name, api_key_env, enabled, weight, provider_id\n\
                 FROM accounts WHERE enabled = 1 ORDER BY id",
                )?;
                statement
                    .query_map(sql::params![], account_from_row)?
                    .collect()
            })
            .await
    }

    /// Return every durable account in stable id order, including disabled rows.
    pub async fn list_all(&self) -> Result<Vec<Account>, DatabaseError> {
        self.database
            .sql_call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT id, name, api_key_env, enabled, weight, provider_id\n\
                     FROM accounts ORDER BY id",
                )?;
                statement
                    .query_map(sql::params![], account_from_row)?
                    .collect()
            })
            .await
    }

    pub async fn sync_from_config(
        &self,
        accounts: Vec<AccountConfig>,
    ) -> Result<Vec<(String, i64)>, DatabaseError> {
        self.database.sql_transaction_by_name("accounts.sync_from_config",move |connection| {
            // Account sync reconciles the whole table. Serialize even when it
            // is empty, where a row-level lock cannot provide an anchor.
            if !connection.row_lock_clause().is_empty() {
                connection.execute_batch(
                    "LOCK TABLE accounts IN SHARE ROW EXCLUSIVE MODE",
                )?;
            }
            for account in &accounts {
                connection.execute(
                    "INSERT INTO accounts (name, api_key_env, enabled, weight, provider_id)\n\
                     VALUES (?1, ?2, ?3, ?4, ?5)\n\
                     ON CONFLICT(name) DO UPDATE SET api_key_env = excluded.api_key_env,\n\
                       enabled = excluded.enabled, weight = excluded.weight,\n\
                       provider_id = excluded.provider_id",
                    params![
                        account.name,
                        account.api_key_env,
                        account.enabled as i64,
                        account.weight,
                        account.provider_id,
                    ],
                )?;
            }
            if accounts.is_empty() {
                connection.execute("UPDATE accounts SET enabled = 0 WHERE enabled = 1", sql::params![])?;
            } else {
                let placeholders = (1..=accounts.len())
                    .map(|index| format!("?{index}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let names = accounts
                    .iter()
                    .map(|account| account.name.as_str())
                    .collect::<Vec<_>>();
                connection.execute(
                    &format!("UPDATE accounts SET enabled = 0 WHERE enabled = 1 AND name NOT IN ({placeholders})"),
                    params_from_iter(names),
                )?;
            }
            let ids: Vec<i64> = accounts
                .iter()
                .map(|account| {
                    connection.query_row(
                        "SELECT id FROM accounts WHERE name = ?1",
                        [&account.name],
                        |row| row.get(0),
                    )
                })
                .collect::<Result<_, _>>()?;
            Ok(accounts
                .iter()
                .zip(ids)
                .map(|(account, id)| (account.name.clone(), id))
                .collect())
        })
        .await
    }
}

fn account_from_row(row: &sql::Row<'_>) -> sql::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        name: row.get(1)?,
        api_key_env: row.get(2)?,
        enabled: row.get::<_, i64>(3)? != 0,
        weight: row.get(4)?,
        provider_id: row.get(5)?,
    })
}
