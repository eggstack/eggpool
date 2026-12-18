use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

use eggpool::db::{
    AccountConfig, AccountOperation, BackendKind, ConcurrencyRequirement, Database, DatabaseConfig,
    FixedClock, LockingRequirement, MigrationRunner, OperationKind, Persistence,
    PersistenceCapabilities, PersistenceError, SqlitePersistence, UtcTimestamp, UtcWindow,
};
use tokio_rusqlite::rusqlite::{Connection, Error as SqliteError, OptionalExtension, params};

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq)]
enum LogicalValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
    Boolean(bool),
    Timestamp(UtcTimestamp),
    Json(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TriggerObservation {
    before: i64,
    after: i64,
}

#[derive(Debug, Clone, PartialEq)]
struct AccountObservation {
    enabled_id: i64,
    disabled_id: i64,
    enabled_only: Vec<String>,
    all_after_sync: Vec<String>,
    enabled_after_empty: usize,
    all_after_empty: usize,
    enabled_account_reads_back: bool,
    disabled_account_reads_back: bool,
    disabled_is_disabled: bool,
    disabled_weight_ok: bool,
    disabled_provider_ok: bool,
    specs_declare_atomic_commands: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContractCase {
    LogicalRoundTrips,
    UniqueConflict,
    CheckConstraint,
    ForeignKeyConstraint,
    TransactionCommit,
    TransactionRollback,
    GeneratedId,
    TriggerEffect,
    AccountContract,
    Capabilities,
    DatabaseClock,
}

impl ContractCase {
    const ALL: &'static [Self] = &[
        Self::LogicalRoundTrips,
        Self::UniqueConflict,
        Self::CheckConstraint,
        Self::ForeignKeyConstraint,
        Self::TransactionCommit,
        Self::TransactionRollback,
        Self::GeneratedId,
        Self::TriggerEffect,
        Self::AccountContract,
        Self::Capabilities,
        Self::DatabaseClock,
    ];
}

/// The reusable suite boundary. A future PostgreSQL fixture implements this
/// trait and runs the same `run_case` assertions; only the SQLite fixture
/// below touches a driver or dialect SQL.
trait ContractFixture: Send + Sync {
    fn backend(&self) -> BackendKind;
    fn capabilities(&self) -> PersistenceCapabilities;
    fn round_trip(
        &self,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<LogicalValue, PersistenceError>>;
    fn duplicate_key(&self, key: String) -> BoxFuture<'_, Result<(), PersistenceError>>;
    fn check_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>>;
    fn foreign_key_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>>;
    fn transaction_commit(
        &self,
        key: String,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<Option<LogicalValue>, PersistenceError>>;
    fn transaction_rollback(
        &self,
        key: String,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<Option<LogicalValue>, PersistenceError>>;
    fn generated_id(&self) -> BoxFuture<'_, Result<i64, PersistenceError>>;
    fn trigger_revision_bump(&self) -> BoxFuture<'_, Result<TriggerObservation, PersistenceError>>;
    fn account_contract(&self) -> BoxFuture<'_, Result<AccountObservation, PersistenceError>>;
    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>>;
}

const PROBE_SETUP: &str = "PRAGMA foreign_keys = ON;
CREATE TEMP TABLE IF NOT EXISTS contract_probe (
    key TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    int_value INTEGER,
    real_value REAL,
    text_value TEXT,
    blob_value BLOB,
    bool_value INTEGER CHECK (bool_value IS NULL OR bool_value IN (0, 1)),
    timestamp_value TIMESTAMP
);
CREATE TEMP TABLE IF NOT EXISTS contract_unique (key TEXT PRIMARY KEY);
CREATE TEMP TABLE IF NOT EXISTS contract_check (value INTEGER NOT NULL CHECK (value >= 0));
CREATE TEMP TABLE IF NOT EXISTS contract_parent (id INTEGER PRIMARY KEY);
CREATE TEMP TABLE IF NOT EXISTS contract_child (
    id INTEGER PRIMARY KEY,
    parent_id INTEGER NOT NULL REFERENCES contract_parent(id)
);";

fn insert_probe(
    connection: &Connection,
    key: &str,
    value: &LogicalValue,
) -> Result<(), SqliteError> {
    match value {
        LogicalValue::Null => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind) VALUES (?1, 'null')",
                [key],
            )?;
        }
        LogicalValue::Integer(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, int_value) VALUES (?1, 'integer', ?2)",
                params![key, value],
            )?;
        }
        LogicalValue::Real(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, real_value) VALUES (?1, 'real', ?2)",
                params![key, value],
            )?;
        }
        LogicalValue::Text(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, text_value) VALUES (?1, 'text', ?2)",
                params![key, value],
            )?;
        }
        LogicalValue::Blob(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, blob_value) VALUES (?1, 'blob', ?2)",
                params![key, value],
            )?;
        }
        LogicalValue::Boolean(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, bool_value) VALUES (?1, 'boolean', ?2)",
                params![key, i64::from(*value)],
            )?;
        }
        LogicalValue::Timestamp(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, timestamp_value) \
                 VALUES (?1, 'timestamp', ?2)",
                params![key, value.unix_micros()],
            )?;
        }
        LogicalValue::Json(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, text_value) VALUES (?1, 'json', ?2)",
                params![key, value],
            )?;
        }
    }
    Ok(())
}

