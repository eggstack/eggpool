//! Backend-neutral persistence contract.
//!
//! Domain modules depend on the typed operations and neutral values in this
//! module, never on a driver connection, statement, or row type. SQLite's
//! existing single connection/gate/worker remains behind `SqlitePersistence`.

mod capabilities;
mod clock;
mod error;
mod operation;
mod sqlite;

pub use capabilities::{BackendKind, PersistenceCapabilities, PersistenceCapability};
pub use clock::{
    Clock, FixedClock, SystemClock, TimeError, UtcTimestamp, UtcWindow, database_utc_now,
};
pub use error::PersistenceError;
pub use operation::{
    AccountOperation, AccountOperations, BoxFuture, ConcurrencyRequirement, LockingRequirement,
    OperationKind, OperationSpec, Persistence, account_operation_spec,
};
pub use sqlite::{SqliteAccountOperations, SqlitePersistence};
