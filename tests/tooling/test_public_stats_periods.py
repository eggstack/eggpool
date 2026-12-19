"""Guard ADR-0031's closed public-period data contract and bounded reads."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"
USAGE_REPOSITORY = ROOT / "rust" / "src" / "db" / "domains" / "usage.rs"
CONFIG = ROOT / "rust" / "src" / "config.rs"

EXPECTED_PERIODS = ("1h", "6h", "12h", "24h", "2d", "7d", "14d", "30d")


def _period_tokens(source: str) -> tuple[str, ...] | None:
    match = re.search(
        r"pub const PUBLIC_PERIODS:\s*\[&str;\s*8\]\s*=\s*\[(?P<body>[^]]*)\];",
        source,
    )
    if match is None:
        return None
    return tuple(re.findall(r'"([^"\n]+)"', match.group("body")))


def _between(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def test_period_vocabulary_and_parser_refuse_every_unlisted_token() -> None:
    """ADR-0031 replaces fixed-window-only selection with eight strict tokens."""
    source = PUBLIC_STATS.read_text(encoding="utf-8")
    assert _period_tokens(source) == EXPECTED_PERIODS, (
        f"{PUBLIC_STATS.relative_to(ROOT)} must own exactly the eight admitted periods"
    )

    parser = _between(
        source,
        "pub fn from_token(token: &str)",
        "/// The exact trailing span represented by this period.",
    )
    parsed_tokens = tuple(
        re.findall(r'^\s*"([^"\n]+)"\s*=>\s*Ok\(Self::', parser, re.MULTILINE)
    )
    assert parsed_tokens == EXPECTED_PERIODS, (
        "PublicPeriod::from_token must accept exactly PUBLIC_PERIODS"
    )
    for refused in ("Empty", "Malformed", "Unknown", "OutOfRange"):
        assert f"PublicPeriodError::{refused}" in parser, (
            f"the parser must explicitly refuse {refused.lower()} period tokens"
        )
    assert "default_period" not in parser, (
        "a present but refused token must not be coerced to the default period"
    )

    # A known-bad vocabulary proves the exact-set assertion rejects widening.
    widened = source.replace('"30d"]', '"30d", "90d"]', 1)
    assert widened != source, "the known-bad extra-period sample could not be built"
    assert _period_tokens(widened) != EXPECTED_PERIODS, (
        "the period guard must detect an unapproved token such as 90d"
    )


def test_span_selects_store_and_granularity_and_binds_the_sql_window() -> None:
    """ADR-0031 makes the validated span, not a caller value, choose reads."""
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    repository = USAGE_REPOSITORY.read_text(encoding="utf-8")
    span = _between(
        stats,
        "pub fn span(self)",
        "/// Whether the request log, rather than aggregate rollups, "
        "answers this period.",
    )
    expected_span_arms = {
        "OneHour": "60*60",
        "SixHours": "6*60*60",
        "TwelveHours": "12*60*60",
        "Day": "24*60*60",
        "TwoDays": "2*24*60*60",
        "Week": "7*24*60*60",
        "TwoWeeks": "14*24*60*60",
        "Month": "30*24*60*60",
    }
    for variant, seconds in expected_span_arms.items():
        expression = re.search(rf"Self::{variant}\s*=>\s*([0-9 *]+),", span)
        assert expression is not None, f"{variant} must have a code-owned span"
        actual = re.sub(r"\s+", "", expression.group(1))
        assert actual == seconds, f"{variant} span changed from {seconds} seconds"

    request_backed = _between(
        stats,
        "pub const fn is_request_backed(self)",
        "/// The unchanged no-parameter period shown by the public statistics page.",
    )
    request_variants = set(re.findall(r"Self::([A-Za-z]+)", request_backed))
    assert request_variants == {"OneHour", "SixHours", "TwelveHours", "Day"}, (
        "only spans at most 24 hours may use requests"
    )

    function_start = repository.index("pub async fn public_stats_for_period(")
    function_end = repository.index("let member_count =", function_start)
    query_branch = repository[function_start:function_end]
    assert (
        "let window = utc_window_ending_at(now, period.span().as_secs());"
        in query_branch
    ), "SQL bounds must derive from the validated period span"
    assert "let (window_start, window_end) = utc_window_bounds(window);" in query_branch
    branch_start = query_branch.find("if period.is_request_backed() {")
    assert branch_start >= 0, (
        "the selected store must depend on period.is_request_backed()"
    )
    branches = query_branch[branch_start:]
    request_branch, separator, rollup_branch = branches.partition("} else {")
    assert separator, (
        "the store selector must have distinct request and rollup branches"
    )
    for name in (
        "PUBLIC_PERIOD_REQUEST_TOTALS_SQL",
        "PUBLIC_PERIOD_REQUEST_MODELS_SQL",
        "PUBLIC_PERIOD_REQUEST_SERIES_SQL",
        "PUBLIC_PERIOD_REQUEST_AUTHOR_COUNTS_SQL",
    ):
        assert name in request_branch, f"request spans must read {name}"
        assert name not in rollup_branch, f"rollup spans must not read {name}"
    for name in (
        "PUBLIC_PERIOD_ROLLUP_TOTALS_SQL",
        "PUBLIC_PERIOD_ROLLUP_MODELS_SQL",
        "PUBLIC_PERIOD_ROLLUP_SERIES_SQL",
        "PUBLIC_PERIOD_ROLLUP_AUTHOR_COUNTS_SQL",
        "PUBLIC_PERIOD_PROVIDER_SHARES_SQL",
    ):
        assert name in rollup_branch, f"longer spans must read {name}"
        assert name not in request_branch, f"request spans must not read {name}"

    for name in (
        "PUBLIC_PERIOD_REQUEST_TOTALS_SQL",
        "PUBLIC_PERIOD_REQUEST_MODELS_SQL",
        "PUBLIC_PERIOD_REQUEST_SERIES_SQL",
        "PUBLIC_PERIOD_ROLLUP_TOTALS_SQL",
        "PUBLIC_PERIOD_ROLLUP_MODELS_SQL",
        "PUBLIC_PERIOD_ROLLUP_SERIES_SQL",
        "PUBLIC_PERIOD_PROVIDER_SHARES_SQL",
        "PUBLIC_PERIOD_REQUEST_AUTHOR_COUNTS_SQL",
        "PUBLIC_PERIOD_ROLLUP_AUTHOR_COUNTS_SQL",
        "PUBLIC_PERIOD_GEOGRAPHY_SQL",
    ):
        sql = re.search(
            rf'const\s+{name}\s*:\s*&str\s*=\s*r#"(?P<sql>.*?)"#;',
            repository,
            re.DOTALL,
        )
        assert sql is not None, (
            f"{USAGE_REPOSITORY.relative_to(ROOT)} must define {name}"
        )
        assert "datetime(?1, 'unixepoch')" in sql.group("sql"), (
            f"{name} must bind the validated start timestamp"
        )
        assert "datetime(?2, 'unixepoch')" in sql.group("sql"), (
            f"{name} must bind the validated end timestamp"
        )
        assert set(re.findall(r"\?[1-9][0-9]*", sql.group("sql"))) == {"?1", "?2"}, (
            f"{name} must use only the internally generated window bounds"
        )

    assert re.search(
        r"source:\s*if period\.is_request_backed\(\)\s*\{\s*"
        r"PublicPeriodSource::Requests\s*\}\s*else\s*\{\s*"
        r"PublicPeriodSource::UsageRollups",
        repository,
    ), "the published source must follow the validated span"
    assert re.search(
        r"granularity:\s*if period\.is_request_backed\(\)\s*\{\s*"
        r"PublicPeriodGranularity::Hour\s*\}\s*else\s*\{\s*"
        r"PublicPeriodGranularity::Day",
        repository,
    ), "hourly/daily series granularity must follow the validated span"


def test_period_cache_and_read_budget_remain_separate_and_bounded() -> None:
    """ADR-0031 preserves per-token single-flight caching and 60/IP/60s admission."""
    source = PUBLIC_STATS.read_text(encoding="utf-8")
    cache = _between(source, "const PERIOD_CACHE_SIZE", "fn process_cache()")
    assert "const PERIOD_CACHE_SIZE: usize = PUBLIC_PERIODS.len();" in cache
    assert re.search(
        r"entries:\s*\[Mutex<Option<PeriodCachedEntry>>;\s*PERIOD_CACHE_SIZE\]",
        cache,
    ), "the bounded cache must retain one slot per admitted period"
    assert re.search(r"let index = period\.cache_index\(\);", cache), (
        "each period must access its own cache entry"
    )
    assert "self.entries[index]" in cache and "self.refreshes[index]" in cache
    cached = _between(
        source, "pub async fn cached_for_period(", "/// Read public statistics"
    )
    assert "process_period_cache()" in cached
    assert re.search(r"\.get_or_refresh\(\s*period,", cached), (
        "the period cache must be read through the period's own slot"
    )

    assert re.search(r"pub const PUBLIC_STATS_READ_LIMIT:\s*u32 = 60;", source)
    assert re.search(
        r"pub const PUBLIC_STATS_READ_WINDOW:\s*Duration = Duration::from_secs\(60\);",
        source,
    )
    assert "buckets: std::sync::Mutex<BTreeMap<IpAddr, BudgetBucket>>" in source, (
        "the unchanged read budget must be keyed by peer IP"
    )


def test_period_vocabulary_is_not_selectable_from_configuration() -> None:
    """ADR-0031 keeps period choices code-owned, not operator-configurable."""
    config = CONFIG.read_text(encoding="utf-8")
    public_stats = _between(
        config, "pub struct PublicStatsConfig", "impl PublicStatsConfig"
    )
    fields = re.findall(r"pub\s+([a-z_]+)\s*:", public_stats)
    assert fields == ["model_authors"], (
        "PublicStatsConfig may carry authorship only, never a window selector"
    )
    assert not re.search(
        r"public_stats_(?:window|period|days)", config, re.IGNORECASE
    ), "no public-statistics configuration leaf may select a period"
