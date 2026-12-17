-- M019 public-deployment: the operator-settable public appearance.
--
-- The public appearance is a stored override on the same singleton the
-- public site content already lives in: a theme name and one nullable
-- colour column per palette role. A NULL column means "inherit", so an
-- instance upgraded from M018 renders exactly the page it rendered before.
-- No configuration leaf is added, so the nine restart-required
-- public_site.* reload rows are unchanged.
--
-- Every colour column carries the same #rrggbb check the two branding
-- colours already carry. The theme column is bounded here; whether the
-- name is one of the bundled themes is decided in the Rust layer, because
-- a catalogue is not a SQL predicate.

ALTER TABLE public_site_state ADD COLUMN theme TEXT
    CHECK (theme IS NULL OR length(theme) BETWEEN 1 AND 128);

ALTER TABLE public_site_state ADD COLUMN page_color TEXT CHECK (
    page_color IS NULL
    OR (length(page_color) = 7 AND page_color GLOB
        '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
);

ALTER TABLE public_site_state ADD COLUMN surface_color TEXT CHECK (
    surface_color IS NULL
    OR (length(surface_color) = 7 AND surface_color GLOB
        '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
);

ALTER TABLE public_site_state ADD COLUMN surface_alt_color TEXT CHECK (
    surface_alt_color IS NULL
    OR (length(surface_alt_color) = 7 AND surface_alt_color GLOB
        '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
);

ALTER TABLE public_site_state ADD COLUMN text_color TEXT CHECK (
    text_color IS NULL
    OR (length(text_color) = 7 AND text_color GLOB
        '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
);

ALTER TABLE public_site_state ADD COLUMN muted_color TEXT CHECK (
    muted_color IS NULL
    OR (length(muted_color) = 7 AND muted_color GLOB
        '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
);

ALTER TABLE public_site_state ADD COLUMN border_color TEXT CHECK (
    border_color IS NULL
    OR (length(border_color) = 7 AND border_color GLOB
        '#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]')
);
