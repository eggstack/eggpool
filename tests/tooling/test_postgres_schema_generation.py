"""Guard the generated PostgreSQL baseline and checksum ledger."""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Any, cast

ROOT = Path(__file__).resolve().parents[2]
GENERATOR = ROOT / "scripts/generate_postgres_schema.py"
MANIFEST = ROOT / "rust/assets/db/schema_manifest.json"
POSTGRES_DIR = ROOT / "rust/assets/db/postgres"
BASELINE = POSTGRES_DIR / "087_postgres_baseline.sql"
CHECKSUMS = POSTGRES_DIR / "checksums.json"


def _read_json(path: Path) -> dict[str, Any]:
    value = json.loads(path.read_text(encoding="utf-8"))
    assert isinstance(value, dict)
    return cast("dict[str, Any]", value)


def test_postgres_baseline_is_generated_and_matches_manifest() -> None:
    result = subprocess.run(
        [sys.executable, str(GENERATOR), "--check"],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert BASELINE.is_file()
    assert CHECKSUMS.is_file()

    baseline = BASELINE.read_text(encoding="utf-8")
    manifest = _read_json(MANIFEST)
    ledger = _read_json(CHECKSUMS)
    files = cast("dict[str, str]", ledger["files"])
    assert set(files) == {BASELINE.name}
    assert files[BASELINE.name] == hashlib.sha256(BASELINE.read_bytes()).hexdigest()

    postgres_migrations = sorted(POSTGRES_DIR.glob("*.sql"))
    assert [path.name for path in postgres_migrations] == [BASELINE.name]

    expected_tables = {str(table["name"]) for table in manifest["tables"]}
    actual_tables = set(
        re.findall(r"(?m)^CREATE TABLE ([A-Za-z_][A-Za-z0-9_]*)\s*\(", baseline)
    )
    assert actual_tables == expected_tables

    expected_triggers = {str(trigger["name"]) for trigger in manifest["triggers"]}
    actual_triggers = set(
        re.findall(r"(?m)^CREATE TRIGGER ([A-Za-z_][A-Za-z0-9_]*)\b", baseline)
    )
    assert actual_triggers == expected_triggers

    expected_foreign_keys = sum(
        len(table["foreign_keys"]) for table in manifest["tables"]
    )
    assert (
        len(
            re.findall(
                r"\bADD CONSTRAINT [A-Za-z_][A-Za-z0-9_]*_fk_[0-9]+ FOREIGN KEY",
                baseline,
            )
        )
        == expected_foreign_keys
        == 61
    )

    expected_indexes = sum(len(table["indexes"]) for table in manifest["tables"])
    assert (
        len(re.findall(r"(?m)^CREATE (?:UNIQUE )?INDEX\b", baseline))
        == expected_indexes
        == 135
    )

    expected_checks = sum(len(table["checks"]) for table in manifest["tables"])
    assert (
        len(
            re.findall(
                r"\bCONSTRAINT [A-Za-z_][A-Za-z0-9_]*_chk_[0-9]+ CHECK\s*\(", baseline
            )
        )
        == expected_checks
        == 260
    )
    seed_rows = cast("list[dict[str, Any]]", manifest["seed_rows"])
    assert len(seed_rows) == 9
    assert len(re.findall(r"(?m)^INSERT INTO ", baseline)) == len(seed_rows)
    assert set(
        re.findall(r"(?m)^INSERT INTO ([A-Za-z_][A-Za-z0-9_]*)\s*\(", baseline)
    ) == {str(seed["table"]) for seed in seed_rows}
    assert not re.search(r"(?im)^\s*(?:BEGIN|COMMIT)\s*;", baseline)
    for marker in ("-----BEGIN", "Bearer ", "sk-"):
        assert marker not in baseline
    for sqlite_construct in (
        r"\bAUTOINCREMENT\b",
        r"\bWITHOUT\s+ROWID\b",
        r"\bINSERT\s+OR\b",
        r"\bPRAGMA\b",
    ):
        assert re.search(sqlite_construct, baseline, re.I) is None
