-- M003 public-deployment: plans as durable commercial policy bundles.
--
-- A plan bundles model authorization with per-window limits and can be
-- assigned to a user. Assignment materializes ordinary budget rules plus a
-- policy-profile assignment in one transaction, so admission keeps exactly
-- one evaluator: the existing one.
--
-- user_budget_rules gains a source column and a plan_id column so a
-- plan-sourced rule and an ad-hoc rule can coexist for the same
-- (user, model, window). The unique index widens to include source. The
-- rebuild reproduces the v70 shape exactly, including the enforcement
-- column, the anchored-window CHECK, and the revision triggers, so an
-- existing installation upgrades in place and every pre-existing row reads
-- as an ad-hoc rule.
--
-- The price and the interval on a plan are display metadata. Nothing in
-- admission, settlement, or diagnostics treats them as money owed (ADR-0013
-- decision 5).

CREATE TABLE user_budget_rules_v71 (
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
    source TEXT NOT NULL DEFAULT 'adhoc' CHECK (source IN ('adhoc', 'plan')),
    plan_id TEXT,
    CHECK (max_requests IS NOT NULL OR max_tokens IS NOT NULL OR
           max_microdollars IS NOT NULL OR max_concurrent IS NOT NULL)
);

INSERT INTO user_budget_rules_v71(
    id, user_id, model_id, window, max_requests, max_tokens, max_microdollars,
    max_concurrent, version, updated_by, created_at, updated_at, enforcement, source
)
SELECT id, user_id, model_id, window, max_requests, max_tokens, max_microdollars,
       max_concurrent, version, updated_by, created_at, updated_at, enforcement, 'adhoc'
FROM user_budget_rules;

DROP TABLE user_budget_rules;
ALTER TABLE user_budget_rules_v71 RENAME TO user_budget_rules;

CREATE UNIQUE INDEX idx_user_budget_rules_scope
    ON user_budget_rules(user_id, ifnull(model_id, ''), window, source);
CREATE INDEX idx_user_budget_rules_user ON user_budget_rules(user_id, window);
CREATE INDEX idx_user_budget_rules_enforcement
    ON user_budget_rules(user_id, enforcement);
CREATE INDEX idx_user_budget_rules_plan ON user_budget_rules(plan_id);

CREATE TRIGGER user_budget_rules_revision_insert AFTER INSERT ON user_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;
CREATE TRIGGER user_budget_rules_revision_update AFTER UPDATE ON user_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;
CREATE TRIGGER user_budget_rules_revision_delete AFTER DELETE ON user_budget_rules
BEGIN UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1; END;

-- The plan itself. The policy profile reference is nullable: a plan may
-- grant no profile change at all.
CREATE TABLE commercial_plans (
    id TEXT PRIMARY KEY CHECK (length(id) BETWEEN 1 AND 64),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 512),
    policy_profile_id TEXT REFERENCES policy_profiles(id) ON DELETE RESTRICT,
    price_microdollars INTEGER NOT NULL DEFAULT 0 CHECK (price_microdollars >= 0),
    interval TEXT NOT NULL DEFAULT 'none'
        CHECK (interval IN ('none', 'day', 'week', 'month')),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    created_by TEXT,
    updated_by TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- One row per (plan, model, window). A NULL model_id scopes the limit to
-- every model the user may reach.
CREATE TABLE commercial_plan_limits (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    plan_id TEXT NOT NULL REFERENCES commercial_plans(id) ON DELETE CASCADE,
    model_id TEXT,
    window TEXT NOT NULL CHECK (window IN ('day', 'five_hour', 'week', 'month')),
    max_requests INTEGER CHECK (max_requests IS NULL OR max_requests > 0),
    max_tokens INTEGER CHECK (max_tokens IS NULL OR max_tokens > 0),
    max_microdollars INTEGER CHECK (max_microdollars IS NULL OR max_microdollars > 0),
    max_concurrent INTEGER CHECK (max_concurrent IS NULL OR max_concurrent > 0),
    enforcement TEXT NOT NULL DEFAULT 'estimated'
        CHECK (enforcement IN ('hard', 'estimated')),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CHECK (max_requests IS NOT NULL OR max_tokens IS NOT NULL OR
           max_microdollars IS NOT NULL OR max_concurrent IS NOT NULL)
);

CREATE UNIQUE INDEX idx_commercial_plan_limits_scope
    ON commercial_plan_limits(plan_id, ifnull(model_id, ''), window);

-- A user has at most one plan. The displaced profile is the operator's own
-- ad-hoc profile assignment that a plan overwrote; clearing the plan
-- restores it so clearing a plan never silently denies model access.
CREATE TABLE user_plan_assignments (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    plan_id TEXT NOT NULL REFERENCES commercial_plans(id) ON DELETE RESTRICT,
    version INTEGER NOT NULL DEFAULT 1 CHECK (version > 0),
    assigned_by TEXT,
    displaced_profile_id TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX idx_user_plan_assignments_plan ON user_plan_assignments(plan_id);
