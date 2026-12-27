//! Typed metrics rollup persistence; event aggregation remains in operations::metrics.

use crate::db::sql::params;

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError};
use crate::public_latency::LATENCY_BUCKET_COUNT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricsOperation {
    RecordRollups,
}

impl MetricsOperation {
    pub const ALL: &'static [Self] = &[Self::RecordRollups];
}

pub const fn metrics_operation_spec(operation: MetricsOperation) -> OperationSpec {
    match operation {
        MetricsOperation::RecordRollups => OperationSpec {
            name: "metrics.record_rollups",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &[
                    "usage_rollups composite primary key",
                    "additive counter update is atomic",
                ],
            },
        },
    }
}

/// One already-aggregated row prepared by the process-owned metrics coalescer.
#[derive(Debug, Clone)]
pub(crate) struct UsageRollupWriteRow {
    pub bucket_start: String,
    pub bucket_size_s: i64,
    pub provider_id: String,
    pub model_id: String,
    pub account_id: i64,
    pub protocol: String,
    pub streamed: bool,
    pub status: String,
    pub request_count: i64,
    pub error_count: i64,
    pub retry_count: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub reasoning_tokens: i64,
    pub thinking_characters: i64,
    pub cost_microdollars: i64,
    pub bytes_received: i64,
    pub bytes_emitted: i64,
    pub latency_ms_sum: i64,
    pub latency_ms_min: Option<i64>,
    pub latency_ms_max: Option<i64>,
    pub first_byte_ms_sum: i64,
    pub first_byte_ms_count: i64,
    pub first_byte_ms_buckets: [i64; LATENCY_BUCKET_COUNT],
}

const METRICS_UPSERT_SQL: &str = "INSERT INTO usage_rollups (bucket_start,bucket_size_s,provider_id,model_id,account_id,protocol,streamed,status,request_count,error_count,retry_count,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,reasoning_tokens,thinking_characters,cost_microdollars,bytes_received,bytes_emitted,latency_ms_sum,latency_ms_min,latency_ms_max,first_byte_ms_sum,first_byte_ms_count,first_byte_ms_bucket_0,first_byte_ms_bucket_1,first_byte_ms_bucket_2,first_byte_ms_bucket_3,first_byte_ms_bucket_4,first_byte_ms_bucket_5,first_byte_ms_bucket_6,first_byte_ms_bucket_7,first_byte_ms_bucket_8,first_byte_ms_bucket_9,first_byte_ms_bucket_10) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36) ON CONFLICT(bucket_start,bucket_size_s,provider_id,model_id,account_id,protocol,streamed,status) DO UPDATE SET request_count=request_count+excluded.request_count,error_count=error_count+excluded.error_count,retry_count=retry_count+excluded.retry_count,input_tokens=input_tokens+excluded.input_tokens,output_tokens=output_tokens+excluded.output_tokens,cache_read_tokens=cache_read_tokens+excluded.cache_read_tokens,cache_write_tokens=cache_write_tokens+excluded.cache_write_tokens,reasoning_tokens=reasoning_tokens+excluded.reasoning_tokens,thinking_characters=thinking_characters+excluded.thinking_characters,cost_microdollars=CASE WHEN excluded.cost_microdollars>(?37-cost_microdollars) THEN ?37 ELSE cost_microdollars+excluded.cost_microdollars END,bytes_received=bytes_received+excluded.bytes_received,bytes_emitted=bytes_emitted+excluded.bytes_emitted,latency_ms_sum=latency_ms_sum+excluded.latency_ms_sum,latency_ms_min=CASE WHEN excluded.latency_ms_min IS NULL THEN latency_ms_min WHEN latency_ms_min IS NULL THEN excluded.latency_ms_min WHEN excluded.latency_ms_min<latency_ms_min THEN excluded.latency_ms_min ELSE latency_ms_min END,latency_ms_max=CASE WHEN excluded.latency_ms_max IS NULL THEN latency_ms_max WHEN latency_ms_max IS NULL THEN excluded.latency_ms_max WHEN excluded.latency_ms_max>latency_ms_max THEN excluded.latency_ms_max ELSE latency_ms_max END,first_byte_ms_sum=first_byte_ms_sum+excluded.first_byte_ms_sum,first_byte_ms_count=first_byte_ms_count+excluded.first_byte_ms_count,first_byte_ms_bucket_0=first_byte_ms_bucket_0+excluded.first_byte_ms_bucket_0,first_byte_ms_bucket_1=first_byte_ms_bucket_1+excluded.first_byte_ms_bucket_1,first_byte_ms_bucket_2=first_byte_ms_bucket_2+excluded.first_byte_ms_bucket_2,first_byte_ms_bucket_3=first_byte_ms_bucket_3+excluded.first_byte_ms_bucket_3,first_byte_ms_bucket_4=first_byte_ms_bucket_4+excluded.first_byte_ms_bucket_4,first_byte_ms_bucket_5=first_byte_ms_bucket_5+excluded.first_byte_ms_bucket_5,first_byte_ms_bucket_6=first_byte_ms_bucket_6+excluded.first_byte_ms_bucket_6,first_byte_ms_bucket_7=first_byte_ms_bucket_7+excluded.first_byte_ms_bucket_7,first_byte_ms_bucket_8=first_byte_ms_bucket_8+excluded.first_byte_ms_bucket_8,first_byte_ms_bucket_9=first_byte_ms_bucket_9+excluded.first_byte_ms_bucket_9,first_byte_ms_bucket_10=first_byte_ms_bucket_10+excluded.first_byte_ms_bucket_10,updated_at=datetime('now')";

