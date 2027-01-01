"""Guard the member surface's place in the public product.

ADR-0019 keeps the public surface a distinct surface from the console. A
member of an operator-public instance is signed in but is not an operator, so
the member's own pages belong to the public product: the operator's brand,
the projected public palette, the public navigation, the public design
language, and a route back to the public site.

These checks hold that treatment in place. They read the member surface's own
source, so a member page that falls back to the console stylesheet, drops the
brand, grows a client program, or quietly grows a second gate fails here
rather than in review.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
MEMBER_SURFACE = SERVER / "member_surface.rs"
AUTH = SERVER / "auth.rs"
ADMIN = SERVER / "dashboard" / "admin.rs"
LAYOUT = SERVER / "dashboard" / "render" / "layout.rs"
BRANDING = RUST_SRC / "public_site.rs"
PUBLIC_SURFACE = SERVER / "public_site.rs"
THEME = RUST_SRC / "theme.rs"
DASHBOARD_CSS = ROOT / "rust" / "assets" / "dashboard" / "static" / "dashboard.css"

# The console's own stylesheets. A member page loads neither of them.
CONSOLE_STYLESHEETS = ("/static/dashboard.css", "/static/theme.css")

# The member's own destinations, in the order the navigation reads them.
MEMBER_DESTINATIONS = (
    "/account/landing",
    "/my-account",
    "/my-account/models",
    "/my-account/clients",
    "/my-account/requests",
    "/usage",
    "/my-account/support",
    "/account",
)


def _rule_body(css: str, selector: str) -> str:
    """The declaration block of one rule, by its exact selector text."""
    match = re.search(
        r"(?:^|})" + re.escape(selector) + r"\{([^}]*)\}", css, re.MULTILINE
    )
    assert match is not None, f"the stylesheet must carry a {selector} rule"
    return match.group(1)


def test_the_member_surface_owns_the_member_pages() -> None:
    """The member surface has its own module, and it names every destination."""
    assert MEMBER_SURFACE.is_file(), "the member surface needs its own module"
    surface = MEMBER_SURFACE.read_text(encoding="utf-8")
    assert "pub(in crate::server) async fn member_document(" in surface, (
        "the member document builder is missing"
    )
    assert "pub(in crate::server) async fn sign_in_document(" in surface, (
        "the sign-in document builder is missing"
    )
    for destination in MEMBER_DESTINATIONS:
        assert f'"{destination}"' in surface, (
            f"the member navigation must name {destination}"
        )


def test_a_member_page_loads_no_console_stylesheet_and_no_program() -> None:
    """The member surface is server-rendered and script-free."""
    surface = MEMBER_SURFACE.read_text(encoding="utf-8")
    for stylesheet in CONSOLE_STYLESHEETS:
        assert stylesheet not in surface, f"a member page loads no {stylesheet}"
    assert "<script" not in surface, "the member surface carries no client program"
    assert "SITE_CSS" in surface, "the member surface uses the public stylesheet"
    assert "public_palette_css" in surface, (
        "the member surface uses the projected public palette"
    )


def test_a_member_page_carries_the_brand_and_both_navigations() -> None:
    """A member reads the same instance the visitor reads."""
    surface = MEMBER_SURFACE.read_text(encoding="utf-8")
    assert "site.branding.brand_name" in surface, (
        "the member surface names the operator's brand"
    )
    assert "public_navigation_row" in surface, (
        "the member surface carries the public navigation"
    )
    assert 'class="site-nav site-member-nav"' in surface, (
        "the member surface carries the member navigation"
    )
    assert 'href="/site"' in surface, "a member page offers a route back to the site"
    assert 'name="csrf"' in surface, (
        "the sign-out action carries the session's request token"
    )


def test_member_numbers_use_shared_grouping_usd_labels_and_shared_password_fields() -> (
    None
):
    """Member figures and password markup consume the shared presentation."""
    source = MEMBER_SURFACE.read_text(encoding="utf-8")
    assert "use crate::server::public_site::group_digits;" in source
    assert "fn grouped_count(value: usize)" in source
    for marker in (
        "group_digits(row.request_count)",
        "group_digits(row.token_count)",
        "input = group_digits(row.input_tokens)",
        "output = group_digits(row.output_tokens)",
        "format_microdollar_usd",
        "USD remaining",
        "Estimated cost (USD)",
    ):
        assert marker in source, f"member presentation keeps {marker}"
    labels = re.findall(r'(?m)^\s+"([^"]+)",?\s*$', source)
    assert not any("microdollar" in label.lower() for label in labels), (
        "member-visible table labels use USD, not the storage unit"
    )

    password = source.split("pub(in crate::server) fn password_body(", 1)[1].split(
        "/// The member's models page.", 1
    )[0]
    assert 'class="form-field"' in password
    assert 'aria-describedby="new-password-help"' in password
    assert "Use at least 12 characters." in password
    assert 'name="confirm_password"' not in password


def test_the_member_gate_has_one_owner() -> None:
    """The profile and the role decide once, and every page reads that one gate."""
    surface = MEMBER_SURFACE.read_text(encoding="utf-8")
    assert "pub(in crate::server) fn public_member_page(" in surface, (
        "the member surface must own the gate"
    )
    gate = surface.split("pub(in crate::server) fn public_member_page(", 1)[-1].split(
        "\n}\n", 1
    )[0]
    assert "is_operator_public()" in gate, (
        "the gate follows the deployment profile: a closed instance keeps the console"
    )
    assert 'role != "admin"' in gate, (
        "an administrator keeps the console: the operator must not lose it"
    )

    assert "public_member_page(" in AUTH.read_text(encoding="utf-8"), (
        "the sign-in routes read the shared gate"
    )
    assert "public_member_page(" in ADMIN.read_text(encoding="utf-8"), (
        "the member pages read the shared gate"
    )
    # A second definition of the gate would let the two drift apart, so the
    # console module may not carry its own copy.
    assert "is_operator_public()" not in ADMIN.read_text(encoding="utf-8"), (
        "the member gate has one owner"
    )


def test_the_member_navigation_is_reachable_on_a_phone() -> None:
    """The console hides its navigation below 761 pixels; the member's scrolls."""
    css = BRANDING.read_text(encoding="utf-8")
    nav = _rule_body(css, ".site-nav")
    assert "overflow-x:auto" in nav, "a narrow viewport scrolls the navigation"
    assert "scrollbar-width:thin" in nav, (
        "a classic scrollbar gutter stays thin so the member shell keeps its height"
    )
    assert "display:none" not in _rule_body(css, ".site-member-nav"), (
        "the member navigation is never hidden"
    )
    for match in re.finditer(r"@media[^{]*\{", css):
        start = match.end()
        end = css.find("}", start)
        block = css[start:end] if end != -1 else ""
        if ".site-member-nav" in block:
            assert "display:none" not in block, (
                "the member navigation is never hidden on a narrow viewport"
            )


