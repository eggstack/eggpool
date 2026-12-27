-- Diagnostic billing summary read model.
--
-- Rows are derived and disposable: the fenced billing leader refreshes them in
-- bounded keyset pages and publishes only a complete snapshot. They never
-- decide balances, settlement, authorization, or any money outcome, and no
-- request path scans authoritative history because of them.

CREATE TABLE billing_diagnostic_refresh (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    pass_id INTEGER NOT NULL CHECK (pass_id >= 1),
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE billing_diagnostic_progress (
    scan_kind TEXT PRIMARY KEY
        CHECK (scan_kind IN ('delivery', 'unbillable', 'reconciliation')),
    pass_id INTEGER NOT NULL CHECK (pass_id >= 1),
    cursor_text TEXT,
    cursor_integer INTEGER,
    complete INTEGER NOT NULL DEFAULT 0 CHECK (complete IN (0, 1)),
    partial_pending INTEGER NOT NULL DEFAULT 0 CHECK (partial_pending >= 0),
    partial_delivered INTEGER NOT NULL DEFAULT 0 CHECK (partial_delivered >= 0),
    partial_failed INTEGER NOT NULL DEFAULT 0 CHECK (partial_failed >= 0),
    partial_unbillable INTEGER NOT NULL DEFAULT 0 CHECK (partial_unbillable >= 0),
    partial_buckets INTEGER NOT NULL DEFAULT 0 CHECK (partial_buckets >= 0),
    partial_mismatches INTEGER NOT NULL DEFAULT 0 CHECK (partial_mismatches >= 0),
    partial_delta_microdollars INTEGER NOT NULL DEFAULT 0,
    partial_truncated INTEGER NOT NULL DEFAULT 0 CHECK (partial_truncated IN (0, 1)),
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE billing_diagnostic_findings (
    pass_id INTEGER NOT NULL CHECK (pass_id >= 1),
    account_id TEXT NOT NULL,
    bucket TEXT NOT NULL,
    cached_microdollars INTEGER NOT NULL,
    posted_microdollars INTEGER NOT NULL,
    delta_microdollars INTEGER NOT NULL,
    PRIMARY KEY (pass_id, account_id, bucket)
);

CREATE TABLE billing_diagnostic_snapshot (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    pass_id INTEGER NOT NULL CHECK (pass_id >= 1),
    pending_count INTEGER NOT NULL CHECK (pending_count >= 0),
    delivered_count INTEGER NOT NULL CHECK (delivered_count >= 0),
    failed_count INTEGER NOT NULL CHECK (failed_count >= 0),
    unbillable_count INTEGER NOT NULL CHECK (unbillable_count >= 0),
    reconciled_bucket_count INTEGER NOT NULL CHECK (reconciled_bucket_count >= 0),
    mismatch_count INTEGER NOT NULL CHECK (mismatch_count >= 0),
    mismatch_delta_microdollars INTEGER NOT NULL,
    findings_truncated INTEGER NOT NULL CHECK (findings_truncated IN (0, 1)),
    started_at TEXT NOT NULL,
    completed_at TEXT NOT NULL
);
