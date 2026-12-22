"""Guard the shared persistence boundary and its schema manifest."""

from __future__ import annotations

import json
import re
import sqlite3
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).parents[2]
SRC = ROOT / "rust/src"
MIGRATIONS = ROOT / "rust/assets/db/migrations"
MANIFEST = ROOT / "rust/assets/db/schema_manifest.json"
CONTRACT_TEST = ROOT / "rust/tests/persistence_contract.rs"

SQL_STATEMENT = re.compile(
    r"(?is)^\s*(?:INSERT\s+INTO(?![A-Za-z0-9_])|"
    r"UPDATE\s+(?:[A-Za-z_][A-Za-z0-9_]*|\{[^{}]*\})\s+SET(?![A-Za-z0-9_])|"
    r"DELETE\s+FROM(?![A-Za-z0-9_])|"
    r"CREATE\s+(?:TABLE|INDEX|TRIGGER|UNIQUE\s+INDEX)(?![A-Za-z0-9_])|"
    r"ALTER\s+TABLE(?![A-Za-z0-9_])|"
    r"DROP\s+(?:TABLE|INDEX|TRIGGER)(?![A-Za-z0-9_])|"
    r"PRAGMA(?![A-Za-z0-9_])|"
    r"WITH\s+(?:[A-Za-z_][A-Za-z0-9_]*|\{[^{}]*\})\s+AS(?![A-Za-z0-9_]))"
)
SELECT_KEYWORD = re.compile(r"(?is)^\s*select(?![A-Za-z0-9_])(?P<body>.*)$")
SELECT_SQL_SIGNAL = re.compile(
    r"(?i)(?:\bFROM\b|\*|[0-9]|_|%|'|\bEXISTS\b|\bCOUNT\b|"
    r"\bCASE\b|\bjson_|\bcoalesce\b|\bCAST\b|\browid\b)"
)
DRIVER = re.compile(
    r"(?<![A-Za-z0-9_])(?:rusqlite|tokio_rusqlite|tokio_postgres(?:_rustls)?)"
    r"(?![A-Za-z0-9_])"
    r"|(?<![A-Za-z0-9_:])postgres\s*:\s*:"
    r"|\b(?:use|extern\s+crate)\s+postgres\b"
)

JOIN_IDENTS = frozenset(
    {
        "as_ref",
        "as_str",
        "Borrowed",
        "concat",
        "Cow",
        "format",
        "format_args",
        "from",
        "join",
        "Owned",
        "push",
        "push_str",
        "String",
        "to_owned",
        "to_string",
        "vec",
        "write",
        "writeln",
    }
)
JOIN_PUNCT = frozenset("+!,()&.[]")

# Unported modules allowed to keep their existing SQL and driver references
# until public-production M003-M005 port them by domain. Each entry is
# (SQL occurrences, driver references). A new offender or a higher count
# fails; porting removes entries in later milestones.
ALLOWED_UNPORTED: dict[str, tuple[int, int]] = {}


@dataclass(frozen=True)
class _Token:
    kind: str
    text: str
    start: int
    end: int


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _decode_escapes(raw: str) -> str:
    if "\\" not in raw:
        return raw
    decoded: list[str] = []
    index = 0
    while index < len(raw):
        ch = raw[index]
        if ch != "\\":
            decoded.append(ch)
            index += 1
            continue
        index += 1
        if index >= len(raw):
            break
        escape = raw[index]
        if escape == "\n":
            index += 1
            while index < len(raw) and raw[index] in " \t\r\n":
                index += 1
            continue
        if escape == "\r" and index + 1 < len(raw) and raw[index + 1] == "\n":
            index += 2
            while index < len(raw) and raw[index] in " \t\r\n":
                index += 1
            continue
        mapping = {
            "n": "\n",
            "r": "\r",
            "t": "\t",
            "0": "\0",
            "\\": "\\",
            '"': '"',
            "'": "'",
        }
        decoded.append(mapping.get(escape, escape))
        index += 1
    return "".join(decoded)


