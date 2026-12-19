"""Guard the legacy 24-hour disclosure projection under ADR-0031's period model.

ADR-0031 preserves these fixed compatibility queries; the new validated period
query family and its narrow disclosure exceptions are guarded separately.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
USAGE_REPOSITORY = ROOT / "rust" / "src" / "db" / "domains" / "usage.rs"
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"
MIGRATION = (
    ROOT / "rust" / "assets" / "db" / "migrations" / "0079_public_site_content.sql"
)

FORBIDDEN_COLUMNS = {
    "provider id or name": r"\bprovider_(?:id|name)\b",
    "account id or name": r"\baccount_(?:id|name)\b",
    "cost column": r"\b[a-z_]*cost[a-z0-9_]*\b",
    "byte count": (
        r"\b(?:[a-z_]*bytes[a-z0-9_]*|"
        r"[a-z_]*byte_(?:count|size|length|total|in|out)[a-z0-9_]*)\b"
    ),
    "error class or message": r"\berror_(?:class|message|type|kind|code|detail)\b",
    "request identity column": (
        r"\b(?:id|request_id|proxy_request_id|parent_request_id|"
        r"parent_proxy_request_id|user_id|session_id|credential_id|auth_epoch)\b"
    ),
}


def _sql_constant(source: str, name: str, path: Path) -> str:
    match = re.search(
        rf"\bconst\s+{re.escape(name)}\s*:\s*&str\s*=\s*r#\"(?P<sql>.*?)\"#;",
        source,
        re.DOTALL,
    )
    assert match is not None, f"{path.relative_to(ROOT)} must define {name}"
    return match.group("sql")


def _projection_violations(sql: str) -> list[str]:
    """Return disclosure-sensitive column families named by a projection."""
    return [
        description
        for description, pattern in FORBIDDEN_COLUMNS.items()
        if re.search(pattern, sql, re.IGNORECASE)
    ]


def test_legacy_day_projection_stays_bounded_and_disclosure_safe() -> None:
    """Preserve the legacy 24-hour query; period-aware reads use new SQL."""
    repository_source = USAGE_REPOSITORY.read_text(encoding="utf-8")
    totals_sql = _sql_constant(
        repository_source, "PUBLIC_STATS_TOTALS_SQL", USAGE_REPOSITORY
    )
    models_sql = _sql_constant(
        repository_source, "PUBLIC_STATS_MODELS_SQL", USAGE_REPOSITORY
    )

    for name, sql in (
        ("PUBLIC_STATS_TOTALS_SQL", totals_sql),
        ("PUBLIC_STATS_MODELS_SQL", models_sql),
    ):
        violations = _projection_violations(sql)
        assert not violations, (
            f"{USAGE_REPOSITORY.relative_to(ROOT)} {name} selects forbidden "
            f"disclosure columns: {violations}"
        )

    # This bad-sample check keeps the helper honest: a regression in its
    # detection logic must not silently let a forbidden projection pass.
    bad_sample = totals_sql.replace(
        "SELECT first_byte_ms,", "SELECT provider_id, first_byte_ms,", 1
    )
    assert bad_sample != totals_sql, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} totals SQL changed shape; "
        "the known-bad guard sample could not be constructed"
    )
    assert "provider id or name" in _projection_violations(bad_sample), (
        "the disclosure guard must reject a known-bad projection with provider_id"
    )

    for name, sql in (
        ("PUBLIC_STATS_TOTALS_SQL", totals_sql),
        ("PUBLIC_STATS_MODELS_SQL", models_sql),
    ):
        assert set(re.findall(r"\?[1-9][0-9]*", sql)) == {"?1", "?2"}, (
            f"{USAGE_REPOSITORY.relative_to(ROOT)} {name} must accept only "
            "the internally generated start and end bounds"
        )
        assert "datetime(?1, 'unixepoch')" in sql
        assert "datetime(?2, 'unixepoch')" in sql

    day_read = repository_source[
        repository_source.index(
            "pub async fn public_stats(&self)"
        ) : repository_source.index("pub async fn public_stats_for_period(")
    ]
    assert "PUBLIC_STATS_WINDOW_SECONDS" in day_read
    assert (
        "utc_window_ending_at(now, crate::public_stats::PUBLIC_STATS_WINDOW_SECONDS)"
        in day_read
    )
    assert "let (day_start, day_end) = utc_window_bounds(day_window);" in day_read
    assert "params![day_start, day_end]" in day_read

    assert re.search(r"\bGROUP\s+BY\s+r\.model_id\b", models_sql, re.IGNORECASE), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model projection must "
        "group by r.model_id alone"
    )
    assert not re.search(
        r"\bGROUP\s+BY\b[^\n;]*provider_", models_sql, re.IGNORECASE
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model projection must not "
        "group by a provider column"
    )
    assert re.search(r"\bLIMIT\s+25\b", models_sql, re.IGNORECASE), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model projection must be "
        "bounded by LIMIT 25"
    )
    assert re.search(
        r"query_row\s*\(\s*PUBLIC_STATS_TOTALS_SQL\s*,\s*params!\[\s*day_start,\s*day_end\s*\]",
        day_read,
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} totals query must bind only its "
        "internally generated day window"
    )
    assert re.search(
        r"prepare\s*\(\s*PUBLIC_STATS_MODELS_SQL\s*\)", repository_source
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model query must not "
        "receive a caller-selected period"
    )


def test_public_stats_projection_omits_the_deprecated_bucket() -> None:
    """The shared deprecated bucket is not a publishable model.

    The catalog rewrites a withdrawn model's historical request rows into a
    shared `__deprecated__` bucket. That bucket is not a model a visitor can
    ask for, so it must never appear as a per-model row and must never
    inflate the distinct-model count, while the traffic it carries still
    counts in the published totals.
    """
    repository_source = USAGE_REPOSITORY.read_text(encoding="utf-8")
    totals_sql = _sql_constant(
        repository_source, "PUBLIC_STATS_TOTALS_SQL", USAGE_REPOSITORY
    )
    models_sql = _sql_constant(
        repository_source, "PUBLIC_STATS_MODELS_SQL", USAGE_REPOSITORY
    )

    deprecated = "__deprecated__"
    assert models_sql.count(deprecated) == 1, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model projection must exclude "
        f"the {deprecated} bucket exactly once"
    )
    assert re.search(
        r"r\.model_id\s*!=\s*'__deprecated__'",
        models_sql,
        re.IGNORECASE,
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model projection must exclude "
        "the deprecated bucket from its rows"
    )
    assert re.search(
        r"COUNT\s*\(\s*DISTINCT\s+CASE\s+WHEN\s+model_id\s*!=\s*"
        r"'__deprecated__'\s+THEN\s+model_id\s+END\s*\)",
        totals_sql,
        re.IGNORECASE,
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} the distinct-model count must "
        "exclude the deprecated bucket"
    )

    # The totals still aggregate every row, including the traffic the
    # deprecated bucket carries, so the published figures stay honest.
    assert re.search(r"COUNT\s*\(\s*\*\s*\)", totals_sql, re.IGNORECASE), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} the totals must still count every "
        "request row"
    )
    assert totals_sql.count(deprecated) == 1, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} the totals must reference the "
        f"{deprecated} bucket only inside the distinct-model count, so the "
        "request and token aggregates still cover that traffic"
    )

    # Keep the guard honest: removing either filter must be detected.
    without_model_filter = models_sql.replace("r.model_id != '__deprecated__'", "")
    assert without_model_filter != models_sql, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} per-model projection changed shape; "
        "the known-bad guard sample could not be constructed"
    )
    assert not re.search(
        r"r\.model_id\s*!=\s*'__deprecated__'",
        without_model_filter,
        re.IGNORECASE,
    ), "the guard must detect a per-model projection that publishes the bucket"

    without_count_filter = totals_sql.replace(
        "CASE WHEN model_id != '__deprecated__' THEN model_id END", "model_id"
    )
    assert without_count_filter != totals_sql, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} totals SQL changed shape; "
        "the known-bad guard sample could not be constructed"
    )
    assert not re.search(
        r"COUNT\s*\(\s*DISTINCT\s+CASE\s+WHEN\s+model_id\s*!=\s*"
        r"'__deprecated__'\s+THEN\s+model_id\s+END\s*\)",
        without_count_filter,
        re.IGNORECASE,
    ), "the guard must detect a distinct-model count that includes the bucket"


def test_legacy_day_series_stays_bounded_and_disclosure_safe() -> None:
    """The compatibility series remains the fixed trailing 24-hour chart.

    The ADR-0031 period-aware series is guarded separately and binds its
    validated, code-owned span rather than changing this legacy query.
    """
    repository_source = USAGE_REPOSITORY.read_text(encoding="utf-8")
    series_sql = _sql_constant(
        repository_source, "PUBLIC_STATS_SERIES_SQL", USAGE_REPOSITORY
    )

    violations = _projection_violations(series_sql)
    assert not violations, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} PUBLIC_STATS_SERIES_SQL selects "
        f"forbidden disclosure columns: {violations}"
    )

    assert set(re.findall(r"\?[1-9][0-9]*", series_sql)) == {"?1", "?2"}, (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} "
        "PUBLIC_STATS_SERIES_SQL must accept only "
        "the internally generated start and end bounds"
    )
    assert "datetime(?1, 'unixepoch')" in series_sql
    assert "datetime(?2, 'unixepoch')" in series_sql
    day_read = repository_source[
        repository_source.index(
            "pub async fn public_stats(&self)"
        ) : repository_source.index("pub async fn public_stats_for_period(")
    ]
    assert "PUBLIC_STATS_SERIES_SQL" in day_read
    assert "params![day_start, day_end]" in day_read

    # The series is bucketed by the request hour and grouped by the hour and
    # the model, so one row is one model in one hour.
    assert re.search(
        r"strftime\s*\(\s*'%Y-%m-%d %H:00:00'\s*,\s*r\.started_at\s*\)",
        series_sql,
        re.IGNORECASE,
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} PUBLIC_STATS_SERIES_SQL must bucket by "
        "the request hour"
    )
    assert re.search(r"\bGROUP\s+BY\b[^;]*r\.model_id", series_sql, re.IGNORECASE), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} "
        "PUBLIC_STATS_SERIES_SQL must group by the "
        "hour and the model"
    )
    assert re.search(r"\bLIMIT\s+25\b", series_sql, re.IGNORECASE), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} PUBLIC_STATS_SERIES_SQL must be bounded "
        "by the published model set"
    )

    # The deprecated bucket is not a publishable model, so it never enters the
    # chart either.
    assert re.search(r"model_id\s*!=\s*'__deprecated__'", series_sql, re.IGNORECASE), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} "
        "PUBLIC_STATS_SERIES_SQL must exclude the "
        "deprecated bucket"
    )

    # The read itself carries no parameter.
    assert re.search(
        r"prepare\s*\(\s*PUBLIC_STATS_SERIES_SQL\s*\)", repository_source
    ), (
        f"{USAGE_REPOSITORY.relative_to(ROOT)} the series query must not receive a "
        "caller-selected period"
    )


def test_public_stats_switch_defaults_off() -> None:
    migration = MIGRATION.read_text(encoding="utf-8")
    assert re.search(
        r"\bstats_enabled\s+INTEGER\s+NOT\s+NULL\s+DEFAULT\s+0\b",
        migration,
        re.IGNORECASE,
    ), f"{MIGRATION.relative_to(ROOT)} stats_enabled must default to 0"


def test_public_stats_read_budget_denies_at_capacity_without_eviction() -> None:
    source = PUBLIC_STATS.read_text(encoding="utf-8")
    assert re.search(r"pub\s+struct\s+PublicStatsReadBudget\b", source), (
        f"{PUBLIC_STATS.relative_to(ROOT)} must define PublicStatsReadBudget"
    )
    assert re.search(
        r"pub\s+enum\s+PublicStatsReadVerdict\b[\s\S]*?\bAtCapacity\b", source
    ), f"{PUBLIC_STATS.relative_to(ROOT)} must define the AtCapacity verdict"

    start = source.find("pub fn check(")
    assert start != -1, f"{PUBLIC_STATS.relative_to(ROOT)} budget must define check"
    end = source.find("\n    }", start)
    assert end != -1, f"{PUBLIC_STATS.relative_to(ROOT)} budget check body must close"
    check_body = source[start:end]
    assert re.search(
        r"if\s+buckets\.len\(\)\s*>=\s*PUBLIC_STATS_BUCKET_LIMIT\s*\{\s*"
        r"return\s+PublicStatsReadVerdict::AtCapacity\s*;",
        check_body,
        re.DOTALL,
    ), (
        f"{PUBLIC_STATS.relative_to(ROOT)} budget check must return AtCapacity "
        "when the bucket map is full"
    )
    assert "buckets.remove(" not in check_body, (
        f"{PUBLIC_STATS.relative_to(ROOT)} budget check must not evict a live bucket"
    )
    assert re.search(
        r"buckets\.retain\([^;]*duration_since\(bucket\.started\)\s*<\s*PUBLIC_STATS_READ_WINDOW",
        check_body,
        re.DOTALL,
    ), (
        f"{PUBLIC_STATS.relative_to(ROOT)} budget may only reclaim expired "
        "buckets before capacity"
    )