fn load_probe_row(connection: &Connection, key: &str) -> Result<Option<LogicalValue>, SqliteError> {
    let row = connection
        .query_row(
            "SELECT kind, int_value, real_value, text_value, blob_value, bool_value, \
                    timestamp_value FROM contract_probe WHERE key = ?1",
            [key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<f64>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<Vec<u8>>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((kind, integer, real, text, blob, boolean, timestamp)) = row else {
        return Ok(None);
    };
    let value = match kind.as_str() {
        "null" => LogicalValue::Null,
        "integer" => LogicalValue::Integer(integer.ok_or(SqliteError::InvalidQuery)?),
        "real" => LogicalValue::Real(real.ok_or(SqliteError::InvalidQuery)?),
        "text" => LogicalValue::Text(text.ok_or(SqliteError::InvalidQuery)?),
        "blob" => LogicalValue::Blob(blob.ok_or(SqliteError::InvalidQuery)?),
        "boolean" => LogicalValue::Boolean(boolean.ok_or(SqliteError::InvalidQuery)? != 0),
        "timestamp" => LogicalValue::Timestamp(UtcTimestamp::from_unix_micros(
            timestamp.ok_or(SqliteError::InvalidQuery)?,
        )),
        "json" => LogicalValue::Json(text.ok_or(SqliteError::InvalidQuery)?),
        _ => return Err(SqliteError::InvalidQuery),
    };
    Ok(Some(value))
}

struct SqliteFixture {
    database: Database,
    persistence: SqlitePersistence,
    counter: AtomicU64,
}

impl SqliteFixture {
    async fn new() -> Self {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("contract fixture database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("contract fixture migrations apply");
        database
            .call(|connection| connection.execute_batch(PROBE_SETUP))
            .await
            .expect("contract fixture probe schema applies");
        let persistence = SqlitePersistence::new(&database);
        Self {
            database,
            persistence,
            counter: AtomicU64::new(0),
        }
    }

    fn next_key(&self, prefix: &str) -> String {
        let value = self.counter.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{value}")
    }

    async fn load_probe(&self, key: String) -> Result<Option<LogicalValue>, PersistenceError> {
        self.database
            .call(move |connection| load_probe_row(connection, &key))
            .await
            .map_err(PersistenceError::from_database_error)
    }
}

impl ContractFixture for SqliteFixture {
    fn backend(&self) -> BackendKind {
        self.persistence.backend()
    }

    fn capabilities(&self) -> PersistenceCapabilities {
        self.persistence.capabilities()
    }

    fn round_trip(
        &self,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<LogicalValue, PersistenceError>> {
        let key = self.next_key("round-trip");
        Box::pin(async move {
            let loaded = self
                .database
                .call(move |connection| {
                    insert_probe(connection, &key, &value)?;
                    load_probe_row(connection, &key)
                })
                .await
                .map_err(PersistenceError::from_database_error)?
                .ok_or(PersistenceError::NotFound {
                    entity: "contract probe value",
                })?;
            Ok(loaded)
        })
    }

    fn duplicate_key(&self, key: String) -> BoxFuture<'_, Result<(), PersistenceError>> {
        Box::pin(async move {
            self.database
                .with_transaction(move |connection| {
                    connection.execute("INSERT INTO contract_unique (key) VALUES (?1)", [&key])?;
                    connection.execute("INSERT INTO contract_unique (key) VALUES (?1)", [&key])?;
                    Ok(())
                })
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn check_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>> {
        Box::pin(async move {
            self.database
                .with_transaction(|connection| {
                    connection.execute("INSERT INTO contract_check (value) VALUES (-1)", [])?;
                    Ok(())
                })
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn foreign_key_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>> {
        Box::pin(async move {
            self.database
                .with_transaction(|connection| {
                    connection.execute(
                        "INSERT INTO contract_child (id, parent_id) VALUES (1, 99999)",
                        [],
                    )?;
                    Ok(())
                })
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn transaction_commit(
        &self,
        key: String,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<Option<LogicalValue>, PersistenceError>> {
        Box::pin(async move {
            self.database
                .with_transaction({
                    let value = value.clone();
                    let key = key.clone();
                    move |connection| {
                        insert_probe(connection, &key, &value)?;
                        Ok(())
                    }
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            self.load_probe(key).await
        })
    }

    fn transaction_rollback(
        &self,
        key: String,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<Option<LogicalValue>, PersistenceError>> {
        Box::pin(async move {
            let _ = self
                .database
                .with_transaction({
                    let value = value.clone();
                    let key = key.clone();
                    move |connection| {
                        insert_probe(connection, &key, &value)?;
                        connection.query_row(
                            "SELECT value FROM contract_rollback_missing_table",
                            [],
                            |row| row.get::<_, i64>(0),
                        )?;
                        Ok(())
                    }
                })
                .await;
            self.load_probe(key).await
        })
    }

    fn generated_id(&self) -> BoxFuture<'_, Result<i64, PersistenceError>> {
        Box::pin(async move {
            let account = AccountConfig::new("contract-generated", "CONTRACT_GENERATED_KEY");
            let ids = self
                .persistence
                .account_operations()
                .sync_from_config(vec![account])
                .await?;
            let (_, id) = ids.first().ok_or(PersistenceError::NotFound {
                entity: "generated account id",
            })?;
            Ok(*id)
        })
    }

    fn trigger_revision_bump(&self) -> BoxFuture<'_, Result<TriggerObservation, PersistenceError>> {
        Box::pin(async move {
            self.database
                .call(|connection| {
                    let before = connection.query_row(
                        "SELECT revision FROM public_site_state WHERE singleton = 1",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?;
                    connection.execute(
                        "UPDATE public_site_state SET stats_enabled = stats_enabled \
                         WHERE singleton = 1",
                        [],
                    )?;
                    let after = connection.query_row(
                        "SELECT revision FROM public_site_state WHERE singleton = 1",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?;
                    Ok(TriggerObservation { before, after })
                })
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn account_contract(&self) -> BoxFuture<'_, Result<AccountObservation, PersistenceError>> {
        Box::pin(async move {
            let operations = self.persistence.account_operations();
            let enabled_spec = operations.spec(AccountOperation::GetByName);
            let sync_spec = operations.spec(AccountOperation::SyncFromConfig);
            let specs_declare_atomic_commands = enabled_spec.kind == OperationKind::Read
                && enabled_spec.concurrency == ConcurrencyRequirement::SnapshotRead
                && sync_spec.kind == OperationKind::Command
                && matches!(
                    sync_spec.concurrency,
                    ConcurrencyRequirement::AtomicCommand {
                        locking: LockingRequirement::SerializedTransaction,
                        constraints,
                    } if !constraints.is_empty()
                );

            let enabled = AccountConfig::new("contract-enabled", "CONTRACT_ENABLED_KEY");
            let mut disabled = AccountConfig::new("contract-disabled", "CONTRACT_DISABLED_KEY");
            disabled.enabled = false;
            disabled.weight = 2.5;
            disabled.provider_id = "contract-provider".to_owned();
            let ids = operations.sync_from_config(vec![enabled, disabled]).await?;
            let enabled_id = ids
                .iter()
                .find(|(name, _)| name == "contract-enabled")
                .map(|(_, id)| *id)
                .ok_or(PersistenceError::NotFound {
                    entity: "contract-enabled account",
                })?;
            let disabled_id = ids
                .iter()
                .find(|(name, _)| name == "contract-disabled")
                .map(|(_, id)| *id)
                .ok_or(PersistenceError::NotFound {
                    entity: "contract-disabled account",
                })?;
            let enabled_account = operations.get_by_name("contract-enabled").await?;
            let disabled_account = operations.get_by_name("contract-disabled").await?;
            let enabled_only = operations
                .list_enabled()
                .await?
                .into_iter()
                .map(|account| account.name)
                .collect::<Vec<_>>();
            let all_after_sync = operations
                .list_all()
                .await?
                .into_iter()
                .map(|account| account.name)
                .collect::<Vec<_>>();
            operations.sync_from_config(Vec::new()).await?;
            let enabled_after_empty = operations.list_enabled().await?.len();
            let all_after_empty = operations.list_all().await?.len();

            Ok(AccountObservation {
                enabled_id,
                disabled_id,
                enabled_only,
                all_after_sync,
                enabled_after_empty,
                all_after_empty,
                enabled_account_reads_back: enabled_account.is_some_and(|account| {
                    account.api_key_env == "CONTRACT_ENABLED_KEY"
                        && account.enabled
                        && account.provider_id == "opencode-go"
                }),
                disabled_account_reads_back: disabled_account.is_some(),
                disabled_is_disabled: disabled_account
                    .as_ref()
                    .is_some_and(|account| !account.enabled),
                disabled_weight_ok: disabled_account
                    .as_ref()
                    .is_some_and(|account| (account.weight - 2.5).abs() < f64::EPSILON),
                disabled_provider_ok: disabled_account
                    .as_ref()
                    .is_some_and(|account| account.provider_id == "contract-provider"),
                specs_declare_atomic_commands,
            })
        })
    }

    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>> {
        self.persistence.database_now()
    }
}

async fn run_case<F: ContractFixture>(fixture: &F, case: ContractCase) -> Result<(), String> {
    match case {
        ContractCase::LogicalRoundTrips => {
            let values = [
                LogicalValue::Null,
                LogicalValue::Integer(0),
                LogicalValue::Integer(i64::MIN),
                LogicalValue::Integer(i64::MAX),
                LogicalValue::Real(1.25),
                LogicalValue::Text(String::new()),
                LogicalValue::Text("plain text".to_owned()),
                LogicalValue::Blob(vec![0, 1, 127, 255]),
                LogicalValue::Boolean(false),
                LogicalValue::Boolean(true),
                LogicalValue::Timestamp(UtcTimestamp::from_unix_micros(1_700_000_000_123_456)),
                LogicalValue::Json("{\"a\":1}".to_owned()),
            ];
            for value in values {
                let round_tripped = fixture
                    .round_trip(value.clone())
                    .await
                    .map_err(|error| format!("round trip {value:?} failed: {error}"))?;
                if round_tripped != value {
                    return Err(format!(
                        "round trip mismatch: {value:?} became {round_tripped:?}"
                    ));
                }
            }
            Ok(())
        }
        ContractCase::UniqueConflict => {
            match fixture.duplicate_key("contract-dup".to_owned()).await {
                Ok(()) => Err("duplicate key was accepted".to_owned()),
                Err(error) if error.is_conflict() => Ok(()),
                Err(error) => Err(format!("duplicate key returned wrong error: {error}")),
            }
        }
        ContractCase::CheckConstraint => match fixture.check_violation().await {
            Ok(()) => Err("CHECK violation was accepted".to_owned()),
            Err(PersistenceError::Constraint { .. }) => Ok(()),
            Err(error) => Err(format!("CHECK violation returned wrong error: {error}")),
        },
        ContractCase::ForeignKeyConstraint => match fixture.foreign_key_violation().await {
            Ok(()) => Err("foreign-key violation was accepted".to_owned()),
            Err(PersistenceError::Constraint { .. }) => Ok(()),
            Err(error) => Err(format!(
                "foreign-key violation returned wrong error: {error}"
            )),
        },
        ContractCase::TransactionCommit => {
            let value = LogicalValue::Text("committed".to_owned());
            let loaded = fixture
                .transaction_commit("contract-commit".to_owned(), value.clone())
                .await
                .map_err(|error| format!("transaction commit failed: {error}"))?;
            if loaded.as_ref() != Some(&value) {
                return Err(format!("committed transaction did not persist: {loaded:?}"));
            }
            Ok(())
        }
        ContractCase::TransactionRollback => {
            let loaded = fixture
                .transaction_rollback(
                    "contract-rollback".to_owned(),
                    LogicalValue::Text("rolled back".to_owned()),
                )
                .await
                .map_err(|error| format!("transaction rollback failed: {error}"))?;
            if loaded.is_some() {
                return Err(format!("rolled-back transaction persisted: {loaded:?}"));
            }
            Ok(())
        }
        ContractCase::GeneratedId => {
            let id = fixture
                .generated_id()
                .await
                .map_err(|error| format!("generated id failed: {error}"))?;
            if id <= 0 {
                return Err(format!("generated id was not positive: {id}"));
            }
            Ok(())
        }
        ContractCase::TriggerEffect => {
            let observation = fixture
                .trigger_revision_bump()
                .await
                .map_err(|error| format!("trigger observation failed: {error}"))?;
            if observation.after != observation.before + 1 {
                return Err(format!(
                    "revision trigger did not increment by one: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::AccountContract => {
            let observation = fixture
                .account_contract()
                .await
                .map_err(|error| format!("account contract failed: {error}"))?;
            if observation.enabled_id <= 0 || observation.disabled_id <= 0 {
                return Err(format!("account ids were not positive: {observation:?}"));
            }
            if observation.enabled_only != vec!["contract-enabled".to_owned()] {
                return Err(format!(
                    "enabled account list was wrong: {:?}",
                    observation.enabled_only
                ));
            }
            if !observation
                .all_after_sync
                .contains(&"contract-enabled".to_owned())
                || !observation
                    .all_after_sync
                    .contains(&"contract-disabled".to_owned())
            {
                return Err(format!(
                    "all account list missed a synced account: {:?}",
                    observation.all_after_sync
                ));
            }
            if observation.enabled_after_empty != 0 || observation.all_after_empty < 2 {
                return Err(format!(
                    "empty config did not disable accounts: {observation:?}"
                ));
            }
            if !observation.enabled_account_reads_back
                || !observation.disabled_account_reads_back
                || !observation.disabled_is_disabled
                || !observation.disabled_weight_ok
                || !observation.disabled_provider_ok
                || !observation.specs_declare_atomic_commands
            {
                return Err(format!("account observation mismatch: {observation:?}"));
            }
            Ok(())
        }
        ContractCase::Capabilities => {
            let capabilities = fixture.capabilities();
            if capabilities.backend != fixture.backend() || !capabilities.database_clock {
                return Err(format!(
                    "capabilities disagreed with backend: {capabilities:?}"
                ));
            }
            Ok(())
        }
        ContractCase::DatabaseClock => {
            let before = UtcTimestamp::now();
            let database_now = fixture
                .database_now()
                .await
                .map_err(|error| format!("database clock failed: {error}"))?;
            let after = UtcTimestamp::now();
            if database_now.unix_seconds() < before.unix_seconds() - 1
                || database_now.unix_seconds() > after.unix_seconds() + 1
            {
                return Err(format!(
                    "database clock {database_now:?} fell outside [{before:?}, {after:?}]"
                ));
            }
            Ok(())
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_contract_suite_runs_every_case() {
    for case in ContractCase::ALL {
        let fixture = SqliteFixture::new().await;
        run_case(&fixture, *case)
            .await
            .unwrap_or_else(|error| panic!("{case:?} failed: {error}"));
    }
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_contract_exposes_expected_capabilities_and_specs() {
    let fixture = SqliteFixture::new().await;
    assert_eq!(fixture.backend(), BackendKind::Sqlite);
    assert_eq!(fixture.capabilities().backend, BackendKind::Sqlite);
    assert!(fixture.capabilities().sqlite_maintenance);
    assert!(!fixture.capabilities().shared_coordination);
    assert!(fixture.capabilities().database_clock);

    let persistence = SqlitePersistence::new(&fixture.database);
    let accounts = persistence.account_operations();
    let sync = accounts.spec(AccountOperation::SyncFromConfig);
    assert_eq!(sync.kind, OperationKind::Command);
    assert!(matches!(
        sync.concurrency,
        ConcurrencyRequirement::AtomicCommand {
            locking: LockingRequirement::SerializedTransaction,
            ..
        }
    ));
    assert_eq!(
        accounts.spec(AccountOperation::ListAll).concurrency,
        ConcurrencyRequirement::SnapshotRead
    );
}

#[tokio::test(flavor = "current_thread")]
async fn fixed_clock_and_utc_window_boundaries_are_explicit() {
    let start = UtcTimestamp::from_unix_seconds(1_700_000_000);
    let end = UtcTimestamp::from_unix_seconds(1_700_000_060);
    let window = UtcWindow::new(start, end).expect("non-empty window");
    assert!(window.contains(start));
    assert!(window.contains(UtcTimestamp::from_unix_micros(end.unix_micros() - 1)));
    assert!(!window.contains(end));
    assert!(!window.contains(UtcTimestamp::from_unix_micros(start.unix_micros() - 1)));
    assert!(UtcWindow::new(end, start).is_err());
    assert!(UtcWindow::new(start, start).is_err());

    let clock = FixedClock::new(start);
    assert_eq!(eggpool::db::Clock::now_utc(&clock), start);
    clock.set(end);
    assert_eq!(eggpool::db::Clock::now_utc(&clock), end);
}

struct BrokenFixture {
    inner: SqliteFixture,
}

impl ContractFixture for BrokenFixture {
    fn backend(&self) -> BackendKind {
        self.inner.backend()
    }

    fn capabilities(&self) -> PersistenceCapabilities {
        self.inner.capabilities()
    }

    fn round_trip(
        &self,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<LogicalValue, PersistenceError>> {
        Box::pin(async move {
            let _ = value;
            Ok(LogicalValue::Null)
        })
    }

    fn duplicate_key(&self, key: String) -> BoxFuture<'_, Result<(), PersistenceError>> {
        self.inner.duplicate_key(key)
    }

    fn check_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>> {
        self.inner.check_violation()
    }

    fn foreign_key_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>> {
        self.inner.foreign_key_violation()
    }

    fn transaction_commit(
        &self,
        key: String,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<Option<LogicalValue>, PersistenceError>> {
        self.inner.transaction_commit(key, value)
    }

    fn transaction_rollback(
        &self,
        key: String,
        value: LogicalValue,
    ) -> BoxFuture<'_, Result<Option<LogicalValue>, PersistenceError>> {
        self.inner.transaction_rollback(key, value)
    }

    fn generated_id(&self) -> BoxFuture<'_, Result<i64, PersistenceError>> {
        self.inner.generated_id()
    }

    fn trigger_revision_bump(&self) -> BoxFuture<'_, Result<TriggerObservation, PersistenceError>> {
        self.inner.trigger_revision_bump()
    }

    fn account_contract(&self) -> BoxFuture<'_, Result<AccountObservation, PersistenceError>> {
        self.inner.account_contract()
    }

    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>> {
        self.inner.database_now()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn deliberately_broken_fixture_fails_the_reused_suite() {
    let broken = BrokenFixture {
        inner: SqliteFixture::new().await,
    };
    let error = run_case(&broken, ContractCase::LogicalRoundTrips)
        .await
        .expect_err("broken adapter must fail the logical round-trip case");
    assert!(error.contains("round trip mismatch"), "{error}");
}
