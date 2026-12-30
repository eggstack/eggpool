"""Guard the operator-authored Markdown pages.

Their own store, their bounded namespace, and their closed renderer.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
CONTENT = RUST_SRC / "public_site_content.rs"
CONTENT_PERSISTENCE = RUST_SRC / "db" / "domains" / "public_site_content.rs"
MARKDOWN = RUST_SRC / "public_site_markdown.rs"
SURFACE = SERVER / "public_site.rs"
MIDDLEWARE = SERVER / "middleware.rs"
DOCS = RUST_SRC / "public_site_docs.rs"
CONSOLE = SERVER / "dashboard" / "site.rs"
CONSOLE_RENDER = SERVER / "dashboard" / "render" / "site.rs"
LAYOUT = SERVER / "dashboard" / "render" / "layout.rs"
MIGRATIONS = ROOT / "rust" / "assets" / "db" / "migrations"
FIXED_MIGRATION = MIGRATIONS / "0079_public_site_content.sql"
MARKDOWN_MIGRATION = MIGRATIONS / "0082_public_site_markdown_pages.sql"

# The fixed public page vocabulary, which an operator page never joins.
EXPECTED_PAGE_SLUGS = {
    "home",
    "stats",
    "pricing",
    "about",
    "faq",
    "terms",
    "privacy",
    "quickstart",
}

# The slugs the application route owns, so an operator page cannot shadow
# one of them.
EXPECTED_RESERVED_SLUGS = {
    "docs",
    "pages",
    "register",
    "verify",
    "recover",
    "reset",
    "invite",
    "static",
    "robots.txt",
    "sitemap.xml",
}

# The namespace the operator pages live in.
PAGE_PREFIX = "/site/pages/"

# The bounds the store and the schema agree on.
EXPECTED_MARKDOWN_BOUNDS = {
    "slug": ("MARKDOWN_PAGE_SLUG_MAX", 64),
    "title": ("MARKDOWN_PAGE_TITLE_MAX", 120),
    "summary": ("MARKDOWN_PAGE_SUMMARY_MAX", 300),
    "body": ("MARKDOWN_PAGE_BODY_MAX", 20_000),
}


def _matching_brace(source: str, opening: int) -> int | None:
    depth = 0
    in_string = False
    escaped = False
    for index in range(opening, len(source)):
        character = source[index]
        if in_string:
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == '"':
                in_string = False
            continue
        if character == '"':
            in_string = True
        elif character == "{":
            depth += 1
        elif character == "}":
            depth -= 1
            if depth == 0:
                return index
    return None


def _function_body(source: str, name: str, path: Path) -> str:
    match = re.search(rf"\bfn\s+{re.escape(name)}\s*\(", source)
    assert match is not None, f"{path.relative_to(ROOT)} must define {name}"
    opening = source.find("{", match.end())
    assert opening != -1, f"{path.relative_to(ROOT)} {name} must open its body"
    closing = _matching_brace(source, opening)
    assert closing is not None, f"{path.relative_to(ROOT)} {name} body must close"
    return source[opening + 1 : closing]


def test_the_operator_pages_live_in_their_own_table() -> None:
    """The operator pages are a separate store, not an extension of the eight.

    The fixed vocabulary carries a CHECK constraint over its slug list, so a
    shared table would mean either loosening that constraint for the eight
    fixed pages or rewriting it. A separate table leaves the fixed vocabulary
    exactly as it was.
    """
    migration = MARKDOWN_MIGRATION.read_text(encoding="utf-8")
    assert re.search(
        r"CREATE\s+TABLE\s+public_site_markdown_pages\s*\(",
        migration,
        re.IGNORECASE,
    ), f"{MARKDOWN_MIGRATION.relative_to(ROOT)} must create public_site_markdown_pages"

    # The migration adds nothing to the fixed table and drops nothing.
    for verb in ("ALTER", "DROP", "UPDATE", "INSERT"):
        assert not re.search(
            rf"\b{verb}\b[^;]*\bpublic_site_pages\b",
            migration,
            re.IGNORECASE | re.DOTALL,
        ), (
            f"{MARKDOWN_MIGRATION.relative_to(ROOT)} must not {verb} the fixed "
            "public_site_pages table"
        )

    fixed = FIXED_MIGRATION.read_text(encoding="utf-8")
    slug_check = re.search(
        r"\bslug\s+TEXT\s+PRIMARY\s+KEY\s+CHECK\s*\(\s*slug\s+IN\s*\((?P<values>[^)]*)\)\s*\)",
        fixed,
        re.IGNORECASE | re.DOTALL,
    )
    assert slug_check is not None, (
        f"{FIXED_MIGRATION.relative_to(ROOT)} must CHECK the fixed slug list"
    )
    sql_slugs = set(re.findall(r"'([^']+)'", slug_check.group("values")))
    assert sql_slugs == EXPECTED_PAGE_SLUGS, (
        f"{FIXED_MIGRATION.relative_to(ROOT)} slug CHECK must still be exactly "
        f"the eight fixed slugs; found {sorted(sql_slugs)}"
    )


def test_the_operator_table_is_not_a_documentation_table() -> None:
    """The documentation section stays compiled, and the operator pages are not it.

    An operator page may be titled "API reference" and sit beside the
    documentation, but it never becomes the documentation: the documentation
    vocabulary is code-owned and the operator's table is a different one.
    """
    stored_tables: set[str] = set()
    for migration in sorted(MIGRATIONS.glob("*.sql")):
        stored_tables.update(
            name.lower()
            for name in re.findall(
                r"CREATE\s+TABLE(?:\s+IF\s+NOT\s+EXISTS)?\s+"
                r"([A-Za-z_][A-Za-z0-9_]*)",
                migration.read_text(encoding="utf-8"),
                re.IGNORECASE,
            )
        )
    documentation_tables = sorted(name for name in stored_tables if "doc" in name)
    assert not documentation_tables, (
        "the documentation section must stay compiled; a stored table would "
        f"make it operator-editable: {documentation_tables}"
    )
    assert "public_site_markdown_pages" in stored_tables


def test_the_operator_namespace_is_bounded_to_one_segment() -> None:
    """The namespace rule names one segment, not a prefix.

    A prefix rule would make every future /site route public by accident, so
    the predicate strips the prefix and refuses a remainder that carries a
    slash or that fails the slug grammar.
    """
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    predicate = _function_body(middleware, "is_public_markdown_page_path", MIDDLEWARE)
    assert f'"{PAGE_PREFIX}"' in predicate, (
        f"{MIDDLEWARE.relative_to(ROOT)} must strip exactly {PAGE_PREFIX}"
    )
    assert "strip_prefix" in predicate, (
        f"{MIDDLEWARE.relative_to(ROOT)} must strip the namespace prefix"
    )
    assert "!slug.contains('/')" in predicate, (
        f"{MIDDLEWARE.relative_to(ROOT)} must refuse a remainder that carries a slash"
    )
    assert "is_valid_markdown_slug" in predicate, (
        f"{MIDDLEWARE.relative_to(ROOT)} must hold the remainder to the slug grammar"
    )

    # The rule is reached from the state-aware predicate, not from the
    # profile-blind list.
    public_site_path = _function_body(middleware, "is_public_site_path", MIDDLEWARE)
    assert "is_public_markdown_page_path(path)" in public_site_path, (
        f"{MIDDLEWARE.relative_to(ROOT)} is_public_site_path must carry the "
        "operator page rule"
    )
    unconditional = _function_body(middleware, "is_unconditionally_public", MIDDLEWARE)
    assert PAGE_PREFIX not in unconditional, (
        f"{MIDDLEWARE.relative_to(ROOT)} must keep the operator namespace out "
        "of the profile-blind list"
    )


def test_the_public_namespace_is_mounted_and_gated() -> None:
    """The route is mounted under the public profile and nothing else."""
    server = (SERVER / "mod.rs").read_text(encoding="utf-8")
    assert f'.route("{PAGE_PREFIX}{{slug}}"' in server, (
        f"{(SERVER / 'mod.rs').relative_to(ROOT)} must mount the operator page route"
    )
    body = server.split("pub fn build_router", 1)[-1]
    public_block = body.split("if public_site", 1)[-1]
    assert "site_markdown_page" in public_block, (
        "the operator page route must live inside the profile-gated block"
    )


def test_the_sitemap_is_built_from_the_stored_rows() -> None:
    """The sitemap reads the stored rows, so it cannot drift from them."""
    surface = SURFACE.read_text(encoding="utf-8")
    sitemap = _function_body(surface, "sitemap_paths", SURFACE)
    assert "site.operator_pages" in sitemap, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must read the stored rows"
    )
    assert "operator_page_path" in sitemap, (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must build the path from the slug"
    )
    # The sitemap may not carry a second literal list of the operator's pages.
    assert not re.search(r'"/site/pages/[a-z-]+"', sitemap), (
        f"{SURFACE.relative_to(ROOT)} sitemap_paths must not carry a literal "
        "list of operator pages"
    )


def test_an_operator_page_never_enters_the_documentation_index() -> None:
    """The documentation index is compiled; an operator page never joins it."""
    docs = DOCS.read_text(encoding="utf-8")
    topics = re.search(
        r"\bDOC_TOPICS\s*:\s*\[DocTopic;\s*\d+\]\s*=\s*\[(?P<values>.*?)\n\];",
        docs,
        re.DOTALL,
    )
    assert topics is not None, f"{DOCS.relative_to(ROOT)} must define DOC_TOPICS"
    slugs = re.findall(r'\bslug:\s*"([^"]+)"', topics.group("values"))
    assert "pages" not in slugs, (
        "the documentation vocabulary must not gain an operator page topic"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    index = _function_body(surface, "render_docs_index", SURFACE)
    assert "DOC_TOPICS" in index, (
        f"{SURFACE.relative_to(ROOT)} the documentation index must be compiled "
        "from the code-owned vocabulary"
    )
    assert "operator" not in index.lower(), (
        f"{SURFACE.relative_to(ROOT)} the documentation index must not read "
        "the operator's stored rows"
    )


def test_the_slug_grammar_and_the_reserved_vocabulary_are_fixed() -> None:
    """A slug is lower-case kebab-case, and the application's own slugs are taken."""
    content = CONTENT.read_text(encoding="utf-8")
    grammar = _function_body(content, "is_valid_markdown_slug", CONTENT)
    assert "MARKDOWN_PAGE_SLUG_MAX" in grammar, (
        f"{CONTENT.relative_to(ROOT)} the slug grammar must be bounded by the "
        "stored maximum"
    )
    for byte_range in ("b'a'..=b'z'", "b'0'..=b'9'", "b'-'"):
        assert byte_range in grammar, (
            f"{CONTENT.relative_to(ROOT)} the slug grammar must accept {byte_range}"
        )
    assert "b'_'" not in grammar, (
        f"{CONTENT.relative_to(ROOT)} the slug grammar must not accept an underscore"
    )

    reserved = _function_body(content, "is_reserved_markdown_slug", CONTENT)
    for slug in EXPECTED_RESERVED_SLUGS:
        assert f'"{slug}"' in reserved, (
            f"{CONTENT.relative_to(ROOT)} must reserve {slug!r} for the "
            "application's own routes"
        )
    assert "PAGE_SLUGS.contains" in reserved, (
        f"{CONTENT.relative_to(ROOT)} must reserve the fixed page vocabulary"
    )


