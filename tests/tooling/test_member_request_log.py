"""Guard the member's own request log.

A member sees the requests their own credentials made. The request table
is wide and grows, so the member's read names its columns explicitly and
never selects a column the page must not show: the client address, the
provider, the upstream account, the upstream request identifier, the raw
error text, the thinking trace, the raw usage, and the request hashes.

These checks hold that boundary in place. They read the one user-scoped
request read and the member page's own renderer, so a query that widens
into a forbidden column fails here rather than in review.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST_SRC = ROOT / "rust" / "src"
IDENTITY = RUST_SRC / "db" / "domains" / "identity.rs"
MEMBER_SURFACE = RUST_SRC / "server" / "member_surface.rs"
BRANDING = RUST_SRC / "public_site.rs"

# The columns the member's page must never show.
FORBIDDEN_COLUMNS = (
    "client_ip",
    "provider_id",
    "account_id",
    "upstream_request_id",
    "error_message",
    "error_detail",
    "thinking_trace_json",
    "raw_usage_json",
    "request_shape_hash",
    "stable_prefix_hash",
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


def test_the_member_request_query_selects_no_forbidden_column() -> None:
    """The one user-scoped read names its columns."""
    body = _item_body(IDENTITY.read_text(encoding="utf-8"), "recent_user_requests")
    for column in FORBIDDEN_COLUMNS:
        assert column not in body, f"the member request query must not select {column}"


def test_the_member_request_query_keeps_the_logical_predicate() -> None:
    """The gateway's own selector children never reach a member."""
    body = _item_body(IDENTITY.read_text(encoding="utf-8"), "recent_user_requests")
    assert "request_kind = 'logical'" in body, (
        "the member request query keeps the logical-request predicate"
    )


def test_the_member_request_page_has_a_bounded_two_ended_cursor() -> None:
    """The existing cursor appears at both ends of each 25-row page."""
    source = MEMBER_SURFACE.read_text(encoding="utf-8")
    assert re.search(r"REQUEST_LOG_PAGE_SIZE: usize = 25;", source), (
        "the request log page is bounded to twenty-five rows"
    )
    body = _item_body(source, "request_log_body")
    assert 'r#"{head}{note}{next}{table}{next}"#' in body, (
        "the same cursor renders above and below the table"
    )
    assert "input = group_digits(row.input_tokens)" in body
    assert "output = group_digits(row.output_tokens)" in body


def test_the_member_request_table_keeps_its_values_whole() -> None:
    """A value reads as one word; the table scrolls instead of splitting it."""
    body = _item_body(MEMBER_SURFACE.read_text(encoding="utf-8"), "request_log_body")
    assert '"site-request-log"' in body, (
        "the member's request table carries the scope that keeps its values whole"
    )
    css = BRANDING.read_text(encoding="utf-8")
    assert (
        ".site-request-log th,.site-request-log td"
        "{overflow-wrap:normal;word-break:normal}" in css
    ), "a value in the member's request table must not break inside a word"


def test_the_member_request_page_renders_no_forbidden_column() -> None:
    """The rendered row carries the named columns and nothing else."""
    body = _item_body(MEMBER_SURFACE.read_text(encoding="utf-8"), "request_log_body")
    for column in FORBIDDEN_COLUMNS:
        assert column not in body, f"the member request page must not render {column}"
