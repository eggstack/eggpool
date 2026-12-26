//! Canonical migration discovery, checksum validation, and application.

use super::{Database, DatabaseError};
use sha2::{Digest, Sha256};

/// One migration embedded from the Rust-owned canonical asset tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sql: &'static str,
    pub expected_sha256: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/eggpool_migrations.rs"));
include!(concat!(env!("OUT_DIR"), "/eggpool_postgres_migrations.rs"));

/// The current migration ledger state observed in SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationState {
    pub applied_versions: Vec<u32>,
    pub applied_this_run: Vec<u32>,
}

/// Applies canonical migrations without rewriting or renumbering history.
#[derive(Debug, Clone)]
pub struct MigrationRunner {
    database: Database,
}

/// A session-level PostgreSQL advisory lock that always unlocks before the
/// connection can return to the pool, including on early error or panic.
#[cfg(feature = "postgres")]
struct MigrationAdvisoryLock<'a> {
    session: &'a super::sql::PgSession,
    key: i64,
    held: bool,
}

#[cfg(feature = "postgres")]
impl<'a> MigrationAdvisoryLock<'a> {
    fn acquire(session: &'a super::sql::PgSession, key: i64) -> Result<Self, super::sql::Error> {
        use super::sql::params;
        session.query_sql("SELECT pg_advisory_lock($1)", params![key], |_| Ok(()))?;
        Ok(Self {
            session,
            key,
            held: true,
        })
    }

    fn release(&mut self) -> Result<(), super::sql::Error> {
        if !self.held {
            return Ok(());
        }
        self.held = false;
        use super::sql::params;
        self.session
            .query_sql("SELECT pg_advisory_unlock($1)", params![self.key], |_| {
                Ok(())
            })
            .map(|_| ())
    }
}

#[cfg(feature = "postgres")]
impl Drop for MigrationAdvisoryLock<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

/// Temporarily unbounds the session lock wait for the fixed migration advisory
/// lock. Explicit cleanup restores the bounded runtime setting and reports a
/// failure so the caller can discard the lease; Drop restores best-effort on
/// early return or panic after the advisory lock guard has unlocked.
#[cfg(feature = "postgres")]
struct MigrationLockTimeout<'a> {
    session: &'a super::sql::PgSession,
    active: bool,
}

#[cfg(feature = "postgres")]
impl<'a> MigrationLockTimeout<'a> {
    fn unbounded(session: &'a super::sql::PgSession) -> Result<Self, super::sql::Error> {
        session.batch_execute_raw("SET lock_timeout = 0")?;
        Ok(Self {
            session,
            active: true,
        })
    }

    fn restore(&mut self) -> Result<(), super::sql::Error> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        self.session
            .batch_execute_raw("SET lock_timeout = '5000ms'")
    }
}

#[cfg(feature = "postgres")]
impl Drop for MigrationLockTimeout<'_> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// One baseline migration's transaction. Dropping an uncommitted guard rolls
/// back; a failed rollback discards the lease so the connection cannot return
/// to the pool with a transaction still open.
#[cfg(feature = "postgres")]
struct MigrationTransaction<'a> {
    session: &'a super::sql::PgSession,
    lease: &'a mut super::postgres::PostgresLease,
    open: bool,
}

#[cfg(feature = "postgres")]
impl<'a> MigrationTransaction<'a> {
    fn begin(
        session: &'a super::sql::PgSession,
        lease: &'a mut super::postgres::PostgresLease,
    ) -> Result<Self, super::sql::Error> {
        session.batch_execute_raw("BEGIN")?;
        Ok(Self {
            session,
            lease,
            open: true,
        })
    }

    fn commit(mut self) -> Result<(), super::sql::Error> {
        match self.session.batch_execute_raw("COMMIT") {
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

    fn rollback(&mut self) -> Result<(), super::sql::Error> {
        if !self.open {
            return Ok(());
        }
        self.open = false;
        match self.session.batch_execute_raw("ROLLBACK") {
            Ok(()) => Ok(()),
            Err(error) => {
                self.lease.discard();
                Err(error)
            }
        }
    }
}

#[cfg(feature = "postgres")]
impl Drop for MigrationTransaction<'_> {
    fn drop(&mut self) {
        let _ = self.rollback();
    }
}

impl MigrationRunner {
    pub fn new(database: &Database) -> Self {
        Self {
            database: database.clone(),
        }
    }

