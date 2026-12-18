//! Instance-global budget ceilings intersected with per-user rules.
//!
//! Exactly one instance-wide scope: a rule with `model_id = None` caps all
//! models, a rule with `model_id = Some` caps that exact model. There is no
//! organization/tenant identifier and no second database writer: checks and
//! holds run in the same publication SQLite transaction as the user budget,
//! and settlement folds the same per-attempt usage rows. Instance tables
//! carry no user reference, so global counters survive user disable/delete
//! and cover unattributed (legacy-key) requests as well. Absent instance
//! rules, publication takes no instance hold and writes no instance rows, so
//! a single-admin workload is unchanged except measured gate overhead.
//!
//! Hard/estimated semantics, worst-case holds, and the operator-tariff trust
//! boundary are shared with `user_budget`; this module adds the global scope
//! and its intersection.

use thiserror::Error;

use crate::{
    db::{Database, DatabaseError},
    user_budget::{BudgetEnforcement, BudgetHold, BudgetWindow},
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InstanceBudgetRule {
    pub id: i64,
    pub model_id: Option<String>,
    pub window: BudgetWindow,
    pub max_requests: Option<i64>,
    pub max_tokens: Option<i64>,
    pub max_microdollars: Option<i64>,
    pub max_concurrent: Option<i64>,
    pub enforcement: BudgetEnforcement,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InstanceBudgetUsage {
    pub model_id: String,
    pub window: BudgetWindow,
    pub window_start: String,
    pub request_count: i64,
    pub token_count: i64,
    pub cost_microdollars: i64,
    pub provider_reported_microdollars: i64,
    pub local_estimated_microdollars: i64,
    pub reservation_fallback_microdollars: i64,
    pub unknown_token_requests: i64,
    pub unknown_cost_requests: i64,
}

#[derive(Debug, Error)]
pub enum InstanceBudgetError {
    #[error("invalid instance budget rule")]
    InvalidRule,
    #[error("an active administrator is required")]
    ActorNotAdmin,
    #[error("instance budget database operation failed: {0}")]
    Database(#[from] DatabaseError),
}

#[derive(Debug, Clone)]
pub struct InstanceBudgetService {
    pub(crate) database: Database,
    pub(crate) browser_admin_session: Option<crate::web_session::SessionFence>,
}

#[derive(Debug, Clone)]
pub(crate) struct InstancePermit {
    pub policy_version: i64,
    pub day_start: String,
    pub month_start: String,
    /// Anchored period starts claimed by this admission; see
    /// [`crate::user_budget::BudgetPermit`].
    pub five_hour_start: Option<String>,
    pub week_start: Option<String>,
}

impl InstancePermit {
    pub(crate) fn window_start(&self, window: BudgetWindow) -> Option<&str> {
        match window {
            BudgetWindow::Day => Some(&self.day_start),
            BudgetWindow::Month => Some(&self.month_start),
            BudgetWindow::FiveHour => self.five_hour_start.as_deref(),
            BudgetWindow::Week => self.week_start.as_deref(),
        }
    }
}

pub(crate) struct InstanceReservationSpec<'a> {
    pub request_id: i64,
    pub model_id: &'a str,
    pub tokens: i64,
    pub microdollars: i64,
    pub ttl_seconds: i64,
    pub hold: BudgetHold,
}
