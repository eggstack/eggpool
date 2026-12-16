//! The one fused admission read.
//!
//! A managed inference request needs three facts before it is admitted: the
//! member policy, the routing policy, and the funding source the request
//! will most likely draw on. Each fact's owner keeps its own statement; this
//! module only composes the owners' connection-level reads inside one gate
//! acquisition, so it holds no SQL of its own.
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
        .call_with_read_kind(ReadKind::Admission, move |connection| {
            read_with_connection(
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

/// Read the owner-held admission statements on a connection acquired by a
/// wider request-path composer. This method opens no gate of its own.
pub(crate) fn read_with_connection(
    connection: &mut tokio_rusqlite::rusqlite::Connection,
    model_policy_service: &ModelPolicyService,
    routing_policy_service: Option<&RoutingPolicyService>,
    user_id: &str,
    accounting: bool,
) -> Result<AdmissionFacts, tokio_rusqlite::rusqlite::Error> {
    let model_revision = crate::model_policy::read_revision(connection)?;
    let routing_revision = if routing_policy_service.is_some() {
        Some(crate::db::routing_policy::read_revision(connection)?)
    } else {
        None
    };
    let predicted_source = if accounting {
        // A funding read that fails degrades to no prediction, the same way
        // the standalone read does.
        crate::billing::funding_source::read_funding_facts(connection, user_id)
            .ok()
            .map(|facts| crate::billing::funding_source::decide_funding_source(&facts))
    } else {
        None
    };
    Ok(AdmissionFacts {
        model_policy: model_policy_service.cached_snapshot(user_id, model_revision),
        routing_policy: match (routing_policy_service, routing_revision) {
            (Some(service), Some(revision)) => service.cached_snapshot(revision),
            _ => None,
        },
        predicted_source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Database, DatabaseConfig, MigrationRunner};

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
