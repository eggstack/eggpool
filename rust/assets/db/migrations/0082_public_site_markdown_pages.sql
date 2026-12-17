-- Stores bounded operator-authored Markdown pages separately from fixed public pages.
CREATE TABLE public_site_markdown_pages (
    slug TEXT PRIMARY KEY CHECK (length(slug) <= 64),
    title TEXT NOT NULL CHECK (length(title) <= 120),
    summary TEXT NOT NULL DEFAULT '' CHECK (length(summary) <= 300),
    body TEXT NOT NULL DEFAULT '' CHECK (length(body) <= 20000),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    in_nav INTEGER NOT NULL DEFAULT 0 CHECK (in_nav IN (0, 1)),
    nav_position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_by TEXT
);

CREATE INDEX public_site_markdown_pages_nav
    ON public_site_markdown_pages (enabled, in_nav, nav_position, slug);
