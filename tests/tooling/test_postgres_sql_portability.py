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
POSTGRES_SCHEMA = ROOT / "rust/assets/db/postgres"

SUM_CALL = re.compile(r"\bSUM\s*\(", re.IGNORECASE)
CASE_TOKEN = re.compile(r"\b(CASE|END|WHEN|THEN|ELSE)\b", re.IGNORECASE)
BOOLEAN_PREDICATE = re.compile(
    r"(?:=|<>|!=|>=|<=|>|<|\b(?:OR|AND|NOT|IS|LIKE|IN)\b)", re.IGNORECASE
)
BOOLEAN_LITERAL = re.compile(r"\b(?:TRUE|FALSE)\b", re.IGNORECASE)
STRING_LITERAL = re.compile(r"'(?:''|[^'])*'")
IDENTIFIER = re.compile(r"\b([A-Za-z_][A-Za-z0-9_]*)(?:\.([A-Za-z_][A-Za-z0-9_]*))?\b")
NULLABLE_PARAMETER = re.compile(r"\?\d+\s+IS\s+(?:NOT\s+)?NULL", re.IGNORECASE)
SCALAR_MIN_MAX_CALL = re.compile(r"\b(?:MIN|MAX)\s*\(")
CREATE_TABLE = re.compile(
    r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?[A-Za-z0-9_]+\s*\((.*?)\n\);",
    re.IGNORECASE | re.DOTALL,
)
BOOLEAN_COLUMN = re.compile(
    r"(?m)^\s*([A-Za-z_][A-Za-z0-9_]*)\s+BOOLEAN\b", re.IGNORECASE
)
ALTER_BOOLEAN_COLUMN = re.compile(
    r"ALTER\s+TABLE\s+[A-Za-z0-9_]+\s+ADD\s+(?:COLUMN\s+)?"
    r"([A-Za-z_][A-Za-z0-9_]*)\s+BOOLEAN\b",
    re.IGNORECASE,
)


def _postgres_boolean_columns(directory: Path = POSTGRES_SCHEMA) -> frozenset[str]:
    columns: set[str] = set()
    for path in sorted(directory.glob("*.sql")):
        text = path.read_text(encoding="utf-8")
        for table in CREATE_TABLE.findall(text):
            columns.update(BOOLEAN_COLUMN.findall(table))
        columns.update(ALTER_BOOLEAN_COLUMN.findall(text))
    return frozenset(columns)


def _strip_sql_strings(text: str) -> str:
    return STRING_LITERAL.sub("''", text)


def _without_case_blocks(text: str) -> str:
    output: list[str] = []
    depth = 0
    cursor = 0
    for match in CASE_TOKEN.finditer(text):
        keyword = match.group(1).upper()
        if keyword == "CASE":
            if depth == 0:
                output.append(text[cursor : match.start()])
            depth += 1
        elif keyword == "END" and depth > 0:
            depth -= 1
            if depth == 0:
                output.append(" 1 ")
                cursor = match.end()
    if depth == 0:
        output.append(text[cursor:])
    return "".join(output)


def _case_block_contents(text: str) -> list[str]:
    contents: list[str] = []
    depth = 0
    start = 0
    for match in CASE_TOKEN.finditer(text):
        keyword = match.group(1).upper()
        if keyword == "CASE":
            if depth == 0:
                start = match.end()
            depth += 1
        elif keyword == "END" and depth > 0:
            depth -= 1
            if depth == 0:
                contents.append(text[start : match.start()])
    return contents


def _case_result_expressions(inner: str) -> list[str]:
    results: list[str] = []
    for content in _case_block_contents(inner):
        depth = 0
        collecting = False
        branch_start = 0
        for match in CASE_TOKEN.finditer(content):
            keyword = match.group(1).upper()
            if keyword == "CASE":
                depth += 1
            elif keyword == "END" and depth > 0:
                depth -= 1
            elif depth == 0 and keyword in {"WHEN", "THEN", "ELSE"}:
                if collecting:
                    results.append(content[branch_start : match.start()])
                    collecting = False
                if keyword in {"THEN", "ELSE"}:
                    branch_start = match.end()
                    collecting = True
        if collecting:
            results.append(content[branch_start:])
    return results


def _boolean_column_reference(
    expression: str, boolean_columns: frozenset[str]
) -> str | None:
    for match in IDENTIFIER.finditer(expression):
        candidate = (match.group(2) or match.group(1)).lower()
        if candidate in boolean_columns:
            return candidate
    return None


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
        line = text.count("\n", 0, match.start()) + 1
        outside_case = _strip_sql_strings(_without_case_blocks(inner))
        reason: str | None = None
        if BOOLEAN_PREDICATE.search(outside_case):
            reason = f"bare boolean SUM({inner})"
        else:
            column = _boolean_column_reference(outside_case, boolean_columns)
            if column is not None:
                reason = f"SUM over boolean column {column}"
        if reason is None:
            for result in _case_result_expressions(inner):
                result_text = _strip_sql_strings(_without_case_blocks(result))
                if BOOLEAN_PREDICATE.search(result_text) or BOOLEAN_LITERAL.search(
                    result_text
                ):
                    reason = f"boolean CASE result in SUM({inner})"
                    break
                column = _boolean_column_reference(result_text, boolean_columns)
                if column is not None:
                    reason = f"boolean CASE result {column} in SUM({inner})"
                    break
        if reason is not None:
            violations.append(f"line {line}: {reason}")
    return violations


