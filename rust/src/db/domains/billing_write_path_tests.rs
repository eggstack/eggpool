/// Statement-level coverage for the billing write path.
///
/// The publication and finalization statements are a fixed census, so a typo in
/// one of them used to compile and then fail only on a live paid request. These
/// tests execute the exact constants against a migrated database and assert the
/// rows the request path later depends on.
#[cfg(test)]
mod write_path_tests {
    use crate::db::sql::{self, OptionalExtension, params};

    use crate::db::{Database, DatabaseConfig, MigrationRunner, hot_statements};

    use crate::billing::tariff::{self, TariffPrice};
    use crate::db::domains::{billing_ledger as ledger, billing_payments as payment_writes};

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
            .sql_call(|connection| {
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
            .sql_call(|connection| {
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
            .sql_call(|connection| {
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
            .sql_call(|connection| {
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
                Ok::<_, sql::Error>((trimmed, copy_forwarded))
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
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM user_admin_audit WHERE action = 'billing_tariff_update'",
                    params![],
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
            .sql_call(|connection| {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash)
                     VALUES ('user-1', 'Member One', 'member one', 'member', 'hash')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO commercial_plans(id, name) VALUES ('plan-1', 'Team')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO user_plan_assignments(user_id, plan_id, version)
                     VALUES ('user-1', 'plan-1', 3)",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("plan assignment fixture");
        let assigned = database
            .sql_call(|connection| {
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
            .sql_call(|connection| {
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
            .sql_call(|connection| {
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
        let insert = |connection: &sql::Connection<'_>, id: &str| {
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
            .sql_call(move |connection| insert(connection, &settlement_id))
            .await
            .expect("settlement inserts");
        assert_eq!(first, 1, "the first completion writes the settlement");
        let duplicate = database
            .sql_call(move |connection| insert(connection, &duplicate_id))
            .await
            .expect("duplicate settlement insert answers");
        assert_eq!(
            duplicate, 0,
            "a second completion for the same request writes nothing",
        );

        let row: (String, i64, i64, String, i64) = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT settlement_id, amount_microdollars, reasoning_tokens, currency, free
                     FROM billing_settlements",
                    params![],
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
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT created_at FROM billing_settlements",
                    params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("created_at reads");
        assert!(
            delivered_created_at.ends_with('Z') && delivered_created_at.len() == 24,
            "the settlement timestamp is the contract ISO shape: {delivered_created_at}",
        );

        let delivery = database
            .sql_call(|connection| {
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
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT state, attempts,
                            cycle_started_at IS NOT NULL,
                            next_attempt_at IS NOT NULL
                     FROM billing_settlement_delivery",
                    params![],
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
            .sql_call(|connection| {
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
    /// A cost above the split lands on the shortfall, not on a negative
    /// bucket and not on the next request.
    ///
    /// The split snapshot is fixed at admission; settlement spends the plan
    /// portion first, then the prepaid portion only because overflow was
    /// enabled at admission, and records the remainder durably.
    #[tokio::test(flavor = "current_thread")]
    async fn a_shortfall_debits_both_buckets_to_zero_and_records_the_rest() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;
        database.sql_call(|connection| {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-2', 'Member Two', 'member two', 'member', 'hash')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars) VALUES ('plan-2', 'Solo', 1000000, 1000000)",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("second member fixture inserts");
        ledger::open_plan_period(
            &database,
            ledger::PlanGrantRequest {
                account_id: "user-2",
                plan_id: "plan-2",
                actor: "admin-1",
                period_start: "2020-01-01 00:00:00",
                period_end: "2999-01-01 00:00:00",
                rail_reference: None,
            },
        )
        .await
        .expect("second plan period opens");
        ledger::apply_adjustment(
            &database,
            "user-2",
            ledger::Bucket::Prepaid,
            2_000_000,
            "admin-1",
            "opening credit",
        )
        .await
        .expect("second account prepaid credit posts");

        let split = database
            .sql_transaction_by_name("billing_ledger.write_split", |connection| {
                let split = ledger::admission_split(connection, "user-2", 5_000_000, None)?;
                ledger::write_split(connection, 2, "user-2", &split, 900)?;
                Ok(split)
            })
            .await
            .expect("the second split writes");
        assert_eq!(
            (
                split.plan_microdollars,
                split.prepaid_microdollars,
                split.funded
            ),
            (1_000_000, 2_000_000, false),
            "the hold draws the plan first, then prepaid because overflow is on"
        );

        let settled = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(connection, 2, "user-2", 5_000_000, "request", "2")
            })
            .await
            .expect("the split settles")
            .expect("the split exists");
        assert_eq!(
            (
                settled.plan_microdollars,
                settled.prepaid_microdollars,
                settled.shortfall_microdollars,
                settled.posted
            ),
            (1_000_000, 2_000_000, 2_000_000, true),
            "the debit realizes the split, and the remainder is a durable shortfall"
        );
        let balance = ledger::member_balance(&database, "user-2")
            .await
            .expect("balance reads");
        assert_eq!(
            (balance.plan_microdollars, balance.prepaid_microdollars),
            (0, 0),
            "a shortfall floors at zero instead of going negative"
        );
        let rows = ledger::reconciliation(&database)
            .await
            .expect("reconciliation reads");
        assert!(
            rows.iter().all(|row| row.delta_microdollars == 0),
            "every cache value equals its posting sum: {rows:?}"
        );
        let _ = database.close().await;
    }

    /// A loopback conforming receiver for one top-up delivery.
    ///
    /// Returns the URL to configure and answers exactly one connection with the
    /// status under test, so the delivery path runs through the real transport
    /// and the real signing code rather than a stubbed call.
    fn topup_double(status: u16) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("double binds");
        let address = listener.local_addr().expect("double address");
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0_u8; 8192];
                let _ = stream.read(&mut buffer);
                let response = format!(
                    "HTTP/1.1 {status} Top-Up\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://127.0.0.1:{}/topup", address.port())
    }

    /// Credit one opening balance and then debit it past the threshold, which
    /// is the only thing that raises a top-up request.
    async fn cross_the_threshold(database: &Database, account_id: &str, source_id: &str) {
        let account_id = account_id.to_owned();
        let source_id = source_id.to_owned();
        ledger::apply_adjustment(
            database,
            &account_id,
            ledger::Bucket::Prepaid,
            10_000_000,
            "admin-1",
            "opening credit",
        )
        .await
        .expect("opening credit posts");
        let enqueued = database
            .sql_transaction_by_name("billing_payments.maybe_enqueue_topup", move |connection| {
                let posting = ledger::insert_posting(
                    connection,
                    &account_id,
                    ledger::Bucket::Prepaid,
                    ledger::PostingKind::Usage,
                    -8_000_000,
                    "request",
                    &source_id,
                    None,
                    None,
                    None,
                )?;
                payment_writes::maybe_enqueue_topup(
                    connection,
                    &account_id,
                    posting,
                    20_000_000,
                    5_000_000,
                )
            })
            .await
            .expect("the crossing reads");
        assert!(enqueued, "one crossing raises one request");
    }

    fn topup_config(url: String) -> crate::config::PaymentsConfig {
        crate::config::PaymentsConfig {
            topup_url: url,
            signing_key: Some("test-signing-key".into()),
            ..crate::config::PaymentsConfig::default()
        }
    }

    /// A delivery is an ask: the receiver's 2xx marks the request delivered and
    /// writes no posting.
    #[tokio::test(flavor = "current_thread")]
    async fn a_delivered_top_up_marks_the_ask_and_moves_no_money() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;
        payment_writes::record_consent(&database, "user-1", "user-1", "on-behalf-of")
            .await
            .expect("consent records");
        payment_writes::set_auto_topup(
            &database,
            "user-1",
            true,
            Some(20_000_000),
            Some(5_000_000),
            50_000_000,
            "user-1",
        )
        .await
        .expect("the preference stores");
        cross_the_threshold(&database, "user-1", "2").await;

        let client = payment_writes::TopupDeliveryClient::new(&topup_config(topup_double(200)))
            .expect("the delivery client builds");
        payment_writes::run_topup_pass(&database, &client)
            .await
            .expect("the pass runs");

        assert!(
            payment_writes::topup_admin_rows(&database, 10)
                .await
                .expect("admin rows read")
                .is_empty(),
            "a delivered request leaves the pending and failed list"
        );
        let balance = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(
            balance.prepaid_microdollars, 2_000_000,
            "a delivery writes no posting: the balance is exactly the debit"
        );
        assert!(
            balance.auto_topup_enabled,
            "a delivered ask leaves the preference enabled"
        );
        let _ = database.close().await;
    }

    /// A terminal refusal fails the request, disables the preference, and still
    /// credits nothing.
    #[tokio::test(flavor = "current_thread")]
    async fn a_refused_top_up_disables_the_preference_and_credits_nothing() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;
        payment_writes::record_consent(&database, "user-1", "user-1", "on-behalf-of")
            .await
            .expect("consent records");
        payment_writes::set_auto_topup(
            &database,
            "user-1",
            true,
            Some(20_000_000),
            Some(5_000_000),
            50_000_000,
            "user-1",
        )
        .await
        .expect("the preference stores");
        cross_the_threshold(&database, "user-1", "2").await;

        let client = payment_writes::TopupDeliveryClient::new(&topup_config(topup_double(400)))
            .expect("the delivery client builds");
        payment_writes::run_topup_pass(&database, &client)
            .await
            .expect("the pass runs");

        let rows = payment_writes::topup_admin_rows(&database, 10)
            .await
            .expect("admin rows read");
        assert_eq!(rows.len(), 1, "the refused ask stays visible: {rows:?}");
        assert_eq!(rows[0].state, "failed");
        assert_eq!(rows[0].last_outcome.as_deref(), Some("http_status_400"));
        let balance = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(
            balance.prepaid_microdollars, 2_000_000,
            "a refusal writes no posting either"
        );
        assert!(
            !balance.auto_topup_enabled,
            "a terminal failure disables the preference instead of asking again"
        );
        let _ = database.close().await;
    }

    /// With overflow disabled, prepaid funds are invisible to admission.
    #[tokio::test(flavor = "current_thread")]
    async fn overflow_disabled_refuses_even_when_prepaid_could_pay() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;
        database.sql_call(|connection| {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-2', 'Member Two', 'member two', 'member', 'hash')",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("second member inserts");
        ledger::apply_adjustment(
            &database,
            "user-2",
            ledger::Bucket::Prepaid,
            5_000_000,
            "admin-1",
            "opening credit",
        )
        .await
        .expect("the prepaid credit posts");

        ledger::set_overflow(&database, "user-2", false, "user-2")
            .await
            .expect("the preference stores");
        let refused = database
            .sql_transaction_by_name("billing_ledger.write_split", |connection| {
                ledger::admission_split(connection, "user-2", 5_000_000, None)
            })
            .await
            .expect("the split reads");
        assert_eq!(
            (
                refused.plan_microdollars,
                refused.prepaid_microdollars,
                refused.funded
            ),
            (0, 0, false),
            "overflow off keeps prepaid out of the hold even when it holds the money"
        );

        ledger::set_overflow(&database, "user-2", true, "user-2")
            .await
            .expect("the preference stores");
        let funded = database
            .sql_transaction_by_name("billing_ledger.write_split", |connection| {
                ledger::admission_split(connection, "user-2", 5_000_000, None)
            })
            .await
            .expect("the split reads");
        assert_eq!(
            (
                funded.plan_microdollars,
                funded.prepaid_microdollars,
                funded.funded
            ),
            (0, 5_000_000, true),
            "the same money funds the hold once overflow is enabled"
        );
        let _ = database.close().await;
    }

    async fn seed_member_and_plan(database: &Database) {
        database.sql_call(|connection| {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash) VALUES ('user-1', 'Member One', 'member one', 'member', 'hash')",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO commercial_plans(id, name, price_microdollars, grant_microdollars) VALUES ('plan-1', 'Team', 20000000, 40000000)",
                    params![],
                )?;
                connection.execute(
                    "INSERT INTO accounts(id, name, api_key_env) VALUES (1, 'account-a', 'KEY_A')",
                    params![],
                )?;
                connection.execute("INSERT INTO models (model_id) VALUES ('model-a')", params![])?;
                for request_id in [1_i64, 2] {
                    connection.execute(
                        "INSERT INTO requests(id, account_id, model_id, status) VALUES (?1, 1, 'model-a', 'pending')",
                        [request_id],
                    )?;
                }
                Ok(())
            })
            .await
            .expect("member fixture inserts");
    }

    /// The ledger write path, end to end, at the statement level.
    ///
    /// This is the statement-level census for the ledger write paths: every
    /// posting helper, the split lifecycle, the expiry pass, the adjustment
    /// floor, and the threshold crossing run against a migrated database and
    /// assert the rows the request path later depends on. The public-surface
    /// behaviour lives in tests/billing_ledger.rs and tests/billing_payments.rs.
    #[tokio::test(flavor = "current_thread")]
    async fn the_ledger_write_paths_are_idempotent_and_debit_the_snapshot_split() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;

        let opened = ledger::open_plan_period(
            &database,
            ledger::PlanGrantRequest {
                account_id: "user-1",
                plan_id: "plan-1",
                actor: "admin-1",
                period_start: "2020-01-01 00:00:00",
                period_end: "2999-01-01 00:00:00",
                rail_reference: None,
            },
        )
        .await
        .expect("plan period opens");
        assert_eq!(opened.grant_microdollars, 40_000_000);
        assert!(!opened.replayed);

        // Admission allocates the hold and writes the split without moving a
        // microdollar.
        let first = database
            .sql_transaction_by_name("billing_ledger.write_split", |connection| {
                let split = ledger::admission_split(connection, "user-1", 5_000_000, None)?;
                let funded = split.funded;
                let plan = split.plan_microdollars;
                ledger::write_split(connection, 1, "user-1", &split, 900)?;
                Ok((funded, plan))
            })
            .await
            .expect("first admission writes its split");
        assert_eq!(
            first,
            (true, 5_000_000),
            "the hold draws the plan bucket first",
        );
        let unchanged = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(
            unchanged.plan_microdollars, 40_000_000,
            "an admission hold never moves money",
        );

        // Two admissions cannot spend the same microdollar: the second hold
        // sees the first one's active split.
        let contention = database
            .sql_transaction_by_name("billing_ledger.write_split", |connection| {
                Ok(ledger::admission_split(connection, "user-1", 40_000_000, None)?.funded)
            })
            .await
            .expect("contended admission reads");
        assert!(
            !contention,
            "an in-flight hold must not fund a second full hold",
        );

        // Settlement debits exactly the hold across the snapshot split.
        let settled = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(connection, 1, "user-1", 5_000_000, "request", "1")
            })
            .await
            .expect("split settles")
            .expect("the split exists");
        assert_eq!(
            (
                settled.plan_microdollars,
                settled.prepaid_microdollars,
                settled.shortfall_microdollars,
                settled.posted
            ),
            (5_000_000, 0, 0, true),
        );
        let replayed = database
            .sql_transaction_by_name("billing_ledger.insert_posting", |connection| {
                ledger::insert_posting(
                    connection,
                    "user-1",
                    ledger::Bucket::PlanAllowance,
                    ledger::PostingKind::Usage,
                    -5_000_000,
                    "request",
                    "1",
                    None,
                    None,
                    None,
                )
            })
            .await
            .expect("replay answers");
        assert_eq!(replayed, None, "the same source posts once");
        let debited = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(
            (debited.plan_microdollars, debited.prepaid_microdollars),
            (35_000_000, 0),
            "the cache equals the posting sum after the debit",
        );

        // Releasing a split returns the funds without posting anything.
        database
            .sql_transaction_by_name("billing_ledger.release_split", |connection| {
                ledger::release_split(connection, 1)
            })
            .await
            .expect("release writes");
        let after_release = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(after_release.plan_microdollars, 35_000_000);

        // A negative adjustment may not take the bucket below zero.
        let floor = ledger::apply_adjustment(
            &database,
            "user-1",
            ledger::Bucket::PlanAllowance,
            -100_000_000,
            "admin-1",
            "census floor",
        )
        .await;
        assert!(
            matches!(floor, Err(crate::billing::BillingError::BalanceFloor)),
            "a debit below zero is refused",
        );

        // Automatic top-up needs current consent, and one crossing enqueues
        // exactly one request.
        payment_writes::record_consent(&database, "user-1", "user-1", "census consent")
            .await
            .expect("consent records");
        payment_writes::set_auto_topup(
            &database,
            "user-1",
            true,
            Some(20_000_000),
            Some(5_000_000),
            50_000_000,
            "user-1",
        )
        .await
        .expect("consent is current, so enabling is allowed");
        let crossing = database
            .sql_transaction_by_name("billing_payments.maybe_enqueue_topup", |connection| {
                Ok((
                    payment_writes::maybe_enqueue_topup(
                        connection,
                        "user-1",
                        Some(1),
                        20_000_000,
                        5_000_000,
                    )?,
                    payment_writes::maybe_enqueue_topup(
                        connection,
                        "user-1",
                        Some(1),
                        20_000_000,
                        5_000_000,
                    )?,
                ))
            })
            .await
            .expect("crossing writes");
        assert_eq!(crossing, (true, false), "one crossing enqueues one request");
        let pending = payment_writes::topup_admin_rows(&database, 10)
            .await
            .expect("top-up rows read");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].state, "pending");
        assert_eq!(pending[0].amount_microdollars, 20_000_000);

        // The expiry pass forfeits the remaining grant once and marks the
        // period, so admission stops funding it.
        database
            .sql_call(|connection| {
                connection.execute(
                    "UPDATE billing_plan_periods SET period_end = datetime('now', '-1 minute')",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("period is made due");
        assert_eq!(
            ledger::expire_due_periods(&database, 10)
                .await
                .expect("expiry runs"),
            1,
        );
        assert_eq!(
            ledger::expire_due_periods(&database, 10)
                .await
                .expect("expiry re-runs"),
            0,
            "a repeated pass expires nothing",
        );
        let expired = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(expired.plan_microdollars, 0);
        assert_eq!(expired.period_end, None, "no open period funds admission");

        let rows = ledger::reconciliation(&database)
            .await
            .expect("reconciliation reads");
        assert!(
            rows.iter().all(|row| row.delta_microdollars == 0),
            "every cached bucket equals its postings",
        );
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn settlement_ignores_missing_released_and_settled_splits_and_settles_expired_ones() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;
        ledger::open_plan_period(
            &database,
            ledger::PlanGrantRequest {
                account_id: "user-1",
                plan_id: "plan-1",
                actor: "admin-1",
                period_start: "2020-01-01 00:00:00",
                period_end: "2999-01-01 00:00:00",
                rail_reference: None,
            },
        )
        .await
        .expect("plan period opens");

        database
            .sql_call(|connection| {
                for request_id in [41_i64, 42, 43] {
                    connection.execute(
                        "INSERT INTO requests(id, account_id, model_id, status)
                         VALUES (?1, 1, 'model-a', 'pending')",
                        [request_id],
                    )?;
                }
                Ok(())
            })
            .await
            .expect("settlement request rows write");

        database
            .sql_transaction_by_name("billing_ledger.write_split", |connection| {
                for request_id in [41_i64, 42, 43] {
                    let split = ledger::admission_split(connection, "user-1", 1_000_000, None)?;
                    assert!(split.funded, "fixture balance funds every split");
                    ledger::write_split(connection, request_id, "user-1", &split, 900)?;
                }
                Ok(())
            })
            .await
            .expect("three active splits write");

        let first_settlement = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(
                    connection,
                    41,
                    "user-1",
                    1_000_000,
                    "request",
                    "m015-settled",
                )
            })
            .await
            .expect("active split settles")
            .expect("active split returns a settlement");
        assert_eq!(first_settlement.plan_microdollars, 1_000_000);
        let replayed_settlement = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(
                    connection,
                    41,
                    "user-1",
                    1_000_000,
                    "request",
                    "m015-settled",
                )
            })
            .await
            .expect("settled split replay is a no-op");
        assert_eq!(replayed_settlement, None);

        database
            .sql_transaction_by_name("billing_ledger.release_split", |connection| {
                ledger::release_split(connection, 42)
            })
            .await
            .expect("active split releases");
        database
            .sql_call(|connection| {
                connection.execute(
                    "UPDATE billing_reservation_splits
                     SET expires_at = '2000-01-01 00:00:00' WHERE request_id = 43",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("third split is expired at a fixed database value");

        let active_holds = database
            .sql_call(|connection| {
                ledger::active_holds(connection, "user-1", ledger::Bucket::PlanAllowance)
            })
            .await
            .expect("active holds read");
        assert_eq!(
            active_holds, 0,
            "settled, released, and expired splits do not hold funds"
        );

        let released = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(
                    connection,
                    42,
                    "user-1",
                    1_000_000,
                    "request",
                    "m015-non-active",
                )
            })
            .await
            .expect("released split settlement is a no-op");
        assert_eq!(released, None, "a released split has no settleable funds");

        let missing = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(
                    connection,
                    44,
                    "user-1",
                    1_000_000,
                    "request",
                    "m015-non-active",
                )
            })
            .await
            .expect("missing split settlement is a no-op");
        assert_eq!(missing, None, "request 44 has no settlement row");

        let expired = database
            .sql_transaction_by_name("billing_ledger.settle_usage", |connection| {
                ledger::settle_usage(
                    connection,
                    43,
                    "user-1",
                    1_000_000,
                    "request",
                    "m015-non-active",
                )
            })
            .await
            .expect("expired active split settles")
            .expect("an expired active split still returns a settlement");
        assert_eq!(
            (
                expired.plan_microdollars,
                expired.prepaid_microdollars,
                expired.shortfall_microdollars,
                expired.posted
            ),
            (1_000_000, 0, 0, true),
            "the admission TTL does not forfeit the request's usage"
        );

        let rows = database
            .sql_call(|connection| {
                Ok((
                    connection.query_row(
                        "SELECT state FROM billing_reservation_splits WHERE request_id = 41",
                        params![],
                        |row| row.get::<_, String>(0),
                    )?,
                    connection.query_row(
                        "SELECT state FROM billing_reservation_splits WHERE request_id = 42",
                        params![],
                        |row| row.get::<_, String>(0),
                    )?,
                    connection.query_row(
                        "SELECT state FROM billing_reservation_splits WHERE request_id = 43",
                        params![],
                        |row| row.get::<_, String>(0),
                    )?,
                    connection.query_row(
                        "SELECT COUNT(*) FROM billing_ledger_postings
                         WHERE source_kind = 'request' AND source_id IN ('m015-settled', 'm015-non-active')",
                        params![],
                        |row| row.get::<_, i64>(0),
                    )?,
                ))
            })
            .await
            .expect("split states and postings read");
        assert_eq!(
            rows,
            ("settled".into(), "released".into(), "settled".into(), 2)
        );
        let balance = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(balance.plan_microdollars, 38_000_000);
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn in_period_plan_adjustments_are_forfeited_with_the_period_grant() {
        let (_directory, database) = migrated_database().await;
        seed_member_and_plan(&database).await;
        ledger::open_plan_period(
            &database,
            ledger::PlanGrantRequest {
                account_id: "user-1",
                plan_id: "plan-1",
                actor: "admin-1",
                period_start: "2020-01-01 00:00:00",
                period_end: "2999-01-01 00:00:00",
                rail_reference: None,
            },
        )
        .await
        .expect("plan period opens");

        ledger::apply_adjustment(
            &database,
            "user-1",
            ledger::Bucket::PlanAllowance,
            3_000_000,
            "admin-1",
            "in-period credit",
        )
        .await
        .expect("in-period plan adjustment posts");
        let tagged: String = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COALESCE(period_id, '') FROM billing_ledger_postings
                     WHERE account_id = 'user-1' AND source_kind = 'adjustment'
                       AND bucket = 'plan_allowance' AND kind = 'adjustment'",
                    params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("in-period posting period reads");
        assert!(
            !tagged.is_empty(),
            "an in-period plan adjustment belongs to the open period"
        );

        database
            .sql_call(|connection| {
                connection.execute(
                    "UPDATE billing_plan_periods SET period_end = datetime('now', '-1 minute')",
                    params![],
                )?;
                Ok(())
            })
            .await
            .expect("period is made due");
        ledger::apply_adjustment(
            &database,
            "user-1",
            ledger::Bucket::PlanAllowance,
            2_000_000,
            "admin-1",
            "off-period credit",
        )
        .await
        .expect("off-period plan adjustment posts");
        let untagged: String = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COALESCE(period_id, '') FROM billing_ledger_postings
                     WHERE account_id = 'user-1' AND source_kind = 'adjustment'
                       AND bucket = 'plan_allowance' AND kind = 'adjustment'
                     ORDER BY posting_id DESC LIMIT 1",
                    params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("off-period posting period reads");
        assert!(
            untagged.is_empty(),
            "an adjustment outside an open unexpired period stays untagged"
        );

        assert_eq!(
            ledger::expire_due_periods(&database, 10)
                .await
                .expect("expiry runs"),
            1,
        );
        let balance = ledger::member_balance(&database, "user-1")
            .await
            .expect("balance reads");
        assert_eq!(
            balance.plan_microdollars, 2_000_000,
            "the in-period adjustment is forfeited with the grant while off-period credit remains"
        );
        let expiry_postings: i64 = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM billing_ledger_postings
                     WHERE account_id = 'user-1' AND kind = 'expiry'",
                    params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("expiry posting count reads");
        assert_eq!(expiry_postings, 1);
        let rows = ledger::reconciliation(&database)
            .await
            .expect("reconciliation reads");
        assert!(
            rows.iter().all(|row| row.delta_microdollars == 0),
            "every cache value equals its posting sum: {rows:?}"
        );
        let _ = database.close().await;
    }
}
