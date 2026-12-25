"""Guard shared DB-domain SQL against PostgreSQL-incompatible forms.

SQLite accepts both boolean arithmetic in aggregates and untyped parameter
predicates, while PostgreSQL rejects `SUM(<boolean expression>)` and cannot
infer a parameter type in a bare `?N IS NULL` predicate. The PostgreSQL
regression target executes the affected reads; this guard keeps a new statement
from reintroducing either form.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).parents[2]
DB = ROOT / "rust/src/db"
BASELINE = ROOT / "rust/assets/db/postgres/087_postgres_baseline.sql"

SUM_CALL = re.compile(r"\bSUM\s*\(", re.IGNORECASE)
CASE_KEYWORD = re.compile(r"\bCASE\b", re.IGNORECASE)
BOOLEAN_PREDICATE = re.compile(
    r"(?:=|<>|!=|>=|<=|>|<|\b(?:OR|AND|NOT|IS|LIKE|IN)\b)", re.IGNORECASE
)
NULLABLE_PARAMETER = re.compile(r"\?\d+\s+IS\s+(?:NOT\s+)?NULL", re.IGNORECASE)


def _postgres_boolean_columns() -> frozenset[str]:
    baseline = BASELINE.read_text(encoding="utf-8")
    columns: set[str] = set()
    for table in re.findall(r"CREATE TABLE [A-Za-z0-9_]+ \((.*?)\n\);", baseline, re.S):
        columns.update(
            re.findall(r"(?m)^\s*([A-Za-z_][A-Za-z0-9_]*)\s+BOOLEAN\b", table)
        )
    return frozenset(columns)


def _boolean_sum_violations(text: str, boolean_columns: frozenset[str]) -> list[str]:
    violations: list[str] = []
    for match in SUM_CALL.finditer(text):
        depth = 1
        index = match.end()
        while index < len(text) and depth:
            character = text[index]
            if character == "(":
                depth += 1
            elif character == ")":
                depth -= 1
            index += 1
        if depth:
            continue
        inner = text[match.end() : index - 1].strip()
        if CASE_KEYWORD.search(inner):
            continue
        line = text.count("\n", 0, match.start()) + 1
        if BOOLEAN_PREDICATE.search(inner):
            violations.append(f"line {line}: bare boolean SUM({inner})")
        elif (
            re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", inner)
            and inner.lower() in boolean_columns
        ):
            violations.append(f"line {line}: SUM over boolean column {inner}")
    return violations


def _nullable_parameter_violations(text: str) -> list[str]:
    violations: list[str] = []
    for match in NULLABLE_PARAMETER.finditer(text):
        line = text.count("\n", 0, match.start()) + 1
        violations.append(
            f"line {line}: untyped nullable parameter predicate {match.group(0)!r}"
        )
    return violations


def test_repository_shared_sql_has_no_postgres_incompatible_forms() -> None:
    boolean_columns = _postgres_boolean_columns()
    assert "free" in boolean_columns

    sources = sorted(DB.rglob("*.rs"))
    assert len(sources) > 20, "expected to scan the shared db domain sources"

    violations: list[str] = []
    for path in sources:
        text = path.read_text(encoding="utf-8")
        relative = path.relative_to(ROOT)
        for violation in _boolean_sum_violations(text, boolean_columns):
            violations.append(f"{relative}:{violation}")
        for violation in _nullable_parameter_violations(text):
            violations.append(f"{relative}:{violation}")

    assert not violations, (
        "PostgreSQL-incompatible shared SQL found; use SUM(CASE WHEN ... THEN 1 "
        "ELSE 0 END) and CAST(?N AS TEXT) for nullable string parameters:\n"
        + "\n".join(violations)
    )


def test_guard_rejects_bare_boolean_aggregates() -> None:
    for expression in (
        "SELECT COALESCE(SUM(state = 'pending'), 0) FROM deliveries",
        "SELECT SUM(cache_counter_status='not_reported' "
        "OR cache_counter_status IS NULL) FROM requests",
        "SELECT SUM(cache_read_tokens > 0) FROM requests",
        "SELECT SUM(active) FROM model_info_aliases",
    ):
        assert _boolean_sum_violations(expression, frozenset({"active"})), expression


def test_guard_accepts_portable_aggregates() -> None:
    for expression in (
        "SELECT COALESCE(SUM(CASE WHEN state = 'pending' THEN 1 ELSE 0 END), 0) "
        "FROM deliveries",
        "SELECT COALESCE(SUM(input_tokens), 0), SUM(CASE WHEN volatile_bytes > 0 "
        "THEN 1 ELSE 0 END) FROM requests",
        "SELECT SUM(frequency) OVER (ORDER BY first_byte_ms) FROM histogram",
    ):
        violations = _boolean_sum_violations(expression, frozenset({"active"}))
        assert not violations, expression


def test_guard_rejects_untyped_nullable_parameter_predicates() -> None:
    for expression in (
        "SELECT id FROM bindings WHERE (?1 IS NULL OR user_id = ?1)",
        "SELECT id FROM pings WHERE (?2 IS NOT NULL AND provider_id = ?2)",
    ):
        assert _nullable_parameter_violations(expression), expression


def test_guard_accepts_cast_nullable_parameter_predicates() -> None:
    expression = (
        "SELECT id FROM bindings "
        "WHERE (CAST(?1 AS TEXT) IS NULL OR user_id = CAST(?1 AS TEXT))"
    )
    assert not _nullable_parameter_violations(expression)


def test_guard_scanner_reports_source_line_numbers() -> None:
    text = "SELECT 1\nFROM t\nWHERE (?1 IS NULL OR id = ?1)\n"
    assert _nullable_parameter_violations(text) == [
        "line 3: untyped nullable parameter predicate '?1 IS NULL'"
    ]
    assert _boolean_sum_violations("SELECT 1\n, SUM(flag = 1)\n", frozenset()) == [
        "line 2: bare boolean SUM(flag = 1)"
    ]


if __name__ == "__main__":
    pytest.main([__file__])
