//! SQLite persistence boundary for the native EggPool runtime.
//!
//! The Rust-owned asset tree contains the exact migration chain and SHA-256
//! manifest so the runtime cannot silently grow a second schema source.

mod connection;
pub mod contract;
pub mod domains;
pub(crate) mod hot_statements;
pub mod migrations;
#[cfg(feature = "qualification-db-diagnostics")]
mod qualification;
pub mod repositories;
pub mod routing_policy;
pub mod schema_manifest;

pub use connection::{
    Database, DatabaseConfig, DatabaseError, DatabaseReadCounts, DatabaseStats,
    DatabaseTransaction, ReadKind, RetentionCleanupPolicy, RetentionCleanupReport,
};
#[cfg(feature = "qualification-dedicated-checkpointer")]
pub use qualification::QualificationDedicatedCheckpointer;
#[cfg(feature = "qualification-db-diagnostics")]
pub use qualification::{
    QualificationCheckpointMaintenance, QualificationDbSnapshot, QualificationEffectivePragmas,
    QualificationTransactionRecord,
};

pub(crate) use connection::CheckpointMaintenancePolicy;
pub(crate) use connection::TransactionKind;
pub use contract::{
    AccountOperation, AccountOperations, BackendKind, Clock, ConcurrencyRequirement, FixedClock,
    LockingRequirement, OperationKind, OperationSpec, Persistence, PersistenceCapabilities,
    PersistenceError, SqlitePersistence, SystemClock, TimeError, UtcTimestamp, UtcWindow,
};
pub use domains::accounts::AccountRepository;
pub use domains::request::{Request, RequestRepository};
pub use migrations::{Migration, MigrationRunner, MigrationState};
pub use repositories::{
    Account, AccountConfig, AccountModelSupport, CatalogModel, CatalogModelWrite,
    CatalogPersistenceBatch, CatalogPingWrite, CatalogRefreshState, CatalogRefreshWrite,
    CatalogRepository, DashboardAccountRow, DashboardCacheSummary, DashboardData,
    DashboardEventRow, DashboardModelRow, DashboardRepository, DashboardRequestRow,
    DashboardRetryRow, DashboardRoutingRow, DashboardSummary, DashboardTimeseriesRow, Model,
    ModelRepository, Ping, PingRepository, ProviderModelMetadata, ProviderModelWrite,
    UsageRollupRepository, UsageSummary, UsageWindowRepository, UsageWindowSnapshot,
};
pub use schema_manifest::{
    BackendScope, CheckManifest, ColumnManifest, ForeignKeyManifest, IndexManifest, LogicalType,
    SchemaManifest, SchemaManifestError, SchemaManifestReport, TableManifest, TriggerAssignment,
    TriggerEffect, TriggerManifest, UniqueConstraintManifest, validate_live_schema,
};

pub use crate::health::{
    AccountBackoffRecord, AccountBackoffRepository, AccountBackoffRepositoryError,
    ModelQuarantineRecord, ModelQuarantineRepository, ModelQuarantineRepositoryError,
};
