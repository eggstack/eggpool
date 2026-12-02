-- M009 public-deployment: prepaid balance and plan allowance as a ledger.
--
-- A balance is never a mutable column. It is the sum of immutable postings,
-- cached in a second table maintained by an AFTER INSERT trigger in the same
-- transaction. The cache exists for admission reads, not as authority: the
-- reconciliation view recomputes it and flags drift, and never repairs it.
--
-- Integer microdollars only. No floating point participates in a balance, a
-- debit, or a grant (ADR-0015 decision 1).
--
-- Money enters only through the operator grant surfaces in this milestone.
-- No payment processor, checkout, card datum, or stored instrument exists
-- here; milestone 10 adds the boundary that credits these same postings.

CREATE TABLE billing_ledger_postings (
    posting_id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    bucket TEXT NOT NULL CHECK (bucket IN ('plan_allowance', 'prepaid')),
    kind TEXT NOT NULL CHECK (kind IN
        ('grant', 'topup', 'usage', 'expiry', 'refund', 'chargeback', 'adjustment')),
    amount_microdollars INTEGER NOT NULL CHECK (amount_microdollars <> 0),
    source_kind TEXT NOT NULL CHECK (length(source_kind) BETWEEN 1 AND 32),
    source_id TEXT NOT NULL CHECK (length(source_id) BETWEEN 1 AND 128),
    plan_id TEXT,
    period_id TEXT,
    actor TEXT CHECK (actor IS NULL OR length(actor) BETWEEN 1 AND 256),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- The idempotency guarantee: a replayed source posts once. Different buckets
-- of the same source are distinct facts, which is how one settled request
-- debits the plan bucket and the prepaid bucket without colliding.
CREATE UNIQUE INDEX idx_billing_ledger_postings_source
    ON billing_ledger_postings(source_kind, source_id, bucket, kind);
CREATE INDEX idx_billing_ledger_postings_account
    ON billing_ledger_postings(account_id, created_at);
CREATE INDEX idx_billing_ledger_postings_period
    ON billing_ledger_postings(period_id);

CREATE TABLE billing_balance_cache (
    account_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    bucket TEXT NOT NULL CHECK (bucket IN ('plan_allowance', 'prepaid')),
    balance_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (balance_microdollars >= 0),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (account_id, bucket)
);

-- The CHECK on the cache is the non-negative floor: a posting that would
-- take a bucket below zero aborts, so no programming error can produce a
-- negative balance. A clawback larger than the balance is a receivable the
-- operator records by hand, not a negative wallet (ADR-0015 decision 6).
-- The column is maintained by `UPDATE` then `INSERT`, never by an upsert:
-- SQLite evaluates the proposed row's CHECK before it takes an upsert's
-- `DO UPDATE` branch, so a debit-valued upsert row would trip the floor on
-- every debit. The two statements below add to an existing bucket and create
-- the row only for the credit that opens it, so the floor still aborts a
-- negative balance and still aborts a debit against an absent bucket.
CREATE TRIGGER billing_ledger_postings_cache_insert
AFTER INSERT ON billing_ledger_postings
BEGIN
    UPDATE billing_balance_cache
    SET balance_microdollars = balance_microdollars + NEW.amount_microdollars,
        updated_at = CURRENT_TIMESTAMP
    WHERE account_id = NEW.account_id AND bucket = NEW.bucket;
    INSERT INTO billing_balance_cache(account_id, bucket, balance_microdollars, updated_at)
    SELECT NEW.account_id, NEW.bucket, NEW.amount_microdollars, CURRENT_TIMESTAMP
    WHERE NOT EXISTS (
        SELECT 1 FROM billing_balance_cache
        WHERE account_id = NEW.account_id AND bucket = NEW.bucket
    );
END;

-- Per-account spending preference. A missing row reads as the default, so an
-- account that never visited the setting behaves as overflow enabled.
CREATE TABLE billing_account_settings (
    account_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    overflow_enabled INTEGER NOT NULL DEFAULT 1 CHECK (overflow_enabled IN (0, 1)),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- One plan period is authoritative money for one account. The grant is the
-- admin-set dollar quota frozen at period open; the multiplier is only how an
-- admin expressed it (ADR-0015 decision 3). No rollover by default.
CREATE TABLE billing_plan_periods (
    period_id TEXT PRIMARY KEY CHECK (length(period_id) BETWEEN 1 AND 64),
    account_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    plan_id TEXT NOT NULL REFERENCES commercial_plans(id) ON DELETE RESTRICT,
    grant_microdollars INTEGER NOT NULL CHECK (grant_microdollars >= 0),
    price_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (price_microdollars >= 0),
    multiplier_bps INTEGER CHECK (multiplier_bps IS NULL OR multiplier_bps > 0),
    period_start TEXT NOT NULL,
    period_end TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'closed', 'expired')),
    rollover_cap_periods INTEGER NOT NULL DEFAULT 0 CHECK (rollover_cap_periods >= 0),
    created_by TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CHECK (period_end > period_start)
);

-- At most one open period per account: the spend order has one allowance to
-- draw from, and a second open period would make the order ambiguous.
CREATE UNIQUE INDEX idx_billing_plan_periods_account_open
    ON billing_plan_periods(account_id) WHERE state = 'open';
CREATE INDEX idx_billing_plan_periods_state
    ON billing_plan_periods(state, period_end);

-- The split is snapshotted at admission, in the existing publication
-- transaction, so a mid-flight toggle or grant cannot produce an ambiguous
-- charge. A side table is chosen over new columns on user_budget_reservations:
-- that table carries CHECK constraints and three indexes, and rebuilding it
-- would put the qualified budget path at risk for no benefit.
CREATE TABLE billing_reservation_splits (
    request_id INTEGER PRIMARY KEY REFERENCES requests(id) ON DELETE CASCADE,
    account_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    plan_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (plan_microdollars >= 0),
    prepaid_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (prepaid_microdollars >= 0),
    period_id TEXT,
    overflow_enabled INTEGER NOT NULL DEFAULT 1 CHECK (overflow_enabled IN (0, 1)),
    state TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'settled', 'released')),
    expires_at TEXT NOT NULL,
    shortfall_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (shortfall_microdollars >= 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    settled_at TEXT,
    released_at TEXT
);

CREATE INDEX idx_billing_reservation_splits_active
    ON billing_reservation_splits(account_id, state, expires_at);

-- The grant is the authoritative quota; the multiplier is one way an admin
-- expressed it. Both are frozen into billing_plan_periods when a period
-- opens, so editing a plan never changes money already granted.
ALTER TABLE commercial_plans ADD COLUMN grant_microdollars INTEGER NOT NULL DEFAULT 0
    CHECK (grant_microdollars >= 0);
ALTER TABLE commercial_plans ADD COLUMN grant_multiplier_bps INTEGER
    CHECK (grant_multiplier_bps IS NULL OR grant_multiplier_bps > 0);
