-- Concurrency caps, bounded queue depth, and wait budget per routing key.
--
-- Rows are explicit operator overrides. An absent row inherits the baseline
-- (no cap); max_concurrent = 0 or enabled = 0 disables the cap. Every
-- applicable key of a candidate intersects, and a more specific key never
-- widens a broader one. Revision triggers invalidate the request snapshot.

CREATE TABLE capacity_policy (
    id INTEGER PRIMARY KEY,
    key_kind TEXT NOT NULL
        CHECK (key_kind IN ('provider', 'provider_model', 'account')),
    provider_id TEXT
        CHECK (provider_id IS NULL OR length(provider_id) BETWEEN 1 AND 128),
    model_id TEXT
        CHECK (model_id IS NULL OR length(model_id) BETWEEN 1 AND 512),
    account_name TEXT
        CHECK (account_name IS NULL OR length(account_name) BETWEEN 1 AND 128),
    max_concurrent INTEGER NOT NULL
        CHECK (max_concurrent BETWEEN 0 AND 100000),
    queue_depth INTEGER NOT NULL
        CHECK (queue_depth BETWEEN 0 AND 1024),
    wait_budget_ms INTEGER NOT NULL
        CHECK (wait_budget_ms BETWEEN 0 AND 60000),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    updated_by TEXT
        CHECK (updated_by IS NULL OR length(updated_by) BETWEEN 1 AND 128),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CHECK (
        (key_kind = 'provider' AND provider_id IS NOT NULL
            AND model_id IS NULL AND account_name IS NULL)
        OR (key_kind = 'provider_model' AND provider_id IS NOT NULL
            AND model_id IS NOT NULL AND account_name IS NULL)
        OR (key_kind = 'account' AND account_name IS NOT NULL
            AND provider_id IS NULL AND model_id IS NULL)
    )
);

CREATE UNIQUE INDEX capacity_policy_key
    ON capacity_policy(
        key_kind,
        COALESCE(provider_id, ''),
        COALESCE(model_id, ''),
        COALESCE(account_name, '')
    );

CREATE TRIGGER capacity_policy_revision_insert
AFTER INSERT ON capacity_policy
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER capacity_policy_revision_update
AFTER UPDATE ON capacity_policy
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;

CREATE TRIGGER capacity_policy_revision_delete
AFTER DELETE ON capacity_policy
BEGIN UPDATE routing_policy_state SET revision = revision + 1 WHERE singleton = 1; END;
