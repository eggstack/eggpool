"""Guard the public site surface: its two gates, its rows, and its vocabulary."""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
BRANDING = RUST_SRC / "public_site.rs"
SURFACE = SERVER / "public_site.rs"
MIDDLEWARE = SERVER / "middleware.rs"
POLICY = RUST_SRC / "config_reload_policy.rs"
CONTENT = RUST_SRC / "public_site_content.rs"
CONTENT_PERSISTENCE = RUST_SRC / "db" / "domains" / "public_site_content.rs"
CONFIG = RUST_SRC / "config.rs"
MIGRATION = (
    ROOT / "rust" / "assets" / "db" / "migrations" / "0079_public_site_content.sql"
)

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

# The expected value is the single source of truth for the Rust and SQL sides.
EXPECTED_BOUNDS = {
    "brand_name": (
        120,
        CONFIG,
        "PUBLIC_SITE_BRAND_NAME_MAX",
        "public_site_state",
        "brand_name",
    ),
    "tagline": (200, CONFIG, "PUBLIC_SITE_TAGLINE_MAX", "public_site_state", "tagline"),
    "intro": (2000, CONFIG, "PUBLIC_SITE_INTRO_MAX", "public_site_state", "intro"),
    "pricing_copy": (
        4000,
        CONFIG,
        "PUBLIC_SITE_PRICING_COPY_MAX",
        "public_site_state",
        "pricing_copy",
    ),
    "currency_label": (
        8,
        CONTENT,
        "MAX_CURRENCY_LABEL_CHARS",
        "public_site_state",
        "currency_label",
    ),
    "terms_url": (2048, CONTENT, "MAX_URL_CHARS", "public_site_state", "terms_url"),
    "privacy_url": (2048, CONTENT, "MAX_URL_CHARS", "public_site_state", "privacy_url"),
    "page_title": (120, CONTENT, "MAX_PAGE_TITLE_CHARS", "public_site_pages", "title"),
    "page_subtitle": (
        300,
        CONTENT,
        "MAX_PAGE_SUBTITLE_CHARS",
        "public_site_pages",
        "subtitle",
    ),
    "page_body": (4000, CONTENT, "MAX_PAGE_BODY_CHARS", "public_site_pages", "body"),
}

DOCS_MODULE = RUST_SRC / "public_site_docs.rs"
RESPONSE = SERVER / "dashboard" / "response.rs"
MIGRATIONS = ROOT / "rust" / "assets" / "db" / "migrations"

# The code-owned documentation vocabulary, in navigation order.
EXPECTED_DOC_TOPICS = (
    "quickstart",
    "api",
    "clients",
    "models",
    "limits",
    "troubleshooting",
)

# The seven public documentation paths: the index and one path per topic.
EXPECTED_DOC_PATHS = ("/site/docs",) + tuple(
    f"/site/docs/{slug}" for slug in EXPECTED_DOC_TOPICS
)

OPERATOR_PUBLIC_LITERALS = ("public-invited", "public-paid")

PUBLIC_SITE_LEAVES = (
    "accent_color",
    "assets_dir",
    "brand_name",
    "intro",
    "primary_color",
    "pricing_copy",
    "privacy_url",
    "tagline",
    "terms_url",
)


def test_the_public_site_is_not_in_the_profile_blind_public_list() -> None:
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    block = middleware.split("fn is_unconditionally_public", 1)[-1].split("}", 1)[0]
    assert '"/site"' not in block, (
        "/site must not enter the profile-blind unconditional-public list"
    )
    assert "fn is_public_site_path" in middleware, (
        "the public site needs its own state-aware path predicate"
    )


# The access state is read either by its own call or, on the request
# path, inside the fused credential acquisition. Either form is a read of the
# access state, and the gate must precede whichever one carries it.
ACCESS_STATE_READ_MARKERS = (
    "crate::identity::access_state(&state.database)",
    "crate::identity::access_state_and_principal(",
)


def test_the_public_surface_is_gated_before_the_access_state_read() -> None:
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    body = middleware.split("pub(super) async fn authenticate", 1)[-1]
    early = body.find("is_public_site_path(&path)")
    positions = [
        body.find(marker)
        for marker in ACCESS_STATE_READ_MARKERS
        if body.find(marker) != -1
    ]
    assert early != -1, "authenticate must return early for a public site path"
    assert positions, "authenticate must still read the access state"
    assert early < min(positions), (
        "the public site early return must precede the access-state read"
    )
    assert "state.server.deployment_profile.is_operator_public()" in body, (
        "the public site gate must be profile-aware"
    )


