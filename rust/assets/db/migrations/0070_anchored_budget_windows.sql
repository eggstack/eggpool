-- M002 public-deployment: anchored downstream limit windows.
--
-- The durable window vocabulary widens from (day, month) to
-- (day, five_hour, week, month). SQLite cannot alter a CHECK constraint, so
-- each constrained table is rebuilt in place following the 0068 pattern:
-- create the widened table, copy every row, drop the original, rename, then
-- recreate the indexes and revision triggers.
--
-- The rebuilds reproduce the LIVE shape, not the original 0059 one: 0061
-- appended `enforcement` to user_budget_rules, user_budget_rule_audit, and
-- user_budget_reservations, plus bound_tokens/bound_microdollars/price_source
-- to the reservation, and added idx_user_budget_rules_enforcement. A rebuild
-- that copied only the 0059 columns would silently drop enforcement mode.
--
-- Revision triggers are created AFTER the copy on purpose: a trigger attached
-- to the new table would bump policy_state once per copied row.
--
-- Anchored periods live in user_budget_periods / instance_budget_periods and
-- are claimed inside the admission transaction. The new reservation columns
-- are nullable because rows admitted before v70 have no anchor for a period
-- that did not exist yet: NULL means "not applicable", never "epoch".

CREATE TABLE user_budget_rules_v70 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    model_id TEXT,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    max_requests INTEGER CHECK (max_requests IS NULL OR max_requests > 0),
    max_tokens INTEGER CHECK (max_tokens IS NULL OR max_tokens > 0),
    max_microdollars INTEGER CHECK (max_microdollars IS NULL OR max_microdollars > 0),
    max_concurrent INTEGER CHECK (max_concurrent IS NULL OR max_concurrent > 0),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    updated_by TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    enforcement TEXT NOT NULL DEFAULT 'estimated'
        CHECK (enforcement IN ('hard', 'estimated')),
    CHECK (max_requests IS NOT NULL OR max_tokens IS NOT NULL OR
           max_microdollars IS NOT NULL OR max_concurrent IS NOT NULL)
);

INSERT INTO user_budget_rules_v70(
    id, user_id, model_id, window, max_requests, max_tokens, max_microdollars,
    max_concurrent, version, updated_by, created_at, updated_at, enforcement
)
SELECT id, user_id, model_id, window, max_requests, max_tokens, max_microdollars,
       max_concurrent, version, updated_by, created_at, updated_at, enforcement
FROM user_budget_rules;

DROP TABLE user_budget_rules;
ALTER TABLE user_budget_rules_v70 RENAME TO user_budget_rules;

CREATE UNIQUE INDEX idx_user_budget_rules_scope
    ON user_budget_rules(user_id, ifnull(model_id, ''), window);
CREATE INDEX idx_user_budget_rules_user ON user_budget_rules(user_id, window);
CREATE INDEX idx_user_budget_rules_enforcement
    ON user_budget_rules(user_id, enforcement);

CREATE TRIGGER user_budget_rules_revision_insert AFTER INSERT ON user_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;
CREATE TRIGGER user_budget_rules_revision_update AFTER UPDATE ON user_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;
CREATE TRIGGER user_budget_rules_revision_delete AFTER DELETE ON user_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TABLE user_budget_usage_v70 (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    model_id TEXT NOT NULL,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    window_start TEXT NOT NULL,
    request_count INTEGER NOT NULL DEFAULT 0 CHECK (request_count >= 0),
    token_count INTEGER NOT NULL DEFAULT 0 CHECK (token_count >= 0),
    cost_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (cost_microdollars >= 0),
    provider_reported_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (provider_reported_microdollars >= 0),
    local_estimated_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (local_estimated_microdollars >= 0),
    reservation_fallback_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (reservation_fallback_microdollars >= 0),
    unknown_token_requests INTEGER NOT NULL DEFAULT 0 CHECK (unknown_token_requests >= 0),
    unknown_cost_requests INTEGER NOT NULL DEFAULT 0 CHECK (unknown_cost_requests >= 0),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_id, model_id, window, window_start)
);

