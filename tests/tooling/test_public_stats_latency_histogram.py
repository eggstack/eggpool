"""Guard ADR-0034's fixed additive latency histogram and month read boundary."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LATENCY = ROOT / "rust" / "src" / "public_latency.rs"
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"
USAGE_REPOSITORY = ROOT / "rust" / "src" / "db" / "domains" / "usage.rs"
METRICS = ROOT / "rust" / "src" / "operations" / "metrics.rs"
METRICS_PERSISTENCE = ROOT / "rust" / "src" / "db" / "domains" / "metrics.rs"
MIGRATION = (
    ROOT
    / "rust"
    / "assets"
    / "db"
    / "migrations"
    / "0084_usage_rollup_latency_histogram.sql"
)

EXPECTED_BOUNDS = (0, 25, 50, 100, 250, 500, 1_000, 2_000, 5_000, 10_000, "u64::MAX")
BUCKET_COLUMNS = tuple(f"first_byte_ms_bucket_{index}" for index in range(11))


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def _period_sql(repository: str, name: str) -> str:
    match = re.search(
        rf'const\s+{name}\s*:\s*&str\s*=\s*r#"(?P<sql>.*?)"#;',
        repository,
        re.DOTALL,
    )
    assert match is not None, f"{USAGE_REPOSITORY.relative_to(ROOT)} must define {name}"
    return match.group("sql")


def test_histogram_vocabulary_is_fixed_eleven_buckets_with_open_tail() -> None:
    """ADR-0034 replaces sum-only month latency with eleven fixed code-owned buckets."""
    source = LATENCY.read_text(encoding="utf-8")
    assert re.search(r"pub const LATENCY_BUCKET_COUNT:\s*usize = 11;", source)
    match = re.search(
        r"pub const LATENCY_BUCKET_UPPER_BOUNDS_MS:"
        r"\s*\[u64;\s*LATENCY_BUCKET_COUNT\]\s*=\s*\[(?P<body>[^]]*)\];",
        source,
        re.DOTALL,
    )
    assert match is not None, "the latency boundaries must be a code-owned constant"
    bounds = tuple(
        "u64::MAX" if token == "u64::MAX" else int(token.replace("_", ""))
        for token in re.findall(r"u64::MAX|[0-9][0-9_]*", match.group("body"))
    )
    assert bounds == EXPECTED_BOUNDS, "the fixed latency bucket boundaries changed"
    assert bounds[-1] == "u64::MAX", "the final bucket must be open-ended"
    assert re.search(r"pub const LATENCY_RESOLUTION_MS:\s*u64 = 5_000;", source), (
        "the page resolution is the 5,000ms widest finite bucket"
    )
    upper_bound = _region(
        source, "pub fn latency_bucket_upper_bound_ms(", "#[cfg(test)]"
    )
    assert "u64::MAX" in upper_bound
    assert "LATENCY_BUCKET_UPPER_BOUNDS_MS[LATENCY_BUCKET_COUNT - 2]" in upper_bound, (
        "an observation in the open tail must publish the last finite upper bound"
    )


def test_an_open_ended_quantile_is_published_as_a_lower_bound() -> None:
    """ADR-0034's open band has no upper bound, so its figure must say so."""
    latency = LATENCY.read_text(encoding="utf-8")
    assert "pub fn latency_bucket_is_open(" in latency, (
        "the histogram must expose which band has no upper bound"
    )
    open_band_bound = (
        "LATENCY_BUCKET_UPPER_BOUNDS_MS[index.min(LATENCY_BUCKET_COUNT - 1)]"
        " == u64::MAX"
    )
    assert open_band_bound in latency, (
        "the open band must be the one whose bound is unbounded"
    )

    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    percentile = _region(
        stats,
        "pub fn latency_histogram_percentiles(",
        "/// Cache reads as a share",
    )
    assert "lower_bound_only: latency_bucket_is_open(index)" in percentile, (
        "a quantile read from the open band must be marked as a lower bound"
    )

    site = (ROOT / "rust" / "src" / "server" / "public_site.rs").read_text(
        encoding="utf-8"
    )
    renderer = _region(site, "fn render_period_latency(", "fn render_period_members(")
    assert '", at least"' in renderer, (
        "the published figure must say when it is a lower bound"
    )
    assert "lower_bound_only" in renderer
    assert "open-ended band" in renderer, (
        "the page must name the band that has no upper bound"
    )
    assert "does not bound that figure" in renderer, (
        "the page must say that the resolution does not bound a lower-bound figure"
    )


