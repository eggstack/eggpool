//! Bounded shared visibility for durable health and quota state.
//!
//! The router serves every admission from node-local state. In multi-instance
//! mode another node can commit a backoff, quarantine, or usage change, so the
//! router checks the shared revision before admission and refreshes the
//! durable projection within a fixed bound. Revision checks run at most once
//! per five seconds, and every namespace is fully refreshed at least once per
//! thirty seconds so a missed revision cannot leave this node stale forever.
//! A refresh failure is fail-closed: the admission path returns the existing
//! coordination-unavailable response instead of routing on stale state.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use thiserror::Error;
use tokio::sync::Mutex as AsyncMutex;

use crate::coordination::SharedCoordination;
use crate::health::{HealthManager, ModelQuarantine};
use crate::quota::QuotaEstimator;

use super::router::DurableHealth;

/// Minimum interval between shared revision checks.
const REVISION_CHECK_INTERVAL: Duration = Duration::from_secs(5);
/// Maximum interval between full durable refreshes.
const FULL_REFRESH_INTERVAL: Duration = Duration::from_secs(30);

/// A shared visibility refresh failed closed.
///
/// The variants carry no database, SQL, or payload detail: the caller maps
/// the failure to the existing storage-unavailable response and the detail is
/// logged through the typed error category only.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedVisibilityError {
    #[error("shared visibility revision read failed")]
    Coordination,
    #[error("shared health state refresh failed")]
    Health,
    #[error("shared quota state refresh failed")]
    Quota,
}

#[derive(Debug)]
struct VisibilityState {
    health_revision: Option<i64>,
    quota_revision: Option<i64>,
    last_check: Option<Instant>,
    last_full_refresh: Option<Instant>,
}

/// One generation's bounded view of shared health and quota state.
#[derive(Clone)]
pub(crate) struct SharedVisibility {
    coordination: Arc<SharedCoordination>,
    account_ids: BTreeMap<String, i64>,
    account_names: BTreeMap<i64, String>,
    refresh: Arc<AsyncMutex<()>>,
    state: Arc<Mutex<VisibilityState>>,
}

impl std::fmt::Debug for SharedVisibility {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SharedVisibility")
            .field("account_count", &self.account_ids.len())
            .finish()
    }
}

impl SharedVisibility {
    pub(crate) fn new(
        coordination: Arc<SharedCoordination>,
        account_ids: BTreeMap<String, i64>,
        account_names: BTreeMap<i64, String>,
    ) -> Self {
        Self {
            coordination,
            account_ids,
            account_names,
            refresh: Arc::new(AsyncMutex::new(())),
            state: Arc::new(Mutex::new(VisibilityState {
                health_revision: None,
                quota_revision: None,
                last_check: None,
                last_full_refresh: None,
            })),
        }
    }

    /// Refresh the shared projection before one admission.
    ///
    /// Concurrent admissions share one refresh. The revision read is skipped
    /// while the last successful check is younger than five seconds; a
    /// namespace whose revision moved is refreshed immediately; and both
    /// namespaces are refreshed once the full interval has elapsed even if a
    /// revision could not be compared.
    pub(crate) async fn refresh(
        &self,
        health: Option<&HealthManager>,
        quarantine: Option<&ModelQuarantine>,
        estimator: &QuotaEstimator,
        durable: Option<&DurableHealth>,
    ) -> Result<(), SharedVisibilityError> {
        let _guard = self.refresh.lock().await;
        let now = Instant::now();
        let (check_due, full_due) = {
            let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            let check_due = state
                .last_check
                .is_none_or(|last| now.duration_since(last) >= REVISION_CHECK_INTERVAL);
            let full_due = state
                .last_full_refresh
                .is_none_or(|last| now.duration_since(last) >= FULL_REFRESH_INTERVAL);
            (check_due, full_due)
        };
        if !check_due && !full_due {
            return Ok(());
        }
        let health_revision = self
            .coordination
            .visibility_revision("health")
            .await
            .map_err(|_| SharedVisibilityError::Coordination)?;
        let quota_revision = self
            .coordination
            .visibility_revision("quota")
            .await
            .map_err(|_| SharedVisibilityError::Coordination)?;
        let (health_changed, quota_changed) = {
            let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            (
                state.health_revision != Some(health_revision),
                state.quota_revision != Some(quota_revision),
            )
        };
        let refresh_health = full_due || health_changed;
        let refresh_quota = full_due || quota_changed;
        let wall_now = crate::routing::epoch_seconds() as f64;
        if refresh_health
            && let (Some(durable), Some(health), Some(quarantine)) = (durable, health, quarantine)
        {
            durable
                .sync_health(health, quarantine, &self.account_names, wall_now)
                .await
                .map_err(|_| SharedVisibilityError::Health)?;
        }
        if refresh_quota {
            let snapshots = self
                .coordination
                .usage_windows_now()
                .await
                .map_err(|_| SharedVisibilityError::Quota)?;
            estimator.hydrate_usage_windows(&snapshots, &self.account_ids, wall_now);
        }
        // Only a completely successful refresh marks the revisions
        // observed. A failed refresh leaves the cached revisions and check
        // time untouched, so the next admission retries instead of skipping
        // a check that never committed.
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.health_revision = Some(health_revision);
        state.quota_revision = Some(quota_revision);
        state.last_check = Some(now);
        if refresh_health && refresh_quota {
            state.last_full_refresh = Some(now);
        }
        Ok(())
    }
}
