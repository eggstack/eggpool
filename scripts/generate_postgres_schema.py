#!/usr/bin/env python3
"""Generate the PostgreSQL schema baseline from the shared logical manifest."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sqlite3
import sys
from contextlib import closing
from pathlib import Path
from typing import TYPE_CHECKING, Any, cast

if TYPE_CHECKING:
    from collections.abc import Callable

ROOT = Path(__file__).resolve().parents[1]
MANIFEST_PATH = ROOT / "rust/assets/db/schema_manifest.json"
SQLITE_MIGRATIONS = ROOT / "rust/assets/db/migrations"
SQLITE_CHECKSUMS = SQLITE_MIGRATIONS / "checksums.json"
OUTPUT_DIR = ROOT / "rust/assets/db/postgres"
BASELINE_NAME = "087_postgres_baseline.sql"
BASELINE_PATH = OUTPUT_DIR / BASELINE_NAME
CHECKSUMS_PATH = OUTPUT_DIR / "checksums.json"
COORDINATION_NAME = "088_coordination_tables.sql"
COORDINATION_PATH = OUTPUT_DIR / COORDINATION_NAME
EVENT_CODES_NAME = "089_security_event_payment_codes.sql"
EVENT_CODES_PATH = OUTPUT_DIR / EVENT_CODES_NAME
PAYMENT_REPLAY_NAME = "090_payment_replay_account_scope.sql"
PAYMENT_REPLAY_PATH = OUTPUT_DIR / PAYMENT_REPLAY_NAME
CAPACITY_POLICY_NAME = "091_capacity_policy.sql"
CAPACITY_POLICY_PATH = OUTPUT_DIR / CAPACITY_POLICY_NAME
DIAGNOSTIC_NAME = "092_billing_diagnostic.sql"
DIAGNOSTIC_PATH = OUTPUT_DIR / DIAGNOSTIC_NAME
DIAGNOSTIC_TABLES = (
    "billing_diagnostic_refresh",
    "billing_diagnostic_progress",
    "billing_diagnostic_findings",
    "billing_diagnostic_snapshot",
)
SCHEMA_VERSION = 91
POSTGRES_BASELINE_VERSION = 87
POSTGRES_COORDINATION_VERSION = 88
POSTGRES_EVENT_CODES_VERSION = 89
POSTGRES_PAYMENT_REPLAY_VERSION = 90
POSTGRES_CAPACITY_POLICY_VERSION = 91
POSTGRES_DIAGNOSTIC_VERSION = 92
BASELINE_EXCLUDED_TABLES = {"capacity_policy", *DIAGNOSTIC_TABLES}

# The 087 baseline is immutable history. A shared CHECK constraint that a
# later paired migration widened is rendered here with its frozen v87
# vocabulary, so regenerating the baseline stays byte-identical while the
# manifest carries the widened vocabulary and the incremental migration
# carries the difference.
BASELINE_CHECK_OVERRIDES: dict[str, dict[str, str]] = {
    "security_events": {
        "event_code": (
            "event_code in('sign_in_succeeded','sign_in_failed',"
            "'sign_in_throttled','session_rejected','legacy_shared_key_rejected',"
            "'agent_token_rejected','agent_token_throttled','csrf_rejected',"
            "'origin_rejected','transport_rejected','admin_access_denied',"
            "'scope_denied','registration_throttled','verification_rejected',"
            "'recovery_throttled')"
        ),
        "principal_kind": (
            "principal_kind in('anonymous','agent_token','browser_session',"
            "'legacy_shared_key')"
        ),
    },
}

# The baseline predates the account-scoped replay indexes. Preserve those
# definitions while the v89 manifest and v90 migration carry the new scope.
BASELINE_INDEX_OVERRIDES: dict[str, dict[str, dict[str, Any]]] = {
    "billing_ledger_postings": {
        "idx_billing_ledger_postings_source": {
            "columns": ["source_kind", "source_id", "bucket", "kind"],
            "unique": True,
            "predicate": None,
        },
    },
    "billing_plan_periods": {
        "idx_billing_plan_periods_rail_reference": {
            "columns": ["rail_reference"],
            "unique": True,
            "predicate": "rail_reference is not null",
        },
    },
}

TYPE_MAP = {
    "integer": "BIGINT",
    "real": "DOUBLE PRECISION",
    "text": "TEXT",
    "blob": "BYTEA",
    "boolean": "BOOLEAN",
    "timestamp": "TEXT",
    "json": "TEXT",
}

PG_RESERVED = {
    "all",
    "analyse",
    "analyze",
    "and",
    "any",
    "array",
    "as",
    "asc",
    "asymmetric",
    "authorization",
    "binary",
    "both",
    "case",
    "cast",
    "check",
    "collate",
    "collation",
    "column",
    "concurrently",
    "constraint",
    "create",
    "cross",
    "current_catalog",
    "current_date",
    "current_role",
    "current_time",
    "current_timestamp",
    "current_user",
    "default",
    "deferrable",
    "desc",
    "distinct",
    "do",
    "else",
    "end",
    "except",
    "false",
    "fetch",
    "for",
    "foreign",
    "freeze",
    "from",
    "full",
    "grant",
    "group",
    "having",
    "ilike",
    "in",
    "initially",
    "inner",
    "intersect",
    "into",
    "is",
    "isnull",
    "join",
    "lateral",
    "leading",
    "left",
    "like",
    "limit",
    "localtime",
    "localtimestamp",
    "natural",
    "not",
    "notnull",
    "null",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "outer",
    "overlaps",
    "placing",
    "primary",
    "references",
    "returning",
    "right",
    "select",
    "session_user",
    "similar",
    "some",
    "symmetric",
    "table",
    "tablesample",
    "then",
    "to",
    "trailing",
    "true",
    "union",
    "unique",
    "using",
    "variadic",
    "verbose",
    "when",
    "where",
    "window",
    "with",
}
SQL_KEYWORDS = {
    "and",
    "between",
    "case",
    "current_timestamp",
    "else",
    "end",
    "false",
    "in",
    "is",
    "like",
    "not",
    "null",
    "or",
    "then",
    "true",
    "when",
}
SQL_FUNCTIONS = {"length", "ifnull"}
IDENTIFIER = re.compile(r"\A[A-Za-z_][A-Za-z0-9_]*\Z")
SQL_TOKEN = re.compile(
    r"(?P<space>\s+)"
    r"|(?P<string>'(?:''|[^'])*')"
    r"|(?P<identifier>[A-Za-z_][A-Za-z0-9_]*)"
    r"|(?P<number>[0-9]+(?:\.[0-9]+)?)"
    r"|(?P<operator><=|>=|<>|!=|==|[~%<>=+*/(),.\-])"
)
OUTSIDE_LITERAL = re.compile(r"'(?:''|[^'])*'")
GLOB_CHECK = re.compile(
    r"(?P<column>[A-Za-z_][A-Za-z0-9_]*)\s+glob\s+'((?:''|[^'])*)'", re.I
)


class GenerationError(RuntimeError):
    """The source schema cannot be represented safely by this generator."""


def read_json(path: Path) -> dict[str, Any]:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise GenerationError(f"cannot read JSON input {path}") from error
    if not isinstance(value, dict):
        raise GenerationError(f"JSON input is not an object: {path}")
    return cast("dict[str, Any]", value)


def sql_identifier(value: str) -> str:
    if IDENTIFIER.fullmatch(value) is None:
        raise GenerationError(f"unsupported SQL identifier: {value!r}")
    return f'"{value}"' if value.lower() in PG_RESERVED else value


def sql_string(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def _rewrite_outside_literals(value: str, rewrite: Callable[[str], str]) -> str:
    pieces: list[str] = []
    start = 0
    for match in OUTSIDE_LITERAL.finditer(value):
        pieces.append(rewrite(value[start : match.start()]))
        pieces.append(match.group(0))
        start = match.end()
    pieces.append(rewrite(value[start:]))
    return "".join(pieces)


def glob_regex(pattern: str) -> str:
    """Translate SQLite GLOB wildcards and bracket classes to a regex."""
    fragments: list[str] = []
    index = 0
    while index < len(pattern):
        char = pattern[index]
        if char == "*":
            fragments.append(".*")
            index += 1
        elif char == "?":
            fragments.append(".")
            index += 1
        elif char == "[":
            end = pattern.find("]", index + 1)
            if end < 0:
                raise GenerationError(f"unclosed GLOB character class: {pattern!r}")
            content = pattern[index + 1 : end]
            if content.startswith("!"):
                content = "^" + content[1:]
            fragments.append("[" + content + "]")
            index = end + 1
        else:
            fragments.append(re.escape(char).replace(r"\#", "#"))
            index += 1

    compressed: list[str] = []
    index = 0
    while index < len(fragments):
        end = index + 1
        while end < len(fragments) and fragments[end] == fragments[index]:
            end += 1
        count = end - index
        fragment = fragments[index]
        if count > 1 and fragment.startswith("["):
            compressed.append(f"{fragment}{{{count}}}")
        else:
            compressed.extend(fragments[index:end])
        index = end
    return "^" + "".join(compressed) + "$"


def _rewrite_boolean_comparisons(expression: str, boolean_columns: set[str]) -> str:
    rewritten = expression
    for column in sorted(boolean_columns, key=len, reverse=True):
        name = re.escape(column)
        rewritten = re.sub(
            rf"(?<![A-Za-z0-9_.])({name})\s+in\s*\(\s*0\s*,\s*1\s*\)",
            r"\1 IN (FALSE, TRUE)",
            rewritten,
            flags=re.I,
        )
        rewritten = re.sub(
            rf"(?<![A-Za-z0-9_.])({name})\s*(=|<>|!=)\s*([01])\b",
            lambda match: (
                f"{match.group(1)} {match.group(2)} "
                f"{'TRUE' if match.group(3) == '1' else 'FALSE'}"
            ),
            rewritten,
            flags=re.I,
        )
    return rewritten


def translate_expression(
    expression: str,
    columns: set[str],
    boolean_columns: set[str],
    *,
    parenthesize: bool = True,
) -> str:
    """Translate a checked subset of SQLite expressions to PostgreSQL SQL."""

    def glob_replacement(match: re.Match[str]) -> str:
        pattern = match.group(2).replace("''", "'")
        return f"{match.group('column')} ~ {sql_string(glob_regex(pattern))}"

    value = GLOB_CHECK.sub(glob_replacement, expression)
    value = _rewrite_outside_literals(
        value, lambda segment: _rewrite_boolean_comparisons(segment, boolean_columns)
    )
    value = _rewrite_outside_literals(
        value,
        lambda segment: re.sub(r"\bnot\s*\(", "NOT (", segment, flags=re.I),
    )
    value = _rewrite_outside_literals(
        value,
        lambda segment: re.sub(r"\bin\s*\(", "IN (", segment, flags=re.I),
    )

    tokens: list[str] = []
    position = 0
    for match in SQL_TOKEN.finditer(value):
        if match.start() != position:
            raise GenerationError(
                f"unrecognized token in schema expression {expression!r}: "
                f"{value[position : match.start()]!r}"
            )
        position = match.end()
        kind = match.lastgroup
        token = match.group(0)
        if kind == "space" or kind == "string" or kind == "number":
            tokens.append(token)
        elif kind == "identifier":
            lowered = token.lower()
            if lowered in columns:
                tokens.append(sql_identifier(token))
            elif lowered in SQL_KEYWORDS:
                tokens.append(lowered.upper())
            elif lowered in SQL_FUNCTIONS:
                tokens.append(lowered)
            else:
                raise GenerationError(
                    f"unrecognized identifier in schema expression {expression!r}: "
                    f"{token}"
                )
        elif kind == "operator":
            tokens.append("=" if token == "==" else token)
        else:
            raise GenerationError(f"unrecognized token in schema expression: {token!r}")
    if position != len(value):
        raise GenerationError(
            f"unrecognized token in schema expression {expression!r}: "
            f"{value[position:]!r}"
        )
    result = "".join(tokens).strip()
    return f"({result})" if parenthesize else result


def translate_index_column(value: str, columns: set[str]) -> str:
    source = value.strip()
    descending = re.fullmatch(r"([A-Za-z_][A-Za-z0-9_]*)\s+desc", source, re.I)
    if descending:
        column = descending.group(1)
        if column not in columns:
            raise GenerationError(f"unknown index column: {column}")
        return sql_identifier(column) + " DESC"
    if IDENTIFIER.fullmatch(source):
        if source not in columns:
            raise GenerationError(f"unknown index column: {source}")
        return sql_identifier(source)
    expression = re.fullmatch(
        r"(ifnull|coalesce)\s*\(\s*([A-Za-z_][A-Za-z0-9_]*)\s*,\s*"
        r"('(?:''|[^'])*'|[0-9]+)\s*\)",
        source,
        re.I,
    )
    if expression:
        function, column, literal = expression.groups()
        if column not in columns:
            raise GenerationError(f"unknown expression-index column: {column}")
        rendered_function = "ifnull" if function.lower() == "ifnull" else "COALESCE"
        return f"({rendered_function}({sql_identifier(column)}, {literal}))"
    raise GenerationError(f"unsupported index expression: {value!r}")


def _strip_wrapping_parentheses(value: str) -> str:
    result = value.strip()
    while result.startswith("(") and result.endswith(")"):
        depth = 0
        in_string = False
        wraps_all = True
        index = 0
        while index < len(result):
            char = result[index]
            if char == "'":
                if in_string and index + 1 < len(result) and result[index + 1] == "'":
                    index += 2
                    continue
                in_string = not in_string
            elif not in_string:
                if char == "(":
                    depth += 1
                elif char == ")":
                    depth -= 1
                    if depth == 0 and index != len(result) - 1:
                        wraps_all = False
                        break
            index += 1
        if not wraps_all or depth != 0:
            break
        result = result[1:-1].strip()
    return result


def translate_default(value: str, logical_type: str) -> str:
    source = _strip_wrapping_parentheses(value)
    lowered = source.lower().replace(" ", "")
    if lowered in {"current_timestamp", "datetime('now')"}:
        return "(datetime('now'))"
    strftime_default = re.fullmatch(
        r"(?is)strftime\(\s*('(?:''|[^'])*')\s*,\s*'now'\s*\)",
        source,
    )
    if strftime_default is not None:
        format_literal = strftime_default.group(1)
        format_value = format_literal[1:-1].replace("''", "'")
        if format_value != "%Y-%m-%dT%H:%M:%fZ":
            raise GenerationError(f"unsupported SQLite strftime default: {value!r}")
        return f"strftime({format_literal}, 'now')"
    if logical_type == "boolean" and source in {"0", "1"}:
        return "TRUE" if source == "1" else "FALSE"
    if re.fullmatch(r"[+-]?[0-9]+(?:\.[0-9]+)?", source):
        return source
    if re.fullmatch(r"(?i)null", source):
        return "NULL"
    blob = re.fullmatch(r"(?i)x'([0-9a-f]*)'", source)
    if blob:
        return f"decode('{blob.group(1)}', 'hex')"
    if len(source) >= 2 and source[0] == "'" and source[-1] == "'":
        return sql_string(source[1:-1].replace("''", "'"))
    raise GenerationError(f"unsupported SQLite physical default: {value!r}")


def load_sqlite_defaults(tables: list[dict[str, Any]]) -> dict[tuple[str, str], str]:
    """Read physical defaults from the immutable SQLite migration chain."""
    migrations = sorted(SQLITE_MIGRATIONS.glob("*.sql"))
    expected = read_json(SQLITE_CHECKSUMS).get("files")
    if not isinstance(expected, dict):
        raise GenerationError("SQLite checksum ledger has no files object")
    expected_files = cast("dict[str, str]", expected)
    if len(migrations) != SCHEMA_VERSION:
        raise GenerationError(
            f"expected {SCHEMA_VERSION} SQLite migrations, found {len(migrations)}"
        )
    if [int(path.name[:4]) for path in migrations] != list(
        range(1, SCHEMA_VERSION + 1)
    ):
        raise GenerationError(
            f"SQLite migration versions are not a contiguous v1-v{SCHEMA_VERSION} chain"
        )

    defaults: dict[tuple[str, str], str] = {}
    with closing(sqlite3.connect(":memory:")) as connection:
        for path in migrations:
            content = path.read_bytes()
            digest = hashlib.sha256(content).hexdigest()
            if expected_files.get(path.name) != digest:
                raise GenerationError(
                    f"SQLite migration checksum mismatch: {path.name}"
                )
            try:
                connection.executescript(content.decode("utf-8"))
            except (sqlite3.Error, UnicodeDecodeError) as error:
                raise GenerationError(
                    f"cannot apply SQLite migration {path.name}"
                ) from error

        for table in tables:
            table_name = str(table["name"])
            exists = connection.execute(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?",
                (table_name,),
            ).fetchone()
            if exists is None:
                continue
            physical = {
                str(row[1]): row[4]
                for row in connection.execute(f'PRAGMA table_info("{table_name}")')
            }
            for column in table["columns"]:
                raw_default = physical.get(str(column["name"]))
                if raw_default is not None:
                    defaults[(table_name, str(column["name"]))] = translate_default(
                        str(raw_default), str(column["logical_type"])
                    )
    return defaults


def _trigger_expression(expression: str) -> str:
    def rewrite(segment: str) -> str:
        segment = re.sub(
            r"\b(old|new)\.([A-Za-z_][A-Za-z0-9_]*)\s+is\s+not\s+"
            r"(old|new)\.([A-Za-z_][A-Za-z0-9_]*)",
            lambda match: (
                f"{match.group(1).upper()}.{sql_identifier(match.group(2))} "
                f"IS DISTINCT FROM {match.group(3).upper()}."
                f"{sql_identifier(match.group(4))}"
            ),
            segment,
            flags=re.I,
        )
        segment = re.sub(
            r"\b(old|new)\.([A-Za-z_][A-Za-z0-9_]*)\s+is\s+"
            r"(old|new)\.([A-Za-z_][A-Za-z0-9_]*)",
            lambda match: (
                f"{match.group(1).upper()}.{sql_identifier(match.group(2))} "
                f"IS NOT DISTINCT FROM {match.group(3).upper()}."
                f"{sql_identifier(match.group(4))}"
            ),
            segment,
            flags=re.I,
        )
        segment = re.sub(
            r"\b(old|new)\.([A-Za-z_][A-Za-z0-9_]*)",
            lambda match: f"{match.group(1).upper()}.{sql_identifier(match.group(2))}",
            segment,
            flags=re.I,
        )
        segment = re.sub(
            r"\bcurrent_timestamp\b", "datetime('now')", segment, flags=re.I
        )
        return segment

    translated = _rewrite_outside_literals(expression, rewrite)
    reserved_words = re.compile(
        r"\b(" + "|".join(sorted(PG_RESERVED, key=len, reverse=True)) + r")\b",
        re.I,
    )
    keywords = {
        "and",
        "case",
        "distinct",
        "else",
        "end",
        "exists",
        "false",
        "from",
        "in",
        "is",
        "not",
        "null",
        "or",
        "select",
        "then",
        "true",
        "when",
        "where",
    }
    return _rewrite_outside_literals(
        translated,
        lambda segment: reserved_words.sub(
            lambda match: (
                match.group(0).upper()
                if match.group(0).lower() in keywords
                else sql_identifier(match.group(0))
            ),
            segment,
        ),
    )


def render_trigger(trigger: dict[str, Any]) -> str:
    name = str(trigger["name"])
    event = str(trigger["event"]).upper()
    if event not in {"INSERT", "UPDATE", "DELETE"} or trigger["timing"] != "after":
        raise GenerationError(f"unsupported trigger timing/event for {name}")
    statements: list[str] = []
    for effect in trigger["effects"]:
        kind = str(effect["kind"])
        table = sql_identifier(str(effect["table"]))
        if kind == "update":
            assignments: list[str] = []
            for assignment in effect["assignments"]:
                column = sql_identifier(str(assignment["column"]))
                assignment_kind = str(assignment["kind"])
                if assignment_kind == "increment":
                    delta = int(assignment["delta"])
                    assignments.append(f"{column} = {column} + {delta}")
                elif assignment_kind == "add_field":
                    source = _trigger_expression(str(assignment["source"]))
                    assignments.append(f"{column} = {column} + {source}")
                elif assignment_kind == "set_timestamp":
                    assignments.append(f"{column} = datetime('now')")
                else:
                    raise GenerationError(
                        f"unsupported trigger assignment in {name}: {assignment_kind}"
                    )
            predicate = _trigger_expression(str(effect["predicate"]))
            statements.append(
                f"UPDATE {table} SET {', '.join(assignments)} WHERE {predicate};"
            )
        elif kind == "insert_if_absent":
            columns = ", ".join(sql_identifier(str(item)) for item in effect["columns"])
            values = ", ".join(
                _trigger_expression(str(item)) for item in effect["values"]
            )
            guard = _trigger_expression(str(effect["guard"]))
            statements.append(
                f"INSERT INTO {table} ({columns}) SELECT {values} WHERE {guard} "
                "ON CONFLICT DO NOTHING;"
            )
        else:
            raise GenerationError(f"unsupported trigger effect in {name}: {kind}")

    condition = trigger.get("condition")
    body = ["BEGIN"]
    if condition:
        body.append(f"    IF {_trigger_expression(str(condition))} THEN")
        body.extend(f"        {statement}" for statement in statements)
        body.append("    END IF;")
    else:
        body.extend(f"    {statement}" for statement in statements)
    body.extend(["    RETURN NULL;", "END;"])

    function = f"eggpool_{name}_fn"
    update_columns = trigger.get("update_columns", [])
    update_clause = (
        " OF " + ", ".join(sql_identifier(str(item)) for item in update_columns)
        if event == "UPDATE" and update_columns
        else ""
    )
    return "\n".join(
        [
            f"CREATE OR REPLACE FUNCTION public.{function}() RETURNS trigger",
            "LANGUAGE plpgsql AS $$",
            *body,
            "$$;",
            f"CREATE TRIGGER {name} AFTER {event}{update_clause} ON "
            f"{sql_identifier(str(trigger['table']))} FOR EACH ROW "
            f"EXECUTE FUNCTION {function}();",
        ]
    )


COMPAT_FUNCTIONS = r"""-- Compatibility functions for SQLite-shaped shared SQL
-- operations.
CREATE OR REPLACE FUNCTION public.eggpool_datetime_impl(
    p_value text, p_modifiers text[]
)
RETURNS timestamp without time zone
LANGUAGE plpgsql VOLATILE AS $$
DECLARE
    result timestamp without time zone;
    modifier text;
    parts text[];
    amount double precision;
    unit_name text;
    uses_unixepoch boolean;
    normalized text;