def test_the_mount_is_profile_gated() -> None:
    server = (SERVER / "mod.rs").read_text(encoding="utf-8")
    body = server.split("pub fn build_router", 1)[-1]
    assert "state.server.deployment_profile.is_operator_public()" in body, (
        "the router must gate the public site on the deployment profile"
    )
    assert '"/site"' in body and '"/site/pricing"' in body


def test_every_public_site_leaf_is_restart_required() -> None:
    policy = POLICY.read_text(encoding="utf-8")
    for leaf in PUBLIC_SITE_LEAVES:
        assert re.search(
            rf'"public_site\.{leaf}",\s*ReloadDisposition::RestartRequired', policy
        ), f"public_site.{leaf} must be classified RestartRequired"
    assert policy.count("public_site.") == len(PUBLIC_SITE_LEAVES), (
        "the public site must not grow a second key list"
    )


def test_no_profile_literal_leaves_the_profile_owner() -> None:
    for path in (BRANDING, SURFACE):
        text = path.read_text(encoding="utf-8")
        for literal in OPERATOR_PUBLIC_LITERALS:
            assert literal not in text, (
                f"{path.relative_to(ROOT).as_posix()} repeats the profile literal "
                f"{literal!r}"
            )
        assert "DeploymentProfile::Local" not in text, (
            f"{path.relative_to(ROOT).as_posix()} must use is_operator_public()"
        )


def test_the_public_site_is_a_snapshot_of_published_generation_data() -> None:
    generation = (RUST_SRC / "runtime_lifecycle" / "generation.rs").read_text(
        encoding="utf-8"
    )
    assert "pub fn public_site(&self)" in generation, (
        "the generation must expose the branding snapshot"
    )
    assert "crate::public_site::resolve(&config, deployment_profile)" in generation, (
        "the factory must resolve the branding exactly once"
    )
    assert generation.count("crate::public_site::resolve(") == 1, (
        "there must be exactly one branding resolution implementation"
    )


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


def _rust_bound(path: Path, field: str, constant: str) -> int:
    source = path.read_text(encoding="utf-8")
    match = re.search(
        rf"\b{re.escape(constant)}\s*:\s*usize\s*=\s*([0-9][0-9_]*)\s*;",
        source,
    )
    assert match is not None, (
        f"{path.relative_to(ROOT)} must define the Rust bound for {field} as {constant}"
    )
    return int(match.group(1).replace("_", ""))


def _sql_table_body(source: str, table: str) -> str:
    match = re.search(
        rf"\bCREATE\s+TABLE\s+{re.escape(table)}\s*\((?P<body>.*?)\n\);",
        source,
        re.IGNORECASE | re.DOTALL,
    )
    assert match is not None, (
        f"{MIGRATION.relative_to(ROOT)} must define {table} "
        "for stored public site fields"
    )
    return match.group("body")


def _sql_bound(source: str, field: str, table: str) -> int:
    table_body = _sql_table_body(source, table)
    match = re.search(
        rf"\blength\s*\(\s*{re.escape(field)}\s*\)\s*"
        r"(?:<=\s*(?P<maximum>[0-9]+)|BETWEEN\s+1\s+AND\s+(?P<range>[0-9]+))",
        table_body,
        re.IGNORECASE,
    )
    assert match is not None, (
        f"{MIGRATION.relative_to(ROOT)} must define a length bound for {table}.{field}"
    )
    return int(match.group("maximum") or match.group("range"))


def test_public_site_page_vocabulary_matches_the_migration() -> None:
    content = CONTENT.read_text(encoding="utf-8")
    slugs = re.search(
        r"\bPAGE_SLUGS\s*:\s*\[&str;\s*\d+\]\s*=\s*\[(?P<values>.*?)\];",
        content,
        re.DOTALL,
    )
    assert slugs is not None, f"{CONTENT.relative_to(ROOT)} must define PAGE_SLUGS"
    rust_slugs = re.findall(r'"([a-z]+)"', slugs.group("values"))
    assert len(rust_slugs) == 8 and set(rust_slugs) == EXPECTED_PAGE_SLUGS, (
        f"{CONTENT.relative_to(ROOT)} PAGE_SLUGS must be exactly "
        "the eight fixed slugs; "
        f"found {rust_slugs}"
    )

    migration = MIGRATION.read_text(encoding="utf-8")
    slug_check = re.search(
        r"\bslug\s+TEXT\s+PRIMARY\s+KEY\s+CHECK\s*\(\s*slug\s+IN\s*\((?P<values>[^)]*)\)\s*\)",
        migration,
        re.IGNORECASE | re.DOTALL,
    )
    assert slug_check is not None, (
        f"{MIGRATION.relative_to(ROOT)} must CHECK the "
        "fixed public_site_pages slug list"
    )
    sql_slugs = re.findall(r"'([^']+)'", slug_check.group("values"))
    assert len(sql_slugs) == 8 and set(sql_slugs) == EXPECTED_PAGE_SLUGS, (
        f"{MIGRATION.relative_to(ROOT)} slug CHECK must match "
        f"{CONTENT.relative_to(ROOT)}; "
        f"found {sql_slugs}"
    )


