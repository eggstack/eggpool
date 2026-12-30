//! Serialized asynchronous SQLite access.

use std::path::{Path, PathBuf};
#[cfg(feature = "qualification-dedicated-checkpointer")]
use std::sync::Mutex;
#[cfg(feature = "postgres")]
use std::sync::atomic::AtomicU8;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Duration;
#[cfg(feature = "qualification-db-diagnostics")]
use std::time::Instant;

use thiserror::Error;
#[cfg(feature = "qualification-dedicated-checkpointer")]
use tokio::sync::Notify;
use tokio::sync::Semaphore;
use tokio_rusqlite::{Connection as AsyncConnection, Error as AsyncSqliteError};

#[cfg(feature = "postgres")]
use super::postgres::{PostgresLease, PostgresPool};
use super::sql::{self, OptionalExtension as SqlOptionalExtension};
use crate::config::DatabaseBackend;
use crate::db::contract::{
    BackendKind, ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
    PersistenceCapabilities,
};
use crate::db::domains::coordination::LeaderFence;

#[cfg(test)]
use crate::db::domains::retention::{
    REQUEST_RETIREMENT_ID_COLUMN, REQUEST_RETIREMENT_ORDER, REQUEST_RETIREMENT_PREDICATE,
    REQUEST_RETIREMENT_TABLE, WEB_SESSION_EXPIRED_RETIREMENT, WEB_SESSION_IDLE_RETIREMENT,
    WEB_SESSION_REVOKED_RETIREMENT, delete_old_ordered_sql,
};

type SqliteConnection = tokio_rusqlite::rusqlite::Connection;
type SqliteError = tokio_rusqlite::rusqlite::Error;

tokio::task_local! {
    static LEADER_FENCE: LeaderFence;
}

/// Scope one global task callback with the leader fence its durable effects
/// must prove inside their own SQL transaction.
pub(crate) async fn with_leader_fence<F>(fence: LeaderFence, future: F) -> F::Output
where
    F: std::future::Future,
{
    LEADER_FENCE.scope(fence, future).await
}

fn current_leader_fence() -> Option<LeaderFence> {
    LEADER_FENCE.try_with(Clone::clone).ok()
}

/// Whether one serialized coordination transaction shares or excludes other
/// holders of an advisory session lock key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum SessionLockMode {
    Shared,
    Exclusive,
}

/// One session advisory lock a serialized coordination transaction pre-locks
/// before `BEGIN`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionLockKey {
    key: String,
    mode: SessionLockMode,
}

impl SessionLockKey {
    pub(crate) fn exclusive(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            mode: SessionLockMode::Exclusive,
        }
    }

    pub(crate) fn shared(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            mode: SessionLockMode::Shared,
        }
    }

    #[cfg(any(feature = "postgres", test))]
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    #[cfg(any(feature = "postgres", test))]
    pub(crate) const fn mode(&self) -> SessionLockMode {
        self.mode
    }
}

/// Sort session locks by key and deduplicate them, with an exclusive entry
/// dominating a shared entry for the same key. Acquisition uses this order and
/// release walks it in reverse.
pub(crate) fn normalize_session_lock_keys(keys: Vec<SessionLockKey>) -> Vec<SessionLockKey> {
    let mut sorted = keys;
    sorted.sort_by(|left, right| left.key.cmp(&right.key));
    let mut normalized: Vec<SessionLockKey> = Vec::with_capacity(sorted.len());
    for entry in sorted {
        if let Some(existing) = normalized.last_mut()
            && existing.key == entry.key
        {
            if entry.mode == SessionLockMode::Exclusive {
                existing.mode = SessionLockMode::Exclusive;
            }
            continue;
        }
        normalized.push(entry);
    }
    normalized
}

#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    pub backend: DatabaseBackend,
    pub path: String,
    pub busy_timeout_ms: u32,
    pub wal: bool,
    pub synchronous: String,
    pub read_only: bool,
    pub journal_size_limit: Option<u64>,
    /// The environment variable name holding the PostgreSQL connection URL.
    pub url_env: Option<String>,
    /// The configuration path used to resolve environment-backed references
    /// from the config-adjacent env file, when known.
    pub config_path: Option<PathBuf>,
    pub pool_max_connections: u32,
}

/// Bounded, generation-selected retention work.  Each loop iteration uses a
/// separate SQLite transaction so maintenance never holds the write lock
/// while yielding for another batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionCleanupPolicy {
    pub request_days: u64,
    pub event_days: u64,
    pub ping_days: u64,
    pub operational_event_days: u64,
    pub routing_decision_days: u64,
    pub rollup_days: u64,
    pub price_snapshot_days: u64,
    pub model_info_observation_seconds: u64,
    pub max_rows_per_batch: u32,
    pub max_batches: u32,
    pub max_tick_duration: Duration,
    /// The rows one tick retires before it stops.
    ///
    /// The target governs how many batches a tick runs. The time budget is
    /// what actually bounds the tick.
    pub target_rows_per_tick: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetentionCleanupReport {
    pub batches_completed: u32,
    pub rows_changed: u64,
    /// The tick stopped on the batch bound or the time budget.
    pub budget_exhausted: bool,
    /// The tick retired at least the configured row target.
    pub target_reached: bool,
    /// A batch changed nothing, so the eligible set is empty.
    pub exhausted: bool,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            backend: DatabaseBackend::Sqlite,
            path: ":memory:".to_owned(),
            busy_timeout_ms: 5_000,
            wal: true,
            synchronous: "NORMAL".to_owned(),
            read_only: false,
            journal_size_limit: None,
            url_env: None,
            config_path: None,
            pool_max_connections: 8,
        }
    }
}

impl From<&crate::config::DatabaseConfig> for DatabaseConfig {
    fn from(config: &crate::config::DatabaseConfig) -> Self {
        Self {
            backend: config.backend,
            path: config.path.clone(),
            busy_timeout_ms: config.busy_timeout_ms,
            wal: config.wal,
            synchronous: config.synchronous.clone(),
            read_only: false,
            journal_size_limit: config.journal_size_limit,
            url_env: config.url_env.clone(),
            config_path: None,
            pool_max_connections: config.pool_max_connections,
        }
    }
}

impl DatabaseConfig {
    /// Convert the configuration database section while retaining the
    /// configuration path needed to resolve the PostgreSQL URL from the
    /// config-adjacent env file.
    pub fn from_config_near(
        config: &crate::config::DatabaseConfig,
        config_path: Option<&Path>,
    ) -> Self {
        let mut converted = Self::from(config);
        converted.config_path = config_path.map(Path::to_path_buf);
        converted
    }
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("database connection is closed")]
    Closed,
    #[error("database is read-only")]
    ReadOnly,
    #[error("shared task leadership lease is no longer held")]
    LeaseLost,
    #[error("SQLite busy/locked during {operation} after {busy_timeout_ms} ms: {source}")]
    Busy {
        operation: String,
        busy_timeout_ms: u32,
        #[source]
        source: Box<SqliteError>,
    },
    #[error("SQLite operation failed during {operation}: {source}")]
    Sqlite {
        operation: String,
        #[source]
        source: Box<SqliteError>,
    },
    #[error("SQLite transaction body failed and was rolled back: {source}")]
    Transaction {
        #[source]
        source: Box<SqliteError>,
    },
    #[error("SQLite ROLLBACK failed after a transaction error: {source}")]
    RollbackFailed {
        #[source]
        source: Box<SqliteError>,
        operation: Box<DatabaseError>,
    },
    #[error("SQLite COMMIT failed; transaction state was checked and rolled back: {source}")]
    CommitFailed {
        #[source]
        source: Box<SqliteError>,
        rollback_error: Option<Box<SqliteError>>,
    },
    #[error("database integrity check failed: {detail}")]
    Integrity { detail: String },
    #[error("migration checksum mismatch for {name}: expected {expected}, got {actual}")]
    MigrationChecksumMismatch {
        name: String,
        expected: String,
        actual: String,
    },
    #[error("database has unknown applied migration version {version}")]
    UnknownMigration { version: i64 },
    #[error("migration {version} has ledger name {actual:?}, expected {expected:?}")]
    MigrationNameMismatch {
        version: i64,
        expected: String,
        actual: String,
    },
    #[error("database schema requires migrations but is read-only")]
    ReadOnlyMigration,
    #[error("database migration failed: {detail}")]
    MigrationFailed { detail: String },
    #[error("database worker semaphore closed")]
    WorkerClosed,
    #[error("database query failed during {operation}: {source}")]
    Query {
        operation: String,
        #[source]
        source: Box<sql::Error>,
    },
    #[error("database backend busy during {operation} after {busy_timeout_ms} ms: {detail}")]
    BackendBusy {
        operation: String,
        busy_timeout_ms: u32,
        detail: String,
    },
    #[error("database backend unavailable during {operation}: {detail}")]
    Unavailable { operation: String, detail: String },
    #[error("database backend does not support required capability: {capability}")]
    UnsupportedCapability { capability: &'static str },
    #[error("database configuration is invalid: {detail}")]
    Configuration { detail: String },
    #[error("database operation contract rejected for {operation}: {reason}")]
    OperationContract {
        operation: String,
        reason: &'static str,
    },
}

impl DatabaseError {
    /// Whether this error is a backend unique/primary-key conflict.
    pub fn is_unique_conflict(&self) -> bool {
        matches!(
            self,
            DatabaseError::Query { source, .. } if source.is_conflict()
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatabaseStats {
    pub calls: u64,
    pub transactions: u64,
}

/// Bounded, secret-free view of the PostgreSQL connection pool.
///
/// SQLite reports no pool projection. The counters are process-local and are
/// observations only; they never influence acquisition or admission.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PostgresPoolDiagnostics {
    pub capacity: usize,
    pub in_use: usize,
    pub idle: usize,
    pub acquire_count: u64,
    pub wait_count: u64,
    pub wait_total_ms: u64,
    pub wait_max_ms: u64,
}

/// The kind of read a gate acquisition carries.
///
/// A read kind names what the acquisition was for, never what it decided.
/// The counters below are bounded observations of the request path's read
/// count; they are not a cache and carry no decision across requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadKind {
    /// The fused admission read: the post-verification facts one request
    /// needs before it is admitted.
    Admission,
    /// The credential read: the access state and, when the access state
    /// allows it, the personal credential.
    Credential,
    /// One inference acquisition that composes credential and admission facts.
    CredentialAdmission,
    /// The read-only browser-session authentication acquisition.
    Session,
}

/// The bounded read counters a test asserts the request path against.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DatabaseReadCounts {
    pub admission_reads: u64,
    pub credential_reads: u64,
    pub credential_admission_reads: u64,
    pub session_reads: u64,
}

/// Internal policy for opportunistic maintenance checkpoints. SQLite's
/// automatic checkpoint threshold remains the hard fallback for WAL growth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CheckpointMaintenancePolicy {
    pub soft_wal_frames: u32,
}

impl CheckpointMaintenancePolicy {
    pub(crate) const DEFAULT_SOFT_WAL_FRAMES: u32 = 256;
    #[cfg(feature = "qualification-db-diagnostics")]
    pub(crate) const MAX_SOFT_WAL_FRAMES: u32 = 1000;

    pub(crate) fn effective() -> Self {
        #[cfg(feature = "qualification-db-diagnostics")]
        if let Some(soft) = qualification_checkpoint_soft_frames_override() {
            return Self {
                soft_wal_frames: soft,
            };
        }
        Self {
            soft_wal_frames: Self::DEFAULT_SOFT_WAL_FRAMES,
        }
    }
}

/// Bounded outcome of one opportunistic maintenance tick. Only scalar frame
/// counts cross this boundary; no SQL text, path, or request detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckpointMaintenanceOutcome {
    /// Rollback-journal qualification has no WAL checkpoint operation.
    #[cfg(feature = "qualification-persist-journal")]
    NotApplicable,
    /// No durable transaction completed since the previous inspection, so no
    /// SQLite work was performed.
    NotDue,
    /// The database gate was already owned by foreground work; the optional
    /// tick deferred instead of queueing behind it.
    GateBusy,
    /// A dedicated SQLite checkpoint reported a bounded busy/incomplete
    /// result. This is distinct from owning or waiting on the primary gate.
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    SqliteBusy,
    /// WAL state was inspected through SQLite and remains below the soft
    /// maintenance threshold.
    BelowThreshold { log_frames: u32 },
    /// A PASSIVE checkpoint ran on the existing worker and reported its
    /// post-checkpoint frame counts.
    Checkpointed {
        log_frames: u32,
        checkpointed_frames: u32,
    },
}

impl CheckpointMaintenanceOutcome {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            #[cfg(feature = "qualification-persist-journal")]
            Self::NotApplicable => "not_applicable",
            Self::NotDue => "not_due",
            Self::GateBusy => "gate_busy",
            #[cfg(feature = "qualification-dedicated-checkpointer")]
            Self::SqliteBusy => "sqlite_busy_or_incomplete",
            Self::BelowThreshold { .. } => "below_threshold",
            Self::Checkpointed { .. } => "checkpointed",
        }
    }
}

#[derive(Debug, Default)]
struct CheckpointMaintenanceStats {
    not_due: AtomicU64,
    gate_busy: AtomicU64,
    below_threshold: AtomicU64,
    checkpointed: AtomicU64,
    failures: AtomicU64,
    last_log_frames: AtomicU64,
    last_checkpointed_frames: AtomicU64,
}

#[cfg(feature = "qualification-db-diagnostics")]
impl CheckpointMaintenanceStats {
    fn snapshot(
        &self,
        soft_threshold_frames: u32,
    ) -> super::qualification::QualificationCheckpointMaintenance {
        super::qualification::QualificationCheckpointMaintenance {
            soft_threshold_frames,
            not_due: self.not_due.load(Ordering::Relaxed),
            gate_busy: self.gate_busy.load(Ordering::Relaxed),
            below_threshold: self.below_threshold.load(Ordering::Relaxed),
            checkpointed: self.checkpointed.load(Ordering::Relaxed),
            failures: self.failures.load(Ordering::Relaxed),
            last_log_frames: self.last_log_frames.load(Ordering::Relaxed),
            last_checkpointed_frames: self.last_checkpointed_frames.load(Ordering::Relaxed),
        }
    }
}

struct DatabaseInner {
    connection: Option<AsyncConnection>,
    #[cfg(feature = "postgres")]
    postgres: Option<Arc<PostgresPool>>,
    gate: Arc<Semaphore>,
    closed: AtomicBool,
    physical_closed: AtomicBool,
    calls: AtomicU64,
    transactions: AtomicU64,
    admission_reads: AtomicU64,
    credential_reads: AtomicU64,
    credential_admission_reads: AtomicU64,
    session_reads: AtomicU64,
    config: DatabaseConfig,
    #[cfg(feature = "qualification-persist-journal")]
    persist_journal_candidate: bool,
    #[cfg(feature = "qualification-persist-journal")]
    worker_io_attribution: bool,
    checkpoint_stats: CheckpointMaintenanceStats,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    dedicated_checkpointer: Mutex<Option<DedicatedCheckpointer>>,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    commit_sequence: AtomicU64,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    maintenance_watermark: AtomicU64,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    commit_notify: Arc<Notify>,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    dedicated_close_result: AtomicU64,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    dedicated_was_enabled: AtomicBool,
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    dedicated_stats: Arc<DedicatedCheckpointerStats>,
    #[cfg(feature = "qualification-db-diagnostics")]
    qualification: Arc<super::qualification::QualificationCollector>,
}

#[cfg(feature = "qualification-dedicated-checkpointer")]
struct DedicatedCheckpointer {
    connection: AsyncConnection,
}

#[cfg(feature = "qualification-dedicated-checkpointer")]
#[derive(Debug, Default)]
struct DedicatedCheckpointerStats {
    event_wakes: AtomicU64,
    noop_observations: AtomicU64,
    passive_attempts: AtomicU64,
    passive_progress: AtomicU64,
    passive_completed: AtomicU64,
    busy_or_incomplete: AtomicU64,
    failures: AtomicU64,
    max_log_frames: AtomicU64,
    max_checkpointed_frames: AtomicU64,
    last_log_frames: AtomicU64,
    last_checkpointed_frames: AtomicU64,
    elapsed_count: AtomicU64,
    elapsed_max_us: AtomicU64,
    elapsed_histogram: [AtomicU64; 6],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransactionKind {
    Publication,
    Finalization,
    Other,
}

impl TransactionKind {
    #[cfg(feature = "qualification-db-diagnostics")]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Publication => "publication",
            Self::Finalization => "finalization",
            Self::Other => "other",
        }
    }
}

#[cfg(feature = "qualification-db-diagnostics")]
struct TransactionEnvelope<R> {
    outcome: TransactionCallResult<R>,
    phase: TransactionPhase,
}

#[cfg(feature = "qualification-db-diagnostics")]
enum TransactionCallResult<R> {
    Begin(SqliteError),
    Completed(Result<R, TransactionResult>),
}

#[cfg(feature = "qualification-db-diagnostics")]
struct TransactionPhase {
    worker_queue_us: u64,
    begin_us: u64,
    body_us: u64,
    commit_us: Option<u64>,
    worker_finished_at: Instant,
}

/// Bounded replay budget for PostgreSQL serializable transactions.
///
/// A serializable transaction that loses an advisory-lock wait or a
/// concurrent write conflict fails with SQLSTATE 40001. Replaying the
/// whole transaction gives it a fresh snapshot; the bound keeps a hot
/// conflict from becoming an unbounded retry loop.
const SERIALIZATION_RETRY_ATTEMPTS: usize = 8;

/// One async SQLite connection with a single serialized operation gate.
#[derive(Clone)]
pub struct Database {
    inner: Arc<DatabaseInner>,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Database")
            .field("path", &self.inner.config.path)
            .field("read_only", &self.inner.config.read_only)
            .field("closed", &self.inner.closed.load(Ordering::Acquire))
            .finish()
    }
}

impl Database {
    pub async fn open(config: DatabaseConfig) -> Result<Self, DatabaseError> {
        #[cfg(feature = "qualification-persist-journal")]
        let persist_journal_candidate = qualification_persist_journal_toggle()?;
        #[cfg(feature = "qualification-persist-journal")]
        let worker_io_attribution = qualification_worker_io_attribution_toggle()?;
        #[cfg(not(feature = "qualification-persist-journal"))]
        let worker_io_attribution = false;
        #[cfg(not(feature = "qualification-persist-journal"))]
        let persist_journal_candidate = false;
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        let dedicated_enabled = qualification_dedicated_checkpointer_toggle()?;
        #[cfg(not(feature = "qualification-dedicated-checkpointer"))]
        let dedicated_enabled = false;
        Self::open_with_toggles(
            config,
            dedicated_enabled,
            persist_journal_candidate,
            worker_io_attribution,
        )
        .await
    }

