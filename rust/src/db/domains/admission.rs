//! Fused credential and admission-fact read.
//!
//! The authentication read and the owner-held admission facts share one gate
//! acquisition and one `CredentialAdmission` read classification. Cache
//! lookups stay in memory; the revision probes and funding statement remain
//! the owners' statements.
use crate::db::sql;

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
    AdmissionFactsRead,
}

impl AdmissionOperation {
    pub const ALL: &'static [Self] = &[Self::CredentialRead, Self::AdmissionFactsRead];
}

/// The declared atomic contract for the fused credential admission read.
pub const fn admission_operation_spec(operation: AdmissionOperation) -> OperationSpec {
    match operation {
        AdmissionOperation::CredentialRead => OperationSpec {
            name: "admission.credential_read",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        AdmissionOperation::AdmissionFactsRead => OperationSpec {
            name: "admission.facts_read",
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

/// Compose owner-held admission reads on an already-classified connection.
pub(crate) fn read_with_connection(
    connection: &mut sql::Connection<'_>,
    model_policy_service: &ModelPolicyService,
    routing_policy_service: Option<&RoutingPolicyService>,
    user_id: &str,
    accounting: bool,
) -> Result<AdmissionFacts, sql::Error> {
    let model_revision = crate::db::domains::model_policy::read_revision(connection)?;
    let routing_revision = if routing_policy_service.is_some() {
        Some(crate::db::domains::routing_policy::read_revision_with(
            connection,
        )?)
    } else {
        None
    };
    let predicted_source = if accounting {
        let facts =
            crate::db::domains::funding_source::read_funding_facts_with(connection, user_id)?;
        Some(crate::billing::funding_source::decide_funding_source(
            &facts,
        ))
    } else {
        None
    };
    Ok(crate::request::admission_facts::from_raw_facts(
        model_policy_service,
        routing_policy_service,
        user_id,
        model_revision,
        routing_revision,
        predicted_source,
    ))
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
    limiter: Option<AdmissionFairnessLimiter>,
    accounting: bool,
    may_verify_credential: F,
) -> Result<CredentialAdmissionRead, DatabaseError>
where
    F: Fn(&str) -> bool + Send + 'static,
{
    database
        .sql_call_with_read_kind(ReadKind::CredentialAdmission, move |connection| {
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
                let certified = limiter.as_ref().is_none_or(|limiter| {
                    limiter
                        .certify_global_refusal(fairness_policy, Instant::now())
                        .is_none()
                });
                if certified {
                    match read_with_connection(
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

#[cfg(test)]
mod tests {
    use crate::db::{Database, DatabaseConfig, MigrationRunner};
    use crate::model_policy::ModelPolicyService;
    use crate::request::admission_facts::{AdmissionFactsError, read};

    async fn migrated_database() -> (tempfile::TempDir, Database) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = Database::open(DatabaseConfig {
            path: directory
                .path()
                .join("admission-facts.sqlite3")
                .to_string_lossy()
                .into_owned(),
            ..DatabaseConfig::default()
        })
        .await
        .expect("database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("schema migrates");
        database
            .call(|connection| {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                     VALUES ('member-1', 'member-1', 'member-1', 'member', 'test-hash')",
                    [],
                )?;
                connection.execute(
                    "UPDATE user_access_state SET state = 'managed', updated_at = CURRENT_TIMESTAMP \
                     WHERE singleton = 1",
                    [],
                )?;
                Ok(())
            })
            .await
            .expect("the member fixture inserts");
        (directory, database)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn one_acquisition_reads_every_requested_fact() {
        let (_directory, database) = migrated_database().await;
        let service = ModelPolicyService::new(database.clone());
        let before = database.read_counts();
        let facts = read(&service, None, "member-1", true)
            .await
            .expect("the admission facts are read");
        let after = database.read_counts();
        assert_eq!(
            after.admission_reads - before.admission_reads,
            1,
            "one fused acquisition carries every fact"
        );
        assert!(
            facts.model_policy.is_none(),
            "an uncached member policy is left to the owner that rebuilds it"
        );
        assert!(
            facts.predicted_source.is_some(),
            "the funding facts are read when accounting is on"
        );
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn accounting_off_reads_no_funding_fact() {
        let (_directory, database) = migrated_database().await;
        let service = ModelPolicyService::new(database.clone());
        let before = database.read_counts();
        let facts = read(&service, None, "member-1", false)
            .await
            .expect("the admission facts are read");
        let after = database.read_counts();
        assert_eq!(after.admission_reads - before.admission_reads, 1);
        assert!(
            facts.predicted_source.is_none(),
            "no funding fact is read when accounting is off"
        );
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_unreadable_funding_fact_fails_the_read_closed() {
        let (_directory, database) = migrated_database().await;
        let service = ModelPolicyService::new(database.clone());
        database
            .call(|connection| {
                connection.execute("DROP TABLE billing_account_settings", [])?;
                Ok(())
            })
            .await
            .expect("the funding table drops");
        let error = match read(&service, None, "member-1", true).await {
            Ok(_) => panic!("an unreadable funding fact refuses the read"),
            Err(error) => error,
        };
        assert!(matches!(error, AdmissionFactsError::Database));
        let _ = database.close().await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_unreadable_store_fails_the_read_closed() {
        let (_directory, database) = migrated_database().await;
        let service = ModelPolicyService::new(database.clone());
        database.close().await.expect("database closes");
        let error = match read(&service, None, "member-1", true).await {
            Ok(_) => panic!("a closed store refuses the read"),
            Err(error) => error,
        };
        assert!(matches!(error, AdmissionFactsError::Database));
    }
}
