"""Guard agreement between the bundled provider asset, docs roster, and examples."""

from __future__ import annotations

import re
import tomllib
from pathlib import Path

import pytest

ROOT = Path(__file__).parents[2]
ASSET = ROOT / "rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml"
DOCS = ROOT / "docs/providers.md"
EXAMPLE = ROOT / "rust/config.example.toml"

STATUS_SECTIONS = {
    "verified providers": "verified",
    "experimental providers": "experimental",
    "unverified providers": "unverified",
}
EXAMPLE_ONLY_SECTION = "example-only providers (not bundled)"

SECTION_HEADING = re.compile(r"^##\s+(?P<title>.+?)\s*$")
TABLE_ROW = re.compile(r"^\|(?P<cells>.*)\|\s*$")
PROVIDER_BLOCK_HEADER = re.compile(r"^#\s+\[providers\.(?P<id>[a-z0-9-]+)\]\s*$")
PROVIDER_FIELD = re.compile(
    r"^#\s+(?P<key>base_url|protocols)\s*=\s*(?P<value>.+?)\s*$"
)


def _cells(line: str) -> list[str] | None:
    match = TABLE_ROW.match(line)
    if match is None:
        return None
    return [cell.strip() for cell in match.group("cells").split("|")]


def _code_value(cell: str) -> str | None:
    stripped = cell.strip()
    if len(stripped) >= 2 and stripped[0] == "`" and stripped[-1] == "`":
        return stripped[1:-1].strip()
    return None


def _documented_providers(
    text: str,
) -> tuple[dict[str, list[str]], dict[str, str]]:
    """Return status-section memberships and example-only base URLs."""
    memberships: dict[str, list[str]] = {}
    example_only: dict[str, str] = {}
    section: str | None = None
    for line in text.splitlines():
        heading = SECTION_HEADING.match(line)
        if heading:
            section = heading.group("title").strip().lower()
            continue
        cells = _cells(line)
        if cells is None or len(cells) < 2:
            continue
        provider_id = _code_value(cells[1])
        if provider_id is None:
            continue
        if section in STATUS_SECTIONS:
            memberships.setdefault(provider_id, []).append(STATUS_SECTIONS[section])
        elif section == EXAMPLE_ONLY_SECTION:
            if len(cells) < 3:
                raise AssertionError(
                    f"{DOCS}: example-only row for {provider_id} has no base URL"
                )
            base_url = _code_value(cells[2])
            if base_url is None:
                raise AssertionError(
                    f"{DOCS}: example-only row for {provider_id} has no base URL"
                )
            if provider_id in example_only:
                raise AssertionError(
                    f"{DOCS}: duplicate example-only row for {provider_id}"
                )
            example_only[provider_id] = base_url
    return memberships, example_only


def _example_blocks(text: str) -> dict[str, dict[str, object]]:
    """Return each commented top-level provider block's base URL and protocols."""
    blocks: dict[str, dict[str, object]] = {}
    current: dict[str, object] | None = None
    current_id: str | None = None
    in_top_level_fields = False
    for line in text.splitlines():
        header = PROVIDER_BLOCK_HEADER.match(line)
        if header:
            current_id = header.group("id")
            if current_id in blocks:
                raise AssertionError(
                    f"{EXAMPLE}: duplicate provider block for {current_id}"
                )
            current = {}
            blocks[current_id] = current
            in_top_level_fields = True
            continue
        if current is None:
            continue
        if line.startswith("# ["):
            in_top_level_fields = False
            continue
        if not line.startswith("#"):
            in_top_level_fields = False
            continue
        if not in_top_level_fields:
            continue
        field = PROVIDER_FIELD.match(line)
        if field is None:
            continue
        key = field.group("key")
        raw = field.group("value").strip()
        if key == "base_url":
            if not (raw.startswith('"') and raw.endswith('"')):
                raise AssertionError(
                    f"{EXAMPLE}: {current_id} base_url is not a quoted string"
                )
            current["base_url"] = raw[1:-1]
        else:
            protocols = re.findall(r'"([^"]+)"', raw)
            if not protocols:
                raise AssertionError(
                    f"{EXAMPLE}: {current_id} protocols has no quoted values"
                )
            current["protocols"] = protocols
    return blocks


