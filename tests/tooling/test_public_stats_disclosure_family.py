"""Guard ADR-0032's disclosure family and trusted country-only write path."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
USAGE_REPOSITORY = ROOT / "rust" / "src" / "db" / "domains" / "usage.rs"
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"
PUBLIC_STATS_PERSISTENCE = ROOT / "rust" / "src" / "db" / "domains" / "public_stats.rs"
PUBLIC_SITE = ROOT / "rust" / "src" / "server" / "public_site.rs"
AUTH = ROOT / "rust" / "src" / "server" / "auth.rs"
INFERENCE = ROOT / "rust" / "src" / "server" / "inference.rs"
PUBLICATION = ROOT / "rust" / "src" / "coordinator" / "publication.rs"
HOT_STATEMENTS = ROOT / "rust" / "src" / "db" / "hot_statements.rs"

PUBLIC_STATS_SQL_PREFIXES = (
    "PUBLIC_STATS_",
    "PUBLIC_WEEK_",
    "PUBLIC_MONTH_",
    "PUBLIC_PERIOD_",
)
FORBIDDEN_PUBLIC_FACTS = re.compile(
    r"\b(?:account_(?:id|name)|credential_id|auth_epoch|"
    r"(?:[a-z_]*cost[a-z0-9_]*|currency)|"
    r"(?:[a-z_]*bytes[a-z0-9_]*|[a-z_]*byte_(?:count|size|length|total|in|out)[a-z0-9_]*))\b",
    re.IGNORECASE,
)
RAW_ADDRESS_COLUMNS = re.compile(
    r"\b(?:client_ip|client_address|ip_address|remote_addr|peer_ip|socket_addr)\b",
    re.IGNORECASE,
)


def _sql_constants(source: str) -> dict[str, str]:
    pattern = re.compile(
        r'pub\(crate\)\s+const\s+(PUBLIC_[A-Z0-9_]+_SQL)\s*:\s*&str\s*=\s*r#"(.*?)"#;',
        re.DOTALL,
    )
    return dict(pattern.findall(source))


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def _queries_naming(queries: dict[str, str], column: str) -> set[str]:
    return {
        name
        for name, sql in queries.items()
        if re.search(rf"\b{re.escape(column)}\b", sql, re.IGNORECASE)
    }


def test_public_query_dimensions_are_admitted_to_one_query_each() -> None:
    """ADR-0032 replaces blanket denials with exactly three narrow query exceptions."""
    repository = USAGE_REPOSITORY.read_text(encoding="utf-8")
    queries = _sql_constants(repository)
    assert len(queries) >= 20, (
        "the public query inventory must include the period family"
    )
    assert all(name.startswith(PUBLIC_STATS_SQL_PREFIXES) for name in queries)

    allowlists = {
        "provider_id": {"PUBLIC_PERIOD_PROVIDER_SHARES_SQL"},
        "user_id": {
            "PUBLIC_STATS_MEMBER_COUNT_SQL",
            "PUBLIC_STATS_WEEKLY_RETENTION_SQL",
        },
        "client_country": {"PUBLIC_PERIOD_GEOGRAPHY_SQL"},
    }
    for column, allowed in allowlists.items():
        actual = _queries_naming(queries, column)
        assert actual == allowed, (
            f"{column} may appear only in {sorted(allowed)}; found {sorted(actual)}"
        )

    forbidden = {
        name: sorted(match.group(0) for match in FORBIDDEN_PUBLIC_FACTS.finditer(sql))
        for name, sql in queries.items()
        if FORBIDDEN_PUBLIC_FACTS.search(sql)
    }
    assert not forbidden, f"public query selects a forbidden fact: {forbidden}"
    raw_addresses = {
        name: sorted({match.group(0) for match in RAW_ADDRESS_COLUMNS.finditer(sql)})
        for name, sql in queries.items()
        if RAW_ADDRESS_COLUMNS.search(sql)
    }
    assert not raw_addresses, (
        f"raw client-address columns reach public SQL: {raw_addresses}"
    )

    # Keep the allowlist check honest: adding provider_id to any other public
    # query must fail, even though the dedicated share query is permitted.
    bad_queries = dict(queries)
    bad_queries["PUBLIC_PERIOD_REQUEST_TOTALS_SQL"] += "\n-- provider_id"
    assert bad_queries != queries, (
        "the known-bad provider sample could not be constructed"
    )
    assert _queries_naming(bad_queries, "provider_id") == {
        "PUBLIC_PERIOD_PROVIDER_SHARES_SQL",
        "PUBLIC_PERIOD_REQUEST_TOTALS_SQL",
    }, "the query allowlist detector must catch provider_id outside its one exception"


def test_sensitive_share_queries_have_bounded_sources_and_thresholds() -> None:
    """ADR-0032 withholds small groups and binds each share to its permitted store."""
    repository = USAGE_REPOSITORY.read_text(encoding="utf-8")
    queries = _sql_constants(repository)
    provider = queries["PUBLIC_PERIOD_PROVIDER_SHARES_SQL"]
    geography = queries["PUBLIC_PERIOD_GEOGRAPHY_SQL"]
    members = queries["PUBLIC_STATS_MEMBER_COUNT_SQL"]
    retention = queries["PUBLIC_STATS_WEEKLY_RETENTION_SQL"]

    assert re.search(r"\bFROM\s+usage_rollups\b", provider, re.IGNORECASE)
    assert re.search(r"\bGROUP\s+BY\s+provider_id\b", provider, re.IGNORECASE)
    assert not re.search(r"\b(?:model_id|account_id)\b", provider, re.IGNORECASE), (
        "provider share must not expose a model/account breakdown"
    )
    assert re.search(r"\bFROM\s+requests\b", geography, re.IGNORECASE)
    assert "COUNT(DISTINCT user_id)" in members, (
        "distinct-member count must use COUNT(DISTINCT user_id), "
        "excluding NULL identities"
    )
    assert "user_id IS NOT NULL" in retention
    assert "member_count >= 5" in repository
    assert "cohort_members >= 5" in repository

    provider_projection = _region(
        PUBLIC_STATS.read_text(encoding="utf-8"),
        "pub(crate) fn project_provider_shares(",
        "pub(crate) fn project_author_shares(",
    )
    assert (
        "i128::from(requests) * 100 < i128::from(total_requests)" in provider_projection
    ), (
        "strictly less than one percent must be aggregated; exactly one "
        "percent may be named"
    )
    assert 'provider_id: "Other providers".to_owned()' in provider_projection

    geography_projection = _region(
        PUBLIC_STATS.read_text(encoding="utf-8"),
        "pub(crate) fn project_geography_shares(",
        "/// Derive the estimated p50 and p99 from the code-owned bucket counts.",
    )
    assert "if requests < 5" in geography_projection
    assert 'country: "Other countries".to_owned()' in geography_projection

    # A cohort or member count is represented as withheld, never as a smaller
    # published count; withheld prose remains a page-layer contract.
    assert "distinct_members = member_count >= 5" in repository
    assert "retention_available = cohort_members >= 5" in repository
    assert "withheld: !distinct_members" in repository
    assert "withheld: !retention_available" in repository


def test_authorship_is_operator_mapped_and_benchmarks_are_separate_from_traffic() -> (
    None
):
    """ADR-0032 forbids inferred authors and keeps attributed scores separate."""
    stats = PUBLIC_STATS.read_text(encoding="utf-8")
    author_projection = _region(
        stats,
        "pub(crate) fn project_author_shares(",
        "pub(crate) fn project_geography_shares(",
    )
    assert "model_authors: &BTreeMap<String, String>" in author_projection
    assert "model_authors.get(&model_id).cloned()" in author_projection
    assert "BTreeMap::<Option<String>, i64>::new()" in author_projection, (
        "unmapped models must remain one None-author aggregate, "
        "not acquire an inferred author"
    )
    assert not re.search(
        r"(?:provider_id|split\s*\(|catalog|family)", author_projection
    )

    benchmark = _region(
        stats,
        "fn parse_public_benchmarks(",
        "/// Read the published benchmark projection",
    )
    for field in (
        'get("score")',
        'get("source")',
        'get("observed_at")',
        "observed_age",
    ):
        assert field in benchmark, f"public benchmark must require {field}"
    assert "let sources_hidden" in stats and "if sources_hidden" in stats
    stats_persistence = PUBLIC_STATS_PERSISTENCE.read_text(encoding="utf-8")
    assert "PUBLIC_BENCHMARK_METADATA_SQL" in stats_persistence
    period_stats = _region(stats, "pub struct PublicPeriodStats", "pub fn share_pct(")
    assert "benchmark" not in period_stats.lower(), (
        "benchmark scores must not be included in a traffic-statistics figure"
    )

    public_surface = PUBLIC_SITE.read_text(encoding="utf-8").lower()
    stats_module = stats.lower()
    assert "per session" not in public_surface and "per session" not in stats_module, (
        "the public statistics surface must not define or publish a session figure"
    )
    assert not any(
        re.search(
            r"\b(?:currency|cost_microdollars|cost_per_session)\b", sql, re.IGNORECASE
        )
        for sql in _sql_constants(USAGE_REPOSITORY.read_text(encoding="utf-8")).values()
    ), "public statistics queries must not select cost or currency figures"


def test_country_capture_uses_trusted_ingress_and_stores_country_only() -> None:
    """ADR-0032 permits country-only capture at trusted ingress."""
    auth = AUTH.read_text(encoding="utf-8")
    throttle = _region(
        auth, "pub(super) fn throttle_peer_ip(", "/// Resolve the client address"
    )
    resolver = _region(
        auth, "pub(super) fn trusted_client_ip(", "pub(super) fn request_country("
    )
    country = _region(auth, "pub(super) fn request_country(", "fn trusted_proxy(")
    assert "trusted_client_ip(connection, headers, server)" in throttle
    assert "trusted_proxy(peer, server)" in resolver
    assert 'headers.get_all("x-forwarded-for")' in resolver
    assert (
        "trusted_client_ip(connection, headers, server).and_then("
        "public_geo::country_for)" in country
    )

    inference = INFERENCE.read_text(encoding="utf-8")
    ingress_helper = _region(
        inference, "fn request_country(", "pub(super) async fn handle_finite_compact"
    )
    assert "is_operator_public()" in ingress_helper
    assert "return None" in ingress_helper
    assert "super::auth::request_country(connection, headers, server)" in ingress_helper

    publication = PUBLICATION.read_text(encoding="utf-8")
    input_type = _region(
        publication,
        "pub struct PublicationInput",
        "impl std::fmt::Debug for PublicationInput",
    )
    debug_impl = _region(
        publication,
        "impl std::fmt::Debug for PublicationInput",
        "impl PublicationInput",
    )
    assert "client_country: Option<&'static str>" in input_type
    assert "client_ip" not in input_type.lower() and "IpAddr" not in input_type
    assert '.field("client_country"' not in debug_impl
    assert "REQUEST_COUNTRY.scope(country, future).await" in publication

    hot = HOT_STATEMENTS.read_text(encoding="utf-8")
    request_sql = hot[hot.index('"INSERT INTO requests') :]
    request_sql = request_sql[: request_sql.index('",')]
    billing_sql = hot[hot.index("pub(crate) const BILLING_REQUEST_INSERT_SQL") :]
    billing_sql = billing_sql[: billing_sql.index(";")]
    for name, statement in (
        ("request insert", request_sql),
        ("billing request insert", billing_sql),
    ):
        assert "client_country" in statement, f"{name} must persist the country code"
    assert not RAW_ADDRESS_COLUMNS.search(hot), (
        "request insert statements must not store raw address columns"
    )
