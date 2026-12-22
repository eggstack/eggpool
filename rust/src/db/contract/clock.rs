use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::db::sql;

pub(crate) const DATABASE_UTC_NOW_SQL: &str = "SELECT unixepoch('now')";

/// Read one UTC instant from the current database connection.
pub fn database_utc_now(connection: &mut sql::Connection<'_>) -> Result<UtcTimestamp, sql::Error> {
    connection
        .query_row(DATABASE_UTC_NOW_SQL, sql::params![], |row| {
            row.get::<_, i64>(0)
        })
        .map(UtcTimestamp::from_unix_seconds)
}

/// An explicit UTC instant with microsecond precision.
///
/// Ordinary timestamps use explicit UTC semantics. Shared coordination windows
/// use the backend's database clock through `Persistence::database_now` rather
/// than a node-local wall clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcTimestamp {
    unix_micros: i64,
}

impl UtcTimestamp {
    pub const fn from_unix_micros(unix_micros: i64) -> Self {
        Self { unix_micros }
    }

    pub const fn from_unix_millis(unix_millis: i64) -> Self {
        Self {
            unix_micros: unix_millis.saturating_mul(1_000),
        }
    }

    pub const fn from_unix_seconds(unix_seconds: i64) -> Self {
        Self {
            unix_micros: unix_seconds.saturating_mul(1_000_000),
        }
    }

    pub const fn unix_micros(self) -> i64 {
        self.unix_micros
    }

    pub const fn unix_millis(self) -> i64 {
        self.unix_micros / 1_000
    }

    pub const fn unix_seconds(self) -> i64 {
        self.unix_micros / 1_000_000
    }

    pub fn now() -> Self {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(duration) => {
                let micros = i64::try_from(duration.as_micros()).unwrap_or(i64::MAX);
                Self::from_unix_micros(micros)
            }
            Err(error) => {
                let micros = i64::try_from(error.duration().as_micros()).unwrap_or(i64::MAX);
                Self::from_unix_micros(-micros)
            }
        }
    }
}

/// A source of ordinary UTC timestamps.
pub trait Clock: Send + Sync {
    fn now_utc(&self) -> UtcTimestamp;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> UtcTimestamp {
        UtcTimestamp::now()
    }
}

/// A deterministic clock for contract tests and explicit time windows.
#[derive(Debug)]
pub struct FixedClock {
    now: AtomicI64,
}

impl FixedClock {
    pub fn new(now: UtcTimestamp) -> Self {
        Self {
            now: AtomicI64::new(now.unix_micros()),
        }
    }

    pub fn set(&self, now: UtcTimestamp) {
        self.now.store(now.unix_micros(), Ordering::Release);
    }
}

impl Clock for FixedClock {
    fn now_utc(&self) -> UtcTimestamp {
        UtcTimestamp::from_unix_micros(self.now.load(Ordering::Acquire))
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TimeError {
    #[error("UTC window start must be before its end")]
    EmptyWindow,
}

/// A half-open UTC interval: `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtcWindow {
    start: UtcTimestamp,
    end: UtcTimestamp,
}

impl UtcWindow {
    pub fn new(start: UtcTimestamp, end: UtcTimestamp) -> Result<Self, TimeError> {
        if start >= end {
            return Err(TimeError::EmptyWindow);
        }
        Ok(Self { start, end })
    }

    pub const fn start(self) -> UtcTimestamp {
        self.start
    }

    pub const fn end(self) -> UtcTimestamp {
        self.end
    }

    /// Whether a timestamp lies in `[start, end)`.
    pub const fn contains(self, timestamp: UtcTimestamp) -> bool {
        timestamp.unix_micros() >= self.start.unix_micros()
            && timestamp.unix_micros() < self.end.unix_micros()
    }

    pub const fn is_empty(self) -> bool {
        self.start.unix_micros() >= self.end.unix_micros()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_window_is_half_open_and_rejects_empty_ranges() {
        let start = UtcTimestamp::from_unix_seconds(100);
        let end = UtcTimestamp::from_unix_seconds(200);
        let window = UtcWindow::new(start, end).expect("ordered window");
        assert!(window.contains(start));
        assert!(window.contains(UtcTimestamp::from_unix_micros(end.unix_micros() - 1)));
        assert!(!window.contains(end));
        assert!(!window.contains(UtcTimestamp::from_unix_micros(start.unix_micros() - 1)));
        assert_eq!(UtcWindow::new(start, start), Err(TimeError::EmptyWindow));
        assert_eq!(UtcWindow::new(end, start), Err(TimeError::EmptyWindow));
    }

    #[test]
    fn fixed_clock_advances_only_when_set() {
        let start = UtcTimestamp::from_unix_millis(1_700_000_000_000);
        let clock = FixedClock::new(start);
        assert_eq!(clock.now_utc(), start);
        clock.set(UtcTimestamp::from_unix_millis(1_700_000_001_000));
        assert_eq!(clock.now_utc().unix_millis(), 1_700_000_001_000);
    }
}
