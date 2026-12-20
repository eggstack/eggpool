//! Durable reload reconciliation persistence.
//!
//! The reload service owns the transaction lifecycle, pointer/task
//! coordination, and compensation decisions; this module owns the typed
//! statements that run inside the caller's transaction.
use crate::db::sql;

use crate::db::sql::{params, params_from_iter};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError, DatabaseTransaction};
use crate::reload::{AccountProjection, AuthBackoffRow, ProviderProjection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadOperation {
    LoadAuthRows,
    ValidateSnapshot,
    ApplyReload,
    RestoreReload,
}

impl ReloadOperation {
    pub const ALL: &'static [Self] = &[
        Self::LoadAuthRows,
        Self::ValidateSnapshot,
        Self::ApplyReload,
        Self::RestoreReload,
    ];
}

/// The declared atomic contract for every reload persistence operation.
pub const fn reload_operation_spec(operation: ReloadOperation) -> OperationSpec {
    match operation {
        ReloadOperation::LoadAuthRows => OperationSpec {
            name: "reload.load_auth_rows",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ReloadOperation::ValidateSnapshot => OperationSpec {
            name: "reload.validate_snapshot",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        ReloadOperation::ApplyReload => OperationSpec {
            name: "reload.apply",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "accounts.name unique",
                    "accounts/provider enabled reconciliation",
                    "account_backoffs authentication_failed reset same transaction",
                ],
            },
        },
        ReloadOperation::RestoreReload => OperationSpec {
            name: "reload.restore",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "accounts.name unique",
                    "account_backoffs authentication_failed restore same transaction",
                ],
            },
        },
    }
}

pub(crate) async fn load_auth_rows(
    database: &Database,
    ids: Vec<i64>,
) -> Result<Vec<AuthBackoffRow>, DatabaseError> {
    database.sql_call(move |connection| {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            let placeholders = (1..=ids.len())
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(", ");
            let mut statement = connection.prepare(&format!(
                "SELECT id, account_id, model_id, status_code, error_class, consecutive_failures, backoff_until, last_failure_at, updated_at FROM account_backoffs WHERE reason = 'authentication_failed' AND account_id IN ({placeholders})"
            ))?;
            statement
                .query_map(params_from_iter(ids), |row| {
                    Ok(AuthBackoffRow {
                        id: row.get(0)?,
                        account_id: row.get(1)?,
                        model_id: row.get(2)?,
                        status_code: row.get(3)?,
                        error_class: row.get(4)?,
                        consecutive_failures: row.get(5)?,
                        backoff_until: row.get(6)?,
                        last_failure_at: row.get(7)?,
                        updated_at: row.get(8)?,
                    })
                })?
                .collect()
        })
        .await
}

