"""Guard the public model fact sheet and its provenance (M048).

Every published fact names its class, carries exactly one one-sentence
definition, and reads as unknown when the instance does not hold it. A fact
the instance does not hold is never published as a zero.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FACTS = ROOT / "rust" / "src" / "public_model_facts.rs"
PUBLIC_SITE = ROOT / "rust" / "src" / "server" / "public_site.rs"
PUBLIC_READ_MODELS = ROOT / "rust" / "src" / "db" / "domains" / "public_read_models.rs"


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def test_every_published_fact_has_exactly_one_definition_sentence() -> None:
    """A page and the comparison state the same contract for the same fact."""
    facts = FACTS.read_text(encoding="utf-8")
    definitions = _region(
        facts,
        "pub const FACT_DEFINITIONS:",
        "/// The definition for one fact key",
    )
    entries = re.findall(
        r'key:\s*"([^"]+)",\s*\n\s*definition:\s*"([^"]+)",', definitions
    )
    assert len(entries) >= 8, "the fact sheet publishes at least eight facts"
    for key, definition in entries:
        assert definition.endswith("."), f"{key}: the definition is not a sentence"
        assert definition.count(".") == 1, (
            f"{key}: the definition must be exactly one sentence"
        )
        assert definition.strip() == definition, f"{key}: the definition has padding"
    assert "definition_for(" in facts
    assert "FACT_DEFINITIONS" in facts


def test_the_fact_classes_are_the_five_published_kinds() -> None:
    """A reader can tell a measurement from a declaration from a claim."""
    facts = FACTS.read_text(encoding="utf-8")
    classes = _region(facts, "pub enum FactClass {", "impl FactClass {")
    for variant in (
        "InstanceMeasurement",
        "OperatorDeclaration",
        "UpstreamCatalog",
        "OperatorAuthorMap",
        "ThirdPartyClaim",
    ):
        assert variant in classes, f"the fact class {variant} is missing"
    labels = _region(facts, "impl FactClass {", "/// One published definition")
    assert "This instance's measurement" in labels
    assert "The operator's declaration" in labels
    assert "The upstream catalog" in labels
    assert "The operator's author map" in labels
    assert "A third party's claim" in labels


def test_unknown_is_distinct_from_zero_and_from_an_absent_price() -> None:
    """An absent fact reads as unknown; an absent price is not priced."""
    facts = FACTS.read_text(encoding="utf-8")
    assert 'pub const UNKNOWN: &str = "Unknown";' in facts
    assert 'pub const NOT_PRICED: &str = "Not priced";' in facts
    assert '" (free)"' in facts, (
        "a zero price keeps the free marker and stays distinct from an absent price"
    )
    price = _region(facts, "fn price_fact(", "/// The published benchmark summary")
    assert "NOT_PRICED" in price
    assert "free" in price


def test_the_fact_sheet_publishes_no_forbidden_fact() -> None:
    """No account, provider, credential, cost, member, or request fact."""
    facts = FACTS.read_text(encoding="utf-8")
    for forbidden in (
        "account_id",
        "credential",
        "cost_to_serve",
        "member_id",
        "request_id",
    ):
        assert forbidden not in facts, f"the fact sheet publishes {forbidden}"


def test_the_directory_line_carries_no_benchmark_read() -> None:
    """The directory's read count does not grow with the published set."""
    site = PUBLIC_SITE.read_text(encoding="utf-8")
    directory = _region(
        site,
        "pub(in crate::server) async fn site_models(",
        "/// A public page for one model",
    )
    assert "public_benchmarks" not in directory, (
        "the directory must not read benchmark rows"
    )
    read_models = PUBLIC_READ_MODELS.read_text(encoding="utf-8")
    benchmarks = _region(read_models, "fn read_benchmarks(", "\n}")
    assert (
        "PublishedRead::Directory | PublishedRead::Sitemap => return None" in benchmarks
    ), "directory and sitemap reads must not fetch benchmark rows"
    assert "public_stats::read_benchmark_inputs_on_connection(" in benchmarks
    assert "PublicBenchmarkInputs::new(" in benchmarks
    assert "model_ids" in benchmarks
