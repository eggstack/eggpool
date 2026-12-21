"""Guard the shared persistence boundary and its schema manifest."""

from __future__ import annotations

import json
import re
import sqlite3
from pathlib import Path

ROOT = Path(__file__).parents[2]
SRC = ROOT / "rust/src"
MIGRATIONS = ROOT / "rust/assets/db/migrations"
MANIFEST = ROOT / "rust/assets/db/schema_manifest.json"
CONTRACT_TEST = ROOT / "rust/tests/persistence_contract.rs"

SQL_QUOTE = re.compile(
    r"""(?is)(?:"|')[ \t\r\n]*(?:INSERT[ \t\r\n]+INTO(?![A-Za-z0-9_])|"""
    r"""UPDATE[ \t\r\n]+[A-Za-z_][A-Za-z0-9_]*[ \t\r\n]+SET(?![A-Za-z0-9_])|"""
    r"""DELETE[ \t\r\n]+FROM(?![A-Za-z0-9_])|"""
    r"""CREATE[ \t\r\n]+(?:TABLE|INDEX|TRIGGER|"""
    r"""UNIQUE[ \t\r\n]+INDEX)(?![A-Za-z0-9_])|"""
    r"""ALTER[ \t\r\n]+TABLE(?![A-Za-z0-9_])|"""
    r"""DROP[ \t\r\n]+(?:TABLE|INDEX|TRIGGER)(?![A-Za-z0-9_])|"""
    r"""PRAGMA(?![A-Za-z0-9_])|"""
    r"""WITH[ \t\r\n]+[A-Za-z_][A-Za-z0-9_]*[ \t\r\n]+AS(?![A-Za-z0-9_]))"""
)
SELECT_QUOTE = re.compile(
    r"(?is)(?P<quote>[\"'])[ \t\r\n]*"
    r"(?P<keyword>select)(?![A-Za-z0-9_])(?P<body>.*?)(?P=quote)"
)
SELECT_SQL_SIGNAL = re.compile(
    r"(?i)(?:\bFROM\b|\*|[0-9]|_|%|'|\bEXISTS\b|\bCOUNT\b|"
    r"\bCASE\b|\bjson_|\bcoalesce\b|\bCAST\b|\browid\b)"
)
DRIVER = re.compile(r"(?<![A-Za-z0-9_])(?:rusqlite|tokio_rusqlite)(?![A-Za-z0-9_])")

# Unported modules allowed to keep their existing SQL and driver references
# until public-production M003-M005 port them by domain. Each entry is
# (quoted-SQL occurrences, lines importing a driver). A new offender or a
# higher count fails; porting removes entries in later milestones.
ALLOWED_UNPORTED: dict[str, tuple[int, int]] = {}


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _scan_text(text: str) -> tuple[int, int]:
    sql = len(SQL_QUOTE.findall(text))
    sql += sum(
        1
        for match in SELECT_QUOTE.finditer(text)
        if match.group("keyword") == "SELECT"
        or SELECT_SQL_SIGNAL.search(match.group("body"))
    )
    driver = sum(1 for line in text.splitlines() if DRIVER.search(line))
    return sql, driver


def _scan_workspace() -> dict[str, tuple[int, int]]:
    scanned: dict[str, tuple[int, int]] = {}
    for path in sorted(SRC.rglob("*.rs")):
        relative = path.relative_to(SRC).as_posix()
        if relative.startswith("db/"):
            continue
        counts = _scan_text(_read(path))
        if counts != (0, 0):
            scanned[relative] = counts
    return scanned


def _violations(files: dict[str, str]) -> list[str]:
    offenders: list[str] = []
    for relative, text in sorted(files.items()):
        sql, driver = _scan_text(text)
        if sql == 0 and driver == 0:
            continue
        allowed = ALLOWED_UNPORTED.get(relative)
        if allowed is None:
            offenders.append(f"{relative} adds SQL/driver use outside the adapter")
        elif sql > allowed[0] or driver > allowed[1]:
            offenders.append(
                f"{relative} raises unported SQL/driver use from {allowed} "
                f"to {(sql, driver)}"
            )
    return offenders


def test_only_backend_adapters_import_drivers_or_embed_new_sql() -> None:
    scanned = _scan_workspace()
    assert scanned == {}, f"SQL/driver use remains outside rust/src/db/: {scanned}"
    assert not ALLOWED_UNPORTED, f"domain allowances remain: {ALLOWED_UNPORTED}"


