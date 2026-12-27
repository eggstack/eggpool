//! Typed domain repositories inside the persistence boundary.
//!
//! Domain modules call these operations instead of opening a connection
//! closure or naming a driver type. SQL and row mapping stay here.

pub mod accounts;
pub mod admission;
pub mod backup;
pub mod billing_delivery;
pub mod billing_diagnostic;
pub mod billing_ledger;
pub mod billing_payments;
pub mod billing_tariff;
pub mod catalog;
pub mod commercial_plan;
pub mod coordination;
pub mod coordinator_endpoints;
pub mod coordinator_finalization;
pub mod coordinator_publication;
pub mod coordinator_reconciliation;
pub mod dashboard;
pub mod funding_source;
pub mod health;
pub mod identity;
pub mod instance_budget;
pub mod lifecycle;
pub mod metrics;
pub mod model_info_facts;
pub mod model_policy;
pub mod models;
pub mod operator;
pub mod personal_upstream;
pub mod ping;
pub mod public_offering;
pub mod public_read_models;
pub mod public_site_content;
pub mod public_stats;
pub mod registration;
pub mod reload;
pub mod request;
pub mod retention;
pub mod routing_policy;
pub mod security_events;
pub mod session;
pub mod usage;
pub mod user_budget;

#[cfg(test)]
mod billing_write_path_tests;