BEGIN
    IF p_value IS NULL THEN
        RETURN NULL;
    END IF;

    uses_unixepoch := EXISTS (
        SELECT 1 FROM unnest(COALESCE(p_modifiers, ARRAY[]::text[])) AS item(value)
        WHERE lower(item.value) = 'unixepoch'
    );
    IF uses_unixepoch THEN
        IF btrim(p_value) !~ '^[+-]?[0-9]+(\.[0-9]+)?$' THEN
            RETURN NULL;
        END IF;
        result := timezone('UTC', to_timestamp(p_value::double precision));
    ELSIF lower(btrim(p_value)) = 'now' THEN
        result := timezone('UTC', clock_timestamp());
    ELSE
        normalized := btrim(p_value);
        IF normalized ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' THEN
            normalized := replace(normalized, 'T', ' ');
        END IF;
        normalized := regexp_replace(normalized, 'Z$', '', 'i');
        result := normalized::timestamp without time zone;
    END IF;

    FOREACH modifier IN ARRAY COALESCE(p_modifiers, ARRAY[]::text[]) LOOP
        IF modifier IS NULL THEN
            RETURN NULL;
        END IF;
        IF lower(btrim(modifier)) = 'unixepoch' THEN
            CONTINUE;
        END IF;
        parts := regexp_match(
            btrim(modifier),
            '^([+-])([0-9]+(\.[0-9]+)?) +(seconds?|minutes?|hours?|days?)$',
            'i'
        );
        IF parts IS NULL THEN
            RETURN NULL;
        END IF;
        amount := parts[2]::double precision;
        IF parts[1] = '-' THEN
            amount := -amount;
        END IF;
        unit_name := lower(parts[4]);
        CASE unit_name
            WHEN 'second' THEN result := result + amount * interval '1 second';
            WHEN 'seconds' THEN result := result + amount * interval '1 second';
            WHEN 'minute' THEN result := result + amount * interval '1 minute';
            WHEN 'minutes' THEN result := result + amount * interval '1 minute';
            WHEN 'hour' THEN result := result + amount * interval '1 hour';
            WHEN 'hours' THEN result := result + amount * interval '1 hour';
            WHEN 'day' THEN result := result + amount * interval '1 day';
            WHEN 'days' THEN result := result + amount * interval '1 day';
            ELSE RETURN NULL;
        END CASE;
    END LOOP;
    RETURN result;