def test_the_stored_bounds_match_the_schema() -> None:
    """The Rust bound and the SQL bound are the same number."""
    content = CONTENT.read_text(encoding="utf-8")
    migration = MARKDOWN_MIGRATION.read_text(encoding="utf-8")
    for field, (constant, expected) in EXPECTED_MARKDOWN_BOUNDS.items():
        match = re.search(
            rf"\b{re.escape(constant)}\s*:\s*usize\s*=\s*([0-9][0-9_]*)\s*;",
            content,
        )
        assert match is not None, f"{CONTENT.relative_to(ROOT)} must define {constant}"
        rust_value = int(match.group(1).replace("_", ""))
        assert rust_value == expected, (
            f"{CONTENT.relative_to(ROOT)} {constant} is {rust_value}, "
            f"expected {expected}"
        )

        column = re.search(
            rf"\b{re.escape(field)}\s+TEXT[^,]*?CHECK\s*\(\s*length\s*\(\s*"
            rf"{re.escape(field)}\s*\)\s*<=\s*(?P<maximum>[0-9]+)\s*\)",
            migration,
            re.IGNORECASE | re.DOTALL,
        )
        assert column is not None, (
            f"{MARKDOWN_MIGRATION.relative_to(ROOT)} must bound {field}"
        )
        sql_value = int(column.group("maximum"))
        assert sql_value == expected, (
            f"{MARKDOWN_MIGRATION.relative_to(ROOT)} {field} is bounded at "
            f"{sql_value}, expected {expected}"
        )