    async fn open_with_toggles(
        config: DatabaseConfig,
        dedicated_enabled: bool,
        persist_journal_candidate: bool,
        worker_io_attribution: bool,
    ) -> Result<Self, DatabaseError> {
        #[cfg(not(feature = "qualification-dedicated-checkpointer"))]
        let _ = dedicated_enabled;
        #[cfg(not(feature = "qualification-persist-journal"))]
        let _ = persist_journal_candidate;
        #[cfg(not(feature = "qualification-persist-journal"))]
        let _ = worker_io_attribution;
        validate_config(&config)?;
        #[cfg(feature = "qualification-persist-journal")]
        validate_persist_journal_candidate(&config, persist_journal_candidate, dedicated_enabled)?;
        #[cfg(feature = "qualification-persist-journal")]
        if worker_io_attribution {
            if dedicated_enabled {
                return Err(DatabaseError::Integrity {
                    detail:
                        "worker I/O attribution is incompatible with the dedicated checkpointer"
                            .to_owned(),
                });
            }
            if !persist_journal_candidate && !config.wal {
                return Err(DatabaseError::Integrity {
                    detail: "worker I/O attribution requires the WAL control or PERSIST candidate"
                        .to_owned(),
                });
            }
            #[cfg(not(target_os = "linux"))]
            return Err(DatabaseError::Integrity {
                detail: "worker I/O attribution is supported only on Linux".to_owned(),
            });
        }
        if config.backend == DatabaseBackend::Postgres
            && (dedicated_enabled || persist_journal_candidate || worker_io_attribution)
        {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "sqlite-only qualification mode",
            });
        }
        #[cfg(feature = "postgres")]
        let postgres = match config.backend {
            DatabaseBackend::Sqlite => None,
            DatabaseBackend::Postgres => Some(PostgresPool::open(&config).await?),
        };
        #[cfg(not(feature = "postgres"))]
        if config.backend == DatabaseBackend::Postgres {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "postgres feature",
            });
        }
        let connection = if config.backend == DatabaseBackend::Postgres {
            None
        } else {
            Some(
                if config.read_only && config.path != ":memory:" {
                    let uri = format!("file:{}?mode=ro", percent_encode_path(&config.path));
                    AsyncConnection::open_with_flags(
                        uri,
                        tokio_rusqlite::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                            | tokio_rusqlite::rusqlite::OpenFlags::SQLITE_OPEN_URI,
                    )
                    .await
                } else if config.path == ":memory:" {
                    AsyncConnection::open_in_memory().await
                } else {
                    AsyncConnection::open(&config.path).await
                }
                .map_err(|source| map_sqlite("open", config.busy_timeout_ms, source))?,
            )
        };

        let database = Self {
            inner: Arc::new(DatabaseInner {
                connection,
                #[cfg(feature = "postgres")]
                postgres,
                gate: Arc::new(Semaphore::new(1)),
                closed: AtomicBool::new(false),
                physical_closed: AtomicBool::new(false),
                calls: AtomicU64::new(0),
                transactions: AtomicU64::new(0),
                admission_reads: AtomicU64::new(0),
                credential_reads: AtomicU64::new(0),
                credential_admission_reads: AtomicU64::new(0),
                session_reads: AtomicU64::new(0),
                config,
                #[cfg(feature = "qualification-persist-journal")]
                persist_journal_candidate,
                #[cfg(feature = "qualification-persist-journal")]
                worker_io_attribution,
                checkpoint_stats: CheckpointMaintenanceStats::default(),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                dedicated_checkpointer: Mutex::new(None),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                commit_sequence: AtomicU64::new(0),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                maintenance_watermark: AtomicU64::new(0),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                commit_notify: Arc::new(Notify::new()),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                dedicated_close_result: AtomicU64::new(0),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                dedicated_was_enabled: AtomicBool::new(false),
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                dedicated_stats: Arc::new(DedicatedCheckpointerStats::default()),
                #[cfg(feature = "qualification-db-diagnostics")]
                qualification: Arc::new(super::qualification::QualificationCollector::new()),
            }),
        };
        #[cfg(feature = "qualification-persist-journal")]
        if worker_io_attribution {
            database.inner.qualification.enable_worker_io_attribution();
        }
        if let Err(error) = database.configure().await {
            let _ = database.close().await;
            return Err(error);
        }
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        if database.backend() == BackendKind::Sqlite
            && dedicated_enabled
            && let Err(error) = database.open_dedicated_checkpointer().await
        {
            let _ = database.close().await;
            return Err(error);
        }
        Ok(database)
    }

    pub fn config(&self) -> &DatabaseConfig {
        &self.inner.config
    }

    /// The selected persistence backend for this opened database.
    pub fn backend(&self) -> BackendKind {
        match self.inner.config.backend {
            DatabaseBackend::Sqlite => BackendKind::Sqlite,
            DatabaseBackend::Postgres => BackendKind::PostgreSql,
        }
    }

    /// The capabilities visible to domain callers for this backend.
    pub fn capabilities(&self) -> PersistenceCapabilities {
        match self.backend() {
            BackendKind::Sqlite => PersistenceCapabilities::sqlite(),
            BackendKind::PostgreSql => PersistenceCapabilities::postgresql(),
        }
    }

    fn sqlite_connection(&self) -> Result<AsyncConnection, DatabaseError> {
        self.inner
            .connection
            .clone()
            .ok_or(DatabaseError::UnsupportedCapability {
                capability: "sqlite connection",
            })
    }

    #[cfg(feature = "postgres")]
    pub(crate) async fn postgres_lease(
        &self,
        operation: &str,
    ) -> Result<PostgresLease, DatabaseError> {
        let pool = self.postgres_pool()?;
        pool.acquire(operation).await
    }

    #[cfg(feature = "postgres")]
    fn postgres_pool(&self) -> Result<Arc<PostgresPool>, DatabaseError> {
        self.inner
            .postgres
            .clone()
            .ok_or(DatabaseError::UnsupportedCapability {
                capability: "postgres backend",
            })
    }

    fn record_sql_call(&self, kind: Option<ReadKind>) {
        self.inner.calls.fetch_add(1, Ordering::Relaxed);
        match kind {
            Some(ReadKind::Admission) => {
                self.inner.admission_reads.fetch_add(1, Ordering::Relaxed);
            }
            Some(ReadKind::Credential) => {
                self.inner.credential_reads.fetch_add(1, Ordering::Relaxed);
            }
            Some(ReadKind::CredentialAdmission) => {
                self.inner
                    .credential_admission_reads
                    .fetch_add(1, Ordering::Relaxed);
            }
            Some(ReadKind::Session) => {
                self.inner.session_reads.fetch_add(1, Ordering::Relaxed);
            }
            None => {}
        }
    }

    pub fn stats(&self) -> DatabaseStats {
        DatabaseStats {
            calls: self.inner.calls.load(Ordering::Relaxed),
            transactions: self.inner.transactions.load(Ordering::Relaxed),
        }
    }

    /// Bounded PostgreSQL pool diagnostics; `None` for SQLite or when the
    /// compiled backend feature is absent.
    pub fn postgres_pool_diagnostics(&self) -> Option<PostgresPoolDiagnostics> {
        #[cfg(feature = "postgres")]
        {
            self.inner.postgres.as_ref().map(|pool| pool.diagnostics())
        }
        #[cfg(not(feature = "postgres"))]
        {
            None
        }
    }

    /// The bounded read counters. Each counter names an acquisition, never a
    /// decision, and nothing it reports survives the request that made it.
    pub fn read_counts(&self) -> DatabaseReadCounts {
        DatabaseReadCounts {
            admission_reads: self.inner.admission_reads.load(Ordering::Relaxed),
            credential_reads: self.inner.credential_reads.load(Ordering::Relaxed),
            credential_admission_reads: self
                .inner
                .credential_admission_reads
                .load(Ordering::Relaxed),
            session_reads: self.inner.session_reads.load(Ordering::Relaxed),
        }
    }

    pub(crate) fn transaction_count(&self) -> u64 {
        self.inner.transactions.load(Ordering::Relaxed)
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    pub(crate) fn checkpoint_event_notification(&self) -> Option<Arc<Notify>> {
        self.dedicated_is_enabled()
            .then(|| Arc::clone(&self.inner.commit_notify))
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    fn dedicated_is_enabled(&self) -> bool {
        self.inner.dedicated_was_enabled.load(Ordering::Acquire)
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    fn signal_successful_commit(&self) {
        let guard = self
            .inner
            .dedicated_checkpointer
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if guard.is_some() {
            self.inner.commit_sequence.fetch_add(1, Ordering::Release);
            self.inner
                .dedicated_stats
                .event_wakes
                .fetch_add(1, Ordering::Relaxed);
            self.inner.commit_notify.notify_one();
        }
    }

    #[cfg(feature = "qualification-db-diagnostics")]
    pub fn qualification_snapshot(&self) -> Option<crate::db::QualificationDbSnapshot> {
        let mut snapshot = self.inner.qualification.snapshot()?;
        snapshot.admission_reads = self.inner.admission_reads.load(Ordering::Relaxed);
        snapshot.credential_reads = self.inner.credential_reads.load(Ordering::Relaxed);
        snapshot.credential_admission_reads = self
            .inner
            .credential_admission_reads
            .load(Ordering::Relaxed);
        snapshot.session_reads = self.inner.session_reads.load(Ordering::Relaxed);
        snapshot.checkpoint_maintenance = self
            .inner
            .checkpoint_stats
            .snapshot(CheckpointMaintenancePolicy::effective().soft_wal_frames);
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        {
            snapshot.dedicated_checkpointer =
                self.dedicated_qualification_snapshot(snapshot.effective.wal_autocheckpoint_pages);
        }
        Some(snapshot)
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    fn dedicated_qualification_snapshot(
        &self,
        primary_autocheckpoint_pages: u64,
    ) -> super::qualification::QualificationDedicatedCheckpointer {
        let stats = &self.inner.dedicated_stats;
        let elapsed_count = stats.elapsed_count.load(Ordering::Relaxed);
        let p95 = if elapsed_count == 0 {
            None
        } else {
            let rank = elapsed_count.saturating_mul(95).saturating_add(99) / 100;
            let upper_bounds = [100, 1_000, 10_000, 100_000, 1_000_000, u64::MAX];
            let mut cumulative = 0u64;
            let mut value = u64::MAX;
            for (index, upper_bound) in upper_bounds.into_iter().enumerate() {
                cumulative = cumulative
                    .saturating_add(stats.elapsed_histogram[index].load(Ordering::Relaxed));
                if cumulative >= rank {
                    value = upper_bound;
                    break;
                }
            }
            Some(value)
        };
        let enabled = self.dedicated_is_enabled();
        let close_result = match self.inner.dedicated_close_result.load(Ordering::Acquire) {
            1 => Some("closed".to_owned()),
            2 => Some("failed".to_owned()),
            _ => None,
        };
        super::qualification::QualificationDedicatedCheckpointer {
            enabled,
            primary_wal_autocheckpoint_pages: primary_autocheckpoint_pages,
            dedicated_journal_mode: enabled.then(|| "wal".to_owned()),
            dedicated_synchronous: enabled.then(|| "NORMAL".to_owned()),
            dedicated_wal_autocheckpoint_pages: enabled.then_some(0),
            event_wakes: stats.event_wakes.load(Ordering::Relaxed),
            noop_observations: stats.noop_observations.load(Ordering::Relaxed),
            passive_attempts: stats.passive_attempts.load(Ordering::Relaxed),
            passive_progress: stats.passive_progress.load(Ordering::Relaxed),
            passive_completed: stats.passive_completed.load(Ordering::Relaxed),
            busy_or_incomplete: stats.busy_or_incomplete.load(Ordering::Relaxed),
            failures: stats.failures.load(Ordering::Relaxed),
            max_log_frames: stats.max_log_frames.load(Ordering::Relaxed),
            max_checkpointed_frames: stats.max_checkpointed_frames.load(Ordering::Relaxed),
            last_log_frames: stats.last_log_frames.load(Ordering::Relaxed),
            last_checkpointed_frames: stats.last_checkpointed_frames.load(Ordering::Relaxed),
            elapsed_count,
            elapsed_max_us: stats.elapsed_max_us.load(Ordering::Relaxed),
            elapsed_p95_upper_bound_us: p95,
            close_result,
            process_thread_count: process_thread_count(),
        }
    }

    pub async fn close(&self) -> Result<(), DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            self.inner.closed.store(true, Ordering::Release);
            if self.inner.physical_closed.swap(true, Ordering::AcqRel) {
                return Ok(());
            }
            #[cfg(feature = "postgres")]
            if let Some(pool) = self.inner.postgres.as_ref() {
                pool.close();
            }
            return Ok(());
        }
        let permit = self
            .inner
            .gate
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| DatabaseError::WorkerClosed)?;
        self.inner.closed.store(true, Ordering::Release);
        if self.inner.physical_closed.swap(true, Ordering::AcqRel) {
            drop(permit);
            return Ok(());
        }
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        let dedicated_result = self.close_dedicated_checkpointer().await;
        let result = match self.sqlite_connection() {
            Ok(connection) => connection.close().await.map_err(|error| match error {
                AsyncSqliteError::Close((_, source)) => {
                    map_sqlite("close", self.inner.config.busy_timeout_ms, source)
                }
                AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
                AsyncSqliteError::Error(source) => {
                    map_sqlite("close", self.inner.config.busy_timeout_ms, source)
                }
                _ => DatabaseError::WorkerClosed,
            }),
            Err(error) => Err(error),
        };
        drop(permit);
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        dedicated_result?;
        result
    }

    pub async fn call<F, R>(&self, operation: F) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<R, SqliteError> + Send + 'static,
        R: Send + 'static,
    {
        self.call_inner(None, operation).await
    }

    /// One gate acquisition whose read kind is counted.
    ///
    /// The kind is an observation only: it names what the acquisition was
    /// for, and the operation still owns its own SQL and its own decision.
    pub async fn call_with_read_kind<F, R>(
        &self,
        kind: ReadKind,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<R, SqliteError> + Send + 'static,
        R: Send + 'static,
    {
        self.call_inner(Some(kind), operation).await
    }

    async fn call_inner<F, R>(
        &self,
        kind: Option<ReadKind>,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<R, SqliteError> + Send + 'static,
        R: Send + 'static,
    {
        let permit = self.acquire_permit().await?;
        self.inner.calls.fetch_add(1, Ordering::Relaxed);
        match kind {
            Some(ReadKind::Admission) => {
                self.inner.admission_reads.fetch_add(1, Ordering::Relaxed);
            }
            Some(ReadKind::Credential) => {
                self.inner.credential_reads.fetch_add(1, Ordering::Relaxed);
            }
            Some(ReadKind::CredentialAdmission) => {
                self.inner
                    .credential_admission_reads
                    .fetch_add(1, Ordering::Relaxed);
            }
            Some(ReadKind::Session) => {
                self.inner.session_reads.fetch_add(1, Ordering::Relaxed);
            }
            None => {}
        }
        let connection = self.sqlite_connection()?;
        let result = connection
            .call(move |connection| {
                let result = operation(connection);
                drop(permit);
                result
            })
            .await;
        result.map_err(|error| match error {
            AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
            AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                map_sqlite("call", self.inner.config.busy_timeout_ms, source)
            }
            _ => DatabaseError::WorkerClosed,
        })
    }

    pub async fn with_transaction<F, R>(&self, operation: F) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<R, SqliteError> + Send + 'static,
        R: Send + 'static,
    {
        self.with_transaction_kind(TransactionKind::Other, false, operation)
            .await
    }

    async fn with_transaction_kind<F, R>(
        &self,
        kind: TransactionKind,
        read_only_snapshot: bool,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut SqliteConnection) -> Result<R, SqliteError> + Send + 'static,
        R: Send + 'static,
    {
        #[cfg(not(feature = "qualification-db-diagnostics"))]
        let _ = kind;
        if self.inner.config.read_only && !read_only_snapshot {
            return Err(DatabaseError::ReadOnly);
        }
        #[cfg(feature = "qualification-db-diagnostics")]
        let started_at = Instant::now();
        #[cfg(feature = "qualification-db-diagnostics")]
        let gate_started_at = Instant::now();
        let permit = self.acquire_permit().await?;
        #[cfg(feature = "qualification-db-diagnostics")]
        let gate_wait_us = elapsed_us(gate_started_at);
        self.inner.calls.fetch_add(1, Ordering::Relaxed);
        self.inner.transactions.fetch_add(1, Ordering::Relaxed);
        let timeout = self.inner.config.busy_timeout_ms;
        #[cfg(feature = "qualification-persist-journal")]
        let worker_io_attribution = self.inner.worker_io_attribution;
        #[cfg(feature = "qualification-persist-journal")]
        let qualification = worker_io_attribution.then(|| Arc::clone(&self.inner.qualification));
        #[cfg(feature = "qualification-db-diagnostics")]
        let call_started_at = Instant::now();
        let connection = self.sqlite_connection()?;
        let result = connection
            .call(move |connection| {
                // tokio-rusqlite queues this closure independently of the
                // caller's future. Keep the serialization gate with the
                // queued work so canceling the caller cannot release the gate
                // while its SQLite operation is still waiting to execute.
                let _permit = permit;
                #[cfg(feature = "qualification-persist-journal")]
                let worker_write_bytes_before = if worker_io_attribution {
                    match read_worker_write_bytes() {
                        Ok(value) => Some(value),
                        Err(_) => {
                            // `qualification` is built exactly when
                            // `worker_io_attribution` is set; a missing
                            // collector is a wiring bug, not a reason to
                            // panic the database worker.
                            if let Some(collector) = qualification.as_ref() {
                                collector.record_worker_io_failure();
                            } else {
                                debug_assert!(false, "worker I/O attribution collector is missing");
                            }
                            None
                        }
                    }
                } else {
                    None
                };
                #[cfg(feature = "qualification-db-diagnostics")]
                let worker_started_at = Instant::now();
                #[cfg(feature = "qualification-db-diagnostics")]
                let worker_queue_us = elapsed_us(call_started_at);
                #[cfg(feature = "qualification-db-diagnostics")]
                let begin_started_at = Instant::now();
                let begin_statement = if read_only_snapshot {
                    "BEGIN"
                } else {
                    "BEGIN IMMEDIATE"
                };
                let begin_result = connection.execute_batch(begin_statement);
                #[cfg(feature = "qualification-db-diagnostics")]
                let begin_us = elapsed_us(begin_started_at);
                #[cfg(not(feature = "qualification-db-diagnostics"))]
                begin_result?;
                #[cfg(feature = "qualification-db-diagnostics")]
                if let Err(source) = begin_result {
                    #[cfg(feature = "qualification-db-diagnostics")]
                    let phase = TransactionPhase {
                        worker_queue_us,
                        begin_us,
                        body_us: 0,
                        commit_us: None,
                        worker_finished_at: Instant::now(),
                    };
                    #[cfg(feature = "qualification-db-diagnostics")]
                    return Ok(TransactionEnvelope {
                        outcome: TransactionCallResult::Begin(source),
                        phase,
                    });
                }

                #[cfg(feature = "qualification-db-diagnostics")]
                let body_started_at = Instant::now();
                let body_result = operation(connection);
                #[cfg(feature = "qualification-db-diagnostics")]
                let body_us = elapsed_us(body_started_at);
                #[cfg(feature = "qualification-db-diagnostics")]
                let mut commit_us = None;
                let transaction_result = match body_result {
                    Ok(value) => {
                        #[cfg(feature = "qualification-db-diagnostics")]
                        let commit_started_at = Instant::now();
                        let commit_result = connection.execute_batch("COMMIT");
                        #[cfg(feature = "qualification-db-diagnostics")]
                        {
                            commit_us = Some(elapsed_us(commit_started_at));
                        }
                        match commit_result {
                            Ok(()) => Ok(value),
                            Err(commit) => {
                                let rollback_error = connection.execute_batch("ROLLBACK").err();
                                Err(TransactionResult::Commit {
                                    commit,
                                    rollback_error,
                                })
                            }
                        }
                    }
                    Err(operation_error) => match connection.execute_batch("ROLLBACK") {
                        Ok(()) => Err(TransactionResult::Body {
                            operation: operation_error,
                        }),
                        Err(rollback) => Err(TransactionResult::Rollback {
                            operation: operation_error,
                            rollback,
                        }),
                    },
                };
                #[cfg(feature = "qualification-persist-journal")]
                if let Some(before) = worker_write_bytes_before {
                    if let Some(collector) = qualification.as_ref() {
                        match read_worker_write_bytes()
                            .ok()
                            .and_then(|after| after.checked_sub(before))
                        {
                            Some(delta) if transaction_result.is_ok() => {
                                collector.record_worker_io(kind, delta);
                            }
                            Some(_) => {}
                            None => collector.record_worker_io_failure(),
                        }
                    } else {
                        debug_assert!(false, "worker I/O attribution collector is missing");
                    }
                }
                #[cfg(feature = "qualification-db-diagnostics")]
                let phase = TransactionPhase {
                    worker_queue_us,
                    begin_us,
                    body_us,
                    commit_us,
                    worker_finished_at: Instant::now(),
                };
                #[cfg(feature = "qualification-db-diagnostics")]
                {
                    let _ = worker_started_at;
                    Ok(TransactionEnvelope {
                        outcome: TransactionCallResult::Completed(transaction_result),
                        phase,
                    })
                }
                #[cfg(not(feature = "qualification-db-diagnostics"))]
                {
                    Ok(transaction_result)
                }
            })
            .await;
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        if matches!(
            &result,
            Ok(TransactionEnvelope {
                outcome: TransactionCallResult::Completed(Ok(_)),
                ..
            })
        ) {
            self.signal_successful_commit();
        }
        #[cfg(feature = "qualification-db-diagnostics")]
        let total_us = elapsed_us(started_at);
        match result {
            Err(AsyncSqliteError::ConnectionClosed) => Err(DatabaseError::Closed),
            Err(AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source)) => {
                #[cfg(feature = "qualification-db-diagnostics")]
                self.inner
                    .qualification
                    .record(super::qualification::QualificationRecordInput {
                        kind,
                        gate_wait_us,
                        worker_queue_us: 0,
                        begin_us: 0,
                        body_us: 0,
                        commit_us: None,
                        worker_return_us: 0,
                        total_us,
                        success: false,
                    });
                Err(map_sqlite("transaction", timeout, source))
            }
            Err(_) => {
                #[cfg(feature = "qualification-db-diagnostics")]
                self.inner
                    .qualification
                    .record(super::qualification::QualificationRecordInput {
                        kind,
                        gate_wait_us,
                        worker_queue_us: 0,
                        begin_us: 0,
                        body_us: 0,
                        commit_us: None,
                        worker_return_us: 0,
                        total_us,
                        success: false,
                    });
                Err(DatabaseError::WorkerClosed)
            }
            #[cfg(feature = "qualification-db-diagnostics")]
            Ok(envelope) => {
                let success = matches!(&envelope.outcome, TransactionCallResult::Completed(Ok(_)));
                self.inner
                    .qualification
                    .record(super::qualification::QualificationRecordInput {
                        kind,
                        gate_wait_us,
                        worker_queue_us: envelope.phase.worker_queue_us,
                        begin_us: envelope.phase.begin_us,
                        body_us: envelope.phase.body_us,
                        commit_us: envelope.phase.commit_us,
                        worker_return_us: elapsed_us(envelope.phase.worker_finished_at),
                        total_us,
                        success,
                    });
                match envelope.outcome {
                    TransactionCallResult::Begin(source) => {
                        Err(map_sqlite("transaction", timeout, source))
                    }
                    TransactionCallResult::Completed(Ok(value)) => Ok(value),
                    TransactionCallResult::Completed(Err(TransactionResult::Body {
                        operation,
                    })) => Err(map_sqlite("transaction body", timeout, operation)),
                    TransactionCallResult::Completed(Err(TransactionResult::Rollback {
                        operation,
                        rollback,
                    })) => {
                        self.inner.closed.store(true, Ordering::Release);
                        let error = DatabaseError::RollbackFailed {
                            source: Box::new(rollback),
                            operation: Box::new(DatabaseError::Transaction {
                                source: Box::new(operation),
                            }),
                        };
                        let _ = self.close().await;
                        Err(error)
                    }
                    TransactionCallResult::Completed(Err(TransactionResult::Commit {
                        commit,
                        rollback_error,
                    })) => {
                        let rollback_failed = rollback_error.is_some();
                        let error = DatabaseError::CommitFailed {
                            source: Box::new(commit),
                            rollback_error: rollback_error.map(Box::new),
                        };
                        if rollback_failed {
                            self.inner.closed.store(true, Ordering::Release);
                            let _ = self.close().await;
                        }
                        Err(error)
                    }
                }
            }
            #[cfg(not(feature = "qualification-db-diagnostics"))]
            Ok(Ok(value)) => Ok(value),
            #[cfg(not(feature = "qualification-db-diagnostics"))]
            Ok(Err(TransactionResult::Body { operation })) => {
                Err(map_sqlite("transaction body", timeout, operation))
            }
            #[cfg(not(feature = "qualification-db-diagnostics"))]
            Ok(Err(TransactionResult::Rollback {
                operation,
                rollback,
            })) => {
                self.inner.closed.store(true, Ordering::Release);
                let error = DatabaseError::RollbackFailed {
                    source: Box::new(rollback),
                    operation: Box::new(DatabaseError::Transaction {
                        source: Box::new(operation),
                    }),
                };
                let _ = self.close().await;
                Err(error)
            }
            #[cfg(not(feature = "qualification-db-diagnostics"))]
            Ok(Err(TransactionResult::Commit {
                commit,
                rollback_error,
            })) => {
                let rollback_failed = rollback_error.is_some();
                let error = DatabaseError::CommitFailed {
                    source: Box::new(commit),
                    rollback_error: rollback_error.map(Box::new),
                };
                if rollback_failed {
                    self.inner.closed.store(true, Ordering::Release);
                    let _ = self.close().await;
                }
                Err(error)
            }
        }
    }

    /// Execute one closure against the backend-neutral SQL facade.
    ///
    /// SQLite runs the closure on its serialized worker connection.
    /// PostgreSQL leases one bounded connection and runs the same closure on
    /// a blocking thread while the async driver connection task stays on the
    /// current-thread runtime.
    pub async fn sql_call<F, R>(&self, operation: F) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        self.sql_call_inner(None, None, operation).await
    }

    /// One SQL call whose read kind is counted.
    pub async fn sql_call_with_read_kind<F, R>(
        &self,
        kind: ReadKind,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        self.sql_call_inner(Some(kind), None, operation).await
    }

    async fn sql_call_inner<F, R>(
        &self,
        kind: Option<ReadKind>,
        snapshot: Option<OperationSpec>,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        if let Some(fence) = current_leader_fence() {
            return self
                .sql_with_checked_transaction(
                    TransactionKind::Other,
                    snapshot,
                    Some(fence),
                    operation,
                )
                .await;
        }
        match self.inner.config.backend {
            DatabaseBackend::Sqlite => {
                let permit = self.acquire_permit().await?;
                self.record_sql_call(kind);
                let connection = self.sqlite_connection()?;
                let captured: Arc<std::sync::Mutex<Option<sql::Error>>> =
                    Arc::new(std::sync::Mutex::new(None));
                let capture = Arc::clone(&captured);
                let timeout = self.inner.config.busy_timeout_ms;
                let result = connection
                    .call(move |connection| {
                        let trace: sql::SharedExecutionTrace = std::rc::Rc::default();
                        let mut sql_connection = if snapshot.is_some() {
                            sql::Connection::sqlite_with_trace(connection, trace.clone())
                        } else {
                            sql::Connection::sqlite(connection)
                        };
                        let outcome = operation(&mut sql_connection).and_then(|value| {
                            if let Some(spec) = snapshot {
                                validate_execution_trace(spec, &trace.borrow(), true)?;
                            }
                            Ok(value)
                        });
                        drop(permit);
                        match outcome {
                            Ok(value) => Ok(value),
                            Err(error) => {
                                *capture.lock().unwrap_or_else(|error| error.into_inner()) =
                                    Some(error);
                                Err(tokio_rusqlite::rusqlite::Error::InvalidQuery)
                            }
                        }
                    })
                    .await;
                match result {
                    Ok(value) => Ok(value),
                    Err(AsyncSqliteError::ConnectionClosed) => Err(DatabaseError::Closed),
                    Err(AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source)) => {
                        if let Some(error) = captured
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .take()
                        {
                            Err(map_sql_error(
                                DatabaseBackend::Sqlite,
                                timeout,
                                "query",
                                error,
                            ))
                        } else {
                            Err(map_sqlite("query", timeout, source))
                        }
                    }
                    Err(_) => Err(DatabaseError::WorkerClosed),
                }
            }
            DatabaseBackend::Postgres => {
                #[cfg(not(feature = "postgres"))]
                {
                    let _ = (kind, snapshot, operation);
                    Err(DatabaseError::UnsupportedCapability {
                        capability: "postgres feature",
                    })
                }
                #[cfg(feature = "postgres")]
                {
                    Box::pin(async move {
                        self.record_sql_call(kind);
                        let pool = self.postgres_pool()?;
                        // The lease moves into the blocking closure: dropping
                        // this future must not return the connection to the
                        // pool while the query is still running.
                        let lease = pool.acquire("query").await?;
                        let handle = tokio::runtime::Handle::current();
                        let outcome = tokio::task::spawn_blocking(move || {
                            let session =
                                sql::PgSession::new(lease.client(), handle, lease.statements());
                            let trace: sql::SharedExecutionTrace = std::rc::Rc::default();
                            let mut sql_connection = if snapshot.is_some() {
                                sql::Connection::postgres_with_trace(&session, trace.clone())
                            } else {
                                sql::Connection::postgres(&session)
                            };
                            operation(&mut sql_connection).and_then(|value| {
                                if let Some(spec) = snapshot {
                                    validate_execution_trace(spec, &trace.borrow(), false)?;
                                }
                                Ok(value)
                            })
                        })
                        .await
                        .map_err(|_| DatabaseError::WorkerClosed)?;
                        outcome.map_err(|error| {
                            map_sql_error(DatabaseBackend::Postgres, 0, "query", error)
                        })
                    })
                    .await
                }
            }
        }
    }

    /// Execute one atomic command using its domain-owned operation contract.
    pub async fn sql_transaction<F, R>(
        &self,
        spec: OperationSpec,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        validate_operation_spec(spec)?;
        if spec.concurrency == ConcurrencyRequirement::SnapshotRead {
            return self.sql_snapshot(spec, operation).await;
        }
        self.sql_with_named_transaction(TransactionKind::Other, spec, operation)
            .await
    }

    /// Execute a declared read as one checked, consistent SQL statement.
    pub async fn sql_snapshot<F, R>(
        &self,
        spec: OperationSpec,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        validate_operation_spec(spec)?;
        if spec.kind != OperationKind::Read
            || spec.concurrency != ConcurrencyRequirement::SnapshotRead
        {
            return Err(operation_contract_error(
                spec,
                "snapshot entry requires a Read/SnapshotRead declaration",
            ));
        }
        self.sql_with_named_transaction(TransactionKind::Other, spec, operation)
            .await
    }

    /// Resolve a stable domain operation id and execute its checked snapshot read.
    pub async fn sql_snapshot_by_name<F, R>(
        &self,
        operation_name: &'static str,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        let spec =
            crate::db::operation_catalog::operation_by_name(operation_name).ok_or_else(|| {
                DatabaseError::OperationContract {
                    operation: operation_name.to_owned(),
                    reason: "operation id is absent from the domain catalog",
                }
            })?;
        self.sql_snapshot(spec, operation).await
    }

    /// Resolve a stable domain operation id and execute its checked command.
    ///
    /// A serialized atomic command gets the same bounded PostgreSQL
    /// serialization-failure replay as the coordination path: SQLSTATE 40001
    /// or 40P01 from a concurrent write must replay the whole transaction on a
    /// fresh snapshot rather than surface as a failed domain command. Every
    /// other declaration stays single-attempt, and SQLite keeps its single
    /// serialized gate.
    pub async fn sql_transaction_by_name<F, R>(
        &self,
        operation_name: &'static str,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnMut(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        let spec =
            crate::db::operation_catalog::operation_by_name(operation_name).ok_or_else(|| {
                DatabaseError::OperationContract {
                    operation: operation_name.to_owned(),
                    reason: "operation id is absent from the domain catalog",
                }
            })?;
        if spec.kind == OperationKind::Command
            && matches!(
                spec.concurrency,
                ConcurrencyRequirement::AtomicCommand {
                    locking: LockingRequirement::SerializedTransaction,
                    ..
                }
            )
        {
            validate_operation_spec(spec)?;
            let fence = current_leader_fence();
            return self
                .sql_with_checked_transaction_retry(
                    TransactionKind::Other,
                    Some(spec),
                    fence,
                    Vec::new(),
                    operation,
                    SERIALIZATION_RETRY_ATTEMPTS,
                )
                .await;
        }
        let mut operation = Some(operation);
        self.sql_transaction(spec, move |connection| {
            operation
                .take()
                .expect("single-attempt transaction operation runs once")(connection)
        })
        .await
    }

    /// Resolve a stable coordination operation id and execute its checked
    /// command with bounded serialization-failure retry.
    ///
    /// PostgreSQL serializable transactions can abort with SQLSTATE 40001
    /// after an advisory-lock wait or a concurrent write to a shared row.
    /// Replaying the whole transaction with a fresh snapshot is the
    /// PostgreSQL-documented recovery path for that failure class.
    pub(crate) async fn sql_coordination_transaction_by_name<F, R>(
        &self,
        operation_name: &'static str,
        session_lock_keys: Vec<SessionLockKey>,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnMut(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        let spec =
            crate::db::operation_catalog::operation_by_name(operation_name).ok_or_else(|| {
                DatabaseError::OperationContract {
                    operation: operation_name.to_owned(),
                    reason: "operation id is absent from the domain catalog",
                }
            })?;
        validate_operation_spec(spec)?;
        if spec.kind != OperationKind::Command
            || !matches!(
                spec.concurrency,
                ConcurrencyRequirement::AtomicCommand {
                    locking: LockingRequirement::SerializedTransaction,
                    ..
                }
            )
        {
            return Err(operation_contract_error(
                spec,
                "coordination entry requires an AtomicCommand/SerializedTransaction command",
            ));
        }
        let fence = current_leader_fence();
        let session_lock_keys = normalize_session_lock_keys(session_lock_keys);
        self.sql_with_checked_transaction_retry(
            TransactionKind::Other,
            Some(spec),
            fence,
            session_lock_keys,
            operation,
            SERIALIZATION_RETRY_ATTEMPTS,
        )
        .await
    }

    pub(crate) async fn sql_with_named_transaction<F, R>(
        &self,
        kind: TransactionKind,
        spec: OperationSpec,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        validate_operation_spec(spec)?;
        let fence = current_leader_fence();
        self.sql_with_checked_transaction(kind, Some(spec), fence, operation)
            .await
    }

    async fn sql_with_checked_transaction<F, R>(
        &self,
        kind: TransactionKind,
        spec: Option<OperationSpec>,
        fence: Option<LeaderFence>,
        operation: F,
    ) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        let mut operation = Some(operation);
        let once = move |connection: &mut sql::Connection<'_>| {
            operation
                .take()
                .expect("single-attempt transaction operation runs once")(connection)
        };
        self.sql_with_checked_transaction_retry(kind, spec, fence, Vec::new(), once, 1)
            .await
    }

    async fn sql_with_checked_transaction_retry<F, R>(
        &self,
        kind: TransactionKind,
        spec: Option<OperationSpec>,
        fence: Option<LeaderFence>,
        session_lock_keys: Vec<SessionLockKey>,
        operation: F,
        max_attempts: usize,
    ) -> Result<R, DatabaseError>
    where
        F: FnMut(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        match self.inner.config.backend {
            DatabaseBackend::Sqlite => {
                let _ = session_lock_keys;
                let captured: Arc<std::sync::Mutex<Option<sql::Error>>> =
                    Arc::new(std::sync::Mutex::new(None));
                let capture = Arc::clone(&captured);
                let lease_lost = Arc::new(AtomicBool::new(false));
                let lease_lost_capture = Arc::clone(&lease_lost);
                let timeout = self.inner.config.busy_timeout_ms;
                let read_only = spec.is_some_and(|spec| spec.kind == OperationKind::Read);
                let mut operation = operation;
                let result = self
                    .with_transaction_kind(kind, read_only, move |connection| {
                        let trace: sql::SharedExecutionTrace = std::rc::Rc::default();
                        let mut sql_connection =
                            sql::Connection::sqlite_with_trace(connection, trace.clone());
                        let result = check_leader_fence(
                            fence.as_ref(),
                            &mut sql_connection,
                            &lease_lost_capture,
                        )
                        .and_then(|()| operation(&mut sql_connection))
                        .and_then(|value| {
                            if let Some(spec) = spec {
                                validate_execution_trace(spec, &trace.borrow(), true)?;
                            }
                            check_leader_fence(
                                fence.as_ref(),
                                &mut sql_connection,
                                &lease_lost_capture,
                            )?;
                            Ok(value)
                        });
                        match result {
                            Ok(value) => Ok(value),
                            Err(error) => {
                                *capture.lock().unwrap_or_else(|error| error.into_inner()) =
                                    Some(error);
                                Err(tokio_rusqlite::rusqlite::Error::InvalidQuery)
                            }
                        }
                    })
                    .await;
                match result {
                    Ok(value) => Ok(value),
                    Err(error) => {
                        if lease_lost.load(Ordering::Acquire) {
                            return Err(DatabaseError::LeaseLost);
                        }
                        if let Some(sql_error) = captured
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .take()
                        {
                            Err(map_sql_error(
                                DatabaseBackend::Sqlite,
                                timeout,
                                "transaction",
                                sql_error,
                            ))
                        } else {
                            Err(error)
                        }
                    }
                }
            }
            DatabaseBackend::Postgres => {
                #[cfg(not(feature = "postgres"))]
                {
                    let _ = (
                        kind,
                        spec,
                        fence,
                        session_lock_keys,
                        operation,
                        max_attempts,
                    );
                    Err(DatabaseError::UnsupportedCapability {
                        capability: "postgres feature",
                    })
                }
                #[cfg(feature = "postgres")]
                {
                    let max_attempts = max_attempts.max(1);
                    Box::pin(async move {
                        let _ = kind;
                        self.inner.calls.fetch_add(1, Ordering::Relaxed);
                        self.inner.transactions.fetch_add(1, Ordering::Relaxed);
                        let pool = self.postgres_pool()?;
                        // The lease and the BEGIN/COMMIT/ROLLBACK work all
                        // live in the blocking closure. A dropped future sets
                        // `cancelled`; the closure then rolls back instead of
                        // committing and only returns the connection after
                        // the rollback completes.
                        let lease = pool.acquire("transaction").await?;
                        let handle = tokio::runtime::Handle::current();
                        let cancelled = Arc::new(AtomicBool::new(false));
                        let lease_lost = Arc::new(AtomicBool::new(false));
                        let lease_lost_capture = Arc::clone(&lease_lost);
                        let mut cancellation = PostgresCancellation::new(Arc::clone(&cancelled));
                        let outcome = tokio::task::spawn_blocking(move || {
                            let mut transaction = PostgresTransactionGuard::new(lease, handle);
                            if !session_lock_keys.is_empty() {
                                if cancelled.load(Ordering::Acquire) {
                                    return Err(sql::Error::Closed);
                                }
                                transaction.acquire_session_locks(session_lock_keys)?;
                                if cancelled.load(Ordering::Acquire) {
                                    return Err(sql::Error::Closed);
                                }
                            }
                            let mut operation = operation;
                            let mut attempt = 0;
                            loop {
                                attempt += 1;
                                if cancelled.load(Ordering::Acquire) {
                                    let _ = transaction.rollback();
                                    return Err(sql::Error::Closed);
                                }
                                transaction.begin()?;
                                let trace: sql::SharedExecutionTrace = std::rc::Rc::default();
                                let result = {
                                    let session = transaction.session();
                                    let mut sql_connection = sql::Connection::postgres_with_trace(
                                        &session,
                                        trace.clone(),
                                    );
                                    let transaction_setup = match spec.map(|spec| spec.concurrency)
                                    {
                                        Some(ConcurrencyRequirement::SnapshotRead) => Some(
                                            "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY",
                                        ),
                                        Some(ConcurrencyRequirement::AtomicCommand {
                                            locking: LockingRequirement::SerializedTransaction,
                                            ..
                                        }) => Some("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE"),
                                        _ => None,
                                    };
                                    (|| -> Result<R, sql::Error> {
                                        // PostgreSQL requires SET TRANSACTION before any
                                        // query in the transaction, including the fence
                                        // verification read.
                                        if let Some(setup) = transaction_setup {
                                            sql_connection.execute_batch(setup)?;
                                        }
                                        check_leader_fence(
                                            fence.as_ref(),
                                            &mut sql_connection,
                                            &lease_lost_capture,
                                        )?;
                                        operation(&mut sql_connection)
                                    })()
                                };
                                let execution_trace = trace.borrow().clone();
                                if cancelled.load(Ordering::Acquire) {
                                    let _ = transaction.rollback();
                                    return Err(sql::Error::Closed);
                                }
                                let value = match result {
                                    Ok(value) => value,
                                    Err(error) => {
                                        let rollback = transaction.rollback();
                                        if matches!(error, sql::Error::Serialization { .. })
                                            && attempt < max_attempts
                                            && rollback.is_ok()
                                        {
                                            continue;
                                        }
                                        return Err(error);
                                    }
                                };
                                if let Some(spec) = spec
                                    && let Err(error) =
                                        validate_execution_trace(spec, &execution_trace, false)
                                {
                                    let _ = transaction.rollback();
                                    return Err(error);
                                }
                                let recheck = {
                                    let session = transaction.session();
                                    let mut sql_connection = sql::Connection::postgres(&session);
                                    check_leader_fence(
                                        fence.as_ref(),
                                        &mut sql_connection,
                                        &lease_lost_capture,
                                    )
                                };
                                if let Err(error) = recheck {
                                    let _ = transaction.rollback();
                                    return Err(error);
                                }
                                match transaction.commit() {
                                    Ok(()) => return Ok(value),
                                    Err(error) => {
                                        let rollback = transaction.rollback();
                                        if matches!(error, sql::Error::Serialization { .. })
                                            && attempt < max_attempts
                                            && rollback.is_ok()
                                        {
                                            continue;
                                        }
                                        return Err(error);
                                    }
                                }
                            }
                        })
                        .await
                        .map_err(|_| DatabaseError::WorkerClosed)?;
                        cancellation.disarm();
                        if lease_lost.load(Ordering::Acquire) {
                            return Err(DatabaseError::LeaseLost);
                        }
                        outcome.map_err(|error| map_sql_error(DatabaseBackend::Postgres, 0, "transaction", error))
                    })
                    .await
                }
            }
        }
    }

    /// Begin a transaction whose lifetime is controlled by the caller.
    ///
    /// The connection gate remains held until `commit` or `rollback`.  This
    /// is intentionally a small primitive for the runtime reload acceptance
    /// window: candidate work happens before the transaction, and the caller
    /// can commit the staged runtime pointer while SQLite is still
    /// uncommitted.  Ordinary repository writes should continue to use
    /// `with_transaction`.
    pub async fn begin_transaction(&self) -> Result<DatabaseTransaction, DatabaseError> {
        self.begin_transaction_after_begin(|| {}).await
    }

    async fn begin_transaction_after_begin<F>(
        &self,
        after_begin: F,
    ) -> Result<DatabaseTransaction, DatabaseError>
    where
        F: FnOnce() + Send + 'static,
    {
        let runtime = tokio::runtime::Handle::current();
        match self.inner.config.backend {
            DatabaseBackend::Sqlite => {
                if self.inner.config.read_only {
                    return Err(DatabaseError::ReadOnly);
                }
                let permit = self.acquire_permit().await?;
                self.inner.calls.fetch_add(1, Ordering::Relaxed);
                self.inner.transactions.fetch_add(1, Ordering::Relaxed);
                let timeout = self.inner.config.busy_timeout_ms;
                let database = self.clone();
                let connection = self.sqlite_connection()?;
                match connection
                    .call(move |connection| {
                        connection.execute_batch("BEGIN IMMEDIATE")?;
                        after_begin();
                        Ok(DatabaseTransaction {
                            database,
                            state: TransactionState::Sqlite {
                                permit: Some(permit),
                            },
                            runtime,
                            finished: false,
                        })
                    })
                    .await
                {
                    Ok(transaction) => Ok(transaction),
                    Err(error) => Err(match error {
                        AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
                        AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                            map_sqlite("begin transaction", timeout, source)
                        }
                        _ => DatabaseError::WorkerClosed,
                    }),
                }
            }
            DatabaseBackend::Postgres => {
                #[cfg(not(feature = "postgres"))]
                {
                    let _ = after_begin;
                    Err(DatabaseError::UnsupportedCapability {
                        capability: "postgres feature",
                    })
                }
                #[cfg(feature = "postgres")]
                {
                    Box::pin(async move {
                        self.inner.calls.fetch_add(1, Ordering::Relaxed);
                        self.inner.transactions.fetch_add(1, Ordering::Relaxed);
                        let pool = self.postgres_pool()?;
                        // The lease belongs to the blocking closure from
                        // BEGIN through the handoff. If this future is
                        // dropped, the closure rolls back before the lease
                        // can return an open transaction to the pool.
                        let lease = pool.acquire("begin transaction").await?;
                        let handle = runtime.clone();
                        let database = self.clone();
                        let cancelled = Arc::new(AtomicBool::new(false));
                        let mut cancellation = PostgresCancellation::new(Arc::clone(&cancelled));
                        let outcome = tokio::task::spawn_blocking(move || {
                            let mut transaction =
                                PostgresTransactionGuard::new(lease, handle.clone());
                            transaction.begin()?;
                            after_begin();
                            if cancelled.load(Ordering::Acquire) {
                                let _ = transaction.rollback();
                                return Err(sql::Error::Closed);
                            }
                            let lease = transaction.take_lease();
                            Ok(DatabaseTransaction {
                                database,
                                state: TransactionState::Postgres {
                                    inner: PostgresTransaction::new(lease),
                                },
                                runtime: handle,
                                finished: false,
                            })
                        })
                        .await
                        .map_err(|_| DatabaseError::WorkerClosed)?;
                        cancellation.disarm();
                        outcome.map_err(|error| {
                            map_sql_error(DatabaseBackend::Postgres, 0, "begin transaction", error)
                        })
                    })
                    .await
                }
            }
        }
    }

    pub async fn quick_check(&self) -> Result<(), DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "sqlite maintenance",
            });
        }
        let checks = self
            .call(|connection| {
                let mut statement = connection.prepare("PRAGMA quick_check")?;
                statement
                    .query_map([], |row| row.get(0))?
                    .collect::<Result<Vec<String>, _>>()
            })
            .await?;
        if checks.len() == 1 && checks[0].eq_ignore_ascii_case("ok") {
            Ok(())
        } else {
            Err(DatabaseError::Integrity {
                detail: "PRAGMA quick_check did not return ok".to_owned(),
            })
        }
    }

    /// Run a passive WAL checkpoint for the process-owned maintenance task.
    /// SQLite returns checkpoint counters; the supervisor intentionally keeps
    /// only the success/failure category and does not retain database detail.
    pub async fn checkpoint(&self) -> Result<(), DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "sqlite maintenance",
            });
        }
        self.call(|connection| {
            run_passive_checkpoint(connection)?;
            Ok(())
        })
        .await
    }

    /// Opportunistic maintenance checkpoint. It skips when no durable
    /// transaction has completed, defers while the database gate is busy, and
    /// runs PASSIVE only when `PRAGMA wal_checkpoint(NOOP)` reaches the soft
    /// threshold. SQLite's automatic threshold remains the hard fallback.
    pub(crate) async fn checkpoint_maintenance(
        &self,
        policy: CheckpointMaintenancePolicy,
        observed_transactions: &AtomicU64,
    ) -> Result<CheckpointMaintenanceOutcome, DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "sqlite maintenance",
            });
        }
        #[cfg(feature = "qualification-persist-journal")]
        if self.inner.persist_journal_candidate {
            return Ok(CheckpointMaintenanceOutcome::NotApplicable);
        }
        #[cfg(feature = "qualification-dedicated-checkpointer")]
        if self.dedicated_is_enabled() {
            return self.dedicated_checkpoint_maintenance(policy).await;
        }
        let current = self.inner.transactions.load(Ordering::Relaxed);
        if current == observed_transactions.load(Ordering::Relaxed) {
            self.inner
                .checkpoint_stats
                .not_due
                .fetch_add(1, Ordering::Relaxed);
            return Ok(CheckpointMaintenanceOutcome::NotDue);
        }
        if self.inner.closed.load(Ordering::Acquire) {
            self.record_maintenance_failure();
            return Err(DatabaseError::Closed);
        }
        let permit = match self.inner.gate.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(tokio::sync::TryAcquireError::NoPermits) => {
                self.inner
                    .checkpoint_stats
                    .gate_busy
                    .fetch_add(1, Ordering::Relaxed);
                return Ok(CheckpointMaintenanceOutcome::GateBusy);
            }
            Err(tokio::sync::TryAcquireError::Closed) => {
                self.record_maintenance_failure();
                return Err(DatabaseError::WorkerClosed);
            }
        };
        self.inner.calls.fetch_add(1, Ordering::Relaxed);
        let soft = policy.soft_wal_frames;
        let connection = self.sqlite_connection()?;
        let inspected = connection
            .call(move |connection| {
                let progress = query_wal_progress(connection)?;
                if progress.busy {
                    Ok(MaintenanceInspection::Deferred)
                } else if u64::from(progress.log_frames) >= u64::from(soft) {
                    let after = run_passive_checkpoint(connection)?;
                    Ok(MaintenanceInspection::Checkpointed(after))
                } else {
                    Ok(MaintenanceInspection::BelowThreshold(progress))
                }
            })
            .await;
        drop(permit);
        let inspection = inspected.map_err(|error| {
            self.record_maintenance_failure();
            match error {
                AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
                AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                    map_sqlite(
                        "checkpoint maintenance",
                        self.inner.config.busy_timeout_ms,
                        source,
                    )
                }
                _ => DatabaseError::WorkerClosed,
            }
        })?;
        if matches!(inspection, MaintenanceInspection::Deferred) {
            self.inner
                .checkpoint_stats
                .gate_busy
                .fetch_add(1, Ordering::Relaxed);
            return Ok(CheckpointMaintenanceOutcome::GateBusy);
        }
        let progress = match inspection {
            MaintenanceInspection::BelowThreshold(progress)
            | MaintenanceInspection::Checkpointed(progress) => progress,
            MaintenanceInspection::Deferred => {
                // Handled by the early return above; reaching here would mean
                // the gate check was removed. Defer again instead of panicking.
                debug_assert!(false, "deferred inspection returned above");
                return Ok(CheckpointMaintenanceOutcome::GateBusy);
            }
        };
        observed_transactions.store(current, Ordering::Relaxed);
        self.inner
            .checkpoint_stats
            .last_log_frames
            .store(u64::from(progress.log_frames), Ordering::Relaxed);
        self.inner
            .checkpoint_stats
            .last_checkpointed_frames
            .store(u64::from(progress.checkpointed_frames), Ordering::Relaxed);
        if matches!(inspection, MaintenanceInspection::BelowThreshold(_)) {
            self.inner
                .checkpoint_stats
                .below_threshold
                .fetch_add(1, Ordering::Relaxed);
            Ok(CheckpointMaintenanceOutcome::BelowThreshold {
                log_frames: progress.log_frames,
            })
        } else {
            self.inner
                .checkpoint_stats
                .checkpointed
                .fetch_add(1, Ordering::Relaxed);
            Ok(CheckpointMaintenanceOutcome::Checkpointed {
                log_frames: progress.log_frames,
                checkpointed_frames: progress.checkpointed_frames,
            })
        }
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    async fn dedicated_checkpoint_maintenance(
        &self,
        policy: CheckpointMaintenancePolicy,
    ) -> Result<CheckpointMaintenanceOutcome, DatabaseError> {
        if self.inner.closed.load(Ordering::Acquire) {
            self.inner
                .dedicated_stats
                .failures
                .fetch_add(1, Ordering::Relaxed);
            return Err(DatabaseError::Closed);
        }
        let current = self.inner.commit_sequence.load(Ordering::Acquire);
        let observed = self.inner.maintenance_watermark.load(Ordering::Acquire);
        if current == observed {
            return Ok(CheckpointMaintenanceOutcome::NotDue);
        }
        let connection = self
            .inner
            .dedicated_checkpointer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .map(|checkpointer| checkpointer.connection.clone())
            .ok_or(DatabaseError::Closed)?;
        let started = Instant::now();
        let stats = Arc::clone(&self.inner.dedicated_stats);
        let soft_threshold = policy.soft_wal_frames;
        let inspected = connection
            .call(move |connection| {
                let progress = query_wal_progress(connection)?;
                stats.noop_observations.fetch_add(1, Ordering::Relaxed);
                stats
                    .last_log_frames
                    .store(u64::from(progress.log_frames), Ordering::Relaxed);
                stats
                    .last_checkpointed_frames
                    .store(u64::from(progress.checkpointed_frames), Ordering::Relaxed);
                if progress.busy {
                    return Ok(MaintenanceInspection::Deferred);
                }
                if progress.log_frames < soft_threshold {
                    return Ok(MaintenanceInspection::BelowThreshold(progress));
                }
                stats.passive_attempts.fetch_add(1, Ordering::Relaxed);
                let after = run_passive_checkpoint(connection)?;
                Ok(MaintenanceInspection::Checkpointed(after))
            })
            .await;
        let elapsed_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
        self.inner
            .dedicated_stats
            .elapsed_count
            .fetch_add(1, Ordering::Relaxed);
        self.inner
            .dedicated_stats
            .elapsed_max_us
            .fetch_max(elapsed_us, Ordering::Relaxed);
        let histogram_bucket = match elapsed_us {
            0..=100 => 0,
            101..=1_000 => 1,
            1_001..=10_000 => 2,
            10_001..=100_000 => 3,
            100_001..=1_000_000 => 4,
            _ => 5,
        };
        self.inner.dedicated_stats.elapsed_histogram[histogram_bucket]
            .fetch_add(1, Ordering::Relaxed);
        let inspection = inspected.map_err(|error| {
            self.inner
                .dedicated_stats
                .failures
                .fetch_add(1, Ordering::Relaxed);
            match error {
                AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
                AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                    map_sqlite(
                        "dedicated checkpoint maintenance",
                        self.inner.config.busy_timeout_ms,
                        source,
                    )
                }
                _ => DatabaseError::WorkerClosed,
            }
        })?;
        if matches!(inspection, MaintenanceInspection::Deferred) {
            self.inner
                .dedicated_stats
                .busy_or_incomplete
                .fetch_add(1, Ordering::Relaxed);
            return Ok(CheckpointMaintenanceOutcome::SqliteBusy);
        }
        let progress = match inspection {
            MaintenanceInspection::BelowThreshold(progress)
            | MaintenanceInspection::Checkpointed(progress) => progress,
            MaintenanceInspection::Deferred => {
                // Handled by the early return above; reaching here would mean
                // the gate check was removed. Defer again instead of panicking.
                debug_assert!(false, "deferred inspection returned above");
                return Ok(CheckpointMaintenanceOutcome::SqliteBusy);
            }
        };
        self.inner
            .dedicated_stats
            .max_log_frames
            .fetch_max(u64::from(progress.log_frames), Ordering::Relaxed);
        self.inner
            .dedicated_stats
            .max_checkpointed_frames
            .fetch_max(u64::from(progress.checkpointed_frames), Ordering::Relaxed);
        self.inner
            .dedicated_stats
            .last_log_frames
            .store(u64::from(progress.log_frames), Ordering::Relaxed);
        self.inner
            .dedicated_stats
            .last_checkpointed_frames
            .store(u64::from(progress.checkpointed_frames), Ordering::Relaxed);
        if matches!(inspection, MaintenanceInspection::BelowThreshold(_)) {
            self.inner
                .maintenance_watermark
                .store(current, Ordering::Release);
            return Ok(CheckpointMaintenanceOutcome::BelowThreshold {
                log_frames: progress.log_frames,
            });
        }
        if progress.checkpointed_frames > 0 {
            self.inner
                .dedicated_stats
                .passive_progress
                .fetch_add(1, Ordering::Relaxed);
        }
        if !progress.busy && progress.checkpointed_frames >= progress.log_frames {
            self.inner
                .dedicated_stats
                .passive_completed
                .fetch_add(1, Ordering::Relaxed);
            self.inner
                .maintenance_watermark
                .store(current, Ordering::Release);
        } else {
            self.inner
                .dedicated_stats
                .busy_or_incomplete
                .fetch_add(1, Ordering::Relaxed);
        }
        Ok(CheckpointMaintenanceOutcome::Checkpointed {
            log_frames: progress.log_frames,
            checkpointed_frames: progress.checkpointed_frames,
        })
    }

    fn record_maintenance_failure(&self) {
        self.inner
            .checkpoint_stats
            .failures
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Rebuild the database through SQLite's dedicated maintenance command.
    /// The serialized gate prevents this from racing another operation, while
    /// SQLite's configured busy timeout keeps contention bounded.
    pub async fn vacuum(&self) -> Result<(), DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "sqlite maintenance",
            });
        }
        self.call(|connection| {
            connection.execute_batch("VACUUM")?;
            Ok(())
        })
        .await
    }

    /// Create a consistent online-backup snapshot without copying a live WAL
    /// file.  The destination is opened only inside the SQLite worker thread,
    /// so the source connection remains under the same serialized gate as all
    /// other database operations.
    pub async fn backup_to(&self, destination: std::path::PathBuf) -> Result<(), DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            return Err(DatabaseError::UnsupportedCapability {
                capability: "sqlite maintenance",
            });
        }
        self.call(move |source| {
            let mut target = tokio_rusqlite::rusqlite::Connection::open(destination)?;
            let backup = tokio_rusqlite::rusqlite::backup::Backup::new(source, &mut target)?;
            backup.run_to_completion(32, std::time::Duration::from_millis(10), None)?;
            Ok(())
        })
        .await
    }

    /// Delete only terminal/historical rows under a bounded maintenance
    /// budget. Pending requests and active reservations are never selected.
    pub async fn cleanup_retention(
        &self,
        policy: RetentionCleanupPolicy,
    ) -> Result<RetentionCleanupReport, DatabaseError> {
        super::domains::retention::cleanup_retention(self, policy).await
    }

    /// The oldest retained request's start.
    ///
    /// The read is an indexed `LIMIT 1` lookup through `idx_requests_started`.
    /// It never counts the table, so the projection stays cheap on a store
    /// that holds a long request history.
    pub async fn oldest_retained_request_at(&self) -> Result<Option<String>, DatabaseError> {
        self.sql_call(|connection| {
            connection
                .query_row(
                    "SELECT started_at FROM requests ORDER BY started_at LIMIT 1",
                    sql::params![],
                    |row| row.get::<_, String>(0),
                )
                .optional()
        })
        .await
    }

    async fn configure(&self) -> Result<(), DatabaseError> {
        if self.backend() == BackendKind::PostgreSql {
            // PostgreSQL observes its own transaction, locking, and isolation
            // semantics; SQLite's pragmas stay inert under this backend.
            return Ok(());
        }
        #[cfg(feature = "qualification-db-diagnostics")]
        validate_qualification_checkpoint_overrides()?;
        let config = self.inner.config.clone();
        #[cfg(feature = "qualification-persist-journal")]
        let persist_journal_candidate = self.inner.persist_journal_candidate;
        #[cfg(feature = "qualification-db-diagnostics")]
        let wal_autocheckpoint_override = qualification_wal_autocheckpoint_override()?;
        self.call(move |connection| {
            connection.set_prepared_statement_cache_capacity(
                super::hot_statements::HOT_STATEMENT_CACHE_CAPACITY,
            );
            connection.execute_batch("PRAGMA foreign_keys = ON")?;
            connection.pragma_update(None, "busy_timeout", config.busy_timeout_ms)?;
            #[cfg(feature = "qualification-persist-journal")]
            if persist_journal_candidate {
                // Select PERSIST directly. In particular, do not briefly create
                // a WAL before switching the isolated qualification database.
                connection.pragma_update(None, "journal_mode", "PERSIST")?;
                let mode: String =
                    connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
                if !mode.eq_ignore_ascii_case("persist") {
                    return Err(SqliteError::SqliteFailure(
                        tokio_rusqlite::rusqlite::ffi::Error::new(14),
                        Some(format!("journal_mode is {mode}, expected persist")),
                    ));
                }
            }
            #[cfg(feature = "qualification-persist-journal")]
            let configure_wal = !persist_journal_candidate && !config.read_only && config.wal;
            #[cfg(not(feature = "qualification-persist-journal"))]
            let configure_wal = !config.read_only && config.wal;
            if configure_wal {
                connection.pragma_update(None, "journal_mode", "WAL")?;
            }
            #[cfg(feature = "qualification-persist-journal")]
            if !persist_journal_candidate
                && !config.read_only
                && config.wal
                && config.path != ":memory:"
            {
                let mode: String =
                    connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
                if !mode.eq_ignore_ascii_case("wal") {
                    return Err(SqliteError::SqliteFailure(
                        tokio_rusqlite::rusqlite::ffi::Error::new(14),
                        Some(format!("journal_mode is {mode}, expected wal")),
                    ));
                }
            }
            #[cfg(not(feature = "qualification-persist-journal"))]
            if !config.read_only && config.wal {
                // `:memory:` databases legitimately stay `memory`; file DBs
                // must actually land in WAL.
                if config.path != ":memory:" {
                    let mode: String =
                        connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
                    if !mode.eq_ignore_ascii_case("wal") {
                        return Err(SqliteError::SqliteFailure(
                            tokio_rusqlite::rusqlite::ffi::Error::new(14),
                            Some(format!("journal_mode is {mode}, expected wal")),
                        ));
                    }
                }
            }
            #[cfg(feature = "qualification-persist-journal")]
            let synchronous = if persist_journal_candidate {
                "EXTRA"
            } else {
                &config.synchronous
            };
            #[cfg(not(feature = "qualification-persist-journal"))]
            let synchronous = config.synchronous.as_str();
            connection.pragma_update(None, "synchronous", synchronous)?;
            if let Some(limit) = config.journal_size_limit {
                let limit = i64::try_from(limit)
                    .map_err(|error| SqliteError::ToSqlConversionFailure(Box::new(error)))?;
                connection.pragma_update(None, "journal_size_limit", limit)?;
            }
            #[cfg(feature = "qualification-db-diagnostics")]
            {
                if let Some(pages) = wal_autocheckpoint_override {
                    connection.pragma_update(None, "wal_autocheckpoint", pages)?;
                }
                let effective = super::qualification::QualificationEffectivePragmas {
                    journal_mode: connection
                        .query_row("PRAGMA journal_mode", [], |row| row.get(0))?,
                    synchronous: synchronous_name(connection.query_row(
                        "PRAGMA synchronous",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?),
                    page_size: connection
                        .query_row("PRAGMA page_size", [], |row| row.get::<_, i64>(0))?
                        as u64,
                    wal_autocheckpoint_pages: connection.query_row(
                        "PRAGMA wal_autocheckpoint",
                        [],
                        |row| row.get::<_, i64>(0),
                    )? as u64,
                };
                Ok(Some(effective))
            }
            #[cfg(not(feature = "qualification-db-diagnostics"))]
            Ok(None::<()>)
        })
        .await
        .map(|effective| {
            #[cfg(feature = "qualification-db-diagnostics")]
            if let Some(effective) = effective {
                self.inner.qualification.set_effective(effective);
            }
            #[cfg(not(feature = "qualification-db-diagnostics"))]
            let _ = effective;
        })
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    async fn open_dedicated_checkpointer(&self) -> Result<(), DatabaseError> {
        let config = &self.inner.config;
        if config.read_only
            || !config.wal
            || config.path == ":memory:"
            || !config.synchronous.eq_ignore_ascii_case("NORMAL")
        {
            return Err(DatabaseError::Integrity {
                detail: "dedicated checkpointer requires a file-backed writable WAL database using NORMAL synchronous mode".to_owned(),
            });
        }
        let (journal_mode, auto_checkpoint): (String, i64) = self
            .call(|connection| {
                let journal_mode =
                    connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
                let auto_checkpoint =
                    connection.query_row("PRAGMA wal_autocheckpoint", [], |row| row.get(0))?;
                Ok((journal_mode, auto_checkpoint))
            })
            .await?;
        if !journal_mode.eq_ignore_ascii_case("wal") || auto_checkpoint != 1000 {
            return Err(DatabaseError::Integrity {
                detail:
                    "dedicated checkpointer requires primary WAL mode and wal_autocheckpoint=1000"
                        .to_owned(),
            });
        }

        let connection = AsyncConnection::open(config.path.clone())
            .await
            .map_err(|source| {
                map_sqlite(
                    "open dedicated checkpointer",
                    config.busy_timeout_ms,
                    source,
                )
            })?;
        let timeout = config.busy_timeout_ms;
        let configured = connection
            .call(move |connection| {
                connection.pragma_update(None, "busy_timeout", timeout)?;
                let journal_mode: String =
                    connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
                if !journal_mode.eq_ignore_ascii_case("wal") {
                    return Err(SqliteError::SqliteFailure(
                        tokio_rusqlite::rusqlite::ffi::Error::new(14),
                        Some("dedicated connection did not observe WAL mode".to_owned()),
                    ));
                }
                connection.pragma_update(None, "synchronous", "NORMAL")?;
                connection.pragma_update(None, "wal_autocheckpoint", 0)?;
                let synchronous: i64 =
                    connection.query_row("PRAGMA synchronous", [], |row| row.get(0))?;
                let auto_checkpoint: i64 =
                    connection.query_row("PRAGMA wal_autocheckpoint", [], |row| row.get(0))?;
                if synchronous != 1 || auto_checkpoint != 0 {
                    return Err(SqliteError::SqliteFailure(
                        tokio_rusqlite::rusqlite::ffi::Error::new(14),
                        Some(
                            "dedicated connection pragmas did not match the qualification contract"
                                .to_owned(),
                        ),
                    ));
                }
                Ok(())
            })
            .await
            .map_err(|error| match error {
                AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
                AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                    map_sqlite(
                        "configure dedicated checkpointer",
                        self.inner.config.busy_timeout_ms,
                        source,
                    )
                }
                _ => DatabaseError::WorkerClosed,
            });
        if let Err(error) = configured {
            let _ = connection.clone().close().await;
            return Err(error);
        }
        *self
            .inner
            .dedicated_checkpointer
            .lock()
            .unwrap_or_else(|error| error.into_inner()) =
            Some(DedicatedCheckpointer { connection });
        self.inner
            .dedicated_was_enabled
            .store(true, Ordering::Release);
        Ok(())
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    async fn close_dedicated_checkpointer(&self) -> Result<(), DatabaseError> {
        let checkpointer = self
            .inner
            .dedicated_checkpointer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        let Some(checkpointer) = checkpointer else {
            return Ok(());
        };
        let result = checkpointer
            .connection
            .close()
            .await
            .map_err(|error| match error {
                AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                    map_sqlite(
                        "close dedicated checkpointer",
                        self.inner.config.busy_timeout_ms,
                        source,
                    )
                }
                AsyncSqliteError::ConnectionClosed => DatabaseError::Closed,
                _ => DatabaseError::WorkerClosed,
            });
        self.inner
            .dedicated_close_result
            .store(if result.is_ok() { 1 } else { 2 }, Ordering::Release);
        tracing::info!(
            success = result.is_ok(),
            "M007 dedicated checkpointer close complete"
        );
        result
    }

    async fn acquire_permit(&self) -> Result<tokio::sync::OwnedSemaphorePermit, DatabaseError> {
        if self.inner.closed.load(Ordering::Acquire) {
            return Err(DatabaseError::Closed);
        }
        self.inner
            .gate
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| DatabaseError::WorkerClosed)
    }
}

