//! Bounded PostgreSQL connection pool for the single-node PostgreSQL backend.
//!
//! The pool owns one exact-pinned async driver (tokio-postgres) and a
//! pure-Rust TLS connector (tokio-postgres-rustls with the ring provider and
//! webpki roots; no OpenSSL). The connection URL comes only from the
//! environment variable named by `[database].url_env`. The URL, its user
//! information, and driver internals never appear in errors or logs.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};
use tokio::task::JoinHandle;
use tokio_postgres::Client;
use tokio_postgres::config::{Host, SslMode};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::db::connection::{DatabaseConfig, DatabaseError};
use crate::db::sql;

/// Acquisition and connect timeout. Bounded so a saturated pool fails with a
/// typed busy error instead of queueing a request forever.
pub(crate) const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// A secret-free failure while validating a PostgreSQL connection URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostgresUrlError {
    InvalidUrl,
    MissingHost,
    UnsupportedHost,
    MixedHostKinds,
    TcpTlsRequired,
    UnsupportedTlsMode,
}

impl fmt::Display for PostgresUrlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => {
                formatter.write_str("does not contain a valid PostgreSQL connection URL")
            }
            Self::MissingHost => {
                formatter.write_str("PostgreSQL connection URL must specify a host")
            }
            Self::UnsupportedHost => {
                formatter.write_str("PostgreSQL connection URL uses an unsupported host type")
            }
            Self::MixedHostKinds => formatter.write_str(
                "PostgreSQL connection URL must not mix TCP and Unix-socket hosts",
            ),
            Self::TcpTlsRequired => formatter.write_str(
                "TCP PostgreSQL connections require sslmode=require; sslmode=disable, sslmode=prefer, and the default are refused",
            ),
            Self::UnsupportedTlsMode => formatter.write_str(
                "PostgreSQL TLS mode is unsupported; TCP requires sslmode=require and Unix sockets require sslmode=disable",
            ),
        }
    }
}

impl std::error::Error for PostgresUrlError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PostgresHostKind {
    Tcp,
    Unix,
}

fn parsed_host_kind(host: &Host) -> Result<PostgresHostKind, PostgresUrlError> {
    if let Host::Tcp(_) = host {
        return Ok(PostgresHostKind::Tcp);
    }
    #[cfg(unix)]
    if let Host::Unix(_) = host {
        return Ok(PostgresHostKind::Unix);
    }
    Err(PostgresUrlError::UnsupportedHost)
}

/// Parse and validate the PostgreSQL URL without exposing its contents.
///
/// TCP connections must require TLS so the driver cannot fall back to
/// plaintext. Unix sockets may disable TLS because the transport is local.
pub(crate) fn validate_postgres_url(
    url: &str,
) -> Result<tokio_postgres::config::Config, PostgresUrlError> {
    let config = url
        .parse::<tokio_postgres::config::Config>()
        .map_err(|_| PostgresUrlError::InvalidUrl)?;
    let mut resolved_kind = None;
    for host in config.get_hosts() {
        let current_kind = parsed_host_kind(host)?;
        match resolved_kind {
            None => resolved_kind = Some(current_kind),
            Some(previous_kind) if previous_kind == current_kind => {}
            Some(_) => return Err(PostgresUrlError::MixedHostKinds),
        }
    }
    let host_kind = resolved_kind.ok_or(PostgresUrlError::MissingHost)?;
    match (host_kind, config.get_ssl_mode()) {
        (PostgresHostKind::Tcp, SslMode::Require) => {}
        (PostgresHostKind::Tcp, SslMode::Disable | SslMode::Prefer) => {
            return Err(PostgresUrlError::TcpTlsRequired);
        }
        (PostgresHostKind::Unix, SslMode::Disable) => {}
        (PostgresHostKind::Unix, SslMode::Prefer | SslMode::Require) => {
            return Err(PostgresUrlError::UnsupportedTlsMode);
        }
        (_, _) => return Err(PostgresUrlError::UnsupportedTlsMode),
    }
    Ok(config)
}

struct IdleClient {
    client: Arc<Client>,
    connection: JoinHandle<()>,
    /// Prepared statements belong to this physical connection and are dropped
    /// with the slot.
    statements: Arc<sql::PgStatementCache>,
}

/// Process-local pool wait observations. Bounded atomics only; they never
/// influence acquisition or admission.
#[derive(Debug, Default)]
struct PoolWaitCounters {
    acquire_count: AtomicU64,
    wait_count: AtomicU64,
    wait_total_us: AtomicU64,
    wait_max_us: AtomicU64,
}

