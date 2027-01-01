"""Guard M051's operator model-fact supply and its truthful configuration.

The store's producer is the operator path. A benchmark row is written only
through the public reader's own validator, so a written row is a published
row. The external model-info sources have no fetcher in this build, and the
configuration says so rather than promising a source that publishes nothing.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FACTS = ROOT / "rust" / "src" / "operations" / "model_info_facts.rs"
FACTS_PERSISTENCE = ROOT / "rust" / "src" / "db" / "domains" / "model_info_facts.rs"
OPERATOR = ROOT / "rust" / "src" / "operations" / "operator.rs"
OPERATOR_PERSISTENCE = ROOT / "rust" / "src" / "db" / "domains" / "operator.rs"
CONFIG = ROOT / "rust" / "src" / "config.rs"
RUNTIME = ROOT / "rust" / "src" / "runtime.rs"
EXAMPLE = ROOT / "rust" / "config.example.toml"
PUBLIC_STATS = ROOT / "rust" / "src" / "public_stats.rs"
DASHBOARD = ROOT / "rust" / "src" / "server" / "dashboard" / "model_facts.rs"


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def test_the_supply_service_is_the_only_writer_and_validates_with_the_reader() -> None:
    """One service boundary, and one validator shared with the reader."""
    facts = FACTS.read_text(encoding="utf-8")
    assert "validate_public_benchmark_row(" in facts, (
        "the writer must validate with the public reader's own rules"
    )
    assert "public_stats::validate_public_benchmark_row" in facts
    reader = PUBLIC_STATS.read_text(encoding="utf-8")
    assert "pub(crate) fn validate_public_benchmark_row(" in reader
    assert "fn parse_public_benchmarks(" in reader


def test_the_supply_writes_are_audited_and_bounded() -> None:
    """Every write lands with its audit row, and the row count is bounded."""
    facts = FACTS.read_text(encoding="utf-8")
    persistence = FACTS_PERSISTENCE.read_text(encoding="utf-8")
    assert "pub const MAX_BENCHMARKS_PER_MODEL: usize = 32;" in facts
    assert "model_info_db::mutate(" in facts, (
        "writes must use the typed persistence operation"
    )
    assert 'sql_transaction_by_name("model_info_facts.mutate"' in persistence, (
        "the mutation stays atomic"
    )
    assert "INSERT INTO user_admin_audit" in persistence, (
        "the write path must be audited"
    )
    assert "write.audit_action" in persistence, (
        "the operator action reaches the audit row"
    )
    for action in (
        "model_info_benchmark_set",
        "model_info_benchmarks_cleared",
        "model_info_facts_set",
        "model_info_benchmarks_visibility_set",
    ):
        assert action in facts, f"the audit action {action} is missing"


def test_the_operator_provenance_lives_under_the_sources_scope() -> None:
    """The refresh reads the operator's fields from the shared scope."""
    facts = FACTS.read_text(encoding="utf-8")
    provenance = _region(
        facts,
        "fn mark_operator_provenance(",
        "fn normalize_fact(",
    )
    assert '.entry("sources")' in provenance, (
        "the operator's provenance belongs under sources, beside the catalog's"
    )
    operator = OPERATOR.read_text(encoding="utf-8")
    assert 'source_provenance_fields(&provenance, "operator")' in operator