#[cfg(feature = "qualification-db-diagnostics")]
fn qualification_wal_autocheckpoint_override() -> Result<Option<u32>, DatabaseError> {
    let Some(value) = std::env::var_os("EGGPOOL_QUALIFICATION_WAL_AUTOCHECKPOINT_PAGES") else {
        return Ok(None);
    };
    let value = value.to_str().ok_or_else(|| DatabaseError::Integrity {
        detail: "EGGPOOL_QUALIFICATION_WAL_AUTOCHECKPOINT_PAGES must be ASCII digits".to_owned(),
    })?;
    parse_qualification_wal_autocheckpoint(value).map(Some)
}

#[cfg(feature = "qualification-persist-journal")]
fn qualification_persist_journal_toggle() -> Result<bool, DatabaseError> {
    let Some(value) = std::env::var_os("EGGPOOL_QUALIFICATION_PERSIST_JOURNAL") else {
        return Ok(false);
    };
    let value = value.to_str().ok_or_else(|| DatabaseError::Integrity {
        detail: "EGGPOOL_QUALIFICATION_PERSIST_JOURNAL must be 0 or 1".to_owned(),
    })?;
    parse_qualification_persist_journal_toggle(value)
}

#[cfg(feature = "qualification-persist-journal")]
fn parse_qualification_persist_journal_toggle(value: &str) -> Result<bool, DatabaseError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(DatabaseError::Integrity {
            detail: "EGGPOOL_QUALIFICATION_PERSIST_JOURNAL must be 0 or 1".to_owned(),
        }),
    }
}