pub(crate) async fn accounts_snapshot(
    transaction: &DatabaseTransaction,
) -> Result<(i64, Option<i64>), DatabaseError> {
    transaction
        .call(|connection| {
            let mut statement = connection.prepare("SELECT COUNT(*), MAX(id) FROM accounts")?;
            let (count, max_id): (i64, Option<i64>) =
                statement.query_row(sql::params![], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok((count, max_id))
        })
        .await
}

pub(crate) async fn apply_reload(
    transaction: &DatabaseTransaction,
    providers: Vec<ProviderProjection>,
    accounts: Vec<AccountProjection>,
    auth_ids: Vec<i64>,
) -> Result<(), DatabaseError> {
    transaction
        .call(move |connection| {
            apply_provider_rows(connection, &providers)?;
            apply_account_rows(connection, &accounts)?;
            clear_auth_rows(connection, &auth_ids)?;
            Ok(())
        })
        .await
}

pub(crate) async fn restore_reload(
    transaction: &DatabaseTransaction,
    providers: Vec<ProviderProjection>,
    accounts: Vec<AccountProjection>,
    auth_ids: Vec<i64>,
    auth_rows: Vec<AuthBackoffRow>,
) -> Result<(), DatabaseError> {
    transaction
        .call(move |connection| {
            apply_provider_rows(connection, &providers)?;
            apply_account_rows(connection, &accounts)?;
            clear_auth_rows(connection, &auth_ids)?;
            restore_auth_rows(connection, &auth_rows)?;
            Ok(())
        })
        .await
}

fn apply_provider_rows(
    connection: &mut sql::Connection,
    providers: &[ProviderProjection],
) -> Result<(), sql::Error> {
    for provider in providers {
        connection.execute(
            "INSERT INTO providers (provider_id, base_url, protocols) VALUES (?1, ?2, ?3) ON CONFLICT(provider_id) DO UPDATE SET base_url=excluded.base_url, protocols=excluded.protocols, enabled=1",
            params![
                provider.provider_id,
                provider.base_url,
                provider.protocols_json
            ],
        )?;
    }
    if providers.is_empty() {
        connection.execute(
            "UPDATE providers SET enabled = 0 WHERE enabled = 1",
            sql::params![],
        )?;
    } else {
        let placeholders = (1..=providers.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let ids = providers
            .iter()
            .map(|provider| provider.provider_id.as_str())
            .collect::<Vec<_>>();
        connection.execute(
            &format!(
                "UPDATE providers SET enabled = 0 WHERE enabled = 1 AND provider_id NOT IN ({placeholders})"
            ),
            params_from_iter(ids),
        )?;
    }
    Ok(())
}

fn apply_account_rows(
    connection: &mut sql::Connection,
    accounts: &[AccountProjection],
) -> Result<(), sql::Error> {
    for account in accounts {
        connection.execute(
            "INSERT INTO accounts (id, name, api_key_env, enabled, weight, provider_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(name) DO UPDATE SET api_key_env=excluded.api_key_env, enabled=excluded.enabled, weight=excluded.weight, provider_id=excluded.provider_id",
            params![
                account.id,
                account.config.name,
                account.config.api_key_env,
                account.config.enabled as i64,
                account.config.weight,
                account.config.provider_id
            ],
        )?;
    }
    if accounts.is_empty() {
        connection.execute(
            "UPDATE accounts SET enabled = 0 WHERE enabled = 1",
            sql::params![],
        )?;
    } else {
        let placeholders = (1..=accounts.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(", ");
        let names = accounts
            .iter()
            .map(|account| account.config.name.as_str())
            .collect::<Vec<_>>();
        connection.execute(
            &format!(
                "UPDATE accounts SET enabled = 0 WHERE enabled = 1 AND name NOT IN ({placeholders})"
            ),
            params_from_iter(names),
        )?;
    }
    Ok(())
}

fn clear_auth_rows(
    connection: &mut sql::Connection,
    account_ids: &[i64],
) -> Result<(), sql::Error> {
    for account_id in account_ids {
        connection.execute(
            "DELETE FROM account_backoffs WHERE account_id = ?1 AND reason = 'authentication_failed'",
            [account_id],
        )?;
    }
    Ok(())
}

fn restore_auth_rows(
    connection: &mut sql::Connection,
    rows: &[AuthBackoffRow],
) -> Result<(), sql::Error> {
    for row in rows {
        connection.execute(
            "DELETE FROM account_backoffs WHERE id = ?1 OR (account_id = ?2 AND model_id IS NOT DISTINCT FROM ?3 AND reason = 'authentication_failed')",
            params![row.id, row.account_id, row.model_id],
        )?;
        connection.execute(
            "INSERT INTO account_backoffs (id, account_id, model_id, reason, status_code, error_class, consecutive_failures, backoff_until, last_failure_at, updated_at) VALUES (?1, ?2, ?3, 'authentication_failed', ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                row.id,
                row.account_id,
                row.model_id,
                row.status_code,
                row.error_class,
                row.consecutive_failures,
                row.backoff_until,
                row.last_failure_at,
                row.updated_at
            ],
        )?;
    }
    Ok(())
}
