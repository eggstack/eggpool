-- M010 public-deployment: the operator payment boundary.
--
-- EggPool holds no payment instrument, no cardholder datum, and no processor
-- credential. Money becomes balance only when the operator's authenticated
-- service confirms it, and the confirmation is idempotent on that service's
-- own payment reference (ADR-0015 decision 4).

-- Auto top-up is a member preference on the settings row M009 created.
-- A NULL amount or threshold means "use the configured default"; zero means
-- the member disabled the feature.
ALTER TABLE billing_account_settings ADD COLUMN auto_topup_enabled INTEGER NOT NULL DEFAULT 0
    CHECK (auto_topup_enabled IN (0, 1));
ALTER TABLE billing_account_settings ADD COLUMN auto_topup_amount_microdollars INTEGER
    CHECK (auto_topup_amount_microdollars IS NULL OR auto_topup_amount_microdollars > 0);
ALTER TABLE billing_account_settings ADD COLUMN auto_topup_threshold_microdollars INTEGER
    CHECK (auto_topup_threshold_microdollars IS NULL OR auto_topup_threshold_microdollars >= 0);

-- Recorded agreement. The version is the terms text the member actually saw;
-- a version bump requires fresh consent before the next on-behalf-of charge.
CREATE TABLE billing_payment_consent (
    consent_id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    terms_version TEXT NOT NULL CHECK (length(terms_version) BETWEEN 1 AND 32),
    actor TEXT NOT NULL CHECK (length(actor) BETWEEN 1 AND 256),
    note TEXT NOT NULL DEFAULT '' CHECK (length(note) <= 512),
    accepted_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE UNIQUE INDEX idx_billing_payment_consent_account_version
    ON billing_payment_consent(account_id, terms_version);

-- A top-up request is an outbound ask, never a credit. It is keyed by the
-- posting that crossed the threshold, so one crossing enqueues exactly once.
-- Delivery reuses the closed settlement delivery loop and its fixed retry
-- policy; this table is separate so the M007 outbox keeps its exact shape.
CREATE TABLE billing_topup_requests (
    topup_request_id TEXT PRIMARY KEY CHECK (length(topup_request_id) BETWEEN 1 AND 64),
    account_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    posting_id INTEGER NOT NULL,
    amount_microdollars INTEGER NOT NULL CHECK (amount_microdollars > 0),
    idempotency_key TEXT NOT NULL CHECK (length(idempotency_key) BETWEEN 1 AND 128),
    state TEXT NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending', 'delivered', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    cycle_started_at TEXT NOT NULL,
    next_attempt_at TEXT,
    last_outcome TEXT,
    last_status_code INTEGER,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    delivered_at TEXT,
    failed_at TEXT,
    UNIQUE (account_id, posting_id)
);
CREATE INDEX idx_billing_topup_requests_due
    ON billing_topup_requests(state, next_attempt_at, topup_request_id);

-- A plan period opened by the rail records the operator's reference, so the
-- same confirmation cannot open a second period.
ALTER TABLE billing_plan_periods ADD COLUMN rail_reference TEXT
    CHECK (rail_reference IS NULL OR length(rail_reference) BETWEEN 1 AND 128);
CREATE UNIQUE INDEX idx_billing_plan_periods_rail_reference
    ON billing_plan_periods(rail_reference) WHERE rail_reference IS NOT NULL;
