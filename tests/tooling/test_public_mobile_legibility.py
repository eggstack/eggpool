"""Guard phone-width legibility of the server-rendered public surface."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRANDING = ROOT / "rust" / "src" / "public_site.rs"
DEPLOYMENT = ROOT / "docs" / "deployment.md"
DASHBOARD_CSS = ROOT / "rust" / "assets" / "dashboard" / "static" / "dashboard.css"
CONSOLE_SIGN_IN = ROOT / "rust" / "src" / "server" / "auth.rs"

# The console grows its own controls to the touch floor in its phone-width
# block; the public surface keeps the same rule in its own narrow block.
CONSOLE_NARROW_MARKER = "@media (max-width: 760px) {"


def _media_rules(source: str, marker: str) -> str:
    """The balanced body of a media rule."""
    start = source.index(marker) + len(marker)
    depth = 1
    for index in range(start, len(source)):
        if source[index] == "{":
            depth += 1
        elif source[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start:index]
    raise AssertionError(f"the media rule {marker} is not closed")


def _narrow_rules(source: str) -> str:
    """The balanced max-width:40rem rule block."""
    return _media_rules(source, "@media(max-width:40rem){")


def test_documentation_facts_keep_terms_intact_inside_a_bounded_scroller() -> None:
    """Only documentation facts get the no-token-break mobile layout."""
    css = _narrow_rules(BRANDING.read_text(encoding="utf-8"))
    assert ".site-doc-facts" in css, "the facts variant must have a narrow-width rule"
    assert "overflow-x:auto" in css, "the facts wrapper must scroll when needed"
    assert ".site-doc-facts table{min-width:min-content}" in css, (
        "the table must keep its intrinsic token width"
    )
    assert (
        ".site-doc-facts th,.site-doc-facts td{overflow-wrap:normal;word-break:normal}"
        in css
    ), "a facts-table term must not break inside a token"


def test_narrow_chart_keeps_axis_labels_at_their_drawn_size() -> None:
    """The fixed SVG drawing width keeps labels legible inside its scroller."""
    source = BRANDING.read_text(encoding="utf-8")
    css = _narrow_rules(source)
    assert ".site-chart-wrap" in css and "overflow-x:auto" in css, (
        "the chart must have a bounded horizontal scroller"
    )
    assert ".site-chart{min-width:960px}" in css, (
        "the chart must retain its 960-unit drawing width on phones"
    )
    assert (
        ".site-chart-grid text,.site-chart-axis text" in source
        and "font-size:12px" in source
    ), "the axis labels keep their existing 12px drawing size"


def test_navigation_signals_continuation_and_scrolls_focus_into_view() -> None:
    """The one-row scroller gets a surface-colour cue, not another control."""
    css = _narrow_rules(BRANDING.read_text(encoding="utf-8"))
    assert ".site-nav:after" in css, "the row needs a trailing cue"
    assert "linear-gradient(90deg,transparent,var(--site-page))" in css, (
        "the cue must fade into the canvas colour the navigation sits on"
    )
    assert "position:sticky;right:0" in css, "the cue stays at the scrollport edge"
    assert ".site-nav a:focus-visible{scroll-margin-inline-end:2.5rem}" in css, (
        "keyboard focus leaves room for the cue when revealing a clipped link"
    )


def test_footer_links_and_documentation_chips_meet_the_touch_target_floor() -> None:
    """The narrow-only block targets are at least 44px tall."""
    css = _narrow_rules(BRANDING.read_text(encoding="utf-8"))
    assert ".site-footer-links a,.site-docs-nav a" in css, (
        "footer links and documentation chips share the target rule"
    )
    assert "min-height:44px" in css, "the mobile target rule must be at least 44px"


def test_the_skip_link_and_brand_wordmark_meet_the_touch_target_floor() -> None:
    """The skip link and the wordmark are both block-level tap targets."""
    css = _narrow_rules(BRANDING.read_text(encoding="utf-8"))
    for selector in (".site-skip", ".site-brand"):
        rule = [
            line for line in css.splitlines() if line.strip().startswith(selector + "{")
        ]
        assert rule, f"{selector} must have a narrow-width rule"
        assert "min-height:44px" in rule[0], (
            f"{selector} must reach the 44px touch floor at phone widths"
        )


def test_the_sign_in_controls_meet_the_touch_target_floor() -> None:
    """The console sign-in form is bare, so it needs its own narrow rule.

    The console stylesheet reaches its form controls through component
    hooks, and the sign-in form carries none of them. Its own class is
    what the narrow-width rule can reach, so the rule and the markup
    have to agree.
    """
    css = _media_rules(DASHBOARD_CSS.read_text(encoding="utf-8"), CONSOLE_NARROW_MARKER)
    assert ".signin-form input" in css, (
        "the console's phone-width block must reach the sign-in inputs"
    )
    assert ".signin-form button" in css, (
        "the console's phone-width block must reach the sign-in button"
    )
    rule = re.search(
        r"\.signin-form input\s*,\s*\.signin-form button\s*\{(?P<body>[^}]*)\}", css
    )
    assert rule is not None, "the sign-in controls must share one narrow-width rule"
    assert "min-height: 44px" in rule.group("body"), (
        "the sign-in target rule must be at least 44px"
    )
    sign_in = CONSOLE_SIGN_IN.read_text(encoding="utf-8")
    assert "signin-form" in sign_in, (
        "the sign-in form must carry the class the narrow-width rule reaches"
    )


def test_deployment_docs_distinguish_content_and_registration_cookies() -> None:
    """Only the sessionless registration CSRF flow sets a cookie."""
    docs = DEPLOYMENT.read_text(encoding="utf-8")
    assert "The public pages are unauthenticated and set no cookie." not in docs
    assert "The public pages are unauthenticated. Content pages set no cookie;" in docs
    assert "registration pages set the sessionless double-submit CSRF cookie." in docs


def test_the_admin_account_page_adopts_the_console_controls() -> None:
    """The operator account page uses the console shell and shared form rules."""
    auth = CONSOLE_SIGN_IN.read_text(encoding="utf-8")
    assert "dashboard_standalone_page(" in auth, (
        "the admin account page must render inside the console shell"
    )
    assert "Use at least 12 characters." in auth, (
        "the account form must state the 12-character minimum visibly"
    )
    assert 'class="form-field"' in auth, (
        "the password fields must use the console's shared form-field layout"
    )
    assert 'class="form-stack"' in auth, (
        "the password and logout forms must stack in the shared form layout"
    )
    assert 'minlength="12" maxlength="1024"' in auth, (
        "the existing 12-character bound must stay on the new-password field"
    )
    form = auth.split("fn account_html(", 1)[-1].split("\n}\n", 1)[0]
    assert 'name="confirm_password"' not in form, (
        "the account form must not add a confirmation field"
    )
    assert 'name="confirm"' not in form, (
        "the account form must not add a confirmation field"
    )
    assert "member_surface::password_body(" in auth, (
        "the public-member branch must keep its own password form"
    )
