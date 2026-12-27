//! Durable billing facts: immutable tariff revisions and settlement records.
//!
//! This module owns billing arithmetic, validation, and payment/delivery policy;
//! its SQL-backed operations live under `crate::db::domains::billing_*`.
//! Request-path callers use the transaction-level helpers so snapshots and
//! settlements share their existing lifecycle transaction.

pub mod contract;
pub mod delivery;
pub(crate) mod drain;
pub(crate) mod funding_source;
pub mod ledger;
pub mod payments;
pub mod settlement;
pub mod summary;
pub mod tariff;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum BillingError {
    #[error("billing database operation failed: {0}")]
    Database(#[from] crate::db::DatabaseError),
    #[error("invalid billing tariff")]
    InvalidTariff,
    #[error("billing tariff revision conflict")]
    RevisionConflict,
    #[error("billing tariff path limit exceeded")]
    PathLimit,
    #[error("billing settlement amount is outside the supported integer range")]
    AmountOverflow,
    #[error("billing delivery client could not be constructed from validated configuration")]
    DeliveryClientConfiguration,
    #[error("billing delivery drain failed because a delivery worker did not complete")]
    DeliveryDrainWorkerFailed,
    #[error("billing delivery result recording exceeded the duty deadline")]
    DeliveryRecordDeadline,
    #[error("billing settlement export serialization failed")]
    ExportSerialization,
    #[error("billing settlement export time range is invalid")]
    InvalidExportRange,
    #[error("billing ledger amount is invalid")]
    InvalidAmount,
    #[error("billing ledger posting would take a balance below zero")]
    BalanceFloor,
    #[error("billing plan period is invalid")]
    InvalidPeriod,
    #[error("billing plan period is already open for this account")]
    PeriodAlreadyOpen,
    #[error("billing account or plan is unknown")]
    UnknownAccountOrPlan,
    #[error("billing plan grant conflicts with an existing period")]
    GrantConflict,
    #[error("billing payment consent is missing or stale")]
    ConsentRequired,
    #[error("billing payment request is invalid")]
    InvalidPayment,
    #[error("billing payment signature is invalid")]
    InvalidSignature,
    #[error("billing payment boundary is not configured")]
    PaymentsUnavailable,
}
