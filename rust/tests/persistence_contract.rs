use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eggpool::{
    Config,
    db::{
        AccountConfig, AccountOperation, BackendKind, ConcurrencyRequirement, Database,
        DatabaseConfig, FixedClock, LockingRequirement, MigrationRunner, OperationKind,
        OperationSpec, Persistence, PersistenceCapabilities, PersistenceError, SqlitePersistence,
        UtcTimestamp, UtcWindow,
    },
    email::{EmailError, MailFuture, Mailer, OutboundMessage},
    identity::{self, IdentityError},
    model_policy::{ModelPolicyService, ProfileRateTier},
    registration::{RegisterOutcome, RegistrationError, RegistrationService, RegistrationThrottle},
    reload::ReloadResultCategory,
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    web_session,
};
use tokio::sync::mpsc;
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

    async fn scalar_i64(&self, sql: &'static str) -> Result<i64, PersistenceError> {
        self.database
            .call(move |connection| connection.query_row(sql, [], |row| row.get(0)))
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
            self.database
                .call(|connection| {
                    connection.execute_batch(
                        r#"CREATE TRIGGER contract_reject_disable_audit
                           BEFORE INSERT ON user_admin_audit
                           WHEN NEW.action = 'disable_user'
                           BEGIN
                             SELECT RAISE(ABORT, 'injected audit write failure');
                           END;"#,
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
            let mutation =
                identity::set_user_enabled(&self.database, &admin.id, &member.id, false).await;
            let member_id = member.id.clone();
            let target_state = self
                .database
                .call(move |connection| {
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
            self.database
                .call(|connection| {
                    connection.execute_batch(
                        r#"CREATE TRIGGER contract_reject_reload_account
                           BEFORE INSERT ON accounts
                           WHEN NEW.name = 'contract-two'
                           BEGIN
                             SELECT RAISE(ABORT, 'injected reload write failure');
                           END;"#,
                    )
                })
                .await
                .map_err(PersistenceError::from_database_error)?;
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
            append_operation_specs(
                &mut specs,
                "admission.",
                eggpool::db::domains::admission::AdmissionOperation::ALL,
                eggpool::db::domains::admission::admission_operation_spec,
            );
            specs.extend(
                eggpool::db::AccountOperation::ALL
                    .iter()
                    .copied()
                    .map(|operation| ("accounts.", fixture.account_operation_spec(operation))),
            );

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

#[tokio::test(flavor = "current_thread")]
async fn deliberately_broken_fixture_fails_new_session_contract_case() {
    let broken = BrokenFixture {
        inner: SqliteFixture::new().await,
    };
    let error = run_case(&broken, ContractCase::SessionRevocation)
        .await
        .expect_err("broken adapter must fail the session revocation case");
    assert!(
        error.contains("session revocation observation mismatch"),
        "{error}"
    );
}