INSERT INTO user_budget_usage_v70(
    user_id, model_id, window, window_start, request_count, token_count,
    cost_microdollars, provider_reported_microdollars,
    local_estimated_microdollars, reservation_fallback_microdollars,
    unknown_token_requests, unknown_cost_requests, updated_at
)
SELECT user_id, model_id, window, window_start, request_count, token_count,
       cost_microdollars, provider_reported_microdollars,
       local_estimated_microdollars, reservation_fallback_microdollars,
       unknown_token_requests, unknown_cost_requests, updated_at
FROM user_budget_usage;

DROP TABLE user_budget_usage;
ALTER TABLE user_budget_usage_v70 RENAME TO user_budget_usage;

CREATE INDEX idx_user_budget_usage_window
    ON user_budget_usage(user_id, window, window_start, model_id);

CREATE TABLE user_budget_rule_audit_v70 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    model_id TEXT,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    action TEXT NOT NULL CHECK (action IN ('set', 'remove')),
    max_requests INTEGER,
    max_tokens INTEGER,
    max_microdollars INTEGER,
    max_concurrent INTEGER,
    rule_version INTEGER NOT NULL CHECK (rule_version > 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    enforcement TEXT NOT NULL DEFAULT 'estimated'
        CHECK (enforcement IN ('hard', 'estimated'))
);

INSERT INTO user_budget_rule_audit_v70(
    id, user_id, actor_id, model_id, window, action, max_requests, max_tokens,
    max_microdollars, max_concurrent, rule_version, created_at, enforcement
)
SELECT id, user_id, actor_id, model_id, window, action, max_requests, max_tokens,
       max_microdollars, max_concurrent, rule_version, created_at, enforcement
FROM user_budget_rule_audit;

DROP TABLE user_budget_rule_audit;
ALTER TABLE user_budget_rule_audit_v70 RENAME TO user_budget_rule_audit;

CREATE INDEX idx_user_budget_rule_audit_user
    ON user_budget_rule_audit(user_id, created_at DESC, id DESC);

CREATE TABLE instance_budget_rules_v70 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    model_id TEXT,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    max_requests INTEGER CHECK (max_requests IS NULL OR max_requests > 0),
    max_tokens INTEGER CHECK (max_tokens IS NULL OR max_tokens > 0),
    max_microdollars INTEGER CHECK (max_microdollars IS NULL OR max_microdollars > 0),
    max_concurrent INTEGER CHECK (max_concurrent IS NULL OR max_concurrent > 0),
    enforcement TEXT NOT NULL DEFAULT 'estimated'
        CHECK (enforcement IN ('hard', 'estimated')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    updated_by TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CHECK (max_requests IS NOT NULL OR max_tokens IS NOT NULL OR
           max_microdollars IS NOT NULL OR max_concurrent IS NOT NULL)
);

INSERT INTO instance_budget_rules_v70(
    id, model_id, window, max_requests, max_tokens, max_microdollars,
    max_concurrent, enforcement, version, updated_by, created_at, updated_at
)
SELECT id, model_id, window, max_requests, max_tokens, max_microdollars,
       max_concurrent, enforcement, version, updated_by, created_at, updated_at
FROM instance_budget_rules;

DROP TABLE instance_budget_rules;
ALTER TABLE instance_budget_rules_v70 RENAME TO instance_budget_rules;

CREATE UNIQUE INDEX idx_instance_budget_rules_scope
    ON instance_budget_rules(ifnull(model_id, ''), window);
CREATE INDEX idx_instance_budget_rules_enforcement
    ON instance_budget_rules(enforcement);

