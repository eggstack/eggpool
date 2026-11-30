"""Guard the routing selection boundary against policy I/O (M004).

Admission resolves one immutable routing-policy snapshot per request and
selection reads that value. If ``rust/src/routing`` reaches for the policy
service, a database handle, or a database error type, selection has regained
I/O and the one-snapshot-per-request invariant is gone. The same file pins the
snapshot shape so a future edit cannot swap it for a service handle.
"""

from pathlib import Path
import re

ROOT = Path(__file__).parents[2]
ROUTING = ROOT / "rust/src/routing"
FACTS = ROUTING / "eligibility.rs"
ENDPOINTS = ROOT / "rust/src/coordinator/endpoints.rs"

# A handle, not data: each of these would let selection read policy or SQLite
# after admission has already frozen the request's inputs.
FORBIDDEN_IN_SELECTION = (
    "RoutingPolicyService",
    "crate::db::",
    "Database",
)

SNAPSHOT_FIELD = re.compile(r"pub\s+routing_policy:\s*(?P<type>[^,\n]+),")

EXPECTED_SNAPSHOT_TYPE = (
    "Option<Arc<crate::routing_policy::RoutingPolicySnapshot>>"
)


def test_selection_reads_no_policy_service_or_database_handle() -> None:
    offenders: list[str] = []
    for path in sorted(ROUTING.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        for needle in FORBIDDEN_IN_SELECTION:
            if needle in text:
                offenders.append(f"{path.relative_to(ROOT)} contains {needle!r}")
    assert not offenders, (
        "selection must consume an immutable snapshot, not a handle:\n"
        + "\n".join(offenders)
    )


def test_routing_facts_carry_an_arc_snapshot() -> None:
    match = SNAPSHOT_FIELD.search(FACTS.read_text(encoding="utf-8"))
    assert match, "RoutingRequestFacts must declare a routing_policy field"
    declared = " ".join(match.group("type").split())
    assert declared == EXPECTED_SNAPSHOT_TYPE, (
        "RoutingRequestFacts::routing_policy must stay an Arc snapshot, "
        f"found {declared!r}"
    )


def test_admission_resolves_one_snapshot_per_inference_surface() -> None:
    """Chat, compact, and embeddings each resolve the snapshot exactly once.

    The count is the guard: a new inference surface must add its own capture,
    and a re-resolve inside fact construction changes the number. The selector
    receives the same Arc, so the internal dispatch cannot read a second one.
    """
    production = ENDPOINTS.read_text(encoding="utf-8").split("#[cfg(test)]")[0]
    assert production.count("state.routing_policy_snapshot()") == 3, (
        "expected one snapshot resolution per inference surface "
        "(chat/streaming, compact, embeddings)"
    )
    assert production.count("routing_facts.routing_policy = Some(") == 3, (
        "every surface must attach the captured snapshot to its routing facts"
    )
    assert "with_routing_policy(Arc::clone(routing_policy))" in production, (
        "the selector must receive the request's snapshot, not a new read"
    )
