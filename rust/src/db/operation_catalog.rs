//! Central catalog for every typed persistence operation.
//!
//! The domain enums and their `*_operation_spec` functions remain the sole
//! metadata owners. This module only collects those declarations and provides
//! stable-name resolution for the checked transaction boundary.

use std::sync::OnceLock;

use crate::db::contract::{AccountOperation, OperationSpec, account_operation_spec};
use crate::db::domains::{
    admission::{AdmissionOperation, admission_operation_spec},
    backup::{BackupOperation, backup_operation_spec},
    billing_delivery::{BillingDeliveryOperation, billing_delivery_operation_spec},
    billing_diagnostic::{BillingDiagnosticOperation, billing_diagnostic_operation_spec},
    billing_ledger::{BillingLedgerOperation, billing_ledger_operation_spec},
    billing_payments::{BillingPaymentsOperation, billing_payments_operation_spec},
    billing_tariff::{BillingTariffOperation, billing_tariff_operation_spec},
    catalog::{CatalogOperation, catalog_operation_spec},
    commercial_plan::{CommercialPlanOperation, commercial_plan_operation_spec},
    coordination::{CoordinationOperation, coordination_operation_spec},
    coordinator_endpoints::{CoordinatorEndpointOperation, coordinator_endpoint_operation_spec},
    coordinator_finalization::{
        CoordinatorFinalizationOperation, coordinator_finalization_operation_spec,
    },
    coordinator_publication::{
        CoordinatorPublicationOperation, coordinator_publication_operation_spec,
    },
    coordinator_reconciliation::{
        CoordinatorReconciliationOperation, coordinator_reconciliation_operation_spec,
    },
    dashboard::{DashboardOperation, dashboard_operation_spec},
    funding_source::{FundingSourceOperation, funding_source_operation_spec},
    health::{HealthOperation, health_operation_spec},
    identity::{IdentityOperation, identity_operation_spec},
    instance_budget::{InstanceBudgetOperation, instance_budget_operation_spec},
    lifecycle::{LifecycleOperation, lifecycle_operation_spec},
    metrics::{MetricsOperation, metrics_operation_spec},
    model_info_facts::{ModelInfoFactsOperation, model_info_facts_operation_spec},
    model_policy::{ModelPolicyOperation, model_policy_operation_spec},
    models::{ModelOperation, model_operation_spec},
    operator::{OperatorOperation, operator_operation_spec},
    personal_upstream::{PersonalUpstreamOperation, personal_upstream_operation_spec},
    ping::{PingOperation, ping_operation_spec},
    public_offering::{PublicOfferingOperation, public_offering_operation_spec},
    public_read_models::{PublicReadModelOperation, public_read_model_operation_spec},
    public_site_content::{PublicSiteContentOperation, public_site_content_operation_spec},
    public_stats::{PublicStatsOperation, public_stats_operation_spec},
    registration::{RegistrationOperation, registration_operation_spec},
    reload::{ReloadOperation, reload_operation_spec},
    request::{RequestOperation, request_operation_spec},
    retention::{RetentionOperation, retention_operation_spec},
    routing_policy::{RoutingPolicyOperation, routing_policy_operation_spec},
    security_events::{SecurityEventOperation, security_event_operation_spec},
    session::{SessionOperation, session_operation_spec},
    usage::{UsageOperation, usage_operation_spec},
    user_budget::{UserBudgetOperation, user_budget_operation_spec},
};

static CATALOG: OnceLock<Vec<OperationSpec>> = OnceLock::new();

fn collect<T: Copy>(
    operations: &[T],
    spec: fn(T) -> OperationSpec,
    catalog: &mut Vec<OperationSpec>,
) {
    catalog.extend(operations.iter().copied().map(spec));
}

