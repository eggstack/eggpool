"""Guard the operator-settable public appearance and the design system.

ADR-0021 makes the public appearance operator-stored state on the public
site singleton and gives the public surface a code-owned design system.
ADR-0026 replaces that system's pixel geometry with a precision one: quiet
surfaces, hairline rules, and one scarce raised tier. These checks keep the
appearance on the one store it belongs to, keep every stored colour inside
the same readability derivation the theme's own colours go through, and keep
the motion out of the way of a visitor who asked for reduced motion.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
BRANDING = RUST_SRC / "public_site.rs"
SURFACE = SERVER / "public_site.rs"
THEME = RUST_SRC / "theme.rs"
CONTENT = RUST_SRC / "public_site_content.rs"
DASHBOARD_SITE = SERVER / "dashboard" / "site.rs"
DASHBOARD_RENDER = SERVER / "dashboard" / "render" / "site.rs"
MIGRATIONS = ROOT / "rust" / "assets" / "db" / "migrations"
APPEARANCE_MIGRATION = MIGRATIONS / "0080_public_site_appearance.sql"

# The palette roles an operator can set, and the column that carries each one.
APPEARANCE_COLUMNS = (
    "page_color",
    "surface_color",
    "surface_alt_color",
    "text_color",
    "muted_color",
    "border_color",
)

# The two branding colours predate this milestone and keep their configured
# baseline, so they are not new columns.
EXISTING_COLUMNS = ("primary_color", "accent_color")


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


def _media_block(source: str, marker: str) -> str:
    index = source.find(marker)
    assert index != -1, f"the stylesheet must carry {marker}"
    opening = source.find("{", index)
    assert opening != -1, f"{marker} must open a block"
    closing = _matching_brace(source, opening)
    assert closing is not None, f"{marker} must close its block"
    return source[opening + 1 : closing]


def test_the_appearance_migration_alters_the_public_site_singleton() -> None:
    """The appearance belongs on the row the public site content already uses."""
    assert APPEARANCE_MIGRATION.exists(), (
        f"{APPEARANCE_MIGRATION.relative_to(ROOT)} must exist: the appearance "
        "is stored state"
    )
    sql = APPEARANCE_MIGRATION.read_text(encoding="utf-8")
    assert re.search(
        r"ALTER\s+TABLE\s+public_site_state\s+ADD\s+COLUMN\s+theme\s+TEXT",
        sql,
        re.IGNORECASE,
    ), (
        f"{APPEARANCE_MIGRATION.relative_to(ROOT)} must add the theme column "
        "to the public site singleton"
    )
    for column in APPEARANCE_COLUMNS:
        assert re.search(
            rf"ALTER\s+TABLE\s+public_site_state\s+ADD\s+COLUMN\s+{column}\s+TEXT",
            sql,
            re.IGNORECASE,
        ), (
            f"{APPEARANCE_MIGRATION.relative_to(ROOT)} must add the "
            f"{column} column to the public site singleton"
        )
    # No second appearance store.
    created = re.findall(
        r"CREATE\s+TABLE(?:\s+IF\s+NOT\s+EXISTS)?\s+([A-Za-z_][A-Za-z0-9_]*)",
        sql,
        re.IGNORECASE,
    )
    assert not created, (
        f"{APPEARANCE_MIGRATION.relative_to(ROOT)} must not create a table; "
        f"the appearance is a set of columns: {created}"
    )


def test_the_appearance_columns_are_bounded_and_checked() -> None:
    """A stored colour is either empty or a colour, never a fragment."""
    sql = APPEARANCE_MIGRATION.read_text(encoding="utf-8")
    for column in APPEARANCE_COLUMNS:
        match = re.search(
            rf"ADD\s+COLUMN\s+{column}\s+TEXT\s+CHECK\s*\((?P<body>.*?)\n\s*\);",
            sql,
            re.IGNORECASE | re.DOTALL,
        )
        assert match is not None, (
            f"{APPEARANCE_MIGRATION.relative_to(ROOT)} must CHECK the {column} column"
        )
        body = match.group("body")
        assert "IS NULL" in body.upper(), (
            f"the {column} column must allow an absent value, which is the "
            "instruction to inherit"
        )
        assert "GLOB" in body.upper(), (
            f"the {column} column must check the colour shape"
        )
        assert re.search(r"\#\[0-9a-fA-F\]", body), (
            f"the {column} column must check a #rrggbb colour"
        )
    theme = re.search(
        r"ADD\s+COLUMN\s+theme\s+TEXT\s+CHECK\s*\((?P<body>.*?)\);",
        sql,
        re.IGNORECASE | re.DOTALL,
    )
    assert theme is not None, (
        f"{APPEARANCE_MIGRATION.relative_to(ROOT)} must CHECK the theme column"
    )
    assert re.search(
        r"length\s*\(\s*theme\s*\)\s+BETWEEN\s+1\s+AND\s+(?P<maximum>[0-9]+)",
        theme.group("body"),
        re.IGNORECASE,
    ), "the theme column must be bounded"


def test_the_theme_module_owns_the_appearance_projection() -> None:
    """One module owns the palette, and the operator's colours feed it."""
    theme = THEME.read_text(encoding="utf-8")
    assert re.search(r"pub\s+struct\s+PublicPaletteOverrides\s*\{", theme), (
        "the theme module must define the operator's role overrides"
    )
    for role in (
        "page",
        "surface",
        "surface_alt",
        "text",
        "muted",
        "border",
        "primary",
        "accent",
    ):
        assert re.search(rf"pub\s+{role}\s*:\s*String", theme), (
            f"the overrides must carry the {role} role"
        )
    assert re.search(
        r"pub(?:\s*\([^)]*\))?\s+fn\s+public_palette\s*\(\s*\n?\s*theme_name:",
        theme,
    ), "the projection must take the theme name"
    assert re.search(
        r"pub(?:\s*\([^)]*\))?\s+fn\s+resolve_public_theme(?:<[^>]*>)?\s*\(",
        theme,
    ), "the theme module must own the public theme resolution"
    # Three stored states: the code-owned public default, the console alias,
    # and a bundled theme. ADR-0022 supersedes the inheritance rule that made
    # the console's theme the default for every instance.
    body = theme.split("fn resolve_public_theme", 1)[-1].split("\n}\n", 1)[0]
    assert "THEME_NAMES.contains" in body, (
        "the resolution must accept only a bundled theme"
    )
    assert "PUBLIC_CONSOLE_THEME_ALIAS" in body, (
        "the console match must be an explicit stored state"
    )
    assert "PUBLIC_DEFAULT_PALETTE" in body, (
        "an absent stored theme must resolve to the code-owned public default"
    )
    assert "fn default_public_palette(" in theme, (
        "the public default palette must be code-owned"
    )


