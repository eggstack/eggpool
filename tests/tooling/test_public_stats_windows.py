"""Guard the selected public statistics period and its bounded stores.

ADR-0031 replaces the fixed-window-only control with one validated period
parameter from a code-owned vocabulary. The request log remains the source
for spans through 24 hours; longer spans use rollups, and the existing exact
day percentiles remain request-backed.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
REPOSITORIES = RUST_SRC / "db" / "repositories.rs"
PUBLIC_STATS = RUST_SRC / "public_stats.rs"
WIRE_IR = ROOT / "rust" / "crates" / "eggpool-wire" / "src" / "ir.rs"
SURFACE = RUST_SRC / "server" / "public_site.rs"
CONFIG = RUST_SRC / "config.rs"


def _constant(source: str, name: str) -> str:
    """The body of one const declaration, by its name."""
    match = re.search(
        r"const " + re.escape(name) + r': &str = r#"(.*?)"#;', source, re.DOTALL
    )
    assert match is not None, f"the repository must declare {name}"
    return match.group(1)


def test_the_week_reads_the_aggregate_store() -> None:
    """The week is a rollup aggregate, never a seven-day request scan."""
    source = REPOSITORIES.read_text(encoding="utf-8")
    for name in (
        "PUBLIC_WEEK_TOTALS_SQL",
        "PUBLIC_WEEK_MODELS_SQL",
        "PUBLIC_WEEK_SERIES_SQL",
    ):
        body = _constant(source, name).lower()
        assert "usage_rollups" in body, f"{name} must read the aggregate store"
        assert "from requests" not in body, f"{name} must not scan request rows"
        assert "datetime('now', '-7 days')" in body, f"{name} must fix the week"
        assert "?" not in body, f"{name} accepts no caller-supplied parameter"


def test_the_week_names_no_forbidden_column() -> None:
    """No provider, account, cost, protocol, or request identity is selected."""
    source = REPOSITORIES.read_text(encoding="utf-8")
    forbidden = (
        "provider_id",
        "account_id",
        "account_name",
        "cost_microdollars",
        "error_message",
        "request_id",
        "bucket_size_s",
        "protocol",
    )
    for name in (
        "PUBLIC_WEEK_TOTALS_SQL",
        "PUBLIC_WEEK_MODELS_SQL",
        "PUBLIC_WEEK_SERIES_SQL",
    ):
        body = _constant(source, name).lower()
        for column in forbidden:
            assert column not in body, f"{name} must not select {column}"


def test_the_day_keeps_the_percentiles_it_publishes() -> None:
    """The request-backed day still computes p50 and p99 time to first token."""
    source = REPOSITORIES.read_text(encoding="utf-8")
    totals = _constant(source, "PUBLIC_STATS_TOTALS_SQL")
    assert "FROM requests" in totals, "the day must stay request-backed"
    assert "p50_ttft_ms" in totals, "the day must keep its median"
    assert "p99_ttft_ms" in totals, "the day must keep its 99th percentile"
    assert "datetime('now', '-24 hours')" in totals, "the day stays 24 hours"


def test_only_the_validated_period_is_caller_controlled() -> None:
    """ADR-0031 replaces fixed windows with one strict period query field."""
    source = SURFACE.read_text(encoding="utf-8")
    query_type = re.search(
        r"#\[serde\(deny_unknown_fields\)\]\s*"
        r"struct PublicStatsPeriodQuery\s*\{(?P<fields>[^}]*)\}",
        source,
        re.DOTALL,
    )
    assert query_type is not None, "the public query must reject unknown fields"
    fields = re.findall(r"\b([a-z_]+)\s*:", query_type.group("fields"))
    assert fields == ["period"], "period must be the only caller-controlled field"

    parser_start = source.index("fn requested_public_stats_period(")
    parser_end = source.index("/// The public statistics page.", parser_start)
    parser = source[parser_start:parser_end]
    assert "Query::<PublicStatsPeriodQuery>::try_from_uri(uri)" in parser
    assert "PublicPeriod::from_token(&token)" in parser, (
        "a supplied token must pass the closed period parser"
    )
    assert (
        "None => Ok(crate::public_stats::PublicPeriod::default_period())" in parser
    ), "an absent period must retain the 7d default"

    handler_start = source.index("pub(in crate::server) async fn site_stats(")
    handler_end = source.index("\n}\n\n/// A public page for one model", handler_start)
    handler = source[handler_start:handler_end]
    assert "requested_public_stats_period(&uri)" in handler
    assert "cached_for_period(" in handler, "the selected period must reach the cache"
    assert handler.index("StatusCode::BAD_REQUEST") < handler.index(
        "cached_for_period("
    ), "a refused period must return 400 before any statistics read"


def test_the_page_labels_the_selected_period_and_its_source() -> None:
    """ADR-0031 replaces simultaneous fixed windows with one labelled period."""
    source = SURFACE.read_text(encoding="utf-8")
    render_start = source.index("fn render_stats_lead(")
    render_end = source.index("fn rounded_milliseconds(", render_start)
    renderer = source[render_start:render_end]
    assert "render_stats_freshness(stats)" in renderer
    assert "render_period_control(stats.period)" in renderer
    assert "render_period_totals(stats)" in renderer

    freshness_start = source.index("fn render_stats_freshness(")
    freshness_end = source.index("fn render_period_totals(", freshness_start)
    freshness = source[freshness_start:freshness_end]
    assert "Traffic covers {} from {} and is grouped by {}." in freshness
    assert "period_name(stats.period)" in freshness
    assert "stats.source" in freshness and "stats.granularity" in freshness
    assert "flushed usage aggregates" in freshness, (
        "aggregate-backed periods must identify their source"
    )


def test_the_cache_share_denominator_is_defined_once() -> None:
    """The ratio is cache reads over input plus cache reads, in one place."""
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    body = stats.split("pub fn cache_read_share_pct(", 1)[1].split("\n}\n", 1)[0]
    assert "input" in body, "the cache share must name its input denominator"
    assert "cache_read_share_pct_for_counts" in body, (
        "the public projection must use the one shared derivation"
    )
    ir = WIRE_IR.read_text(encoding="utf-8")
    assert ir.count("pub fn cache_read_share_pct_for_counts(") == 1, (
        "the ratio must be derived in exactly one place"
    )
    shared = ir.split("pub fn cache_read_share_pct_for_counts(", 1)[1]
    shared = shared.split("\n    }\n", 1)[0]
    assert "saturating_add" in shared, "the denominator must be bounded"
    surface = SURFACE.read_text(encoding="utf-8")
    assert "cache_read_share_pct" in surface, (
        "the page must render the defined ratio rather than recompute it"
    )
    repositories = REPOSITORIES.read_text(encoding="utf-8")
    assert "cache_read_share_pct(" in repositories, (
        "the week payload must use the one definition of the ratio"
    )


def test_no_statistics_period_configuration_leaf_exists() -> None:
    """ADR-0031 keeps the selectable period vocabulary code-owned."""
    config = CONFIG.read_text(encoding="utf-8")
    for leaf in (
        "public_stats_window",
        "public_stats_period",
        "public_stats_days",
        "public_week_window",
        "stats_window_days",
    ):
        assert leaf not in config, f"no {leaf} leaf may be added"
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    assert "pub const PUBLIC_PERIODS: [&str; 8]" in stats, (
        "the eight selectable periods must be code-owned"
    )