def test_histogram_columns_merge_additively_in_the_existing_flush_transaction() -> None:
    """ADR-0034 requires all counters to join each aggregate upsert atomically."""
    migration = MIGRATION.read_text(encoding="utf-8")
    migrated = tuple(
        re.findall(
            r"ADD COLUMN\s+(first_byte_ms_bucket_\d+)\s+INTEGER\s+"
            r"NOT NULL\s+DEFAULT\s+0",
            migration,
        )
    )
    assert migrated == BUCKET_COLUMNS, (
        "migration 0084 must add exactly eleven zero-default histogram counters"
    )

    metrics = METRICS.read_text(encoding="utf-8")
    metrics_persistence = METRICS_PERSISTENCE.read_text(encoding="utf-8")
    upsert = re.search(
        r'const METRICS_UPSERT_SQL:\s*&str\s*=\s*"(?P<sql>.*?)";',
        metrics_persistence,
        re.DOTALL,
    )
    assert upsert is not None, "metrics flush must keep one aggregate upsert statement"
    sql = upsert.group("sql")
    insert_columns = sql.split(" VALUES ", 1)[0]
    update = sql.split(" DO UPDATE SET ", 1)[1]
    for column in BUCKET_COLUMNS:
        assert re.search(rf"\b{column}\b", insert_columns), (
            f"{column} must be inserted with the rest of the aggregate bucket"
        )
        assert re.search(rf"{column}={column}\+excluded\.{column}", update), (
            f"{column} must merge additively on conflict"
        )

    assert "first_byte_ms_buckets: [u64; LATENCY_BUCKET_COUNT]" in metrics
    setter_start = metrics.index("fn set_first_byte_ms_histogram(")
    assignment = "self.first_byte_ms_buckets[index] = 1"
    setter_end = metrics.index(assignment, setter_start) + len(assignment)
    setter = metrics[setter_start:setter_end]
    assert "latency_bucket_index(first_byte_ms.max(0) as u64)" in setter
    assert "self.first_byte_ms_buckets[index] = 1" in setter
    flush = _region(metrics, "pub async fn flush(&self)", "match result {")
    assert (
        "crate::db::domains::metrics::write_rollups(&self.database, database_rows)"
        in flush
    )
    persistence = metrics_persistence
    assert '.sql_transaction_by_name("metrics.record_rollups"' in persistence
    assert "connection.prepare(METRICS_UPSERT_SQL)?" in persistence
    for index in range(11):
        assert f"first_byte_ms_buckets[{index}]" in persistence, (
            f"the transactional persistence path must bind histogram counter {index}"
        )


def test_month_percentiles_use_rollups_as_estimates_and_leave_day_exact() -> None:
    """ADR-0034 keeps exact day ranks separate from estimated aggregate month bounds."""
    repository = USAGE_REPOSITORY.read_text(encoding="utf-8")
    histogram_sql = _period_sql(repository, "PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL")
    assert re.search(r"\bFROM\s+usage_rollups\b", histogram_sql, re.IGNORECASE)
    assert "datetime(?1, 'unixepoch')" in histogram_sql
    assert "datetime(?2, 'unixepoch')" in histogram_sql
    assert set(re.findall(r"\?[1-9][0-9]*", histogram_sql)) == {"?1", "?2"}
    assert "FROM requests" not in histogram_sql
    for column in BUCKET_COLUMNS:
        assert f"SUM({column})" in histogram_sql, f"month read must sum {column}"

    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    percentile = _region(
        stats,
        "pub fn latency_histogram_percentiles(",
        "/// Cache reads as a share",
    )
    assert "if total == 0" in percentile and "return None" in percentile, (
        "an empty histogram must publish neither percentile"
    )
    assert "latency_bucket_upper_bound_ms(index)" in percentile
    assert "resolution_ms: LATENCY_RESOLUTION_MS" in percentile

    query_start = repository.index("pub async fn public_stats_for_period(")
    projection = repository[query_start:]
    rollup_branch, separator, after_rollups = projection.partition("let member_count =")
    assert separator
    assert "period == crate::public_stats::PublicPeriod::Month" in rollup_branch
    assert "PUBLIC_MONTH_WINDOW_SECONDS" in projection
    assert (
        "utc_window_ending_at(now, crate::public_stats::PUBLIC_MONTH_WINDOW_SECONDS)"
        in projection
    )
    assert "PUBLIC_MONTH_LATENCY_HISTOGRAM_SQL" in rollup_branch
    assert "params![month_start, month_end]" in rollup_branch
    assert (
        "crate::public_stats::latency_histogram_percentiles(&buckets)" in rollup_branch
    )
    assert (
        "let exact_ttft = period == crate::public_stats::PublicPeriod::Day;"
        in after_rollups
    )
    assert "p50_ttft_ms: exact_ttft.then_some(model.p50_ttft_ms)" in after_rollups
    assert "p99_ttft_ms: exact_ttft.then_some(model.p99_ttft_ms)" in after_rollups
    assert "p50_ttft_ms: None" in rollup_branch and "p99_ttft_ms: None" in rollup_branch

    request_sql = _period_sql(repository, "PUBLIC_PERIOD_REQUEST_TOTALS_SQL")
    assert "datetime(?1, 'unixepoch')" in request_sql
    assert "datetime(?2, 'unixepoch')" in request_sql
    assert "params![window_start, window_end]" in projection
    assert "ROW_NUMBER() OVER (ORDER BY first_byte_ms)" in request_sql, (
        "request-backed p50/p99 must remain exact ranks, not histogram estimates"
    )
