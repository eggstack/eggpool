//! The funding source a request will most likely draw on.
//!
//! The read is a prediction only. It chooses a rate ceiling; money and
//! concurrency are decided by the split inside the admission transaction.
//! The billing module owns the statement, so the request path composes it
//! instead of repeating it.

use crate::model_policy::RateFundingSource;

/// The stored facts the prediction reads.
pub(crate) struct FundingFacts {
    pub(crate) preference: String,
    pub(crate) preference_until: Option<String>,
    pub(crate) prepaid_microdollars: i64,
    pub(crate) plan_allowance_microdollars: i64,
    pub(crate) now: String,
}

/// The source the request will most likely draw on.
///
/// The preference chooses the order, and the balances decide which bucket
/// can fund the request. An empty bucket is still named, because the
/// admission transaction is what settles the split.
pub(crate) fn decide_funding_source(facts: &FundingFacts) -> RateFundingSource {
    let order = crate::billing::ledger::effective_spend_order(
        Some(&facts.preference),
        facts.preference_until.as_deref(),
        &facts.now,
    );
    if order == crate::billing::ledger::SpendOrder::PrepaidFirst && facts.prepaid_microdollars > 0 {
        RateFundingSource::Prepaid
    } else if facts.plan_allowance_microdollars > 0 {
        RateFundingSource::Plan
    } else {
        RateFundingSource::Prepaid
    }
}
