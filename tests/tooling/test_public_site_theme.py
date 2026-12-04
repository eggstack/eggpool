"""Guard the public surface's adoption of the console theme system.

The console and the public site are one product, so one theme leaf drives
both palettes. These guards keep the public surface from drifting back to a
second, hand-written palette, and keep the console's own form controls
themed rather than native.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
BRANDING = RUST_SRC / "public_site.rs"
SURFACE = SERVER / "public_site.rs"
REGISTRATION = SERVER / "registration.rs"
THEME = RUST_SRC / "theme.rs"
DASHBOARD_THEME = SERVER / "dashboard" / "theme.rs"
DASHBOARD_MOD = SERVER / "dashboard" / "mod.rs"
LIB = RUST_SRC / "lib.rs"
CONFIG = RUST_SRC / "config.rs"
POLICY = RUST_SRC / "config_reload_policy.rs"
DASHBOARD_CSS = ROOT / "rust" / "assets" / "dashboard" / "static" / "dashboard.css"
MIGRATIONS = ROOT / "rust" / "assets" / "db" / "migrations"

# The chart's axis labels are text, so they carry the size floor the rest of
# the public surface uses.
CHART_AXIS_MINIMUM_PIXELS = 12

# The theme tokens the generic form control must take its colours from.
FORM_CONTROL_TOKENS = ("--card-bg", "--card-border", "--page-text")


def _matching_brace(source: str, opening: int) -> int | None:
    depth = 0
    in_string = False
    escaped = False
    for index in range(opening, len(source)):
        character = source[index]
        if in_string:
            if escaped or character == "\\":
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


def _struct_body(source: str, name: str, path: Path) -> str:
    match = re.search(rf"pub\s+struct\s+{re.escape(name)}\s*\{{", source)
    assert match is not None, f"{path.relative_to(ROOT)} must define {name}"
    opening = source.find("{", match.start())
    closing = _matching_brace(source, opening)
    assert closing is not None, f"{path.relative_to(ROOT)} {name} body must close"
    return source[opening + 1 : closing]


def test_the_theme_system_is_shared_by_both_surfaces() -> None:
    """Two surfaces now read one theme, so the module cannot stay private."""
    assert THEME.exists(), "the theme system must live in a shared crate-level module"
    assert not DASHBOARD_THEME.exists(), (
        "the theme system must not stay private to the console module"
    )
    lib = LIB.read_text(encoding="utf-8")
    assert re.search(r"^pub\s+mod\s+theme\s*;", lib, re.MULTILINE), (
        f"{LIB.relative_to(ROOT)} must declare the shared theme module"
    )
    dashboard = DASHBOARD_MOD.read_text(encoding="utf-8")
    assert not re.search(r"^\s*mod\s+theme\s*;", dashboard, re.MULTILINE), (
        "the console must not declare a private theme module"
    )
    assert "crate::theme" in dashboard, "the console must read the shared theme module"
    surface = SURFACE.read_text(encoding="utf-8")
    assert "theme::" in surface, "the public surface must read the shared theme module"


def test_the_public_stylesheet_has_no_second_palette() -> None:
    """One palette source, or the two palettes can disagree again."""
    branding = BRANDING.read_text(encoding="utf-8")
    assert "prefers-color-scheme" not in branding, (
        "the operating-system colour preference is no longer a palette source"
    )
    for retired in ("DEFAULT_PRIMARY_COLOR", "DEFAULT_ACCENT_COLOR"):
        assert retired not in branding, (
            f"the embedded {retired} default is retired; the theme supplies it"
        )


def test_the_chart_axis_text_is_at_least_the_reading_floor() -> None:
    """The axis labels are text, so they must be legible at the surface size."""
    branding = BRANDING.read_text(encoding="utf-8")
    rule = re.search(
        r"\.site-chart-grid\s*text\s*,\s*\.site-chart-axis\s*text\s*\{(?P<body>[^}]*)\}",
        branding,
    )
    assert rule is not None, "the chart's axis text must have its own rule"
    size = re.search(r"font-size\s*:\s*(?P<pixels>[0-9]+)px", rule.group("body"))
    assert size is not None, "the chart's axis text must declare a pixel size"
    assert int(size.group("pixels")) >= CHART_AXIS_MINIMUM_PIXELS, (
        f"the chart's axis text is {size.group('pixels')}px, below the "
        f"{CHART_AXIS_MINIMUM_PIXELS}px floor"
    )


def test_the_console_themes_its_generic_form_controls() -> None:
    """A bare input fell through to the browser's native white control."""
    css = DASHBOARD_CSS.read_text(encoding="utf-8")
    rule = re.search(
        r':where\(input:not\(\[type="checkbox"\]\):not\(\[type="radio"\]\):'
        r'not\(\[type="hidden"\]\)\)\s*,\s*:where\(textarea\)\s*,\s*'
        r":where\(select\)\s*\{(?P<body>[^}]*)\}",
        css,
    )
    assert rule is not None, (
        "the console stylesheet must theme every plain form control through a "
        ":where() selector list, so a component rule keeps its own treatment"
    )
    for token in FORM_CONTROL_TOKENS:
        assert token in rule.group("body"), (
            f"the generic form control must take its colours from {token}"
        )