impl PoolWaitCounters {
    fn record_acquire(&self) {
        self.acquire_count.fetch_add(1, Ordering::Relaxed);
    }

    fn record_wait(&self, elapsed: Duration) {
        let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        self.wait_count.fetch_add(1, Ordering::Relaxed);
        self.wait_total_us.fetch_add(micros, Ordering::Relaxed);
        self.wait_max_us.fetch_max(micros, Ordering::Relaxed);
    }

    fn snapshot(&self) -> (u64, u64, u64, u64) {
        (
            self.acquire_count.load(Ordering::Relaxed),
            self.wait_count.load(Ordering::Relaxed),
            self.wait_total_us.load(Ordering::Relaxed),
            self.wait_max_us.load(Ordering::Relaxed),
        )
    }
}

/// Pool bookkeeping guarded by one mutex so every observable snapshot keeps
/// `idle + in_use <= capacity`.
struct PoolState {
    idle: Vec<IdleClient>,
    /// Slots currently reserved for a new connection or checked out to a
    /// lease. Every counted slot is backed by one semaphore permit.
    in_use: usize,
    closed: bool,
}

/// A bounded pool of PostgreSQL connections.
pub(crate) struct PostgresPool {
    config: tokio_postgres::Config,
    tls: MakeRustlsConnect,
    capacity: usize,
    permits: Arc<Semaphore>,
    state: Mutex<PoolState>,
    acquire_timeout: Duration,
    counters: PoolWaitCounters,
    #[cfg(test)]
    connect_count: AtomicU64,
}

/// One checked-out connection. Dropping the lease returns a healthy client
/// to the idle list; a closed client is discarded with its connection task.
pub(crate) struct PostgresLease {
    pool: Arc<PostgresPool>,
    permit: Option<OwnedSemaphorePermit>,
    slot: Option<IdleClient>,
    discard: bool,
}

impl PostgresLease {
    pub(crate) fn client(&self) -> Arc<Client> {
        Arc::clone(&self.slot.as_ref().expect("lease holds a client").client)
    }

    /// The prepared-statement cache owned by this lease's physical connection.
    pub(crate) fn statements(&self) -> Arc<sql::PgStatementCache> {
        Arc::clone(&self.slot.as_ref().expect("lease holds a client").statements)
    }

    /// Mark the connection unusable so dropping the lease does not return it
    /// to the idle list. Used when a transaction cleanup fails and the next
    /// pooled caller must not inherit the connection.
    pub(crate) fn discard(&mut self) {
        self.discard = true;
    }
}

impl Drop for PostgresLease {
    fn drop(&mut self) {
        // Keep the permit alive until the coherent state update is complete:
        // a waiting acquire must never observe the released permit before the
        // returned slot is visible in the idle list.
        let permit = self.permit.take();
        let Some(slot) = self.slot.take() else {
            return;
        };
        let mut state = self
            .pool
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        debug_assert!(state.in_use > 0, "lease drop requires a counted slot");
        state.in_use = state.in_use.saturating_sub(1);
        let returnable = !self.discard && !state.closed && !slot.client.is_closed();
        if returnable {
            state.idle.push(slot);
            drop(state);
        } else {
            drop(state);
            // A discarded, closed, or dead client never returns to the idle
            // list; aborting the connection task and dropping the client
            // closes the socket.
            slot.connection.abort();
        }
        drop(permit);
    }
}

/// Rolls back a reserved `in_use` count when an acquire fails or its future
/// is cancelled before a lease takes ownership of the reservation.
struct ReservationGuard<'a> {
    pool: &'a PostgresPool,
    active: bool,
}

impl ReservationGuard<'_> {
    fn disarm(mut self) {
        self.active = false;
    }
}

impl Drop for ReservationGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let mut state = self
                .pool
                .state
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            debug_assert!(state.in_use > 0, "reservation rollback requires in_use");
            state.in_use = state.in_use.saturating_sub(1);
        }
    }
}

