/// The persistence backend selected for an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Sqlite,
    PostgreSql,
}

impl BackendKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::PostgreSql => "postgresql",
        }
    }
}

/// Backend capabilities visible to domain callers.
///
/// A capability says whether an operation is available, never how it is
/// implemented. SQLite maintenance (checkpoint, vacuum, backup) and shared
/// multi-instance coordination are deliberately separate: the former is local
/// to the SQLite adapter, while the latter requires a shared backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersistenceCapabilities {
    pub backend: BackendKind,
    pub sqlite_maintenance: bool,
    pub shared_coordination: bool,
    pub database_clock: bool,
}

impl PersistenceCapabilities {
    pub const fn sqlite() -> Self {
        Self {
            backend: BackendKind::Sqlite,
            sqlite_maintenance: true,
            shared_coordination: false,
            database_clock: true,
        }
    }

    pub const fn postgresql() -> Self {
        Self {
            backend: BackendKind::PostgreSql,
            sqlite_maintenance: false,
            shared_coordination: true,
            database_clock: true,
        }
    }
}
