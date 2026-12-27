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
COORDINATION = POSTGRES_DIR / "088_coordination_tables.sql"
EVENT_CODES = POSTGRES_DIR / "089_security_event_payment_codes.sql"
PAYMENT_REPLAY = POSTGRES_DIR / "090_payment_replay_account_scope.sql"
CAPACITY = POSTGRES_DIR / "091_capacity_policy.sql"
DIAGNOSTIC = POSTGRES_DIR / "092_billing_diagnostic.sql"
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
    assert COORDINATION.is_file()
    assert EVENT_CODES.is_file()
    assert PAYMENT_REPLAY.is_file()
    assert CAPACITY.is_file()
    assert DIAGNOSTIC.is_file()
    assert CHECKSUMS.is_file()

    baseline = BASELINE.read_text(encoding="utf-8")
    coordination = COORDINATION.read_text(encoding="utf-8")
    event_codes = EVENT_CODES.read_text(encoding="utf-8")
    payment_replay = PAYMENT_REPLAY.read_text(encoding="utf-8")
    capacity = CAPACITY.read_text(encoding="utf-8")
    diagnostic = DIAGNOSTIC.read_text(encoding="utf-8")
    manifest = _read_json(MANIFEST)
    assert manifest["schema_version"] == 91
    ledger = _read_json(CHECKSUMS)
    files = cast("dict[str, str]", ledger["files"])
    assert set(files) == {
        BASELINE.name,
        COORDINATION.name,
        EVENT_CODES.name,
        PAYMENT_REPLAY.name,
        CAPACITY.name,
        DIAGNOSTIC.name,
    }
    assert files[BASELINE.name] == hashlib.sha256(BASELINE.read_bytes()).hexdigest()
    assert (
        files[COORDINATION.name]
        == hashlib.sha256(COORDINATION.read_bytes()).hexdigest()
    )
    assert (
        files[EVENT_CODES.name] == hashlib.sha256(EVENT_CODES.read_bytes()).hexdigest()
    )
    assert (
        files[PAYMENT_REPLAY.name]
        == hashlib.sha256(PAYMENT_REPLAY.read_bytes()).hexdigest()
    )
    assert files[CAPACITY.name] == hashlib.sha256(CAPACITY.read_bytes()).hexdigest()
    assert files[DIAGNOSTIC.name] == hashlib.sha256(DIAGNOSTIC.read_bytes()).hexdigest()

    postgres_migrations = sorted(POSTGRES_DIR.glob("*.sql"))
    assert [path.name for path in postgres_migrations] == [
        BASELINE.name,
        COORDINATION.name,
        EVENT_CODES.name,
        PAYMENT_REPLAY.name,
        CAPACITY.name,
        DIAGNOSTIC.name,
    ]
    assert "DROP INDEX idx_billing_ledger_postings_source;" in payment_replay
    assert (
        "CREATE UNIQUE INDEX idx_billing_ledger_postings_source ON "
        "billing_ledger_postings (account_id, source_kind, source_id, bucket, kind);"
    ) in payment_replay
    assert "DROP INDEX idx_billing_plan_periods_rail_reference;" in payment_replay
    assert (
        "CREATE UNIQUE INDEX idx_billing_plan_periods_rail_reference ON "
        "billing_plan_periods (account_id, rail_reference) "
        "WHERE rail_reference IS NOT NULL;"
    ) in payment_replay

    shared_tables = [
        table for table in manifest["tables"] if table["scope"] == "shared"
    ]
    coordination_tables = [
        table for table in manifest["tables"] if table["scope"] == "postgre_sql"
    ]
    assert len(shared_tables) == 88
    assert len(coordination_tables) == 7

    baseline_excluded_tables = {
        "capacity_policy",
        "billing_diagnostic_refresh",
        "billing_diagnostic_progress",
        "billing_diagnostic_findings",
        "billing_diagnostic_snapshot",
    }
    baseline_tables = [
        table
        for table in shared_tables
        if table["name"] not in baseline_excluded_tables
    ]
    expected_tables = {str(table["name"]) for table in baseline_tables}
    actual_tables = set(
        re.findall(r"(?m)^CREATE TABLE ([A-Za-z_][A-Za-z0-9_]*)\s*\(", baseline)
    )
    assert actual_tables == expected_tables

    expected_coordination_tables = {str(table["name"]) for table in coordination_tables}
    actual_coordination_tables = set(
        re.findall(r"(?m)^CREATE TABLE ([A-Za-z_][A-Za-z0-9_]*)\s*\(", coordination)
    )
    assert actual_coordination_tables == expected_coordination_tables

    expected_triggers = {
        str(trigger["name"])
        for trigger in manifest["triggers"]
        if trigger["table"] != "capacity_policy"
    }
    actual_triggers = set(
        re.findall(r"(?m)^CREATE TRIGGER ([A-Za-z_][A-Za-z0-9_]*)\b", baseline)
    )
    assert actual_triggers == expected_triggers

    expected_foreign_keys = sum(len(table["foreign_keys"]) for table in shared_tables)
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

    expected_indexes = sum(len(table["indexes"]) for table in baseline_tables)
    assert (
        len(re.findall(r"(?m)^CREATE (?:UNIQUE )?INDEX\b", baseline))
        == expected_indexes
        == 135
    )
    expected_coordination_indexes = sum(
        len(table["indexes"]) for table in coordination_tables
    )
    assert (
        len(re.findall(r"(?m)^CREATE (?:UNIQUE )?INDEX\b", coordination))
        == expected_coordination_indexes
        == 8
    )

    expected_checks = sum(len(table["checks"]) for table in baseline_tables)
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
    assert "CREATE TABLE capacity_policy" in capacity
    assert "CREATE UNIQUE INDEX capacity_policy_key" in capacity
    assert "capacity_policy_revision_insert" in capacity
    assert "capacity_policy_revision_update" in capacity
    assert "capacity_policy_revision_delete" in capacity
    assert "CREATE TABLE billing_diagnostic_refresh" in diagnostic
    assert "CREATE TABLE billing_diagnostic_progress" in diagnostic
    assert "CREATE TABLE billing_diagnostic_findings" in diagnostic
    assert "CREATE TABLE billing_diagnostic_snapshot" in diagnostic
    assert "billing_diagnostic_progress_chk_10" in diagnostic
    assert "billing_diagnostic_snapshot_chk_9" in diagnostic
    assert "CREATE TABLE billing_diagnostic" not in baseline
    assert "DROP CONSTRAINT security_events_chk_1" in event_codes
    assert "DROP CONSTRAINT security_events_chk_4" in event_codes
    assert "payment_grant_rejected" in event_codes
    assert "operator_service" in event_codes
    assert "payment_grant_rejected" not in baseline
    assert "operator_service" not in baseline
    for sql in (baseline, coordination, event_codes, capacity, diagnostic):
        assert not re.search(r"(?im)^\s*(?:BEGIN|COMMIT)\s*;", sql)
        for marker in ("-----BEGIN", "Bearer ", "sk-"):
            assert marker not in sql
        for sqlite_construct in (
            r"\bAUTOINCREMENT\b",
            r"\bWITHOUT\s+ROWID\b",
            r"\bINSERT\s+OR\b",
            r"\bPRAGMA\b",
        ):
            assert re.search(sqlite_construct, sql, re.I) is None