pub(crate) async fn write_rollups(
    database: &Database,
    rows: Vec<UsageRollupWriteRow>,
) -> Result<(), DatabaseError> {
    if rows.is_empty() {
        return Ok(());
    }
    database
        .sql_transaction_by_name("metrics.record_rollups", move |connection| {
            let mut statement = connection.prepare(METRICS_UPSERT_SQL)?;
            for row in &rows {
                statement.execute(params![
                    row.bucket_start,
                    row.bucket_size_s,
                    row.provider_id,
                    row.model_id,
                    row.account_id,
                    row.protocol,
                    i64::from(row.streamed),
                    row.status,
                    row.request_count,
                    row.error_count,
                    row.retry_count,
                    row.input_tokens,
                    row.output_tokens,
                    row.cache_read_tokens,
                    row.cache_write_tokens,
                    row.reasoning_tokens,
                    row.thinking_characters,
                    row.cost_microdollars,
                    row.bytes_received,
                    row.bytes_emitted,
                    row.latency_ms_sum,
                    row.latency_ms_min,
                    row.latency_ms_max,
                    row.first_byte_ms_sum,
                    row.first_byte_ms_count,
                    row.first_byte_ms_buckets[0],
                    row.first_byte_ms_buckets[1],
                    row.first_byte_ms_buckets[2],
                    row.first_byte_ms_buckets[3],
                    row.first_byte_ms_buckets[4],
                    row.first_byte_ms_buckets[5],
                    row.first_byte_ms_buckets[6],
                    row.first_byte_ms_buckets[7],
                    row.first_byte_ms_buckets[8],
                    row.first_byte_ms_buckets[9],
                    row.first_byte_ms_buckets[10],
                    i64::MAX
                ])?;
            }
            Ok(())
        })
        .await
}

#[cfg(test)]
pub(crate) mod test_support {
    use crate::db::sql::{self, OptionalExtension};

