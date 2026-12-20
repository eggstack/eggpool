"""Guard the public pricing projection's disclosure boundary.

ADR-0023 publishes a listed plan's offer and the active tariff revision's
per-model rates. These checks keep provider identity, account identity, cost,
the plan's profile reference, and the enforcement mode out of the public
projection, and keep plan authoring on the service that validates and audits it.
"""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
CONTENT = RUST_SRC / "public_site_content.rs"
CONTENT_PERSISTENCE = RUST_SRC / "db" / "domains" / "public_site_content.rs"
PUBLIC_READ_MODELS = RUST_SRC / "db" / "domains" / "public_read_models.rs"
SURFACE = RUST_SRC / "server" / "public_site.rs"
SITE_ADMIN = RUST_SRC / "server" / "dashboard" / "site.rs"
ROUTES = RUST_SRC / "server" / "mod.rs"

# The facts a public price list may publish: a model, a cap, a window, a rate.
# Nothing here names a provider, an account, a cost, a profile, or an
# enforcement mode.
FORBIDDEN_IN_RATES = ("provider_id", "account_id", "cost_microdollars")
FORBIDDEN_IN_OFFERS = ("policy_profile_id", "enforcement")


def _source(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _block(source: str, marker: str) -> str:
    """The brace-balanced block that starts at the first occurrence of marker."""
    start = source.index(marker)
    brace = source.index("{", start)
    depth = 0
    for index in range(brace, len(source)):
        character = source[index]
        if character == "{":
            depth += 1
        elif character == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"{marker} is unterminated")


def _function_body(source: str, name: str) -> str:
    return _block(source, f"fn {name}(")


def _struct_body(source: str, name: str) -> str:
    return _block(source, f"struct {name} {{")


def test_the_public_rate_projection_is_provider_free():
    source = _source(CONTENT_PERSISTENCE)
    body = _function_body(source, "read_public_rates_on_connection")
    assert "MAX(revision)" in body, "the active revision is the highest one"
    assert "ORDER BY model_id" in body, "one row per model, never per provider"
    for forbidden in FORBIDDEN_IN_RATES:
        assert forbidden not in body, f"the public rate projection reads {forbidden}"
    assert "upper_bound" in body, "a model with several rates is marked an upper bound"
    wrapper = _function_body(source, "public_rates")
    assert "read_public_rates_on_connection(" in wrapper, (
        "the composed read must take the owner's statement"
    )
    assert "SELECT" not in wrapper, "the composed read must not carry its own SQL"


def test_the_public_offer_projection_carries_no_policy_fact():
    source = _source(CONTENT)
    offer = _struct_body(source, "PublicPlanLimit")
    for forbidden in FORBIDDEN_IN_OFFERS:
        assert forbidden not in offer, f"the public offer carries {forbidden}"
    plan = _struct_body(source, "PublicPlan")
    assert "limits" in plan, "a published plan carries its offer"
    query = _function_body(source, "listed_plans")
    for forbidden in FORBIDDEN_IN_OFFERS:
        assert forbidden not in query, f"the public plan query reads {forbidden}"


def test_the_public_rate_struct_carries_no_provider_field():
    rate = _struct_body(_source(CONTENT), "PublicRate")
    for forbidden in FORBIDDEN_IN_RATES:
        assert forbidden not in rate, f"PublicRate carries {forbidden}"


def test_plan_authoring_stays_on_the_audited_service():
    routes = _source(ROUTES)
    assert '"/admin/plans/create"' in routes
    assert '"/admin/plans/update"' in routes
    site = _source(SITE_ADMIN)
    for handler, call in (("create_plan", ".create("), ("update_plan", ".update(")):
        body = _function_body(site, handler)
        assert "with_browser_admin_session" in body, (
            f"{handler} must carry the browser session fence"
        )
        assert call in body, f"{handler} must call the plan service"
        assert "csrf_valid" in body and "admin_only" in body
    assert "parse_limit_spec" in site, (
        "the console and the CLI must share one limit grammar"
    )


def test_the_pricing_page_publishes_cards_and_rates():
    surface = _source(SURFACE)
    pricing = _function_body(surface, "site_pricing")
    assert "listed_plans(" in pricing and "PublishedRead::Directory" in pricing
    assert "published_models(" in pricing
    published = _function_body(surface, "published_models")
    assert "crate::db::domains::public_read_models::published_page_inputs(" in published
    operation = _function_body(_source(PUBLIC_READ_MODELS), "published_page_inputs")
    assert "read_public_rates_on_connection(connection)" in operation
    assert operation.count(".sql_call(") == 1
    assert "render_plan_cards" in pricing and "render_rate_table" in pricing
    cards = _function_body(surface, "render_plan_cards")
    assert "site-plan" in cards
    rates = _function_body(surface, "render_rate_table")
    assert "site-rates" in rates and "upper bound" in rates


def test_a_spend_cap_is_labelled_as_a_cap_not_a_price():
    phrase = _function_body(_source(SURFACE), "plan_limit_phrase")
    assert "usage cap" in phrase, "a spend cap must not read as a charge"