def test_the_catalog_refresh_merges_and_never_weakens_a_catalog_fact() -> None:
    """A refresh updates the catalog's facts and keeps the operator's."""
    operator = OPERATOR.read_text(encoding="utf-8")
    refresh = _region(
        operator,
        "pub async fn refresh_model_info_from_catalog(",
        "pub async fn list_model_info(",
    )
    assert "operator_fields" in refresh, (
        "the refresh must read the operator's fields before it writes"
    )
    assert "provenance_field_source(&operator_fields" in refresh
    assert "detail.insert(" in refresh
    assert "set_catalog_fact(" in refresh
    # The refresh reads the stored row and merges into it, so the object it
    # writes carries the operator's own keys beside the catalog's.
    persistence = OPERATOR_PERSISTENCE.read_text(encoding="utf-8")
    persistence_refresh = _region(
        persistence,
        "pub(crate) async fn refresh_model_info_from_catalog<",
        "pub(crate) async fn list_model_info(",
    )
    assert (
        "SELECT detail_json, provenance_json, status, conflicts_json, "
        in persistence_refresh
    ), "the refresh reads the stored row inside the typed persistence transaction"
    assert (
        "FROM model_info_canonical WHERE model_id = ?1{lock}" in persistence_refresh
    ), "the refresh reads the stored row inside the typed persistence transaction"
    assert "object_from_text(&existing.detail_json)" in refresh
    assert "serde_json::to_string(&Value::Object(detail))" in refresh
    assert "write.detail_json," in persistence_refresh
    assert "write.provenance_json," in persistence_refresh, (
        "the write must carry the merged detail and provenance"
    )


def test_the_provider_projection_publishes_a_listing_time_and_no_release_date() -> None:
    """The catalog row's facts are projected; nothing is inferred."""
    operator = OPERATOR.read_text(encoding="utf-8")
    refresh = _region(
        operator,
        "pub async fn refresh_model_info_from_catalog(",
        "pub async fn list_model_info(",
    )
    assert "INPUT_MODALITIES_KEY" in refresh
    assert '"first_listed_at"' in refresh
    for forbidden in ('"release_date"', '"knowledge_cutoff"', '"author"'):
        assert forbidden not in refresh, f"the refresh must not publish {forbidden}"


def test_the_external_sources_are_truthful_in_the_configuration() -> None:
    """An enabled external source publishes nothing, and the build says so."""
    example = EXAMPLE.read_text(encoding="utf-8")
    assert "no fetcher" in example, (
        "the configuration example must state that no fetcher exists"
    )
    assert "publishes" in example
    config = CONFIG.read_text(encoding="utf-8")
    assert "pub fn external_source_notice(&self) -> Option<String>" in config
    notice = _region(
        config,
        "pub fn external_source_notice(&self) -> Option<String>",
        "#[derive(Debug, Clone, Deserialize, Serialize)]",
    )
    assert "no fetcher in this build" in notice
    assert "publish nothing" in notice
    runtime = RUNTIME.read_text(encoding="utf-8")
    assert "fn warn_inert_external_model_info_sources(" in runtime
    assert "fn model_info_sources_check_line(" in runtime
    assert "external_source_notice()" in runtime


def test_the_console_form_and_the_command_line_share_the_service() -> None:
    """One service, two operator surfaces."""
    dashboard = DASHBOARD.read_text(encoding="utf-8")
    assert "crate::operations::model_info_facts::set_benchmark(" in dashboard
    assert "crate::operations::model_info_facts::set_facts(" in dashboard
    assert "crate::operations::model_info_facts::clear_benchmarks(" in dashboard
    assert "csrf_valid(" in dashboard, "the console write is CSRF-checked"
    assert "admin_only(" in dashboard, "the console write is administrator-fenced"
    runtime = RUNTIME.read_text(encoding="utf-8")
    assert "crate::operations::model_info_facts::set_benchmark(" in runtime
    assert "crate::operations::model_info_facts::set_facts(" in runtime
    assert "crate::operations::model_info_facts::set_hide_benchmark_sources(" in runtime


def test_the_service_is_the_only_model_info_supply_module() -> None:
    """There is one service boundary, not two."""
    library = (ROOT / "rust" / "src" / "lib.rs").read_text(encoding="utf-8")
    assert "pub mod model_info_supply;" not in library, (
        "a second model-info supply module would be a second service boundary"
    )
    modules = re.findall(r"pub mod (model_info\w*);", library)
    assert modules == [], f"the model-info service lives under operations: {modules}"
