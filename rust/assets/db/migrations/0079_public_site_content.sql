-- M015 public-deployment: console-editable public site content, the public
-- stats switch, and the public plan listing flag.
--
-- Content is a stored override: a present value wins over the configured
-- [public_site] leaf, and an absent value inherits the configuration and then
-- the embedded default. No configuration leaf is added, so the nine
-- restart-required rows M005 closed are unchanged.
--
-- The page vocabulary is fixed and every field is bounded here and again in
-- the Rust layer, so a direct write cannot store a body a renderer would have
-- to trust. Bodies are plain text; no markup is stored.
--
-- public_site_state is its own singleton rather than a column on policy_state:
-- a copy edit must not bump the policy revision that admission snapshots read.

CREATE TABLE public_site_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    -- Off by default: an upgrade publishes no anonymous statistics until an
    -- operator turns the switch on.
    stats_enabled INTEGER NOT NULL DEFAULT 0 CHECK (stats_enabled IN (0, 1)),
    -- The unit a plan price is quoted in. Absent means the pricing page shows
    -- the amount with no unit rather than inventing a currency symbol.
    currency_label TEXT
        CHECK (currency_label IS NULL OR length(currency_label) BETWEEN 1 AND 8),
    brand_name TEXT CHECK (brand_name IS NULL OR length(brand_name) <= 120),
    tagline TEXT CHECK (tagline IS NULL OR length(tagline) <= 200),
    intro TEXT CHECK (intro IS NULL OR length(intro) <= 2000),
    pricing_copy TEXT CHECK (pricing_copy IS NULL OR length(pricing_copy) <= 4000),
    primary_color TEXT CHECK (
        primary_color IS NULL
        OR (length(primary_color) = 7 AND primary_color GLOB
            '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
    ),
    accent_color TEXT CHECK (
        accent_color IS NULL
        OR (length(accent_color) = 7 AND accent_color GLOB
            '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
    ),
    terms_url TEXT CHECK (
        terms_url IS NULL
        OR (length(terms_url) <= 2048
            AND (terms_url LIKE 'http://%' OR terms_url LIKE 'https://%'))
    ),
    privacy_url TEXT CHECK (
        privacy_url IS NULL
        OR (length(privacy_url) <= 2048
            AND (privacy_url LIKE 'http://%' OR privacy_url LIKE 'https://%'))
    ),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_by TEXT
);

INSERT INTO public_site_state (singleton) VALUES (1);

CREATE TABLE public_site_pages (
    slug TEXT PRIMARY KEY CHECK (slug IN (
        'home', 'stats', 'pricing', 'about', 'faq', 'terms', 'privacy', 'quickstart'
    )),
    title TEXT NOT NULL DEFAULT '' CHECK (length(title) <= 120),
    subtitle TEXT NOT NULL DEFAULT '' CHECK (length(subtitle) <= 300),
    body TEXT NOT NULL DEFAULT '' CHECK (length(body) <= 4000),
    -- A disabled page keeps its stored copy and leaves the public navigation.
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_by TEXT
);

-- One row per fixed slug. Empty content resolves to the embedded default, so
-- a fresh instance renders a complete site before an operator edits anything.
INSERT INTO public_site_pages (slug) VALUES
    ('home'),
    ('stats'),
    ('pricing'),
    ('about'),
    ('faq'),
    ('terms'),
    ('privacy'),
    ('quickstart');

-- Same shape as 0063 and 0078: the row is revision-keyed, so any content write
-- bumps the revision. The inner update changes the revision, so the WHEN clause
-- stops the trigger from re-firing.
CREATE TRIGGER public_site_state_revision_update
AFTER UPDATE ON public_site_state
WHEN OLD.revision IS NEW.revision
BEGIN
    UPDATE public_site_state SET revision = revision + 1 WHERE singleton = 1;
END;

-- A plan is publicly listed only when the operator says so. The default is
-- hidden, so an existing plan is not published by this migration.
ALTER TABLE commercial_plans ADD COLUMN listed_publicly INTEGER NOT NULL DEFAULT 0
    CHECK (listed_publicly IN (0, 1));
