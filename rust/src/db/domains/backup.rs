//! SQLite snapshot inspection used by backup and restore validation.

use std::path::Path;

use tokio_rusqlite::rusqlite::{self, Connection};

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupOperation {
    InspectStagedDatabase,
}

impl BackupOperation {
    pub const ALL: &'static [Self] = &[Self::InspectStagedDatabase];
}

pub const fn backup_operation_spec(operation: BackupOperation) -> OperationSpec {
    match operation {
        BackupOperation::InspectStagedDatabase => OperationSpec {
            name: "backup.inspect_staged_database",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

#[derive(Debug)]
pub enum StagedDatabaseInspectionError {
    Open(rusqlite::Error),
    IntegrityCheck(rusqlite::Error),
    MigrationLedgerCheck(rusqlite::Error),
    MigrationLedgerRead(rusqlite::Error),
}

#[derive(Debug)]
pub struct StagedDatabaseInspection {
    pub integrity_status: String,
    pub has_migration_ledger: bool,
    pub applied_migrations: Vec<(i64, String)>,
}

/// Inspect SQLite facts only; migration compatibility policy remains in backup.
pub fn inspect_staged_database(
    path: &Path,
) -> Result<StagedDatabaseInspection, StagedDatabaseInspectionError> {
    let connection = Connection::open(path).map_err(StagedDatabaseInspectionError::Open)?;
    let integrity_status = connection
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(StagedDatabaseInspectionError::IntegrityCheck)?;
    let has_migration_ledger = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_migrations')",
            [],
            |row| row.get(0),
        )
        .map_err(StagedDatabaseInspectionError::MigrationLedgerCheck)?;
    let applied_migrations = if has_migration_ledger {
        let mut statement = connection
            .prepare("SELECT version, name FROM _migrations ORDER BY version")
            .map_err(StagedDatabaseInspectionError::MigrationLedgerRead)?;
        statement
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(StagedDatabaseInspectionError::MigrationLedgerRead)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(StagedDatabaseInspectionError::MigrationLedgerRead)?
    } else {
        Vec::new()
    };
    Ok(StagedDatabaseInspection {
        integrity_status,
        has_migration_ledger,
        applied_migrations,
    })
}
