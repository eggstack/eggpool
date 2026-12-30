"""Deterministic release docs public metadata and documentation contract tests."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

from scripts.validate_release_docs import validate_release_docs

ROOT = Path(__file__).parents[2]
CATALOG = ROOT / "rust/assets/catalog/installable-releases.json"


def _authority() -> dict[str, object]:
    catalog = json.loads(CATALOG.read_text(encoding="utf-8"))
    authority = catalog["version_authority"]
    assert isinstance(authority, dict)
    return authority


def test_public_metadata_and_docs_are_consistent() -> None:
    authority = _authority()
    assert authority["publication_status"] == "candidate"
    result = validate_release_docs()

    assert result == {
        "status": "pass",
        "version": authority["native_release_version"],
        "targets": ["linux-aarch64", "linux-x86_64", "macos-arm64"],
        "docs_checked": 7,
        "production_release": "guarded until publication",
        "python_reference": "historical external artifacts",
    }


def test_guard_is_machine_readable_and_rejects_root_release_builds() -> None:
    completed = subprocess.run(
        [sys.executable, str(ROOT / "scripts/validate_release_docs.py")],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )

    assert completed.returncode == 0, completed.stderr
    report = json.loads(completed.stdout)
    assert report["status"] == "pass"
    assert report["production_release"] == "guarded until publication"
    workflow = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
    assert "uv build" not in workflow
    assert "uv publish" not in workflow