def test_the_navigation_is_capped_and_the_read_is_bounded() -> None:
    """The navigation shows at most eight pages, and the read is bounded too."""
    content = CONTENT.read_text(encoding="utf-8")
    match = re.search(
        r"\bMARKDOWN_PAGE_NAV_LIMIT\s*:\s*usize\s*=\s*([0-9][0-9_]*)\s*;",
        content,
    )
    assert match is not None, (
        f"{CONTENT.relative_to(ROOT)} must define MARKDOWN_PAGE_NAV_LIMIT"
    )
    assert int(match.group(1).replace("_", "")) == 8, (
        "the navigation shows at most eight operator pages"
    )

    limit = re.search(
        r"\bMARKDOWN_PAGE_LIMIT\s*:\s*usize\s*=\s*([0-9][0-9_]*)\s*;",
        content,
    )
    assert limit is not None, (
        f"{CONTENT.relative_to(ROOT)} must define MARKDOWN_PAGE_LIMIT"
    )
    assert int(limit.group(1).replace("_", "")) >= 8, (
        "the instance keeps more pages than the navigation shows"
    )

    surface = SURFACE.read_text(encoding="utf-8")
    nav = _function_body(surface, "operator_nav_pages", SURFACE)
    assert "MARKDOWN_PAGE_NAV_LIMIT" in nav, (
        f"{SURFACE.relative_to(ROOT)} the navigation must apply the cap"
    )
    assert "page.enabled && page.in_nav" in nav, (
        f"{SURFACE.relative_to(ROOT)} the navigation must show published pages only"
    )

    persistence = CONTENT_PERSISTENCE.read_text(encoding="utf-8")
    read = _function_body(
        persistence, "read_markdown_page_summaries_on_connection", CONTENT_PERSISTENCE
    )
    assert "LIMIT" in read.upper(), (
        f"{CONTENT.relative_to(ROOT)} the summary read must be bounded in SQL"
    )
    assert "body" not in read, (
        f"{CONTENT.relative_to(ROOT)} the summary read must not read the body"
    )
    wrapper = _function_body(content, "read_markdown_page_summaries", CONTENT)
    assert (
        "db::domains::public_site_content::read_markdown_page_summaries(database)"
        in wrapper
    ), f"{CONTENT.relative_to(ROOT)} must delegate through the typed persistence owner"