def test_boundary_guard_detects_a_deliberate_new_offender() -> None:
    offenders = _violations(
        {
            "domain/new.rs": (
                'pub fn query() { let _ = "SELECT * FROM accounts"; }\n'
                "use tokio_rusqlite::Connection;\n"
            )
        }
    )
    assert offenders == ["domain/new.rs adds SQL/driver use outside the adapter"]


PORTED_M003_MODULES = (
    "identity.rs",
    "web_session.rs",
    "registration.rs",
    "model_policy.rs",
    "routing_policy.rs",
    "security_events.rs",
    "operations/operator.rs",
    "reload.rs",
    "runtime_lifecycle/recovery.rs",
    "accounts/registry.rs",
    "server/middleware.rs",
)


def test_boundary_guard_fails_on_reintroduced_sql_in_a_ported_module() -> None:
    assert not (set(PORTED_M003_MODULES) & set(ALLOWED_UNPORTED))
    for relative in PORTED_M003_MODULES:
        offenders = _violations(
            {
                relative: (
                    'pub fn query() { let _ = "SELECT * FROM users"; }\n'
                    "use tokio_rusqlite::Connection;\n"
                )
            }
        )
        assert offenders == [f"{relative} adds SQL/driver use outside the adapter"]


PORTED_M004_MODULES = (
    "user_budget.rs",
    "instance_budget.rs",
    "commercial_plan.rs",
    "billing/funding_source.rs",
    "request/admission_facts.rs",
    "billing/delivery.rs",
    "billing/ledger.rs",
    "billing/mod.rs",
    "billing/payments.rs",
    "billing/tariff.rs",
    "coordinator/endpoints.rs",
    "coordinator/finalization.rs",
    "coordinator/publication.rs",
    "coordinator/reconciliation.rs",
    "personal_upstream.rs",
)


def test_boundary_guard_fails_on_reintroduced_sql_in_m005_ported_modules() -> None:
    assert not (set(PORTED_M005_MODULES) & set(ALLOWED_UNPORTED))
    for relative in PORTED_M005_MODULES:
        offenders = _violations(
            {
                relative: (
                    'pub fn query() { let _ = "SELECT * FROM models"; }\n'
                    "use tokio_rusqlite::Connection;\n"
                )
            }
        )
        assert offenders == [f"{relative} adds SQL/driver use outside the adapter"]


def test_boundary_guard_fails_on_reintroduced_sql_in_m004_ported_modules() -> None:
    assert len(PORTED_M004_MODULES) == 15
    assert not (set(PORTED_M004_MODULES) & set(ALLOWED_UNPORTED))
    for relative in PORTED_M004_MODULES:
        offenders = _violations(
            {
                relative: (
                    'pub fn query() { let _ = "SELECT * FROM requests"; }\n'
                    "use tokio_rusqlite::Connection;\n"
                )
            }
        )
        assert offenders == [f"{relative} adds SQL/driver use outside the adapter"]


PORTED_M005_MODULES = (
    "public_offering.rs",
    "public_site_content.rs",
    "public_stats.rs",
    "server/public_site.rs",
    "public_site_docs.rs",
    "catalog/reads.rs",
    "catalog/cache.rs",
    "catalog/refresh.rs",
    "health/repository.rs",
    "server/health.rs",
    "operations/backup.rs",
    "operations/model_info_facts.rs",
    "operations/metrics.rs",
    "operations/integrations.rs",
    "operations/operator.rs",
    "runtime.rs",
    "task_supervisor.rs",
    "quota/estimator.rs",
    "server/dashboard/api.rs",
    "server/dashboard/routes.rs",
    "server/dashboard/admin.rs",
    "server/dashboard/tests.rs",
    "server/dashboard/offering.rs",
    "server/dashboard/render/runtime.rs",
    "server/dashboard/render/telemetry.rs",
    "server/dashboard/render/overview.rs",
    "server/dashboard/render/cache.rs",
)


def test_boundary_guard_keeps_adapter_use_inside_db() -> None:
    adapter = "db/sqlite_adapter.rs"
    assert adapter.startswith("db/")
    assert _scan_text('let sql = "SELECT * FROM accounts";') == (1, 0)
    assert _scan_text("use rusqlite::Connection;") == (0, 1)


def test_select_keyword_heuristic_distinguishes_prose_from_sql() -> None:
    assert _scan_text('let prompt = "Select a provider to connect:";') == (0, 0)
    assert _scan_text('let sql = "select * from users";') == (1, 0)