/// Resolve and validate the configured PostgreSQL URL from the process
/// environment and, when a config path is known, the config-adjacent env file.
/// Every error names the variable and never its value.
fn resolve_postgres_config(
    config: &DatabaseConfig,
) -> Result<tokio_postgres::config::Config, DatabaseError> {
    let env_name = config
        .url_env
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| DatabaseError::Configuration {
            detail: "database.backend = \"postgres\" requires database.url_env to name the environment variable holding the PostgreSQL connection URL"
                .to_owned(),
        })?;
    let raw = match crate::config::required_secret_from_env(config.config_path.as_deref(), env_name)
    {
        Ok(value) => value,
        Err(crate::config::SecretEnvironmentError::Missing) => {
            return Err(DatabaseError::Configuration {
                detail: format!("database.url_env: environment variable {env_name} is not set"),
            });
        }
        Err(crate::config::SecretEnvironmentError::NotUnicode) => {
            return Err(DatabaseError::Configuration {
                detail: format!(
                    "database.url_env: environment variable {env_name} is not valid Unicode"
                ),
            });
        }
    };
    let url = raw.trim();
    if url.is_empty() {
        return Err(DatabaseError::Configuration {
            detail: format!("database.url_env: environment variable {env_name} is empty"),
        });
    }
    validate_postgres_url(url).map_err(|error| DatabaseError::Configuration {
        detail: format!("database.url_env: environment variable {env_name} {error}"),
    })
}

impl PostgresPool {
    /// Open the pool and fail closed by establishing the first connection.
    ///
    /// The URL is read from the environment variable named by
    /// `[database].url_env` (or its config-adjacent env file assignment). A
    /// missing, empty, or unparseable value produces a typed configuration
    /// error that names the variable and never its value.
    pub(crate) async fn open(config: &DatabaseConfig) -> Result<Arc<Self>, DatabaseError> {
        if config.pool_max_connections == 0 {
            return Err(DatabaseError::Configuration {
                detail: "database.pool_max_connections must be at least 1".to_owned(),
            });
        }
        let parsed = resolve_postgres_config(config)?;
        let tls = build_tls()?;
        let capacity = usize::try_from(config.pool_max_connections).unwrap_or(usize::MAX);
        let pool = Arc::new(Self {
            config: parsed,
            tls,
            capacity,
            permits: Arc::new(Semaphore::new(capacity)),
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                in_use: 0,
                closed: false,
            }),
            acquire_timeout: ACQUIRE_TIMEOUT,
            counters: PoolWaitCounters::default(),
            #[cfg(test)]
            connect_count: AtomicU64::new(0),
        });
        let first = pool.connect_one("open").await?;
        pool.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .idle
            .push(first);
        Ok(pool)
    }

    async fn connect_one(&self, operation: &str) -> Result<IdleClient, DatabaseError> {
        #[cfg(test)]
        self.connect_count.fetch_add(1, Ordering::Relaxed);
        let connect = self.config.connect(self.tls.clone());
        let (client, connection) = match tokio::time::timeout(self.acquire_timeout, connect).await {
            Ok(Ok(pair)) => pair,
            Ok(Err(error)) => return Err(map_connect_error(operation, &error)),
            Err(_) => {
                return Err(DatabaseError::BackendBusy {
                    operation: operation.to_owned(),
                    busy_timeout_ms: duration_ms(self.acquire_timeout),
                    detail: "PostgreSQL connection attempt timed out".to_owned(),
                });
            }
        };
        let connection = tokio::spawn(async move {
            if let Err(error) = connection.await {
                // Only the redacted classification crosses this boundary:
                // SQLSTATE and constraint name, never server text, addresses,
                // or connection parameters.
                let failure = sql::classify_pg_error("connection", &error);
                tracing::warn!(failure = %failure, "PostgreSQL connection task ended");
            }
        });
        // Every pooled session carries a bounded advisory/row lock wait so a
        // stalled lock holder fails closed instead of parking the connection
        // forever. Migrations temporarily set this to 0 for their own fixed
        // lock and restore it before the lease returns.
        match tokio::time::timeout(
            self.acquire_timeout,
            client.batch_execute("SET lock_timeout = '5000ms'"),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                connection.abort();
                return Err(map_connect_error(operation, &error));
            }
            Err(_) => {
                connection.abort();
                return Err(DatabaseError::BackendBusy {
                    operation: operation.to_owned(),
                    busy_timeout_ms: duration_ms(self.acquire_timeout),
                    detail: "PostgreSQL connection setup timed out".to_owned(),
                });
            }
        }
        Ok(IdleClient {
            client: Arc::new(client),
            connection,
            statements: Arc::new(sql::PgStatementCache::new(sql::PG_STATEMENT_CACHE_CAPACITY)),
        })
    }

    /// Check out one connection, respecting the bounded pool capacity.
    pub(crate) async fn acquire(
        self: &Arc<Self>,
        operation: &str,
    ) -> Result<PostgresLease, DatabaseError> {
        {
            let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            if state.closed {
                return Err(DatabaseError::Closed);
            }
        }
        self.counters.record_acquire();
        let permit = match Arc::clone(&self.permits).try_acquire_owned() {
            Ok(permit) => permit,
            Err(TryAcquireError::Closed) => return Err(DatabaseError::Closed),
            Err(TryAcquireError::NoPermits) => {
                let started = Instant::now();
                let result = tokio::time::timeout(
                    self.acquire_timeout,
                    Arc::clone(&self.permits).acquire_owned(),
                )
                .await;
                self.counters.record_wait(started.elapsed());
                match result {
                    Ok(Ok(permit)) => permit,
                    Ok(Err(_)) => return Err(DatabaseError::Closed),
                    Err(_) => {
                        return Err(DatabaseError::BackendBusy {
                            operation: operation.to_owned(),
                            busy_timeout_ms: duration_ms(self.acquire_timeout),
                            detail: "PostgreSQL connection pool is saturated".to_owned(),
                        });
                    }
                }
            }
        };
        let (candidate, dead, reservation) = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            if state.closed {
                // Dropping the state guard, reservation, and permit returns
                // Closed without counting a slot.
                return Err(DatabaseError::Closed);
            }
            let mut dead = Vec::new();
            let candidate = loop {
                match state.idle.pop() {
                    Some(slot) if slot.client.is_closed() => dead.push(slot),
                    other => break other,
                }
            };
            // One count per held permit: either the popped idle slot or a
            // reservation made before dialing a replacement connection.
            state.in_use += 1;
            let reservation = ReservationGuard {
                pool: self,
                active: true,
            };
            (candidate, dead, reservation)
        };
        for slot in dead {
            slot.connection.abort();
        }
        if let Some(slot) = candidate {
            reservation.disarm();
            return Ok(PostgresLease {
                pool: Arc::clone(self),
                permit: Some(permit),
                slot: Some(slot),
                discard: false,
            });
        }
        let slot = self.connect_one(operation).await?;
        let closed = self
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .closed;
        if closed {
            slot.connection.abort();
            return Err(DatabaseError::Closed);
        }
        reservation.disarm();
        Ok(PostgresLease {
            pool: Arc::clone(self),
            permit: Some(permit),
            slot: Some(slot),
            discard: false,
        })
    }

    /// Return one bounded diagnostics snapshot of pool capacity and wait.
    pub(crate) fn diagnostics(&self) -> crate::db::PostgresPoolDiagnostics {
        let (acquire_count, wait_count, wait_total_us, wait_max_us) = self.counters.snapshot();
        let (in_use, idle) = {
            let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            (state.in_use, state.idle.len())
        };
        crate::db::PostgresPoolDiagnostics {
            capacity: self.capacity,
            in_use,
            idle,
            acquire_count,
            wait_count,
            wait_total_ms: wait_total_us / 1_000,
            wait_max_ms: wait_max_us / 1_000,
        }
    }

    /// Close the pool: refuse new leases and discard idle connections.
    pub(crate) fn close(&self) {
        let slots = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            state.closed = true;
            std::mem::take(&mut state.idle)
        };
        self.permits.close();
        for slot in slots {
            slot.connection.abort();
        }
    }
}