def test_the_public_surface_resolves_the_stored_appearance_per_request() -> None:
    """The appearance is read per request, so it is live."""
    surface = SURFACE.read_text(encoding="utf-8")
    assert "resolve_public_theme(" in surface, (
        "the public surface must resolve the stored theme"
    )
    assert "appearance_overrides(" in surface, (
        "the public surface must apply the operator's stored colours"
    )
    content = CONTENT.read_text(encoding="utf-8")
    assert "pub fn appearance_overrides(" in content, (
        "the stored state must project onto the palette's roles"
    )


def test_the_console_editor_offers_the_theme_and_the_colours() -> None:
    """The operator sets the appearance from the site editor."""
    form = DASHBOARD_SITE.read_text(encoding="utf-8")
    assert re.search(r"^\s*theme:\s*Option<String>,", form, re.MULTILINE), (
        "the site editor form must carry the theme field"
    )
    for column in APPEARANCE_COLUMNS:
        assert re.search(rf"^\s*{column}:\s*Option<String>,", form, re.MULTILINE), (
            f"the site editor form must carry the {column} field"
        )

    render = DASHBOARD_RENDER.read_text(encoding="utf-8")
    assert "fn theme_select(" in render, "the editor must offer a theme picker"
    assert "crate::theme::THEME_NAMES" in render, (
        "the theme picker must offer the bundled catalogue"
    )
    assert "Public default" in render, (
        "the theme picker must offer the code-owned public default explicitly"
    )
    assert "Match the console theme" in render, (
        "the theme picker must offer the console match as an explicit choice"
    )
    for column in APPEARANCE_COLUMNS:
        assert f'"{column}"' in render, f"the editor must render a field for {column}"


