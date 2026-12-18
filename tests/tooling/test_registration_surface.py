"""Guard the registration surface's routing, profile gate, and token storage.

A registration path omitted from the authentication predicate can become
unreachable, while adding it to the profile-blind list bypasses the deployment
profile gate. These checks also keep raw tokens out of persistence, the reserved
audit actor scoped to its owner, and route documentation aligned with the router.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
SERVER = RUST_SRC / "server"
SERVER_MOD = SERVER / "mod.rs"
MIDDLEWARE = SERVER / "middleware.rs"
REGISTRATION_MODULE = RUST_SRC / "registration.rs"
REGISTRATION_PERSISTENCE = RUST_SRC / "db" / "domains" / "registration.rs"
MIGRATION = ROOT / "rust" / "assets" / "db" / "migrations" / "0072_registration.sql"
INVITATION_MIGRATION = (
    ROOT / "rust" / "assets" / "db" / "migrations" / "0081_member_invitations.sql"
)
OVERVIEW = ROOT / "architecture" / "overview.md"

REGISTRATION_PATHS = (
    "/site/register",
    "/site/register/resend",
    "/site/verify",
    "/site/recover",
    "/site/reset",
    "/site/invite",
)
PUBLIC_MODEL_ROUTE_PATHS = (
    "/site/models",
    "/site/models/compare",
    "/site/models/{model_id}",
)
NON_REGISTRATION_SITE_PATHS = {
    "/site",
    "/site/pricing",
    "/site/stats",
    "/site/about",
    "/site/faq",
    "/site/terms",
    "/site/privacy",
    "/site/quickstart",
    "/site/docs",
    "/site/docs/quickstart",
    "/site/docs/api",
    "/site/docs/clients",
    "/site/docs/models",
    "/site/docs/limits",
    "/site/docs/troubleshooting",
    # Public model pages do not issue registration credentials. The dynamic
    # model route is stored here in its Axum route-template form.
    *PUBLIC_MODEL_ROUTE_PATHS,
    # The two discovery documents are public-site paths that issue no
    # credential, so they are not registration routes.
    "/site/robots.txt",
    "/site/sitemap.xml",
}


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _function_body(source: str, name: str, path: Path) -> str:
    marker = f"fn {name}"
    start = source.find(marker)
    assert start != -1, f"{path.relative_to(ROOT)} must define {marker}"
    opening = source.find("{", start)
    assert opening != -1, f"{path.relative_to(ROOT)} must open the {marker} body"
    closing = source.find("\n}", opening)
    assert closing != -1, f"{path.relative_to(ROOT)} must close the {marker} body"
    return source[opening + 1 : closing]


def _registration_site_paths(paths: list[str]) -> list[str]:
    return [
        path
        for path in paths
        if path not in NON_REGISTRATION_SITE_PATHS
        and not path.startswith("/site/static/")
        # The operator's own Markdown pages are a public-site namespace, not
        # a registration route: they issue no credential.
        and not path.startswith("/site/pages/")
    ]


def _call_arguments(source: str, opening: int) -> list[str]:
    """Split Rust call arguments, ignoring nested delimiters and strings."""
    arguments: list[str] = []
    start = opening + 1
    paren_depth = 1
    bracket_depth = 0
    brace_depth = 0
    in_string = False
    escaped = False

    for index in range(opening + 1, len(source)):
        character = source[index]
        if in_string:
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == '"':
                in_string = False
            continue
        if character == '"':
            in_string = True
        elif character == "(":
            paren_depth += 1
        elif character == ")":
            paren_depth -= 1
            if paren_depth == 0:
                tail = source[start:index].strip()
                if tail or arguments:
                    arguments.append(tail)
                return arguments
        elif character == "[":
            bracket_depth += 1
        elif character == "]":
            bracket_depth -= 1
        elif character == "{":
            brace_depth += 1
        elif character == "}":
            brace_depth -= 1
        elif (
            character == ","
            and paren_depth == 1
            and bracket_depth == 0
            and brace_depth == 0
        ):
            arguments.append(source[start:index].strip())
            start = index + 1
    return []


def _is_registration_literal(expression: str) -> bool:
    return expression.strip() in {'"registration"', '&"registration"'}


def _first_bound_registration_literal(expression: str) -> bool:
    value = expression.strip()
    if _is_registration_literal(value):
        return True
    return (
        re.match(
            r'^(?:params!\s*)?[\[(]\s*&?\s*"registration"\s*(?:,|\]|\))',
            value,
        )
        is not None
    )


def _has_literal_registration_audit_actor(source: str) -> bool:
    """Find a hard-coded literal only in an audit call's actor argument."""
    helper_call = re.compile(r"\b(?:record_audit|insert_audit|audit)\s*\(")
    for match in helper_call.finditer(source):
        opening = source.find("(", match.start())
        arguments = _call_arguments(source, opening)
        if not arguments:
            continue
        first = arguments[0].strip().lstrip("&")
        actor_index = (
            1
            if first.split(".", 1)[0] in {"connection", "conn", "transaction", "tx"}
            else 0
        )
        if actor_index < len(arguments) and _is_registration_literal(
            arguments[actor_index]
        ):
            return True

    execute_call = re.compile(r"\b\w+\.execute\s*\(")
    for match in execute_call.finditer(source):
        opening = source.find("(", match.start())
        arguments = _call_arguments(source, opening)
        if len(arguments) < 2 or not re.search(
            r"\bINSERT\s+INTO\s+user_admin_audit\b", arguments[0], re.IGNORECASE
        ):
            continue
        sql = re.sub(r"\\\r?\n\s*", " ", arguments[0])
        insert = re.search(
            r"INSERT\s+INTO\s+user_admin_audit\s*\((?P<columns>[^)]*)\)"
            r"\s*VALUES\s*\((?P<values>[^)]*)\)",
            sql,
            re.IGNORECASE,
        )
        if insert is None:
            continue
        columns = [
            column.strip().strip('"').lower()
            for column in insert.group("columns").split(",")
        ]
        if "actor_id" not in columns:
            continue
        actor_index = columns.index("actor_id")
        values = [value.strip() for value in insert.group("values").split(",")]
        if actor_index >= len(values):
            continue
        actor_value = values[actor_index]
        if actor_value in {"'registration'", '"registration"'}:
            return True
        placeholder = re.fullmatch(r"\?(\d*)", actor_value)
        if placeholder is not None:
            parameter_index = (
                int(placeholder.group(1)) - 1 if placeholder.group(1) else actor_index
            )
            if parameter_index == 0 and _first_bound_registration_literal(arguments[1]):
                return True
    return False


