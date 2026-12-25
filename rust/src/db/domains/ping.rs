//! Typed provider-ping reads and writes.
use crate::db::sql;

use std::collections::BTreeMap;

use crate::db::sql::params;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::types::Ping;
use crate::db::{Database, DatabaseError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingOperation {
    Recent,
    LatestGrouped,
    Record,
}

impl PingOperation {
    pub const ALL: &'static [Self] = &[Self::Recent, Self::LatestGrouped, Self::Record];
}

pub const fn ping_operation_spec(operation: PingOperation) -> OperationSpec {
    match operation {
        PingOperation::Recent => OperationSpec {
            name: "ping.recent",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        PingOperation::LatestGrouped => OperationSpec {
            name: "ping.latest_grouped",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        PingOperation::Record => OperationSpec {
            name: "ping.record",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &["one provider ping insert is atomic"],
            },
        },
    }
}

#[derive(Debug, Clone)]
pub struct PingRepository {
    database: Database,
}

impl PingRepository {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub async fn recent(
        &self,
        provider_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Ping>, DatabaseError> {
        let provider_id = provider_id.map(str::to_owned);
        let limit = i64::from(limit.min(1_000));
        self.database.sql_call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT provider_id, account_name, probed_at, latency_ms, status_code, error, model_count\n\
                 FROM provider_pings WHERE (CAST(?1 AS TEXT) IS NULL OR provider_id = CAST(?1 AS TEXT))\n\
                 ORDER BY probed_at DESC, id DESC LIMIT ?2",
            )?;
            statement.query_map(params![provider_id, limit], ping_from_row)?.collect()
        }).await
    }

    /// Return the latest ping per `(provider_id, account_name)` pair.
    /// One row per configured account at most, so the result stays bounded
    /// without loading ping history. Raw `error` text stays in the row and
    /// must be classified to a bounded category before display.
    pub async fn latest_grouped(&self) -> Result<BTreeMap<(String, String), Ping>, DatabaseError> {
        let rows: Vec<Ping> = self
            .database.sql_call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT provider_id, account_name, probed_at, latency_ms, status_code, error, model_count\n\
                     FROM provider_pings WHERE id IN\n\
                     (SELECT MAX(id) FROM provider_pings GROUP BY provider_id, account_name)",
                )?;
                statement.query_map(sql::params![], ping_from_row)?.collect()
            })
            .await?;
        Ok(rows
            .into_iter()
            .map(|ping| ((ping.provider_id.clone(), ping.account_name.clone()), ping))
            .collect())
    }

    pub async fn record(
        &self,
        provider_id: String,
        account_name: String,
        latency_ms: Option<i64>,
        status_code: Option<i64>,
        error: Option<String>,
        model_count: i64,
    ) -> Result<i64, DatabaseError> {
        self.database
            .sql_transaction_by_name("ping.record", move |connection| {
                connection.execute(
                    "INSERT INTO provider_pings\n\
                 (provider_id, account_name, latency_ms, status_code, error, model_count)\n\
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        provider_id,
                        account_name,
                        latency_ms,
                        status_code,
                        error,
                        model_count
                    ],
                )?;
                connection.last_insert_rowid()
            })
            .await
    }
}

fn ping_from_row(row: &sql::Row<'_>) -> sql::Result<Ping> {
    Ok(Ping {
        provider_id: row.get(0)?,
        account_name: row.get(1)?,
        probed_at: row.get(2)?,
        latency_ms: row.get(3)?,
        status_code: row.get(4)?,
        error: row.get(5)?,
        model_count: row.get(6)?,
    })
}
