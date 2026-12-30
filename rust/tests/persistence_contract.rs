use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::pin::Pin;
#[cfg(feature = "postgres")]
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

#[cfg(feature = "postgres")]
use eggpool::db::AccountOperations;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    billing::{BillingError, ledger, payments, tariff},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    coordinator::{
        DurableFinalizer, FinalizationData, FinalizationOutcome, PublicationInput,
        PublicationOutcome, PublicationService,
    },
    db::{
        Account, AccountConfig, AccountOperation, BackendKind, CatalogModelWrite,
        CatalogPersistenceBatch, CatalogRepository, ConcurrencyRequirement, Database,
        DatabaseConfig, FixedClock, LockingRequirement, MigrationRunner, OperationKind,
        OperationSpec, Persistence, PersistenceCapabilities, PersistenceCapability,
        PersistenceError, RetentionCleanupPolicy, SqlitePersistence, UsageRollupRepository,
        UsageWindowRepository, UtcTimestamp, UtcWindow,
        sql::{self, OptionalExtension as SqlOptionalExtension},
    },
    email::{EmailError, MailFuture, Mailer, OutboundMessage},
    health::{
        AccountBackoffRecord, AccountBackoffRepository, BackoffReason, EvidenceProvenance,
        HealthHydrationError, HealthManager, ModelQuarantine, ModelQuarantineRepository,
        QuarantineEntry, QuarantineState, hydrate_generation_health,
    },
    identity::{self, AuthenticatedPrincipal, IdentityError, PrincipalKind},
    model_policy::{ModelPolicyService, ProfileRateTier},
    personal_upstream::{self, GrantEffect},
    quota::{AccountQuota, QuotaEstimator},
    registration::{RegisterOutcome, RegistrationError, RegistrationService, RegistrationThrottle},
    reload::ReloadResultCategory,
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter, SelectionClaim},
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    web_session,
};
use tokio::sync::mpsc;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IdentityConstraintObservation {
    duplicate_refused: bool,
    users_after: i64,
    admin_audit_delta: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TokenConsumptionObservation {
    first_attempt_succeeded: bool,
    replay_rejected: bool,
    users_after: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SessionRevocationObservation {
    issued_session_authenticated: bool,
    revoked_session_rejected: bool,
    user_revocation_rejected_session: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ModelPolicyObservation {
    revision_advanced: bool,
    stored_change_reflected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuditAtomicityObservation {
    mutation_failed: bool,
    target_state_unchanged: bool,
    admin_audit_unchanged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReloadAtomicityObservation {
    update_aborted: bool,
    generation_unchanged: bool,
    persisted_accounts_unchanged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DoublePostingObservation {
    first_applied: bool,
    replayed: bool,
    posting_count: i64,
    balance_microdollars: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConflictingReplayObservation {
    conflict_refused: bool,
    balance_unchanged: bool,
    posting_count_unchanged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InsufficientFundsObservation {
    floor_refused: bool,
    balance_microdollars: i64,
    posting_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ShortfallObservation {
    finalized: bool,
    split_settled: bool,
    shortfall_microdollars: i64,
    balance_nonnegative: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PlanPeriodUniquenessObservation {
    second_period_refused: bool,
    posting_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HoldReleaseObservation {
    split_state: String,
    balance_unchanged: bool,
    posting_count_unchanged: bool,
    posting_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SettlementReplayObservation {
    first_transitioned: bool,
    replay_not_transitioned: bool,
    settlement_count: i64,
    posting_count: i64,
    balance_unchanged_after_replay: bool,
    split_settled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReservationReleaseObservation {
    transitioned: bool,
    reservation_status: String,
    request_still_pending: bool,
    attempt_completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PersonalGrantUniquenessObservation {
    first_saved: bool,
    second_saved: bool,
    stored_deny: bool,
    grant_rows: i64,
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

struct ContractMailer {
    sender: mpsc::UnboundedSender<OutboundMessage>,
}

impl Mailer for ContractMailer {
    fn send<'a>(&'a self, message: &'a OutboundMessage) -> MailFuture<'a> {
        Box::pin(async move {
            self.sender
                .send(message.clone())
                .map_err(|_| EmailError::Delivery)
        })
    }
}

fn contract_token_from_message(message: &OutboundMessage) -> Option<String> {
    let body = message.body();
    let start = body.find("token=")? + "token=".len();
    let token = body[start..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect::<String>();
    (token.len() == 64).then_some(token)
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
    OwnedOperationContracts,
    UniqueIdentityConstraints,
    SingleUseTokenConsumption,
    SessionRevocation,
    ModelPolicyRevision,
    AuditAtomicity,
    ReloadUpdateAtomicity,
    DoublePosting,
    ConflictingReplay,
    InsufficientFunds,
    ShortfallDurability,
    PlanPeriodUniqueness,
    HoldRelease,
    SettlementReplay,
    ReservationRelease,
    PersonalGrantUniqueness,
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
        Self::OwnedOperationContracts,
        Self::UniqueIdentityConstraints,
        Self::SingleUseTokenConsumption,
        Self::SessionRevocation,
        Self::ModelPolicyRevision,
        Self::AuditAtomicity,
        Self::ReloadUpdateAtomicity,
        Self::DoublePosting,
        Self::ConflictingReplay,
        Self::InsufficientFunds,
        Self::ShortfallDurability,
        Self::PlanPeriodUniqueness,
        Self::HoldRelease,
        Self::SettlementReplay,
        Self::ReservationRelease,
        Self::PersonalGrantUniqueness,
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
    fn account_operation_spec(&self, operation: AccountOperation) -> OperationSpec;
    fn unique_identity_constraints(
        &self,
    ) -> BoxFuture<'_, Result<IdentityConstraintObservation, PersistenceError>>;
    fn single_use_token_consumption(
        &self,
    ) -> BoxFuture<'_, Result<TokenConsumptionObservation, PersistenceError>>;
    fn session_revocation(
        &self,
    ) -> BoxFuture<'_, Result<SessionRevocationObservation, PersistenceError>>;
    fn model_policy_revision(
        &self,
    ) -> BoxFuture<'_, Result<ModelPolicyObservation, PersistenceError>>;
    fn audit_atomicity(&self)
    -> BoxFuture<'_, Result<AuditAtomicityObservation, PersistenceError>>;
    fn reload_update_atomicity(
        &self,
    ) -> BoxFuture<'_, Result<ReloadAtomicityObservation, PersistenceError>>;
    fn double_posting(&self) -> BoxFuture<'_, Result<DoublePostingObservation, PersistenceError>>;
    fn conflicting_replay(
        &self,
    ) -> BoxFuture<'_, Result<ConflictingReplayObservation, PersistenceError>>;
    fn insufficient_funds(
        &self,
    ) -> BoxFuture<'_, Result<InsufficientFundsObservation, PersistenceError>>;
    fn shortfall_durability(&self)
    -> BoxFuture<'_, Result<ShortfallObservation, PersistenceError>>;
    fn plan_period_uniqueness(
        &self,
    ) -> BoxFuture<'_, Result<PlanPeriodUniquenessObservation, PersistenceError>>;
    fn hold_release(&self) -> BoxFuture<'_, Result<HoldReleaseObservation, PersistenceError>>;
    fn settlement_replay(
        &self,
    ) -> BoxFuture<'_, Result<SettlementReplayObservation, PersistenceError>>;
    fn reservation_release(
        &self,
    ) -> BoxFuture<'_, Result<ReservationReleaseObservation, PersistenceError>>;
    fn personal_grant_uniqueness(
        &self,
    ) -> BoxFuture<'_, Result<PersonalGrantUniquenessObservation, PersistenceError>>;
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
    connection: &sql::Connection<'_>,
    key: &str,
    value: &LogicalValue,
) -> sql::Result<()> {
    match value {
        LogicalValue::Null => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind) VALUES (?1, 'null')",
                sql::params![key],
            )?;
        }
        LogicalValue::Integer(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, int_value) VALUES (?1, 'integer', ?2)",
                sql::params![key, *value],
            )?;
        }
        LogicalValue::Real(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, real_value) VALUES (?1, 'real', ?2)",
                sql::params![key, *value],
            )?;
        }
        LogicalValue::Text(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, text_value) VALUES (?1, 'text', ?2)",
                sql::params![key, value],
            )?;
        }
        LogicalValue::Blob(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, blob_value) VALUES (?1, 'blob', ?2)",
                sql::params![key, value],
            )?;
        }
        LogicalValue::Boolean(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, bool_value) VALUES (?1, 'boolean', ?2)",
                sql::params![key, *value],
            )?;
        }
        LogicalValue::Timestamp(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, timestamp_value) \
                 VALUES (?1, 'timestamp', ?2)",
                sql::params![key, value.unix_micros()],
            )?;
        }
        LogicalValue::Json(value) => {
            connection.execute(
                "INSERT INTO contract_probe (key, kind, text_value) VALUES (?1, 'json', ?2)",
                sql::params![key, value],
            )?;
        }
    }
    Ok(())
}

fn load_probe_row(
    connection: &sql::Connection<'_>,
    key: &str,
) -> sql::Result<Option<LogicalValue>> {
    let row = connection
        .query_row(
            "SELECT kind, int_value, real_value, text_value, blob_value, bool_value, \
                    timestamp_value FROM contract_probe WHERE key = ?1",
            sql::params![key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<f64>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<Vec<u8>>>(4)?,
                    row.get::<_, Option<bool>>(5)?,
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
        "integer" => LogicalValue::Integer(integer.ok_or(sql::Error::InvalidQuery)?),
        "real" => LogicalValue::Real(real.ok_or(sql::Error::InvalidQuery)?),
        "text" => LogicalValue::Text(text.ok_or(sql::Error::InvalidQuery)?),
        "blob" => LogicalValue::Blob(blob.ok_or(sql::Error::InvalidQuery)?),
        "boolean" => LogicalValue::Boolean(boolean.ok_or(sql::Error::InvalidQuery)?),
        "timestamp" => LogicalValue::Timestamp(UtcTimestamp::from_unix_micros(
            timestamp.ok_or(sql::Error::InvalidQuery)?,
        )),
        "json" => LogicalValue::Json(text.ok_or(sql::Error::InvalidQuery)?),
        _ => return Err(sql::Error::InvalidQuery),
    };
    Ok(Some(value))
}

struct SqliteFixture {
    database: Database,
    persistence: SqlitePersistence,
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
        }
    }
}