def test_the_markdown_renderer_is_closed() -> None:
    """The renderer escapes raw HTML and refuses an unsafe URL."""
    markdown = MARKDOWN.read_text(encoding="utf-8")
    # The module's own tests quote a script to prove it is escaped, so the
    # guard reads the implementation rather than the whole file.
    implementation = markdown.split("#[cfg(test)]", 1)[0]
    assert "<script" not in implementation.lower(), (
        f"{MARKDOWN.relative_to(ROOT)} must not carry a script vector"
    )

    # The destination is an allowlist, not a denylist: only http, https,
    # mailto, a fragment, and a relative path are rendered as an anchor, and
    # every other scheme is refused. A javascript: or data: URL is therefore
    # refused by the scheme rule rather than by naming it.
    href = _function_body(markdown, "safe_href", MARKDOWN)
    assert "is_protocol_relative(href)" in href, (
        f"{MARKDOWN.relative_to(ROOT)} must refuse a protocol-relative URL"
    )
    for scheme in ('starts_with("http://")', 'starts_with("https://")'):
        assert scheme in href, (
            f"{MARKDOWN.relative_to(ROOT)} must allow {scheme} and nothing else"
        )
    assert 'starts_with("mailto:")' in href, (
        f"{MARKDOWN.relative_to(ROOT)} must allow a mailto: URL"
    )
    assert "is_scheme(scheme)" in href and "return None" in href, (
        f"{MARKDOWN.relative_to(ROOT)} must refuse every scheme outside the allowlist"
    )

    # The public policy admits this origin's own images only, so an image
    # keeps a same-origin path and refuses a scheme-bearing source.
    src = _function_body(markdown, "safe_src", MARKDOWN)
    assert "is_protocol_relative(src)" in src, (
        f"{MARKDOWN.relative_to(ROOT)} must refuse a protocol-relative image"
    )
    predicate = _function_body(markdown, "is_protocol_relative", MARKDOWN)
    separator_pair = "Some(b'/' | b'\\\\')"
    assert predicate.count(separator_pair) == 2, (
        f"{MARKDOWN.relative_to(ROOT)} must refuse slash and backslash "
        "protocol-relative forms"
    )
    assert "is_scheme(scheme)" in src and "return None" in src, (
        f"{MARKDOWN.relative_to(ROOT)} must refuse a scheme-bearing image source"
    )

    # The renderer's inline text is escaped rather than passed through.
    assert "escape_text" in markdown, f"{MARKDOWN.relative_to(ROOT)} must escape text"
    closed = re.search(r"\bCLOSED_TAGS\s*:\s*\[&str;\s*\d+\]", markdown)
    assert closed is not None, (
        f"{MARKDOWN.relative_to(ROOT)} must define the closed tag list"
    )


