"""Deterministic release workflow and publication contract tests."""

from __future__ import annotations

import copy
import json
from pathlib import Path

import pytest

from scripts.validate_release_identity import validate_release_identity
from scripts.validate_release_workflow import (
    WorkflowValidationError,
    validate_workflow,
    validate_workflow_text,
)
from scripts.verify_published_release import (
    PublicationVerificationError,
    verify_publication,
)

ROOT = Path(__file__).parents[2]
CATALOG_PATH = ROOT / "rust/assets/catalog/installable-releases.json"
WORKFLOW = ROOT / ".github/workflows/release.yml"
MANIFEST = ROOT / "packaging/release/release-manifest.json"


def _catalog_authority() -> dict[str, object]:
    catalog = json.loads(CATALOG_PATH.read_text(encoding="utf-8"))
    authority = catalog["version_authority"]
    assert isinstance(authority, dict)
    return authority


def _manifest() -> dict[str, object]:
    value = json.loads(MANIFEST.read_text(encoding="utf-8"))
    assert isinstance(value, dict)
    return value


def _public_metadata() -> tuple[dict[str, object], dict[str, object]]:
    manifest = _manifest()
    version = str(manifest["release_version"])
    records = manifest["artifacts"]
    assert isinstance(records, list)
    pypi_urls = []
    github_assets = [
        {"name": "SHA256SUMS"},
        {"name": f"eggpool-{version}-release-manifest.json"},
    ]
    for record in records:
        assert isinstance(record, dict)
        wheel = record["wheel"]
        raw = record["raw"]
        assert isinstance(wheel, dict)
        assert isinstance(raw, dict)
        pypi_urls.append(
            {"filename": wheel["filename"], "digests": {"sha256": wheel["sha256"]}}
        )
        github_assets.append(
            {"name": raw["filename"], "digest": f"sha256:{raw['sha256']}"}
        )
    connect_records = manifest.get("connect_artifacts", [])
    assert isinstance(connect_records, list)
    for entry in connect_records:
        assert isinstance(entry, dict)
        github_assets.append(
            {"name": entry["filename"], "digest": f"sha256:{entry['sha256']}"}
        )
    pypi = {"info": {"version": version}, "urls": pypi_urls}
    github = {
        "tag_name": f"v{version}",
        "draft": False,
        "prerelease": False,
        "assets": github_assets,
    }
    return pypi, github


def test_workflow_has_immutable_jobs_and_separate_publish_authority() -> None:
    summary = validate_workflow(WORKFLOW)
    assert summary["status"] == "pass"
    assert summary["targets"] == ["linux-x86_64", "linux-aarch64", "macos-arm64"]
    assert sorted(summary["connect_targets"]) == [
        "connect-linux-aarch64",
        "connect-linux-x86_64",
        "connect-macos-arm64",
        "connect-windows-x86_64",
    ]
    assert len(summary["jobs"]) == 16
    assert summary["container_platforms"] == ["linux/amd64", "linux/arm64"]
    assert str(summary["container_base_digest"]).startswith("sha256:")


def test_workflow_has_fail_closed_exact_bundle_pypi_recovery() -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    assert "pypi-resume" in text
    assert "source_run_id" in text
    assert "normalize exact failed-run bundle layout" in text
    assert "find dist/publish -type f -name 'eggpool-*-release-manifest.json'" in text
    assert '["sha256sum", "--check", "SHA256SUMS"]' in text
    assert "run-id: ${{ inputs.source_run_id }}" in text
    assert 'run.get("conclusion") != "failure"' in text


@pytest.mark.parametrize(
    ("mutation", "message"),
    [
        (
            lambda text: text.replace(
                "actions/checkout@34e114876b0b11c390a56381ad16ebd13914f8d5",
                "actions/checkout@v4",
                1,
            ),
            "immutable SHA",
        ),
        (
            lambda text: text.replace(
                "attestations: true", "password: ${{ secrets.PYPI_TOKEN }}", 1
            ),
            "secret",
        ),
        (
            lambda text: text.replace(
                "--target-class macos-arm64", "--target-class windows-x86_64", 1
            ),
            "outside the desktop-helper",
        ),
        (
            lambda text: text.replace(
                "repository-url: https://test.pypi.org/legacy/",
                "repository-url: https://pypi.org/legacy/",
                1,
            ),
            "TestPyPI URL",
        ),
    ],
)
def test_workflow_rejects_supply_chain_contract_mutations(
    mutation: object, message: str
) -> None:
    text = WORKFLOW.read_text(encoding="utf-8")
    mutated = mutation(text)  # type: ignore[operator]
    with pytest.raises(WorkflowValidationError, match=message):
        validate_workflow_text(mutated)


def test_release_identity_matches_cargo_and_packaging_contract() -> None:
    authority = _catalog_authority()
    result = validate_release_identity()
    assert result["status"] == "pass"
    assert result["version"] == authority["native_release_version"]


def test_publication_verifier_accepts_exact_manifest_bytes() -> None:
    pypi, github = _public_metadata()
    result = verify_publication(_manifest(), pypi, github)
    assert result == {
        "status": "pass",
        "version": _manifest()["release_version"],
        "wheels": 3,
        "raw_assets": 3,
        "connect_assets": 6,
    }


def test_publication_verifier_accepts_additive_eggpack_manifest_asset() -> None:
    manifest = _manifest()
    pypi, github = _public_metadata()
    assets = github["assets"]
    assert isinstance(assets, list)
    assets.append({"name": "eggpack-release-manifest.v1.json"})

    result = verify_publication(manifest, pypi, github)
    assert result["status"] == "pass"


def test_publication_verifier_still_rejects_unrelated_release_assets() -> None:
    manifest = _manifest()
    pypi, github = _public_metadata()
    assets = github["assets"]
    assert isinstance(assets, list)
    assets.append({"name": "unrelated-release-asset.txt"})

    with pytest.raises(PublicationVerificationError, match="unsupported asset"):
        verify_publication(manifest, pypi, github)


def test_publication_verifier_rejects_missing_github_digest() -> None:
    pypi, github = _public_metadata()
    changed = copy.deepcopy(github)
    assets = changed["assets"]
    assert isinstance(assets, list)
    assets[2].pop("digest")
    with pytest.raises(PublicationVerificationError, match="digest"):
        verify_publication(_manifest(), pypi, changed)


def test_publication_verifier_rejects_source_archives() -> None:
    pypi, github = _public_metadata()
    pypi["urls"].append(
        {"filename": "eggpool-0.8.2.tar.gz", "digests": {"sha256": "0" * 64}}
    )
    with pytest.raises(PublicationVerificationError, match="source archive"):
        verify_publication(_manifest(), pypi, github)