const CONTRACT_PROBE_SETUP: &str = r#"
CREATE TABLE IF NOT EXISTS contract_probe (
    key TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    int_value BIGINT,
    real_value DOUBLE PRECISION,
    text_value TEXT,
    blob_value BYTEA,
    bool_value BOOLEAN,
    timestamp_value BIGINT
);
CREATE TABLE IF NOT EXISTS contract_unique (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS contract_check (value BIGINT NOT NULL CHECK (value >= 0));
CREATE TABLE IF NOT EXISTS contract_parent (id BIGINT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS contract_child (
    id BIGINT PRIMARY KEY,
    parent_id BIGINT NOT NULL REFERENCES contract_parent(id)
);
"#;

struct ContractDatabaseFixture {
    database: Database,
    persistence: Box<dyn Persistence>,
    counter: AtomicU64,
}

impl ContractDatabaseFixture {
    async fn initialize(database: Database, persistence: Box<dyn Persistence>) -> Self {
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("contract fixture migrations apply");
        if database.backend() == BackendKind::Sqlite {
            database
                .sql_call(|connection| connection.execute_batch("PRAGMA foreign_keys = ON;"))
                .await
                .expect("SQLite contract probe foreign keys enable");
        }
        database
            .sql_call(|connection| connection.execute_batch(CONTRACT_PROBE_SETUP))
            .await
            .expect("contract fixture probe schema applies");
        Self {
            database,
            persistence,
            counter: AtomicU64::new(0),
        }
    }

    async fn sqlite() -> Self {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("contract fixture database opens");
        let persistence: Box<dyn Persistence> = Box::new(SqlitePersistence::new(&database));
        Self::initialize(database, persistence).await
    }

    #[cfg(feature = "postgres")]
    async fn postgres() -> Self {
        let url_env = std::env::var("EGGPOOL_TEST_POSTGRES_URL_ENV")
            .expect("PostgreSQL worker receives a fixture-specific URL variable name");
        let database = Database::open(postgres_fixture_config(url_env))
            .await
            .expect("PostgreSQL contract fixture database opens");
        let persistence: Box<dyn Persistence> = Box::new(PostgresTestPersistence::new(&database));
        Self::initialize(database, persistence).await
    }

    fn backend(&self) -> BackendKind {
        self.persistence.backend()
    }

    fn capabilities(&self) -> PersistenceCapabilities {
        self.persistence.capabilities()
    }

    fn next_key(&self, prefix: &str) -> String {
        let value = self.counter.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{value}")
    }

    async fn load_probe(&self, key: String) -> Result<Option<LogicalValue>, PersistenceError> {
        self.database
            .sql_call(move |connection| load_probe_row(connection, &key))
            .await
            .map_err(PersistenceError::from_database_error)
    }

    async fn scalar_i64(&self, sql_text: &'static str) -> Result<i64, PersistenceError> {
        self.database
            .sql_call(move |connection| {
                connection.query_row(sql_text, sql::params![], |row| row.get(0))
            })
            .await
            .map_err(PersistenceError::from_database_error)
    }

    async fn install_audit_failure_trigger(&self) -> Result<(), PersistenceError> {
        let trigger = match self.backend() {
            BackendKind::Sqlite => {
                r#"CREATE TRIGGER contract_reject_disable_audit
                BEFORE INSERT ON user_admin_audit WHEN NEW.action = 'disable_user'
                BEGIN SELECT RAISE(ABORT, 'injected audit write failure'); END;"#
            }
            BackendKind::PostgreSql => {
                r#"CREATE OR REPLACE FUNCTION contract_reject_disable_audit_fn()
                RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN
                    IF NEW.action = 'disable_user' THEN
                        RAISE EXCEPTION 'injected audit write failure';
                    END IF;
                    RETURN NEW;
                END;
                $$;
                CREATE TRIGGER contract_reject_disable_audit
                BEFORE INSERT ON user_admin_audit FOR EACH ROW
                EXECUTE FUNCTION contract_reject_disable_audit_fn();"#
            }
        }
        .to_owned();
        self.database
            .sql_call(move |connection| connection.execute_batch(&trigger))
            .await
            .map_err(PersistenceError::from_database_error)
    }

    async fn install_reload_failure_trigger(&self) -> Result<(), PersistenceError> {
        let trigger = match self.backend() {
            BackendKind::Sqlite => {
                r#"CREATE TRIGGER contract_reject_reload_account
                BEFORE INSERT ON accounts WHEN NEW.name = 'contract-two'
                BEGIN SELECT RAISE(ABORT, 'injected reload write failure'); END;"#
            }
            BackendKind::PostgreSql => {
                r#"CREATE OR REPLACE FUNCTION contract_reject_reload_account_fn()
                RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN
                    IF NEW.name = 'contract-two' THEN
                        RAISE EXCEPTION 'injected reload write failure';
                    END IF;
                    RETURN NEW;
                END;
                $$;
                CREATE TRIGGER contract_reject_reload_account
                BEFORE INSERT ON accounts FOR EACH ROW
                EXECUTE FUNCTION contract_reject_reload_account_fn();"#
            }
        }
        .to_owned();
        self.database
            .sql_call(move |connection| connection.execute_batch(&trigger))
            .await
            .map_err(PersistenceError::from_database_error)
    }
}

#[cfg(feature = "postgres")]
struct PostgresTestPersistence {
    database: Database,
    accounts: PostgresTestAccountOperations,
}

#[cfg(feature = "postgres")]
impl PostgresTestPersistence {
    fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
            accounts: PostgresTestAccountOperations {
                repository: eggpool::db::AccountRepository::new(database),
            },
        }
    }
}

#[cfg(feature = "postgres")]
struct PostgresTestAccountOperations {
    repository: eggpool::db::AccountRepository,
}

#[cfg(feature = "postgres")]
impl AccountOperations for PostgresTestAccountOperations {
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

#[cfg(feature = "postgres")]
impl Persistence for PostgresTestPersistence {
    fn backend(&self) -> BackendKind {
        BackendKind::PostgreSql
    }

    fn capabilities(&self) -> PersistenceCapabilities {
        PersistenceCapabilities::postgresql()
    }

    fn account_operations(&self) -> &dyn AccountOperations {
        &self.accounts
    }

    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>> {
        Box::pin(async move {
            let seconds = self
                .database
                .sql_call(|connection| {
                    connection.query_row(
                        "SELECT FLOOR(EXTRACT(EPOCH FROM clock_timestamp()))::bigint",
                        sql::params![],
                        |row| row.get::<_, i64>(0),
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            Ok(UtcTimestamp::from_unix_seconds(seconds))
        })
    }
}

#[cfg(feature = "postgres")]
static POSTGRES_SCHEMA_COUNTER: AtomicU64 = AtomicU64::new(0);

fn contract_credit_grant(
    account_id: &str,
    reference: &str,
    amount_microdollars: i64,
) -> payments::CreditGrantPayload {
    payments::CreditGrantPayload {
        reference: reference.to_owned(),
        account_id: account_id.to_owned(),
        amount_microdollars,
        purpose: "topup".to_owned(),
        plan_id: None,
        period_start: None,
        period_end: None,
    }
}

async fn seed_contract_user(database: &Database, user_id: &str, role: &str) {
    let user_id = user_id.to_owned();
    let role = role.to_owned();
    database
        .sql_call(move |connection| {
            connection.execute(
                "INSERT INTO users (id, username, normalized_username, role, password_hash, state) \
                 VALUES (?1, ?1, ?1, ?2, 'contract-hash', 'active')",
                sql::params![user_id, role],
            )?;
            Ok(())
        })
        .await
        .expect("contract user inserts");
}

async fn fund_contract_user(database: &Database, user_id: &str) {
    seed_contract_user(database, user_id, "member").await;
    let outcome = payments::apply_credit_grant(
        database,
        contract_credit_grant(user_id, "contract-opening-credit", 1_000_000),
        50_000_000,
    )
    .await
    .expect("contract opening credit applies");
    assert!(matches!(
        outcome,
        payments::GrantOutcome::Applied {
            credited_microdollars: 1_000_000,
            ..
        }
    ));
}

async fn install_contract_tariff(database: &Database) {
    tariff::set_path(
        database,
        tariff::TariffPrice {
            provider_id: "contract-provider".to_owned(),
            model_id: "contract-model".to_owned(),
            input_price: 1_000_000,
            output_price: 1_000_000,
            cache_read_price: 0,
            cache_write_price: 0,
            free: false,
        },
        "contract-admin",
    )
    .await
    .expect("contract tariff installs");
}

struct CoordinatorContractFixture {
    router: RoutingRouter,
}

async fn coordinator_contract_fixture(database: &Database) -> CoordinatorContractFixture {
    database
        .sql_call(|connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, 'contract-account', 'UNUSED', 1, 'contract-provider')",
                (),
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) \
                 VALUES ('contract-model', 'openai', 'contract-provider', 'resolved')",
                (),
            )?;
            Ok(())
        })
        .await
        .expect("coordinator contract rows insert");