def assert_publication_consistent(
    asset_text: str, docs_text: str, example_text: str
) -> None:
    """Assert the asset, published roster, and example blocks agree."""
    asset = tomllib.loads(asset_text)
    bundled = {
        provider_id: str(profile["status"])
        for provider_id, profile in asset["providers"].items()
    }
    memberships, example_only_docs = _documented_providers(docs_text)
    blocks = _example_blocks(example_text)

    for provider_id, status in sorted(bundled.items()):
        sections = memberships.get(provider_id, [])
        if sections != [status]:
            raise AssertionError(
                f"{DOCS}: bundled provider {provider_id} is listed in "
                f"{sections or ['no status section']} but its asset status "
                f"is {status!r}"
            )
    extras = sorted(
        provider_id
        for provider_id, sections in memberships.items()
        if sections and provider_id not in bundled
    )
    if extras:
        raise AssertionError(
            f"{DOCS}: non-bundled provider(s) listed in bundled status sections: "
            f"{extras}"
        )

    example_only_actual = sorted(set(blocks) - set(bundled))
    if sorted(example_only_docs) != example_only_actual:
        raise AssertionError(
            f"{DOCS}: example-only table ids {sorted(example_only_docs)} do not "
            f"match {EXAMPLE}: example-only block ids {example_only_actual}"
        )
    for provider_id in example_only_actual:
        base_url = blocks[provider_id].get("base_url")
        if base_url != example_only_docs[provider_id]:
            raise AssertionError(
                f"{DOCS}: example-only {provider_id} base URL "
                f"{example_only_docs[provider_id]!r} does not match {EXAMPLE} "
                f"base URL {base_url!r}"
            )
    for provider_id in sorted(set(blocks) & set(bundled)):
        block = blocks[provider_id]
        asset_profile = asset["providers"][provider_id]
        base_url = block.get("base_url")
        if base_url != asset_profile["base_url"]:
            raise AssertionError(
                f"{EXAMPLE}: bundled provider {provider_id} base URL {base_url!r} "
                f"does not match {ASSET} base URL {asset_profile['base_url']!r}"
            )
        protocols = block.get("protocols")
        expected_protocols = list(asset_profile["protocols"])
        if protocols != expected_protocols:
            raise AssertionError(
                f"{EXAMPLE}: bundled provider {provider_id} protocols "
                f"{protocols!r} do not match {ASSET} protocols "
                f"{expected_protocols!r}"
            )


def test_provider_roster_publication_matches_asset_and_examples() -> None:
    assert_publication_consistent(
        ASSET.read_text(encoding="utf-8"),
        DOCS.read_text(encoding="utf-8"),
        EXAMPLE.read_text(encoding="utf-8"),
    )


def _move_status_row(docs: str) -> str:
    row_prefix = "| Google Gemini (native) | `gemini-native` |"
    row = next(line for line in docs.splitlines() if line.startswith(row_prefix))
    moved = docs.replace(row + "\n", "", 1)
    anchor = "| OpenRouter | `openrouter` |"
    assert anchor in moved
    return moved.replace(anchor, row + "\n" + anchor, 1)


def test_guard_rejects_status_group_drift() -> None:
    docs = DOCS.read_text(encoding="utf-8")
    with pytest.raises(AssertionError, match="gemini-native"):
        assert_publication_consistent(
            ASSET.read_text(encoding="utf-8"),
            _move_status_row(docs),
            EXAMPLE.read_text(encoding="utf-8"),
        )


def test_guard_rejects_example_only_url_drift() -> None:
    example = EXAMPLE.read_text(encoding="utf-8")
    corrected = '# base_url = "https://api.novita.ai/openai/v1"'
    mutated = example.replace(
        corrected, '# base_url = "https://api.novita.ai/openai"', 1
    )
    assert mutated != example
    with pytest.raises(AssertionError, match="novita"):
        assert_publication_consistent(
            ASSET.read_text(encoding="utf-8"),
            DOCS.read_text(encoding="utf-8"),
            mutated,
        )
