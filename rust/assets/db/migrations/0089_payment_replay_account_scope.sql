-- M015 public-production: scope financial replay uniqueness by account.
--
-- The existing unique keys are global supersets of the account-scoped keys,
-- so all existing rows remain valid. No table is rebuilt and no row is changed.

DROP INDEX idx_billing_ledger_postings_source;
CREATE UNIQUE INDEX idx_billing_ledger_postings_source
    ON billing_ledger_postings(account_id, source_kind, source_id, bucket, kind);

DROP INDEX idx_billing_plan_periods_rail_reference;
CREATE UNIQUE INDEX idx_billing_plan_periods_rail_reference
    ON billing_plan_periods(account_id, rail_reference)
    WHERE rail_reference IS NOT NULL;