#[cfg(feature = "qualification-persist-journal")]
fn qualification_worker_io_attribution_toggle() -> Result<bool, DatabaseError> {
    let Some(value) = std::env::var_os("EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION") else {
        return Ok(false);
    };
    let value = value.to_str().ok_or_else(|| DatabaseError::Integrity {
        detail: "EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION must be 0 or 1".to_owned(),
    })?;
    let enabled = parse_qualification_worker_io_toggle(value)?;
    #[cfg(not(target_os = "linux"))]
    if enabled {
        return Err(DatabaseError::Integrity {
            detail: "worker I/O attribution is supported only on Linux".to_owned(),
        });
    }
    Ok(enabled)
}

#[cfg(feature = "qualification-persist-journal")]
fn parse_qualification_worker_io_toggle(value: &str) -> Result<bool, DatabaseError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(DatabaseError::Integrity {
            detail: "EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION must be 0 or 1".to_owned(),
        }),
    }
}

#[cfg(all(feature = "qualification-persist-journal", target_os = "linux"))]
fn read_worker_write_bytes() -> Result<u64, DatabaseError> {
    let contents = std::fs::read_to_string("/proc/thread-self/io").map_err(|error| {
        // `ErrorKind` is a static classification (no paths or content), so it
        // is safe to keep: it distinguishes host faults (e.g. permission)
        // from database faults.
        DatabaseError::Integrity {
            detail: format!(
                "worker I/O attribution counter is unavailable ({})",
                error.kind()
            ),
        }
    })?;
    parse_worker_write_bytes(&contents)
}

#[cfg(all(feature = "qualification-persist-journal", not(target_os = "linux")))]
fn read_worker_write_bytes() -> Result<u64, DatabaseError> {
    Err(DatabaseError::Integrity {
        detail: "worker I/O attribution is supported only on Linux".to_owned(),
    })
}

