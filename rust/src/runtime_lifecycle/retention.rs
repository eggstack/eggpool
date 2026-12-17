//! The process-owned retention projection.
//!
//! The retention tick writes the projection; the runtime diagnostics snapshot
//! reads it. The store is process-owned, so it survives a generation swap and
//! a restart recomputes it on the next tick.

use std::sync::Mutex;

use super::diagnostics::RetentionStatus;

/// The last retention tick's bounded projection.
#[derive(Debug, Default)]
pub struct RetentionStatusStore {
    status: Mutex<Option<RetentionStatus>>,
}

impl RetentionStatusStore {
    /// Record the last tick's projection.
    pub fn record(&self, status: RetentionStatus) {
        let mut slot = self
            .status
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *slot = Some(status);
    }

    /// The last recorded projection, if a tick has run.
    pub fn status(&self) -> Option<RetentionStatus> {
        self.status
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
}