    let mut config = Config::default();
    let mut provider = eggpool::config::ProviderConfig {
        id: "contract-provider".into(),
        base_url: "https://provider.invalid/v1".into(),
        protocols: vec!["openai".into()],
        auth: eggpool::config::ProviderAuthConfig {
            mode: "none".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(eggpool::config::AccountConfig {
        name: "contract-account".into(),
        ..Default::default()
    });
    config
        .providers
        .insert("contract-provider".into(), provider);
    config
        .validate()
        .expect("coordinator contract config validates");
    let registry = AccountRegistry::from_config(
        &config,
        &[Account {
            id: 1,
            name: "contract-account".into(),
            api_key_env: "UNUSED".into(),
            enabled: true,
            weight: 1.0,
            provider_id: "contract-provider".into(),
        }],
        &CredentialStore::default(),
    )
    .expect("coordinator contract registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider("contract-account", "contract-provider");
    let mut model = ModelInput::new("contract-model");
    model.protocol = Some("openai".into());
    model.protocol_source = Some("contract".into());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account(
            "contract-account",
            "contract-provider",
            &[model],
            true,
            true,
        )
        .expect("coordinator contract catalog model");
    let estimator = QuotaEstimator::new([AccountQuota::new("contract-account")]);
    let health = HealthManager::new();
    health.register_account(1, "contract-account");
    CoordinatorContractFixture {
        router: RoutingRouter::new(
            registry,
            catalog,
            estimator,
            Some(health),
            EligibilityPolicy::default(),
        ),
    }
}

fn contract_member_attribution(user_id: &str) -> eggpool::identity::RequestAttribution {
    AuthenticatedPrincipal {
        user_id: Some(user_id.to_owned()),
        credential_id: None,
        role: Some("member".to_owned()),
        scopes: vec!["inference".to_owned()],
        auth_epoch: Some(1),
        kind: PrincipalKind::BrowserSession,
    }
    .request_attribution()
}

async fn publish_contract_request(
    database: &Database,
    fixture: &CoordinatorContractFixture,
    proxy_request_id: &str,
    user_id: &str,
    accounting: bool,
) -> eggpool::coordinator::PublishedAttempt {
    let mut facts = RoutingRequestFacts::new("contract-model");
    facts.requested_protocol = Some("openai".to_owned());
    facts.client_protocol = Some("openai".to_owned());
    facts.projected_tokens = 42;
    let claim: SelectionClaim = fixture
        .router
        .select_and_claim(&facts, &BTreeSet::new())
        .await
        .expect("contract coordinator claim selects")
        .expect("contract coordinator candidate exists");
    let input = PublicationInput::new(proxy_request_id, "openai", "openai", false, 1);
    let outcome = PublicationService::new(database.clone())
        .with_accounting(accounting, None)
        .publish_attributed(claim, input, Some(contract_member_attribution(user_id)))
        .await
        .expect("contract coordinator publication succeeds");
    let PublicationOutcome::Published(published) = outcome else {
        panic!("contract coordinator request is newly published");
    };
    *published
}

impl ContractFixture for ContractDatabaseFixture {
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
                .sql_call(move |connection| {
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
                .sql_transaction_by_name("accounts.sync_from_config", move |connection| {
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
                .sql_transaction_by_name("accounts.sync_from_config", |connection| {
                    connection.execute("INSERT INTO contract_check (value) VALUES (-1)", ())?;
                    Ok(())
                })
                .await
                .map_err(PersistenceError::from_database_error)
        })
    }

    fn foreign_key_violation(&self) -> BoxFuture<'_, Result<(), PersistenceError>> {
        Box::pin(async move {
            self.database
                .sql_transaction_by_name("accounts.sync_from_config", |connection| {
                    connection.execute(
                        "INSERT INTO contract_child (id, parent_id) VALUES (1, 99999)",
                        (),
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
                .sql_transaction_by_name("accounts.sync_from_config", {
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
                .sql_transaction_by_name("accounts.sync_from_config", {
                    let value = value.clone();
                    let key = key.clone();
                    move |connection| {
                        insert_probe(connection, &key, &value)?;
                        connection.query_row(
                            "SELECT value FROM contract_rollback_missing_table",
                            (),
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
                .sql_call(|connection| {
                    let before = connection.query_row(
                        "SELECT revision FROM public_site_state WHERE singleton = 1",
                        (),
                        |row| row.get::<_, i64>(0),
                    )?;
                    connection.execute(
                        "UPDATE public_site_state SET stats_enabled = stats_enabled \
                         WHERE singleton = 1",
                        (),
                    )?;
                    let after = connection.query_row(
                        "SELECT revision FROM public_site_state WHERE singleton = 1",
                        (),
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

    fn account_operation_spec(&self, operation: AccountOperation) -> OperationSpec {
        self.persistence.account_operations().spec(operation)
    }

    fn unique_identity_constraints(
        &self,
    ) -> BoxFuture<'_, Result<IdentityConstraintObservation, PersistenceError>> {
        Box::pin(async move {
            let (admin, _) = identity::bootstrap_admin(
                &self.database,
                "contract-admin",
                "Contract strong administrator password 123",
            )
            .await
            .expect("identity fixture administrator bootstraps");
            let before_audit = self
                .scalar_i64("SELECT COUNT(*) FROM user_admin_audit")
                .await?;
            let duplicate = identity::create_member(
                &self.database,
                &admin.id,
                "contract-admin",
                "Contract duplicate member password 123",
            )
            .await;
            let users_after = i64::try_from(
                identity::list_users(&self.database)
                    .await
                    .expect("identity fixture users list")
                    .len(),
            )
            .unwrap_or(i64::MAX);
            let after_audit = self
                .scalar_i64("SELECT COUNT(*) FROM user_admin_audit")
                .await?;
            Ok(IdentityConstraintObservation {
                duplicate_refused: matches!(duplicate, Err(IdentityError::UsernameConflict)),
                users_after,
                admin_audit_delta: after_audit - before_audit,
            })
        })
    }

    fn single_use_token_consumption(
        &self,
    ) -> BoxFuture<'_, Result<TokenConsumptionObservation, PersistenceError>> {
        Box::pin(async move {
            let (sender, mut receiver) = mpsc::unbounded_channel();
            let service = RegistrationService::new(
                self.database.clone(),
                Some(Arc::new(ContractMailer { sender })),
                "https://contract.example.test",
                true,
                Arc::new(RegistrationThrottle::new()),
            );
            let registration = service
                .register(
                    "contract-member",
                    "contract-member@example.test",
                    "Contract registration password 123",
                )
                .await;
            let token = if matches!(registration, Ok(RegisterOutcome::Pending)) {
                match tokio::time::timeout(Duration::from_secs(5), receiver.recv()).await {
                    Ok(Some(message)) => contract_token_from_message(&message),
                    _ => None,
                }
            } else {
                None
            };
            let (first_attempt_succeeded, replay_rejected) = if let Some(token) = token {
                let first_attempt_succeeded = service.verify(&token).await.is_ok();
                let replay_rejected = matches!(
                    service.verify(&token).await,
                    Err(RegistrationError::TokenInvalid)
                );
                (first_attempt_succeeded, replay_rejected)
            } else {
                (false, false)
            };
            let users_after = i64::try_from(
                identity::list_users(&self.database)
                    .await
                    .expect("registration fixture users list")
                    .len(),
            )
            .unwrap_or(i64::MAX);
            Ok(TokenConsumptionObservation {
                first_attempt_succeeded,
                replay_rejected,
                users_after,
            })
        })
    }

    fn session_revocation(
        &self,
    ) -> BoxFuture<'_, Result<SessionRevocationObservation, PersistenceError>> {
        Box::pin(async move {
            let (user, _) = identity::bootstrap_admin(
                &self.database,
                "session-contract-admin",
                "Contract strong session administrator password 123",
            )
            .await
            .expect("session fixture administrator bootstraps");
            let issued = web_session::issue(&self.database, &user.id)
                .await
                .expect("browser session issues");
            let issued_session_authenticated =
                web_session::authenticate(&self.database, &issued.session_token)
                    .await
                    .expect("issued browser session authenticates")
                    .is_some();
            web_session::revoke(&self.database, &issued.session_token)
                .await
                .expect("individual session revokes");
            let revoked_session_rejected =
                web_session::authenticate(&self.database, &issued.session_token)
                    .await
                    .expect("revoked session read succeeds")
                    .is_none();

            let user_revoked = web_session::issue(&self.database, &user.id)
                .await
                .expect("second browser session issues");
            web_session::revoke_user_sessions(&self.database, &user.id)
                .await
                .expect("user-wide session revocation succeeds");
            let user_revocation_rejected_session =
                web_session::authenticate(&self.database, &user_revoked.session_token)
                    .await
                    .expect("user-revoked session read succeeds")
                    .is_none();
            Ok(SessionRevocationObservation {
                issued_session_authenticated,
                revoked_session_rejected,
                user_revocation_rejected_session,
            })
        })
    }

    fn model_policy_revision(
        &self,
    ) -> BoxFuture<'_, Result<ModelPolicyObservation, PersistenceError>> {
        Box::pin(async move {
            let (admin, _) = identity::bootstrap_admin(
                &self.database,
                "policy-contract-admin",
                "Contract strong policy administrator password 123",
            )
            .await
            .expect("policy fixture administrator bootstraps");
            let member = identity::create_member(
                &self.database,
                &admin.id,
                "policy-contract-member",
                "Contract policy member password 123",
            )
            .await
            .expect("policy fixture member creates");
            let policy = ModelPolicyService::new(self.database.clone());
            policy
                .create_profile(
                    "contract-profile",
                    "Contract profile",
                    "deny",
                    ProfileRateTier::default(),
                    &admin.id,
                )
                .await
                .expect("policy fixture profile creates");
            policy
                .assign_profile(&member.id, "contract-profile", &admin.id)
                .await
                .expect("policy fixture profile assigns");
            let before = policy
                .snapshot(&member.id)
                .await
                .expect("initial policy snapshot loads");
            policy
                .set_profile_rule("contract-profile", "contract-model", "allow", &admin.id)
                .await
                .expect("profile rule mutation succeeds");
            let after = policy
                .snapshot(&member.id)
                .await
                .expect("updated policy snapshot loads");
            Ok(ModelPolicyObservation {
                revision_advanced: after.revision() > before.revision(),
                stored_change_reflected: after.allows("contract-model", None),
            })
        })
    }

    fn audit_atomicity(
        &self,
    ) -> BoxFuture<'_, Result<AuditAtomicityObservation, PersistenceError>> {
        Box::pin(async move {
            let (admin, _) = identity::bootstrap_admin(
                &self.database,
                "audit-contract-admin",
                "Contract strong audit administrator password 123",
            )
            .await
            .expect("audit fixture administrator bootstraps");
            let member = identity::create_member(
                &self.database,
                &admin.id,
                "audit-contract-member",
                "Contract audit member password 123",
            )
            .await
            .expect("audit fixture member creates");
            let audit_before = self
                .scalar_i64("SELECT COUNT(*) FROM user_admin_audit")
                .await?;
            self.install_audit_failure_trigger().await?;
            let mutation =
                identity::set_user_enabled(&self.database, &admin.id, &member.id, false).await;
            let member_id = member.id.clone();
            let target_state = self
                .database
                .sql_call(move |connection| {
                    connection.query_row(
                        "SELECT state FROM users WHERE id = ?1",
                        [&member_id],
                        |row| row.get::<_, String>(0),
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            let audit_after = self
                .scalar_i64("SELECT COUNT(*) FROM user_admin_audit")
                .await?;
            Ok(AuditAtomicityObservation {
                mutation_failed: mutation.is_err(),
                target_state_unchanged: target_state == "active",
                admin_audit_unchanged: audit_after == audit_before,
            })
        })
    }

    fn reload_update_atomicity(
        &self,
    ) -> BoxFuture<'_, Result<ReloadAtomicityObservation, PersistenceError>> {
        Box::pin(async move {
            let mut old_config = Config::default();
            old_config.providers.insert(
                "contract-provider".to_owned(),
                eggpool::config::ProviderConfig {
                    id: "contract-provider".to_owned(),
                    base_url: "https://provider.example.test".to_owned(),
                    accounts: vec![eggpool::config::AccountConfig {
                        name: "contract-one".to_owned(),
                        api_key: Some("contract-key-one".to_owned().into()),
                        ..eggpool::config::AccountConfig::default()
                    }],
                    ..eggpool::config::ProviderConfig::default()
                },
            );
            eggpool::db::AccountRepository::new(&self.database)
                .sync_from_config(vec![AccountConfig {
                    name: "contract-one".to_owned(),
                    api_key_env: "CONTRACT_ACCOUNT_ONE".to_owned(),
                    enabled: true,
                    weight: 1.0,
                    provider_id: "contract-provider".to_owned(),
                }])
                .await
                .map_err(PersistenceError::from_database_error)?;
            let process = ProcessRuntime::new(self.database.clone())
                .expect("reload fixture process runtime builds");
            let initial = RuntimeGenerationFactory::prepare(
                &process,
                old_config.clone(),
                "contract-initial".to_owned(),
                1,
            )
            .await
            .expect("reload fixture initial generation prepares");
            let manager =
                RuntimeManager::new(initial.transfer().expect("initial generation transfers"));
            let reload = process.reload_service(manager.clone());
            let accounts = eggpool::db::AccountRepository::new(&self.database)
                .list_all()
                .await
                .map_err(PersistenceError::from_database_error)?
                .into_iter()
                .map(|account| account.name)
                .collect::<Vec<_>>();
            let providers_before = self.scalar_i64("SELECT COUNT(*) FROM providers").await?;
            self.install_reload_failure_trigger().await?;
            let mut candidate = old_config;
            candidate
                .providers
                .get_mut("contract-provider")
                .expect("configured provider exists")
                .accounts
                .push(eggpool::config::AccountConfig {
                    name: "contract-two".to_owned(),
                    api_key: Some("contract-key-two".to_owned().into()),
                    ..eggpool::config::AccountConfig::default()
                });
            let result = reload
                .reload_bytes(
                    "contract.toml",
                    toml::to_string(&candidate)
                        .expect("reload config serializes")
                        .into_bytes(),
                    None,
                )
                .await;
            let after_accounts = eggpool::db::AccountRepository::new(&self.database)
                .list_all()
                .await
                .map_err(PersistenceError::from_database_error)?
                .into_iter()
                .map(|account| account.name)
                .collect::<Vec<_>>();
            let providers_after = self.scalar_i64("SELECT COUNT(*) FROM providers").await?;
            Ok(ReloadAtomicityObservation {
                update_aborted: result.category == ReloadResultCategory::Aborted,
                generation_unchanged: result.active_generation_id == 1
                    && manager.active_slot().generation_id() == 1,
                persisted_accounts_unchanged: after_accounts == accounts
                    && providers_after == providers_before,
            })
        })
    }

    fn double_posting(&self) -> BoxFuture<'_, Result<DoublePostingObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-double-posting";
            seed_contract_user(&self.database, user_id, "member").await;
            let first = payments::apply_credit_grant(
                &self.database,
                contract_credit_grant(user_id, "contract-double-reference", 1_000_000),
                50_000_000,
            )
            .await;
            let replay = payments::apply_credit_grant(
                &self.database,
                contract_credit_grant(user_id, "contract-double-reference", 1_000_000),
                50_000_000,
            )
            .await;
            let balance = ledger::member_balance(&self.database, user_id)
                .await
                .expect("double-posting balance reads");
            let history = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("double-posting history reads");
            Ok(DoublePostingObservation {
                first_applied: matches!(first, Ok(payments::GrantOutcome::Applied { .. })),
                replayed: matches!(replay, Ok(payments::GrantOutcome::Replayed)),
                posting_count: i64::try_from(history.len()).unwrap_or(i64::MAX),
                balance_microdollars: balance.prepaid_microdollars,
            })
        })
    }

    fn conflicting_replay(
        &self,
    ) -> BoxFuture<'_, Result<ConflictingReplayObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-conflicting-replay";
            seed_contract_user(&self.database, user_id, "member").await;
            payments::apply_credit_grant(
                &self.database,
                contract_credit_grant(user_id, "contract-conflict-reference", 1_000_000),
                50_000_000,
            )
            .await
            .expect("conflicting-replay seed grant applies");
            let balance_before = ledger::member_balance(&self.database, user_id)
                .await
                .expect("pre-conflict balance reads");
            let history_before = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("pre-conflict history reads");
            let conflict = payments::apply_credit_grant(
                &self.database,
                contract_credit_grant(user_id, "contract-conflict-reference", 2_000_000),
                50_000_000,
            )
            .await;
            let balance_after = ledger::member_balance(&self.database, user_id)
                .await
                .expect("post-conflict balance reads");
            let history_after = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("post-conflict history reads");
            Ok(ConflictingReplayObservation {
                conflict_refused: matches!(conflict, Err(BillingError::GrantConflict)),
                balance_unchanged: balance_before == balance_after,
                posting_count_unchanged: history_before.len() == history_after.len(),
            })
        })
    }

    fn insufficient_funds(
        &self,
    ) -> BoxFuture<'_, Result<InsufficientFundsObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-insufficient-funds";
            seed_contract_user(&self.database, user_id, "member").await;
            let result = ledger::apply_adjustment(
                &self.database,
                user_id,
                ledger::Bucket::Prepaid,
                -1_000_000,
                "contract-admin",
                "contract floor check",
            )
            .await;
            let balance = ledger::member_balance(&self.database, user_id)
                .await
                .expect("insufficient-funds balance reads");
            let history = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("insufficient-funds history reads");
            Ok(InsufficientFundsObservation {
                floor_refused: matches!(result, Err(BillingError::BalanceFloor)),
                balance_microdollars: balance.prepaid_microdollars,
                posting_count: i64::try_from(history.len()).unwrap_or(i64::MAX),
            })
        })
    }

    fn shortfall_durability(
        &self,
    ) -> BoxFuture<'_, Result<ShortfallObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-shortfall-user";
            fund_contract_user(&self.database, user_id).await;
            install_contract_tariff(&self.database).await;
            let fixture = coordinator_contract_fixture(&self.database).await;
            let published = publish_contract_request(
                &self.database,
                &fixture,
                "contract-shortfall-request",
                user_id,
                true,
            )
            .await;
            let identity = published.identity.clone();
            let result = DurableFinalizer::new(self.database.clone())
                .with_accounting(true, None)
                .with_settlement_enabled(true)
                .finalize_request(
                    &identity,
                    FinalizationData {
                        outcome: FinalizationOutcome::Completed,
                        input_tokens: 10_000_000,
                        output_tokens: 10_000_000,
                        input_tokens_reported: Some(10_000_000),
                        output_tokens_reported: Some(10_000_000),
                        total_tokens_reported: Some(20_000_000),
                        cost_microdollars: 20_000_000,
                        release_reason: Some("contract completion".to_owned()),
                        ..FinalizationData::default()
                    },
                    Some(published.claim),
                )
                .await
                .expect("shortfall finalization succeeds");
            let proxy_request_id = "contract-shortfall-request".to_owned();
            let (state, shortfall) = self
                .database
                .sql_call(move |connection| {
                    connection.query_row(
                        "SELECT split.state, split.shortfall_microdollars
                         FROM billing_reservation_splits AS split
                         JOIN requests AS request ON request.id = split.request_id
                         WHERE request.proxy_request_id = ?1",
                        [proxy_request_id],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            let balance = ledger::member_balance(&self.database, user_id)
                .await
                .expect("shortfall balance reads");
            Ok(ShortfallObservation {
                finalized: result.request_transitioned && result.attempt_transitioned,
                split_settled: state == "settled",
                shortfall_microdollars: shortfall,
                balance_nonnegative: balance.plan_microdollars >= 0
                    && balance.prepaid_microdollars >= 0,
            })
        })
    }

    fn plan_period_uniqueness(
        &self,
    ) -> BoxFuture<'_, Result<PlanPeriodUniquenessObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-plan-period-user";
            seed_contract_user(&self.database, user_id, "member").await;
            self.database
                .sql_call(|connection| {
                    connection.execute(
                        "INSERT INTO commercial_plans (id, name, price_microdollars, grant_microdollars)
                         VALUES ('contract-plan', 'Contract Plan', 1_000_000, 1_000_000)",
                        (),
                    )?;
                    Ok(())
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            ledger::open_plan_period(
                &self.database,
                ledger::PlanGrantRequest {
                    account_id: user_id,
                    plan_id: "contract-plan",
                    actor: "contract-admin",
                    period_start: "2020-01-01 00:00:00",
                    period_end: "2999-01-01 00:00:00",
                    rail_reference: None,
                    rail_amount_microdollars: None,
                },
            )
            .await
            .expect("first plan period opens");
            let second = ledger::open_plan_period(
                &self.database,
                ledger::PlanGrantRequest {
                    account_id: user_id,
                    plan_id: "contract-plan",
                    actor: "contract-admin",
                    period_start: "2020-02-01 00:00:00",
                    period_end: "2999-01-01 00:00:00",
                    rail_reference: None,
                    rail_amount_microdollars: None,
                },
            )
            .await;
            let history = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("plan-period history reads");
            Ok(PlanPeriodUniquenessObservation {
                second_period_refused: matches!(second, Err(BillingError::PeriodAlreadyOpen)),
                posting_count: i64::try_from(history.len()).unwrap_or(i64::MAX),
            })
        })
    }

    fn hold_release(&self) -> BoxFuture<'_, Result<HoldReleaseObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-hold-release-user";
            fund_contract_user(&self.database, user_id).await;
            install_contract_tariff(&self.database).await;
            let fixture = coordinator_contract_fixture(&self.database).await;
            let published = publish_contract_request(
                &self.database,
                &fixture,
                "contract-hold-release-request",
                user_id,
                true,
            )
            .await;
            let before = ledger::member_balance(&self.database, user_id)
                .await
                .expect("pre-release balance reads");
            let history_before = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("pre-release history reads");
            let identity = published.identity.clone();
            DurableFinalizer::new(self.database.clone())
                .with_accounting(true, None)
                .with_settlement_enabled(true)
                .finalize_request(
                    &identity,
                    FinalizationData {
                        outcome: FinalizationOutcome::Interrupted,
                        release_reason: Some("contract hold release".to_owned()),
                        ..FinalizationData::default()
                    },
                    Some(published.claim),
                )
                .await
                .expect("unbillable request releases its split");
            let proxy_request_id = "contract-hold-release-request".to_owned();
            let split_state = self
                .database
                .sql_call(move |connection| {
                    connection.query_row(
                        "SELECT split.state
                         FROM billing_reservation_splits AS split
                         JOIN requests AS request ON request.id = split.request_id
                         WHERE request.proxy_request_id = ?1",
                        [proxy_request_id],
                        |row| row.get::<_, String>(0),
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            let after = ledger::member_balance(&self.database, user_id)
                .await
                .expect("post-release balance reads");
            let history_after = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("post-release history reads");
            Ok(HoldReleaseObservation {
                split_state,
                balance_unchanged: before == after,
                posting_count_unchanged: history_before.len() == history_after.len(),
                posting_count: i64::try_from(history_after.len()).unwrap_or(i64::MAX),
            })
        })
    }

    fn settlement_replay(
        &self,
    ) -> BoxFuture<'_, Result<SettlementReplayObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-settlement-replay-user";
            fund_contract_user(&self.database, user_id).await;
            install_contract_tariff(&self.database).await;
            let fixture = coordinator_contract_fixture(&self.database).await;
            let published = publish_contract_request(
                &self.database,
                &fixture,
                "contract-settlement-replay-request",
                user_id,
                true,
            )
            .await;
            let identity = published.identity.clone();
            let data = FinalizationData {
                outcome: FinalizationOutcome::Completed,
                input_tokens: 1,
                output_tokens: 1,
                input_tokens_reported: Some(1),
                output_tokens_reported: Some(1),
                total_tokens_reported: Some(2),
                cost_microdollars: 2,
                release_reason: Some("contract settlement replay".to_owned()),
                ..FinalizationData::default()
            };
            let finalizer = DurableFinalizer::new(self.database.clone())
                .with_accounting(true, None)
                .with_settlement_enabled(true);
            let first = finalizer
                .finalize_request(&identity, data.clone(), Some(published.claim))
                .await
                .expect("first settlement finalization succeeds");
            let balance_after_first = ledger::member_balance(&self.database, user_id)
                .await
                .expect("first settlement balance reads");
            let second = finalizer
                .finalize_request(&identity, data, None)
                .await
                .expect("settlement replay converges");
            let balance_after_second = ledger::member_balance(&self.database, user_id)
                .await
                .expect("replayed settlement balance reads");
            let history = ledger::posting_history(&self.database, user_id, 20)
                .await
                .expect("settlement history reads");
            let settlement_count = self
                .scalar_i64("SELECT COUNT(*) FROM billing_settlements")
                .await?;
            let proxy_request_id = "contract-settlement-replay-request".to_owned();
            let split_settled = self
                .database
                .sql_call(move |connection| {
                    connection.query_row(
                        "SELECT split.state = 'settled'
                         FROM billing_reservation_splits AS split
                         JOIN requests AS request ON request.id = split.request_id
                         WHERE request.proxy_request_id = ?1",
                        [proxy_request_id],
                        |row| row.get::<_, bool>(0),
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            Ok(SettlementReplayObservation {
                first_transitioned: first.request_transitioned,
                replay_not_transitioned: !second.request_transitioned,
                settlement_count,
                posting_count: i64::try_from(history.len()).unwrap_or(i64::MAX),
                balance_unchanged_after_replay: balance_after_first == balance_after_second,
                split_settled,
            })
        })
    }

    fn reservation_release(
        &self,
    ) -> BoxFuture<'_, Result<ReservationReleaseObservation, PersistenceError>> {
        Box::pin(async move {
            let user_id = "contract-reservation-release-user";
            seed_contract_user(&self.database, user_id, "member").await;
            let fixture = coordinator_contract_fixture(&self.database).await;
            let published = publish_contract_request(
                &self.database,
                &fixture,
                "contract-reservation-release-request",
                user_id,
                false,
            )
            .await;
            let identity = published.identity.clone();
            let result = DurableFinalizer::new(self.database.clone())
                .finalize_failed_attempt(
                    &identity,
                    FinalizationData {
                        outcome: FinalizationOutcome::UpstreamError,
                        release_reason: Some("contract failed attempt".to_owned()),
                        ..FinalizationData::default()
                    },
                    Some(published.claim),
                )
                .await
                .expect("failed-attempt reservation release succeeds");
            let proxy_request_id = "contract-reservation-release-request".to_owned();
            let (reservation_status, request_pending, attempt_completed) = self
                .database
                .sql_call(move |connection| {
                    connection.query_row(
                        "SELECT reservation.status, request.status = 'pending',
                                attempt.completed_at IS NOT NULL
                         FROM requests AS request
                         JOIN reservations AS reservation ON reservation.request_id = request.id
                         JOIN request_attempts AS attempt ON attempt.request_id = request.id
                         WHERE request.proxy_request_id = ?1",
                        [proxy_request_id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, bool>(1)?,
                                row.get::<_, bool>(2)?,
                            ))
                        },
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            Ok(ReservationReleaseObservation {
                transitioned: result.reservation_transitioned,
                reservation_status,
                request_still_pending: request_pending,
                attempt_completed,
            })
        })
    }

    fn personal_grant_uniqueness(
        &self,
    ) -> BoxFuture<'_, Result<PersonalGrantUniquenessObservation, PersistenceError>> {
        Box::pin(async move {
            let admin_id = "contract-grant-admin";
            let user_id = "contract-grant-member";
            seed_contract_user(&self.database, admin_id, "admin").await;
            seed_contract_user(&self.database, user_id, "member").await;
            let first = personal_upstream::set_user_grant(
                &self.database,
                admin_id,
                user_id,
                GrantEffect::Allow,
            )
            .await;
            let second = personal_upstream::set_user_grant(
                &self.database,
                admin_id,
                user_id,
                GrantEffect::Deny,
            )
            .await;
            let stored = personal_upstream::stored_user_grant(&self.database, user_id)
                .await
                .expect("stored personal grant reads");
            let count_user_id = user_id.to_owned();
            let grant_rows = self
                .database
                .sql_call(move |connection| {
                    connection.query_row(
                        "SELECT COUNT(*) FROM personal_upstream_grants
                         WHERE scope = 'user' AND user_id = ?1",
                        [count_user_id],
                        |row| row.get(0),
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            Ok(PersonalGrantUniquenessObservation {
                first_saved: first.is_ok(),
                second_saved: second.is_ok(),
                stored_deny: stored == GrantEffect::Deny,
                grant_rows,
            })
        })
    }

    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>> {
        self.persistence.database_now()
    }
}

fn append_operation_specs<T: Copy>(
    specs: &mut Vec<(&'static str, OperationSpec)>,
    prefix: &'static str,
    operations: &[T],
    operation_spec: fn(T) -> OperationSpec,
) {
    specs.extend(
        operations
            .iter()
            .copied()
            .map(|operation| (prefix, operation_spec(operation))),
    );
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
        ContractCase::OwnedOperationContracts => {
            let mut specs = Vec::new();
            append_operation_specs(
                &mut specs,
                "identity.",
                eggpool::db::domains::identity::IdentityOperation::ALL,
                eggpool::db::domains::identity::identity_operation_spec,
            );
            // Session operation IDs retain their established web_sessions.* namespace.
            append_operation_specs(
                &mut specs,
                "web_sessions.",
                eggpool::db::domains::session::SessionOperation::ALL,
                eggpool::db::domains::session::session_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "registration.",
                eggpool::db::domains::registration::RegistrationOperation::ALL,
                eggpool::db::domains::registration::registration_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "model_policy.",
                eggpool::db::domains::model_policy::ModelPolicyOperation::ALL,
                eggpool::db::domains::model_policy::model_policy_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "routing_policy.",
                eggpool::db::domains::routing_policy::RoutingPolicyOperation::ALL,
                eggpool::db::domains::routing_policy::routing_policy_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "security_events.",
                eggpool::db::domains::security_events::SecurityEventOperation::ALL,
                eggpool::db::domains::security_events::security_event_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "lifecycle.",
                eggpool::db::domains::lifecycle::LifecycleOperation::ALL,
                eggpool::db::domains::lifecycle::lifecycle_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "reload.",
                eggpool::db::domains::reload::ReloadOperation::ALL,
                eggpool::db::domains::reload::reload_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "operator.",
                eggpool::db::domains::operator::OperatorOperation::ALL,
                eggpool::db::domains::operator::operator_operation_spec,
            );
            specs.extend(
                eggpool::db::AccountOperation::ALL
                    .iter()
                    .copied()
                    .map(|operation| ("accounts.", fixture.account_operation_spec(operation))),
            );

            let m004_start = specs.len();
            append_operation_specs(
                &mut specs,
                "user_budget.",
                eggpool::db::domains::user_budget::UserBudgetOperation::ALL,
                eggpool::db::domains::user_budget::user_budget_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "instance_budget.",
                eggpool::db::domains::instance_budget::InstanceBudgetOperation::ALL,
                eggpool::db::domains::instance_budget::instance_budget_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "commercial_plan.",
                eggpool::db::domains::commercial_plan::CommercialPlanOperation::ALL,
                eggpool::db::domains::commercial_plan::commercial_plan_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "funding_source.",
                eggpool::db::domains::funding_source::FundingSourceOperation::ALL,
                eggpool::db::domains::funding_source::funding_source_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "billing_tariff.",
                eggpool::db::domains::billing_tariff::BillingTariffOperation::ALL,
                eggpool::db::domains::billing_tariff::billing_tariff_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "billing_ledger.",
                eggpool::db::domains::billing_ledger::BillingLedgerOperation::ALL,
                eggpool::db::domains::billing_ledger::billing_ledger_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "billing_payments.",
                eggpool::db::domains::billing_payments::BillingPaymentsOperation::ALL,
                eggpool::db::domains::billing_payments::billing_payments_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "billing_delivery.",
                eggpool::db::domains::billing_delivery::BillingDeliveryOperation::ALL,
                eggpool::db::domains::billing_delivery::billing_delivery_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "billing_diagnostic.",
                eggpool::db::domains::billing_diagnostic::BillingDiagnosticOperation::ALL,
                eggpool::db::domains::billing_diagnostic::billing_diagnostic_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "personal_upstream.",
                eggpool::db::domains::personal_upstream::PersonalUpstreamOperation::ALL,
                eggpool::db::domains::personal_upstream::personal_upstream_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "request.",
                eggpool::db::domains::request::RequestOperation::ALL,
                eggpool::db::domains::request::request_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "coordinator_endpoints.",
                eggpool::db::domains::coordinator_endpoints::CoordinatorEndpointOperation::ALL,
                eggpool::db::domains::coordinator_endpoints::coordinator_endpoint_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "coordinator_publication.",
                eggpool::db::domains::coordinator_publication::CoordinatorPublicationOperation::ALL,
                eggpool::db::domains::coordinator_publication::coordinator_publication_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "coordinator_finalization.",
                eggpool::db::domains::coordinator_finalization::CoordinatorFinalizationOperation::ALL,
                eggpool::db::domains::coordinator_finalization::coordinator_finalization_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "coordinator_reconciliation.",
                eggpool::db::domains::coordinator_reconciliation::CoordinatorReconciliationOperation::ALL,
                eggpool::db::domains::coordinator_reconciliation::coordinator_reconciliation_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "admission.",
                eggpool::db::domains::admission::AdmissionOperation::ALL,
                eggpool::db::domains::admission::admission_operation_spec,
            );
            if specs.len() - m004_start != 113 {
                return Err(format!(
                    "M004 operation catalog had {} operations; expected 113",
                    specs.len() - m004_start
                ));
            }

            let m005_start = specs.len();
            append_operation_specs(
                &mut specs,
                "public_site_content.",
                eggpool::db::domains::public_site_content::PublicSiteContentOperation::ALL,
                eggpool::db::domains::public_site_content::public_site_content_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "public_offering.",
                eggpool::db::domains::public_offering::PublicOfferingOperation::ALL,
                eggpool::db::domains::public_offering::public_offering_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "model_info_facts.",
                eggpool::db::domains::model_info_facts::ModelInfoFactsOperation::ALL,
                eggpool::db::domains::model_info_facts::model_info_facts_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "backup.",
                eggpool::db::domains::backup::BackupOperation::ALL,
                eggpool::db::domains::backup::backup_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "catalog.",
                eggpool::db::domains::catalog::CatalogOperation::ALL,
                eggpool::db::domains::catalog::catalog_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "models.",
                eggpool::db::domains::models::ModelOperation::ALL,
                eggpool::db::domains::models::model_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "ping.",
                eggpool::db::domains::ping::PingOperation::ALL,
                eggpool::db::domains::ping::ping_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "dashboard.",
                eggpool::db::domains::dashboard::DashboardOperation::ALL,
                eggpool::db::domains::dashboard::dashboard_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "usage.",
                eggpool::db::domains::usage::UsageOperation::ALL,
                eggpool::db::domains::usage::usage_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "health.",
                eggpool::db::domains::health::HealthOperation::ALL,
                eggpool::db::domains::health::health_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "metrics.",
                eggpool::db::domains::metrics::MetricsOperation::ALL,
                eggpool::db::domains::metrics::metrics_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "public_stats.",
                eggpool::db::domains::public_stats::PublicStatsOperation::ALL,
                eggpool::db::domains::public_stats::public_stats_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "public_read_model.",
                eggpool::db::domains::public_read_models::PublicReadModelOperation::ALL,
                eggpool::db::domains::public_read_models::public_read_model_operation_spec,
            );
            append_operation_specs(
                &mut specs,
                "retention.",
                eggpool::db::domains::retention::RetentionOperation::ALL,
                eggpool::db::domains::retention::retention_operation_spec,
            );
            let m005_names = specs[m005_start..]
                .iter()
                .map(|(_, spec)| spec.name)
                .collect::<Vec<_>>();
            let expected_m005_names = [
                "public_site_content.read_state",
                "public_site_content.read_pages",
                "public_site_content.read_page",
                "public_site_content.read_markdown_page",
                "public_site_content.read_markdown_page_summaries",
                "public_site_content.read_shell",
                "public_site_content.write_state",
                "public_site_content.write_page",
                "public_site_content.write_markdown_page",
                "public_site_content.delete_markdown_page",
                "public_site_content.set_plan_listed",
                "public_site_content.listed_plans",
                "public_site_content.public_rates",
                "public_site_content.plan_listing_flags",
                "public_offering.read_declared",
                "public_offering.add_model",
                "public_offering.remove_model",
                "public_offering.set_order",
                "public_offering.add_all_served",
                "model_info_facts.mutate",
                "backup.inspect_staged_database",
                "catalog.list_models",
                "catalog.list_provider_models",
                "catalog.list_account_model_support",
                "catalog.list_refresh_state",
                "catalog.apply_persistence_batch",
                "catalog.seed_static_persistence",
                "models.list",
                "models.get",
                "ping.recent",
                "ping.latest_grouped",
                "ping.record",
                "dashboard.transcoding_summary",
                "dashboard.timeseries",
                "dashboard.grouped_timeseries",
                "dashboard.observability_stats",
                "dashboard.load",
                "usage.read_usage_windows",
                "usage.read_public_stats",
                "usage.read_public_period",
                "usage.read_summary",
                "usage.read_dashboard_summary",
                "usage.read_basic_dashboard_summary",
                "health.read_backoffs",
                "health.upsert_backoff",
                "health.clear_backoffs",
                "health.expire_backoffs",
                "health.read_quarantines",
                "health.upsert_quarantine",
                "health.clear_quarantine",
                "health.expire_quarantines",
                "metrics.record_rollups",
                "public_stats.read_aggregate",
                "public_stats.read_period",
                "public_stats.read_benchmark_inputs",
                "public_read_model.published_page_inputs",
                "retention.cleanup",
            ];
            if m005_names != expected_m005_names {
                return Err(format!("M005 operation catalog mismatch: {m005_names:?}"));
            }

            let mut names = HashSet::new();
            for (prefix, spec) in &specs {
                if spec.name.trim().is_empty() {
                    return Err("owned operation name was empty".to_owned());
                }
                if !spec.name.starts_with(prefix) {
                    return Err(format!(
                        "owned operation {} did not start with domain prefix {prefix}",
                        spec.name
                    ));
                }
                if !names.insert(spec.name) {
                    return Err(format!(
                        "owned operation name was duplicated: {}",
                        spec.name
                    ));
                }
                match (spec.kind, spec.concurrency) {
                    (OperationKind::Read, ConcurrencyRequirement::SnapshotRead) => {}
                    (OperationKind::Read, _) => {
                        return Err(format!(
                            "read operation {} did not declare SnapshotRead",
                            spec.name
                        ));
                    }
                    (
                        OperationKind::Write | OperationKind::Command,
                        ConcurrencyRequirement::AtomicCommand {
                            locking: _,
                            constraints,
                        },
                    ) => {
                        if constraints.is_empty()
                            || constraints
                                .iter()
                                .any(|constraint| constraint.trim().is_empty())
                        {
                            return Err(format!(
                                "command operation {} had an empty locking constraint",
                                spec.name
                            ));
                        }
                    }
                    (OperationKind::Write | OperationKind::Command, _) => {
                        return Err(format!(
                            "command operation {} did not declare AtomicCommand",
                            spec.name
                        ));
                    }
                }
            }
            let critical = [
                "registration.verify",
                "registration.accept_invitation",
                "web_sessions.issue",
                "web_sessions.revoke",
                "web_sessions.revoke_user_sessions",
                "identity.bootstrap_admin",
                "identity.create_member",
                "identity.revoke_user_api_tokens",
                "model_policy.rebuild_snapshot",
                "model_policy.update_profile",
                "model_policy.set_profile_rule",
                "routing_policy.set_model_policy",
                "security_events.flush",
                "lifecycle.record_crash_recovery",
                "reload.apply",
                "reload.restore",
                "accounts.sync_from_config",
                "user_budget.insert_reservation",
                "user_budget.settle_attempt",
                "instance_budget.insert_reservation",
                "instance_budget.settle_attempt",
                "commercial_plan.assign",
                "funding_source.read_funding_facts",
                "billing_tariff.set_path",
                "billing_ledger.insert_posting",
                "billing_ledger.write_split",
                "billing_ledger.settle_usage",
                "billing_ledger.release_split",
                "billing_ledger.open_plan_period",
                "billing_ledger.apply_adjustment",
                "billing_payments.apply_credit_grant",
                "billing_payments.maybe_enqueue_topup",
                "billing_delivery.record_result",
                "personal_upstream.set_user_grant",
                "personal_upstream.insert_binding",
                "request.complete",
                "coordinator_publication.publish",
                "coordinator_finalization.finalize",
                "coordinator_reconciliation.fix_bounded",
                "admission.facts_read",
            ];
            for required in critical {
                if !names.contains(required) {
                    return Err(format!(
                        "critical operation was missing from catalog: {required}"
                    ));
                }
            }
            Ok(())
        }
        ContractCase::UniqueIdentityConstraints => {
            let observation = fixture
                .unique_identity_constraints()
                .await
                .map_err(|error| format!("identity constraint contract failed: {error}"))?;
            if !observation.duplicate_refused
                || observation.users_after != 1
                || observation.admin_audit_delta != 0
            {
                return Err(format!(
                    "identity uniqueness observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::SingleUseTokenConsumption => {
            let observation = fixture
                .single_use_token_consumption()
                .await
                .map_err(|error| format!("single-use token contract failed: {error}"))?;
            if !observation.first_attempt_succeeded
                || !observation.replay_rejected
                || observation.users_after != 1
            {
                return Err(format!(
                    "token consumption observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::SessionRevocation => {
            let observation = fixture
                .session_revocation()
                .await
                .map_err(|error| format!("session revocation contract failed: {error}"))?;
            if !observation.issued_session_authenticated
                || !observation.revoked_session_rejected
                || !observation.user_revocation_rejected_session
            {
                return Err(format!(
                    "session revocation observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::ModelPolicyRevision => {
            let observation = fixture
                .model_policy_revision()
                .await
                .map_err(|error| format!("model policy revision contract failed: {error}"))?;
            if !observation.revision_advanced || !observation.stored_change_reflected {
                return Err(format!(
                    "model policy observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::AuditAtomicity => {
            let observation = fixture
                .audit_atomicity()
                .await
                .map_err(|error| format!("audit atomicity contract failed: {error}"))?;
            if !observation.mutation_failed
                || !observation.target_state_unchanged
                || !observation.admin_audit_unchanged
            {
                return Err(format!(
                    "audit atomicity observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::ReloadUpdateAtomicity => {
            let observation = fixture
                .reload_update_atomicity()
                .await
                .map_err(|error| format!("reload atomicity contract failed: {error}"))?;
            if !observation.update_aborted
                || !observation.generation_unchanged
                || !observation.persisted_accounts_unchanged
            {
                return Err(format!(
                    "reload atomicity observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::DoublePosting => {
            let observation = fixture
                .double_posting()
                .await
                .map_err(|error| format!("double-posting contract failed: {error}"))?;
            if !observation.first_applied
                || !observation.replayed
                || observation.posting_count != 1
                || observation.balance_microdollars != 1_000_000
            {
                return Err(format!(
                    "double-posting observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::ConflictingReplay => {
            let observation = fixture
                .conflicting_replay()
                .await
                .map_err(|error| format!("conflicting-replay contract failed: {error}"))?;
            if !observation.conflict_refused
                || !observation.balance_unchanged
                || !observation.posting_count_unchanged
            {
                return Err(format!(
                    "conflicting-replay observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::InsufficientFunds => {
            let observation = fixture
                .insufficient_funds()
                .await
                .map_err(|error| format!("insufficient-funds contract failed: {error}"))?;
            if !observation.floor_refused
                || observation.balance_microdollars != 0
                || observation.posting_count != 0
            {
                return Err(format!(
                    "insufficient-funds observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::ShortfallDurability => {
            let observation = fixture
                .shortfall_durability()
                .await
                .map_err(|error| format!("shortfall contract failed: {error}"))?;
            if !observation.finalized
                || !observation.split_settled
                || observation.shortfall_microdollars <= 0
                || !observation.balance_nonnegative
            {
                return Err(format!("shortfall observation mismatch: {observation:?}"));
            }
            Ok(())
        }
        ContractCase::PlanPeriodUniqueness => {
            let observation = fixture
                .plan_period_uniqueness()
                .await
                .map_err(|error| format!("plan-period contract failed: {error}"))?;
            if !observation.second_period_refused || observation.posting_count != 1 {
                return Err(format!("plan-period observation mismatch: {observation:?}"));
            }
            Ok(())
        }
        ContractCase::HoldRelease => {
            let observation = fixture
                .hold_release()
                .await
                .map_err(|error| format!("hold-release contract failed: {error}"))?;
            if observation.split_state != "released"
                || !observation.balance_unchanged
                || !observation.posting_count_unchanged
                || observation.posting_count != 1
            {
                return Err(format!(
                    "hold-release observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::SettlementReplay => {
            let observation = fixture
                .settlement_replay()
                .await
                .map_err(|error| format!("settlement-replay contract failed: {error}"))?;
            if !observation.first_transitioned
                || !observation.replay_not_transitioned
                || observation.settlement_count != 1
                || observation.posting_count != 2
                || !observation.balance_unchanged_after_replay
                || !observation.split_settled
            {
                return Err(format!(
                    "settlement-replay observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::ReservationRelease => {
            let observation = fixture
                .reservation_release()
                .await
                .map_err(|error| format!("reservation-release contract failed: {error}"))?;
            if !observation.transitioned
                || observation.reservation_status != "released"
                || !observation.request_still_pending
                || !observation.attempt_completed
            {
                return Err(format!(
                    "reservation-release observation mismatch: {observation:?}"
                ));
            }
            Ok(())
        }
        ContractCase::PersonalGrantUniqueness => {
            let observation = fixture
                .personal_grant_uniqueness()
                .await
                .map_err(|error| format!("personal-grant contract failed: {error}"))?;
            if !observation.first_saved
                || !observation.second_saved
                || !observation.stored_deny
                || observation.grant_rows != 1
            {
                return Err(format!(
                    "personal-grant observation mismatch: {observation:?}"
                ));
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
        let fixture = ContractDatabaseFixture::sqlite().await;
        run_case(&fixture, *case)
            .await
            .unwrap_or_else(|error| panic!("{case:?} failed: {error}"));
    }
}

#[cfg(feature = "postgres")]
fn postgres_fixture_config(url_env: String) -> DatabaseConfig {
    let mut config = DatabaseConfig::default();
    config.backend = eggpool::config::DatabaseBackend::Postgres;
    config.url_env = Some(url_env);
    config.pool_max_connections = 8;
    config
}

#[cfg(feature = "postgres")]
fn postgres_schema_url(base_url: &str, schema: &str) -> String {
    let separator = if base_url.contains('?') { '&' } else { '?' };
    format!("{base_url}{separator}options=-csearch_path%3D{schema}%2Cpublic")
}

#[cfg(feature = "postgres")]
async fn run_postgres_contract_cases() {
    const BASE_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
    let base_url = std::env::var(BASE_URL_ENV)
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| {
            panic!("{BASE_URL_ENV} must be set and non-empty to run the PostgreSQL persistence contract")
        });
    let admin = Database::open(postgres_fixture_config(BASE_URL_ENV.to_owned()))
        .await
        .expect("PostgreSQL admin connection opens for disposable schemas");

    for (case_index, case) in ContractCase::ALL.iter().enumerate() {
        let schema = format!(
            "eggpool_contract_{}_{}",
            std::process::id(),
            POSTGRES_SCHEMA_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let create_schema = schema.clone();
        admin
            .sql_call(move |connection| {
                connection.execute_batch(&format!("CREATE SCHEMA {create_schema}"))
            })
            .await
            .unwrap_or_else(|error| panic!("create isolated PostgreSQL schema: {error}"));

        let url_env = format!(
            "EGGPOOL_TEST_POSTGRES_URL_{}_{}",
            std::process::id(),
            case_index
        );
        let scoped_url = postgres_schema_url(&base_url, &schema);
        let executable = std::env::current_exe().expect("test executable path is available");
        let worker_url_env = url_env.clone();
        let worker_result = tokio::task::spawn_blocking(move || {
            let mut command = Command::new(executable);
            command
                .arg("--ignored")
                .arg("--exact")
                .arg("postgres_contract_case_worker")
                .arg("--nocapture")
                .env("EGGPOOL_TEST_POSTGRES_URL_ENV", &worker_url_env)
                .env(&worker_url_env, scoped_url)
                .env("EGGPOOL_TEST_POSTGRES_CASE_INDEX", case_index.to_string());
            command.output()
        })
        .await;

        let drop_schema = schema.clone();
        let cleanup = admin
            .sql_call(move |connection| {
                connection.execute_batch(&format!("DROP SCHEMA {drop_schema} CASCADE"))
            })
            .await;
        cleanup.unwrap_or_else(|error| panic!("drop isolated PostgreSQL schema: {error}"));

        let output = worker_result
            .expect("PostgreSQL contract worker thread completes")
            .unwrap_or_else(|error| panic!("launch {case:?} PostgreSQL worker: {error}"));
        assert!(
            output.status.success(),
            "PostgreSQL contract case {case:?} failed.\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_contract_suite_runs_every_case() {
    #[cfg(feature = "postgres")]
    run_postgres_contract_cases().await;
    #[cfg(not(feature = "postgres"))]
    panic!("EGGPOOL_TEST_POSTGRES_URL gate selected, but the postgres feature is not enabled");
}

#[cfg(feature = "postgres")]
#[ignore = "subprocess helper requires EGGPOOL_TEST_POSTGRES_URL"]
#[tokio::test(flavor = "current_thread")]
async fn postgres_contract_case_worker() {
    let url_env = std::env::var("EGGPOOL_TEST_POSTGRES_URL_ENV")
        .unwrap_or_else(|_| panic!("EGGPOOL_TEST_POSTGRES_URL_ENV must be supplied by the parent; it names an EGGPOOL_TEST_POSTGRES_URL-scoped variable"));
    if !std::env::var(&url_env).is_ok_and(|url| !url.trim().is_empty()) {
        panic!(
            "{url_env} must be set and non-empty for the EGGPOOL_TEST_POSTGRES_URL subprocess worker"
        );
    }
    let index = std::env::var("EGGPOOL_TEST_POSTGRES_CASE_INDEX")
        .expect("parent supplies contract case index")
        .parse::<usize>()
        .expect("contract case index parses");
    let case = *ContractCase::ALL
        .get(index)
        .expect("contract case index is in range");
    let fixture = ContractDatabaseFixture::postgres().await;
    let capabilities = fixture.capabilities();
    assert_eq!(fixture.backend(), BackendKind::PostgreSql);
    assert_eq!(capabilities.backend, BackendKind::PostgreSql);
    assert!(capabilities.shared_coordination);
    assert!(!capabilities.sqlite_maintenance);
    assert!(capabilities.database_clock);
    run_case(&fixture, case)
        .await
        .unwrap_or_else(|error| panic!("{case:?} failed: {error}"));
}

#[tokio::test(flavor = "current_thread")]
async fn sqlite_contract_exposes_expected_capabilities_and_specs() {
    let fixture = SqliteFixture::new().await;
    assert_eq!(fixture.persistence.backend(), BackendKind::Sqlite);
    assert_eq!(
        fixture.persistence.capabilities().backend,
        BackendKind::Sqlite
    );
    assert!(fixture.persistence.capabilities().sqlite_maintenance);
    assert!(!fixture.persistence.capabilities().shared_coordination);
    assert!(fixture.persistence.capabilities().database_clock);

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

#[tokio::test(flavor = "current_thread")]
async fn empty_read_models_return_empty_or_zeroed_projections() {
    let fixture = SqliteFixture::new().await;
    let repository = UsageRollupRepository::new(&fixture.database);
    let window = UtcWindow::new(
        UtcTimestamp::from_unix_seconds(1_700_000_000),
        UtcTimestamp::from_unix_seconds(1_700_086_400),
    )
    .expect("valid window");
    let summary = repository.summary(window).await.expect("empty summary");
    assert_eq!(summary.total_requests, 0);
    assert_eq!(summary.error_requests, 0);
    assert_eq!(summary.input_tokens, 0);
    assert_eq!(summary.output_tokens, 0);
    assert_eq!(summary.cost_microdollars, 0);
    assert_eq!(summary.streamed_requests, 0);
    assert_eq!(summary.avg_latency_ms, 0.0);

    let public = repository.public_stats().await.expect("empty public stats");
    assert_eq!(public.totals.requests, 0);
    assert_eq!(public.totals.errors, 0);
    assert!(public.models.is_empty());
    assert!(
        UsageWindowRepository::new(&fixture.database)
            .get_all_usage_windows("2026-01-01 00:00:00")
            .await
            .expect("empty usage windows")
            .is_empty()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn catalog_refresh_batch_merges_new_rows_without_withdrawing_existing_rows() {
    let fixture = SqliteFixture::new().await;
    let repository = CatalogRepository::new(&fixture.database);
    let write_model = |model_id: &str, first_seen_at, last_seen_at| CatalogModelWrite {
        model_id: model_id.to_owned(),
        display_name: Some(format!("{model_id} display")),
        protocol: "openai".to_owned(),
        capabilities: serde_json::json!({"context": 16}),
        source_metadata: serde_json::json!({"source": "contract"}),
        first_seen_at,
        last_seen_at,
        protocol_source: Some("catalog".to_owned()),
    };
    repository
        .apply_persistence_batch(
            Vec::new(),
            Vec::new(),
            Vec::new(),
            CatalogPersistenceBatch {
                models: vec![write_model("contract-existing-model", 100, 200)],
                ..CatalogPersistenceBatch::default()
            },
        )
        .await
        .expect("initial catalog row persists");

    let existing_models = repository.list_models().await.expect("existing models");
    let existing_provider_models = repository
        .list_provider_models()
        .await
        .expect("existing provider models");
    let existing_support = repository
        .list_account_model_support()
        .await
        .expect("existing account support");
    repository
        .apply_persistence_batch(
            existing_models,
            existing_provider_models,
            existing_support,
            CatalogPersistenceBatch {
                models: vec![
                    write_model("contract-existing-model", 100, 200),
                    write_model("contract-added-model", 300, 400),
                ],
                ..CatalogPersistenceBatch::default()
            },
        )
        .await
        .expect("additive catalog refresh persists");

    let rows = repository.list_models().await.expect("merged catalog rows");
    let existing = rows
        .iter()
        .find(|row| row.model_id == "contract-existing-model")
        .expect("previous catalog model is preserved");
    assert_eq!(existing.first_seen_at, "100");
    assert_eq!(existing.last_seen_at, "200");
    assert!(
        rows.iter()
            .any(|row| row.model_id == "contract-added-model")
    );
}

#[tokio::test(flavor = "current_thread")]
async fn durable_health_state_hydrates_and_repository_failure_fails_closed() {
    let fixture = SqliteFixture::new().await;
    fixture
        .database
        .call(|connection| {
            connection.execute_batch(
                "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('health-provider', 'https://health.invalid', '[\"openai\"]');
                 INSERT INTO accounts (id, name, api_key_env, enabled, weight, provider_id) VALUES (1, 'health-account', 'HEALTH_KEY', 1, 1.0, 'health-provider');",
            )?;
            Ok(())
        })
        .await
        .expect("health account seeds");

    let now = 1_700_000_000.0;
    let backoffs = AccountBackoffRepository::new(&fixture.database);
    backoffs
        .upsert(&AccountBackoffRecord {
            id: 0,
            account_id: 1,
            model_id: None,
            reason: BackoffReason::RateLimited,
            status_code: Some(429),
            error_class: Some("rate_limited".to_owned()),
            consecutive_failures: 1,
            backoff_until_epoch: Some(now + 60.0),
            last_failure_epoch: now,
            updated_epoch: now,
        })
        .await
        .expect("backoff state saves");
    let quarantine = ModelQuarantine::default();
    let key = quarantine.key(
        "health-provider",
        "health-account",
        "health-model",
        None,
        "openai",
    );
    let quarantines = ModelQuarantineRepository::new(&fixture.database);
    quarantines
        .upsert_entry(&QuarantineEntry {
            key: key.clone(),
            state: QuarantineState::Quarantined,
            evidence_provenance: EvidenceProvenance::RuntimeHttp,
            reason: "model_unavailable".to_owned(),
            first_observed: now,
            last_observed: now,
            observation_count: 1,
            expiry: Some(now + 120.0),
            cleared_at: None,
            clear_reason: None,
            last_status_code: Some(404),
            last_error_class: Some("model_not_found".to_owned()),
        })
        .await
        .expect("quarantine state saves");

    let health = HealthManager::new();
    health.register_account(1, "health-account");
    let hydrated_quarantine = ModelQuarantine::default();
    let account_names = BTreeMap::from([(1, "health-account".to_owned())]);
    let report = hydrate_generation_health(
        &backoffs,
        &quarantines,
        &health,
        &hydrated_quarantine,
        &account_names,
        now,
    )
    .await
    .expect("durable health hydrates");
    assert_eq!(report.backoffs, 1);
    assert_eq!(report.quarantines, 1);
    assert_eq!(
        health
            .snapshot("health-account")
            .expect("registered account")
            .last_failure_category,
        Some(BackoffReason::RateLimited)
    );
    assert!(hydrated_quarantine.is_model_quarantined(&key, now));

    fixture.database.close().await.expect("database closes");
    let failed = hydrate_generation_health(
        &backoffs,
        &quarantines,
        &HealthManager::new(),
        &ModelQuarantine::default(),
        &account_names,
        now,
    )
    .await;
    assert!(matches!(failed, Err(HealthHydrationError::Backoff(_))));
}

#[tokio::test(flavor = "current_thread")]
async fn retention_tick_uses_oldest_first_order_and_enforces_batch_bounds() {
    let fixture = SqliteFixture::new().await;
    fixture
        .database
        .call(|connection| {
            connection.execute_batch(
                "INSERT INTO providers (provider_id, base_url, protocols) VALUES ('retention-provider', 'https://retention.invalid', '[\"openai\"]');
                 INSERT INTO accounts (id, name, api_key_env, enabled, weight, provider_id) VALUES (1, 'retention-account', 'RETENTION_KEY', 1, 1.0, 'retention-provider');
                 INSERT INTO models (model_id, protocol, provider_id) VALUES ('retention-model', 'openai', 'retention-provider');
                 INSERT INTO requests (id, account_id, model_id, status, started_at) VALUES
                    (1, 1, 'retention-model', 'completed', datetime('now', '-90 days')),
                    (2, 1, 'retention-model', 'completed', datetime('now', '-80 days')),
                    (3, 1, 'retention-model', 'completed', datetime('now', '-70 days'));",
            )?;
            Ok(())
        })
        .await
        .expect("historical request rows seed");
    let report = fixture
        .database
        .cleanup_retention(RetentionCleanupPolicy {
            request_days: 30,
            event_days: 30,
            ping_days: 30,
            operational_event_days: 30,
            routing_decision_days: 30,
            rollup_days: 30,
            price_snapshot_days: 30,
            model_info_observation_seconds: 2_592_000,
            max_rows_per_batch: 1,
            max_batches: 1,
            max_tick_duration: Duration::from_secs(5),
            target_rows_per_tick: 1,
        })
        .await
        .expect("bounded retention tick");
    assert_eq!(report.rows_changed, 1);
    assert!(report.target_reached);
    assert!(report.budget_exhausted);
    let survivors = fixture
        .database
        .call(|connection| {
            let oldest: i64 =
                connection.query_row("SELECT COUNT(*) FROM requests WHERE id = 1", [], |row| {
                    row.get(0)
                })?;
            let newer: i64 = connection.query_row(
                "SELECT COUNT(*) FROM requests WHERE id IN (2, 3)",
                [],
                |row| row.get(0),
            )?;
            Ok((oldest, newer))
        })
        .await
        .expect("retention survivors read");
    assert_eq!(survivors, (0, 2));
}

#[test]
fn postgresql_refuses_sqlite_maintenance_with_a_typed_capability_error() {
    assert!(matches!(
        PersistenceCapabilities::postgresql().require(PersistenceCapability::SqliteMaintenance),
        Err(PersistenceError::UnsupportedCapability {
            capability: PersistenceCapability::SqliteMaintenance,
        })
    ));
}

struct BrokenFixture {
    inner: ContractDatabaseFixture,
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

    fn account_operation_spec(&self, operation: AccountOperation) -> OperationSpec {
        self.inner.account_operation_spec(operation)
    }

    fn unique_identity_constraints(
        &self,
    ) -> BoxFuture<'_, Result<IdentityConstraintObservation, PersistenceError>> {
        self.inner.unique_identity_constraints()
    }

    fn single_use_token_consumption(
        &self,
    ) -> BoxFuture<'_, Result<TokenConsumptionObservation, PersistenceError>> {
        self.inner.single_use_token_consumption()
    }

    fn session_revocation(
        &self,
    ) -> BoxFuture<'_, Result<SessionRevocationObservation, PersistenceError>> {
        Box::pin(async {
            Ok(SessionRevocationObservation {
                issued_session_authenticated: true,
                revoked_session_rejected: false,
                user_revocation_rejected_session: false,
            })
        })
    }

    fn model_policy_revision(
        &self,
    ) -> BoxFuture<'_, Result<ModelPolicyObservation, PersistenceError>> {
        self.inner.model_policy_revision()
    }

    fn audit_atomicity(
        &self,
    ) -> BoxFuture<'_, Result<AuditAtomicityObservation, PersistenceError>> {
        self.inner.audit_atomicity()
    }

    fn reload_update_atomicity(
        &self,
    ) -> BoxFuture<'_, Result<ReloadAtomicityObservation, PersistenceError>> {
        self.inner.reload_update_atomicity()
    }

    fn double_posting(&self) -> BoxFuture<'_, Result<DoublePostingObservation, PersistenceError>> {
        Box::pin(async {
            Ok(DoublePostingObservation {
                first_applied: false,
                replayed: false,
                posting_count: 0,
                balance_microdollars: 0,
            })
        })
    }

    fn conflicting_replay(
        &self,
    ) -> BoxFuture<'_, Result<ConflictingReplayObservation, PersistenceError>> {
        self.inner.conflicting_replay()
    }

    fn insufficient_funds(
        &self,
    ) -> BoxFuture<'_, Result<InsufficientFundsObservation, PersistenceError>> {
        self.inner.insufficient_funds()
    }

    fn shortfall_durability(
        &self,
    ) -> BoxFuture<'_, Result<ShortfallObservation, PersistenceError>> {
        self.inner.shortfall_durability()
    }

    fn plan_period_uniqueness(
        &self,
    ) -> BoxFuture<'_, Result<PlanPeriodUniquenessObservation, PersistenceError>> {
        self.inner.plan_period_uniqueness()
    }

    fn hold_release(&self) -> BoxFuture<'_, Result<HoldReleaseObservation, PersistenceError>> {
        self.inner.hold_release()
    }

    fn settlement_replay(
        &self,
    ) -> BoxFuture<'_, Result<SettlementReplayObservation, PersistenceError>> {
        self.inner.settlement_replay()
    }

    fn reservation_release(
        &self,
    ) -> BoxFuture<'_, Result<ReservationReleaseObservation, PersistenceError>> {
        self.inner.reservation_release()
    }

    fn personal_grant_uniqueness(
        &self,
    ) -> BoxFuture<'_, Result<PersonalGrantUniquenessObservation, PersistenceError>> {
        self.inner.personal_grant_uniqueness()
    }

    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>> {
        self.inner.database_now()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn deliberately_broken_fixture_fails_the_reused_suite() {
    let broken = BrokenFixture {
        inner: ContractDatabaseFixture::sqlite().await,
    };
    let error = run_case(&broken, ContractCase::LogicalRoundTrips)
        .await
        .expect_err("broken adapter must fail the logical round-trip case");
    assert!(error.contains("round trip mismatch"), "{error}");
}

#[tokio::test(flavor = "current_thread")]
async fn deliberately_broken_fixture_fails_new_financial_contract_case() {
    let broken = BrokenFixture {
        inner: ContractDatabaseFixture::sqlite().await,
    };
    let error = run_case(&broken, ContractCase::DoublePosting)
        .await
        .expect_err("broken adapter must fail the double-posting case");
    assert!(
        error.contains("double-posting observation mismatch"),
        "{error}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn deliberately_broken_fixture_fails_new_session_contract_case() {
    let broken = BrokenFixture {
        inner: ContractDatabaseFixture::sqlite().await,
    };
    let error = run_case(&broken, ContractCase::SessionRevocation)
        .await
        .expect_err("broken adapter must fail the session revocation case");
    assert!(
        error.contains("session revocation observation mismatch"),
        "{error}"
    );
}
