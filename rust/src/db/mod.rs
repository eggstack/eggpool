//! SQLite persistence boundary for the native EggPool runtime.
//!
//! The Rust-owned asset tree contains the exact migration chain and SHA-256
//! manifest so the runtime cannot silently grow a second schema source.

mod connection;
pub mod contract;
pub mod domains;
pub(crate) mod hot_statements;
pub mod migrations;
pub mod operation_catalog;
#[cfg(feature = "postgres")]
mod postgres;
#[cfg(feature = "postgres")]
#[allow(unused_imports)] // Exported for the M016 check-config consumer.
pub(crate) use postgres::{PostgresUrlError, validate_postgres_url};
#[cfg(feature = "qualification-db-diagnostics")]
mod qualification;
pub mod routing_policy;
pub mod schema_manifest;
pub mod sql;
mod types;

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
pub(crate) use connection::with_leader_fence;
pub use contract::{
    AccountOperation, AccountOperations, BackendKind, Clock, ConcurrencyRequirement, FixedClock,
    LockingRequirement, OperationKind, OperationSpec, Persistence, PersistenceCapabilities,
    PersistenceCapability, PersistenceError, SqlitePersistence, SystemClock, TimeError,
    UtcTimestamp, UtcWindow,
};
pub use domains::accounts::AccountRepository;
pub use domains::catalog::CatalogRepository;
pub use domains::dashboard::DashboardRepository;
pub use domains::models::ModelRepository;
pub use domains::ping::PingRepository;
pub use domains::request::{Request, RequestRepository};
pub use domains::usage::{UsageRollupRepository, UsageWindowRepository, UsageWindowSnapshot};
pub use migrations::{Migration, MigrationRunner, MigrationState};
pub use schema_manifest::{
    BackendScope, CheckManifest, ColumnManifest, ForeignKeyManifest, IndexManifest, LogicalType,
    SchemaManifest, SchemaManifestError, SchemaManifestReport, TableManifest, TriggerAssignment,
    TriggerEffect, TriggerManifest, UniqueConstraintManifest, validate_live_schema,
};
pub use types::{
    Account, AccountConfig, AccountModelSupport, CatalogModel, CatalogModelWrite,
    CatalogPersistenceBatch, CatalogPingWrite, CatalogRefreshState, CatalogRefreshWrite,
    DashboardAccountRow, DashboardCacheSummary, DashboardData, DashboardEventRow, DashboardIpRow,
    DashboardLatencyPercentileRow, DashboardModelRow, DashboardOperationalEventRow,
    DashboardOperationalSummaryRow, DashboardRequestRow, DashboardRetryRow, DashboardRoutingRow,
    DashboardRoutingSelectionRow, DashboardSummary, DashboardTimeseriesRow,
    DashboardTokenActivityRow, Model, Ping, ProviderModelMetadata, ProviderModelWrite,
    UsageSummary,
};

pub use crate::health::{
    AccountBackoffRecord, AccountBackoffRepository, AccountBackoffRepositoryError,
    ModelQuarantineRecord, ModelQuarantineRepository, ModelQuarantineRepositoryError,
};
