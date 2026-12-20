//! Typed persistence for predicted request funding facts.
use crate::db::sql;

use crate::db::sql::Error;

use crate::billing::funding_source::FundingFacts;
use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FundingSourceOperation {
    ReadFundingFacts,
}

impl FundingSourceOperation {
    pub const ALL: &'static [Self] = &[Self::ReadFundingFacts];
}

pub const fn funding_source_operation_spec(operation: FundingSourceOperation) -> OperationSpec {
    match operation {
        FundingSourceOperation::ReadFundingFacts => OperationSpec {
            name: "funding_source.read_funding_facts",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

/// Read stored spend preference, lazy expiry, and cached balances using the caller's snapshot.
pub(crate) fn read_funding_facts_with(
    connection: &sql::Connection<'_>,
    user_id: &str,
) -> Result<FundingFacts, Error> {
    connection.query_row(
        "SELECT coalesce(s.spend_preference, 'auto'), s.spend_preference_until,
                coalesce(p.balance_microdollars, 0), coalesce(a.balance_microdollars, 0), datetime('now')
         FROM (SELECT 1) AS one
         LEFT JOIN billing_account_settings AS s ON s.account_id = ?1
         LEFT JOIN billing_balance_cache AS p ON p.account_id = ?1 AND p.bucket = 'prepaid'
         LEFT JOIN billing_balance_cache AS a ON a.account_id = ?1 AND a.bucket = 'plan_allowance'",
        [user_id],
        |row| Ok(FundingFacts {
            preference: row.get(0)?, preference_until: row.get(1)?,
            prepaid_microdollars: row.get(2)?, plan_allowance_microdollars: row.get(3)?, now: row.get(4)?,
        }),
    )
}
