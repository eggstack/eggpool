-- Self-service registration: the pending store, the digest-only token store,
-- and one nullable verification override that inherits the configured
-- baseline when it is NULL.
--
-- No raw token column exists by construction: a token row carries only a
-- selector for lookup and a SHA-256 digest for comparison.

ALTER TABLE policy_state
    ADD COLUMN registration_verification_required INTEGER
        CHECK (registration_verification_required IN (0, 1));

CREATE TRIGGER policy_state_registration_verification_revision_update
AFTER UPDATE OF registration_verification_required ON policy_state
WHEN OLD.registration_verification_required IS NOT NEW.registration_verification_required
BEGIN
    UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1;
END;

CREATE TABLE pending_registrations (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL,
    normalized_username TEXT NOT NULL UNIQUE,
    email TEXT NOT NULL,
    normalized_email TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    consumed_user_id TEXT
);

CREATE INDEX pending_registrations_expiry
    ON pending_registrations(expires_at);

CREATE TABLE email_tokens (
    id TEXT PRIMARY KEY,
    selector TEXT NOT NULL UNIQUE,
    digest TEXT NOT NULL,
    purpose TEXT NOT NULL CHECK (purpose IN ('verify', 'recover')),
    pending_registration_id TEXT
        REFERENCES pending_registrations(id) ON DELETE CASCADE,
    user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    CHECK ((pending_registration_id IS NULL) <> (user_id IS NULL)),
    CHECK ((purpose = 'verify') = (pending_registration_id IS NOT NULL))
);

CREATE INDEX email_tokens_expiry ON email_tokens(expires_at);

CREATE INDEX email_tokens_owner
    ON email_tokens(user_id, purpose, consumed_at);