def test_public_site_stored_field_bounds_match_rust_and_sql() -> None:
    migration = MIGRATION.read_text(encoding="utf-8")
    for field, (
        expected,
        rust_path,
        rust_constant,
        table,
        sql_field,
    ) in EXPECTED_BOUNDS.items():
        rust_value = _rust_bound(rust_path, field, rust_constant)
        assert rust_value == expected, (
            f"{rust_path.relative_to(ROOT)} Rust bound for {field} is {rust_value}, "
            f"expected {expected}"
        )
        sql_value = _sql_bound(migration, sql_field, table)
        assert sql_value == expected, (
            f"{MIGRATION.relative_to(ROOT)} SQL bound for {field} "
            f"({table}.{sql_field}) "
            f"is {sql_value}, expected {expected}"
        )


def test_public_plan_listing_column_is_hidden_by_default_and_bounded() -> None:
    migration = MIGRATION.read_text(encoding="utf-8")
    assert re.search(
        r"ALTER\s+TABLE\s+commercial_plans\s+ADD\s+COLUMN\s+listed_publicly\s+"
        r"INTEGER\s+NOT\s+NULL\s+DEFAULT\s+0\s+CHECK\s*\(\s*"
        r"listed_publicly\s+IN\s*\(\s*0\s*,\s*1\s*\)\s*\)",
        migration,
        re.IGNORECASE | re.DOTALL,
    ), (
        f"{MIGRATION.relative_to(ROOT)} listed_publicly must be NOT NULL DEFAULT 0 "
        "with CHECK (listed_publicly IN (0, 1))"
    )


def test_public_site_content_writes_are_audited() -> None:
    content = CONTENT_PERSISTENCE.read_text(encoding="utf-8")
    for name in ("write_state", "write_page", "set_plan_listed"):
        body = _function_body(content, name, CONTENT_PERSISTENCE)
        assert re.search(
            r"\bINSERT\s+INTO\s+user_admin_audit\b", body, re.IGNORECASE
        ), (
            f"{CONTENT_PERSISTENCE.relative_to(ROOT)} {name} must insert "
            "user_admin_audit in the write transaction"
        )


def test_public_stats_page_guards_the_cached_projection_with_the_stored_switch() -> (
    None
):
    source = SURFACE.read_text(encoding="utf-8")
    if re.search(r"\basync\s+fn\s+site_stats\b", source) is None:
        pytest.skip(
            f"{SURFACE.relative_to(ROOT)} site_stats handler is still being added"
        )

    body = _function_body(source, "site_stats", SURFACE)
    cached = re.search(r"public_stats::cached_for_period\s*\(", body)
    assert cached is not None, (
        f"{SURFACE.relative_to(ROOT)} site_stats must read "
        "the selected-period stats cache"
    )

    # This source-shape check assumes the stored flag is tested in an if branch
    # that encloses the cache call, or a disabled-flag early return precedes it.
    guarded = False
    for match in re.finditer(
        r"\bif\s+(?P<condition>[^{}]*\bstats_enabled\b[^{}]*)\{", body, re.DOTALL
    ):
        condition = match.group("condition")
        opening = match.end() - 1
        closing = _matching_brace(body, opening)
        if closing is None:
            continue
        branch = body[opening + 1 : closing]
        is_negated = re.search(r"!\s*[\s\S]*\bstats_enabled\b", condition) is not None
        if not is_negated and re.search(
            r"public_stats::cached_for_period\s*\(", branch
        ):
            guarded = True
            break
        if is_negated and re.search(r"\breturn\b", branch) and cached.start() > closing:
            guarded = True
            break
    assert guarded, (
        f"{SURFACE.relative_to(ROOT)} site_stats must guard "
        "public_stats::cached_for_period with the stored stats_enabled flag"
    )


