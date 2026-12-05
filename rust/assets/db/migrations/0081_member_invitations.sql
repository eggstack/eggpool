-- Single-use, address-bound invitations. The raw credential is never stored.
CREATE TABLE member_invitations (
    id TEXT PRIMARY KEY,
    selector TEXT NOT NULL UNIQUE,
    digest TEXT NOT NULL,
    address TEXT NOT NULL,
    normalized_address TEXT NOT NULL,
    profile_id TEXT REFERENCES policy_profiles(id) ON DELETE RESTRICT,
    invited_by TEXT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    consumed_user_id TEXT REFERENCES users(id) ON DELETE RESTRICT DEFERRABLE INITIALLY DEFERRED,
    revoked_at TEXT,
    revoked_by TEXT REFERENCES users(id) ON DELETE RESTRICT,
    CHECK (expires_at > created_at),
    CHECK ((consumed_at IS NULL) = (consumed_user_id IS NULL)),
    CHECK ((revoked_at IS NULL) = (revoked_by IS NULL)),
    CHECK (NOT (consumed_at IS NOT NULL AND revoked_at IS NOT NULL))
);

CREATE UNIQUE INDEX member_invitations_one_unconsumed_address
    ON member_invitations(normalized_address)
    WHERE consumed_at IS NULL AND revoked_at IS NULL;

CREATE INDEX member_invitations_expiry ON member_invitations(expires_at);
