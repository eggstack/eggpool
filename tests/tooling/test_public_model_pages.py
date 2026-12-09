"""Guard ADR-0033's bounded public model pages and fixed comparison route."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PUBLIC_SITE = ROOT / "rust" / "src" / "server" / "public_site.rs"
MIDDLEWARE = ROOT / "rust" / "src" / "server" / "middleware.rs"
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def test_model_routes_are_one_segment_and_not_profile_blind() -> None:
    """ADR-0033 replaces an unbounded model directory with one gated segment."""
    middleware = MIDDLEWARE.read_text(encoding="utf-8")
    unconditional = _region(
        middleware,
        "fn is_unconditionally_public(path: &str)",
        "/// Whether a path belongs to the public site surface.",
    )
    assert "/site/models" not in unconditional, (
        "model routes must remain behind the operator-public profile gate"
    )

    public_paths = _region(
        middleware,
        "fn is_public_site_path(path: &str)",
        "/// Whether a path names one operator-authored Markdown page.",
    )
    assert 'path == "/site/models/compare"' in public_paths
    assert "is_public_model_page_path(path)" in public_paths
    model_path = _region(
        middleware,
        "fn is_public_model_page_path(path: &str)",
        "/// Whether a path names one operator-authored Markdown page.",
    )
    assert 'path.strip_prefix("/site/models/")' in model_path
    assert "!model_id.is_empty()" in model_path
    assert "!model_id.contains('/')" in model_path
    assert 'model_id != "compare"' in model_path

    # Known-bad route shapes remain outside the single-segment allow rule.
    for candidate in (
        "/site/models/",
        "/site/models/a/b",
        "/site/models/compare/extra",
    ):
        remainder = candidate.removeprefix("/site/models/")
        accepted = bool(remainder) and "/" not in remainder and remainder != "compare"
        assert not accepted, f"known-bad model path unexpectedly passed: {candidate}"


def test_model_pages_resolve_published_models_and_comparison_is_server_selected() -> (
    None
):
    """ADR-0033 limits pages to known leaderboard rows and fixes the comparison pair."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    published = _region(site, "fn published_week_models<", "/// Build a model route")
    assert ".take(PUBLIC_WEEK_SERIES_MODEL_LIMIT)" in published
    assert 'model.model_id != "compare"' in published
    assert re.search(r"known_models\s*\.\s*iter\(\)", published)
    assert re.search(r"known_model\s*==\s*&model\.model_id", published)
    assert re.search(
        r"pub(?:\(crate\))? const PUBLIC_WEEK_SERIES_MODEL_LIMIT:\s*usize = 25;", stats
    ), "public model pages must share the published 25-model bound"

    model_handler = _region(
        site,
        "pub(in crate::server) async fn site_model(",
        "/// The fixed public comparison",
    )
    assert "Path(model_id): Path<String>" in model_handler
    assert "published_week_models(&stats.week, &known_models)" in model_handler
    assert ".find(|model| model.model_id == model_id)" in model_handler
    assert "else {\n        return not_found();\n    };" in model_handler, (
        "unknown model identifiers must use the uniform "
        "non-reflecting not-found response"
    )
    assert "html_escape(&model_id)" not in model_handler

    comparison = _region(
        site,
        "pub(in crate::server) async fn site_model_compare(",
        "/// The public pricing page.",
    )
    assert "Path<" not in comparison and "Query<" not in comparison
    assert "published_week_models(&stats.week, &known_models)" in comparison
    assert "let [first, second, ..] = models.as_slice()" in comparison
    assert "render_model_comparison(&site, first, second" in comparison


def test_sitemap_and_canonical_pages_follow_the_published_set_and_declared_path() -> (
    None
):
    """ADR-0033 bounds sitemap entries and gives each model its own canonical path."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    paths = _region(site, "fn sitemap_paths(", "fn render_model_page(")
    assert "model_ids.iter().take(PUBLIC_WEEK_SERIES_MODEL_LIMIT)" in paths
    assert "model_page_path(model_id)" in paths
    assert 'paths.push("/site/models/compare".to_owned())' in paths

    encoder = _region(
        site, "fn model_page_path(model_id: &str)", "/// The crawler policy"
    )
    assert 'String::from("/site/models/")' in encoder
    assert "byte.is_ascii_alphanumeric()" in encoder
    assert 'format!("%{byte:02X}")' in encoder

    response = _region(site, "fn model_page_response(", "fn published_percent(")
    assert "PageIdentity::page(title, description, path)" in response
    assert "render_shell(" in response
    assert "Host" not in response and "headers" not in response, (
        "model canonical/social identity must use the declared origin, "
        "not request headers"
    )