def _scalar_min_max_violations(text: str) -> list[str]:
    violations: list[str] = []
    for match in SCALAR_MIN_MAX_CALL.finditer(text):
        depth = 1
        index = match.end()
        comma_at: int | None = None
        while index < len(text) and depth:
            character = text[index]
            if character in {"'", '"'}:
                quote = character
                index += 1
                while index < len(text):
                    if text[index] == quote:
                        index += 1
                        if index < len(text) and text[index] == quote:
                            index += 1
                        else:
                            break
                    else:
                        index += 1
                continue
            if text.startswith("--", index):
                newline = text.find("\n", index)
                index = len(text) if newline == -1 else newline + 1
                continue
            if text.startswith("/*", index):
                close = text.find("*/", index + 2)
                index = len(text) if close == -1 else close + 2
                continue
            if character == "(":
                depth += 1
            elif character == ")":
                depth -= 1
            elif character == "," and depth == 1 and comma_at is None:
                comma_at = index
            index += 1
        if depth or comma_at is None:
            continue
        line = text.count("\n", 0, match.start()) + 1
        call = text[match.start() : index]
        violations.append(f"line {line}: scalar min/max call {call}")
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
        for violation in _scalar_min_max_violations(text):
            violations.append(f"{relative}:{violation}")

    assert not violations, (
        "PostgreSQL-incompatible shared SQL found; use SUM(CASE WHEN ... THEN 1 "
        "ELSE 0 END), CASE instead of scalar MIN(a, b)/MAX(a, b), and "
        "CAST(?N AS TEXT) for nullable string parameters:\n" + "\n".join(violations)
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


def test_guard_rejects_qualified_boolean_and_mixed_case_aggregates() -> None:
    columns = frozenset({"active", "free"})
    for expression in (
        "SELECT SUM(t.free) FROM t",
        "SELECT SUM(CASE WHEN id = 1 THEN 1 ELSE 0 END + active) FROM t",
        "SELECT SUM(active + CASE WHEN id = 1 THEN 1 ELSE 0 END) FROM t",
        "SELECT SUM(CASE WHEN id = 1 THEN active ELSE 0 END) FROM t",
        "SELECT SUM(CASE WHEN id = 1 THEN TRUE ELSE FALSE END) FROM t",
    ):
        assert _boolean_sum_violations(expression, columns), expression


def test_guard_accepts_portable_case_and_literal_expressions() -> None:
    for expression in (
        "SELECT SUM(CASE WHEN active THEN 1 ELSE 0 END) FROM t",
        "SELECT SUM(CASE WHEN state = 'pending' AND active THEN 1 ELSE 0 END) FROM t",
        "SELECT SUM(CASE WHEN note = 'AND' THEN 1 ELSE 0 END) FROM t",
        "SELECT SUM(COALESCE(cost_microdollars, 0)) FROM t",
    ):
        assert not _boolean_sum_violations(expression, frozenset({"active"})), (
            expression
        )


def test_guard_collects_boolean_columns_from_all_schema_files(
    tmp_path: Path,
) -> None:
    (tmp_path / "001_baseline.sql").write_text(
        "CREATE TABLE sample (\n    active BOOLEAN NOT NULL\n);\n",
        encoding="utf-8",
    )
    (tmp_path / "002_later.sql").write_text(
        "ALTER TABLE sample ADD COLUMN enabled BOOLEAN NOT NULL DEFAULT TRUE;\n",
        encoding="utf-8",
    )

    columns = _postgres_boolean_columns(tmp_path)

    assert {"active", "enabled"} <= columns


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


def test_guard_rejects_scalar_min_max_calls() -> None:
    for expression in (
        "cost_microdollars=MIN(?37,cost_microdollars+excluded.cost_microdollars)",
        "latency_ms_max=MAX(latency_ms_max,excluded.latency_ms_max)",
        "SELECT MIN(a, b), MAX(c, d) FROM t",
        "SELECT MIN(CASE WHEN a > 0 THEN a ELSE 0 END, b) FROM t",
    ):
        assert _scalar_min_max_violations(expression), expression


def test_guard_accepts_aggregate_min_max_calls() -> None:
    for expression in (
        "SELECT MIN(a) FROM t",
        "SELECT MAX(CASE WHEN x > 1 THEN x ELSE 1 END) FROM t",
        "SELECT COALESCE(MIN(a), 0) FROM t",
        "SELECT MAX(x) FILTER (WHERE x > 0) FROM t",
        "SELECT MIN(a), MAX(b) FROM t",
        "SELECT MAX(CASE WHEN note = 'x,y' THEN a ELSE b END) FROM t",
    ):
        assert not _scalar_min_max_violations(expression), expression


def test_guard_scalar_min_max_reports_line_numbers() -> None:
    assert _scalar_min_max_violations("SELECT 1\n, MAX(a, b)\nFROM t\n") == [
        "line 2: scalar min/max call MAX(a, b)"
    ]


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