def _string_literal(text: str, index: int) -> tuple[str, int] | None:
    length = len(text)
    cursor = index
    if cursor < length and text[cursor] in ("b", "c"):
        following = cursor + 1
        raw_prefix = following + 1 < length and text[following] == "r"
        quoted = following < length and text[following] == '"'
        hashed = raw_prefix and text[following + 1] in ('"', "#")
        if quoted or hashed:
            cursor += 1
    raw = False
    hashes = 0
    if cursor < length and text[cursor] == "r":
        probe = cursor + 1
        while probe < length and text[probe] == "#":
            hashes += 1
            probe += 1
        if probe < length and text[probe] == '"':
            raw = True
            cursor = probe
        else:
            return None
    elif cursor >= length or text[cursor] != '"':
        return None
    content_start = cursor + 1
    if raw:
        closing = '"' + "#" * hashes
        end = text.find(closing, content_start)
        if end == -1:
            return None
        return text[content_start:end], end + len(closing)
    probe = content_start
    while probe < length:
        ch = text[probe]
        if ch == "\\":
            probe += 2
            continue
        if ch == '"':
            return _decode_escapes(text[content_start:probe]), probe + 1
        probe += 1
    return None


def _char_literal(text: str, index: int) -> tuple[str, int] | None:
    length = len(text)
    cursor = index
    if text[cursor] == "b" and cursor + 1 < length and text[cursor + 1] == "'":
        cursor += 1
    if text[cursor] != "'":
        return None
    probe = cursor + 1
    if probe >= length:
        return None
    if text[probe] == "\\":
        probe += 2
        while probe < length and text[probe] != "'":
            probe += 1
        if probe < length:
            return text[cursor + 1 : probe], probe + 1
        return None
    if probe + 1 < length and text[probe + 1] == "'":
        return text[probe], probe + 2
    return None


def _tokenize(text: str) -> list[_Token]:
    tokens: list[_Token] = []
    index = 0
    length = len(text)
    while index < length:
        ch = text[index]
        if ch.isspace():
            index += 1
            continue
        if text.startswith("//", index):
            newline = text.find("\n", index + 2)
            index = length if newline == -1 else newline + 1
            continue
        if text.startswith("/*", index):
            depth = 1
            index += 2
            while index < length and depth:
                if text.startswith("/*", index):
                    depth += 1
                    index += 2
                elif text.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            continue
        literal = _string_literal(text, index)
        if literal is not None:
            content, end = literal
            tokens.append(_Token("str", content, index, end))
            index = end
            continue
        character = _char_literal(text, index)
        if character is not None:
            content, end = character
            tokens.append(_Token("char", content, index, end))
            index = end
            continue
        if ch.isalpha() or ch == "_":
            probe = index + 1
            while probe < length and (text[probe].isalnum() or text[probe] == "_"):
                probe += 1
            tokens.append(_Token("ident", text[index:probe], index, probe))
            index = probe
            continue
        if ch.isdigit():
            probe = index + 1
            while probe < length and (text[probe].isalnum() or text[probe] in "_."):
                probe += 1
            tokens.append(_Token("number", text[index:probe], index, probe))
            index = probe
            continue
        tokens.append(_Token("punct", ch, index, index + 1))
        index += 1
    return tokens