def test_the_member_surface_adds_no_colour_of_its_own() -> None:
    """The projected palette owns the colours; a member rule names no other."""
    css = BRANDING.read_text(encoding="utf-8")
    rules = re.findall(r"\.site-(?:member|public)-[^,{]*\{([^}]*)\}", css)
    assert rules, "the member surface has rules of its own"
    for body in rules:
        assert not re.search(r"#[0-9a-fA-F]{3,8}\b", body), (
            "a member rule names a colour of its own"
        )
        for token in re.findall(r"var\((--[a-z0-9-]+)\)", body):
            assert token.startswith("--site-"), f"a member rule names {token}"


def test_the_console_styles_an_in_content_anchor() -> None:
    """The console had no default anchor rule, so links fell back to blue."""
    css = DASHBOARD_CSS.read_text(encoding="utf-8")
    anchor = re.search(r"(?m)^a \{([^}]*)\}", css)
    assert anchor is not None, "the console needs a default rule for an anchor"
    assert "var(--link-color)" in anchor.group(1), (
        "an in-content link takes the theme's link colour, not the browser's blue"
    )
    assert '"--link-color"' in THEME.read_text(encoding="utf-8"), (
        "the theme publishes the link colour the console's rule reads"
    )


def test_the_console_member_pages_reach_their_navigation() -> None:
    """The console hides its navigation below 761 pixels, so it needs a burger."""
    layout = LAYOUT.read_text(encoding="utf-8")
    standalone = layout.split("fn standalone_page(", 1)[-1].split("\n}\n", 1)[0]
    assert "topnav_burger()" in standalone, (
        "the console's member pages carry the navigation burger"
    )
    assert "/static/dashboard.js" in standalone, (
        "the console's member pages carry the script that reveals it"
    )
    assert "topnav_burger()" in layout, (
        "the console's own layout shares the same burger"
    )
    assert ".topnav-burger" in DASHBOARD_CSS.read_text(encoding="utf-8"), (
        "the console stylesheet must carry the burger"
    )


