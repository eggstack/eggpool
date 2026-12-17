"""Guard the public surface's palette source, type system, and elevation.

ADR-0022 gives the public surface a code-owned default palette and a type
system split by role. ADR-0026 replaces the pixel geometry with a precision
design system: quiet surfaces, hairline rules, and a scarce raised tier.
These checks keep the default from drifting back to a console theme, keep
monospace in the labels and code where it belongs, and keep the raised tier
scarce enough to mean something.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
BRANDING = RUST_SRC / "public_site.rs"
SURFACE = SERVER / "public_site.rs"
THEME = RUST_SRC / "theme.rs"

# A target has to be large enough to hit without aiming.
MINIMUM_TARGET_PIXELS = 44

# The raised tier: a hero, a filled action, and a floating sidebar. When
# every panel is raised, nothing outranks anything.
MAXIMUM_RAISED_RULES = 4

# The elements that may name the raised tier. The count above is a ceiling;
# this list is the rule, because a new raised element has to be named here
# before it is allowed to float.
RAISED_SELECTORS = (
    ".site-hero",
    ".site-button.alt",
    ".site-docs-nav",
)

# The rules that may name the monospace stack. Monospace means code, a
# protocol label, a metric, or navigation; it does not mean a headline. A
# published price is a metric and an upper-bound marker is a label, so the
# pricing page names the same stack for its aligned figures. The
# leaderboard's token count and its change are metrics and its rank is an
# index label, so the model leaderboard names the same stack for them. The
# window control's title names the same stack as the metric control's title,
# because both label a control rather than headline it. The period control's
# label is that same control label, so it names the same stack. A fact
# sheet's label column and its value column are the metric table's label and
# value, so they name the same stack, and a benchmark score is a metric for
# the same reason. The breadcrumb above a page's title is navigation, so it
# names the same stack too.
MONO_SELECTORS = (
    ".site-benchmark-table td:nth-child(2)",
    ".site-brand",
    ".site-button",
    ".site-chart",
    ".site-code",
    ".site-compare-benchmarks td:nth-child(3)",
    ".site-compare-facts td:nth-child(2)",
    ".site-compare-facts td:nth-child(3)",
    ".site-compare-facts th[scope=row]",
    ".site-crumbs",
    ".site-docs-nav-title",
    ".site-eyebrow",
    ".site-fact-table td:nth-child(2)",
    ".site-fact-table th[scope=row]",
    ".site-footer-brand",
    ".site-footer-heading",
    ".site-leaderboard-change",
    ".site-leaderboard-rank",
    ".site-leaderboard-tokens",
    ".site-metric",
    ".site-nav a",
    ".site-period-control label",
    ".site-pipeline-index",
    ".site-plan-price",
    ".site-rate-bound",
    ".site-skip",
    ".site-spec-term",
    ".site-spec-value",
    ".site-capabilities",
    ".site-table-wrap th",
    ".site-terminal",
    ".site-window-control-title",
)


def _rule_body(css: str, selector: str) -> str:
    """The declaration block of one rule, by its exact selector text."""
    match = re.search(
        r"(?:^|})" + re.escape(selector) + r"\{([^}]*)\}", css, re.MULTILINE
    )
    assert match is not None, f"the stylesheet must carry a {selector} rule"
    return match.group(1)


def _selectors_using(css: str, declaration: str) -> list[str]:
    """The selector of every rule whose block contains one declaration."""
    selectors = []
    for match in re.finditer(re.escape(declaration), css):
        opening = css.rfind("{", 0, match.start())
        if opening == -1:
            continue
        closing = css.rfind("}", 0, opening)
        selectors.append(css[closing + 1 : opening].strip())
    return selectors


def test_the_default_palette_is_code_owned_and_not_a_bundled_theme() -> None:
    """An unedited instance renders a designed palette, not the console's."""
    theme = THEME.read_text(encoding="utf-8")
    assert "fn default_public_palette(" in theme, (
        "the theme module must own the public default palette"
    )
    body = theme.split("fn default_public_palette(", 1)[-1].split("\n}\n", 1)[0]
    colours = re.findall(r"#([0-9a-fA-F]{6})", body)
    assert len(colours) >= 7, (
        "the public default must supply every palette role: "
        f"{len(colours)} colours found"
    )
    assert "var(" not in body, "the public default must be literal seeds, not tokens"
    names = theme.split("THEME_NAMES: &[&str] = &[", 1)[-1].split("];", 1)[0]
    assert "Public default" not in names, (
        "the public default must not become a bundled console theme"
    )
    assert 'PUBLIC_DEFAULT_PALETTE: &str = "Public default"' in theme, (
        "the public default needs a name the resolution and the editor share"
    )


def test_the_stylesheet_fallback_is_the_designed_default() -> None:
    """A missing palette block degrades to the designed palette, not a stray one."""
    theme = THEME.read_text(encoding="utf-8")
    body = theme.split("fn default_public_palette(", 1)[-1].split("\n}\n", 1)[0]
    css = BRANDING.read_text(encoding="utf-8")
    for role, variable in (
        ("page", "--site-page"),
        ("surface", "--site-surface"),
        ("text", "--site-text"),
        ("muted", "--site-muted"),
        ("border", "--site-border"),
        ("accent", "--site-accent"),
    ):
        designed = re.search(rf'{role}: "#([0-9a-fA-F]{{6}})"', body)
        assert designed is not None, f"the public default must declare its {role}"
        fallback = re.search(rf"{re.escape(variable)}:#([0-9a-fA-F]{{6}})", css)
        assert fallback is not None, f"the stylesheet must declare {variable}"
        assert fallback.group(1).lower() == designed.group(1).lower(), (
            f"the stylesheet's fallback {variable} must be the designed {role}: "
            f"{fallback.group(1)} vs {designed.group(1)}"
        )