def test_registration_routes_match_the_public_site_predicate() -> None:
    server = _read(SERVER_MOD)
    route_paths = re.findall(r'\.route\(\s*"(/site(?:/[^"]*)?)"', server)
    model_routes = {
        path
        for path in route_paths
        if path == "/site/models" or path.startswith("/site/models/")
    }
    assert model_routes == set(PUBLIC_MODEL_ROUTE_PATHS), (
        f"{SERVER_MOD.relative_to(ROOT)} must census the directory, "
        "comparison, and single-model routes; "
        f"found {sorted(model_routes)}"
    )
    mounted = _registration_site_paths(route_paths)
    expected_count = len(REGISTRATION_PATHS)
    assert len(mounted) == expected_count, (
        f"{SERVER_MOD.relative_to(ROOT)} must mount exactly {expected_count} "
        f"registration paths; found {len(mounted)}: {mounted}"
    )
    assert set(mounted) == set(REGISTRATION_PATHS), (
        f"{SERVER_MOD.relative_to(ROOT)} registration route mounts differ from "
        f"the required paths: {sorted(set(REGISTRATION_PATHS) - set(mounted))}"
    )

    middleware = _read(MIDDLEWARE)
    predicate = _function_body(middleware, "is_public_site_path", MIDDLEWARE)
    predicate_paths = re.findall(r'\bpath\s*==\s*"(/site(?:/[^"]*)?)"', predicate)
    permitted = _registration_site_paths(predicate_paths)
    assert len(permitted) == expected_count, (
        f"{MIDDLEWARE.relative_to(ROOT)} is_public_site_path must list exactly "
        f"{expected_count} registration paths; found {len(permitted)}: {permitted}"
    )
    assert set(permitted) == set(mounted), (
        f"{MIDDLEWARE.relative_to(ROOT)} is_public_site_path must match the "
        f"registration mounts in {SERVER_MOD.relative_to(ROOT)}; "
        f"missing: {sorted(set(mounted) - set(permitted))}; "
        f"extra: {sorted(set(permitted) - set(mounted))}"
    )


def test_registration_paths_stay_out_of_the_unconditional_public_list() -> None:
    middleware = _read(MIDDLEWARE)
    unconditional = _function_body(middleware, "is_unconditionally_public", MIDDLEWARE)
    leaked = [path for path in REGISTRATION_PATHS if f'"{path}"' in unconditional]
    assert not leaked, (
        f"{MIDDLEWARE.relative_to(ROOT)} must keep registration paths out of "
        "the profile-blind list: /site access is gated by the deployment profile "
        "and the early return in authenticate"
    )
    assert '"/site' not in unconditional, (
        f"{MIDDLEWARE.relative_to(ROOT)} must keep /site out of the profile-blind "
        "list: /site access is gated by the deployment profile and the early "
        "return in authenticate"
    )