def test_schema_manifest_aligns_with_v88_migration_authority() -> None:
    manifest = json.loads(_read(MANIFEST))
    migration_files = sorted(MIGRATIONS.glob("*.sql"))
    versions = [int(path.name.split("_", 1)[0]) for path in migration_files]
    checksums = json.loads(_read(MIGRATIONS / "checksums.json"))["files"]
    assert len(migration_files) == 88
    assert max(versions) == 88
    assert len(checksums) == 88
    assert set(checksums) == {path.name for path in migration_files}
    assert manifest["schema_version"] == 88
    assert len(manifest["tables"]) == 90
    assert sum(1 for table in manifest["tables"] if table["scope"] == "shared") == 83
    assert (
        sum(1 for table in manifest["tables"] if table["scope"] == "postgre_sql") == 7
    )
    assert len(manifest["triggers"]) == 42
    allowed_types = {
        "integer",
        "real",
        "text",
        "blob",
        "boolean",
        "timestamp",
        "json",
    }
    allowed_scopes = {"shared", "sqlite", "postgre_sql"}
    for table in manifest["tables"]:
        assert table["scope"] in allowed_scopes
        assert table["columns"], f"table {table['name']} has no columns"
        for column in table["columns"]:
            assert column["logical_type"] in allowed_types
            assert isinstance(column["nullable"], bool)
        assert isinstance(table["checks"], list)
        assert isinstance(table["foreign_keys"], list)
        assert isinstance(table["indexes"], list)
        assert isinstance(table["unique_constraints"], list)
    for trigger in manifest["triggers"]:
        assert trigger["scope"] == "sqlite"
        assert trigger["mechanism"] == "sqlite_trigger"
        assert trigger["effects"], f"trigger {trigger['name']} has no effects"
    assert len(manifest["seed_rows"]) == 9
    tables_by_name = {table["name"]: table for table in manifest["tables"]}
    for seed in manifest["seed_rows"]:
        table = tables_by_name[seed["table"]]
        columns = {column["name"] for column in table["columns"]}
        assert seed["columns"], f"seed row for {seed['table']} has no columns"
        assert len(set(seed["columns"])) == len(seed["columns"])
        assert set(seed["columns"]) <= columns
        assert seed["rows"], f"seed row for {seed['table']} has no rows"
        for row in seed["rows"]:
            assert len(row) == len(seed["columns"])
            for value in row:
                assert (
                    value is None
                    or isinstance(value, (str, int))
                    or (isinstance(value, dict) and set(value) == {"expression"})
                )
    text = _read(MANIFEST)
    for marker in ("-----BEGIN", "Bearer ", "sk-"):
        assert marker not in text, f"schema manifest carries secret-like {marker!r}"


def test_security_event_manifest_allows_the_payment_boundary_vocabulary() -> None:
    manifest = json.loads(_read(MANIFEST))
    security_events = next(
        table for table in manifest["tables"] if table["name"] == "security_events"
    )
    checks = {
        check["column"]: check["expression"] for check in security_events["checks"]
    }
    assert "payment_grant_rejected" in checks["event_code"]
    assert "operator_service" in checks["principal_kind"]


def test_seed_rows_match_fresh_sqlite_migrations() -> None:
    manifest = json.loads(_read(MANIFEST))
    connection = sqlite3.connect(":memory:")
    try:
        paths = sorted(
            MIGRATIONS.glob("*.sql"),
            key=lambda item: int(item.name.split("_", 1)[0]),
        )
        for path in paths:
            connection.executescript(path.read_text(encoding="utf-8"))
        for seed in manifest["seed_rows"]:
            table = seed["table"]
            columns = seed["columns"]
            count = connection.execute(f'SELECT count(*) FROM "{table}"').fetchone()
            assert count is not None
            assert count[0] == len(seed["rows"]), f"seed rows for {table} drifted"
            for seed_row in seed["rows"]:
                predicates = []
                parameters = []
                for column, value in zip(columns, seed_row, strict=True):
                    if isinstance(value, dict):
                        continue
                    predicates.append(f'"{column}" IS ?')
                    parameters.append(value)
                where = " AND ".join(predicates) if predicates else "1 = 1"
                found = connection.execute(
                    f'SELECT 1 FROM "{table}" WHERE {where} LIMIT 1', parameters
                ).fetchone()
                assert found is not None, f"missing seed row for {table}: {seed_row!r}"
    finally:
        connection.close()


def test_reusable_contract_suite_is_discovered() -> None:
    text = _read(CONTRACT_TEST)
    assert "trait ContractFixture" in text
    assert "async fn run_case" in text
    assert "ContractCase::ALL" in text
    assert "struct SqliteFixture" in text
    assert "struct BrokenFixture" in text