#[cfg(feature = "qualification-persist-journal")]
fn parse_worker_write_bytes(contents: &str) -> Result<u64, DatabaseError> {
    let mut value = None;
    for line in contents.lines() {
        let Some((name, raw)) = line.split_once(':') else {
            continue;
        };
        if name.trim() != "write_bytes" {
            continue;
        }
        if value.is_some() {
            return Err(DatabaseError::Integrity {
                detail: "worker I/O attribution counter is malformed".to_owned(),
            });
        }
        value = Some(
            raw.trim()
                .parse::<u64>()
                .map_err(|_| DatabaseError::Integrity {
                    detail: "worker I/O attribution counter is malformed".to_owned(),
                })?,
        );
    }
    value.ok_or_else(|| DatabaseError::Integrity {
        detail: "worker I/O attribution counter is missing".to_owned(),
    })
}

#[cfg(feature = "qualification-persist-journal")]
fn validate_persist_journal_candidate(
    config: &DatabaseConfig,
    enabled: bool,
    dedicated_enabled: bool,
) -> Result<(), DatabaseError> {
    if !enabled {
        return Ok(());
    }
    if dedicated_enabled {
        return Err(DatabaseError::Integrity {
            detail: "PERSIST journal qualification is incompatible with the dedicated checkpointer"
                .to_owned(),
        });
    }
    if config.read_only
        || config.path.is_empty()
        || config.path == ":memory:"
        || config.path.starts_with("file::memory:")
        || config.path.contains("mode=memory")
        || !config.wal
        || !config.synchronous.eq_ignore_ascii_case("NORMAL")
    {
        return Err(DatabaseError::Integrity {
            detail: "PERSIST journal qualification requires a file-backed writable WAL/NORMAL configuration".to_owned(),
        });
    }
    Ok(())
}

#[cfg(feature = "qualification-db-diagnostics")]
fn parse_qualification_wal_autocheckpoint(value: &str) -> Result<u32, DatabaseError> {
    let pages = value.parse::<u32>().map_err(|_| DatabaseError::Integrity {
        detail: "EGGPOOL_QUALIFICATION_WAL_AUTOCHECKPOINT_PAGES must be an integer in 0..=100000"
            .to_owned(),
    })?;
    if pages <= 100_000 {
        Ok(pages)
    } else {
        Err(DatabaseError::Integrity {
            detail:
                "EGGPOOL_QUALIFICATION_WAL_AUTOCHECKPOINT_PAGES must be an integer in 0..=100000"
                    .to_owned(),
        })
    }
}

#[cfg(feature = "qualification-db-diagnostics")]
fn qualification_checkpoint_soft_frames_override() -> Option<u32> {
    let value = std::env::var_os("EGGPOOL_QUALIFICATION_CHECKPOINT_SOFT_FRAMES")?;
    // Qualification-only override: non-UTF-8 or unparseable values fall back
    // to the default policy by design (never a startup error).
    let value = value.to_str().unwrap_or("");
    parse_qualification_checkpoint_soft_frames(value).ok()
}

#[cfg(feature = "qualification-db-diagnostics")]
fn parse_qualification_checkpoint_soft_frames(value: &str) -> Result<u32, DatabaseError> {
    let frames = value.parse::<u32>().map_err(|_| DatabaseError::Integrity {
        detail: "EGGPOOL_QUALIFICATION_CHECKPOINT_SOFT_FRAMES must be an integer in 1..=1000"
            .to_owned(),
    })?;
    if (1..=CheckpointMaintenancePolicy::MAX_SOFT_WAL_FRAMES).contains(&frames) {
        Ok(frames)
    } else {
        Err(DatabaseError::Integrity {
            detail: "EGGPOOL_QUALIFICATION_CHECKPOINT_SOFT_FRAMES must be an integer in 1..=1000"
                .to_owned(),
        })
    }
}

/// Fail fast at startup when a qualification-only checkpoint override is
/// present but outside its bounded range. Ordinary builds never consult these
/// variables.
#[cfg(feature = "qualification-db-diagnostics")]
fn validate_qualification_checkpoint_overrides() -> Result<(), DatabaseError> {
    if let Some(raw) = std::env::var_os("EGGPOOL_QUALIFICATION_CHECKPOINT_SOFT_FRAMES") {
        let raw = raw.to_str().ok_or_else(|| DatabaseError::Integrity {
            detail: "EGGPOOL_QUALIFICATION_CHECKPOINT_SOFT_FRAMES must be ASCII digits".to_owned(),
        })?;
        parse_qualification_checkpoint_soft_frames(raw)?;
    }
    #[cfg(feature = "qualification-dedicated-checkpointer")]
    if qualification_dedicated_checkpointer_toggle()? {
        if let Some(pages) = qualification_wal_autocheckpoint_override()?
            && pages != 1000
        {
            return Err(DatabaseError::Integrity {
                detail:
                    "dedicated checkpointer qualification requires primary wal_autocheckpoint=1000"
                        .to_owned(),
            });
        }
        if let Some(frames) = qualification_checkpoint_soft_frames_override()
            && frames != CheckpointMaintenancePolicy::DEFAULT_SOFT_WAL_FRAMES
        {
            return Err(DatabaseError::Integrity {
                detail: "dedicated checkpointer qualification requires a 256-frame soft threshold"
                    .to_owned(),
            });
        }
    }
    crate::task_supervisor::validate_qualification_checkpoint_interval()?;
    Ok(())
}

#[cfg(feature = "qualification-dedicated-checkpointer")]
fn qualification_dedicated_checkpointer_toggle() -> Result<bool, DatabaseError> {
    let Some(value) = std::env::var_os("EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER") else {
        return Ok(false);
    };
    let value = value.to_str().ok_or_else(|| DatabaseError::Integrity {
        detail: "EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER must be 0 or 1".to_owned(),
    })?;
    parse_qualification_dedicated_checkpointer_toggle(value)
}

#[cfg(feature = "qualification-dedicated-checkpointer")]
fn parse_qualification_dedicated_checkpointer_toggle(value: &str) -> Result<bool, DatabaseError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(DatabaseError::Integrity {
            detail: "EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER must be 0 or 1".to_owned(),
        }),
    }
}

#[cfg(feature = "qualification-db-diagnostics")]
fn synchronous_name(value: i64) -> String {
    match value {
        0 => "OFF",
        1 => "NORMAL",
        2 => "FULL",
        3 => "EXTRA",
        _ => "UNKNOWN",
    }
    .to_owned()
}

#[cfg(feature = "qualification-db-diagnostics")]
fn elapsed_us(started_at: Instant) -> u64 {
    started_at.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
}

/// Armed while a PostgreSQL blocking operation is awaited from an async
/// future. Dropping the future sets the flag so the blocking closure rolls
/// back instead of committing, and the lease stays with the closure until
/// that rollback finishes.
#[cfg(feature = "postgres")]
pub(crate) struct PostgresCancellation {
    flag: Arc<AtomicBool>,
    armed: bool,
}

#[cfg(feature = "postgres")]
impl PostgresCancellation {
    pub(crate) fn new(flag: Arc<AtomicBool>) -> Self {
        Self { flag, armed: true }
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(feature = "postgres")]
impl Drop for PostgresCancellation {
    fn drop(&mut self) {
        if self.armed {
            self.flag.store(true, Ordering::Release);
        }
    }
}

#[cfg(feature = "postgres")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum PostgresTransactionPhase {
    Open,
    Committing,
    Committed,
    RollingBack,
    RolledBack,
}

#[cfg(feature = "postgres")]
impl PostgresTransactionPhase {
    const fn as_u8(self) -> u8 {
        match self {
            Self::Open => 0,
            Self::Committing => 1,
            Self::Committed => 2,
            Self::RollingBack => 3,
            Self::RolledBack => 4,
        }
    }

    const fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Committing,
            2 => Self::Committed,
            3 => Self::RollingBack,
            4 => Self::RolledBack,
            _ => Self::Open,
        }
    }
}

/// Shared ownership of the single PostgreSQL connection held by an open
/// `DatabaseTransaction`.
///
/// Every operation moves the lease into its blocking closure, so a dropped
/// async future cannot return the connection to the pool while the
/// statement (or a transaction command) is still running. The async gate
/// serializes operations on the connection, and the phase makes the
/// commit/cancel/drop decision linearizable.
#[cfg(feature = "postgres")]
struct PostgresTransaction {
    lease: std::sync::Mutex<Option<PostgresLease>>,
    gate: Arc<tokio::sync::Mutex<()>>,
    phase: AtomicU8,
}

#[cfg(feature = "postgres")]
impl PostgresTransaction {
    fn new(lease: PostgresLease) -> Arc<Self> {
        Arc::new(Self {
            lease: std::sync::Mutex::new(Some(lease)),
            gate: Arc::new(tokio::sync::Mutex::new(())),
            phase: AtomicU8::new(PostgresTransactionPhase::Open.as_u8()),
        })
    }

    fn phase(&self) -> PostgresTransactionPhase {
        PostgresTransactionPhase::from_u8(self.phase.load(Ordering::Acquire))
    }

