"""Guard the deployment-capacity roadmap's implementation resolutions.

The four closed milestones each shipped a design that differs from the one the
roadmap originally described: a capacity refusal that names the posture rather
than the deployment profile, an access state that rides with the credential
read, a retention tick that orders by the age index and keeps a pending
request's reservation, and a public admission default that reuses the
instance's existing limiter. The roadmap carries one
`Implementation resolutions (M001\u2013M004)` block that states what shipped.

A roadmap that quietly returns to the superseded design is the same defect
under a new name, so this guard fails when the block disappears, when a
resolution is dropped, or when a superseded statement comes back.
"""

from pathlib import Path

ROOT = Path(__file__).parents[2]
ROADMAP = ROOT / "plans" / "subsystems" / "deployment-capacity-roadmap.md"

BLOCK_HEADING = "### Implementation resolutions (M001\u2013M004)"

# The superseded statements the four closures replaced. None of them may
# survive anywhere in the roadmap, and none of them may sit in the text
# before the resolutions block.
SUPERSEDED = (
    "ResolvedCapacity { posture, declared }",
    "DeploymentProfileError::MissingPrerequisite` with the exact key",
    "rust/src/server/middleware.rs::predicted_funding_source",
    "Five reads and two writes per",
    "The public admission default must reuse that milestone's overflow vocabulary",
    "one `Database::call` returning access state, model-policy revision",
    "replaces the access-state read",
)

# The markers each resolution must carry, so a dropped resolution fails the
# guard even when the block itself survives.
RESOLUTIONS = {
    "M001": (
        "DeploymentProfileError::MissingCapacityPrerequisite",
        "DeploymentProfileError::UnknownCapacity",
        "CapacityDeclaration",
    ),
    "M002": (
        "access state rides with the personal",
        "caller-supplied closure",
    ),
    "M003": (
        "configured batch count stays a floor",
        "`started_at, id`",
        "a pending request and the active reservation it holds both survive a tick",
    ),
    "M004": (
        "`routing-policy-capacity` M003 overflow vocabulary",
        "60,000 to 600,000 requests per minute",
    ),
}


def _normalized(text: str) -> str:
    """Collapse whitespace runs, so a re-wrapped roadmap still matches."""
    return " ".join(text.split())


def _roadmap() -> str:
    """The deployment-capacity roadmap, as one searchable body."""
    return _normalized(ROADMAP.read_text(encoding="utf-8"))


def test_the_implementation_resolutions_block_exists() -> None:
    """The roadmap states what the four closed milestones shipped."""
    assert BLOCK_HEADING in _roadmap(), (
        "the deployment-capacity roadmap must carry its implementation "
        "resolutions block"
    )


def test_the_block_names_the_four_resolutions() -> None:
    """Every milestone keeps its own resolution in the block."""
    roadmap = _roadmap()
    block = roadmap[roadmap.index(BLOCK_HEADING) :]
    for milestone, markers in RESOLUTIONS.items():
        assert f"**{milestone} " in block, (
            f"the {milestone} resolution is missing from the block"
        )
        for marker in markers:
            assert marker in block, f"the {milestone} resolution must name {marker!r}"


def test_the_text_before_the_block_carries_no_superseded_statement() -> None:
    """The roadmap's own design statements match the shipped code."""
    roadmap = _roadmap()
    before = roadmap[: roadmap.index(BLOCK_HEADING)]
    offenders = [marker for marker in SUPERSEDED if marker in before]
    assert not offenders, (
        "the roadmap states a design the closed milestones replaced:\n"
        + "\n".join(offenders)
    )


def test_the_roadmap_carries_no_superseded_statement() -> None:
    """No superseded statement survives anywhere in the roadmap."""
    offenders = [marker for marker in SUPERSEDED if marker in _roadmap()]
    assert not offenders, (
        "the roadmap states a design the closed milestones replaced:\n"
        + "\n".join(offenders)
    )
