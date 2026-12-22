//! Durable account/model snapshots needed while assembling inference state.
use crate::db::sql;

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::{Account, Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinatorEndpointOperation {
    DurableAccountsRead,
    DurableModelsRead,
}
impl CoordinatorEndpointOperation {
    pub const ALL: &'static [Self] = &[Self::DurableAccountsRead, Self::DurableModelsRead];
}
pub const fn coordinator_endpoint_operation_spec(
    operation: CoordinatorEndpointOperation,
) -> OperationSpec {
    match operation {
        CoordinatorEndpointOperation::DurableAccountsRead => OperationSpec {
            name: "coordinator_endpoints.durable_accounts_read",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        CoordinatorEndpointOperation::DurableModelsRead => OperationSpec {
            name: "coordinator_endpoints.durable_models_read",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

pub async fn durable_accounts(database: &Database) -> Result<Vec<Account>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection
                .prepare("SELECT id, name, api_key_env, enabled, weight, provider_id FROM accounts")
                .map_err(|error| sql::Error::ToSqlConversionFailure(Box::new(error)))?;
            let rows = statement
                .query_map(sql::params![], |row| {
                    Ok(Account {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        api_key_env: row.get(2)?,
                        enabled: row.get(3)?,
                        weight: row.get(4)?,
                        provider_id: row.get(5)?,
                    })
                })
                .map_err(|error| sql::Error::ToSqlConversionFailure(Box::new(error)))?;
            let mut accounts = Vec::new();
            for row in rows {
                accounts.push(
                    row.map_err(|error| sql::Error::ToSqlConversionFailure(Box::new(error)))?,
                );
            }
            Ok(accounts)
        })
        .await
}

pub async fn durable_models(
    database: &Database,
) -> Result<Vec<(String, String, String)>, DatabaseError> {
    database
        .sql_call(|connection| {
            let mut statement = connection
                .prepare(
                    "SELECT DISTINCT m.model_id, m.protocol, COALESCE(pm.provider_id, m.provider_id) FROM models m LEFT JOIN provider_model_metadata pm ON pm.model_id = m.model_id ORDER BY m.model_id, COALESCE(pm.provider_id, m.provider_id)",
                )
                .map_err(|error| sql::Error::ToSqlConversionFailure(Box::new(error)))?;
            let rows = statement
                .query_map(sql::params![], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })
                .map_err(|error| sql::Error::ToSqlConversionFailure(Box::new(error)))?;
            let mut models = Vec::new();
            for row in rows {
                models.push(
                    row.map_err(|error| sql::Error::ToSqlConversionFailure(Box::new(error)))?,
                );
            }
            Ok(models)
        })
        .await
}
