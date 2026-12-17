"""Guard immutable billing facts, secret-free exports, and operator topology."""

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST_SRC = ROOT / "rust/src"
OVERVIEW = ROOT / "architecture/overview.md"
FORBIDDEN_MUTATION = re.compile(
    r"\b(?:UPDATE\s+|DELETE\s+FROM\s+)(?:main\.)?"
    r"(?:billing_settlements|billing_tariff_revisions)\b",
    re.IGNORECASE,
)
CREDENTIAL_NAME = re.compile(
    r"(?i)(?:billing[.]token(?:_env)?|token_env|billing_token|bearer_token|bearer)"
)


def rust_sources() -> list[Path]:
    return sorted(RUST_SRC.rglob("*.rs"))


def test_tariff_revisions_and_settlements_are_not_updated_or_deleted() -> None:
    offenders = []
    for path in rust_sources():
        if FORBIDDEN_MUTATION.search(path.read_text(encoding="utf-8")):
            offenders.append(path.relative_to(ROOT).as_posix())
    assert not offenders, "immutable billing facts have mutation SQL in: " + ", ".join(
        offenders
    )


def test_billing_sql_exports_and_diagnostics_do_not_name_credentials() -> None:
    offenders = []
    sql_literal = re.compile(r'(?s)"((?:\\.|[^"\\])*)"')
    diagnostic = re.compile(r"(?s)tracing::\w+!\s*\((.*?)\);")
    for path in rust_sources():
        text = path.read_text(encoding="utf-8")
        for match in sql_literal.finditer(text):
            literal = match.group(1)
            if re.match(
                r"(?is)^\s*(?:SELECT|INSERT|UPDATE|DELETE|CREATE|ALTER)", literal
            ) and CREDENTIAL_NAME.search(literal):
                offenders.append(f"{path.relative_to(ROOT)} SQL")
        for match in diagnostic.finditer(text):
            if CREDENTIAL_NAME.search(match.group(1)):
                offenders.append(f"{path.relative_to(ROOT)} diagnostic")
    delivery = (RUST_SRC / "billing/delivery.rs").read_text(encoding="utf-8")
    export = delivery.split("pub async fn export_jsonl_range", 1)[-1]
    assert not CREDENTIAL_NAME.search(export), "settlement export names a credential"
    assert not offenders, (
        "credential names occur in billing SQL/diagnostics: " + ", ".join(offenders)
    )
    assert "struct ExportDelivery" in delivery and "struct ExportRow" in delivery


def test_billing_admin_routes_are_in_the_documented_route_topology() -> None:
    overview = OVERVIEW.read_text(encoding="utf-8")
    for route in (
        "/admin/billing",
        "/admin/billing/tariff",
        "/admin/billing/settlements/{settlement_id}/retry",
    ):
        assert route in overview, f"{route} is missing from the route topology"


def test_settlements_command_is_in_the_documented_cli_census() -> None:
    overview = OVERVIEW.read_text(encoding="utf-8")
    cli_census = overview.split("command tree", 1)[-1].split(").", 1)[0]
    assert "settlements" in cli_census, "the CLI command census omits settlements"
