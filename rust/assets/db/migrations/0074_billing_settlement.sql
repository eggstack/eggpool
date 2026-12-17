-- M007 billing tariff snapshots, immutable settlements, and delivery state.
CREATE TABLE billing_tariff_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL DEFAULT 0 CHECK (revision >= 0),
    updated_at TEXT NOT NULL,
    updated_by TEXT
);
INSERT INTO billing_tariff_state (id, revision, updated_at, updated_by)
VALUES (1, 0, CURRENT_TIMESTAMP, NULL);

CREATE TABLE billing_tariff_revisions (
    revision INTEGER NOT NULL CHECK (revision >= 0),
    provider_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    input_price INTEGER NOT NULL CHECK (input_price >= 0),
    output_price INTEGER NOT NULL CHECK (output_price >= 0),
    cache_read_price INTEGER NOT NULL CHECK (cache_read_price >= 0),
    cache_write_price INTEGER NOT NULL CHECK (cache_write_price >= 0),
    free INTEGER NOT NULL CHECK (free IN (0, 1)),
    created_at TEXT NOT NULL,
    PRIMARY KEY (revision, provider_id, model_id),
    CHECK (free = 0 OR (input_price = 0 AND output_price = 0
        AND cache_read_price = 0 AND cache_write_price = 0))
);

CREATE TABLE billing_settlements (
    settlement_id TEXT PRIMARY KEY CHECK (length(settlement_id) = 32),
    request_id TEXT NOT NULL UNIQUE,
    user_id TEXT NOT NULL,
    plan_id TEXT,
    plan_assignment_version INTEGER,
    tariff_revision INTEGER NOT NULL,
    input_tokens INTEGER NOT NULL CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK (output_tokens >= 0),
    cache_read_tokens INTEGER NOT NULL CHECK (cache_read_tokens >= 0),
    cache_write_tokens INTEGER NOT NULL CHECK (cache_write_tokens >= 0),
    reasoning_tokens INTEGER NOT NULL CHECK (reasoning_tokens >= 0),
    input_price INTEGER NOT NULL CHECK (input_price >= 0),
    output_price INTEGER NOT NULL CHECK (output_price >= 0),
    cache_read_price INTEGER NOT NULL CHECK (cache_read_price >= 0),
    cache_write_price INTEGER NOT NULL CHECK (cache_write_price >= 0),
    amount_microdollars INTEGER NOT NULL CHECK (amount_microdollars >= 0),
    currency TEXT NOT NULL CHECK (currency = 'USD'),
    free INTEGER NOT NULL CHECK (free IN (0, 1)),
    created_at TEXT NOT NULL
);

CREATE TABLE billing_settlement_delivery (
    settlement_id TEXT PRIMARY KEY REFERENCES billing_settlements(settlement_id) ON DELETE RESTRICT,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'delivered', 'failed')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    cycle_started_at TEXT NOT NULL,
    next_attempt_at TEXT,
    last_outcome TEXT,
    reference TEXT CHECK (reference IS NULL OR length(reference) BETWEEN 1 AND 128),
    delivered_at TEXT,
    manual_retries INTEGER NOT NULL DEFAULT 0 CHECK (manual_retries >= 0)
);
CREATE INDEX billing_settlement_delivery_due
    ON billing_settlement_delivery (state, next_attempt_at, settlement_id);

ALTER TABLE requests ADD COLUMN tariff_revision INTEGER;
ALTER TABLE requests ADD COLUMN plan_id TEXT;
ALTER TABLE requests ADD COLUMN plan_assignment_version INTEGER;
