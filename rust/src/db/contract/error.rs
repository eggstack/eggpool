use thiserror::Error;
use tokio_rusqlite::rusqlite::Error as SqliteError;
use tokio_rusqlite::rusqlite::ffi;

use crate::db::DatabaseError;
use crate::db::sql;

use super::PersistenceCapability;

/// A backend-neutral persistence failure.
///
/// Adapters own driver translation; domain modules match only these categories.
/// The existing `DatabaseError` mapping remains intact for compatibility
/// callers because this type converts from it without changing its behavior.
#[derive(Debug, Error)]
pub enum PersistenceError {
    #[error("persistence connection is closed")]
    Closed,
    #[error("persistence store is read-only")]
    ReadOnly,
    #[error("persistence resource was not found: {entity}")]
    NotFound { entity: &'static str },
    #[error("persistence conflict during {operation}: {detail}")]
    Conflict { operation: String, detail: String },
    #[error("persistence constraint violation during {operation}: {detail}")]
    Constraint { operation: String, detail: String },
    #[error("persistence busy during {operation} after {busy_timeout_ms} ms: {detail}")]
    Busy {
        operation: String,
        busy_timeout_ms: u32,
        detail: String,
    },
    #[error("persistence migration failure: {detail}")]
    Migration { detail: String },
    #[error("persistence backend does not support required capability: {}", capability.as_str())]
    UnsupportedCapability { capability: PersistenceCapability },
    #[error("persistence unavailable during {operation}: {detail}")]
    Unavailable { operation: String, detail: String },
    #[error("persistence integrity failure: {detail}")]
    Integrity { detail: String },
    #[error("persistence backend failure during {operation}: {source}")]
    Backend {
        operation: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl PersistenceError {
    pub fn from_database_error(error: DatabaseError) -> Self {
        match error {
            DatabaseError::Closed => Self::Closed,
            DatabaseError::ReadOnly => Self::ReadOnly,
            DatabaseError::Busy {
                operation,
                busy_timeout_ms,
                source,
            } => Self::Busy {
                operation,
                busy_timeout_ms,
                detail: source.to_string(),
            },
            DatabaseError::Sqlite { operation, source } => classify_sqlite(operation, *source),
            DatabaseError::Transaction { source } => {
                classify_sqlite("transaction".to_owned(), *source)
            }
            DatabaseError::RollbackFailed { source, operation } => Self::Backend {
                operation: operation.to_string(),
                source: Box::new(*source),
            },
            DatabaseError::CommitFailed {
                source,
                rollback_error,
            } => Self::Backend {
                operation: "commit".to_owned(),
                source: Box::new(CommitFailure {
                    source: *source,
                    rollback_error: rollback_error.map(|error| *error),
                }),
            },
            DatabaseError::Integrity { detail } => Self::Integrity { detail },
            DatabaseError::MigrationChecksumMismatch {
                name,
                expected,
                actual,
            } => Self::Migration {
                detail: format!("checksum mismatch for {name}: expected {expected}, got {actual}"),
            },
            DatabaseError::UnknownMigration { version } => Self::Migration {
                detail: format!("unknown applied migration version {version}"),
            },
            DatabaseError::MigrationNameMismatch {
                version,
                expected,
                actual,
            } => Self::Migration {
                detail: format!(
                    "migration {version} ledger name {actual:?} does not match {expected:?}"
                ),
            },
            DatabaseError::ReadOnlyMigration => Self::Migration {
                detail: "database schema requires migrations but is read-only".to_owned(),
            },
            DatabaseError::WorkerClosed => Self::Unavailable {
                operation: "worker".to_owned(),
                detail: "database worker semaphore closed".to_owned(),
            },
            DatabaseError::LeaseLost => Self::Unavailable {
                operation: "task leadership".to_owned(),
                detail: "shared task leadership lease is no longer held".to_owned(),
            },
            DatabaseError::Query { operation, source } => Self::from_sql_error(operation, *source),
            DatabaseError::BackendBusy {
                operation,
                busy_timeout_ms,
                detail,
            } => Self::Busy {
                operation,
                busy_timeout_ms,
                detail,
            },
            DatabaseError::Unavailable { operation, detail } => {
                Self::Unavailable { operation, detail }
            }
            DatabaseError::UnsupportedCapability { capability } => {
                if capability == "sqlite maintenance" {
                    Self::UnsupportedCapability {
                        capability: PersistenceCapability::SqliteMaintenance,
                    }
                } else {
                    Self::Unavailable {
                        operation: "capability".to_owned(),
                        detail: format!(
                            "backend does not support required capability: {capability}"
                        ),
                    }
                }
            }
            DatabaseError::Configuration { detail } => Self::Unavailable {
                operation: "configuration".to_owned(),
                detail,
            },
            DatabaseError::OperationContract { operation, reason } => Self::Backend {
                operation,
                source: Box::new(DatabaseError::OperationContract {
                    operation: "persistence".to_owned(),
                    reason,
                }),
            },
            DatabaseError::MigrationFailed { detail } => Self::Migration { detail },
        }
    }

    /// Translate a neutral SQL failure into the persistence taxonomy.
    pub fn from_sql_error(operation: String, error: sql::Error) -> Self {
        match error {
            sql::Error::Closed => Self::Closed,
            sql::Error::ReadOnly => Self::ReadOnly,
            sql::Error::Busy { detail, .. } | sql::Error::Serialization { detail, .. } => {
                Self::Busy {
                    operation,
                    busy_timeout_ms: 0,
                    detail,
                }
            }
            sql::Error::Unavailable { detail } => Self::Unavailable { operation, detail },
            sql::Error::Constraint {
                detail,
                conflict: true,
                ..
            } => Self::Conflict { operation, detail },
            sql::Error::Constraint {
                detail,
                conflict: false,
                ..
            } => Self::Constraint { operation, detail },
            other => Self::Backend {
                operation,
                source: Box::new(other),
            },
        }
    }

    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound { .. })
    }

    pub const fn is_conflict(&self) -> bool {
        matches!(self, Self::Conflict { .. })
    }

    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Busy { .. })
    }
}