def _mask_test_items(text: str) -> tuple[str, list[str]]:
    tokens = _tokenize(text)
    characters = list(text)
    test_modules: list[str] = []
    index = 0
    while index < len(tokens):
        token = tokens[index]
        bracket = tokens[index + 1] if index + 1 < len(tokens) else None
        if (
            token.kind == "punct"
            and token.text == "#"
            and bracket is not None
            and bracket.kind == "punct"
            and bracket.text == "["
        ):
            depth = 0
            attribute_end = None
            probe = index + 1
            while probe < len(tokens):
                candidate = tokens[probe]
                if candidate.kind == "punct" and candidate.text == "[":
                    depth += 1
                elif candidate.kind == "punct" and candidate.text == "]":
                    depth -= 1
                    if depth == 0:
                        attribute_end = probe
                        break
                probe += 1
            if attribute_end is not None:
                attribute = tokens[index + 1 : attribute_end + 1]
                names = [item.text for item in attribute if item.kind == "ident"]
                has_cfg = "cfg" in names
                has_test = "test" in names
                if has_cfg and has_test and "not" not in names and "any" not in names:
                    item_start = attribute_end + 1
                    if item_start < len(tokens):
                        braces = 0
                        parens = 0
                        brackets = 0
                        saw_block = False
                        item_end = None
                        probe = item_start
                        while probe < len(tokens):
                            candidate = tokens[probe]
                            if candidate.kind == "punct":
                                if candidate.text == "{":
                                    braces += 1
                                    saw_block = True
                                elif candidate.text == "}":
                                    braces -= 1
                                    if saw_block and braces == 0:
                                        following = (
                                            tokens[probe + 1]
                                            if probe + 1 < len(tokens)
                                            else None
                                        )
                                        if (
                                            following is not None
                                            and following.kind == "punct"
                                            and following.text == ";"
                                        ):
                                            item_end = probe + 1
                                        else:
                                            item_end = probe
                                        break
                                elif candidate.text == "(":
                                    parens += 1
                                elif candidate.text == ")":
                                    parens -= 1
                                elif candidate.text == "[":
                                    brackets += 1
                                elif candidate.text == "]":
                                    brackets -= 1
                                elif (
                                    candidate.text == ";"
                                    and braces == 0
                                    and parens == 0
                                    and brackets == 0
                                ):
                                    item_end = probe
                                    break
                            probe += 1
                        if item_end is None:
                            item_end = len(tokens) - 1
                        item_tokens = tokens[item_start : item_end + 1]
                        if (
                            len(item_tokens) >= 3
                            and item_tokens[0].kind == "ident"
                            and item_tokens[0].text == "mod"
                            and item_tokens[1].kind == "ident"
                            and item_tokens[-1].kind == "punct"
                            and item_tokens[-1].text == ";"
                        ):
                            test_modules.append(item_tokens[1].text)
                        start = token.start
                        end = tokens[item_end].end
                        for position in range(start, end):
                            if characters[position] != "\n":
                                characters[position] = " "
                        index = item_end + 1
                        continue
        index += 1
    return "".join(characters), test_modules


def _test_module_paths(files: dict[str, str]) -> set[str]:
    paths: set[str] = set()
    for relative, text in files.items():
        _, modules = _mask_test_items(text)
        if not modules:
            continue
        path = PurePosixPath(relative)
        base = path.parent if path.name == "mod.rs" else path.parent / path.stem
        for module in modules:
            paths.add((base / f"{module}.rs").as_posix())
            paths.add((base / module / "mod.rs").as_posix())
    return paths


def _sql_in_literal(content: str) -> bool:
    if SQL_STATEMENT.match(content):
        return True
    match = SELECT_KEYWORD.match(content)
    return bool(match and SELECT_SQL_SIGNAL.search(match.group("body")))


def _continues_composition(token: _Token) -> bool:
    if token.kind in ("str", "number"):
        return True
    if token.kind == "ident":
        return token.text in JOIN_IDENTS
    if token.kind == "punct":
        return token.text in JOIN_PUNCT
    return False


def _scan_text(text: str) -> tuple[int, int]:
    masked, _ = _mask_test_items(text)
    tokens = _tokenize(masked)
    sql = 0
    visited: set[int] = set()
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token.kind != "str" or index in visited:
            index += 1
            continue
        members: list[tuple[int, str]] = [(index, token.text)]
        visited.add(index)
        probe = index + 1
        while probe < len(tokens) and _continues_composition(tokens[probe]):
            if tokens[probe].kind == "str":
                members.append((probe, tokens[probe].text))
                visited.add(probe)
            probe += 1
        individual = [_sql_in_literal(content) for _, content in members]
        sql += sum(individual)
        if len(members) > 1 and not any(individual):
            joined = "".join(content for _, content in members)
            if _sql_in_literal(joined):
                sql += 1
        index += 1
    code = " ".join(token.text for token in tokens if token.kind not in ("str", "char"))
    driver = len(DRIVER.findall(code))
    return sql, driver


