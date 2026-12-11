-- M056 stores the operator's declared contact destination on the existing
-- public site state singleton. It is absent by default, so an upgraded
-- instance behaves exactly as before. The 2048 bound is stated here and
-- again in the Rust layer, where the address shape is validated.

ALTER TABLE public_site_state ADD COLUMN support_contact TEXT CHECK (support_contact IS NULL OR length(support_contact) <= 2048);
