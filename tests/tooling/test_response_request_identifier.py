"""Guard the response request-identifier relationship documented by M059.

The instance writes its identifier under both the member-facing
`X-EggPool-Request-Id` name and the coordinator's compatibility alias,
`X-Proxy-Request-Id`. Both names must identify the same request, the member
log must point at the member-facing name, and client-supplied copies must not
reach a provider or replace the instance's value. The M057 plan must describe
the coordinator's pre-existing response identifier rather than deny it.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
API_REFERENCE = ROOT / "docs" / "api-reference.md"
M057_PLAN = (
    ROOT
    / "plans"
    / "implementation"
    / "public-deployment"
    / "057-the-members-own-request-log.md"
)

MEMBER_HEADER = "X-EggPool-Request-Id"
ALIAS_HEADER = "X-Proxy-Request-Id"


def _paragraph_containing(document: str, anchor: str) -> str:
    """Return the paragraph containing an anchor, case-insensitively."""
    for paragraph in re.split(r"\n\s*\n", document):
        if re.search(re.escape(anchor), paragraph, re.IGNORECASE):
            return paragraph
    raise AssertionError(f"the documentation must contain {anchor!r}")


def _assert_api_reference_relationship(document: str) -> None:
    """Require both published headers and their shared identifier semantics."""
    response_note = _paragraph_containing(
        document, "Every post-admission inference response"
    )
    for header in (MEMBER_HEADER, ALIAS_HEADER):
        assert re.search(re.escape(header), response_note, re.IGNORECASE), (
            f"the response-header note must name {header}"
        )
    assert re.search(r"\bsame\b", response_note, re.IGNORECASE) and re.search(
        r"\b(?:identifier|value)\b", response_note, re.IGNORECASE
    ), "the response-header note must say both names carry the same identifier or value"
    assert re.search(r"client[- ]supplied", response_note, re.IGNORECASE), (
        "the response-header note must describe client-supplied copies"
    )
    assert re.search(r"\beither\b", response_note, re.IGNORECASE), (
        "the response-header note must cover a client-supplied copy of either name"
    )
    assert re.search(
        r"(?:not|never|does not|doesn't)\s+forwarded upstream",
        response_note,
        re.IGNORECASE,
    ), "a client-supplied copy of either name must not be forwarded upstream"
    assert re.search(
        r"(?:never|does not|doesn't)\s+replace", response_note, re.IGNORECASE
    ), "a client-supplied copy of either name must not replace the instance's value"

    member_log = _paragraph_containing(
        document, "request log shows the member's own logical requests"
    )
    for header in (MEMBER_HEADER, ALIAS_HEADER):
        assert re.search(re.escape(header), member_log, re.IGNORECASE), (
            f"the member request-log paragraph must name {header}"
        )
    assert re.search(r"\balias\b", member_log, re.IGNORECASE), (
        "the member request-log paragraph must identify X-Proxy-Request-Id as an alias"
    )


def _assert_m057_response_header_corrected(plan: str) -> None:
    """Reject M057's former denial and require its positive correction."""
    lowered = plan.lower()
    assert (
        "no response-side request identifier header exists anywhere in the server layer"
        not in lowered
    ), "M057 must not deny that a response-side request identifier header existed"
    assert "never returns it to the client" not in lowered, (
        "M057 must not claim the response identifier is never returned to the client"
    )
    assert ALIAS_HEADER.lower() in lowered, (
        "M057 must name the coordinator's pre-existing x-proxy-request-id "
        "response header"
    )


def test_api_reference_documents_both_response_identifier_names() -> None:
    """The API reference ties both response names to the member's request log."""
    _assert_api_reference_relationship(API_REFERENCE.read_text(encoding="utf-8"))


def test_m057_plan_acknowledges_the_existing_response_identifier() -> None:
    """M057 records the pre-existing coordinator header without denying it."""
    _assert_m057_response_header_corrected(M057_PLAN.read_text(encoding="utf-8"))