CREATE TRIGGER instance_budget_rules_revision_insert AFTER INSERT ON instance_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;
CREATE TRIGGER instance_budget_rules_revision_update AFTER UPDATE ON instance_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;
CREATE TRIGGER instance_budget_rules_revision_delete AFTER DELETE ON instance_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TABLE instance_budget_usage_v70 (
    model_id TEXT NOT NULL,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    window_start TEXT NOT NULL,
    request_count INTEGER NOT NULL DEFAULT 0 CHECK (request_count >= 0),
    token_count INTEGER NOT NULL DEFAULT 0 CHECK (token_count >= 0),
    cost_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (cost_microdollars >= 0),
    provider_reported_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (provider_reported_microdollars >= 0),
    local_estimated_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (local_estimated_microdollars >= 0),
    reservation_fallback_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (reservation_fallback_microdollars >= 0),
    unknown_token_requests INTEGER NOT NULL DEFAULT 0 CHECK (unknown_token_requests >= 0),
    unknown_cost_requests INTEGER NOT NULL DEFAULT 0 CHECK (unknown_cost_requests >= 0),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (model_id, window, window_start)
);

INSERT INTO instance_budget_usage_v70(
    model_id, window, window_start, request_count, token_count,
    cost_microdollars, provider_reported_microdollars,
    local_estimated_microdollars, reservation_fallback_microdollars,
    unknown_token_requests, unknown_cost_requests, updated_at
)
SELECT model_id, window, window_start, request_count, token_count,
       cost_microdollars, provider_reported_microdollars,
       local_estimated_microdollars, reservation_fallback_microdollars,
       unknown_token_requests, unknown_cost_requests, updated_at
FROM instance_budget_usage;

DROP TABLE instance_budget_usage;
ALTER TABLE instance_budget_usage_v70 RENAME TO instance_budget_usage;

CREATE INDEX idx_instance_budget_usage_window
    ON instance_budget_usage(window, window_start, model_id);

CREATE TABLE instance_budget_rule_audit_v70 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    actor_id TEXT NOT NULL,
    model_id TEXT,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    action TEXT NOT NULL CHECK (action IN ('set', 'remove')),
    max_requests INTEGER,
    max_tokens INTEGER,
    max_microdollars INTEGER,
    max_concurrent INTEGER,
    enforcement TEXT NOT NULL DEFAULT 'estimated'
        CHECK (enforcement IN ('hard', 'estimated')),
    rule_version INTEGER NOT NULL CHECK (rule_version > 0),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO instance_budget_rule_audit_v70(
    id, actor_id, model_id, window, action, max_requests, max_tokens,
    max_microdollars, max_concurrent, enforcement, rule_version, created_at
)
SELECT id, actor_id, model_id, window, action, max_requests, max_tokens,
       max_microdollars, max_concurrent, enforcement, rule_version, created_at
FROM instance_budget_rule_audit;

DROP TABLE instance_budget_rule_audit;
ALTER TABLE instance_budget_rule_audit_v70 RENAME TO instance_budget_rule_audit;

CREATE INDEX idx_instance_budget_rule_audit_recent
    ON instance_budget_rule_audit(created_at DESC, id DESC);

-- Anchored periods. One row per scope and window: a global rule and a
-- model-scoped rule must agree about which period "now" belongs to, because
-- the usage buckets they read are keyed by the period start.
CREATE TABLE user_budget_periods (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    window TEXT NOT NULL CHECK (window IN ('five_hour', 'week')),
    period_start TEXT NOT NULL,
    period_end TEXT NOT NULL,
    CHECK (period_end > period_start),
    PRIMARY KEY (user_id, window)
);

CREATE TABLE instance_budget_periods (
    window TEXT NOT NULL PRIMARY KEY CHECK (window IN ('five_hour', 'week')),
    period_start TEXT NOT NULL,
    period_end TEXT NOT NULL,
    CHECK (period_end > period_start)
);

-- Reservations record the period they were admitted under so a request that
-- straddles a reset still occupies the period it began in. Nullable: a row
-- admitted before v70 never had an anchored period.
ALTER TABLE user_budget_reservations ADD COLUMN five_hour_start TEXT;
ALTER TABLE user_budget_reservations ADD COLUMN week_start TEXT;
ALTER TABLE instance_budget_reservations ADD COLUMN five_hour_start TEXT;
ALTER TABLE instance_budget_reservations ADD COLUMN week_start TEXT;