def test_the_admin_account_page_renders_inside_the_console_shell() -> None:
    """The operator account page keeps the console chrome, not a bare fragment."""
    auth = AUTH.read_text(encoding="utf-8")
    page = auth.split("fn account_document(", 1)[-1].split("\n}\n", 1)[0]
    assert "super::dashboard::dashboard_standalone_page(" in page, (
        "the admin account page must render inside the console shell"
    )
    assert "&server.dashboard_theme" in page, (
        "the admin account page must use the configured console theme"
    )
    assert 'session_document("Account", &body)' in page, (
        "the non-admin account branch must keep the bare session document"
    )
    assert "member_surface::password_body(" in auth, (
        "the public-member branch must keep its own password body"
    )
    form = auth.split("fn account_html(", 1)[-1].split("\n}\n", 1)[0]
    for marker in (
        'class="form-stack"',
        'class="form-field"',
        'class="field-help"',
        "Use at least 12 characters.",
        'id="new_password_help"',
        'aria-describedby="new_password_help"',
    ):
        assert marker in form, f"the account form must state {marker}"
    assert 'minlength="12" maxlength="1024"' in form, (
        "the password bound must stay on the new-password field"
    )
    assert "confirm_password" not in form, (
        "the account form must not add a confirmation field"
    )


def test_the_member_model_list_uses_the_shared_published_entry_projection() -> None:
    """Member and console model lists share entries from bounded publication."""
    surface = MEMBER_SURFACE.read_text(encoding="utf-8")
    assert "pub(in crate::server) struct ModelEntry" in surface
    assert "pub(in crate::server) fn model_entries(" in surface
    assert "pub(in crate::server) fn model_entry_html(" in surface
    assert "fn models_body(entries: &[ModelEntry]" in surface
    models = surface.split("pub(in crate::server) fn models_body(", 1)[1].split(
        "/// The member's overview.", 1
    )[0]
    assert 'class="site-list"' in models
    assert "No models are available to your account right now." in models
    assert "model_entry_html(entry)" in models
    renderer = surface.split("pub(in crate::server) fn model_entry_html(", 1)[1].split(
        "\n}\n", 1
    )[0]
    assert '<a href="{path}">' in renderer
    assert "<code>{identifier}</code>" in renderer
    assert "entry.path" in renderer
    assert "html_escape" in renderer
    assert "class=" not in renderer and "style=" not in renderer
    assert "<script" not in renderer

    public_surface = PUBLIC_SURFACE.read_text(encoding="utf-8")
    assert "pub(in crate::server) struct PublishedMemberModel" in public_surface
    assert "pub(in crate::server) async fn published_member_models(" in public_surface
    helper = public_surface.split(
        "pub(in crate::server) async fn published_member_models(", 1
    )[1].split("\n}\n", 1)[0]
    assert "crate::db::domains::public_read_models::published_page_inputs(" in helper
    assert "PublishedRead::Directory" in helper
    assert "is_operator_public()" in helper
    assert "model_page_path(" in helper
    assert "state.runtime.acquire" not in helper
    assert "read_benchmark" not in helper
    assert "PublishedRead::Model" not in helper
    assert "PublishedRead::Comparison" not in helper
    path_builder = public_surface.split("fn model_page_path(", 1)[1].split("\n}\n", 1)[
        0
    ]
    assert "percent_encode(model_id)" in path_builder, (
        "the published model path reuses the shared percent encoder"
    )


def test_both_member_and_console_branches_use_the_shared_model_entries() -> None:
    """The two model-list branches cannot diverge in label or link eligibility."""
    admin = ADMIN.read_text(encoding="utf-8")
    page = admin.split("pub(in crate::server) async fn my_models_page(", 1)[1].split(
        "pub(in crate::server) async fn create_user(", 1
    )[0]
    assert "published_member_models(" in page
    assert "model_entries(" in page
    assert "models_body(&entries, explanation)" in page
    assert "model_entry_html(entry)" in page
    assert "<li><code>{}</code></li>" not in page, (
        "the console branch must not render its own identifier-only list"
    )
    for explanation in (
        (
            "No models are currently available on this instance; "
            "contact the admin about provider setup."
        ),
        "You have no member model profile; ask an admin to assign a profile.",
        (
            "Your profile currently permits no available models; "
            "ask an admin to review the profile."
        ),
        "This list is filtered by your current model policy.",
    ):
        assert explanation in page, f"the model-list explanation stays: {explanation}"
