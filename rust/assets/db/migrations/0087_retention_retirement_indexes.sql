-- Migration 0087: Indexes for bounded retention retirement.
--
-- The retention tick selects eligible rows oldest first under a row limit.
-- Without an index on the age/validity column the selection scans the whole
-- table when nothing is eligible. These are additive indexes only; no table,
-- column, trigger, or row changes.

CREATE INDEX IF NOT EXISTS idx_model_info_observations_observed
    ON model_info_observations(observed_at);

CREATE INDEX IF NOT EXISTS idx_web_sessions_revoked
    ON web_sessions(revoked_at);

CREATE INDEX IF NOT EXISTS idx_web_sessions_expiry
    ON web_sessions(expires_at);

CREATE INDEX IF NOT EXISTS idx_web_sessions_last_used
    ON web_sessions(last_used_at);
