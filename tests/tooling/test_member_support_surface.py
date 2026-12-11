"""Guard the member's support and service-state surfaces.

The member's support page states the contact the operator declared, the
intake paths the instance serves, and the instance's own condition. It
publishes nothing about any upstream: the aggregation it reads also
carries account counts, a model count, a version, and an address, and
taking that struct whole is the easiest disclosure mistake this page can
make.

These checks hold that boundary in place. They read the member surface's
own source and the stored column's two sides, so a page that names a
provider, an account, or a count fails here rather than in review.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
MEMBER_SURFACE = RUST_SRC / "server" / "member_surface.rs"
CONTENT = RUST_SRC / "public_site_content.rs"
MIGRATION = (
    ROOT / "rust" / "assets" / "db" / "migrations" / "0086_public_site_support_contact.sql"
)

# The operator facts the member page must not publish.
FORBIDDEN = (
    "model_count",
    "routable_accounts",
    "enabled_accounts",
    "provider_id",
    "account_id",
    "api_key",
)

def _blank_literals(source: str) -> str:
    """The source with every string literal's contents blanked out.

    Brace counting is only meaningful when a literal's braces are hidden.
    """
    out: list[str] = []
    index = 0
    length = len(source)
    while index < length:
        char = source[index]
        if char == "r":
            probe = index + 1
            hashes = 0
            while probe < length and source[probe] == "#":
                hashes += 1
                probe += 1
            if probe < length and source[probe] == '"':
                terminator = '"' + "#" * hashes
                end = source.find(terminator, probe + 1)
                end = length if end == -1 else end + len(terminator)
                out.append(" " * (end - index))
                index = end
                continue
        if char == "'":
            probe = index + 1
            if probe < length and source[probe] == "\\":
                probe += 2
            else:
                probe += 1
            if probe < length and source[probe] == "'":
                out.append(" " * (probe + 1 - index))
                index = probe + 1
                continue
        if char == '"':
            start = index
            index += 1
            while index < length:
                if source[index] == "\\":
                    index += 2
                    continue
                if source[index] == '"':
                    index += 1
                    break
                index += 1
            out.append(" " * (index - start))
            continue
        out.append(char)
        index += 1
    return "".join(out)


def _item_body(source: str, name: str) -> str:
    """One Rust item's body, by its name.

    The body is found by brace matching over a copy of the source in which
    every string literal has been blanked out, so a brace inside a literal
    cannot end the item early.
    """
    match = re.search(
        r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?"
        r"(?:struct|enum|impl|fn|trait)\s+" + re.escape(name) + r"\b",
        source,
    )
    assert match is not None, f"{name} must exist in the source"
    blanked = _blank_literals(source)
    start = blanked.index("{", match.end())
    depth = 0
    for index in range(start, len(blanked)):
        if blanked[index] == "{":
            depth += 1
        elif blanked[index] == "}":
            depth -= 1
            if depth == 0:
                return source[start : index + 1]
    raise AssertionError(f"{name} has no closing brace")


def test_the_member_support_page_names_no_provider_account_or_count() -> None:
    """The page reads an allowlist, not the aggregation's whole struct."""
    source = MEMBER_SURFACE.read_text(encoding="utf-8")
    for name in ("support_body", "member_support_page", "console_support_body"):
        body = _item_body(source, name)
        for token in FORBIDDEN:
            assert token not in body, (
                f"the member support page must not name {token}"
            )


def test_the_member_service_state_is_an_allowlisted_projection() -> None:
    """The projection carries the allowlist and nothing wider."""
    source = MEMBER_SURFACE.read_text(encoding="utf-8")
    projection = _item_body(source, "ServiceState")
    for token in FORBIDDEN:
        assert token not in projection, (
            f"the member service state must not carry {token}"
        )
    for field in ("status", "ready", "available", "reason_code", "observed_at"):
        assert field in projection, f"the member service state carries {field}"


def test_the_support_contact_bound_is_the_same_number_on_both_sides() -> None:
    """The Rust bound and the SQL bound are one number, stated twice."""
    content = CONTENT.read_text(encoding="utf-8")
    match = re.search(
        r"pub const MAX_SUPPORT_CONTACT_BYTES:\s*usize\s*=\s*([0-9_]+);", content
    )
    assert match is not None, "the support contact bound is stated once in Rust"
    bound = int(match.group(1).replace("_", ""))
    assert bound == 2048, "the support contact bound matches the URL bound"
    migration = MIGRATION.read_text(encoding="utf-8")
    assert re.search(r"length\(support_contact\)\s*<=\s*" + str(bound), migration), (
        "the SQL bound matches the Rust bound"
    )


def test_the_stored_contact_lives_on_the_public_site_state_singleton() -> None:
    """The stored value is one column on the one table, not a second table."""
    migration = MIGRATION.read_text(encoding="utf-8")
    assert "ALTER TABLE public_site_state ADD COLUMN support_contact" in migration, (
        "the support contact is a column on public_site_state"
    )
    assert "CREATE TABLE" not in migration, "the migration adds no table"
