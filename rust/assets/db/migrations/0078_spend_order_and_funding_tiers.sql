-- M014 public-deployment: member-directed spend order and the designated
-- prepaid ceiling set.
--
-- The order is a member's choice between two operator-set ceiling sets, never
-- a way to raise one. Admission snapshots it into billing_reservation_splits
-- and settlement reads it from there, so a mid-flight change, an expiry, or a
-- concurrent request cannot re-order money already promised.
--
-- Expiry is lazy: it is a stored instant compared at admission, never a
-- scheduled write. An absent preference reads as the baseline order.

ALTER TABLE billing_account_settings ADD COLUMN spend_preference TEXT
    CHECK (spend_preference IS NULL OR spend_preference IN ('auto', 'plan_only', 'prepaid_first'));

ALTER TABLE billing_account_settings ADD COLUMN spend_preference_until TEXT;

-- The composite constraint rides the last added column because SQLite cannot
-- add a table-level CHECK to an existing table. A column CHECK still evaluates
-- on every row write, so a direct write cannot store an unacknowledged burst
-- or an expiry on a state that has no burst.
ALTER TABLE billing_account_settings ADD COLUMN spend_preference_acknowledged_at TEXT
    CHECK (CASE
        WHEN spend_preference = 'prepaid_first'
            THEN spend_preference_acknowledged_at IS NOT NULL
        ELSE spend_preference_until IS NULL
         AND spend_preference_acknowledged_at IS NULL
    END);

ALTER TABLE billing_reservation_splits ADD COLUMN spend_order TEXT NOT NULL DEFAULT 'plan_first'
    CHECK (spend_order IN ('plan_first', 'prepaid_first'));

ALTER TABLE policy_state ADD COLUMN prepaid_profile_id TEXT
    REFERENCES policy_profiles(id) ON DELETE RESTRICT;

-- Same shape as 0063: the snapshot cache is revision-keyed, so a designation
-- change must bump the revision before the next admission reads it.
CREATE TRIGGER policy_state_prepaid_profile_revision_update
AFTER UPDATE OF prepaid_profile_id ON policy_state
WHEN OLD.prepaid_profile_id IS NOT NEW.prepaid_profile_id
BEGIN
    UPDATE policy_state SET revision = revision + 1 WHERE singleton = 1;
END;
