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

/// A backend capability a domain caller can require.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistenceCapability {
    /// SQLite-specific checkpoint, vacuum, and backup maintenance.
    SqliteMaintenance,
}

impl PersistenceCapability {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SqliteMaintenance => "sqlite maintenance",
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
    /// Refuse a backend-specific operation using a typed capability error.
    pub fn require(self, capability: PersistenceCapability) -> Result<(), super::PersistenceError> {
        let available = match capability {
            PersistenceCapability::SqliteMaintenance => self.sqlite_maintenance,
        };
        if available {
            Ok(())
        } else {
            Err(super::PersistenceError::UnsupportedCapability { capability })
        }
    }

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