def test_the_public_stylesheet_is_a_palette_driven_precision_design_system() -> None:
    """The aesthetic is carried by geometry, so it works in every theme."""
    css = BRANDING.read_text(encoding="utf-8")
    assert "prefers-color-scheme" not in css, (
        "the operating-system colour preference is not a palette source"
    )
    # ADR-0026 retires the pixel register: the canvas carries no wallpaper,
    # the corners are rounded, and the border unit is gone.
    assert "--site-pixel" not in css, "the pixel border unit is retired"
    assert "background-size:16px 16px" not in css, "the stepped canvas grid is retired"
    assert "linear-gradient(var(--site-grid)" not in css, (
        "the grid wallpaper is retired"
    )
    assert "--site-grid" not in css, "the grid colour is retired"
    assert "--site-bevel" not in css, "the pixel bevel is retired"
    for token in (
        "--site-radius-sm:",
        "--site-radius:",
        "--site-radius-lg:",
        "--site-step:",
        "--site-rhythm:",
    ):
        assert token in css, f"the precision design system must declare {token}"
    theme = THEME.read_text(encoding="utf-8")
    assert "--site-shadow:0 18px 44px -28px" in theme, (
        "the ambient shadow must be a soft blur rather than a hard offset"
    )
    assert "--site-raise:0 1px 2px" in theme, (
        "the raised tier must be a soft blur rather than a hard offset"
    )
    assert "--site-pixel" not in theme, "the pixel border unit is retired"
    surface = SURFACE.read_text(encoding="utf-8")
    # The Rust source spells these attributes with escaped quotes, because
    # they sit inside a string literal. The brand mark stays a pixel sprite:
    # it is the one piece of the retired register the surface keeps.
    assert r"shape-rendering=\"crispEdges\"" in surface, (
        "the sprites must be drawn with crisp edges"
    )
    assert r"<svg class=\"site-sprite\"" in surface, (
        "the sprites must be server-drawn inline SVG rectangles"
    )


def test_the_public_motion_is_confined_and_reduced_motion_safe() -> None:
    """No animation runs for a visitor who asked for reduced motion."""
    css = BRANDING.read_text(encoding="utf-8")
    block = _media_block(css, "@media (prefers-reduced-motion: no-preference)")
    keyframes = re.findall(r"@keyframes\s+([A-Za-z0-9_-]+)", css)
    assert keyframes, "the design system must declare its motion"
    for name in keyframes:
        assert f"@keyframes {name}" in block, (
            f"the {name} keyframes must live inside the reduced-motion guard"
        )
    assert css.count("animation:") == block.count("animation:"), (
        "every animation declaration must live inside the reduced-motion "
        "guard, so the static rendering is the default"
    )
    # ADR-0026 keeps one quiet entrance and no loop: a surface that keeps
    # moving is a distraction under a reader who is trying to read it.
    declarations = re.findall(r"animation:[^;}]+", block)
    assert len(declarations) == 1, (
        f"the surface carries one motion; found {declarations}"
    )
    assert "infinite" not in block, "the surface motion must not loop"
    reduced = _media_block(css, "@media (prefers-reduced-motion: reduce)")
    assert "transition:none!important" in reduced, (
        "a visitor who asked for reduced motion must not see transitions"
    )


def test_the_landing_page_carries_the_developer_sections() -> None:
    """A developer needs the endpoint, the request path, and the honesty."""
    surface = SURFACE.read_text(encoding="utf-8")
    for marker in (
        "site-hero-landing",
        "site-terminal",
        "site-capabilities",
        "site-pipeline",
        "site-transparency",
    ):
        assert marker in surface, f"the landing page must carry the {marker} section"
    assert "What this instance publishes" in surface, (
        "the landing page must state what the instance publishes"
    )
    assert "Never published" in surface, (
        "the landing page must state what it never publishes"
    )
    assert "EXAMPLE_REQUEST" in surface, (
        "the landing page must show the request a developer makes first"
    )
