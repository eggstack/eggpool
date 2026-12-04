"""Guard the two published statistics windows and the store behind each.

ADR-0024 gives the public statistics page a rollup-backed week beside a
request-backed day. The week must not become a raw request scan, the day must
keep the percentiles it publishes, and neither window may become
caller-controlled.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
REPOSITORIES = RUST_SRC / "db" / "repositories.rs"
PUBLIC_STATS = RUST_SRC / "public_stats.rs"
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


def test_neither_window_is_caller_controlled() -> None:
    """The page reads no query parameter, so a visitor cannot widen a window."""
    source = SURFACE.read_text(encoding="utf-8")
    handler = source.split("pub(in crate::server) async fn site_stats(", 1)[1]
    handler = handler.split("\n}\n", 1)[0]
    for forbidden in ("Query<", "query_string", "period", "granularity", "window="):
        assert forbidden not in handler, (
            f"the public statistics handler must not read {forbidden}"
        )


def test_the_page_publishes_two_labelled_windows() -> None:
    """Both windows are named, and the week is never blended into the day."""
    source = SURFACE.read_text(encoding="utf-8")
    for label in (
        "Last {} days",
        "Traffic by day",
        "By model, last 7 days",
        "Cache read share",
        "By model, last 24 hours",
    ):
        assert label in source, f"the page must publish {label}"
    # The freshness line separates the flushed week from the counted day.
    assert "flushed periodically" in source, (
        "the page must say the week is built from flushed aggregates"
    )


def test_the_cache_share_denominator_is_defined_once() -> None:
    """The ratio is cache reads over input plus cache reads, in one place."""
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    body = stats.split("pub fn cache_read_share_pct(", 1)[1].split("\n}\n", 1)[0]
    assert "input" in body, "the cache share must name its input denominator"
    assert "saturating_add" in body, "the denominator must be bounded"
    surface = SURFACE.read_text(encoding="utf-8")
    assert "cache_read_share_pct" in surface, (
        "the page must render the defined ratio rather than recompute it"
    )
    repositories = REPOSITORIES.read_text(encoding="utf-8")
    assert "cache_read_share_pct(" in repositories, (
        "the week payload must use the one definition of the ratio"
    )


def test_no_statistics_window_configuration_leaf_exists() -> None:
    """The windows are code-owned constants, not operator configuration."""
    config = CONFIG.read_text(encoding="utf-8")
    for leaf in (
        "public_stats_window",
        "public_stats_days",
        "public_week_window",
        "stats_window_days",
    ):
        assert leaf not in config, f"no {leaf} leaf may be added"
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    assert "pub const PUBLIC_WEEK_WINDOW_SECONDS" in stats, (
        "the week length is a code-owned constant"
    )