    use crate::db::{Database, DatabaseError};
    use crate::public_latency::LATENCY_BUCKET_COUNT;

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) struct StoredRollup {
        pub bucket_start: String,
        pub bucket_size_s: i64,
        pub provider_id: String,
        pub model_id: String,
        pub account_id: i64,
        pub protocol: String,
        pub streamed: i64,
        pub status: String,
        pub request_count: i64,
        pub input_tokens: i64,
        pub latency_ms_sum: i64,
        pub latency_ms_min: Option<i64>,
        pub latency_ms_max: Option<i64>,
        pub first_byte_ms_sum: i64,
        pub first_byte_ms_count: i64,
        pub first_byte_ms_buckets: [i64; LATENCY_BUCKET_COUNT],
    }

    pub(crate) async fn create_test_schema(database: &Database) -> Result<(), DatabaseError> {
        database
            .with_transaction(|connection| {
                connection.execute_batch(
                    r#"
CREATE TABLE usage_rollups (
                        bucket_start TEXT NOT NULL,
                        bucket_size_s INTEGER NOT NULL,
                        provider_id TEXT NOT NULL,
                        model_id TEXT NOT NULL,
                        account_id INTEGER NOT NULL DEFAULT 0,
                        protocol TEXT NOT NULL,
                        streamed INTEGER NOT NULL DEFAULT 0,
                        status TEXT NOT NULL,
                        request_count INTEGER NOT NULL DEFAULT 0,
                        error_count INTEGER NOT NULL DEFAULT 0,
                        retry_count INTEGER NOT NULL DEFAULT 0,
                        input_tokens INTEGER NOT NULL DEFAULT 0,
                        output_tokens INTEGER NOT NULL DEFAULT 0,
                        cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                        cache_write_tokens INTEGER NOT NULL DEFAULT 0,
                        reasoning_tokens INTEGER NOT NULL DEFAULT 0,
                        thinking_characters INTEGER NOT NULL DEFAULT 0,
                        cost_microdollars INTEGER NOT NULL DEFAULT 0,
                        bytes_received INTEGER NOT NULL DEFAULT 0,
                        bytes_emitted INTEGER NOT NULL DEFAULT 0,
                        latency_ms_sum INTEGER NOT NULL DEFAULT 0,
                        latency_ms_min INTEGER,
                        latency_ms_max INTEGER,
                        first_byte_ms_sum INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_count INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_0 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_1 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_2 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_3 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_4 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_5 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_6 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_7 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_8 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_9 INTEGER NOT NULL DEFAULT 0,
                        first_byte_ms_bucket_10 INTEGER NOT NULL DEFAULT 0,
                        created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                        PRIMARY KEY (
                            bucket_start,
                            bucket_size_s,
                            provider_id,
                            model_id,
                            account_id,
                            protocol,
                            streamed,
                            status
                        )
                    );
"#,
                )?;
                Ok(())
            })
            .await
    }

    pub(crate) async fn read_rollup(
        database: &Database,
    ) -> Result<Option<StoredRollup>, DatabaseError> {
        database.sql_call(|connection| {
            connection.query_row(
                "SELECT bucket_start,bucket_size_s,provider_id,model_id,account_id,protocol,streamed,status,request_count,input_tokens,latency_ms_sum,latency_ms_min,latency_ms_max,first_byte_ms_sum,first_byte_ms_count,first_byte_ms_bucket_0,first_byte_ms_bucket_1,first_byte_ms_bucket_2,first_byte_ms_bucket_3,first_byte_ms_bucket_4,first_byte_ms_bucket_5,first_byte_ms_bucket_6,first_byte_ms_bucket_7,first_byte_ms_bucket_8,first_byte_ms_bucket_9,first_byte_ms_bucket_10 FROM usage_rollups",
                sql::params![],
                |row| {
                    let mut first_byte_ms_buckets = [0; LATENCY_BUCKET_COUNT];
                    for (index, bucket) in first_byte_ms_buckets.iter_mut().enumerate() {
                        *bucket = row.get(15 + index)?;
                    }
                    Ok(StoredRollup {
                        bucket_start: row.get(0)?, bucket_size_s: row.get(1)?,
                        provider_id: row.get(2)?, model_id: row.get(3)?,
                        account_id: row.get(4)?, protocol: row.get(5)?,
                        streamed: row.get(6)?, status: row.get(7)?,
                        request_count: row.get(8)?, input_tokens: row.get(9)?,
                        latency_ms_sum: row.get(10)?, latency_ms_min: row.get(11)?,
                        latency_ms_max: row.get(12)?, first_byte_ms_sum: row.get(13)?,
                        first_byte_ms_count: row.get(14)?, first_byte_ms_buckets,
                    })
                },
            ).optional()
        }).await
    }

    pub(crate) async fn rollup_count(database: &Database) -> Result<i64, DatabaseError> {
        database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM usage_rollups",
                    sql::params![],
                    |row| row.get(0),
                )
            })
            .await
    }
}