def _scan_workspace() -> dict[str, tuple[int, int]]:
    files = {
        path.relative_to(SRC).as_posix(): _read(path)
        for path in sorted(SRC.rglob("*.rs"))
    }
    test_modules = _test_module_paths(files)
    scanned: dict[str, tuple[int, int]] = {}
    for relative, text in files.items():
        if relative.startswith("db/") or relative in test_modules:
            continue
        counts = _scan_text(text)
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


def test_boundary_guard_detects_raw_multiline_and_composed_sql() -> None:
    evasions = (
        'pub fn query() { let _ = r#"SELECT * FROM accounts"#; }\n',
        'pub fn query() { let _ = "SELECT *\nFROM accounts"; }\n',
        'pub fn query() { let _ = concat!("SEL", "ECT * FROM accounts"); }\n',
        'pub fn query() { let _ = format!("UPDATE {} SET x = 1", "accounts"); }\n',
        'pub fn query() { let _ = "SELECT ".to_owned() + "* FROM accounts"; }\n',
        'pub fn query() { let _ = b"INSERT INTO accounts VALUES (1)"; }\n',
    )
    for text in evasions:
        assert _scan_text(text)[0] >= 1, text
        assert _violations({"domain/new.rs": text}) == [
            "domain/new.rs adds SQL/driver use outside the adapter"
        ]


def test_boundary_guard_detects_driver_crate_paths_and_imports() -> None:
    for text in (
        "use tokio_postgres::config::Config;\n",
        "fn parse(value: &str) -> tokio_postgres::config::Config"
        " { value.parse().unwrap() }\n",
        "use rusqlite::Connection;\n",
        "use postgres::Client;\n",
        "fn connect() { let _ = postgres::Config::new(); }\n",
    ):
        assert _scan_text(text)[1] >= 1, text
        assert _violations({"domain/new.rs": text}) == [
            "domain/new.rs adds SQL/driver use outside the adapter"
        ]


def test_boundary_guard_ignores_comments_and_non_sql_strings() -> None:
    accepted = (
        '// SELECT * FROM accounts\nlet message = "Select a provider to connect:";\n',
        '/* tokio_postgres::config::Config */\nlet label = "SELECTED_PROVIDER";\n',
        'let note = "call update for the selected row";\n',
        'let text = "tokio_postgres is a driver upstream";\n',
    )
    for text in accepted:
        assert _scan_text(text) == (0, 0), text
        assert _violations({"domain/new.rs": text}) == []


def test_test_only_modules_are_excluded_from_the_production_boundary() -> None:
    source = (
        "#[cfg(test)]\nmod tests {\n"
        '    fn query() { let _ = "SELECT * FROM accounts"; }\n'
        "    fn driver() { use tokio_postgres::Config; }\n"
        "}\n"
        'pub fn production() { let _ = "ok"; }\n'
    )
    assert _scan_text(source) == (0, 0)
    files = {"domain/new.rs": source}
    assert _test_module_paths(files) == set()
    declaring = {
        "domain/mod.rs": '#[cfg(all(test, feature = "postgres"))]\n'
        "mod postgres_tests;\n"
    }
    assert _test_module_paths(declaring) == {
        "domain/postgres_tests.rs",
        "domain/postgres_tests/mod.rs",
    }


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


def test_schema_manifest_aligns_with_v89_migration_authority() -> None:
    manifest = json.loads(_read(MANIFEST))
    migration_files = sorted(MIGRATIONS.glob("*.sql"))
    versions = [int(path.name.split("_", 1)[0]) for path in migration_files]
    checksums = json.loads(_read(MIGRATIONS / "checksums.json"))["files"]
    assert len(migration_files) == 89
    assert max(versions) == 89
    assert len(checksums) == 89
    assert set(checksums) == {path.name for path in migration_files}
    assert manifest["schema_version"] == 89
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
