//! Bounded PostgreSQL connection pool for the single-node PostgreSQL backend.
//!
//! The pool owns one exact-pinned async driver (tokio-postgres) and a
//! pure-Rust TLS connector (tokio-postgres-rustls with the ring provider and
//! webpki roots; no OpenSSL). The connection URL comes only from the
//! environment variable named by `[database].url_env`. The URL, its user
//! information, and driver internals never appear in errors or logs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use tokio_postgres::Client;
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::db::connection::{DatabaseConfig, DatabaseError};
use crate::db::sql;

/// Acquisition and connect timeout. Bounded so a saturated pool fails with a
/// typed busy error instead of queueing a request forever.
pub(crate) const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

struct IdleClient {
    client: Arc<Client>,
    connection: JoinHandle<()>,
}

/// A bounded pool of PostgreSQL connections.
pub(crate) struct PostgresPool {
    config: tokio_postgres::Config,
    tls: MakeRustlsConnect,
    permits: Arc<Semaphore>,
    idle: Mutex<Vec<IdleClient>>,
    acquire_timeout: Duration,
    closed: AtomicBool,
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

    /// Mark the connection unusable so dropping the lease does not return it
    /// to the idle list. Used when a transaction cleanup fails and the next
    /// pooled caller must not inherit the connection.
    pub(crate) fn discard(&mut self) {
        self.discard = true;
    }
}

impl Drop for PostgresLease {
    fn drop(&mut self) {
        self.permit.take();
        let Some(slot) = self.slot.take() else {
            return;
        };
        let returned = if self.discard
            || self.pool.closed.load(Ordering::Acquire)
            || slot.client.is_closed()
        {
            false
        } else {
            let mut idle = self
                .pool
                .idle
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            idle.push(slot);
            true
        };
        if !returned {
            // The client was not moved into the idle list; its connection is
            // already closed or the pool is closed. Dropping the client
            // closes the socket; the task handle needs no abort.
        }
    }
}

impl PostgresPool {
    /// Open the pool and fail closed by establishing the first connection.
    ///
    /// The URL is read from the environment variable named by
    /// `[database].url_env`. A missing, empty, or unparseable value produces
    /// a typed configuration error that names the variable and never its
    /// value.
    pub(crate) async fn open(config: &DatabaseConfig) -> Result<Arc<Self>, DatabaseError> {
        let env_name = config
            .url_env
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| DatabaseError::Configuration {
                detail: "database.backend = \"postgres\" requires database.url_env to name the environment variable holding the PostgreSQL connection URL"
                    .to_owned(),
            })?;
        let raw = std::env::var(env_name).map_err(|error| match error {
            std::env::VarError::NotPresent => DatabaseError::Configuration {
                detail: format!("database.url_env: environment variable {env_name} is not set"),
            },
            std::env::VarError::NotUnicode(_) => DatabaseError::Configuration {
                detail: format!(
                    "database.url_env: environment variable {env_name} is not valid Unicode"
                ),
            },
        })?;
        let url = raw.trim();
        if url.is_empty() {
            return Err(DatabaseError::Configuration {
                detail: format!("database.url_env: environment variable {env_name} is empty"),
            });
        }
        let parsed = url
            .parse::<tokio_postgres::config::Config>()
            .map_err(|_| DatabaseError::Configuration {
                detail: format!(
                    "database.url_env: environment variable {env_name} does not contain a valid PostgreSQL connection URL"
                ),
            })?;
        let tls = build_tls()?;
        let pool = Arc::new(Self {
            config: parsed,
            tls,
            permits: Arc::new(Semaphore::new(
                usize::try_from(config.pool_max_connections).unwrap_or(usize::MAX),
            )),
            idle: Mutex::new(Vec::new()),
            acquire_timeout: ACQUIRE_TIMEOUT,
            closed: AtomicBool::new(false),
        });
        let first = pool.connect_one("open").await?;
        pool.idle
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(first);
        Ok(pool)
    }

    async fn connect_one(&self, operation: &str) -> Result<IdleClient, DatabaseError> {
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
        Ok(IdleClient {
            client: Arc::new(client),
            connection,
        })
    }

    /// Check out one connection, respecting the bounded pool capacity.
    pub(crate) async fn acquire(
        self: &Arc<Self>,
        operation: &str,
    ) -> Result<PostgresLease, DatabaseError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(DatabaseError::Closed);
        }
        let permit = match tokio::time::timeout(
            self.acquire_timeout,
            Arc::clone(&self.permits).acquire_owned(),
        )
        .await
        {
            Ok(Ok(permit)) => permit,
            Ok(Err(_)) => return Err(DatabaseError::Closed),
            Err(_) => {
                return Err(DatabaseError::BackendBusy {
                    operation: operation.to_owned(),
                    busy_timeout_ms: duration_ms(self.acquire_timeout),
                    detail: "PostgreSQL connection pool is saturated".to_owned(),
                });
            }
        };
        if self.closed.load(Ordering::Acquire) {
            drop(permit);
            return Err(DatabaseError::Closed);
        }
        loop {
            let candidate = self
                .idle
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .pop();
            match candidate {
                Some(slot) if slot.client.is_closed() => {
                    slot.connection.abort();
                }
                Some(slot) => {
                    return Ok(PostgresLease {
                        pool: Arc::clone(self),
                        permit: Some(permit),
                        slot: Some(slot),
                        discard: false,
                    });
                }
                None => break,
            }
        }
        let slot = self.connect_one(operation).await?;
        if self.closed.load(Ordering::Acquire) {
            drop(permit);
            return Err(DatabaseError::Closed);
        }
        Ok(PostgresLease {
            pool: Arc::clone(self),
            permit: Some(permit),
            slot: Some(slot),
            discard: false,
        })
    }

    /// Close the pool: refuse new leases and discard idle connections.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let slots =
            std::mem::take(&mut *self.idle.lock().unwrap_or_else(|error| error.into_inner()));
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
        sql::Error::Busy { detail, .. } => DatabaseError::BackendBusy {
            operation: operation.to_owned(),
            busy_timeout_ms: 0,
            detail,
        },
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
