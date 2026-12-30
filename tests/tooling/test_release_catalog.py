"""Deterministic contract tests for the installable release catalog."""

from __future__ import annotations

import json
from copy import deepcopy
from pathlib import Path
from typing import Any

import pytest

from scripts.check_release_catalog import (
    CatalogError,
    expanded_release,
    load_and_validate,
    normalize_version,
    validate_catalog,
)

ROOT = Path(__file__).parents[2]
CATALOG_PATH = ROOT / "rust/assets/catalog/installable-releases.json"


def catalog() -> dict[str, Any]:
    with CATALOG_PATH.open(encoding="utf-8") as handle:
        value = json.load(handle)
    assert isinstance(value, dict)
    return value


def releases(value: dict[str, Any]) -> list[dict[str, Any]]:
    raw = value["releases"]
    assert isinstance(raw, list)
    return raw


def test_frozen_catalog_is_complete_and_current() -> None:
    value = load_and_validate(CATALOG_PATH)
    summary = validate_catalog(value)
    authority = value["version_authority"]
    assert authority["publication_status"] == "candidate"
    assert authority["native_release_version"] == "0.9.0"

    assert summary == {
        "catalog_version": "release-catalog.v1",
        "native_release_version": authority["native_release_version"],
        "release_count": 61,
        "rollback_count": 8,
    }
    assert value["official_inventory"]["missing_pypi_versions"] == []
    assert value["official_inventory"]["latest_stable_version"] == "0.8.3"
    assert all(
        expanded_release(value, release)["implementation_era"] == "python"
        for release in releases(value)[:-5]
    )
    assert all(
        expanded_release(value, release)["implementation_era"] == "rust"
        for release in releases(value)[-5:]
    )
    assert {
        release["version"]
        for release in releases(value)
        if release["rollback_suitability"] == "compatible-with-schema54"
    } == set(value["rollback_window"]["compatible_versions"])


def test_leading_v_normalization_is_stable() -> None:
    assert normalize_version(" v0.7.4 ") == "0.7.4"
    assert normalize_version("0.8.0") == "0.8.0"


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        ("duplicate", "duplicate release version"),
        ("mutable-source", "source commit is not immutable"),
        ("missing-source", "source commit for"),
        ("unsupported-target", "unsupported target appears"),
        ("secret", "secret-bearing field"),
    ],
)
def test_catalog_rejects_contract_breaking_mutations(
    mutation: str, message: str
) -> None:
    value = deepcopy(catalog())
    first = releases(value)[0]
    if mutation == "duplicate":
        releases(value).append(deepcopy(first))
    elif mutation == "mutable-source":
        first["source_commit"] = "main"
    elif mutation == "missing-source":
        first.pop("source_commit")
    elif mutation == "unsupported-target":
        first["supported_target_classes"] = ["windows"]
    elif mutation == "secret":
        value["unexpected_api_key"] = "placeholder"

    with pytest.raises(CatalogError, match=message):
        validate_catalog(value)


def test_yanked_state_is_explicit_and_representable() -> None:
    value = deepcopy(catalog())
    first = releases(value)[0]
    first["public_release_status"] = "yanked"
    first["yanked"] = True
    validate_catalog(value)


def test_rust_release_requires_wheels_after_artifact_stage_activation() -> None:
    value = deepcopy(catalog())
    value["artifact_stage"] = "active"
    releases(value)[-1].pop("supported_wheels")

    with pytest.raises(CatalogError, match="incomplete supported wheels"):
        validate_catalog(value)


def test_candidate_native_release_placeholder_metadata() -> None:
    value = catalog()
    authority = value["version_authority"]
    version = authority["native_release_version"]
    assert authority["publication_status"] == "candidate"
    assert authority["native_release_source_commit"] is None
    assert authority["rust_cargo_version"] == version
    assert authority["native_release_tag"] == f"v{version}"
    versions = {release["version"] for release in releases(value)}
    assert version in versions
    entry = releases(value)[-1]
    assert entry["version"] == version
    assert entry["implementation_era"] == "rust"
    assert entry["source_commit"] == "0" * 40
    assert entry["public_release_status"] == "unavailable"
    assert entry["pypi_presence"] is False
    assert entry["pypi_files"] == []
    assert entry["unavailable"] is True
    assert entry["yanked"] is False
    assert set(entry["supported_wheels"]) == set(entry["supported_target_classes"])
    assert (
        releases(value)[-2]["version"]
        == value["official_inventory"]["latest_stable_version"]
    )
    previous = expanded_release(value, releases(value)[-2])
    assert previous["implementation_era"] == "rust"
    assert len(previous["pypi_files"]) == 3


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        ("candidate-published", "native release candidate claims published entry"),
        (
            "candidate-commit",
            "candidate native release source commit must be the all-zero placeholder",
        ),
        (
            "candidate-hash",
            "candidate native release cannot claim PyPI artifacts",
        ),
        (
            "candidate-pypi-flag",
            "candidate native release cannot claim PyPI artifacts",
        ),
        (
            "authority-commit",
            "candidate native release cannot claim a source commit",
        ),
    ],
)
def test_candidate_catalog_rejects_false_publication_claims(
    mutation: str, message: str
) -> None:
    value = deepcopy(catalog())
    entry = releases(value)[-1]
    if mutation == "candidate-published":
        entry["public_release_status"] = "published"
    elif mutation == "candidate-commit":
        entry["source_commit"] = "a" * 40
    elif mutation == "candidate-hash":
        entry["pypi_files"] = [
            {
                "filename": (
                    f"eggpool-{entry['version']}-py3-none-"
                    "manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
                ),
                "sha256": "b" * 64,
            }
        ]
    elif mutation == "candidate-pypi-flag":
        entry["pypi_presence"] = True
        entry["pypi_files"] = [
            {
                "filename": (
                    f"eggpool-{entry['version']}-py3-none-"
                    "manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
                ),
                "sha256": "b" * 64,
            }
        ]
    elif mutation == "authority-commit":
        value["version_authority"]["native_release_source_commit"] = "c" * 40

    with pytest.raises(CatalogError, match=message):
        validate_catalog(value)