def test_the_console_offers_the_editor_and_the_preview() -> None:
    """The console exposes the list, the editor, the save, the delete, and
    the preview."""
    server = (SERVER / "mod.rs").read_text(encoding="utf-8")
    for path in (
        "/admin/site/pages",
        "/admin/site/pages/edit",
        "/admin/site/pages/save",
        "/admin/site/pages/delete",
        "/admin/site/pages/preview",
    ):
        assert f'"{path}"' in server, (
            f"{(SERVER / 'mod.rs').relative_to(ROOT)} must mount {path}"
        )

    layout = LAYOUT.read_text(encoding="utf-8")
    assert '"site-pages"' in layout, (
        f"{LAYOUT.relative_to(ROOT)} must carry the public pages entry"
    )

    render = CONSOLE_RENDER.read_text(encoding="utf-8")
    assert "render_site_pages_admin" in render, (
        f"{CONSOLE_RENDER.relative_to(ROOT)} must render the page list"
    )
    assert "render_site_page_editor" in render, (
        f"{CONSOLE_RENDER.relative_to(ROOT)} must render the editor"
    )
    assert 'formaction="/admin/site/pages/preview"' in render, (
        f"{CONSOLE_RENDER.relative_to(ROOT)} must offer the draft preview "
        "without a script"
    )

    console = CONSOLE.read_text(encoding="utf-8")
    for name in (
        "site_pages_page",
        "site_page_editor",
        "save_markdown_page",
        "remove_markdown_page",
        "preview_markdown_page",
    ):
        assert f"fn {name}" in console, (
            f"{CONSOLE.relative_to(ROOT)} must define {name}"
        )
