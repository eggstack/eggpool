//! Typed public-statistics read operations and bounded benchmark inputs.
use crate::db::sql;

use std::collections::{BTreeMap, BTreeSet};

use crate::db::sql::params_from_iter;

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::{Database, DatabaseError, UsageRollupRepository};
use crate::public_stats::{
    PUBLIC_BENCHMARK_MODEL_LIMIT, PublicPeriod, PublicPeriodStats, PublicStats,
};

const PUBLIC_BENCHMARK_OVERRIDE_SQL: &str =
    "SELECT model_id FROM model_info_overrides WHERE hide_benchmark_sources <> 0 AND model_id IN";
const PUBLIC_BENCHMARK_METADATA_SQL: &str =
    "SELECT model_id, detail_json FROM model_info_canonical WHERE model_id IN";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicStatsOperation {
    ReadAggregate,
    ReadPeriod,
    ReadBenchmarkInputs,
}

impl PublicStatsOperation {
    pub const ALL: &'static [Self] = &[
        Self::ReadAggregate,
        Self::ReadPeriod,
        Self::ReadBenchmarkInputs,
    ];
}

pub const fn public_stats_operation_spec(operation: PublicStatsOperation) -> OperationSpec {
    match operation {
        PublicStatsOperation::ReadAggregate => OperationSpec {
            name: "public_stats.read_aggregate",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        PublicStatsOperation::ReadPeriod => OperationSpec {
            name: "public_stats.read_period",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        PublicStatsOperation::ReadBenchmarkInputs => OperationSpec {
            name: "public_stats.read_benchmark_inputs",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

#[derive(Debug, Clone, Default)]
pub struct PublicBenchmarkRows {
    pub stored_hidden: BTreeSet<String>,
    pub metadata_rows: Vec<(String, String)>,
}

pub async fn read_aggregate(database: &Database) -> Result<PublicStats, DatabaseError> {
    UsageRollupRepository::new(database).public_stats().await
}

pub async fn read_period(
    database: &Database,
    period: PublicPeriod,
    model_authors: &BTreeMap<String, String>,
) -> Result<PublicPeriodStats, DatabaseError> {
    UsageRollupRepository::new(database)
        .public_stats_for_period(period, model_authors)
        .await
}

pub async fn read_benchmark_inputs(
    database: &Database,
    model_ids: &[String],
    configured_hidden: &BTreeSet<String>,
) -> Result<Option<PublicBenchmarkRows>, DatabaseError> {
    let model_ids = model_ids.to_vec();
    let configured_hidden = configured_hidden.clone();
    database
        .sql_call(move |connection| {
            Ok(read_benchmark_inputs_on_connection(
                connection,
                &model_ids,
                &configured_hidden,
            ))
        })
        .await
}

pub(crate) fn read_benchmark_inputs_on_connection(
    connection: &sql::Connection,
    model_ids: &[String],
    configured_hidden: &BTreeSet<String>,
) -> Option<PublicBenchmarkRows> {
    let mut result = PublicBenchmarkRows::default();
    if model_ids.is_empty() || model_ids.len() > PUBLIC_BENCHMARK_MODEL_LIMIT {
        return Some(result);
    }
    let override_sql = model_id_query(PUBLIC_BENCHMARK_OVERRIDE_SQL, model_ids.len());
    let stored_hidden = (|| -> sql::Result<BTreeSet<String>> {
        let mut statement = connection.prepare(&override_sql)?;
        let rows = statement.query_map(params_from_iter(model_ids.iter()), |row| {
            row.get::<_, String>(0)
        })?;
        rows.collect::<Result<BTreeSet<_>, _>>()
    })()
    .ok()?;
    result.stored_hidden = stored_hidden;
    let readable_ids = model_ids
        .iter()
        .filter(|model_id| {
            !configured_hidden.contains(*model_id) && !result.stored_hidden.contains(*model_id)
        })
        .cloned()
        .collect::<Vec<_>>();
    if readable_ids.is_empty() {
        return Some(result);
    }
    let metadata_sql = model_id_query(PUBLIC_BENCHMARK_METADATA_SQL, readable_ids.len());
    let Ok(mut statement) = connection.prepare(&metadata_sql) else {
        return Some(result);
    };
    let Ok(rows) = statement.query_map(params_from_iter(readable_ids.iter()), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) else {
        return Some(result);
    };
    result.metadata_rows = rows.collect::<Result<Vec<_>, _>>().unwrap_or_default();
    Some(result)
}

fn model_id_query(prefix: &str, count: usize) -> String {
    let placeholders = (1..=count)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{prefix} ({placeholders})")
}

#[cfg(test)]
mod tests {
    use super::{PUBLIC_BENCHMARK_METADATA_SQL, PUBLIC_BENCHMARK_OVERRIDE_SQL, model_id_query};
    use crate::public_stats::PUBLIC_BENCHMARK_MODEL_LIMIT;

    #[test]
    fn benchmark_queries_use_only_bounded_parameterized_model_id_reads() {
        assert_eq!(PUBLIC_BENCHMARK_MODEL_LIMIT, 25);
        let override_sql =
            model_id_query(PUBLIC_BENCHMARK_OVERRIDE_SQL, PUBLIC_BENCHMARK_MODEL_LIMIT);
        let metadata_sql =
            model_id_query(PUBLIC_BENCHMARK_METADATA_SQL, PUBLIC_BENCHMARK_MODEL_LIMIT);
        for sql in [&override_sql, &metadata_sql] {
            assert_eq!(sql.matches('?').count(), PUBLIC_BENCHMARK_MODEL_LIMIT);
            assert!(sql.ends_with("?25)"));
            assert!(!sql.contains("SELECT *"));
        }
        assert!(override_sql.starts_with("SELECT model_id FROM model_info_overrides"));
        assert!(metadata_sql.starts_with("SELECT model_id, detail_json FROM model_info_canonical"));
        assert!(!metadata_sql.contains("provider_id"));
        assert!(!metadata_sql.contains("account_id"));
        assert!(!metadata_sql.contains("cost_microdollars"));
    }

    #[tokio::test]
    async fn aggregate_projection_hides_deprecated_models_but_keeps_their_traffic() {
        use crate::db::{Database, DatabaseConfig, MigrationRunner};
        use tokio_rusqlite::rusqlite::params;

        let directory = tempfile::TempDir::new().expect("a temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("public-stats.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("the database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("the schema migrates");

        database
            .call(|connection| {
                connection.execute(
                    "INSERT INTO accounts(name, api_key_env, provider_id) VALUES ('m015-account-name', 'M015_PROBE_KEY', 'm015-secret-provider')",
                    [],
                )?;
                let account_id = connection.query_row(
                    "SELECT id FROM accounts WHERE name = 'm015-account-name'",
                    [],
                    |row| row.get::<_, i64>(0),
                )?;
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id) VALUES ('m015-real-model', 'M015 real model', 'm015-secret-provider')",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id) VALUES ('__deprecated__', 'Deprecated models', 'm015-secret-provider') ON CONFLICT DO NOTHING",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO requests(account_id, model_id, status, input_tokens, output_tokens, upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms) VALUES (?1, 'm015-real-model', 'completed', 100, 40, 10.0, 'm015-secret-provider', datetime('now', '-1 hour'), 1, 5)",
                    params![account_id],
                )?;
                connection.execute(
                    "INSERT INTO requests(account_id, model_id, status, input_tokens, output_tokens, upstream_latency_ms, provider_id, started_at, streamed, first_byte_ms) VALUES (?1, '__deprecated__', 'completed', 70, 30, 20.0, 'm015-secret-provider', datetime('now', '-1 hour'), 1, 8)",
                    params![account_id],
                )?;
                Ok(())
            })
            .await
            .expect("the fixture rows are inserted");

        let stats = super::read_aggregate(&database)
            .await
            .expect("the projection runs");
        assert_eq!(stats.models.len(), 1, "deprecated models are omitted");
        assert_eq!(stats.models[0].model_id, "m015-real-model");
        assert_eq!(stats.totals.distinct_models, 1);
        assert_eq!(stats.totals.requests, 2);
        assert_eq!(stats.totals.successes, 2);
        assert_eq!(stats.totals.input_tokens, 170);
        assert_eq!(stats.totals.output_tokens, 70);
    }
}
