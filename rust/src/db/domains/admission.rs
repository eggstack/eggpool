//! Fused credential and admission-fact read.
//!
//! The authentication read and the owner-held admission facts share one gate
//! acquisition and one `CredentialAdmission` read classification. Cache
//! lookups stay in memory; the revision probes and funding statement remain
//! the owners' statements.

use std::time::Instant;

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::{Database, DatabaseError, ReadKind};
use crate::identity::{AuthenticatedPrincipal, RequiredAgentScope};
use crate::model_policy::ModelPolicyService;
use crate::request::admission_facts::AdmissionFacts;
use crate::request::admission_fairness::{AdmissionFairnessLimiter, AdmissionFairnessPolicy};
use crate::routing_policy::RoutingPolicyService;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionOperation {
    CredentialRead,
}

impl AdmissionOperation {
    pub const ALL: &'static [Self] = &[Self::CredentialRead];
}

/// The declared atomic contract for the fused credential admission read.
pub const fn admission_operation_spec(operation: AdmissionOperation) -> OperationSpec {
    match operation {
        AdmissionOperation::CredentialRead => OperationSpec {
            name: "admission.credential_read",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

pub(crate) struct CredentialAdmissionRead {
    pub(crate) access_state: String,
    pub(crate) principal: Option<AuthenticatedPrincipal>,
    pub(crate) admission_facts: Option<AdmissionFacts>,
    pub(crate) admission_read_failed: bool,
}

/// Read the credential state and, when the request is admissible, the
/// owner-held admission facts in one `CredentialAdmission` acquisition.
///
/// The identity read classifies authentication refusal before admission
/// facts; an admission fact failure is returned as a flag so the caller keeps
/// its existing policy-snapshot error response rather than an auth failure.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn credential_admission<F>(
    database: &Database,
    token: Option<String>,
    required_scope: Option<RequiredAgentScope>,
    model_policy_service: Option<ModelPolicyService>,
    routing_policy_service: Option<RoutingPolicyService>,
    fairness_policy: AdmissionFairnessPolicy,
    limiter: AdmissionFairnessLimiter,
    accounting: bool,
    may_verify_credential: F,
) -> Result<CredentialAdmissionRead, DatabaseError>
where
    F: Fn(&str) -> bool + Send + 'static,
{
    database
        .call_with_read_kind(ReadKind::CredentialAdmission, move |connection| {
            let (access_state, principal) =
                crate::db::domains::identity::access_state_and_principal_with(
                    connection,
                    token.as_deref(),
                    may_verify_credential,
                )?;
            let may_admit = principal.as_ref().is_some_and(|principal| {
                principal.user_id.is_some()
                    && required_scope.is_none_or(|scope| principal.has_scope(scope))
            });
            let mut admission_facts = None;
            let mut admission_read_failed = false;
            if may_admit && let Some(service) = model_policy_service.as_ref() {
                let certified = limiter.certify_global_refusal(fairness_policy, Instant::now());
                if certified.is_none() {
                    match crate::request::admission_facts::read_with_connection(
                        connection,
                        service,
                        routing_policy_service.as_ref(),
                        principal
                            .as_ref()
                            .and_then(|principal| principal.user_id.as_deref())
                            .unwrap_or_default(),
                        accounting,
                    ) {
                        Ok(facts) => admission_facts = Some(facts),
                        Err(_) => admission_read_failed = true,
                    }
                }
            }
            Ok(CredentialAdmissionRead {
                access_state,
                principal,
                admission_facts,
                admission_read_failed,
            })
        })
        .await
}