    fn transition(&self, from: PostgresTransactionPhase, to: PostgresTransactionPhase) -> bool {
        self.phase
            .compare_exchange(
                from.as_u8(),
                to.as_u8(),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    fn take_lease(&self) -> Option<PostgresLease> {
        self.lease
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
    }

    fn return_lease(&self, lease: PostgresLease) {
        let mut slot = self.lease.lock().unwrap_or_else(|error| error.into_inner());
        if slot.is_none() {
            *slot = Some(lease);
        }
    }
}

/// A blocking-scoped guard that owns a lease and an outside transaction.
///
/// If the closure returns without committing, or panics while unwinding, the
/// guard rolls the transaction back before the lease is dropped and the
/// connection becomes available again.
#[cfg(feature = "postgres")]
struct PostgresTransactionGuard {
    lease: Option<PostgresLease>,
    handle: tokio::runtime::Handle,
    open: bool,
    session_lock_keys: Vec<SessionLockKey>,
    session_locks_held: bool,
}

#[cfg(feature = "postgres")]
impl PostgresTransactionGuard {
    fn new(lease: PostgresLease, handle: tokio::runtime::Handle) -> Self {
        Self {
            lease: Some(lease),
            handle,
            open: false,
            session_lock_keys: Vec::new(),
            session_locks_held: false,
        }
    }

    fn resume(lease: PostgresLease, handle: tokio::runtime::Handle) -> Self {
        Self {
            lease: Some(lease),
            handle,
            open: true,
            session_lock_keys: Vec::new(),
            session_locks_held: false,
        }
    }

    fn session(&self) -> sql::PgSession {
        let lease = self
            .lease
            .as_ref()
            .expect("transaction guard holds a lease");
        sql::PgSession::new(lease.client(), self.handle.clone(), lease.statements())
    }

    /// Acquire session-level advisory locks before BEGIN so the serializable
    /// snapshot is taken after every lock wait. PostgreSQL fixes a
    /// repeatable-read or serializable snapshot at the first query, and an
    /// advisory-lock wait performed inside that transaction would leave the
    /// waiter holding a snapshot older than the lock holder's commit.
    fn acquire_session_locks(&mut self, keys: Vec<SessionLockKey>) -> Result<(), sql::Error> {
        debug_assert!(!self.session_locks_held);
        let session = self.session();
        let mut acquired = 0usize;
        for entry in &keys {
            let query = match entry.mode() {
                SessionLockMode::Shared => {
                    "SELECT pg_advisory_lock_shared(hashtextextended(?1, 0))"
                }
                SessionLockMode::Exclusive => "SELECT pg_advisory_lock(hashtextextended(?1, 0))",
            };
            match session.query_sql(query, sql::params![entry.key()], |_| Ok(())) {
                Ok(_) => acquired += 1,
                Err(error) => {
                    if Self::unlock_session_keys(&session, &keys[..acquired]).is_err() {
                        self.discard_lease();
                    }
                    return Err(error);
                }
            }
        }
        self.session_lock_keys = keys;
        self.session_locks_held = true;
        Ok(())
    }

    fn unlock_session_keys(
        session: &sql::PgSession,
        keys: &[SessionLockKey],
    ) -> Result<(), sql::Error> {
        let mut first_error = None;
        for entry in keys.iter().rev() {
            let query = match entry.mode() {
                SessionLockMode::Shared => {
                    "SELECT pg_advisory_unlock_shared(hashtextextended(?1, 0))"
                }
                SessionLockMode::Exclusive => "SELECT pg_advisory_unlock(hashtextextended(?1, 0))",
            };
            match session.query_sql(query, sql::params![entry.key()], |row| {
                row.get::<_, bool>(0)
            }) {
                Ok(rows) => {
                    if rows.first().copied() != Some(true) && first_error.is_none() {
                        first_error = Some(sql::Error::Backend {
                            detail: "postgres session advisory unlock did not release a held lock"
                                .to_owned(),
                        });
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn release_session_locks(&mut self) -> Result<(), sql::Error> {
        if !self.session_locks_held {
            return Ok(());
        }
        self.session_locks_held = false;
        if self.lease.is_none() {
            return Err(sql::Error::Closed);
        }
        let session = self.session();
        let result = Self::unlock_session_keys(&session, &self.session_lock_keys);
        self.session_lock_keys.clear();
        if result.is_err() {
            self.discard_lease();
        }
        result
    }

    fn discard_lease(&mut self) {
        if let Some(lease) = self.lease.as_mut() {
            lease.discard();
        }
    }

    fn begin(&mut self) -> Result<(), sql::Error> {
        let session = self.session();
        session.batch_execute_raw("BEGIN")?;
        self.open = true;
        Ok(())
    }

    fn commit(&mut self) -> Result<(), sql::Error> {
        if !self.open {
            return Ok(());
        }
        let session = self.session();
        match session.batch_execute_raw("COMMIT") {
            Ok(()) => {
                self.open = false;
                Ok(())
            }
            Err(error) => {
                let _ = self.rollback();
                Err(error)
            }
        }
    }

    fn rollback(&mut self) -> Result<(), sql::Error> {
        if !self.open {
            return Ok(());
        }
        self.open = false;
        let session = self.session();
        match session.batch_execute_raw("ROLLBACK") {
            Ok(()) => Ok(()),
            Err(error) => {
                self.discard_lease();
                Err(error)
            }
        }
    }

    fn take_lease(mut self) -> PostgresLease {
        debug_assert!(!self.session_locks_held);
        self.open = false;
        self.lease.take().expect("transaction guard holds a lease")
    }
}

#[cfg(feature = "postgres")]
impl Drop for PostgresTransactionGuard {
    fn drop(&mut self) {
        let _ = self.rollback();
        let _ = self.release_session_locks();
    }
}

/// Returns a transaction's lease to its shared slot when a blocking
/// statement ends, so an in-flight call cannot strand the connection.
#[cfg(feature = "postgres")]
struct PostgresLeaseReturn {
    transaction: Arc<PostgresTransaction>,
    lease: Option<PostgresLease>,
}

#[cfg(feature = "postgres")]
impl PostgresLeaseReturn {
    fn new(transaction: Arc<PostgresTransaction>, lease: PostgresLease) -> Self {
        Self {
            transaction,
            lease: Some(lease),
        }
    }

    fn client(&self) -> Arc<tokio_postgres::Client> {
        self.lease
            .as_ref()
            .expect("lease return holds a lease")
            .client()
    }

    fn statements(&self) -> Arc<sql::PgStatementCache> {
        self.lease
            .as_ref()
            .expect("lease return holds a lease")
            .statements()
    }
}

#[cfg(feature = "postgres")]
impl Drop for PostgresLeaseReturn {
    fn drop(&mut self) {
        if let Some(lease) = self.lease.take() {
            self.transaction.return_lease(lease);
        }
    }
}

#[cfg(feature = "postgres")]
fn schedule_postgres_rollback(
    transaction: Arc<PostgresTransaction>,
    runtime: tokio::runtime::Handle,
) {
    if !transaction.transition(
        PostgresTransactionPhase::Open,
        PostgresTransactionPhase::RollingBack,
    ) {
        return;
    }
    runtime.spawn(async move {
        let _gate = Arc::clone(&transaction.gate).lock_owned().await;
        if let Some(lease) = transaction.take_lease() {
            let handle = tokio::runtime::Handle::current();
            let _ = tokio::task::spawn_blocking(move || {
                let mut lease = lease;
                let session = sql::PgSession::new(lease.client(), handle, lease.statements());
                let rollback = session.batch_execute_raw("ROLLBACK");
                drop(session);
                if rollback.is_err() {
                    lease.discard();
                }
                drop(lease);
            })
            .await;
        }
        transaction.phase.store(
            PostgresTransactionPhase::RolledBack.as_u8(),
            Ordering::Release,
        );
    });
}

/// A caller-controlled persistence transaction. It is deliberately not a
/// general transaction abstraction: it exists to keep the runtime acceptance
/// gate and the durable config-derived state under one explicit owner.
///
/// Dropping an unfinished holder bricks later writes (the next `BEGIN
/// IMMEDIATE` fails, or a PostgreSQL connection would stay inside its
/// transaction), so every holder must be committed or rolled back. `Drop`
/// issues a best-effort async `ROLLBACK` through the runtime handle
/// captured when the transaction began.
#[must_use = "an unfinished DatabaseTransaction bricks later writes on drop; commit or roll it back"]
pub struct DatabaseTransaction {
    database: Database,
    state: TransactionState,
    runtime: tokio::runtime::Handle,
    finished: bool,
}

enum TransactionState {
    Sqlite {
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
    },
    #[cfg(feature = "postgres")]
    Postgres { inner: Arc<PostgresTransaction> },
}

impl TransactionState {
    fn take_permit(&mut self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        match self {
            Self::Sqlite { permit } => permit.take(),
            #[cfg(feature = "postgres")]
            Self::Postgres { .. } => None,
        }
    }
}

impl std::fmt::Debug for DatabaseTransaction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DatabaseTransaction")
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl DatabaseTransaction {
    pub async fn call<F, R>(&self, operation: F) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        if self.finished {
            return Err(DatabaseError::Closed);
        }
        match &self.state {
            TransactionState::Sqlite { .. } => {
                let connection = self.database.sqlite_connection()?;
                let captured: Arc<std::sync::Mutex<Option<sql::Error>>> =
                    Arc::new(std::sync::Mutex::new(None));
                let capture = Arc::clone(&captured);
                let timeout = self.database.inner.config.busy_timeout_ms;
                let result = connection
                    .call(move |connection| {
                        let mut sql_connection = sql::Connection::sqlite(connection);
                        match operation(&mut sql_connection) {
                            Ok(value) => Ok(value),
                            Err(error) => {
                                *capture.lock().unwrap_or_else(|error| error.into_inner()) =
                                    Some(error);
                                Err(tokio_rusqlite::rusqlite::Error::InvalidQuery)
                            }
                        }
                    })
                    .await;
                match result {
                    Ok(value) => Ok(value),
                    Err(AsyncSqliteError::ConnectionClosed) => Err(DatabaseError::Closed),
                    Err(AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source)) => {
                        if let Some(error) = captured
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .take()
                        {
                            Err(map_sql_error(
                                DatabaseBackend::Sqlite,
                                timeout,
                                "transaction operation",
                                error,
                            ))
                        } else {
                            Err(map_sqlite("transaction operation", timeout, source))
                        }
                    }
                    Err(_) => Err(DatabaseError::WorkerClosed),
                }
            }
            #[cfg(feature = "postgres")]
            TransactionState::Postgres { .. } => Box::pin(self.postgres_call(operation)).await,
        }
    }

    #[cfg(feature = "postgres")]
    async fn postgres_call<F, R>(&self, operation: F) -> Result<R, DatabaseError>
    where
        F: FnOnce(&mut sql::Connection<'_>) -> Result<R, sql::Error> + Send + 'static,
        R: Send + 'static,
    {
        let TransactionState::Postgres { inner } = &self.state else {
            return Err(DatabaseError::Closed);
        };
        let shared = Arc::clone(inner);
        if shared.phase() != PostgresTransactionPhase::Open {
            return Err(DatabaseError::Closed);
        }
        // The gate serializes statements on one transaction connection. It
        // is moved into the blocking closure, so a dropped future leaves it
        // held until the statement finishes and the lease is back in the
        // slot.
        let gate = Arc::clone(&shared.gate).lock_owned().await;
        if shared.phase() != PostgresTransactionPhase::Open {
            drop(gate);
            return Err(DatabaseError::Closed);
        }
        let Some(lease) = shared.take_lease() else {
            drop(gate);
            return Err(DatabaseError::Closed);
        };
        let handle = tokio::runtime::Handle::current();
        let outcome = tokio::task::spawn_blocking(move || {
            let _gate = gate;
            let lease_return = PostgresLeaseReturn::new(shared, lease);
            let session =
                sql::PgSession::new(lease_return.client(), handle, lease_return.statements());
            let mut sql_connection = sql::Connection::postgres(&session);
            operation(&mut sql_connection)
        })
        .await
        .map_err(|_| DatabaseError::WorkerClosed)?;
        outcome.map_err(|error| {
            map_sql_error(DatabaseBackend::Postgres, 0, "transaction operation", error)
        })
    }

    #[cfg(feature = "postgres")]
    async fn commit_postgres(&mut self) -> Result<(), DatabaseError> {
        let TransactionState::Postgres { inner } = &self.state else {
            return Ok(());
        };
        let shared = Arc::clone(inner);
        let gate = Arc::clone(&shared.gate).lock_owned().await;
        if !shared.transition(
            PostgresTransactionPhase::Open,
            PostgresTransactionPhase::Committing,
        ) {
            self.finished = true;
            let phase = shared.phase();
            drop(gate);
            return if phase == PostgresTransactionPhase::Committed {
                Ok(())
            } else {
                Err(DatabaseError::Closed)
            };
        }
        let Some(lease) = shared.take_lease() else {
            shared.phase.store(
                PostgresTransactionPhase::RolledBack.as_u8(),
                Ordering::Release,
            );
            self.finished = true;
            drop(gate);
            return Ok(());
        };
        // From here the blocking closure owns the lease and the commit/
        // rollback decision. Dropping this future must not schedule a second
        // ROLLBACK against the connection.
        self.finished = true;
        let handle = tokio::runtime::Handle::current();
        let outcome = tokio::task::spawn_blocking(move || {
            let _gate = gate;
            let mut transaction = PostgresTransactionGuard::resume(lease, handle);
            transaction.commit()
        })
        .await
        .map_err(|_| DatabaseError::WorkerClosed)?;
        match outcome {
            Ok(()) => {
                shared.phase.store(
                    PostgresTransactionPhase::Committed.as_u8(),
                    Ordering::Release,
                );
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                self.database.signal_successful_commit();
                Ok(())
            }
            Err(error) => {
                shared.phase.store(
                    PostgresTransactionPhase::RolledBack.as_u8(),
                    Ordering::Release,
                );
                Err(map_sql_error(DatabaseBackend::Postgres, 0, "commit", error))
            }
        }
    }

    #[cfg(feature = "postgres")]
    async fn rollback_postgres(&mut self) -> Result<(), DatabaseError> {
        let TransactionState::Postgres { inner } = &self.state else {
            return Ok(());
        };
        let shared = Arc::clone(inner);
        let gate = Arc::clone(&shared.gate).lock_owned().await;
        let transitioned = shared.transition(
            PostgresTransactionPhase::Open,
            PostgresTransactionPhase::RollingBack,
        );
        self.finished = true;
        if !transitioned {
            let phase = shared.phase();
            drop(gate);
            return if phase == PostgresTransactionPhase::RolledBack {
                Ok(())
            } else {
                Err(DatabaseError::Closed)
            };
        }
        let Some(lease) = shared.take_lease() else {
            shared.phase.store(
                PostgresTransactionPhase::RolledBack.as_u8(),
                Ordering::Release,
            );
            drop(gate);
            return Ok(());
        };
        let handle = tokio::runtime::Handle::current();
        let outcome = tokio::task::spawn_blocking(move || {
            let _gate = gate;
            let mut transaction = PostgresTransactionGuard::resume(lease, handle);
            transaction.rollback()
        })
        .await
        .map_err(|_| DatabaseError::WorkerClosed)?;
        shared.phase.store(
            PostgresTransactionPhase::RolledBack.as_u8(),
            Ordering::Release,
        );
        outcome.map_err(|error| map_sql_error(DatabaseBackend::Postgres, 0, "rollback", error))
    }

    pub async fn commit(mut self) -> Result<(), DatabaseError> {
        if self.finished {
            return Err(DatabaseError::Closed);
        }
        #[cfg(feature = "postgres")]
        if matches!(&self.state, TransactionState::Postgres { .. }) {
            return Box::pin(self.commit_postgres()).await;
        }
        let connection = self.database.sqlite_connection()?;
        let result = connection
            .call(|connection| connection.execute_batch("COMMIT"))
            .await;
        match result {
            Ok(()) => {
                self.finished = true;
                self.state.take_permit();
                #[cfg(feature = "qualification-dedicated-checkpointer")]
                self.database.signal_successful_commit();
                Ok(())
            }
            Err(error) => {
                let commit = match error {
                    AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source) => {
                        source
                    }
                    AsyncSqliteError::ConnectionClosed => {
                        return Err(DatabaseError::Closed);
                    }
                    _ => return Err(DatabaseError::WorkerClosed),
                };
                let rollback_error = match self.database.sqlite_connection() {
                    Ok(connection) => connection
                        .call(|connection| connection.execute_batch("ROLLBACK"))
                        .await
                        .err()
                        .and_then(|error| match error {
                            AsyncSqliteError::Close((_, source))
                            | AsyncSqliteError::Error(source) => Some(source),
                            _ => None,
                        }),
                    Err(_) => None,
                };
                self.finished = true;
                self.state.take_permit();
                Err(DatabaseError::CommitFailed {
                    source: Box::new(commit),
                    rollback_error: rollback_error.map(Box::new),
                })
            }
        }
    }

    pub async fn rollback(mut self) -> Result<(), DatabaseError> {
        if self.finished {
            return Ok(());
        }
        #[cfg(feature = "postgres")]
        if matches!(&self.state, TransactionState::Postgres { .. }) {
            return Box::pin(self.rollback_postgres()).await;
        }
        let connection = self.database.sqlite_connection()?;
        let result = connection
            .call(|connection| connection.execute_batch("ROLLBACK"))
            .await;
        self.finished = true;
        self.state.take_permit();
        match result {
            Ok(()) => Ok(()),
            Err(AsyncSqliteError::ConnectionClosed) => Err(DatabaseError::Closed),
            Err(AsyncSqliteError::Close((_, source)) | AsyncSqliteError::Error(source)) => {
                Err(map_sqlite(
                    "rollback",
                    self.database.inner.config.busy_timeout_ms,
                    source,
                ))
            }
            Err(_) => Err(DatabaseError::WorkerClosed),
        }
    }
}

impl Drop for DatabaseTransaction {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        // A dropped in-transaction holder would brick writes (next BEGIN
        // IMMEDIATE fails). Best-effort async rollback.
        tracing::error!("database transaction dropped without commit or rollback");
        self.finished = true;
        match &mut self.state {
            TransactionState::Sqlite { permit } => {
                let permit = permit.take();
                // The rollback task keeps the gate: releasing it when `self`
                // drops would let the next writer start BEGIN IMMEDIATE while
                // this ROLLBACK is still pending, which SQLite rejects and
                // which could otherwise leave the new transaction rolled back
                // underneath it.
                if let Ok(connection) = self.database.sqlite_connection() {
                    self.runtime.spawn(async move {
                        let _ = connection
                            .call(|connection| connection.execute_batch("ROLLBACK"))
                            .await;
                        drop(permit);
                    });
                }
            }
            #[cfg(feature = "postgres")]
            TransactionState::Postgres { inner } => {
                schedule_postgres_rollback(Arc::clone(inner), self.runtime.clone());
            }
        }
    }
}

enum TransactionResult {
    Body {
        operation: SqliteError,
    },
    Rollback {
        operation: SqliteError,
        rollback: SqliteError,
    },
    Commit {
        commit: SqliteError,
        rollback_error: Option<SqliteError>,
    },
}

fn validate_config(config: &DatabaseConfig) -> Result<(), DatabaseError> {
    if config.synchronous != "OFF"
        && config.synchronous != "NORMAL"
        && config.synchronous != "FULL"
        && config.synchronous != "EXTRA"
    {
        return Err(DatabaseError::Integrity {
            detail: "synchronous must be OFF, NORMAL, FULL, or EXTRA".to_owned(),
        });
    }
    Ok(())
}

/// Bounded WAL frame observation shared by the maintenance tick and the
/// compatibility checkpoint path. Only scalar counters cross this boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WalCheckpointProgress {
    busy: bool,
    log_frames: u32,
    checkpointed_frames: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MaintenanceInspection {
    Deferred,
    BelowThreshold(WalCheckpointProgress),
    Checkpointed(WalCheckpointProgress),
}

/// Observe WAL frame counts through SQLite without performing checkpoint
/// work. A busy report means another checkpoint owner is active; the caller
/// treats that as a deferral signal rather than an error.
fn query_wal_progress(
    connection: &mut SqliteConnection,
) -> Result<WalCheckpointProgress, SqliteError> {
    let (busy, log, checkpointed): (i64, i64, i64) =
        connection.query_row("PRAGMA wal_checkpoint(NOOP)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Ok(WalCheckpointProgress {
        busy: busy != 0,
        log_frames: u32::try_from(log.max(0)).unwrap_or(u32::MAX),
        checkpointed_frames: u32::try_from(checkpointed.max(0)).unwrap_or(u32::MAX),
    })
}

fn run_passive_checkpoint(
    connection: &mut SqliteConnection,
) -> Result<WalCheckpointProgress, SqliteError> {
    let (busy, log, checkpointed): (i64, i64, i64) =
        connection.query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Ok(WalCheckpointProgress {
        busy: busy != 0,
        log_frames: u32::try_from(log.max(0)).unwrap_or(u32::MAX),
        checkpointed_frames: u32::try_from(checkpointed.max(0)).unwrap_or(u32::MAX),
    })
}

fn operation_contract_error(spec: OperationSpec, reason: &'static str) -> DatabaseError {
    DatabaseError::OperationContract {
        operation: spec.name.to_owned(),
        reason,
    }
}

fn validate_operation_spec(spec: OperationSpec) -> Result<(), DatabaseError> {
    let Some(declared) = crate::db::operation_catalog::operation_by_name(spec.name) else {
        return Err(operation_contract_error(
            spec,
            "operation id is absent from the domain catalog",
        ));
    };
    if declared != spec {
        return Err(operation_contract_error(
            spec,
            "supplied kind or concurrency metadata differs from the catalog",
        ));
    }
    match (spec.kind, spec.concurrency) {
        (OperationKind::Read, ConcurrencyRequirement::SnapshotRead)
        | (
            OperationKind::Write | OperationKind::Command,
            ConcurrencyRequirement::AtomicCommand { .. },
        ) => Ok(()),
        (OperationKind::Read, ConcurrencyRequirement::AtomicCommand { .. }) => Err(
            operation_contract_error(spec, "read operations cannot enter a write transaction"),
        ),
        (OperationKind::Write | OperationKind::Command, ConcurrencyRequirement::SnapshotRead) => {
            Err(operation_contract_error(
                spec,
                "write and command operations require AtomicCommand",
            ))
        }
    }
}

fn contains_dml(statement: &str) -> bool {
    let upper = statement.to_ascii_uppercase();
    ["INSERT", "UPDATE", "DELETE", "REPLACE"]
        .iter()
        .any(|keyword| {
            upper
                .split(|character: char| !character.is_ascii_alphanumeric())
                .any(|word| word == *keyword)
        })
}

fn has_explicit_row_lock(trace: &sql::ExecutionTrace) -> bool {
    trace.statements().iter().any(|event| {
        if event.action != sql::StatementAction::Queried {
            return false;
        }
        let upper = event.statement.to_ascii_uppercase();
        [
            "FOR UPDATE",
            "FOR NO KEY UPDATE",
            "FOR SHARE",
            "FOR KEY SHARE",
        ]
        .iter()
        .any(|clause| upper.contains(clause))
    })
}

fn has_row_lock(trace: &sql::ExecutionTrace) -> bool {
    has_explicit_row_lock(trace)
        || trace.statements().iter().any(|event| {
            event.action == sql::StatementAction::Executed
                && event
                    .statement
                    .split_whitespace()
                    .next()
                    .is_some_and(|verb| {
                        verb.eq_ignore_ascii_case("UPDATE") || verb.eq_ignore_ascii_case("DELETE")
                    })
        })
}

fn has_unique_constraint_write(spec: OperationSpec, trace: &sql::ExecutionTrace) -> bool {
    let declared_unique = match spec.concurrency {
        ConcurrencyRequirement::AtomicCommand { constraints, .. } => {
            constraints.iter().any(|constraint| {
                let lower = constraint.to_ascii_lowercase();
                lower.contains("unique") || lower.contains("primary key")
            })
        }
        ConcurrencyRequirement::SnapshotRead => false,
    };
    declared_unique
        && trace.statements().iter().any(|event| {
            event.action == sql::StatementAction::Executed
                && event
                    .statement
                    .split_whitespace()
                    .next()
                    .is_some_and(|verb| verb.eq_ignore_ascii_case("INSERT"))
        })
}

fn has_version_equality_predicate(where_clause: &str) -> bool {
    ["revision", "version"].iter().any(|column| {
        where_clause.match_indices(column).any(|(index, _)| {
            let before_is_identifier = where_clause[..index]
                .chars()
                .next_back()
                .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_');
            let after_index = index + column.len();
            let after_is_identifier = where_clause[after_index..]
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_alphanumeric() || character == '_');
            if before_is_identifier || after_is_identifier {
                return false;
            }
            let after_operator = where_clause[after_index..].trim_start();
            let Some(after_equal) = after_operator.strip_prefix('=') else {
                return false;
            };
            !after_equal
                .trim_start()
                .chars()
                .next()
                .is_some_and(|character| character == '=' || character == '<' || character == '>')
        })
    })
}

fn has_optimistic_compare_and_swap(trace: &sql::ExecutionTrace) -> bool {
    trace.statements().iter().any(|event| {
        if event.action != sql::StatementAction::Executed
            || !matches!(event.rows_affected, Some(0) | Some(1))
        {
            return false;
        }
        let statement = event.statement.to_ascii_lowercase();
        if !statement
            .split_whitespace()
            .next()
            .is_some_and(|verb| verb == "update")
        {
            return false;
        }
        let Some(where_index) = statement.find("where") else {
            return false;
        };
        has_version_equality_predicate(&statement[where_index + "where".len()..])
    })
}

fn has_serializable_isolation(trace: &sql::ExecutionTrace) -> bool {
    trace.statements().iter().any(|event| {
        event.action == sql::StatementAction::Batch
            && event
                .statement
                .to_ascii_uppercase()
                .contains("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
    })
}

fn validate_execution_trace(
    spec: OperationSpec,
    trace: &sql::ExecutionTrace,
    sqlite_serialized_gate: bool,
) -> Result<(), sql::Error> {
    if spec.concurrency == ConcurrencyRequirement::SnapshotRead {
        let query_count = trace
            .statements()
            .iter()
            .filter(|event| event.action == sql::StatementAction::Queried)
            .count();
        if query_count == 0
            || trace.statements().iter().any(|event| {
                event.action == sql::StatementAction::Executed || contains_dml(&event.statement)
            })
        {
            return Err(sql::Error::OperationContract {
                operation: spec.name.to_owned(),
                reason: "snapshot read must execute at least one query and no data-changing statement",
            });
        }
        return Ok(());
    }
    let ConcurrencyRequirement::AtomicCommand { locking, .. } = spec.concurrency else {
        return Err(sql::Error::OperationContract {
            operation: spec.name.to_owned(),
            reason: "operation has no executable concurrency declaration",
        });
    };
    let observed = match locking {
        LockingRequirement::RowLock => sqlite_serialized_gate || has_row_lock(trace),
        // A replay may return without another INSERT after taking an explicit
        // row lock on the account or replay row. Keep that checked no-op path
        // valid while still requiring a unique insert or row-lock witness.
        LockingRequirement::UniqueConstraint => {
            has_unique_constraint_write(spec, trace)
                || has_explicit_row_lock(trace)
                || sqlite_serialized_gate
        }
        LockingRequirement::OptimisticVersion => has_optimistic_compare_and_swap(trace),
        LockingRequirement::SerializedTransaction => {
            sqlite_serialized_gate
                || has_serializable_isolation(trace)
                || has_row_lock(trace)
                || has_unique_constraint_write(spec, trace)
        }
    };
    if observed {
        Ok(())
    } else {
        Err(sql::Error::OperationContract {
            operation: spec.name.to_owned(),
            reason: match locking {
                LockingRequirement::RowLock => {
                    "declared row-lock statement was not observed before commit"
                }
                LockingRequirement::UniqueConstraint => {
                    "declared unique-constraint write or explicit row-lock witness was not observed before commit"
                }
                LockingRequirement::OptimisticVersion => {
                    "declared version compare-and-swap update was not observed before commit"
                }
                LockingRequirement::SerializedTransaction => {
                    "no serializable isolation, row lock, or unique guard was observed"
                }
            },
        })
    }
}

fn check_leader_fence(
    fence: Option<&LeaderFence>,
    connection: &mut sql::Connection<'_>,
    lease_lost: &AtomicBool,
) -> Result<(), sql::Error> {
    let Some(fence) = fence else {
        return Ok(());
    };
    match fence.verify(connection) {
        Ok(()) => Ok(()),
        Err(error) => {
            lease_lost.store(true, Ordering::Release);
            Err(error)
        }
    }
}

fn map_sql_error(
    backend: DatabaseBackend,
    busy_timeout_ms: u32,
    operation: &str,
    error: sql::Error,
) -> DatabaseError {
    match error {
        sql::Error::OperationContract { operation, reason } => {
            DatabaseError::OperationContract { operation, reason }
        }
        sql::Error::Closed => DatabaseError::Closed,
        sql::Error::ReadOnly => DatabaseError::ReadOnly,
        sql::Error::Busy { detail, .. } if matches!(backend, DatabaseBackend::Sqlite) => {
            let source = SqliteError::SqliteFailure(
                tokio_rusqlite::rusqlite::ffi::Error {
                    code: tokio_rusqlite::rusqlite::ffi::ErrorCode::DatabaseBusy,
                    extended_code: tokio_rusqlite::rusqlite::ffi::SQLITE_BUSY,
                },
                Some(detail),
            );
            DatabaseError::Busy {
                operation: operation.to_owned(),
                busy_timeout_ms,
                source: Box::new(source),
            }
        }
        sql::Error::Busy { detail, .. } | sql::Error::Serialization { detail, .. } => {
            DatabaseError::BackendBusy {
                operation: operation.to_owned(),
                busy_timeout_ms,
                detail,
            }
        }
        sql::Error::Unavailable { detail } => DatabaseError::Unavailable {
            operation: operation.to_owned(),
            detail,
        },
        other => DatabaseError::Query {
            operation: operation.to_owned(),
            source: Box::new(other),
        },
    }
}

fn map_sqlite(operation: &str, busy_timeout_ms: u32, source: SqliteError) -> DatabaseError {
    let is_busy = matches!(
        source,
        SqliteError::SqliteFailure(ref failure, _) if matches!(failure.extended_code & 0xff, 5 | 6)
    );
    if is_busy {
        DatabaseError::Busy {
            operation: operation.to_owned(),
            busy_timeout_ms,
            source: Box::new(source),
        }
    } else {
        DatabaseError::Sqlite {
            operation: operation.to_owned(),
            source: Box::new(source),
        }
    }
}

fn percent_encode_path(path: &str) -> String {
    path.bytes()
        .flat_map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' => {
                vec![byte as char]
            }
            other => format!("%{other:02X}").chars().collect(),
        })
        .collect()
}

#[cfg(all(feature = "qualification-dedicated-checkpointer", target_os = "linux"))]
fn process_thread_count() -> Option<u64> {
    std::fs::read_dir("/proc/self/task")
        .ok()?
        .count()
        .try_into()
        .ok()
}

#[cfg(all(
    feature = "qualification-dedicated-checkpointer",
    not(target_os = "linux")
))]
fn process_thread_count() -> Option<u64> {
    None
}

#[cfg(test)]
mod session_lock_tests {
    use super::{SessionLockKey, SessionLockMode, normalize_session_lock_keys};

    #[test]
    fn normalization_sorts_deduplicates_and_keeps_exclusive_dominant() {
        let normalized = normalize_session_lock_keys(vec![
            SessionLockKey::exclusive("eggpool:throttle:login"),
            SessionLockKey::shared("eggpool:node:node-a"),
            SessionLockKey::shared("eggpool:fairness"),
            SessionLockKey::exclusive("eggpool:node:node-a"),
            SessionLockKey::exclusive("eggpool:fairness"),
        ]);
        let observed: Vec<(&str, SessionLockMode)> = normalized
            .iter()
            .map(|entry| (entry.key(), entry.mode()))
            .collect();
        assert_eq!(
            observed,
            vec![
                ("eggpool:fairness", SessionLockMode::Exclusive),
                ("eggpool:node:node-a", SessionLockMode::Exclusive),
                ("eggpool:throttle:login", SessionLockMode::Exclusive),
            ]
        );
    }

    #[test]
    fn normalization_keeps_shared_when_no_exclusive_entry_shares_the_key() {
        let normalized = normalize_session_lock_keys(vec![
            SessionLockKey::exclusive("eggpool:capacity:provider:a"),
            SessionLockKey::shared("eggpool:node:node-a"),
        ]);
        assert_eq!(normalized.len(), 2);
        assert_eq!(normalized[0].key(), "eggpool:capacity:provider:a");
        assert_eq!(normalized[0].mode(), SessionLockMode::Exclusive);
        assert_eq!(normalized[1].key(), "eggpool:node:node-a");
        assert_eq!(normalized[1].mode(), SessionLockMode::Shared);
    }
}

#[cfg(test)]
mod operation_contract_tests {
    use super::*;

    fn declared(name: &str) -> OperationSpec {
        crate::db::operation_catalog::operation_by_name(name)
            .unwrap_or_else(|| panic!("catalog operation exists: {name}"))
    }

    fn trace(
        statement: &str,
        action: sql::StatementAction,
        rows_affected: Option<usize>,
    ) -> sql::ExecutionTrace {
        let mut trace = sql::ExecutionTrace::default();
        trace.record(statement, action, rows_affected, None);
        trace
    }

    #[test]
    fn checked_commands_reject_missing_locking_primitives() {
        for name in [
            "request.complete",
            "catalog.seed_static_persistence",
            "billing_tariff.set_path",
            "coordination.login_allowed",
        ] {
            let result =
                validate_execution_trace(declared(name), &sql::ExecutionTrace::default(), false);
            assert!(result.is_err(), "{name} must reject absent lock evidence");
        }
    }

    #[test]
    fn checked_commands_accept_each_declared_locking_class() {
        let row_lock = trace(
            "SELECT id FROM requests WHERE id = 1 FOR UPDATE",
            sql::StatementAction::Queried,
            None,
        );
        assert!(validate_execution_trace(declared("request.complete"), &row_lock, false).is_ok());

        let unique_insert = trace(
            "INSERT INTO models (model_id) VALUES ('lock-witness') ON CONFLICT DO NOTHING",
            sql::StatementAction::Executed,
            Some(1),
        );
        assert!(
            validate_execution_trace(
                declared("catalog.seed_static_persistence"),
                &unique_insert,
                false,
            )
            .is_ok()
        );

        let cas = trace(
            "UPDATE policy_profiles SET version = version + 1 WHERE id = 'p' AND version = 4",
            sql::StatementAction::Executed,
            Some(1),
        );
        for name in ["model_policy.update_profile", "billing_tariff.set_path"] {
            assert!(
                validate_execution_trace(declared(name), &cas, false).is_ok(),
                "{name} accepts an exact version/revision compare-and-swap"
            );
        }

        let serializable = trace(
            "SET TRANSACTION ISOLATION LEVEL SERIALIZABLE",
            sql::StatementAction::Batch,
            None,
        );
        assert!(
            validate_execution_trace(declared("coordination.login_allowed"), &serializable, false,)
                .is_ok()
        );
    }

    #[test]
    fn unique_replay_without_an_insert_requires_an_explicit_row_lock() {
        let spec = declared("billing_payments.apply_credit_grant");
        let replay_lock = trace(
            "SELECT account_id FROM users WHERE id = 'member' FOR UPDATE",
            sql::StatementAction::Queried,
            None,
        );
        assert!(validate_execution_trace(spec, &replay_lock, false).is_ok());
        assert!(validate_execution_trace(spec, &sql::ExecutionTrace::default(), false).is_err());
    }

    #[test]
    fn optimistic_version_requires_equality_on_the_version_column_and_at_most_one_row() {
        let spec = declared("model_policy.update_profile");
        for (statement, affected) in [
            (
                "UPDATE policy_profiles SET version = version + 1 WHERE id = 'p' AND version > 4",
                Some(1),
            ),
            (
                "UPDATE policy_profiles SET version = version + 1 WHERE id = 'p' AND version = 4",
                Some(2),
            ),
            (
                "INSERT INTO policy_profiles(updated_at) VALUES ('x') WHERE version = 4",
                Some(1),
            ),
        ] {
            assert!(
                validate_execution_trace(
                    spec,
                    &trace(statement, sql::StatementAction::Executed, affected),
                    false
                )
                .is_err(),
                "non-CAS statement must not satisfy optimistic-version evidence: {statement}"
            );
        }
        let stale_cas = trace(
            "UPDATE policy_profiles SET version = version + 1 WHERE id = 'p' AND version = 4",
            sql::StatementAction::Executed,
            Some(0),
        );
        assert!(
            validate_execution_trace(spec, &stale_cas, false).is_ok(),
            "a stale compare-and-swap refusal is valid optimistic-version evidence"
        );
    }