EXCEPTION WHEN OTHERS THEN
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public.datetime(p_value text)
RETURNS text LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    parsed := eggpool_datetime_impl(p_value, ARRAY[]::text[]);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    RETURN to_char(parsed, 'YYYY-MM-DD HH24:MI:SS');
END;
$$;

CREATE OR REPLACE FUNCTION public.datetime(p_value text, p_modifier text)
RETURNS text LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    parsed := eggpool_datetime_impl(p_value, ARRAY[p_modifier]);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    RETURN to_char(parsed, 'YYYY-MM-DD HH24:MI:SS');
END;
$$;

CREATE OR REPLACE FUNCTION public.datetime(
    p_value text, p_modifier text, p_modifier2 text
)
RETURNS text LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    parsed := eggpool_datetime_impl(p_value, ARRAY[p_modifier, p_modifier2]);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    RETURN to_char(parsed, 'YYYY-MM-DD HH24:MI:SS');
END;
$$;

CREATE OR REPLACE FUNCTION public.datetime(p_value integer, p_modifier text)
RETURNS text LANGUAGE SQL VOLATILE AS $$ SELECT datetime(p_value::text, p_modifier) $$;
CREATE OR REPLACE FUNCTION public.datetime(p_value bigint, p_modifier text)
RETURNS text LANGUAGE SQL VOLATILE AS $$ SELECT datetime(p_value::text, p_modifier) $$;
CREATE OR REPLACE FUNCTION public.datetime(p_value numeric, p_modifier text)
RETURNS text LANGUAGE SQL VOLATILE AS $$ SELECT datetime(p_value::text, p_modifier) $$;
CREATE OR REPLACE FUNCTION public.datetime(p_value double precision, p_modifier text)
RETURNS text LANGUAGE SQL VOLATILE AS $$ SELECT datetime(p_value::text, p_modifier) $$;
CREATE OR REPLACE FUNCTION public.datetime(
    p_value integer, p_modifier text, p_modifier2 text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT datetime(p_value::text, p_modifier, p_modifier2)
$$;
CREATE OR REPLACE FUNCTION public.datetime(
    p_value bigint, p_modifier text, p_modifier2 text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT datetime(p_value::text, p_modifier, p_modifier2)
$$;
CREATE OR REPLACE FUNCTION public.datetime(
    p_value numeric, p_modifier text, p_modifier2 text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT datetime(p_value::text, p_modifier, p_modifier2)
$$;
CREATE OR REPLACE FUNCTION public.datetime(
    p_value double precision, p_modifier text, p_modifier2 text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT datetime(p_value::text, p_modifier, p_modifier2)
$$;

CREATE OR REPLACE FUNCTION public.date(p_value text)
RETURNS text LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    parsed := eggpool_datetime_impl(p_value, ARRAY[]::text[]);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    RETURN to_char(parsed, 'YYYY-MM-DD');
END;
$$;

CREATE OR REPLACE FUNCTION public.unixepoch(p_value text)
RETURNS bigint LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    parsed := eggpool_datetime_impl(p_value, ARRAY[]::text[]);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    RETURN floor(extract(epoch FROM (parsed - timestamp '1970-01-01')))::bigint;
END;
$$;

CREATE OR REPLACE FUNCTION public.eggpool_strftime_impl(
    p_format text, p_value text, p_modifiers text[]
) RETURNS text LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    IF p_format IS NULL OR p_value IS NULL THEN RETURN NULL; END IF;
    parsed := eggpool_datetime_impl(p_value, p_modifiers);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    CASE p_format
        WHEN '%Y-%m-%d %H:00:00' THEN
            RETURN to_char(parsed, 'YYYY-MM-DD HH24') || ':00:00';
        WHEN '%Y-%m-%d %H:%M:00' THEN
            RETURN to_char(parsed, 'YYYY-MM-DD HH24:MI') || ':00';
        WHEN '%Y-%m-%d 00:00:00' THEN
            RETURN to_char(parsed, 'YYYY-MM-DD') || ' 00:00:00';
        WHEN '%Y-%m-%d' THEN
            RETURN to_char(parsed, 'YYYY-MM-DD');
        WHEN '%Y-%m-01' THEN
            RETURN to_char(parsed, 'YYYY-MM') || '-01';
        WHEN '%Y-%m-%dT%H:%M:%fZ' THEN
            RETURN to_char(parsed, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"');
        ELSE
            RETURN NULL;
    END CASE;
END;
$$;

CREATE OR REPLACE FUNCTION public.strftime(p_format text, p_value text)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT eggpool_strftime_impl(p_format, p_value, ARRAY[]::text[])
$$;
CREATE OR REPLACE FUNCTION public.strftime(p_format text, p_value text, p_modifier text)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT eggpool_strftime_impl(p_format, p_value, ARRAY[p_modifier])
$$;
CREATE OR REPLACE FUNCTION public.strftime(
    p_format text, p_value integer, p_modifier text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT strftime(p_format, p_value::text, p_modifier)
$$;
CREATE OR REPLACE FUNCTION public.strftime(
    p_format text, p_value bigint, p_modifier text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT strftime(p_format, p_value::text, p_modifier)
$$;
CREATE OR REPLACE FUNCTION public.strftime(
    p_format text, p_value numeric, p_modifier text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT strftime(p_format, p_value::text, p_modifier)
$$;
CREATE OR REPLACE FUNCTION public.strftime(
    p_format text, p_value double precision, p_modifier text
)
RETURNS text LANGUAGE SQL VOLATILE AS $$
    SELECT strftime(p_format, p_value::text, p_modifier)
$$;

CREATE OR REPLACE FUNCTION public.eggpool_julianday_impl(
    p_value text, p_modifiers text[]
)
RETURNS double precision LANGUAGE plpgsql VOLATILE AS $$
DECLARE parsed timestamp without time zone;
BEGIN
    parsed := eggpool_datetime_impl(p_value, p_modifiers);
    IF parsed IS NULL THEN RETURN NULL; END IF;
    RETURN (2440587.5 + extract(epoch FROM (parsed - timestamp '1970-01-01')) / 86400.0)
        ::double precision;
END;
$$;
CREATE OR REPLACE FUNCTION public.julianday(p_value text)
RETURNS double precision LANGUAGE SQL VOLATILE AS $$
    SELECT eggpool_julianday_impl(p_value, ARRAY[]::text[])
$$;
CREATE OR REPLACE FUNCTION public.julianday(p_value text, p_modifier text)
RETURNS double precision LANGUAGE SQL VOLATILE AS $$
    SELECT eggpool_julianday_impl(p_value, ARRAY[p_modifier])
$$;

CREATE OR REPLACE FUNCTION public.ifnull(p_left anycompatible, p_right anycompatible)
RETURNS anycompatible LANGUAGE SQL IMMUTABLE PARALLEL SAFE AS $$
    SELECT COALESCE(p_left, p_right)
$$;

CREATE OR REPLACE FUNCTION public.eggpool_lastval()
RETURNS bigint LANGUAGE plpgsql AS $$
BEGIN
    RETURN lastval();
EXCEPTION WHEN OTHERS THEN
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public.json_valid(p_value text)
RETURNS boolean LANGUAGE plpgsql IMMUTABLE AS $$
BEGIN
    IF p_value IS NULL THEN RETURN NULL; END IF;
    PERFORM p_value::jsonb;
    RETURN TRUE;
EXCEPTION WHEN OTHERS THEN
    RETURN FALSE;
END;
$$;

CREATE OR REPLACE FUNCTION public.eggpool_json_compact(p_value jsonb)
RETURNS text LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE
    kind text;
    rendered text;
BEGIN
    IF p_value IS NULL THEN RETURN NULL; END IF;
    kind := jsonb_typeof(p_value);
    IF kind = 'object' THEN
        SELECT string_agg(
            to_json(entry.key)::text || ':' || eggpool_json_compact(entry.value),
            ',' ORDER BY entry.key
        ) INTO rendered FROM jsonb_each(p_value) AS entry(key, value);
        RETURN '{' || COALESCE(rendered, '') || '}';
    ELSIF kind = 'array' THEN
        SELECT string_agg(
            eggpool_json_compact(entry.value), ',' ORDER BY entry.ordinality
        ) INTO rendered
        FROM jsonb_array_elements(p_value) WITH ORDINALITY AS entry(value, ordinality);
        RETURN '[' || COALESCE(rendered, '') || ']';
    ELSIF kind = 'string' THEN
        RETURN to_json(p_value #>> '{}')::text;
    ELSE
        RETURN p_value::text;
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION public.json_extract(p_document text, p_path text)
RETURNS text LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE
    document jsonb;
    selected jsonb;
    path_match text[];
BEGIN
    IF p_document IS NULL OR p_path IS NULL THEN RETURN NULL; END IF;
    document := p_document::jsonb;
    IF p_path = '$' THEN
        selected := document;
    ELSE
        path_match := regexp_match(p_path, '^\$\.([^\.\[\]]+)$');
        IF path_match IS NULL THEN RETURN NULL; END IF;
        selected := document -> path_match[1];
    END IF;
    IF selected IS NULL THEN RETURN NULL; END IF;
    IF jsonb_typeof(selected) = 'string' THEN
        RETURN selected #>> '{}';
    END IF;
    RETURN eggpool_json_compact(selected);
EXCEPTION WHEN OTHERS THEN
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION public."json_object"(VARIADIC p_arguments text[])
RETURNS text LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE
    count_arguments integer := COALESCE(array_length(p_arguments, 1), 0);
    index_argument integer;
    rendered text := '';
    key_value text;
    item_value text;
BEGIN
    IF count_arguments % 2 <> 0 THEN
        RAISE EXCEPTION 'json_object expects an even number of arguments';
    END IF;
    index_argument := 1;
    WHILE index_argument <= count_arguments LOOP
        IF index_argument > 1 THEN rendered := rendered || ','; END IF;
        key_value := COALESCE(p_arguments[index_argument], '');
        item_value := p_arguments[index_argument + 1];
        rendered := rendered || to_json(key_value)::text || ':';
        IF item_value IS NULL OR item_value = 'null' THEN
            rendered := rendered || 'null';
        ELSE
            rendered := rendered || to_json(item_value)::text;
        END IF;
        index_argument := index_argument + 2;
    END LOOP;
    RETURN '{' || rendered || '}';
END;
$$;

CREATE OR REPLACE FUNCTION public.json_set(
    p_document text, p_path text, p_value boolean
)
RETURNS text LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE
    document jsonb;
    path_match text[];
    replacement jsonb;
BEGIN
    IF p_document IS NULL OR p_path IS NULL THEN RETURN NULL; END IF;
    document := p_document::jsonb;
    path_match := regexp_match(p_path, '^\$\.([^\.\[\]]+)$');
    IF path_match IS NULL THEN RETURN NULL; END IF;
    replacement := CASE
        WHEN p_value IS NULL THEN 'null'::jsonb
        ELSE to_jsonb(p_value)
    END;
    RETURN eggpool_json_compact(
        jsonb_set(document, ARRAY[path_match[1]], replacement, TRUE)
    );
EXCEPTION WHEN OTHERS THEN
    RETURN NULL;
END;
$$;
"""


def render_table(
    table: dict[str, Any],
    defaults: dict[tuple[str, str], str],
    check_overrides: dict[str, str] | None = None,
) -> str:
    table_name = str(table["name"])
    columns = table["columns"]
    column_names = {str(column["name"]) for column in columns}
    primary_key = [str(column) for column in table["primary_key"]]
    identity_column = (
        primary_key[0]
        if len(primary_key) == 1
        and next(
            str(column["logical_type"])
            for column in columns
            if str(column["name"]) == primary_key[0]
        )
        == "integer"
        else None
    )
    definitions: list[str] = []
    for column in columns:
        name = str(column["name"])
        logical_type = str(column["logical_type"])
        if logical_type not in TYPE_MAP:
            raise GenerationError(
                f"unknown logical type {logical_type!r} on {table_name}.{name}"
            )
        definition = f"    {sql_identifier(name)} {TYPE_MAP[logical_type]}"
        if not bool(column["nullable"]):
            definition += " NOT NULL"
        if name == identity_column:
            definition += " GENERATED BY DEFAULT AS IDENTITY PRIMARY KEY"
        else:
            physical_default = defaults.get((table_name, name))
            if physical_default is not None:
                definition += f" DEFAULT {physical_default}"
        definitions.append(definition)

    if identity_column is None and primary_key:
        definitions.append(
            "    PRIMARY KEY ("
            + ", ".join(sql_identifier(item) for item in primary_key)
            + ")"
        )
    for unique in table["unique_constraints"]:
        definitions.append(
            "    UNIQUE ("
            + ", ".join(sql_identifier(str(item)) for item in unique["columns"])
            + ")"
        )

    bool_columns = {
        str(column["name"])
        for column in columns
        if str(column["logical_type"]) == "boolean"
    }
    for index, check in enumerate(table["checks"], start=1):
        column = str(check["column"])
        source = (
            check_overrides[column]
            if check_overrides is not None and column in check_overrides
            else str(check["expression"])
        )
        expression = translate_expression(source, column_names, bool_columns)
        definitions.append(
            f"    CONSTRAINT {table_name}_chk_{index} CHECK ({expression})"
        )
    return (
        f"CREATE TABLE {sql_identifier(table_name)} (\n"
        + ",\n".join(definitions)
        + "\n);"
    )


def render_foreign_keys(table: dict[str, Any]) -> list[str]:
    statements: list[str] = []
    table_name = str(table["name"])
    for index, foreign_key in enumerate(table["foreign_keys"], start=1):
        columns = ", ".join(
            sql_identifier(str(item)) for item in foreign_key["columns"]
        )
        referenced_columns = ", ".join(
            sql_identifier(str(item)) for item in foreign_key["referenced_columns"]
        )
        update_action = str(foreign_key["on_update"])
        delete_action = str(foreign_key["on_delete"])
        statements.append(
            f"ALTER TABLE {sql_identifier(table_name)} "
            f"ADD CONSTRAINT {table_name}_fk_{index} FOREIGN KEY ({columns}) "
            f"REFERENCES {sql_identifier(str(foreign_key['referenced_table']))} "
            f"({referenced_columns}) "
            f"ON UPDATE {update_action} ON DELETE {delete_action};"
        )
    return statements


def render_index(table: dict[str, Any], index: dict[str, Any]) -> str:
    table_name = str(table["name"])
    columns = {str(column["name"]) for column in table["columns"]}
    items = ", ".join(
        translate_index_column(str(item), columns) for item in index["columns"]
    )
    unique = "UNIQUE " if bool(index["unique"]) else ""
    statement = (
        f"CREATE {unique}INDEX {sql_identifier(str(index['name']))} ON "
        f"{sql_identifier(table_name)} ({items})"
    )
    predicate = index.get("predicate")
    if predicate is not None:
        bool_columns = {
            str(column["name"])
            for column in table["columns"]
            if str(column["logical_type"]) == "boolean"
        }
        statement += " WHERE " + translate_expression(
            str(predicate), columns, bool_columns, parenthesize=False
        )
    return statement + ";"


def render_seed_value(value: Any) -> str:
    if isinstance(value, dict):
        mapping = cast("dict[str, Any]", value)
        if set(mapping) != {"expression"}:
            raise GenerationError(f"unsupported seed row value: {value!r}")
        expression = str(mapping["expression"]).strip()
        if not expression:
            raise GenerationError("seed row expression is empty")
        if expression.lower() == "current_timestamp":
            return "datetime('now')"
        return _trigger_expression(expression)
    if value is None:
        return "NULL"
    if isinstance(value, bool):
        return "TRUE" if value else "FALSE"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return sql_string(value)
    raise GenerationError(f"unsupported seed row value: {value!r}")


def render_seed_row(seed: dict[str, Any], tables: dict[str, dict[str, Any]]) -> str:
    table_name = str(seed["table"])
    table = tables.get(table_name)
    if table is None:
        raise GenerationError(f"seed row references unknown table: {table_name}")
    table_columns = {str(column["name"]) for column in table["columns"]}
    columns = [str(column) for column in seed["columns"]]
    if not columns or len(set(columns)) != len(columns):
        raise GenerationError(f"seed row for {table_name} has invalid columns")
    for column in columns:
        if column not in table_columns:
            raise GenerationError(
                f"seed row for {table_name} references unknown column: {column}"
            )
    rows = cast("list[list[Any]]", seed.get("rows", []))
    if not rows:
        raise GenerationError(f"seed row for {table_name} has no rows")
    rendered_rows: list[str] = []
    for row in rows:
        if len(row) != len(columns):
            raise GenerationError(
                f"seed row for {table_name} has {len(row)} values for "
                f"{len(columns)} columns"
            )
        rendered = ", ".join(render_seed_value(value) for value in row)
        rendered_rows.append(f"({rendered})")
    return (
        f"INSERT INTO {sql_identifier(table_name)} "
        f"({', '.join(sql_identifier(column) for column in columns)}) VALUES "
        f"{', '.join(rendered_rows)} ON CONFLICT DO NOTHING;"
    )


def render_schema(manifest: dict[str, Any]) -> str:
    if int(manifest.get("schema_version", -1)) != SCHEMA_VERSION:
        raise GenerationError(
            f"logical manifest is not frozen at schema version {SCHEMA_VERSION}"
        )
    all_tables = cast("list[dict[str, Any]]", manifest.get("tables", []))
    all_triggers = cast("list[dict[str, Any]]", manifest.get("triggers", []))
    tables = [table for table in all_tables if table.get("scope") != "postgre_sql"]
    triggers = [
        trigger for trigger in all_triggers if trigger.get("scope") != "postgre_sql"
    ]
    shared_table_names = {str(table["name"]) for table in tables}
    seed_rows = [
        seed
        for seed in cast("list[dict[str, Any]]", manifest.get("seed_rows", []))
        if str(seed.get("table")) in shared_table_names
    ]
    if len(tables) != 83 or len(triggers) != 42:
        raise GenerationError(
            f"expected 83 shared tables and 42 triggers; "
            f"got {len(tables)} and {len(triggers)}"
        )
    if not seed_rows:
        raise GenerationError("logical manifest has no shared seed rows")
    for table in tables:
        table_name = str(table["name"])
        overrides = BASELINE_CHECK_OVERRIDES.get(table_name)
        if not overrides:
            continue
        columns = {str(check["column"]) for check in table["checks"]}
        for column in overrides:
            if column not in columns:
                raise GenerationError(
                    f"frozen v{POSTGRES_BASELINE_VERSION} check column "
                    f"{table_name}.{column} is missing from the manifest"
                )
    defaults = load_sqlite_defaults(tables)
    sections = [
        "-- Generated by scripts/generate_postgres_schema.py; do not edit.",
        "-- Logical schema comes from schema_manifest.json; physical defaults are "
        "read from the immutable SQLite chain.",
        COMPAT_FUNCTIONS.rstrip(),
    ]
    sections.extend(
        render_table(
            table,
            defaults,
            BASELINE_CHECK_OVERRIDES.get(str(table["name"])),
        )
        for table in tables
    )

    foreign_keys = [
        statement for table in tables for statement in render_foreign_keys(table)
    ]
    sections.extend(foreign_keys)
    indexes = [
        render_index(table, index) for table in tables for index in table["indexes"]
    ]
    sections.extend(indexes)
    tables_by_name = {str(table["name"]): table for table in tables}
    sections.extend(render_seed_row(seed, tables_by_name) for seed in seed_rows)
    sections.extend(render_trigger(trigger) for trigger in triggers)
    return "\n\n".join(sections) + "\n"


def render_coordination_schema(manifest: dict[str, Any]) -> str:
    if int(manifest.get("schema_version", -1)) != SCHEMA_VERSION:
        raise GenerationError(
            f"logical manifest is not frozen at schema version {SCHEMA_VERSION}"
        )
    tables = [
        table
        for table in cast("list[dict[str, Any]]", manifest.get("tables", []))
        if table.get("scope") == "postgre_sql"
    ]
    if len(tables) != 7:
        raise GenerationError(
            f"expected 7 PostgreSQL-only coordination tables; got {len(tables)}"
        )
    sections = [
        "-- Generated by scripts/generate_postgres_schema.py; do not edit.",
        "-- PostgreSQL-only coordination tables for migration "
        f"v{POSTGRES_COORDINATION_VERSION}.",
    ]
    sections.extend(render_table(table, {}) for table in tables)
    sections.extend(
        statement for table in tables for statement in render_foreign_keys(table)
    )
    sections.extend(
        render_index(table, index) for table in tables for index in table["indexes"]
    )
    return "\n\n".join(sections) + "\n"


def render_security_event_payment_codes(manifest: dict[str, Any]) -> str:
    if int(manifest.get("schema_version", -1)) != SCHEMA_VERSION:
        raise GenerationError(
            f"logical manifest is not frozen at schema version {SCHEMA_VERSION}"
        )
    all_tables = cast("list[dict[str, Any]]", manifest.get("tables", []))
    table = next(
        (
            table
            for table in all_tables
            if table.get("name") == "security_events" and table.get("scope") == "shared"
        ),
        None,
    )
    if table is None:
        raise GenerationError("logical manifest has no shared security_events table")
    table_name = str(table["name"])
    columns = table["columns"]
    column_names = {str(column["name"]) for column in columns}
    bool_columns = {
        str(column["name"])
        for column in columns
        if str(column["logical_type"]) == "boolean"
    }
    overrides = BASELINE_CHECK_OVERRIDES.get(table_name)
    if not overrides:
        raise GenerationError("no frozen baseline checks for security_events")
    statements: list[str] = [
        "-- Generated by scripts/generate_postgres_schema.py; do not edit.",
        "-- Widen the security_events event_code and principal_kind vocabularies "
        f"for migration v{POSTGRES_EVENT_CODES_VERSION}.",
    ]
    changed = 0
    for index, check in enumerate(table["checks"], start=1):
        column = str(check["column"])
        frozen = overrides.get(column)
        if frozen is None:
            continue
        current = str(check["expression"])
        if current == frozen:
            continue
        expression = translate_expression(current, column_names, bool_columns)
        constraint = f"{table_name}_chk_{index}"
        statements.append(
            f"ALTER TABLE {sql_identifier(table_name)} DROP CONSTRAINT {constraint};"
        )
        statements.append(
            f"ALTER TABLE {sql_identifier(table_name)} "
            f"ADD CONSTRAINT {constraint} CHECK ({expression});"
        )
        changed += 1
    if changed != len(overrides):
        raise GenerationError(
            "every frozen baseline check must differ from the current manifest "
            "for this migration"
        )
    return "\n\n".join(statements) + "\n"


def frozen_baseline_manifest(manifest: dict[str, Any]) -> dict[str, Any]:
    """Restore indexes that were part of the immutable v87 baseline."""
    baseline = dict(manifest)
    baseline_tables: list[dict[str, Any]] = []
    seen: set[tuple[str, str]] = set()
    for raw_table in cast("list[dict[str, Any]]", manifest.get("tables", [])):
        table = dict(raw_table)
        table_name = str(table["name"])
        overrides = BASELINE_INDEX_OVERRIDES.get(table_name, {})
        frozen_indexes: list[dict[str, Any]] = []
        for raw_index in cast("list[dict[str, Any]]", table["indexes"]):
            index_name = str(raw_index["name"])
            override = overrides.get(index_name)
            if override is None:
                frozen_indexes.append(raw_index)
            else:
                frozen_indexes.append({**raw_index, **override})
                seen.add((table_name, index_name))
        table["indexes"] = frozen_indexes
        baseline_tables.append(table)
    expected = {
        (table_name, index_name)
        for table_name, indexes in BASELINE_INDEX_OVERRIDES.items()
        for index_name in indexes
    }
    if seen != expected:
        raise GenerationError(
            "frozen baseline index overrides do not match the manifest"
        )
    baseline["tables"] = [
        table
        for table in baseline_tables
        if str(table["name"]) not in BASELINE_EXCLUDED_TABLES
    ]
    baseline["triggers"] = [
        trigger
        for trigger in cast("list[dict[str, Any]]", manifest.get("triggers", []))
        if str(trigger["table"]) not in BASELINE_EXCLUDED_TABLES
    ]
    return baseline


def render_payment_replay_account_scope(manifest: dict[str, Any]) -> str:
    if int(manifest.get("schema_version", -1)) != SCHEMA_VERSION:
        raise GenerationError(
            f"logical manifest is not frozen at schema version {SCHEMA_VERSION}"
        )
    targets = (
        (
            "billing_ledger_postings",
            "idx_billing_ledger_postings_source",
            ["account_id", "source_kind", "source_id", "bucket", "kind"],
            None,
        ),
        (
            "billing_plan_periods",
            "idx_billing_plan_periods_rail_reference",
            ["account_id", "rail_reference"],
            "rail_reference is not null",
        ),
    )
    tables = {
        str(table["name"]): table
        for table in cast("list[dict[str, Any]]", manifest.get("tables", []))
    }
    statements = [
        "-- Generated by scripts/generate_postgres_schema.py; do not edit.",
        "-- Account-scoped payment replay indexes for migration "
        f"v{POSTGRES_PAYMENT_REPLAY_VERSION}.",
    ]
    for table_name, index_name, columns, predicate in targets:
        table = tables.get(table_name)
        if table is None:
            raise GenerationError(
                f"payment replay migration table {table_name} is missing"
            )
        index = next(
            (
                index
                for index in cast("list[dict[str, Any]]", table["indexes"])
                if index.get("name") == index_name
            ),
            None,
        )
        if index is None:
            raise GenerationError(
                f"payment replay migration index {index_name} is missing"
            )
        if (
            index.get("columns") != columns
            or index.get("unique") is not True
            or index.get("predicate") != predicate
        ):
            raise GenerationError(
                f"payment replay migration index {index_name} has unexpected definition"
            )
        statements.append(f"DROP INDEX {sql_identifier(index_name)};")
        statements.append(render_index(table, index))
    return "\n\n".join(statements) + "\n"


def render_capacity_policy(manifest: dict[str, Any]) -> str:
    if int(manifest.get("schema_version", -1)) != SCHEMA_VERSION:
        raise GenerationError(
            f"logical manifest is not frozen at schema version {SCHEMA_VERSION}"
        )
    tables = cast("list[dict[str, Any]]", manifest.get("tables", []))
    table = next(
        (
            table
            for table in tables
            if table.get("name") == "capacity_policy" and table.get("scope") == "shared"
        ),
        None,
    )
    if table is None:
        raise GenerationError("logical manifest has no shared capacity_policy table")
    index = next(
        (
            index
            for index in cast("list[dict[str, Any]]", table["indexes"])
            if index.get("name") == "capacity_policy_key"
        ),
        None,
    )
    if (
        index is None
        or index.get("columns")
        != [
            "key_kind",
            "coalesce(provider_id,'')",
            "coalesce(model_id,'')",
            "coalesce(account_name,'')",
        ]
        or index.get("unique") is not True
        or index.get("predicate") is not None
    ):
        raise GenerationError(
            "capacity policy migration index has unexpected definition"
        )
    triggers = [
        trigger
        for trigger in cast("list[dict[str, Any]]", manifest.get("triggers", []))
        if trigger.get("table") == "capacity_policy"
    ]
    if len(triggers) != 3:
        raise GenerationError(
            "capacity policy migration requires three revision triggers"
        )
    defaults = load_sqlite_defaults([table])
    sections = [
        "-- Generated by scripts/generate_postgres_schema.py; do not edit.",
        "-- Concurrency caps, bounded queue depth, and wait budget for migration "
        f"v{POSTGRES_CAPACITY_POLICY_VERSION}.",
        render_table(table, defaults),
        render_index(table, index),
        *(render_trigger(trigger) for trigger in triggers),
    ]
    return "\n\n".join(sections) + "\n"


def render_billing_diagnostic(manifest: dict[str, Any]) -> str:
    if int(manifest.get("schema_version", -1)) != SCHEMA_VERSION:
        raise GenerationError(
            f"logical manifest is not frozen at schema version {SCHEMA_VERSION}"
        )
    tables = {
        str(table["name"]): table
        for table in cast("list[dict[str, Any]]", manifest.get("tables", []))
        if table.get("scope") == "shared"
    }
    missing = [name for name in DIAGNOSTIC_TABLES if name not in tables]
    if missing:
        raise GenerationError(
            "logical manifest is missing shared diagnostic tables: "
            + ", ".join(missing)
        )
    selected = [tables[name] for name in DIAGNOSTIC_TABLES]
    defaults = load_sqlite_defaults(selected)
    sections = [
        "-- Generated by scripts/generate_postgres_schema.py; do not edit.",
        "-- Diagnostic billing summary read model for migration "
        f"v{POSTGRES_DIAGNOSTIC_VERSION}.",
    ]
    for table in selected:
        sections.append(render_table(table, defaults))
        sections.extend(render_index(table, index) for index in table["indexes"])
    return "\n\n".join(sections) + "\n"


def generated_files() -> dict[Path, str]:
    manifest = read_json(MANIFEST_PATH)
    baseline = render_schema(frozen_baseline_manifest(manifest))
    coordination = render_coordination_schema(manifest)
    event_codes = render_security_event_payment_codes(manifest)
    payment_replay = render_payment_replay_account_scope(manifest)
    capacity_policy = render_capacity_policy(manifest)
    diagnostic = render_billing_diagnostic(manifest)
    files = {
        BASELINE_NAME: baseline,
        COORDINATION_NAME: coordination,
        EVENT_CODES_NAME: event_codes,
        PAYMENT_REPLAY_NAME: payment_replay,
        CAPACITY_POLICY_NAME: capacity_policy,
        DIAGNOSTIC_NAME: diagnostic,
    }
    checksums = {
        name: hashlib.sha256(content.encode("utf-8")).hexdigest()
        for name, content in files.items()
    }
    ledger = json.dumps({"files": checksums}, indent=2) + "\n"
    return {
        BASELINE_PATH: baseline,
        COORDINATION_PATH: coordination,
        EVENT_CODES_PATH: event_codes,
        PAYMENT_REPLAY_PATH: payment_replay,
        CAPACITY_POLICY_PATH: capacity_policy,
        DIAGNOSTIC_PATH: diagnostic,
        CHECKSUMS_PATH: ledger,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="write generated artifacts")
    mode.add_argument("--check", action="store_true", help="check generated artifacts")
    args = parser.parse_args(argv)
    try:
        outputs = generated_files()
        if args.write:
            for path, content in outputs.items():
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content, encoding="utf-8", newline="\n")
                print(f"wrote {path.relative_to(ROOT)}")
            return 0
        mismatches = [
            path.relative_to(ROOT).as_posix()
            for path, content in outputs.items()
            if not path.is_file() or path.read_text(encoding="utf-8") != content
        ]
        if mismatches:
            print(
                "generated PostgreSQL schema artifacts differ: "
                + ", ".join(mismatches),
                file=sys.stderr,
            )
            return 1
        print("PostgreSQL schema artifacts match generated output.")
        return 0
    except (GenerationError, OSError, sqlite3.Error) as error:
        print(f"schema generation failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