    pub fn migrations() -> &'static [Migration] {
        MIGRATIONS
    }

    pub fn validate_embedded_checksums() -> Result<(), DatabaseError> {
        Self::validate_checksums(MIGRATIONS)
    }

    pub fn postgres_migrations() -> &'static [Migration] {
        POSTGRES_MIGRATIONS
    }

    pub fn validate_embedded_postgres_checksums() -> Result<(), DatabaseError> {
        Self::validate_checksums(POSTGRES_MIGRATIONS)
    }

    pub fn validate_checksums(migrations: &[Migration]) -> Result<(), DatabaseError> {
        for migration in migrations {
            let actual = hex_digest(migration.sql.as_bytes());
            if actual != migration.expected_sha256 {
                return Err(DatabaseError::MigrationChecksumMismatch {
                    name: migration.name.to_owned(),
                    expected: migration.expected_sha256.to_owned(),
                    actual,
                });
            }
        }
        Ok(())
    }

    pub async fn run(&self) -> Result<MigrationState, DatabaseError> {
        match self.database.backend() {
            super::contract::BackendKind::Sqlite => self.run_sqlite().await,
            super::contract::BackendKind::PostgreSql => {
                #[cfg(feature = "postgres")]
                {
                    self.run_postgres().await
                }
                #[cfg(not(feature = "postgres"))]
                {
                    Err(DatabaseError::UnsupportedCapability {
                        capability: "postgres feature",
                    })
                }
            }
        }
    }

    #[cfg(feature = "postgres")]
    async fn run_postgres(&self) -> Result<MigrationState, DatabaseError> {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        use super::connection::PostgresCancellation;
        use super::sql;
        use sql::params;

        // A fixed session-level advisory-lock key ("EGGPOOL\x01"). Every
        // migrator takes it on one pinned client before reading the ledger,
        // so concurrent starters serialize and only one applies pending
        // versions.
        const ADVISORY_LOCK_KEY: i64 = 0x4547_4750_4f4f_4c01;
        Self::validate_embedded_postgres_checksums()?;
        // The lease belongs to the blocking closure for the whole migration
        // pass. Dropping this future sets `cancelled`; the closure stops
        // after the in-flight migration rolls back, unlocks the advisory
        // lock, and only then lets the connection return to the pool.
        let lease = self.database.postgres_lease("migrate").await?;
        let handle = tokio::runtime::Handle::current();
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut cancellation = PostgresCancellation::new(Arc::clone(&cancelled));
        let outcome = tokio::task::spawn_blocking(move || -> Result<MigrationState, DatabaseError> {
            let mut lease = lease;
            let session = sql::PgSession::new(lease.client(), handle, lease.statements());
            let map = |error: sql::Error| DatabaseError::MigrationFailed {
                detail: error.to_string(),
            };
            let mut lock_timeout = MigrationLockTimeout::unbounded(&session).map_err(&map)?;
            let mut advisory = match MigrationAdvisoryLock::acquire(&session, ADVISORY_LOCK_KEY) {
                Ok(advisory) => advisory,
                Err(error) => {
                    if lock_timeout.restore().is_err() {
                        lease.discard();
                    }
                    return Err(map(error));
                }
            };
            let result = (|| -> Result<MigrationState, DatabaseError> {
                // The generated baseline creates the `_migrations` ledger
                // table itself, so an empty database has no ledger yet. Read
                // the ledger only when it exists; the baseline then creates
                // it inside the migration transaction and the ledger row is
                // written in that same transaction.
                let ledger_exists = session
                    .query_sql(
                        "SELECT to_regclass('_migrations')::text",
                        params![],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .map_err(&map)?
                    .into_iter()
                    .next()
                    .flatten()
                    .is_some();
                // Re-read after the lock is held: a concurrent migrator may
                // have committed while this one waited.
                let applied: Vec<(i64, String)> = if ledger_exists {
                    session
                        .query_sql(
                            "SELECT version, name FROM _migrations ORDER BY version",
                            params![],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .map_err(&map)?
                } else {
                    Vec::new()
                };
                let mut pending = Vec::new();
                for migration in POSTGRES_MIGRATIONS {
                    match applied
                        .iter()
                        .find(|(version, _)| *version == i64::from(migration.version))
                    {
                        Some((_, name)) if ledger_name_matches(name, migration.name) => {}
                        Some((version, name)) => {
                            return Err(DatabaseError::MigrationNameMismatch {
                                version: *version,
                                expected: migration.name.to_owned(),
                                actual: name.clone(),
                            });
                        }
                        None => pending.push(*migration),
                    }
                }
                for (version, _) in &applied {
                    if !POSTGRES_MIGRATIONS
                        .iter()
                        .any(|migration| i64::from(migration.version) == *version)
                    {
                        return Err(DatabaseError::UnknownMigration { version: *version });
                    }
                }
                for migration in &pending {
                    if cancelled.load(Ordering::Acquire) {
                        return Err(DatabaseError::WorkerClosed);
                    }
                    let mut transaction =
                        MigrationTransaction::begin(&session, &mut lease).map_err(&map)?;
                    let step = (|| -> Result<(), sql::Error> {
                        session.batch_execute_raw(migration.sql)?;
                        session.execute_sql(
                            "INSERT INTO _migrations (version, name, applied_at) VALUES (?1, ?2, datetime('now'))",
                            params![i64::from(migration.version), migration.name],
                        )?;
                        Ok(())
                    })();
                    if let Err(error) = step {
                        // Dropping `transaction` rolls back before the
                        // closure returns the lease.
                        return Err(map(error));
                    }
                    if cancelled.load(Ordering::Acquire) {
                        transaction.rollback().map_err(&map)?;
                        return Err(DatabaseError::WorkerClosed);
                    }
                    transaction.commit().map_err(&map)?;
                }
                let mut applied_versions: Vec<u32> =
                    applied.into_iter().map(|(version, _)| version as u32).collect();
                applied_versions.extend(pending.iter().map(|migration| migration.version));
                Ok(MigrationState {
                    applied_versions,
                    applied_this_run: pending.iter().map(|migration| migration.version).collect(),
                })
            })();
            let advisory_release = advisory.release();
            let timeout_restore = lock_timeout.restore();
            let cleanup_error = match (advisory_release, timeout_restore) {
                (Err(error), _) | (Ok(()), Err(error)) => Some(error),
                (Ok(()), Ok(())) => None,
            };
            if cleanup_error.is_some() {
                lease.discard();
            }
            match (result, cleanup_error) {
                (Err(migration_error), _) => Err(migration_error),
                (Ok(_), Some(error)) => Err(map(error)),
                (Ok(state), None) => Ok(state),
            }
        })
        .await
        .map_err(|_| DatabaseError::WorkerClosed)?;
        cancellation.disarm();
        outcome
    }
    async fn run_sqlite(&self) -> Result<MigrationState, DatabaseError> {
        Self::validate_embedded_checksums()?;
        self.ensure_ledger().await?;
        let applied = self.applied().await?;
        let mut pending = Vec::new();

        for migration in MIGRATIONS {
            match applied
                .iter()
                .find(|(version, _)| *version == migration.version as i64)
            {
                Some((_, name)) if ledger_name_matches(name, migration.name) => {}
                Some((version, name)) => {
                    return Err(DatabaseError::MigrationNameMismatch {
                        version: *version,
                        expected: migration.name.to_owned(),
                        actual: name.clone(),
                    });
                }
                None => pending.push(*migration),
            }
        }

        for (version, _) in &applied {
            if !MIGRATIONS
                .iter()
                .any(|migration| migration.version as i64 == *version)
            {
                return Err(DatabaseError::UnknownMigration { version: *version });
            }
        }
        if !pending.is_empty() && self.database.config().read_only {
            return Err(DatabaseError::ReadOnlyMigration);
        }

        // Atomic across versions: a crash or concurrent migrator cannot leave
        // a partial ledger. `BEGIN IMMEDIATE` serializes concurrent writers;
        // all pending migrations commit together or not at all.
        if !pending.is_empty() {
            let pending_sql: Vec<(i64, String, String)> = pending
                .iter()
                .map(|migration| {
                    (
                        migration.version as i64,
                        migration.name.to_owned(),
                        migration.sql.to_owned(),
                    )
                })
                .collect();
            self.database
                .with_transaction(move |connection| {
                    // Re-read inside the transaction: a concurrent starter
                    // may have committed while we waited on `BEGIN
                    // IMMEDIATE`. Skipping already-applied versions turns
                    // the PK conflict into a noop instead of a startup error.
                    let already: std::collections::BTreeSet<i64> = connection
                        .prepare("SELECT version FROM _migrations")?
                        .query_map([], |row| row.get(0))?
                        .collect::<Result<_, _>>()?;
                    for (version, name, sql) in &pending_sql {
                        if already.contains(version) {
                            continue;
                        }
                        connection.execute_batch(sql)?;
                        connection.execute(
                            "INSERT INTO _migrations (version, name) VALUES (?1, ?2)",
                            (version, name),
                        )?;
                    }
                    Ok(())
                })
                .await?;
        }

        let applied_versions = applied
            .into_iter()
            .map(|(version, _)| version as u32)
            .chain(pending.iter().map(|migration| migration.version))
            .collect();
        Ok(MigrationState {
            applied_versions,
            applied_this_run: pending.iter().map(|migration| migration.version).collect(),
        })
    }

    async fn ensure_ledger(&self) -> Result<(), DatabaseError> {
        if self.database.config().read_only {
            // Fail closed when the ledger is missing instead of leaving
            // `applied()` to hit a missing table.
            let exists = self
                .database
                .call(|connection| {
                    let mut statement = connection.prepare(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='_migrations'",
                    )?;
                    let count: i64 = statement.query_row([], |row| row.get(0))?;
                    Ok(count > 0)
                })
                .await?;
            if !exists {
                return Err(DatabaseError::ReadOnlyMigration);
            }
            return Ok(());
        }
        self.database
            .with_transaction(|connection| {
                connection.execute_batch(
                    "CREATE TABLE IF NOT EXISTS _migrations (\n\
                    version INTEGER PRIMARY KEY,\n\
                    name TEXT NOT NULL,\n\
                    applied_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP\n\
                )",
                )?;
                Ok(())
            })
            .await
    }

    async fn applied(&self) -> Result<Vec<(i64, String)>, DatabaseError> {
        self.database
            .call(|connection| {
                let mut statement =
                    connection.prepare("SELECT version, name FROM _migrations ORDER BY version")?;
                statement
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<Vec<_>, _>>()
            })
            .await
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn ledger_name_matches(actual: &str, expected: &str) -> bool {
    actual == expected || actual == expected.strip_suffix(".sql").unwrap_or(expected)
}

#[cfg(test)]
mod tests {
    use super::MigrationRunner;

    #[test]
    fn canonical_inventory_is_complete_and_immutable() {
        MigrationRunner::validate_embedded_checksums().expect("canonical checksums match");
        assert_eq!(MigrationRunner::migrations().len(), 90);
        assert_eq!(MigrationRunner::migrations().first().unwrap().version, 1);
        assert_eq!(MigrationRunner::migrations().last().unwrap().version, 90);
    }

    #[test]
    fn checksum_corruption_is_refused_before_database_use() {
        let mut corrupted = MigrationRunner::migrations()[0];
        corrupted.expected_sha256 = "0";
        let error = MigrationRunner::validate_checksums(&[corrupted])
            .expect_err("changed migration content must fail closed");
        assert!(matches!(
            error,
            crate::db::DatabaseError::MigrationChecksumMismatch { .. }
        ));
    }
}