    #[test]
    fn absent_and_mismatched_specs_are_rejected_before_execution() {
        let absent = OperationSpec {
            name: "missing.operation",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &["a declared guard"],
            },
        };
        assert!(matches!(
            validate_operation_spec(absent),
            Err(DatabaseError::OperationContract {
                reason: "operation id is absent from the domain catalog",
                ..
            })
        ));

        let mut mismatched = declared("request.complete");
        mismatched.concurrency = ConcurrencyRequirement::SnapshotRead;
        assert!(matches!(
            validate_operation_spec(mismatched),
            Err(DatabaseError::OperationContract {
                reason: "supplied kind or concurrency metadata differs from the catalog",
                ..
            })
        ));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn unknown_named_operation_is_rejected_before_running_its_closure() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        let called = Arc::new(AtomicBool::new(false));
        let closure_called = Arc::clone(&called);
        let result = database
            .sql_transaction_by_name("missing.operation", move |_| {
                closure_called.store(true, Ordering::Relaxed);
                Ok(())
            })
            .await;
        assert!(matches!(
            result,
            Err(DatabaseError::OperationContract { .. })
        ));
        assert!(
            !called.load(Ordering::Relaxed),
            "unknown operation never runs"
        );
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn named_read_spec_uses_consistent_snapshot_and_rejects_writes() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        let value = database
            .sql_transaction_by_name("catalog.list_models", |connection| {
                connection.query_row("SELECT 1", sql::params![], |row| row.get::<_, i64>(0))
            })
            .await
            .expect("one query satisfies the catalogued read");
        assert_eq!(value, 1_i64);

        let value = database
            .sql_transaction_by_name("catalog.list_models", |connection| {
                let first: i64 =
                    connection.query_row("SELECT 1", sql::params![], |row| row.get(0))?;
                let second: i64 =
                    connection.query_row("SELECT 2", sql::params![], |row| row.get(0))?;
                Ok(first + second)
            })
            .await
            .expect("multiple queries share the declared read snapshot");
        assert_eq!(value, 3_i64);

        database
            .sql_call(|connection| {
                connection.execute_batch("CREATE TABLE snapshot_write_probe (value INTEGER)")
            })
            .await
            .expect("write probe table creates");
        let result = database
            .sql_transaction_by_name("catalog.list_models", |connection| {
                connection.execute(
                    "INSERT INTO snapshot_write_probe(value) VALUES (1)",
                    sql::params![],
                )?;
                Ok(())
            })
            .await;
        assert!(matches!(
            result,
            Err(DatabaseError::OperationContract { .. })
        ));
        let count = database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM snapshot_write_probe",
                    sql::params![],
                    |row| row.get::<_, i64>(0),
                )
            })
            .await
            .expect("rolled-back write probe count reads");
        assert_eq!(count, 0, "a read contract write is rolled back");
        database.close().await.expect("database closes");
    }
}

#[cfg(all(test, feature = "qualification-db-diagnostics"))]
mod qualification_tests {
    use super::*;

    #[test]
    fn wal_autocheckpoint_override_accepts_only_bounded_integers() {
        assert_eq!(parse_qualification_wal_autocheckpoint("0").unwrap(), 0);
        assert_eq!(
            parse_qualification_wal_autocheckpoint("100000").unwrap(),
            100000
        );
        for value in ["", "-1", "100001", "1.5", "secret"] {
            assert!(
                parse_qualification_wal_autocheckpoint(value).is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn checkpoint_soft_frames_override_accepts_only_bounded_values() {
        assert_eq!(parse_qualification_checkpoint_soft_frames("1").unwrap(), 1);
        assert_eq!(
            parse_qualification_checkpoint_soft_frames("1000").unwrap(),
            1000
        );
        for value in ["", "0", "1001", "1.5", "secret", "-4"] {
            assert!(
                parse_qualification_checkpoint_soft_frames(value).is_err(),
                "{value}"
            );
        }
    }

    #[cfg(feature = "qualification-persist-journal")]
    #[tokio::test(flavor = "current_thread")]
    async fn persist_candidate_uses_extra_and_skips_wal_maintenance() {
        let path = std::env::temp_dir().join(format!(
            "eggpool-persist-candidate-{}-{}.db",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let config = DatabaseConfig {
            path: path.to_string_lossy().into_owned(),
            ..DatabaseConfig::default()
        };
        let database = Database::open_with_toggles(config.clone(), false, true, false)
            .await
            .expect("isolated candidate opens");
        let snapshot = database
            .qualification_snapshot()
            .expect("qualification snapshot");
        assert_eq!(
            snapshot.effective.journal_mode.to_ascii_lowercase(),
            "persist"
        );
        assert_eq!(snapshot.effective.synchronous, "EXTRA");
        assert!(!snapshot.worker_io_attribution.enabled);
        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE persist_probe (id INTEGER PRIMARY KEY)")?;
                connection.execute("INSERT INTO persist_probe VALUES (1)", [])?;
                Ok(())
            })
            .await
            .expect("candidate transaction commits");
        assert!(!std::path::PathBuf::from(format!("{}-wal", path.display())).exists());
        assert!(!std::path::PathBuf::from(format!("{}-shm", path.display())).exists());
        assert!(
            database
                .with_transaction(|connection| {
                    connection.execute_batch(
                    "INSERT INTO persist_probe VALUES (2); INSERT INTO missing_table VALUES (1)",
                )
                })
                .await
                .is_err()
        );
        assert_eq!(database.quick_check().await.unwrap(), ());
        let foreign_key_violations = database
            .call(|connection| {
                let mut statement = connection.prepare("PRAGMA foreign_key_check")?;
                let rows = statement.query_map([], |_| Ok(()))?;
                rows.collect::<Result<Vec<_>, _>>()
            })
            .await
            .unwrap();
        assert!(foreign_key_violations.is_empty());
        let outcome = database
            .checkpoint_maintenance(CheckpointMaintenancePolicy::effective(), &AtomicU64::new(0))
            .await
            .expect("maintenance is not applicable");
        assert_eq!(outcome, CheckpointMaintenanceOutcome::NotApplicable);
        database.close().await.expect("candidate closes");
        let reopened = Database::open_with_toggles(config.clone(), false, true, false)
            .await
            .expect("candidate mode is reapplied after reopen");
        let value = reopened
            .call(|connection| {
                connection.query_row("SELECT id FROM persist_probe", [], |row| {
                    row.get::<_, i64>(0)
                })
            })
            .await
            .expect("committed state survives reopen");
        assert_eq!(value, 1);
        assert_eq!(
            reopened
                .qualification_snapshot()
                .unwrap()
                .effective
                .synchronous,
            "EXTRA"
        );
        reopened.close().await.expect("reopened database closes");
        let ordinary = Database::open(config).await.expect("ordinary WAL reopen");
        assert_eq!(
            ordinary
                .qualification_snapshot()
                .unwrap()
                .effective
                .journal_mode
                .to_ascii_lowercase(),
            "wal"
        );
        ordinary.close().await.expect("ordinary database closes");
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut candidate = path.as_os_str().to_owned();
            candidate.push(suffix);
            let _ = std::fs::remove_file(std::path::Path::new(&candidate));
        }
    }

    #[cfg(feature = "qualification-persist-journal")]
    #[test]
    fn persist_candidate_rejects_non_file_and_non_baseline_configurations() {
        assert!(
            validate_persist_journal_candidate(&DatabaseConfig::default(), true, false).is_err()
        );
        let memory_uri = DatabaseConfig {
            path: "file:eggpool?mode=memory&cache=shared".to_owned(),
            ..DatabaseConfig::default()
        };
        assert!(validate_persist_journal_candidate(&memory_uri, true, false).is_err());
        let mut config = DatabaseConfig {
            path: "persist-test.db".to_owned(),
            ..DatabaseConfig::default()
        };
        config.synchronous = "FULL".to_owned();
        assert!(validate_persist_journal_candidate(&config, true, false).is_err());
        config.synchronous = "NORMAL".to_owned();
        assert!(validate_persist_journal_candidate(&config, true, true).is_err());
        assert!(validate_persist_journal_candidate(&config, false, true).is_ok());
    }

    #[cfg(feature = "qualification-persist-journal")]
    #[test]
    fn worker_io_parser_extracts_only_write_bytes_and_fails_closed() {
        assert_eq!(
            parse_worker_write_bytes(
                "rchar: 10\nwchar: 20\nsyscr: 3\nwrite_bytes: 4096\ncancelled_write_bytes: 0\n"
            )
            .unwrap(),
            4096
        );
        for malformed in [
            "rchar: 1",
            "write_bytes: nope",
            "write_bytes: 1\nwrite_bytes: 2",
        ] {
            assert!(parse_worker_write_bytes(malformed).is_err());
        }
        assert!(!parse_qualification_persist_journal_toggle("0").unwrap());
        assert!(parse_qualification_persist_journal_toggle("1").unwrap());
        assert!(!parse_qualification_worker_io_toggle("0").unwrap());
        assert!(parse_qualification_worker_io_toggle("1").unwrap());
        assert!(parse_qualification_persist_journal_toggle("true").is_err());
        assert!(parse_qualification_worker_io_toggle("-1").is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn transaction_records_capture_success_and_rollback_phases() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE diagnostic_test (id INTEGER)")
            })
            .await
            .expect("transaction commits");
        database
            .with_transaction(|_connection| Err::<(), _>(SqliteError::InvalidQuery))
            .await
            .expect_err("transaction rolls back");
        let snapshot = database
            .qualification_snapshot()
            .expect("pragmas captured during configure");
        assert_eq!(snapshot.effective.journal_mode, "memory");
        assert_eq!(snapshot.records.len(), 2);
        assert!(snapshot.records[0].success);
        assert!(snapshot.records[0].commit_us.is_some());
        assert!(!snapshot.records[1].success);
        assert_eq!(snapshot.records[1].commit_us, None);
        database.close().await.expect("database closes");
    }
}

#[cfg(test)]
mod read_count_tests {
    use super::*;

    async fn temporary_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary database directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("read-counts.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        (directory, database)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_untagged_call_counts_against_no_read_kind() {
        let (_directory, database) = temporary_database().await;
        let before = database.read_counts();
        let calls_before = database.stats().calls;
        database
            .call(|connection| connection.query_row("SELECT 1", [], |row| row.get::<_, i64>(0)))
            .await
            .expect("the call answers");
        let after = database.read_counts();
        assert_eq!(after.admission_reads, before.admission_reads);
        assert_eq!(after.credential_reads, before.credential_reads);
        assert_eq!(
            database.stats().calls - calls_before,
            1,
            "an untagged call still counts as one gate acquisition"
        );
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_tagged_call_counts_against_its_own_read_kind() {
        let (_directory, database) = temporary_database().await;
        let before = database.read_counts();
        database
            .call_with_read_kind(ReadKind::Admission, |connection| {
                connection.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            })
            .await
            .expect("the admission read answers");
        database
            .call_with_read_kind(ReadKind::Credential, |connection| {
                connection.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            })
            .await
            .expect("the credential read answers");
        let after = database.read_counts();
        assert_eq!(after.admission_reads - before.admission_reads, 1);
        assert_eq!(after.credential_reads - before.credential_reads, 1);
        let _ = database.close().await;
    }
}

#[cfg(test)]
mod maintenance_tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    async fn assert_cancelled_call_keeps_gate_until_worker_finishes(
        database: &Database,
        transactional: bool,
    ) {
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (finished_tx, finished_rx) = tokio::sync::oneshot::channel();
        let task_database = database.clone();
        let task = tokio::spawn(async move {
            let operation = move |connection: &mut SqliteConnection| {
                let _ = started_tx.send(());
                release_rx
                    .recv()
                    .expect("test releases the queued SQLite operation");
                let result = connection.execute_batch("SELECT 1");
                let _ = finished_tx.send(());
                result
            };
            if transactional {
                task_database.with_transaction(operation).await
            } else {
                task_database.call(operation).await
            }
        });
        started_rx
            .await
            .expect("SQLite worker reaches test barrier");
        task.abort();
        assert!(
            task.await
                .expect_err("caller task is canceled")
                .is_cancelled()
        );
        assert_eq!(
            database.inner.gate.available_permits(),
            0,
            "the SQLite gate stays with queued work after caller cancellation"
        );
        release_tx.send(()).expect("SQLite worker is waiting");
        tokio::time::timeout(Duration::from_secs(2), finished_rx)
            .await
            .expect("queued SQLite work completes within a bounded interval")
            .expect("worker completion is observed");
        tokio::time::timeout(
            Duration::from_secs(2),
            database.call(|connection| connection.execute_batch("SELECT 1")),
        )
        .await
        .expect("the gate is released after queued work completes")
        .expect("follow-up SQLite call succeeds");
        assert_eq!(database.inner.gate.available_permits(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn canceled_call_retains_gate_until_queued_operation_finishes() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        assert_cancelled_call_keeps_gate_until_worker_finishes(&database, false).await;
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn canceled_transaction_retains_gate_until_queued_operation_finishes() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        assert_cancelled_call_keeps_gate_until_worker_finishes(&database, true).await;
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn canceled_begin_transaction_rolls_back_before_releasing_gate() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        let (begun_tx, begun_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let task_database = database.clone();
        let task = tokio::spawn(async move {
            task_database
                .begin_transaction_after_begin(move || {
                    let _ = begun_tx.send(());
                    release_rx
                        .recv()
                        .expect("test releases the begun transaction");
                })
                .await
        });
        begun_rx
            .await
            .expect("BEGIN IMMEDIATE reached the synchronized boundary");
        task.abort();
        assert!(task.await.expect_err("caller is canceled").is_cancelled());
        assert_eq!(database.inner.gate.available_permits(), 0);

        release_tx.send(()).expect("test releases the worker");
        tokio::time::timeout(
            Duration::from_secs(2),
            database.call(|connection| connection.execute_batch("SELECT 1")),
        )
        .await
        .expect("gate is released after the orphaned begin is rolled back")
        .expect("follow-up SQLite work succeeds");
        assert_eq!(database.inner.gate.available_permits(), 1);
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn idle_tick_reports_not_due_without_sqlite_work() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        let observed = AtomicU64::new(database.transaction_count());
        let calls_before = database.stats().calls;
        let outcome = database
            .checkpoint_maintenance(CheckpointMaintenancePolicy::effective(), &observed)
            .await
            .expect("idle maintenance succeeds");
        assert_eq!(outcome, CheckpointMaintenanceOutcome::NotDue);
        assert_eq!(outcome.as_str(), "not_due");
        assert_eq!(
            database.stats().calls,
            calls_before,
            "idle tick must not touch SQLite"
        );
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn write_then_inspect_reports_below_threshold_and_advances_observed() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE maintenance_probe (id INTEGER)")
            })
            .await
            .expect("transaction commits");
        let observed = AtomicU64::new(0);
        let outcome = database
            .checkpoint_maintenance(CheckpointMaintenancePolicy::effective(), &observed)
            .await
            .expect("maintenance succeeds");
        assert!(
            matches!(outcome, CheckpointMaintenanceOutcome::BelowThreshold { .. }),
            "unexpected outcome: {outcome:?}"
        );
        assert_eq!(outcome.as_str(), "below_threshold");
        assert_eq!(observed.load(Ordering::Relaxed), 1);
        let outcome = database
            .checkpoint_maintenance(CheckpointMaintenancePolicy::effective(), &observed)
            .await
            .expect("second maintenance succeeds");
        assert_eq!(outcome, CheckpointMaintenanceOutcome::NotDue);
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn busy_gate_defers_without_queueing_or_advancing_observed() {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("database opens");
        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE maintenance_busy (id INTEGER)")
            })
            .await
            .expect("transaction commits");
        // Hold the single gate through an explicit transaction. The optional
        // tick must defer instead of queueing behind this holder.
        let holder = database
            .begin_transaction()
            .await
            .expect("gate holder begins");
        let observed = AtomicU64::new(0);
        let outcome = database
            .checkpoint_maintenance(CheckpointMaintenancePolicy::effective(), &observed)
            .await
            .expect("busy maintenance defers");
        assert_eq!(outcome, CheckpointMaintenanceOutcome::GateBusy);
        assert_eq!(outcome.as_str(), "gate_busy");
        assert_eq!(
            observed.load(Ordering::Relaxed),
            0,
            "deferred tick must not advance the observed watermark"
        );
        holder.rollback().await.expect("holder rolls back");
        let outcome = database
            .checkpoint_maintenance(CheckpointMaintenancePolicy::effective(), &observed)
            .await
            .expect("maintenance succeeds after release");
        assert!(
            matches!(outcome, CheckpointMaintenanceOutcome::BelowThreshold { .. }),
            "unexpected outcome: {outcome:?}"
        );
        database.close().await.expect("database closes");
    }

