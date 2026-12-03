-- M012 public-deployment: member rate tiers.
--
-- Three nullable ceilings on the authorization profile. NULL means inherit,
-- so every existing profile keeps today's behavior exactly. The revision
-- triggers in 0058 already cover updates; no new trigger is required.
--
-- Bounds are fixed and validated again in the Rust layer. A stored zero is
-- refused by the CHECK, so an empty admin field must map to NULL, never 0.

ALTER TABLE policy_profiles ADD COLUMN max_concurrent INTEGER
    CHECK (max_concurrent IS NULL OR max_concurrent BETWEEN 1 AND 1000);

ALTER TABLE policy_profiles ADD COLUMN max_requests_per_minute INTEGER
    CHECK (max_requests_per_minute IS NULL OR max_requests_per_minute BETWEEN 1 AND 100000);

ALTER TABLE policy_profiles ADD COLUMN max_tokens_per_second INTEGER
    CHECK (max_tokens_per_second IS NULL OR max_tokens_per_second BETWEEN 1 AND 10000000);
