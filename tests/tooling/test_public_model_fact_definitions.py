"""Guard the shared one-sentence definitions for public model facts (M048)."""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
FACTS = ROOT / "rust" / "src" / "public_model_facts.rs"


def _region(source: str, start: str, end: str) -> str:
    start_index = source.find(start)
    assert start_index >= 0, f"missing Rust source anchor: {start}"
    end_index = source.find(end, start_index + len(start))
    assert end_index >= 0, f"missing Rust source anchor after {start}: {end}"
    return source[start_index:end_index]


def _validate_fact_definitions(source: str) -> None:
    """Require one and only one sentence for every key emitted by the module."""
    definition_region = _region(
        source,
        "pub const FACT_DEFINITIONS:",
        "/// The definition for one fact key",
    )
    entries = re.findall(
        r'key:\s*"([^"]+)",\s*\n\s*definition:\s*"([^"]+)",',
        definition_region,
    )
    keys = [key for key, _ in entries]
    assert keys, "the fact sheet must define its published facts"
    assert len(keys) == len(set(keys)), f"duplicate fact definitions: {keys}"

    emitted = _region(
        source,
        "pub fn model_facts(",
        "/// Format the durable catalog's Unix-seconds timestamp",
    )
    limit_keys = _region(source, "const fn key(self)", "const fn label(self)")
    published_keys = set(re.findall(r'key:\s*"([^"]+)"', emitted))
    published_keys.update(re.findall(r'=>\s*"([^"]+)"', limit_keys))
    assert set(keys) == published_keys, (
        f"definitions must match emitted fact keys; defined={sorted(keys)}, "
        f"emitted={sorted(published_keys)}"
    )

    for key, definition in entries:
        sentences = [
            part for part in re.split(r"[.!?](?:\s|$)", definition) if part.strip()
        ]
        assert definition.strip() == definition, f"{key}: definition has padding"
        assert definition.endswith((".", "!", "?")), (
            f"{key}: definition must end with sentence punctuation"
        )
        assert len(sentences) == 1, f"{key}: definition must be one sentence"


def test_every_published_fact_has_exactly_one_definition_sentence() -> None:
    """Missing, duplicate, or multi-sentence entries violate the shared contract."""
    _validate_fact_definitions(FACTS.read_text(encoding="utf-8"))


def test_definition_guard_rejects_missing_duplicate_and_multisentence_entries() -> None:
    """Pin the guard against each failure mode it is intended to prevent."""
    source = FACTS.read_text(encoding="utf-8")
    entry_pattern = re.compile(
        r'\s*FactDefinition\s*\{\s*key:\s*"display_name",\s*'
        r'definition:\s*"[^"]+",\s*\},'
    )
    match = entry_pattern.search(source)
    assert match is not None, "the display_name definition fixture exists"

    missing = entry_pattern.sub("", source, count=1)
    with pytest.raises(
        AssertionError, match="definitions must match emitted fact keys"
    ):
        _validate_fact_definitions(missing)

    definition_start = source.index("pub const FACT_DEFINITIONS:")
    array_end = source.index("];", definition_start)
    duplicate = source[:array_end] + match.group(0) + source[array_end:]
    with pytest.raises(AssertionError, match="duplicate fact definitions"):
        _validate_fact_definitions(duplicate)

    multi_sentence = source.replace(
        'definition: "The name this instance shows for the model.",',
        'definition: "The name this instance shows for the model. It is public.",',
        1,
    )
    assert multi_sentence != source, "the multi-sentence mutation was applied"
    with pytest.raises(AssertionError, match="definition must be one sentence"):
        _validate_fact_definitions(multi_sentence)