    fn unique_temp_path(tag: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "eggpool-checkpoint-maintenance-{tag}-{}-{id}.db",
            std::process::id()
        ))
    }

    fn remove_temp_database(path: &std::path::Path) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut candidate = path.as_os_str().to_owned();
            candidate.push(suffix);
            let _ = std::fs::remove_file(std::path::Path::new(&candidate));
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn file_database_reports_wal_and_unchanged_autocheckpoint_ceiling() {
        let path = unique_temp_path("ceiling");
        let database = Database::open(DatabaseConfig {
            path: path.to_string_lossy().into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        let journal_mode: String = database
            .call(|connection| connection.query_row("PRAGMA journal_mode", [], |row| row.get(0)))
            .await
            .expect("journal mode reads");
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        let autocheckpoint: i64 = database
            .call(|connection| {
                connection.query_row("PRAGMA wal_autocheckpoint", [], |row| row.get(0))
            })
            .await
            .expect("autocheckpoint reads");
        assert_eq!(
            autocheckpoint, 1000,
            "production automatic checkpoint safety ceiling must remain unchanged"
        );
        database
            .checkpoint()
            .await
            .expect("compatibility checkpoint still runs");
        database.close().await.expect("database closes");
        remove_temp_database(&path);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn low_soft_threshold_triggers_bounded_passive_checkpoint() {
        let path = unique_temp_path("trigger");
        let database = Database::open(DatabaseConfig {
            path: path.to_string_lossy().into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        database
            .with_transaction(|connection| {
                connection.execute_batch(
                    "CREATE TABLE maintenance_wal (id INTEGER PRIMARY KEY, body TEXT); \
                     INSERT INTO maintenance_wal (body) VALUES ('alpha'), ('beta'), ('gamma')",
                )
            })
            .await
            .expect("transaction commits");
        let observed = AtomicU64::new(0);
        let policy = CheckpointMaintenancePolicy { soft_wal_frames: 1 };
        let outcome = database
            .checkpoint_maintenance(policy, &observed)
            .await
            .expect("maintenance succeeds");
        let (log_frames, checkpointed_frames) = match outcome {
            CheckpointMaintenanceOutcome::Checkpointed {
                log_frames,
                checkpointed_frames,
            } => (log_frames, checkpointed_frames),
            CheckpointMaintenanceOutcome::BelowThreshold { log_frames } => {
                panic!("expected a due threshold with written WAL frames, saw {log_frames}")
            }
            other => panic!("unexpected outcome: {other:?}"),
        };
        assert_eq!(outcome.as_str(), "checkpointed");
        assert!(
            checkpointed_frames <= log_frames.max(checkpointed_frames),
            "frame scalars must stay bounded: {log_frames}/{checkpointed_frames}"
        );
        assert_eq!(observed.load(Ordering::Relaxed), 1);
        database.close().await.expect("database closes");
        remove_temp_database(&path);
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    #[test]
    fn dedicated_checkpointer_toggle_is_fail_closed() {
        assert!(!parse_qualification_dedicated_checkpointer_toggle("0").unwrap());
        assert!(parse_qualification_dedicated_checkpointer_toggle("1").unwrap());
        for value in ["", "true", "yes", "2", " 1"] {
            assert!(parse_qualification_dedicated_checkpointer_toggle(value).is_err());
        }
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    #[tokio::test(flavor = "current_thread")]
    async fn dedicated_topology_has_private_pragmas_and_successful_commit_wakes_only() {
        let path = unique_temp_path("dedicated-topology");
        let database = Database::open_with_toggles(
            DatabaseConfig {
                path: path.to_string_lossy().into_owned(),
                ..DatabaseConfig::default()
            },
            true,
            false,
            false,
        )
        .await
        .expect("feature mode opens the dedicated connection");
        let notification = database
            .checkpoint_event_notification()
            .expect("enabled mode exposes the private task wake");
        let initial_snapshot = database
            .qualification_snapshot()
            .expect("feature diagnostics are captured");
        assert!(initial_snapshot.dedicated_checkpointer.enabled);
        assert_eq!(
            initial_snapshot
                .dedicated_checkpointer
                .primary_wal_autocheckpoint_pages,
            1000
        );
        assert_eq!(
            initial_snapshot
                .dedicated_checkpointer
                .dedicated_wal_autocheckpoint_pages,
            Some(0)
        );
        let dedicated = database
            .inner
            .dedicated_checkpointer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .expect("dedicated connection exists")
            .connection
            .clone();
        let pragmas = dedicated
            .call(|connection| {
                let journal: String =
                    connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
                let synchronous: i64 =
                    connection.query_row("PRAGMA synchronous", [], |row| row.get(0))?;
                let auto: i64 =
                    connection.query_row("PRAGMA wal_autocheckpoint", [], |row| row.get(0))?;
                Ok::<_, SqliteError>((journal, synchronous, auto))
            })
            .await
            .expect("dedicated pragmas can be read");
        assert_eq!(pragmas, ("wal".to_owned(), 1, 0));
        let primary_auto: i64 = database
            .call(|connection| {
                connection.query_row("PRAGMA wal_autocheckpoint", [], |row| row.get(0))
            })
            .await
            .expect("primary pragma can be read");
        assert_eq!(primary_auto, 1000);

        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE m007_wake (id INTEGER PRIMARY KEY)")
            })
            .await
            .expect("successful transaction commits");
        assert_eq!(database.inner.commit_sequence.load(Ordering::Acquire), 1);
        assert_eq!(
            database
                .inner
                .dedicated_stats
                .event_wakes
                .load(Ordering::Relaxed),
            1
        );
        notification.notified().await;

        let explicit = database
            .begin_transaction()
            .await
            .expect("explicit transaction begins");
        explicit.rollback().await.expect("rollback succeeds");
        assert_eq!(database.inner.commit_sequence.load(Ordering::Acquire), 1);

        let error = database
            .with_transaction(|connection| {
                connection.execute_batch("SELECT * FROM m007_missing_table")
            })
            .await
            .expect_err("body failure rolls back");
        assert!(matches!(error, DatabaseError::Sqlite { .. }));
        assert_eq!(database.inner.commit_sequence.load(Ordering::Acquire), 1);

        let error = database
            .with_transaction(|connection| {
                connection.execute_batch(
                    "CREATE TABLE m007_parent (id INTEGER PRIMARY KEY); \
                     CREATE TABLE m007_child (parent_id INTEGER REFERENCES m007_parent(id) \
                         DEFERRABLE INITIALLY DEFERRED); \
                     INSERT INTO m007_child VALUES (99)",
                )
            })
            .await
            .expect_err("deferred constraint fails at COMMIT");
        assert!(matches!(error, DatabaseError::CommitFailed { .. }));
        assert_eq!(database.inner.commit_sequence.load(Ordering::Acquire), 1);

        database
            .begin_transaction()
            .await
            .expect("explicit transaction begins")
            .commit()
            .await
            .expect("explicit commit succeeds");
        assert_eq!(database.inner.commit_sequence.load(Ordering::Acquire), 2);

        database
            .close()
            .await
            .expect("dedicated closes before primary");
        assert_eq!(
            database
                .inner
                .dedicated_close_result
                .load(Ordering::Acquire),
            1
        );
        assert_eq!(
            database
                .qualification_snapshot()
                .expect("snapshot remains available after close")
                .dedicated_checkpointer
                .close_result
                .as_deref(),
            Some("closed")
        );
        remove_temp_database(&path);
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    #[tokio::test(flavor = "current_thread")]
    async fn m007_feature_with_toggle_disabled_stays_single_connection() {
        let path = unique_temp_path("dedicated-disabled");
        let database = Database::open_with_toggles(
            DatabaseConfig {
                path: path.to_string_lossy().into_owned(),
                ..DatabaseConfig::default()
            },
            false,
            false,
            false,
        )
        .await
        .expect("feature build with disabled toggle opens primary only");
        assert!(database.checkpoint_event_notification().is_none());
        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE m007_disabled (id INTEGER)")
            })
            .await
            .expect("primary transaction commits");
        assert_eq!(database.inner.commit_sequence.load(Ordering::Acquire), 0);
        let snapshot = database
            .qualification_snapshot()
            .expect("feature diagnostics are captured");
        assert!(!snapshot.dedicated_checkpointer.enabled);
        assert_eq!(snapshot.dedicated_checkpointer.event_wakes, 0);
        assert_eq!(snapshot.effective.wal_autocheckpoint_pages, 1000);
        database.close().await.expect("primary connection closes");
        remove_temp_database(&path);
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    #[tokio::test(flavor = "current_thread")]
    async fn dedicated_worker_runs_while_primary_gate_is_owned() {
        let path = unique_temp_path("dedicated-concurrency");
        let database = Database::open_with_toggles(
            DatabaseConfig {
                path: path.to_string_lossy().into_owned(),
                ..DatabaseConfig::default()
            },
            true,
            false,
            false,
        )
        .await
        .expect("feature mode opens the dedicated connection");
        database
            .with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE m007_concurrency (id INTEGER)")
            })
            .await
            .expect("initial transaction commits");
        let holder = database
            .begin_transaction()
            .await
            .expect("primary gate holder begins");
        let outcome = tokio::time::timeout(
            Duration::from_secs(2),
            database.dedicated_checkpoint_maintenance(CheckpointMaintenancePolicy {
                soft_wal_frames: 1,
            }),
        )
        .await
        .expect("dedicated SQLite work is bounded")
        .expect("dedicated SQLite work succeeds");
        assert_ne!(
            outcome,
            CheckpointMaintenanceOutcome::GateBusy,
            "maintenance must never acquire or wait on the primary gate"
        );
        assert_ne!(outcome, CheckpointMaintenanceOutcome::NotDue);
        assert_eq!(
            database
                .inner
                .dedicated_stats
                .noop_observations
                .load(Ordering::Relaxed),
            1
        );
        holder.rollback().await.expect("primary gate releases");
        database.close().await.expect("database closes");
        remove_temp_database(&path);
    }

    #[cfg(feature = "qualification-dedicated-checkpointer")]
    #[tokio::test(flavor = "current_thread")]
    async fn primary_writer_progresses_while_dedicated_worker_is_occupied() {
        let path = unique_temp_path("dedicated-independent-worker");
        let database = Database::open_with_toggles(
            DatabaseConfig {
                path: path.to_string_lossy().into_owned(),
                ..DatabaseConfig::default()
            },
            true,
            false,
            false,
        )
        .await
        .expect("feature mode opens the dedicated connection");
        let dedicated = database
            .inner
            .dedicated_checkpointer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .expect("dedicated connection exists")
            .connection
            .clone();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let dedicated_call = tokio::spawn(async move {
            dedicated
                .call(move |_| {
                    let _ = started_tx.send(());
                    release_rx.recv().expect("test releases dedicated worker");
                    Ok::<(), SqliteError>(())
                })
                .await
        });
        started_rx.await.expect("dedicated worker reaches barrier");
        tokio::time::timeout(
            Duration::from_secs(2),
            database.with_transaction(|connection| {
                connection.execute_batch("CREATE TABLE m007_primary_progress (id INTEGER)")
            }),
        )
        .await
        .expect("primary transaction is independent of dedicated worker")
        .expect("primary transaction commits");
        release_tx.send(()).expect("dedicated worker is waiting");
        dedicated_call
            .await
            .expect("dedicated call task joins")
            .expect("dedicated call completes");
        database.close().await.expect("database closes");
        remove_temp_database(&path);
    }
}

#[cfg(test)]
mod retention_statement_tests {
    use super::*;

    /// A migrated database, so the guard reads the shipped schema.
    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary database directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("retention-statement.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        crate::db::MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        (directory, database)
    }

    /// The shipped request retirement must ride the age index.
    ///
    /// The statement is built from the same constants the retention tick
    /// uses, so a later edit to the shipped predicate or ordering fails this
    /// guard instead of silently losing the index.
    #[tokio::test(flavor = "current_thread")]
    async fn the_shipped_request_retirement_rides_the_started_index() {
        let (_directory, database) = migrated_database().await;
        let plan = database
            .call(|connection| {
                let mut statement = connection.prepare(&format!(
                    "EXPLAIN QUERY PLAN {}",
                    delete_old_ordered_sql(
                        REQUEST_RETIREMENT_TABLE,
                        REQUEST_RETIREMENT_ID_COLUMN,
                        REQUEST_RETIREMENT_ORDER,
                        REQUEST_RETIREMENT_PREDICATE,
                    )
                ))?;
                let rows = statement
                    .query_map(tokio_rusqlite::rusqlite::params![0_i64, 10_i64], |row| {
                        row.get::<_, String>(3)
                    })?;
                let mut details = Vec::new();
                for row in rows {
                    details.push(row?);
                }
                Ok(details)
            })
            .await
            .expect("the query plan is readable");
        assert!(
            plan.iter()
                .any(|line| line.contains("idx_requests_started")),
            "the shipped request retirement rides the age index: {plan:?}"
        );
        database.close().await.expect("database closes");
    }

    /// A zero target asks for no retirement at all.
    #[tokio::test(flavor = "current_thread")]
    async fn a_zero_target_retires_nothing() {
        let (_directory, database) = migrated_database().await;
        let report = database
            .cleanup_retention(RetentionCleanupPolicy {
                request_days: 30,
                event_days: 30,
                ping_days: 30,
                operational_event_days: 30,
                routing_decision_days: 30,
                rollup_days: 30,
                price_snapshot_days: 30,
                model_info_observation_seconds: 2_592_000,
                max_rows_per_batch: 10,
                max_batches: 1,
                max_tick_duration: Duration::from_secs(1),
                target_rows_per_tick: 0,
            })
            .await
            .expect("the retention tick runs");
        assert_eq!(report.rows_changed, 0, "a zero target retires nothing");
        assert_eq!(report.batches_completed, 0);
        assert!(!report.target_reached);
        assert!(!report.exhausted);
        database.close().await.expect("database closes");
    }

    /// A policy whose only small window is the observation seconds TTL.
    fn observation_policy() -> RetentionCleanupPolicy {
        RetentionCleanupPolicy {
            request_days: 30,
            event_days: 30,
            ping_days: 30,
            operational_event_days: 30,
            routing_decision_days: 30,
            rollup_days: 30,
            price_snapshot_days: 30,
            model_info_observation_seconds: 86_400,
            max_rows_per_batch: 10,
            max_batches: 2,
            max_tick_duration: Duration::from_secs(1),
            target_rows_per_tick: 1_000,
        }
    }

    /// The default observation TTL is 86,400 seconds, not 86,400 days.
    #[tokio::test(flavor = "current_thread")]
    async fn the_configured_observation_ttl_is_seconds_not_days() {
        let (_directory, database) = migrated_database().await;
        database
            .with_transaction(|connection| {
                connection.execute(
                    "INSERT INTO model_info_observations (source, source_model_id, observed_at, raw_hash) \
                     VALUES ('fixture', 'older-than-ttl', datetime('now', '-2 days'), 'old-hash'), \
                            ('fixture', 'inside-ttl', datetime('now', '-1 hour'), 'inside-hash'), \
                            ('fixture', 'still-valid', datetime('now'), 'valid-hash')",
                    [],
                )?;
                Ok(())
            })
            .await
            .expect("seed observations");

        let report = database
            .cleanup_retention(observation_policy())
            .await
            .expect("retention tick");
        assert_eq!(
            report.rows_changed, 1,
            "only the observation past the configured seconds retires: {report:?}"
        );

        let survivors = database
            .call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*), SUM(CASE WHEN source_model_id = 'older-than-ttl' THEN 1 ELSE 0 END) FROM model_info_observations",
                    [],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )
            })
            .await
            .expect("read observation survivors");
        assert_eq!(
            survivors,
            (2, 0),
            "the fresh and still-valid observations survive"
        );
        database.close().await.expect("database closes");
    }

    /// The shipped observation retirement must ride the observed-at index.
    #[tokio::test(flavor = "current_thread")]
    async fn the_shipped_observation_retirement_rides_the_observed_index() {
        let (_directory, database) = migrated_database().await;
        let plan = database
            .call(|connection| {
                let mut statement = connection.prepare(&format!(
                    "EXPLAIN QUERY PLAN {}",
                    delete_old_ordered_sql(
                        "model_info_observations",
                        "id",
                        "observed_at",
                        "observed_at < datetime(?1, 'unixepoch')",
                    )
                ))?;
                let rows = statement
                    .query_map(tokio_rusqlite::rusqlite::params![0_i64, 10_i64], |row| {
                        row.get::<_, String>(3)
                    })?;
                let mut details = Vec::new();
                for row in rows {
                    details.push(row?);
                }
                Ok(details)
            })
            .await
            .expect("the query plan is readable");
        assert!(
            plan.iter()
                .any(|line| line.contains("idx_model_info_observations_observed")),
            "the shipped observation retirement rides the age index: {plan:?}"
        );
        database.close().await.expect("database closes");
    }

    /// The shipped session retirements must ride their session indexes.
    #[tokio::test(flavor = "current_thread")]
    async fn the_shipped_session_retirement_rides_the_session_indexes() {
        let (_directory, database) = migrated_database().await;
        let plans = database
            .call(|connection| {
                let mut details = Vec::new();
                for (statement, expected) in [
                    (WEB_SESSION_REVOKED_RETIREMENT, "idx_web_sessions_revoked"),
                    (WEB_SESSION_EXPIRED_RETIREMENT, "idx_web_sessions_expiry"),
                ] {
                    let mut prepared =
                        connection.prepare(&format!("EXPLAIN QUERY PLAN {statement}"))?;
                    let mut plan = Vec::new();
                    if statement == WEB_SESSION_REVOKED_RETIREMENT {
                        let rows = prepared
                            .query_map(tokio_rusqlite::rusqlite::params![10_i64], |row| {
                                row.get::<_, String>(3)
                            })?;
                        for row in rows {
                            plan.push(row?);
                        }
                    } else {
                        let rows = prepared
                            .query_map(tokio_rusqlite::rusqlite::params![0_i64, 10_i64], |row| {
                                row.get::<_, String>(3)
                            })?;
                        for row in rows {
                            plan.push(row?);
                        }
                    }
                    details.push((expected.to_owned(), plan.join("\n")));
                }
                let mut prepared = connection
                    .prepare(&format!("EXPLAIN QUERY PLAN {WEB_SESSION_IDLE_RETIREMENT}"))?;
                let rows = prepared
                    .query_map(tokio_rusqlite::rusqlite::params![0_i64, 10_i64], |row| {
                        row.get::<_, String>(3)
                    })?;
                let mut plan = Vec::new();
                for row in rows {
                    plan.push(row?);
                }
                details.push(("idx_web_sessions_last_used".to_owned(), plan.join("\n")));
                Ok(details)
            })
            .await
            .expect("the session query plans are readable");
        for (expected, plan) in plans {
            assert!(
                plan.contains(&expected),
                "the shipped session retirement rides {expected}: {plan}"
            );
        }
        database.close().await.expect("database closes");
    }
}

#[cfg(test)]
mod retention_session_tests {
    use super::*;

    /// A migrated database, so the session cases read the shipped schema.
    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary database directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("retention-session.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        crate::db::MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        (directory, database)
    }

    /// A policy with generous non-session windows and a broad row target.
    fn session_policy() -> RetentionCleanupPolicy {
        RetentionCleanupPolicy {
            request_days: 30,
            event_days: 30,
            ping_days: 30,
            operational_event_days: 30,
            routing_decision_days: 30,
            rollup_days: 30,
            price_snapshot_days: 30,
            model_info_observation_seconds: 86_400,
            max_rows_per_batch: 10,
            max_batches: 2,
            max_tick_duration: Duration::from_secs(5),
            target_rows_per_tick: 1_000,
        }
    }

    /// The session rows reference an active member.
    async fn seed_active_member(database: &Database) {
        database
            .with_transaction(|connection| {
                connection.execute(
                    "INSERT INTO users (id, username, normalized_username, role, state, password_hash) \
                     VALUES ('retention-member', 'retention', 'retention', 'member', 'active', 'unused')",
                    [],
                )?;
                Ok(())
            })
            .await
            .expect("seed the session user");
    }

    /// Move the newest session's last use one second inside the idle window.
    async fn set_last_used_at_the_boundary(database: &Database) {
        database
            .with_transaction(|connection| {
                connection.execute(
                    "UPDATE web_sessions SET last_used_at = datetime('now', ?1, '+1 second') \
                     WHERE rowid = (SELECT MAX(rowid) FROM web_sessions)",
                    [crate::web_session::SESSION_IDLE_WINDOW],
                )?;
                Ok(())
            })
            .await
            .expect("the edge session timestamp is set");
    }

    /// Move the newest session's last use by a SQLite time modifier.
    async fn set_last_used(database: &Database, modifier: &'static str) {
        database
            .with_transaction(move |connection| {
                connection.execute(
                    "UPDATE web_sessions SET last_used_at = datetime('now', ?1) \
                     WHERE rowid = (SELECT MAX(rowid) FROM web_sessions)",
                    [modifier],
                )?;
                Ok(())
            })
            .await
            .expect("the session timestamp is set");
    }

    /// Retention retires exactly the sessions authentication would reject.
    #[tokio::test(flavor = "current_thread")]
    async fn retention_retires_only_sessions_that_cannot_authenticate() {
        let (_directory, database) = migrated_database().await;
        seed_active_member(&database).await;

        let fresh = crate::web_session::issue(&database, "retention-member")
            .await
            .expect("fresh session issues");
        let revoked = crate::web_session::issue(&database, "retention-member")
            .await
            .expect("revoked session issues");
        crate::web_session::revoke(&database, &revoked.session_token)
            .await
            .expect("the session revokes");
        let expired = crate::web_session::issue(&database, "retention-member")
            .await
            .expect("expired session issues");
        database
            .with_transaction(|connection| {
                connection.execute(
                    "UPDATE web_sessions SET expires_at = datetime('now', '-1 second') \
                     WHERE rowid = (SELECT MAX(rowid) FROM web_sessions)",
                    [],
                )?;
                Ok(())
            })
            .await
            .expect("the session expires");
        let idle = crate::web_session::issue(&database, "retention-member")
            .await
            .expect("idle session issues");
        set_last_used(&database, "-13 hours").await;
        let edge = crate::web_session::issue(&database, "retention-member")
            .await
            .expect("edge session issues");
        set_last_used_at_the_boundary(&database).await;

        let report = database
            .cleanup_retention(session_policy())
            .await
            .expect("retention tick");
        assert_eq!(
            report.rows_changed, 3,
            "a tick retires the revoked, expired, and idle sessions: {report:?}"
        );

        for token in [
            &revoked.session_token,
            &expired.session_token,
            &idle.session_token,
        ] {
            assert!(
                crate::web_session::authenticate(&database, token)
                    .await
                    .expect("the deleted session is checked")
                    .is_none(),
                "a retired session cannot authenticate"
            );
        }
        for token in [&fresh.session_token, &edge.session_token] {
            assert!(
                crate::web_session::authenticate(&database, token)
                    .await
                    .expect("the surviving session is checked")
                    .is_some(),
                "a session that still authenticates survives retention"
            );
        }

        let empty = database
            .cleanup_retention(session_policy())
            .await
            .expect("empty retention tick");
        assert_eq!(
            empty.rows_changed, 0,
            "a tick with no unusable session retires nothing: {empty:?}"
        );
        assert!(
            empty.exhausted,
            "an empty eligible set is exhausted: {empty:?}"
        );
        database.close().await.expect("database closes");
    }
}

#[cfg(test)]
mod leader_fence_tests {
    use super::*;

    async fn fenced_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary database directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("leader-fence.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        database
            .sql_call(|connection| {
                connection.execute_batch(
                    "CREATE TABLE fence_effects (id INTEGER PRIMARY KEY);
                     CREATE TABLE coordination_leases (
                         lease_kind TEXT NOT NULL,
                         lease_key TEXT NOT NULL,
                         holder_id TEXT NOT NULL,
                         fencing_epoch INTEGER NOT NULL,
                         expires_at REAL NOT NULL,
                         updated_at REAL NOT NULL,
                         PRIMARY KEY (lease_kind, lease_key)
                     );
                     INSERT INTO coordination_leases
                     VALUES ('leader', 'catalog_refresh', 'node-a', 7,
                             CAST(unixepoch('now', 'subsec') AS REAL) + 60.0,
                             CAST(unixepoch('now', 'subsec') AS REAL));",
                )
            })
            .await
            .expect("fence fixture tables are created");
        (directory, database)
    }

    async fn effect_count(database: &Database) -> i64 {
        database
            .sql_call(|connection| {
                connection.query_row(
                    "SELECT COUNT(*) FROM fence_effects",
                    sql::params![],
                    |row| row.get(0),
                )
            })
            .await
            .expect("fence effect count is readable")
    }

    #[tokio::test(flavor = "current_thread")]
    async fn fenced_effect_commits_only_for_the_live_leader_epoch() {
        let (_directory, database) = fenced_database().await;
        let valid = LeaderFence::new("node-a".to_owned(), "catalog_refresh".to_owned(), 7);
        with_leader_fence(valid, async {
            database
                .sql_call(|connection| {
                    connection.execute("INSERT INTO fence_effects (id) VALUES (1)", sql::params![])
                })
                .await
        })
        .await
        .expect("live leader effect commits");
        assert_eq!(effect_count(&database).await, 1);

        let stale = LeaderFence::new("node-a".to_owned(), "catalog_refresh".to_owned(), 6);
        let stale_result = with_leader_fence(stale, async {
            database
                .sql_call(|connection| {
                    connection.execute("INSERT INTO fence_effects (id) VALUES (2)", sql::params![])
                })
                .await
        })
        .await;
        assert!(matches!(stale_result, Err(DatabaseError::LeaseLost)));
        assert_eq!(effect_count(&database).await, 1);
        database.close().await.expect("database closes");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn expired_leader_epoch_is_refused_and_node_local_effect_is_unfenced() {
        let (_directory, database) = fenced_database().await;
        database
            .sql_call(|connection| {
                connection.execute(
                    "UPDATE coordination_leases
                     SET expires_at = CAST(unixepoch('now', 'subsec') AS REAL) - 1.0
                     WHERE lease_kind = 'leader' AND lease_key = 'catalog_refresh'",
                    sql::params![],
                )
            })
            .await
            .expect("lease expiry fixture is written");
        let expired = LeaderFence::new("node-a".to_owned(), "catalog_refresh".to_owned(), 7);
        let refused = with_leader_fence(expired, async {
            database
                .sql_call(|connection| {
                    connection.execute("INSERT INTO fence_effects (id) VALUES (1)", sql::params![])
                })
                .await
        })
        .await;
        assert!(matches!(refused, Err(DatabaseError::LeaseLost)));
        assert_eq!(effect_count(&database).await, 0);

        database
            .sql_call(|connection| {
                connection.execute("INSERT INTO fence_effects (id) VALUES (2)", sql::params![])
            })
            .await
            .expect("node-local effect needs no leader fence");
        assert_eq!(effect_count(&database).await, 1);
        database.close().await.expect("database closes");
    }
}

#[cfg(test)]
mod error_predicate_tests {
    use super::{DatabaseError, sql};

    fn query_error(source: sql::Error) -> DatabaseError {
        DatabaseError::Query {
            operation: "publication".to_owned(),
            source: Box::new(source),
        }
    }

    #[test]
    fn unique_conflict_recognizes_only_conflicting_query_errors() {
        assert!(
            query_error(sql::Error::Constraint {
                operation: "INSERT".to_owned(),
                detail: "unique violation".to_owned(),
                conflict: true,
            })
            .is_unique_conflict(),
            "a unique/primary-key conflict is retryable"
        );
        assert!(
            !query_error(sql::Error::Constraint {
                operation: "INSERT".to_owned(),
                detail: "check violation".to_owned(),
                conflict: false,
            })
            .is_unique_conflict(),
            "a non-conflict constraint violation is not retryable"
        );
        assert!(
            !query_error(sql::Error::Busy {
                operation: "INSERT".to_owned(),
                detail: "lock timeout".to_owned(),
            })
            .is_unique_conflict(),
            "a bounded busy failure is not a unique conflict"
        );
        assert!(
            !DatabaseError::Unavailable {
                operation: "publication".to_owned(),
                detail: "server unreachable".to_owned(),
            }
            .is_unique_conflict(),
            "transport unavailability is not a unique conflict"
        );
    }
}