def test_the_public_palette_is_derived_from_the_theme() -> None:
    """The palette is projected from the theme, never copied from a table."""
    theme = THEME.read_text(encoding="utf-8")
    assert re.search(r"pub(?:\s*\([^)]*\))?\s+fn\s+public_palette\s*\(", theme), (
        "the theme module must own the public palette projection"
    )
    assert re.search(r"pub(?:\s*\([^)]*\))?\s+fn\s+public_palette_css\s*\(", theme), (
        "the theme module must own the palette stylesheet"
    )
    surface = SURFACE.read_text(encoding="utf-8")
    assert "public_palette(" in surface, (
        "the public surface must project the palette from the theme"
    )
    assert "public_palette_css(" in surface, (
        "the public surface must serve the theme's palette"
    )
    # The theme's block is declared after the stylesheet, so it wins over the
    # embedded defaults rather than being overridden by them.
    shell = surface.split("fn render_shell", 1)[-1]
    css_at = shell.find("{css}")
    palette_at = shell.find("{palette}")
    assert css_at != -1 and palette_at != -1, (
        "the shell must render both the stylesheet and the palette"
    )
    assert css_at < palette_at, (
        "the theme's palette must be declared after the stylesheet"
    )


def test_the_public_theme_needs_no_second_configuration_leaf() -> None:
    """The console leaf stays the console's; the appearance is stored state.

    ADR-0021 supersedes ADR-0020 decision 12 for the public surface: the
    appearance is operator-stored state on the public site singleton, so the
    operator can change it live from the console. What must not come back is
    a second configuration leaf for it, or a second appearance store beside
    the one the public site content already uses.
    """
    policy = POLICY.read_text(encoding="utf-8")
    assert "public_site.theme" not in policy, (
        "the public surface must not grow its own theme leaf"
    )
    config = CONFIG.read_text(encoding="utf-8")
    body = _struct_body(config, "PublicSiteConfig", CONFIG)
    assert not re.search(r"^\s*pub\s+theme\s*:", body, re.MULTILINE), (
        "the public site configuration must not carry a theme leaf"
    )
    for migration in sorted(MIGRATIONS.glob("*.sql")):
        text = migration.read_text(encoding="utf-8")
        assert "CREATE TABLE public_site_theme" not in text, (
            f"{migration.relative_to(ROOT)} must not create a second "
            "appearance store; the appearance belongs on the public site "
            "singleton"
        )
        assert "CREATE TABLE public_site_appearance" not in text, (
            f"{migration.relative_to(ROOT)} must not create a second "
            "appearance store; the appearance belongs on the public site "
            "singleton"
        )


def test_the_registration_fallback_carries_the_theme() -> None:
    """A fallback page must not be the one page that keeps the old palette."""
    registration = REGISTRATION.read_text(encoding="utf-8")
    assert "public_palette_css(" in registration, (
        "the registration fallback shell must carry the theme's palette"
    )
    assert "SITE_CSS" in registration, (
        "the registration fallback shell must carry the stylesheet"
    )


def test_the_registration_surface_shares_the_themed_control_rules() -> None:
    """The registration body renders outside a card, so the rules must reach it.

    A rule scoped to the card leaves the registration form's inputs and its
    status message on the browser's own controls and its own spacing.
    """
    branding = BRANDING.read_text(encoding="utf-8")
    for selector in (
        ".site-main form p{",
        ".site-main label{",
        ".site-main input{",
        ".site-main button{",
        ".site-main .status{",
    ):
        assert selector in branding, f"the public stylesheet must theme {selector}"
    for retired in (
        ".site-card form p{",
        ".site-card label{",
        ".site-card input{",
        ".site-card button{",
        ".site-card .status{",
    ):
        assert retired not in branding, (
            f"{retired} does not reach the registration surface"
        )
    surface = SURFACE.read_text(encoding="utf-8")
    assert '<main class="site-main" id="main">{body}</main>' in surface, (
        "the registration body renders inside the page's main element"
    )
    registration = REGISTRATION.read_text(encoding="utf-8")
    assert re.search(r'<main class=\\"site-main\\" id=\\"main\\">', registration), (
        "the registration fallback body renders inside the page's main element"
    )