def test_email_token_migration_stores_only_selector_and_digest() -> None:
    migration = _read(MIGRATION)
    table = re.search(
        r"CREATE TABLE\s+email_tokens\s*\((?P<body>.*?)\n\);",
        migration,
        re.IGNORECASE | re.DOTALL,
    )
    assert table is not None, (
        f"{MIGRATION.relative_to(ROOT)} must define the email_tokens table"
    )

    columns: set[str] = set()
    for line in table.group("body").splitlines():
        column = re.match(r"\s*([A-Za-z_][A-Za-z0-9_]*)\s+", line)
        if column and column.group(1).upper() not in {
            "CHECK",
            "FOREIGN",
            "PRIMARY",
            "UNIQUE",
        }:
            columns.add(column.group(1).lower())
    assert {"selector", "digest"} <= columns, (
        f"{MIGRATION.relative_to(ROOT)} email_tokens must store selector and digest"
    )

    raw_token_columns = sorted(
        column
        for column in columns
        if re.search(r"token|secret|value", column, re.IGNORECASE)
    )
    assert not raw_token_columns, (
        f"{MIGRATION.relative_to(ROOT)} email_tokens has raw-token-like columns: "
        f"{raw_token_columns}"
    )
    raw_token_inserts = re.findall(
        r"\bINSERT(?:\s+OR\s+\w+)?\s+INTO\s+[\x27\x22]?email_tokens[\x27\x22]?\b",
        migration,
        re.IGNORECASE,
    )
    assert not raw_token_inserts, (
        f"{MIGRATION.relative_to(ROOT)} must not INSERT a raw email token; "
        "only the selector/digest pair belongs in the token store"
    )


def test_invitation_migration_stores_only_selector_and_digest() -> None:
    migration = _read(INVITATION_MIGRATION)
    table = re.search(
        r"CREATE TABLE\s+member_invitations\s*\((?P<body>.*?)\n\);",
        migration,
        re.IGNORECASE | re.DOTALL,
    )
    assert table is not None, (
        f"{INVITATION_MIGRATION.relative_to(ROOT)} must define member_invitations"
    )
    columns = {
        column.group(1).lower()
        for line in table.group("body").splitlines()
        if (column := re.match(r"\s*([A-Za-z_][A-Za-z0-9_]*)\s+", line))
        and column.group(1).upper() not in {"CHECK", "FOREIGN", "PRIMARY", "UNIQUE"}
    }
    assert {"selector", "digest"} <= columns
    raw_token_columns = sorted(
        column
        for column in columns
        if re.search(r"token|secret|value", column, re.IGNORECASE)
    )
    assert not raw_token_columns, f"raw invitation token columns: {raw_token_columns}"


def test_registration_audit_actor_is_owned_by_registration_module() -> None:
    registration_source = _read(REGISTRATION_MODULE)
    assert re.search(
        r'(?m)^pub const REGISTRATION_ACTOR: &str = "registration";$',
        registration_source,
    ), (
        f"{REGISTRATION_MODULE.relative_to(ROOT)} must define "
        'REGISTRATION_ACTOR as "registration"'
    )

    rust_files = sorted(RUST_SRC.rglob("*.rs"))
    constant_users = {
        path for path in rust_files if re.search(r"\bREGISTRATION_ACTOR\b", _read(path))
    }
    assert constant_users == {REGISTRATION_MODULE, REGISTRATION_PERSISTENCE}, (
        "REGISTRATION_ACTOR must be referenced only by its owner and its "
        f"typed persistence module; found "
        f"{sorted(path.relative_to(ROOT).as_posix() for path in constant_users)}"
    )

    hard_coded_users = {
        path
        for path in rust_files
        if _has_literal_registration_audit_actor(_read(path))
    }
    unexpected = sorted(
        path.relative_to(ROOT).as_posix()
        for path in hard_coded_users
        if path != REGISTRATION_MODULE
    )
    assert not unexpected, (
        'the literal "registration" may be an audit actor only in '
        f"{REGISTRATION_MODULE.relative_to(ROOT)}; "
        f"found audit call sites in {unexpected}"
    )


def test_route_topology_lists_every_registration_path() -> None:
    overview = _read(OVERVIEW)
    matches = re.findall(
        r"^Route topology[^\n]*:.*?(?=\n\n)",
        overview,
        re.MULTILINE | re.DOTALL,
    )
    assert len(matches) == 1, (
        f"{OVERVIEW.relative_to(ROOT)} must contain exactly one "
        f"route topology paragraph; found {len(matches)}"
    )
    documented = set(re.findall(r"\x60(/site/[^\x60]+)\x60", matches[0]))
    missing = [path for path in REGISTRATION_PATHS if path not in documented]
    assert not missing, (
        f"{OVERVIEW.relative_to(ROOT)} route topology is missing registration paths: "
        f"{missing}"
    )