fn duration_ms(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

fn map_connect_error(operation: &str, error: &tokio_postgres::Error) -> DatabaseError {
    match sql::classify_pg_error(operation, error) {
        sql::Error::Busy { detail, .. } | sql::Error::Serialization { detail, .. } => {
            DatabaseError::BackendBusy {
                operation: operation.to_owned(),
                busy_timeout_ms: 0,
                detail,
            }
        }
        sql::Error::Unavailable { detail } | sql::Error::Backend { detail } => {
            DatabaseError::Unavailable {
                operation: operation.to_owned(),
                detail,
            }
        }
        sql::Error::Closed => DatabaseError::Closed,
        other => DatabaseError::Unavailable {
            operation: operation.to_owned(),
            detail: other.to_string(),
        },
    }
}

#[cfg(test)]
impl PostgresPool {
    fn test_pool(capacity: usize, config: tokio_postgres::Config) -> Arc<Self> {
        Arc::new(Self {
            config,
            tls: build_tls().expect("test TLS connector builds"),
            capacity,
            permits: Arc::new(Semaphore::new(capacity)),
            state: Mutex::new(PoolState {
                idle: Vec::new(),
                in_use: 0,
                closed: false,
            }),
            acquire_timeout: ACQUIRE_TIMEOUT,
            counters: PoolWaitCounters::default(),
            connect_count: AtomicU64::new(0),
        })
    }

    fn connect_count(&self) -> u64 {
        self.connect_count.load(Ordering::Relaxed)
    }
}

fn build_tls() -> Result<MakeRustlsConnect, DatabaseError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| DatabaseError::Configuration {
            detail: "could not configure PostgreSQL TLS protocol versions".to_owned(),
        })?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(MakeRustlsConnect::new(client_config))
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use crate::config::DatabaseBackend;
    use crate::db::{DatabaseConfig, DatabaseError, validate_postgres_url};

    use super::{
        PoolWaitCounters, PostgresPool, PostgresUrlError, SslMode, resolve_postgres_config,
    };

    const POOL_OPEN_URL_ENV: &str = "EGGPOOL_TEST_POSTGRES_URL_VALIDATION_POOL_OPEN";
    const UNSAFE_TCP_URL: &str =
        "postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=prefer";

    fn validation_error(url: &str) -> PostgresUrlError {
        match validate_postgres_url(url) {
            Err(error) => error,
            Ok(_) => panic!("expected PostgreSQL URL validation to fail"),
        }
    }

    #[test]
    fn tcp_disable_is_refused() {
        assert_eq!(
            validation_error(
                "postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=disable"
            ),
            PostgresUrlError::TcpTlsRequired
        );
    }

    #[test]
    fn tcp_default_sslmode_is_refused() {
        assert_eq!(
            validation_error(
                "postgresql://user-marker:password-marker@host-marker.invalid/eggpool"
            ),
            PostgresUrlError::TcpTlsRequired
        );
    }

    #[test]
    fn tcp_prefer_is_refused() {
        assert_eq!(
            validation_error(
                "postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=prefer"
            ),
            PostgresUrlError::TcpTlsRequired
        );
    }

    #[test]
    fn tcp_require_is_accepted_structurally() {
        let config = validate_postgres_url(
            "postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=require",
        )
        .expect("TLS-required TCP URL should validate without dialing");
        assert_eq!(config.get_ssl_mode(), SslMode::Require);
    }

    #[cfg(unix)]
    #[test]
    fn unix_socket_disable_is_accepted() {
        let config = validate_postgres_url(
            "postgresql://user-marker@%2Fvar%2Frun%2Fpostgresql/eggpool?sslmode=disable",
        )
        .expect("Unix-socket URL with TLS disabled should validate without dialing");
        assert_eq!(config.get_hosts().len(), 1);
    }

    #[test]
    fn malformed_url_is_refused() {
        assert_eq!(
            validation_error("postgresql://[not-a-url"),
            PostgresUrlError::InvalidUrl
        );
    }

    #[test]
    fn unsupported_sslmode_value_is_refused() {
        assert_eq!(
            validation_error(
                "postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=verify-full"
            ),
            PostgresUrlError::InvalidUrl
        );
    }

    #[test]
    fn missing_host_is_refused() {
        assert_eq!(
            validation_error("postgresql:///eggpool?sslmode=disable"),
            PostgresUrlError::MissingHost
        );
    }

    #[test]
    fn validation_error_display_is_secret_free() {
        let error = validation_error(UNSAFE_TCP_URL).to_string();
        assert!(error.contains("sslmode=require"));
        for marker in [
            "postgresql://",
            "user-marker",
            "password-marker",
            "host-marker.invalid",
        ] {
            assert!(!error.contains(marker));
        }
    }

    #[test]
    fn postgres_url_resolves_from_the_adjacent_env_file() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let config_path = directory.path().join("config.toml");
        let env_name = format!("EGGPOOL_TEST_POSTGRES_URL_FILE_{}", std::process::id());
        std::fs::write(
            directory.path().join(".env"),
            format!("{env_name}=postgresql://user-marker:password-marker@host-marker.invalid/eggpool?sslmode=require\n"),
        )
        .expect("env file writes");
        let config = DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            url_env: Some(env_name),
            config_path: Some(config_path),
            ..DatabaseConfig::default()
        };
        let parsed = resolve_postgres_config(&config)
            .expect("env-file PostgreSQL URL should validate without dialing");
        assert_eq!(parsed.get_ssl_mode(), SslMode::Require);

        let unresolved = DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            url_env: Some(format!(
                "EGGPOOL_TEST_POSTGRES_URL_ABSENT_{}",
                std::process::id()
            )),
            config_path: None,
            ..DatabaseConfig::default()
        };
        match resolve_postgres_config(&unresolved) {
            Err(DatabaseError::Configuration { detail }) => {
                assert!(detail.contains("is not set"), "{detail}");
                assert!(!detail.contains("postgresql://"), "{detail}");
            }
            other => panic!("expected configuration error, got {other:?}"),
        }
    }

    #[test]
    fn pool_open_rejects_unsafe_tcp_url_before_tls_or_connect() {
        // Scope the URL to an isolated child process rather than mutating the
        // test runner's process-global environment.
        let output = Command::new(std::env::current_exe().expect("test executable path"))
            .args([
                "--exact",
                "db::postgres::tests::pool_open_child_rejects_unsafe_tcp_url",
                "--ignored",
            ])
            .env(POOL_OPEN_URL_ENV, UNSAFE_TCP_URL)
            .output()
            .expect("run isolated PostgresPool::open test");
        assert!(
            output.status.success(),
            "isolated PostgresPool::open URL-policy test failed"
        );
    }

    #[tokio::test]
    async fn pool_open_rejects_zero_capacity_before_environment_lookup() {
        let config = DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            url_env: Some("EGGPOOL_TEST_ZERO_CAPACITY_URL_ENV_MISSING".to_owned()),
            pool_max_connections: 0,
            ..DatabaseConfig::default()
        };
        match PostgresPool::open(&config).await {
            Err(DatabaseError::Configuration { detail }) => {
                assert!(
                    detail.contains("pool_max_connections"),
                    "zero capacity must name the configuration field: {detail}"
                );
                assert!(
                    detail.contains("at least 1"),
                    "zero capacity must state the valid bound: {detail}"
                );
            }
            Err(other) => panic!("zero-capacity pool must be rejected as configuration: {other}"),
            Ok(_) => panic!("zero-capacity pool must be rejected as configuration"),
        }
    }

    #[test]
    fn pool_wait_counters_record_bounded_totals_and_maximum() {
        let counters = PoolWaitCounters::default();
        counters.record_acquire();
        counters.record_acquire();
        counters.record_wait(Duration::from_micros(1_500));
        counters.record_wait(Duration::from_micros(2_250));
        let (acquire_count, wait_count, wait_total_us, wait_max_us) = counters.snapshot();
        assert_eq!(acquire_count, 2);
        assert_eq!(wait_count, 2);
        assert_eq!(wait_total_us, 3_750);
        assert_eq!(wait_max_us, 2_250);
    }

    #[tokio::test]
    #[ignore = "subprocess-only helper for the pre-connect PostgreSQL URL policy test"]
    async fn pool_open_child_rejects_unsafe_tcp_url() {
        let config = DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            path: String::new(),
            busy_timeout_ms: 0,
            wal: false,
            synchronous: String::new(),
            read_only: false,
            journal_size_limit: None,
            url_env: Some(POOL_OPEN_URL_ENV.to_owned()),
            config_path: None,
            pool_max_connections: 1,
        };
        match PostgresPool::open(&config).await {
            Err(DatabaseError::Configuration { detail }) => {
                assert!(
                    detail.contains("sslmode=require"),
                    "pool open did not report the TCP TLS requirement"
                );
            }
            _ => panic!("pool open did not refuse the unsafe URL as a configuration error"),
        }
    }

    fn missing_unix_socket_config() -> tokio_postgres::Config {
        let path = format!("eggpool-missing-pg-socket-{}", std::process::id());
        let url = format!("postgresql://user-marker@%2Ftmp%2F{path}/eggpool?sslmode=disable");
        validate_postgres_url(&url).expect("missing-socket URL is structurally valid")
    }

    #[tokio::test]
    async fn closed_pool_refuses_acquire_without_counting_a_slot() {
        let pool = PostgresPool::test_pool(2, missing_unix_socket_config());
        pool.close();
        let error = pool
            .acquire("test")
            .await
            .err()
            .expect("closed pool refuses acquisition");
        assert!(matches!(error, DatabaseError::Closed));
        let diagnostics = pool.diagnostics();
        assert_eq!(diagnostics.capacity, 2);
        assert_eq!(diagnostics.in_use, 0);
        assert_eq!(diagnostics.idle, 0);
    }

    #[tokio::test]
    async fn connect_failure_rolls_back_reservation_and_reports_coherent_diagnostics() {
        let pool = PostgresPool::test_pool(1, missing_unix_socket_config());
        let result = tokio::time::timeout(Duration::from_secs(2), pool.acquire("test-connect"))
            .await
            .expect("missing socket fails without waiting for the acquire timeout");
        assert!(result.is_err(), "connecting to a missing socket must fail");
        let diagnostics = pool.diagnostics();
        assert_eq!(diagnostics.capacity, 1);
        assert_eq!(diagnostics.in_use, 0);
        assert_eq!(diagnostics.idle, 0);
        assert!(diagnostics.in_use + diagnostics.idle <= diagnostics.capacity);
        assert_eq!(pool.connect_count(), 1);
    }

    #[test]
    fn diagnostics_reflect_one_locked_state_snapshot() {
        let pool = PostgresPool::test_pool(3, missing_unix_socket_config());
        {
            let mut state = pool.state.lock().unwrap_or_else(|error| error.into_inner());
            state.in_use = 2;
        }
        let diagnostics = pool.diagnostics();
        assert_eq!(
            (diagnostics.capacity, diagnostics.in_use, diagnostics.idle),
            (3, 2, 0)
        );
        pool.close();
        let diagnostics = pool.diagnostics();
        assert_eq!(
            (diagnostics.capacity, diagnostics.in_use, diagnostics.idle),
            (3, 2, 0)
        );
    }

    #[cfg(feature = "postgres")]
    #[ignore = "requires EGGPOOL_TEST_POSTGRES_URL and a disposable database"]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn postgres_pool_capacity_invariant_holds_under_churn() {
        const ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
        let config = DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            url_env: Some(ENV.to_owned()),
            pool_max_connections: 4,
            ..DatabaseConfig::default()
        };
        let pool = PostgresPool::open(&config)
            .await
            .expect("pool opens with EGGPOOL_TEST_POSTGRES_URL pointing at a disposable database");
        assert_eq!(pool.diagnostics().capacity, 4);

        let done = Arc::new(AtomicBool::new(false));
        let observer_pool = Arc::clone(&pool);
        let observer_done = Arc::clone(&done);
        let observer = tokio::spawn(async move {
            let mut samples = 0usize;
            while !observer_done.load(Ordering::Acquire) {
                let diagnostics = observer_pool.diagnostics();
                assert!(
                    diagnostics.in_use <= diagnostics.capacity
                        && diagnostics.idle <= diagnostics.capacity
                        && diagnostics.in_use + diagnostics.idle <= diagnostics.capacity,
                    "incoherent pool snapshot: capacity={} in_use={} idle={}",
                    diagnostics.capacity,
                    diagnostics.in_use,
                    diagnostics.idle
                );
                samples += 1;
                tokio::task::yield_now().await;
            }
            samples
        });

        let mut tasks = Vec::new();
        for _ in 0..32u64 {
            let pool = Arc::clone(&pool);
            tasks.push(tokio::spawn(async move {
                for _ in 0..20u64 {
                    let lease = pool
                        .acquire("churn")
                        .await
                        .expect("pool acquires under churn");
                    lease
                        .client()
                        .simple_query("SELECT 1")
                        .await
                        .expect("pooled connection answers a query");
                    drop(lease);
                }
            }));
        }
        for task in tasks {
            task.await.expect("churn task completes");
        }
        done.store(true, Ordering::Release);
        let samples = observer.await.expect("observer completes");
        assert!(samples > 0, "observer must sample the pool at least once");

        let diagnostics = pool.diagnostics();
        assert_eq!(diagnostics.in_use, 0);
        assert!(diagnostics.in_use + diagnostics.idle <= diagnostics.capacity);
        assert!(
            pool.connect_count() <= 4,
            "healthy connection churn must reuse slots instead of opening more than capacity (opened {})",
            pool.connect_count()
        );

        let mut discarded = pool.acquire("discard").await.expect("acquire for discard");
        discarded.discard();
        drop(discarded);
        let healthy = pool
            .acquire("after-discard")
            .await
            .expect("acquire after discard");
        healthy
            .client()
            .simple_query("SELECT 1")
            .await
            .expect("replacement connection answers a query");
        let diagnostics = pool.diagnostics();
        assert!(diagnostics.in_use + diagnostics.idle <= diagnostics.capacity);
        drop(healthy);

        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(pool.acquire("hold").await.expect("acquire capacity slot"));
        }
        let waiter_pool = Arc::clone(&pool);
        let waiter = tokio::spawn(async move { waiter_pool.acquire("waiting").await });
        pool.close();
        drop(held);
        let waiter_result = waiter.await.expect("waiter task completes");
        assert!(matches!(waiter_result, Err(DatabaseError::Closed)));
        assert!(matches!(
            pool.acquire("closed").await,
            Err(DatabaseError::Closed)
        ));
        let diagnostics = pool.diagnostics();
        assert_eq!(diagnostics.in_use, 0);
        assert_eq!(diagnostics.idle, 0);
    }

    async fn prepared_statement_count(client: &tokio_postgres::Client, statement: &str) -> i64 {
        let rows = client
            .query(
                "SELECT COUNT(*) FROM pg_prepared_statements WHERE statement = $1",
                &[&statement],
            )
            .await
            .expect("prepared statement inventory query succeeds");
        rows[0].get(0)
    }

    #[cfg(feature = "postgres")]
    #[ignore = "requires EGGPOOL_TEST_POSTGRES_URL and a disposable database"]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn postgres_statement_cache_follows_slot_lifecycle() {
        const ENV: &str = "EGGPOOL_TEST_POSTGRES_URL";
        const SQL: &str = "SELECT 41 + 1";
        let config = DatabaseConfig {
            backend: DatabaseBackend::Postgres,
            url_env: Some(ENV.to_owned()),
            pool_max_connections: 1,
            ..DatabaseConfig::default()
        };
        let pool = PostgresPool::open(&config)
            .await
            .expect("single-slot pool opens with EGGPOOL_TEST_POSTGRES_URL pointing at a disposable database");
        let handle = tokio::runtime::Handle::current();
        let lease = pool.acquire("cache-warm").await.expect("first lease");
        let warm_cache = lease.statements();
        {
            let session =
                crate::db::sql::PgSession::new(lease.client(), handle.clone(), lease.statements());
            let connection = crate::db::sql::Connection::postgres(&session);
            for expected in [42_i64, 42_i64] {
                let mut statement = connection.prepare(SQL).expect("warm prepare");
                let value: i64 = statement
                    .query_row(
                        crate::db::sql::params![],
                        |row| -> crate::db::sql::Result<i64> { row.get(0) },
                    )
                    .expect("warm query");
                assert_eq!(value, expected);
            }
            let trace = connection.execution_trace();
            assert_eq!(
                trace
                    .statements()
                    .iter()
                    .filter(|event| event.action == crate::db::sql::StatementAction::Prepared)
                    .count(),
                2,
                "every prepare call records a Prepared trace event on the warm slot"
            );
            assert_eq!(
                trace
                    .statements()
                    .iter()
                    .filter(|event| event.action == crate::db::sql::StatementAction::Queried)
                    .count(),
                2
            );
        }
        assert_eq!(
            prepared_statement_count(&lease.client(), SQL).await,
            1,
            "repeated execution on one slot prepares one server-side statement"
        );
        drop(lease);

        let lease = pool.acquire("cache-reuse").await.expect("reuse lease");
        assert!(
            Arc::ptr_eq(&warm_cache, &lease.statements()),
            "a healthy slot return preserves the statement cache"
        );
        {
            let session =
                crate::db::sql::PgSession::new(lease.client(), handle.clone(), lease.statements());
            let connection = crate::db::sql::Connection::postgres(&session);
            let mut statement = connection.prepare(SQL).expect("reuse prepare");
            let value: i64 = statement
                .query_row(
                    crate::db::sql::params![],
                    |row| -> crate::db::sql::Result<i64> { row.get(0) },
                )
                .expect("reuse query");
            assert_eq!(value, 42);
            let trace = connection.execution_trace();
            assert_eq!(
                trace
                    .statements()
                    .iter()
                    .filter(|event| event.action == crate::db::sql::StatementAction::Prepared)
                    .count(),
                1,
                "a cache hit still records a Prepared trace event"
            );
        }
        assert_eq!(
            prepared_statement_count(&lease.client(), SQL).await,
            1,
            "slot reuse does not prepare a second server-side statement"
        );
        assert_eq!(pool.connect_count(), 1);

        let mut lease = lease;
        lease.discard();
        drop(lease);
        let lease = pool
            .acquire("cache-fresh")
            .await
            .expect("fresh lease after discard");
        assert_eq!(pool.connect_count(), 2);
        assert!(
            !Arc::ptr_eq(&warm_cache, &lease.statements()),
            "discarding the slot drops its statement cache with the connection"
        );
        assert_eq!(
            prepared_statement_count(&lease.client(), SQL).await,
            0,
            "a fresh connection inherits no prepared statement"
        );
        {
            let session =
                crate::db::sql::PgSession::new(lease.client(), handle.clone(), lease.statements());
            let connection = crate::db::sql::Connection::postgres(&session);
            let mut statement = connection.prepare(SQL).expect("fresh prepare");
            let value: i64 = statement
                .query_row(
                    crate::db::sql::params![],
                    |row| -> crate::db::sql::Result<i64> { row.get(0) },
                )
                .expect("fresh query");
            assert_eq!(value, 42);
        }
        assert_eq!(
            prepared_statement_count(&lease.client(), SQL).await,
            1,
            "the fresh slot prepares its own statement"
        );
        drop(lease);
        pool.close();
        assert!(matches!(
            pool.acquire("cache-closed").await,
            Err(DatabaseError::Closed)
        ));
    }
}