/// All domain-owned operation declarations, collected from each enum's `ALL`.
pub fn operation_catalog() -> &'static [OperationSpec] {
    CATALOG.get_or_init(|| {
        let mut catalog = Vec::new();
        collect(AccountOperation::ALL, account_operation_spec, &mut catalog);
        collect(
            AdmissionOperation::ALL,
            admission_operation_spec,
            &mut catalog,
        );
        collect(BackupOperation::ALL, backup_operation_spec, &mut catalog);
        collect(
            BillingDeliveryOperation::ALL,
            billing_delivery_operation_spec,
            &mut catalog,
        );
        collect(
            BillingDiagnosticOperation::ALL,
            billing_diagnostic_operation_spec,
            &mut catalog,
        );
        collect(
            BillingLedgerOperation::ALL,
            billing_ledger_operation_spec,
            &mut catalog,
        );
        collect(
            BillingPaymentsOperation::ALL,
            billing_payments_operation_spec,
            &mut catalog,
        );
        collect(
            BillingTariffOperation::ALL,
            billing_tariff_operation_spec,
            &mut catalog,
        );
        collect(CatalogOperation::ALL, catalog_operation_spec, &mut catalog);
        collect(
            CoordinationOperation::ALL,
            coordination_operation_spec,
            &mut catalog,
        );
        collect(
            CommercialPlanOperation::ALL,
            commercial_plan_operation_spec,
            &mut catalog,
        );
        collect(
            CoordinatorEndpointOperation::ALL,
            coordinator_endpoint_operation_spec,
            &mut catalog,
        );
        collect(
            CoordinatorFinalizationOperation::ALL,
            coordinator_finalization_operation_spec,
            &mut catalog,
        );
        collect(
            CoordinatorPublicationOperation::ALL,
            coordinator_publication_operation_spec,
            &mut catalog,
        );
        collect(
            CoordinatorReconciliationOperation::ALL,
            coordinator_reconciliation_operation_spec,
            &mut catalog,
        );
        collect(
            DashboardOperation::ALL,
            dashboard_operation_spec,
            &mut catalog,
        );
        collect(
            FundingSourceOperation::ALL,
            funding_source_operation_spec,
            &mut catalog,
        );
        collect(HealthOperation::ALL, health_operation_spec, &mut catalog);
        collect(
            IdentityOperation::ALL,
            identity_operation_spec,
            &mut catalog,
        );
        collect(
            InstanceBudgetOperation::ALL,
            instance_budget_operation_spec,
            &mut catalog,
        );
        collect(
            LifecycleOperation::ALL,
            lifecycle_operation_spec,
            &mut catalog,
        );
        collect(MetricsOperation::ALL, metrics_operation_spec, &mut catalog);
        collect(
            ModelInfoFactsOperation::ALL,
            model_info_facts_operation_spec,
            &mut catalog,
        );
        collect(
            ModelPolicyOperation::ALL,
            model_policy_operation_spec,
            &mut catalog,
        );
        collect(ModelOperation::ALL, model_operation_spec, &mut catalog);
        collect(
            OperatorOperation::ALL,
            operator_operation_spec,
            &mut catalog,
        );
        collect(
            PersonalUpstreamOperation::ALL,
            personal_upstream_operation_spec,
            &mut catalog,
        );
        collect(PingOperation::ALL, ping_operation_spec, &mut catalog);
        collect(
            PublicOfferingOperation::ALL,
            public_offering_operation_spec,
            &mut catalog,
        );
        collect(
            PublicReadModelOperation::ALL,
            public_read_model_operation_spec,
            &mut catalog,
        );
        collect(
            PublicSiteContentOperation::ALL,
            public_site_content_operation_spec,
            &mut catalog,
        );
        collect(
            PublicStatsOperation::ALL,
            public_stats_operation_spec,
            &mut catalog,
        );
        collect(
            RegistrationOperation::ALL,
            registration_operation_spec,
            &mut catalog,
        );
        collect(ReloadOperation::ALL, reload_operation_spec, &mut catalog);
        collect(RequestOperation::ALL, request_operation_spec, &mut catalog);
        collect(
            RetentionOperation::ALL,
            retention_operation_spec,
            &mut catalog,
        );
        collect(
            RoutingPolicyOperation::ALL,
            routing_policy_operation_spec,
            &mut catalog,
        );
        collect(
            SecurityEventOperation::ALL,
            security_event_operation_spec,
            &mut catalog,
        );
        collect(SessionOperation::ALL, session_operation_spec, &mut catalog);
        collect(UsageOperation::ALL, usage_operation_spec, &mut catalog);
        collect(
            UserBudgetOperation::ALL,
            user_budget_operation_spec,
            &mut catalog,
        );

        let mut names = std::collections::BTreeSet::new();
        assert!(
            catalog.iter().all(|operation| names.insert(operation.name)),
            "persistence operation catalog contains duplicate names"
        );
        catalog
    })
}

/// Resolve a stable domain operation name to its authoritative declaration.
pub fn operation_by_name(name: &str) -> Option<OperationSpec> {
    operation_catalog()
        .iter()
        .copied()
        .find(|operation| operation.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogued_operation_resolves_uniquely() {
        let catalog = operation_catalog();
        let names: std::collections::BTreeSet<_> = catalog.iter().map(|spec| spec.name).collect();
        assert_eq!(names.len(), catalog.len());
        assert!(
            catalog
                .iter()
                .all(|spec| operation_by_name(spec.name) == Some(*spec))
        );
    }

    #[test]
    fn unknown_operation_name_has_no_declaration() {
        assert_eq!(operation_by_name("missing.operation"), None);
    }
}