def test_the_type_system_is_split_by_role() -> None:
    """A headline is not a label, so it does not render in monospace."""
    css = BRANDING.read_text(encoding="utf-8")
    headings = _rule_body(css, "h1,h2,h3")
    assert "var(--site-font)" in headings, "a heading must use the UI sans stack"
    assert "var(--site-mono)" not in headings, "a heading must not use monospace"
    display = _rule_body(css, ".site-display")
    assert "text-shadow" not in display, (
        "a display text-shadow doubles every glyph and reads as a misprint"
    )
    stray = [
        selector
        for selector in _selectors_using(css, "font-family:var(--site-mono)")
        if not any(
            part.strip().startswith(allowed)
            for part in selector.split(",")
            for allowed in MONO_SELECTORS
        )
    ]
    assert not stray, f"monospace belongs to labels and code only: {stray}"


def test_the_raised_tier_is_scarce() -> None:
    """Two elevation tiers, and the top one is rare by construction."""
    css = BRANDING.read_text(encoding="utf-8")
    raised = css.count("box-shadow:var(--site-raise)") + css.count(
        "box-shadow:var(--site-shadow)"
    )
    assert raised <= MAXIMUM_RAISED_RULES, (
        f"{raised} raised rules; the top tier is capped at {MAXIMUM_RAISED_RULES}"
    )
    # The ceiling alone would let a new raised element in without anyone
    # noticing it, so the raised rules are also a named set.
    named: set[str] = set()
    for declaration in (
        "box-shadow:var(--site-raise)",
        "box-shadow:var(--site-shadow)",
    ):
        # A rule inside a media block is preceded by the block's own brace,
        # so the selector is the text after the last brace.
        named.update(
            selector.split("{")[-1].strip()
            for selector in _selectors_using(css, declaration)
        )
    unlisted = sorted(
        selector for selector in named if selector not in RAISED_SELECTORS
    )
    assert not unlisted, (
        f"only the named elements may be raised; unlisted raised rules: {unlisted}"
    )
    for selector in (
        ".site-card-link",
        ".site-card",
        ".site-table-wrap",
        ".site-metric",
    ):
        assert "box-shadow" not in _rule_body(css, selector), (
            f"{selector} must be a panel, not a raised element"
        )


def test_the_public_surface_is_keyboard_navigable() -> None:
    """A focus ring and a skip link are design requirements, not review items."""
    css = BRANDING.read_text(encoding="utf-8")
    assert ":focus-visible{" in css, "every interactive element needs a focus ring"
    assert ".site-skip" in css, "the shell needs a skip link"
    surface = SURFACE.read_text(encoding="utf-8")
    assert 'class="site-skip" href="#main"' in surface, (
        "the public shell must carry the skip link"
    )
    assert 'id="main"' in surface, "the skip link must have a target"
    for selector in (
        ".site-nav a",
        ".site-button",
        ".site-main button",
        ".site-main input",
    ):
        assert f"min-height:{MINIMUM_TARGET_PIXELS}px" in _rule_body(css, selector), (
            f"{selector} must meet the {MINIMUM_TARGET_PIXELS}px target floor"
        )


def test_the_navigation_stays_on_one_row() -> None:
    """Eight wrapping links was five rows of noise at 390px."""
    css = BRANDING.read_text(encoding="utf-8")
    nav = _rule_body(css, ".site-nav")
    assert "overflow-x:auto" in nav, "a narrow viewport scrolls the navigation"
    links = _rule_body(css, ".site-nav a")
    assert "white-space:nowrap" in links, "a navigation label must not wrap"
    assert "flex:0 0 auto" in links, "a navigation label must not shrink"


def test_the_landing_page_carries_the_specification_strip_and_bands() -> None:
    """The page states the wire contract and alternates its ground."""
    surface = SURFACE.read_text(encoding="utf-8")
    assert "fn render_spec_strip(" in surface, "the landing page needs the spec strip"
    for term in ("/v1/chat/completions", "/v1/models", "text/event-stream"):
        assert term in surface, f"the specification strip must state {term}"
    css = BRANDING.read_text(encoding="utf-8")
    assert _rule_body(css, ".site-band"), "the design system must carry a band ground"
    # A marquee cuts its content at the viewport edge, which reads as a broken
    # label rather than as a continuation. The capability row replaces it:
    # every item is readable at rest, so nothing is cropped.
    assert ".site-ticker" not in css, "the marquee is retired by ADR-0026"
    assert _rule_body(css, ".site-capabilities"), (
        "the capability row must carry the contract's properties"
    )
    assert 'class="site-band' in surface, "the landing page must use a band"
    home = surface.split("fn render_home(", 1)[-1].split("\n}\n", 1)[0]
    assert "site-terminal-block" in home, "the terminal separates request from response"
    assert "site-hero-landing" in home
    assert "site-chips" not in home, (
        "the chip row duplicated the ticker and was removed"
    )