def test_the_documentation_vocabulary_is_compiled_and_not_stored() -> None:
    """The documentation section is code-owned, so it is never a stored page.

    A stored topic would let an operator publish guidance that contradicts the
    instance's own contract, so the vocabulary ships in the binary and no
    migration creates a table for it.
    """
    docs = DOCS_MODULE.read_text(encoding="utf-8")
    topics = re.search(
        r"\bDOC_TOPICS\s*:\s*\[DocTopic;\s*\d+\]\s*=\s*\[(?P<values>.*?)\n\];",
        docs,
        re.DOTALL,
    )
    assert topics is not None, f"{DOCS_MODULE.relative_to(ROOT)} must define DOC_TOPICS"
    slugs = re.findall(r'\bslug:\s*"([^"]+)"', topics.group("values"))
    assert slugs == list(EXPECTED_DOC_TOPICS), (
        f"{DOCS_MODULE.relative_to(ROOT)} must define the fixed documentation "
        f"vocabulary in navigation order; found {slugs}"
    )
    # The renderer reads the compiled copy, so the text ships in the binary
    # instead of being read from the database on every request.
    assert re.search(
        r"\bstatic\s+DOC_TOPIC_STORAGE\s*:\s*\[DocTopic;\s*\d+\]\s*=\s*DOC_TOPICS\s*;",
        docs,
    ), (
        f"{DOCS_MODULE.relative_to(ROOT)} must hold the compiled topic copy the "
        "renderer reads"
    )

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


def test_every_documentation_route_is_an_exact_public_path() -> None:
    """The seven documentation paths are exact literals in the public predicate.

    A prefix rule would make every future /site route public by accident, so
    the vocabulary is listed path by path and an unknown topic slug is not a
    public path at all.
    """
    server = (SERVER / "mod.rs").read_text(encoding="utf-8")
    routes = re.findall(r'\.route\(\s*"(?P<path>/site/docs[^"]*)"', server)
    assert routes == list(EXPECTED_DOC_PATHS), (
        f"{(SERVER / 'mod.rs').relative_to(ROOT)} must mount exactly the seven "
        f"documentation paths; found {routes}"
    )

    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    predicate = _function_body(middleware, "is_public_site_path", MIDDLEWARE)
    literals = re.findall(r'\bpath\s*==\s*"(?P<path>/site/docs[^"]*)"', predicate)
    assert literals == list(EXPECTED_DOC_PATHS), (
        f"{MIDDLEWARE.relative_to(ROOT)} is_public_site_path must name exactly the "
        f"documentation paths; found {literals}"
    )

    # The profile-blind list cannot express the deployment profile, so no
    # documentation path may enter it.
    unconditional = _function_body(middleware, "is_unconditionally_public", MIDDLEWARE)
    assert "/site" not in unconditional, (
        f"{MIDDLEWARE.relative_to(ROOT)} must keep /site out of the profile-blind list"
    )


def test_the_route_topology_names_every_documentation_path() -> None:
    """The review index's route topology lists the documentation paths."""
    overview = (ROOT / "architecture" / "overview.md").read_text(encoding="utf-8")
    paragraph = re.search(
        r"^Route topology[^\n]*:.*?(?=\n\n)", overview, re.MULTILINE | re.DOTALL
    )
    assert paragraph is not None, (
        "architecture/overview.md must contain the route topology paragraph"
    )
    documented = set(re.findall(r"`(/[^`\s]*)`", paragraph.group(0)))
    missing = [path for path in EXPECTED_DOC_PATHS if path not in documented]
    assert not missing, (
        "architecture/overview.md route topology is missing documentation "
        f"paths: {missing}"
    )


def test_the_public_pages_carry_the_public_policy_and_no_script() -> None:
    """The public surface is server-rendered, so it runs no script."""
    policy = RESPONSE.read_text(encoding="utf-8")
    match = re.search(r'\bconst\s+PUBLIC_CSP\s*:\s*&str\s*=\s*"(?P<csp>[^"]+)"', policy)
    assert match is not None, (
        f"{RESPONSE.relative_to(ROOT)} must define the public content security policy"
    )
    csp = match.group("csp")
    assert "default-src 'none'" in csp, (
        "the public policy must refuse every source by default"
    )
    assert "script-src" not in csp, "the public policy must not allow a script source"
    assert "style-src 'unsafe-inline'" in csp, (
        "the public policy must allow the inline stylesheet the page carries"
    )
    assert "frame-ancestors 'none'" in csp, "the public policy must refuse framing"

    # The renderer emits no script and no third-party asset: the statistics
    # chart is inline SVG rather than a chart library.
    surface = SURFACE.read_text(encoding="utf-8")
    for vector in (
        "<script",
        "javascript:",
        "onerror=",
        "onclick=",
        "onload=",
        "<iframe",
        "<object",
        "<embed",
    ):
        assert vector not in surface.lower(), (
            f"{SURFACE.relative_to(ROOT)} must not carry the script vector {vector!r}"
        )
    chart = _function_body(surface, "build_stats_chart", SURFACE)
    assert '<svg class="site-chart"' in chart, (
        f"{SURFACE.relative_to(ROOT)} must draw the statistics chart as inline SVG"
    )
