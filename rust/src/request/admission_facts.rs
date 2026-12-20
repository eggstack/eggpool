//! The one fused admission read.
//!
//! A managed inference request needs three facts before it is admitted: the
//! member policy, the routing policy, and the funding source the request
//! will most likely draw on. Each fact's owner keeps its own statement; this
//! module applies the owner-held cached projections to raw facts read by the persistence boundary.
//!
//! Nothing here is cached across requests. The revision probes stay, because
//! an operator command can commit a revision while the instance is serving,
//! and a probe is what observes it.

use std::sync::Arc;

use crate::db::ReadKind;
use crate::model_policy::{ModelPolicyService, ModelPolicySnapshot, RateFundingSource};
use crate::routing_policy::{RoutingPolicyService, RoutingPolicySnapshot};

/// The admission facts one request reads before it is admitted.
#[derive(Clone)]
pub(crate) struct AdmissionFacts {
    /// The member policy snapshot, when the cached one carries the revision
    /// this read probed.
    pub(crate) model_policy: Option<Arc<ModelPolicySnapshot>>,
    /// The routing policy snapshot, when the cached one carries the revision
    /// this read probed.
    pub(crate) routing_policy: Option<Arc<RoutingPolicySnapshot>>,
    /// The funding source the request will most likely draw on.
    pub(crate) predicted_source: Option<RateFundingSource>,
}

/// Why a fused admission read could not be completed.
#[derive(Debug)]
pub(crate) enum AdmissionFactsError {
    /// The store refused the read. No fact was read, so the request fails
    /// closed through its consumer's own mapping.
    Database,
}

/// Apply raw persisted revisions and the funding prediction to the in-memory policy caches.
pub(crate) fn from_raw_facts(
    model_policy_service: &ModelPolicyService,
    routing_policy_service: Option<&RoutingPolicyService>,
    user_id: &str,
    model_revision: i64,
    routing_revision: Option<i64>,
    predicted_source: Option<RateFundingSource>,
) -> AdmissionFacts {
    AdmissionFacts {
        model_policy: model_policy_service.cached_snapshot(user_id, model_revision),
        routing_policy: match (routing_policy_service, routing_revision) {
            (Some(service), Some(revision)) => service.cached_snapshot(revision),
            _ => None,
        },
        predicted_source,
    }
}

/// Read the admission facts in one gate acquisition.
///
/// The member policy's revision is read before the routing policy's, so a
/// store that cannot be read is reported against the member policy exactly
/// as it is today, and the routing policy is never resolved against a store
/// that already failed.
///
/// A cached snapshot that does not carry the probed revision is left to the
/// owner's own path, which rebuilds it. That path is rare and costs an extra
/// acquisition; it is never on the steady-state path.
pub(crate) async fn read(
    model_policy_service: &ModelPolicyService,
    routing_policy_service: Option<&RoutingPolicyService>,
    user_id: &str,
    accounting: bool,
) -> Result<AdmissionFacts, AdmissionFactsError> {
    let database = model_policy_service.database().clone();
    let model_policy_service = model_policy_service.clone();
    let routing_policy_service = routing_policy_service.cloned();
    let user_id = user_id.to_owned();
    database
        .sql_call_with_read_kind(ReadKind::Admission, move |connection| {
            crate::db::domains::admission::read_with_connection(
                connection,
                &model_policy_service,
                routing_policy_service.as_ref(),
                &user_id,
                accounting,
            )
        })
        .await
        .map_err(|_| AdmissionFactsError::Database)
}
