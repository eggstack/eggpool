//! Durable billing facts: immutable tariff revisions and settlement records.
//!
//! This module owns billing SQL and arithmetic. Request-path callers use the
//! transaction-level helpers so snapshots and settlements share their existing
//! lifecycle transaction.

pub mod contract;
pub mod delivery;
pub mod settlement;
pub mod tariff;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum BillingError {
    #[error("billing database operation failed: {0}")]
    Database(#[from] crate::db::DatabaseError),
    #[error("invalid billing tariff")]
    InvalidTariff,
    #[error("billing tariff revision conflict")]
    RevisionConflict,
    #[error("billing tariff path limit exceeded")]
    PathLimit,
    #[error("billing settlement amount is outside the supported integer range")]
    AmountOverflow,
    #[error("billing delivery client could not be constructed from validated configuration")]
    DeliveryClientConfiguration,
    #[error("billing settlement export serialization failed")]
    ExportSerialization,
    #[error("billing settlement export time range is invalid")]
    InvalidExportRange,
}

/// Statement-level coverage for the billing write path.
///
/// The publication and finalization statements are a fixed census, so a typo in
/// one of them used to compile and then fail only on a live paid request. These
/// tests execute the exact constants against a migrated database and assert the
/// rows the request path later depends on.
#[cfg(test)]
mod write_path_tests {
    use tokio_rusqlite::rusqlite::{OptionalExtension, params};

    use crate::db::{Database, DatabaseConfig, MigrationRunner, hot_statements};

    use super::tariff::{self, TariffPrice};

    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary billing directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("billing.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("billing database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("billing schema migrates");
        (directory, database)
    }

    fn price(model: &str, input: i64) -> TariffPrice {
        TariffPrice {
            provider_id: "openai".into(),
            model_id: model.into(),
            input_price: input,
            output_price: 12_000_000,
            cache_read_price: 300_000,
            cache_write_price: 3_750_000,
            free: false,
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_publication_snapshot_prices_only_a_listed_path_and_copy_forwards() {
        let (_directory, database) = migrated_database().await;

        let unpriced = database
            .call(|connection| {
                hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_TARIFF_SNAPSHOT_SQL,
                    params!["openai", "gpt-5"],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, Option<i64>>(1)?,
                            row.get::<_, Option<i64>>(2)?,
                            row.get::<_, Option<i64>>(3)?,
                            row.get::<_, Option<i64>>(4)?,
                            row.get::<_, Option<i64>>(5)?,
                        ))
                    },
                )
            })
            .await
            .expect("empty tariff snapshot reads");
        assert_eq!(
            unpriced,
            (0, None, None, None, None, None),
            "a fresh database prices nothing",
        );

