-- Routing policy overlay (M001).
--
-- Operator routing policy lives beside configuration, not inside it. A row is
-- an explicit override; absence means inherit the configuration baseline and
-- then the upstream catalog fact. The singleton revision makes an immutable
-- per-request snapshot cheap to validate: every mutating table bumps it.
--
-- Deliberately no rank, window, or capacity columns: those milestones add
-- their own additive migrations once their semantics are settled.

CREATE TABLE routing_policy_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    exposure_mode TEXT NOT NULL DEFAULT 'consolidated'
        CHECK (exposure_mode IN ('consolidated', 'separate')),
    updated_by TEXT,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO routing_policy_state(singleton) VALUES (1);

CREATE TABLE provider_model_policy (
    provider_id TEXT NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    model_id TEXT NOT NULL CHECK (length(model_id) BETWEEN 1 AND 512),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    updated_by TEXT,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (provider_id, model_id)
) WITHOUT ROWID;

CREATE TABLE model_metadata_override (
    id INTEGER PRIMARY KEY,
    model_id TEXT NOT NULL CHECK (length(model_id) BETWEEN 1 AND 512),
    provider_id TEXT CHECK (provider_id IS NULL OR length(provider_id) BETWEEN 1 AND 128),
    display_name TEXT CHECK (display_name IS NULL OR length(display_name) BETWEEN 1 AND 256),
    context_tokens INTEGER CHECK (context_tokens IS NULL OR context_tokens > 0),
    input_tokens INTEGER CHECK (input_tokens IS NULL OR input_tokens > 0),
    output_tokens INTEGER CHECK (output_tokens IS NULL OR output_tokens > 0),
    updated_by TEXT,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- NULL provider_id is the global overlay; the coalesced key keeps one row per
-- (model, scope) pair without a partial-index special case.
CREATE UNIQUE INDEX model_metadata_override_scope
    ON model_metadata_override(model_id, COALESCE(provider_id, ''));

-- Policy audit is separate from user_admin_audit because a provider/model key
-- can exceed that table's 128-character target bound.
CREATE TABLE routing_policy_audit (
    id INTEGER PRIMARY KEY,
    actor_id TEXT NOT NULL,
    action TEXT NOT NULL CHECK (length(action) BETWEEN 1 AND 64),
    target_kind TEXT NOT NULL CHECK (length(target_kind) BETWEEN 1 AND 32),
    target_id TEXT NOT NULL CHECK (length(target_id) BETWEEN 1 AND 512),
    detail TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX idx_routing_policy_audit_recent
    ON routing_policy_audit(created_at DESC, id DESC);

CREATE TRIGGER provider_model_policy_revision_insert
AFTER INSERT ON provider_model_policy
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER provider_model_policy_revision_update
AFTER UPDATE ON provider_model_policy
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER provider_model_policy_revision_delete
AFTER DELETE ON provider_model_policy
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER model_metadata_override_revision_insert
AFTER INSERT ON model_metadata_override
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER model_metadata_override_revision_update
AFTER UPDATE ON model_metadata_override
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER model_metadata_override_revision_delete
AFTER DELETE ON model_metadata_override
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;