#[derive(Debug, Error)]
#[error("commit failed: {source}{}", rollback_suffix(.rollback_error))]
struct CommitFailure {
    #[source]
    source: SqliteError,
    rollback_error: Option<SqliteError>,
}

fn rollback_suffix(rollback_error: &Option<SqliteError>) -> String {
    rollback_error
        .as_ref()
        .map(|error| format!("; rollback also failed: {error}"))
        .unwrap_or_default()
}

fn classify_sqlite(operation: String, error: SqliteError) -> PersistenceError {
    match error {
        SqliteError::SqliteFailure(detail, message) => {
            let text = message.unwrap_or_else(|| detail.to_string());
            match detail.code {
                ffi::ErrorCode::DatabaseBusy | ffi::ErrorCode::DatabaseLocked => {
                    PersistenceError::Busy {
                        operation,
                        busy_timeout_ms: 0,
                        detail: text,
                    }
                }
                ffi::ErrorCode::ReadOnly => PersistenceError::ReadOnly,
                ffi::ErrorCode::ConstraintViolation => {
                    if matches!(
                        detail.extended_code,
                        ffi::SQLITE_CONSTRAINT_UNIQUE | ffi::SQLITE_CONSTRAINT_PRIMARYKEY
                    ) {
                        PersistenceError::Conflict {
                            operation,
                            detail: text,
                        }
                    } else {
                        PersistenceError::Constraint {
                            operation,
                            detail: text,
                        }
                    }
                }
                _ => PersistenceError::Backend {
                    operation,
                    source: Box::new(SqliteError::SqliteFailure(detail, Some(text))),
                },
            }
        }
        other => PersistenceError::Backend {
            operation,
            source: Box::new(other),
        },
    }
}

#[cfg(test)]
mod tests {
    use tokio_rusqlite::rusqlite::ffi;

    use super::*;
    use crate::db::DatabaseError;

    fn sqlite_failure(code: ffi::ErrorCode, extended_code: i32, message: &str) -> SqliteError {
        SqliteError::SqliteFailure(
            ffi::Error {
                code,
                extended_code,
            },
            Some(message.to_owned()),
        )
    }

    #[test]
    fn neutral_error_mapping_preserves_closed_read_only_busy_and_migration_categories() {
        assert!(matches!(
            PersistenceError::from_database_error(DatabaseError::Closed),
            PersistenceError::Closed
        ));
        assert!(matches!(
            PersistenceError::from_database_error(DatabaseError::ReadOnly),
            PersistenceError::ReadOnly
        ));
        assert!(
            PersistenceError::from_database_error(DatabaseError::Busy {
                operation: "read".to_owned(),
                busy_timeout_ms: 25,
                source: Box::new(sqlite_failure(
                    ffi::ErrorCode::DatabaseBusy,
                    ffi::SQLITE_BUSY,
                    "busy",
                )),
            })
            .is_busy()
        );
        assert!(matches!(
            PersistenceError::from_database_error(DatabaseError::MigrationChecksumMismatch {
                name: "001_x.sql".to_owned(),
                expected: "a".to_owned(),
                actual: "b".to_owned(),
            }),
            PersistenceError::Migration { .. }
        ));
        assert!(matches!(
            PersistenceError::from_database_error(DatabaseError::WorkerClosed),
            PersistenceError::Unavailable { .. }
        ));
    }

    #[test]
    fn neutral_error_mapping_distinguishes_conflict_and_constraint() {
        let unique = PersistenceError::from_database_error(DatabaseError::Sqlite {
            operation: "insert".to_owned(),
            source: Box::new(sqlite_failure(
                ffi::ErrorCode::ConstraintViolation,
                ffi::SQLITE_CONSTRAINT_UNIQUE,
                "unique",
            )),
        });
        assert!(unique.is_conflict());

        let check = PersistenceError::from_database_error(DatabaseError::Transaction {
            source: Box::new(sqlite_failure(
                ffi::ErrorCode::ConstraintViolation,
                ffi::SQLITE_CONSTRAINT_CHECK,
                "check",
            )),
        });
        assert!(matches!(check, PersistenceError::Constraint { .. }));

        let foreign_key = PersistenceError::from_database_error(DatabaseError::Sqlite {
            operation: "insert".to_owned(),
            source: Box::new(sqlite_failure(
                ffi::ErrorCode::ConstraintViolation,
                ffi::SQLITE_CONSTRAINT_FOREIGNKEY,
                "foreign key",
            )),
        });
        assert!(matches!(foreign_key, PersistenceError::Constraint { .. }));
    }
}
