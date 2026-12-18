use std::future::Future;
use std::pin::Pin;

use crate::db::{Account, AccountConfig};

use super::{BackendKind, PersistenceCapabilities, PersistenceError, UtcTimestamp};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The locking/constraint requirement of a typed command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockingRequirement {
    /// A single statement or transaction relies on the backend's write
    /// serialization; no row remains to lock after the command returns.
    SerializedTransaction,
    /// The backend must lock the affected rows for the command's duration.
    RowLock,
    /// The backend must enforce a unique constraint or compare-and-swap version
    /// atomically inside the same command.
    UniqueConstraint,
    /// The backend must serialize commands through an optimistic version check.
    OptimisticVersion,
}

/// How an operation is executed atomically by any backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyRequirement {
    /// A single consistent read statement or snapshot.
    SnapshotRead,
    /// One atomic command. A check-then-mutate operation must be declared here
    /// with its lock or constraint requirement; separate calls are forbidden.
    AtomicCommand {
        locking: LockingRequirement,
        constraints: &'static [&'static str],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    Read,
    Write,
    Command,
}

/// Declared execution semantics for one typed operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationSpec {
    pub name: &'static str,
    pub kind: OperationKind,
    pub concurrency: ConcurrencyRequirement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountOperation {
    GetByName,
    ListEnabled,
    ListAll,
    SyncFromConfig,
}

impl AccountOperation {
    pub const ALL: &'static [Self] = &[
        Self::GetByName,
        Self::ListEnabled,
        Self::ListAll,
        Self::SyncFromConfig,
    ];
}

/// Typed account persistence operations.
pub trait AccountOperations: Send + Sync {
    fn spec(&self, operation: AccountOperation) -> OperationSpec {
        account_operation_spec(operation)
    }

    fn get_by_name<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Account>, PersistenceError>>;

    fn list_enabled<'a>(&'a self) -> BoxFuture<'a, Result<Vec<Account>, PersistenceError>>;

    fn list_all<'a>(&'a self) -> BoxFuture<'a, Result<Vec<Account>, PersistenceError>>;

    fn sync_from_config<'a>(
        &'a self,
        accounts: Vec<AccountConfig>,
    ) -> BoxFuture<'a, Result<Vec<(String, i64)>, PersistenceError>>;
}

pub const fn account_operation_spec(operation: AccountOperation) -> OperationSpec {
    match operation {
        AccountOperation::GetByName => OperationSpec {
            name: "accounts.get_by_name",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AccountOperation::ListEnabled => OperationSpec {
            name: "accounts.list_enabled",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AccountOperation::ListAll => OperationSpec {
            name: "accounts.list_all",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AccountOperation::SyncFromConfig => OperationSpec {
            name: "accounts.sync_from_config",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &["accounts.name unique", "account update/disable atomicity"],
            },
        },
    }
}

/// The typed storage entry point used by domain ports.
pub trait Persistence: Send + Sync {
    fn backend(&self) -> BackendKind;

    fn capabilities(&self) -> PersistenceCapabilities;

    fn account_operations(&self) -> &dyn AccountOperations;

    /// Read the backend's database clock. Shared coordination and time-window
    /// operations use this clock; node-local timestamps use `Clock`.
    fn database_now(&self) -> BoxFuture<'_, Result<UtcTimestamp, PersistenceError>>;
}
