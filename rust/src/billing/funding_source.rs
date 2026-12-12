//! The funding source a request will most likely draw on.
//!
//! The read is a prediction only. It chooses a rate ceiling; money and
//! concurrency are decided by the split inside the admission transaction.
//! The billing module owns the statement, so the request path composes it
//! instead of repeating it.

use tokio_rusqlite::rusqlite::Connection;

use crate::model_policy::RateFundingSource;

/// The stored facts the prediction reads.
pub(crate) struct FundingFacts {
    preference: String,
    preference_until: Option<String>,
    prepaid_microdollars: i64,
    plan_allowance_microdollars: i64,
    now: String,
}

/// Read the stored spend preference, its lazy expiry, and the two cached
/// balances.
///
/// The caller owns the acquisition, so this module keeps the statement and
/// never opens a gate of its own.
pub(crate) fn read_funding_facts(
    connection: &Connection,
    user_id: &str,
) -> Result<FundingFacts, tokio_rusqlite::rusqlite::Error> {
    connection.query_row(
        "SELECT coalesce(s.spend_preference, 'auto'), s.spend_preference_until,
                coalesce(p.balance_microdollars, 0),
                coalesce(a.balance_microdollars, 0), datetime('now')
         FROM (SELECT 1) AS one
         LEFT JOIN billing_account_settings AS s ON s.account_id = ?1
         LEFT JOIN billing_balance_cache AS p
             ON p.account_id = ?1 AND p.bucket = 'prepaid'
         LEFT JOIN billing_balance_cache AS a
             ON a.account_id = ?1 AND a.bucket = 'plan_allowance'",
        [user_id],
        |row| {
            Ok(FundingFacts {
                preference: row.get(0)?,
                preference_until: row.get(1)?,
                prepaid_microdollars: row.get(2)?,
                plan_allowance_microdollars: row.get(3)?,
                now: row.get(4)?,
            })
        },
    )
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