        assert_eq!(
            tariff::set_path(&database, price("gpt-5", 3_000_000), "admin-1")
                .await
                .expect("tariff path is written"),
            1,
        );
        let priced = database
            .call(|connection| {
                hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_TARIFF_SNAPSHOT_SQL,
                    params!["openai", "gpt-5"],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, Option<i64>>(1)?,
                            row.get::<_, Option<i64>>(2)?,
                            row.get::<_, Option<i64>>(3)?,
                            row.get::<_, Option<i64>>(4)?,
                            row.get::<_, Option<i64>>(5)?,
                        ))
                    },
                )
            })
            .await
            .expect("priced snapshot reads");
        assert_eq!(
            priced,
            (
                1,
                Some(3_000_000),
                Some(12_000_000),
                Some(300_000),
                Some(3_750_000),
                Some(0)
            ),
        );

        // A path that no revision prices stays divergently unpriced: the
        // publication path refuses to record a revision with partial prices.
        let unlisted = database
            .call(|connection| {
                hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_TARIFF_SNAPSHOT_SQL,
                    params!["openai", "unlisted"],
                    |row| row.get::<_, Option<i64>>(1),
                )
            })
            .await
            .expect("unlisted path reads");
        assert_eq!(unlisted, None);

        // Whitespace is trimmed before the revision is stored, so the path the
        // snapshot looks up is the path the operator meant to type.
        assert_eq!(
            tariff::set_path(&database, price(" gpt-5-mini ", 7), "admin-1")
                .await
                .expect("trimmed path is written"),
            2,
        );
        let (trimmed, copy_forwarded) = database
            .call(|connection| {
                let trimmed: Option<i64> = hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_SETTLEMENT_PRICE_SQL,
                    params![2_i64, "openai", "gpt-5-mini"],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
                let copy_forwarded: Option<i64> = hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_SETTLEMENT_PRICE_SQL,
                    params![2_i64, "openai", "gpt-5"],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
                Ok::<_, tokio_rusqlite::rusqlite::Error>((trimmed, copy_forwarded))
            })
            .await
            .expect("revision two prices read");
        assert_eq!(trimmed, Some(7), "the stored path carries no padding");
        assert_eq!(
            copy_forwarded,
            Some(3_000_000),
            "an earlier path survives the next revision",
        );

        let audit: i64 = database
            .call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'billing_tariff_update'",
                    [],
                    |row| row.get(0),
                )
            })
            .await
            .expect("tariff audit count reads");
        assert_eq!(audit, 2, "every revision is audited");
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_plan_assignment_statement_reads_only_an_assigned_member() {
        let (_directory, database) = migrated_database().await;
        database
            .call(|connection| {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash)
                     VALUES ('user-1', 'Member One', 'member one', 'member', 'hash')",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO commercial_plans(id, name) VALUES ('plan-1', 'Team')",
                    [],
                )?;
                connection.execute(
                    "INSERT INTO user_plan_assignments(user_id, plan_id, version)
                     VALUES ('user-1', 'plan-1', 3)",
                    [],
                )?;
                Ok(())
            })
            .await
            .expect("plan assignment fixture");
        let assigned = database
            .call(|connection| {
                hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_PLAN_ASSIGNMENT_SQL,
                    ["user-1"],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()
            })
            .await
            .expect("plan assignment reads");
        assert_eq!(assigned, Some(("plan-1".to_owned(), 3)));
        let unassigned = database
            .call(|connection| {
                hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_PLAN_ASSIGNMENT_SQL,
                    ["user-2"],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()
            })
            .await
            .expect("absent assignment reads");
        assert_eq!(unassigned, None);
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn settlement_and_delivery_inserts_are_idempotent_per_request() {
        let (_directory, database) = migrated_database().await;
        assert_eq!(
            tariff::set_path(&database, price("gpt-5", 3_000_000), "admin-1")
                .await
                .expect("tariff path is written"),
            1,
        );

        let applied = database
            .call(|connection| {
                hot_statements::query_row(
                    connection,
                    hot_statements::BILLING_SETTLEMENT_PRICE_SQL,
                    params![1_i64, "openai", "gpt-5"],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)?,
                            row.get::<_, i64>(3)?,
                            row.get::<_, i64>(4)?,
                        ))
                    },
                )
                .optional()
            })
            .await
            .expect("settlement price reads");
        assert_eq!(
            applied,
            Some((3_000_000, 12_000_000, 300_000, 3_750_000, 0))
        );

        let settlement_id = "a".repeat(32);
        let duplicate_id = "b".repeat(32);
        let insert = |connection: &tokio_rusqlite::rusqlite::Connection, id: &str| {
            hot_statements::execute(
                connection,
                hot_statements::BILLING_SETTLEMENT_INSERT_SQL,
                params![
                    id,
                    "request-1",
                    "user-1",
                    Option::<String>::None,
                    Option::<i64>::None,
                    1_i64,
                    1520_i64,
                    480_i64,
                    900_i64,
                    0_i64,
                    120_i64,
                    3_000_000_i64,
                    12_000_000_i64,
                    300_000_i64,
                    3_750_000_i64,
                    10_590_i64,
                    0_i64
                ],
            )
        };
        let first = database
            .call(move |connection| insert(connection, &settlement_id))
            .await
            .expect("settlement inserts");
        assert_eq!(first, 1, "the first completion writes the settlement");
        let duplicate = database
            .call(move |connection| insert(connection, &duplicate_id))
            .await
            .expect("duplicate settlement insert answers");
        assert_eq!(
            duplicate, 0,
            "a second completion for the same request writes nothing",
        );

        let row: (String, i64, i64, String, i64) = database
            .call(|connection| {
                connection.query_row(
                    "SELECT settlement_id, amount_microdollars, reasoning_tokens, currency, free
                     FROM billing_settlements",
                    [],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
            })
            .await
            .expect("settlement row reads");
        assert_eq!(
            row,
            ("a".repeat(32), 10_590, 120, "USD".to_owned(), 0),
            "one row, one request id, the contract amount",
        );

        let delivered_created_at: String = database
            .call(|connection| {
                connection.query_row("SELECT created_at FROM billing_settlements", [], |row| {
                    row.get(0)
                })
            })
            .await
            .expect("created_at reads");
        assert!(
            delivered_created_at.ends_with('Z') && delivered_created_at.len() == 24,
            "the settlement timestamp is the contract ISO shape: {delivered_created_at}",
        );

        let delivery = database
            .call(|connection| {
                hot_statements::execute(
                    connection,
                    hot_statements::BILLING_DELIVERY_INSERT_SQL,
                    ["a".repeat(32)],
                )
            })
            .await
            .expect("delivery row inserts");
        assert_eq!(delivery, 1);
        let state: (String, i64, bool, bool) = database
            .call(|connection| {
                connection.query_row(
                    "SELECT state, attempts,
                            cycle_started_at IS NOT NULL,
                            next_attempt_at IS NOT NULL
                     FROM billing_settlement_delivery",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
            })
            .await
            .expect("delivery row reads");
        assert_eq!(
            state,
            ("pending".to_owned(), 0, true, true),
            "a new settlement is due immediately with a fresh cycle",
        );

        let repeated = database
            .call(|connection| {
                hot_statements::execute(
                    connection,
                    hot_statements::BILLING_DELIVERY_INSERT_SQL,
                    ["a".repeat(32)],
                )
            })
            .await;
        assert!(
            repeated.is_err(),
            "the settlement primary key refuses a second delivery row",
        );
        let _ = database.close().await;
    }
}
