"""Guard milestone identifiers against cross-subsystem ambiguity.

A milestone number is local to its subsystem: `M011` names a different
milestone in most subsystems of the tree, so a bare number is valid only
inside the document that owns the milestone it names. A cross-reference names
the subsystem it points at — `<subsystem> M<NNN>` — so a reader can tell
which milestone a sentence is about.

Two rules are enforced:

- every qualified reference resolves: the named subsystem owns a milestone
  with that number;
- every unqualified number belongs to the owning subsystem of the document it
  appears in.

A quotation is evidence of what was written, not a reference the document
makes, so a quoted identifier is left verbatim: the planning-governance
milestone 003 plan quotes the defective identifier on purpose.

The historical tree contains references written before this convention. They
are listed in `GRANDFATHERED`, each with the reason it stays, and they are
reported as an open sweep item in the closure record for planning-governance
milestone 003. The list is exact: a stale entry fails this guard, and so does
an exception that is not listed.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
PLANS = ROOT / "plans"
IMPLEMENTATION = PLANS / "implementation"
CLOSURE = PLANS / "closure"
SUBSYSTEMS = PLANS / "subsystems"

MILESTONE_TOKEN_RE = re.compile(r"(?<![A-Za-z0-9-])M(?P<number>\d{3})(?![0-9])")
ROADMAP_TABLE_RE = re.compile(r"^##[ \t]+12\. Milestone status.*$", re.MULTILINE)
GAP_WORDS = {
    "batch",
    "change",
    "changes",
    "closure",
    "implementation",
    "milestone",
    "milestones",
    "package",
    "plan",
    "plans",
    "record",
    "records",
    "roadmap",
    "roadmaps",
    "set",
    "status",
    "work",
}
# Pre-existing cross-subsystem references written before the convention. Each
# entry maps a document to the milestone numbers it may name without naming
# the subsystem. They are the open sweep item of planning-governance milestone
# 003; removing an entry requires removing the reference it covers.
GRANDFATHERED: dict[str, set[int]] = {
    "plans/closure/dashboard/014-status.md": {24},
    "plans/closure/on-prem-concurrency-performance/001-status.md": {12, 14, 15, 16},
    "plans/closure/on-prem-concurrency-performance/002-status.md": {12, 22, 23},
    "plans/closure/on-prem-member-access/001-status.md": {24},
    "plans/closure/provider-transport/002-status.md": {7},
    "plans/closure/provider-transport/006-status.md": {9, 10},
    "plans/closure/retrieval-interoperability/002-status.md": {3},
    "plans/implementation/dashboard/"
    "014-operator-surface-presentation-and-accessibility-corrective.md": {24},
    "plans/implementation/on-prem-concurrency-performance/"
    "001-pi5-mmc-tail-latency-attribution.md": {12},
    "plans/implementation/on-prem-concurrency-performance/"
    "002-ordinary-server-team-baseline.md": {17, 23},
    "plans/implementation/provider-transport/"
    "002-eggfetch-0.2.2-transport-failure-classification-adoption.md": {7},
    "plans/implementation/retrieval-interoperability/"
    "001-external-rag-contract-and-reference.md": {3},
    "plans/implementation/routing-selection/"
    "008-durable-health-state-repair-and-authentication-failure-durability.md": {24},
    "plans/implementation/runtime-efficiency/"
    "004-behavior-identical-request-path-cost-removal.md": {7, 8, 10},
    "plans/subsystems/on-prem-concurrency-performance-roadmap.md": {
        12,
        14,
        15,
        16,
        17,
        22,
    },
    "plans/subsystems/on-prem-member-access-roadmap.md": {24},
    "plans/subsystems/"
    "provider-profile-metadata-planning-reconciliation-corrective-roadmap.md": {1},
    "plans/subsystems/runtime-efficiency-roadmap.md": {7},
    "plans/subsystems/shared-provider-profile-contract-roadmap.md": {6},
}


def _read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _roadmap_milestones(subsystem: str, text: str) -> set[int]:
    """Return the milestone numbers a roadmap's status table records."""
    match = ROADMAP_TABLE_RE.search(text)
    if match is None:
        return set()
    section = text[match.end() :]
    following = re.search(r"^##[ \t]+", section, re.MULTILINE)
    if following is not None:
        section = section[: following.start()]
    numbers: set[int] = set()
    for line in section.splitlines():
        if not line.startswith("|"):
            continue
        cells = [cell.strip() for cell in line.split("|")]
        if len(cells) < 3:
            continue
        identifier = re.search(r"\d{1,3}", cells[1])
        if identifier is not None:
            numbers.add(int(identifier.group(0)))
    return numbers


def _milestone_sets() -> dict[str, set[int]]:
    """Return the milestone numbers each subsystem owns."""
    sets: dict[str, set[int]] = {}
    for path in IMPLEMENTATION.glob("*/*.md"):
        if path.name == "README.md":
            continue
        number = re.match(r"(\d{3})", path.name)
        if number is not None:
            sets.setdefault(path.parent.name, set()).add(int(number.group(1)))
    for path in CLOSURE.glob("*/*-status.md"):
        number = re.match(r"(\d{3})", path.name)
        if number is not None:
            sets.setdefault(path.parent.name, set()).add(int(number.group(1)))
    for path in SUBSYSTEMS.glob("*-roadmap.md"):
        subsystem = path.name[: -len("-roadmap.md")]
        sets.setdefault(subsystem, set()).update(
            _roadmap_milestones(subsystem, _read(path))
        )
    return sets


def _spelling(subsystem: str) -> tuple[str, ...]:
    """Return the accepted spellings of a subsystem name in a reference."""
    return (subsystem, subsystem.replace("-", " "))


QUOTATION_RE = re.compile(
    r"\"[^\"]{0,400}\"|\u201c[^\u201d]{0,400}\u201d|\u2018[^\u2019]{0,400}\u2019",
    re.DOTALL,
)


def _quoted_spans(text: str) -> list[tuple[int, int]]:
    """Return the character ranges a quotation covers.

    A quotation may wrap across lines, and it is bounded so that an
    unmatched quote cannot hide an unbounded span of the document.
    """
    return [(match.start(), match.end()) for match in QUOTATION_RE.finditer(text)]


def _in_quotation(spans: list[tuple[int, int]], position: int) -> bool:
    """Report whether a position falls inside a quoted span."""
    return any(start <= position < end for start, end in spans)


def _paragraph_bounds(text: str, position: int) -> tuple[int, int]:
    """Return the bounds of the paragraph a position belongs to."""
    start = text.rfind("\n\n", 0, position) + 2
    end = text.find("\n\n", position)
    if end == -1:
        end = len(text)
    return start, end


def _gap_binds(gap: str) -> bool:
    """Report whether the text between a subsystem name and an identifier binds.

    The name governs the identifier only when it directly precedes it, or when
    a possessive or relational word stands between them — a subsystem's
    roadmap, closure record or milestone status row. A conjunction separates
    two subjects, so a name followed by "and" governs nothing that follows.
    """
    normalized = gap.replace("\u2019s", "'s")
    if re.search(r"\b(?:and|or)\b|&", normalized):
        return False
    words = re.findall(r"[A-Za-z]+", normalized.replace("'s", " "))
    return all(word.lower() in GAP_WORDS for word in words)


RANGE_TAIL_RE = re.compile(r"M\d{3}\s*[-/\u2013\u2014]\s*$")


def _qualifier(
    text: str, position: int, spellings: dict[str, tuple[str, ...]]
) -> str | None:
    """Return the subsystem that qualifies a milestone identifier.

    The qualifier is the nearest known subsystem name before the identifier
    inside the same paragraph. A range continues the numbers of the subsystem
    that qualifies its first element, so a name that governs nothing else in
    the paragraph governs no element of the range either.
    """
    start, _end = _paragraph_bounds(text, position)
    window = text[start:position]
    best: tuple[int, str] | None = None
    for subsystem, names in spellings.items():
        for name in names:
            pattern = re.compile(re.escape(name), re.IGNORECASE)
            for match in pattern.finditer(window):
                gap = window[match.end() :]
                if _gap_binds(gap):
                    candidate = (match.start(), subsystem)
                else:
                    tail = RANGE_TAIL_RE.search(gap)
                    if tail is None:
                        continue
                    earlier = gap[: tail.start()]
                    if not _gap_binds(earlier):
                        continue
                    candidate = (match.start(), subsystem)
                if best is None or candidate[0] > best[0]:
                    best = candidate
    return best[1] if best is not None else None


def _documents() -> list[tuple[str, str | None, str]]:
    """Return (relative path, owning subsystem, text) for every planning document."""
    documents: list[tuple[str, str | None, str]] = []
    for directory in (IMPLEMENTATION, CLOSURE, SUBSYSTEMS, PLANS / "adrs"):
        for path in sorted(directory.rglob("*.md")):
            if path.name == "README.md":
                continue
            relative = path.relative_to(ROOT).as_posix()
            owner: str | None = None
            if directory is SUBSYSTEMS:
                owner = path.name[: -len("-roadmap.md")]
            elif directory == PLANS / "adrs":
                owner = None
            else:
                owner = path.parent.name
            documents.append((relative, owner, _read(path)))
    for path in (PLANS / "registry.md", PLANS / "README.md"):
        documents.append((path.relative_to(ROOT).as_posix(), None, _read(path)))
    return documents


def unresolved_qualified_references(
    documents: list[tuple[str, str | None, str]] | None = None,
) -> list[str]:
    """Report a qualified reference that names a milestone nobody owns."""
    documents = documents if documents is not None else _documents()
    milestones = _milestone_sets()
    spellings = {subsystem: _spelling(subsystem) for subsystem in milestones}
    problems: list[str] = []
    for relative, _owner, text in documents:
        spans = _quoted_spans(text)
        for match in MILESTONE_TOKEN_RE.finditer(text):
            if _in_quotation(spans, match.start()):
                continue
            number = int(match.group("number"))
            subsystem = _qualifier(text, match.start(), spellings)
            if subsystem is None:
                continue
            if number not in milestones.get(subsystem, set()):
                problems.append(
                    f"{relative}: {subsystem} M{number:03d} names no milestone "
                    f"in {subsystem}"
                )
    return problems


def cross_subsystem_numbers(
    documents: list[tuple[str, str | None, str]] | None = None,
) -> list[tuple[str, int]]:
    """Report an unqualified number that belongs to another subsystem."""
    documents = documents if documents is not None else _documents()
    milestones = _milestone_sets()
    spellings = {subsystem: _spelling(subsystem) for subsystem in milestones}
    findings: list[tuple[str, int]] = []
    for relative, owner, text in documents:
        if owner is None:
            continue
        spans = _quoted_spans(text)
        for match in MILESTONE_TOKEN_RE.finditer(text):
            if _in_quotation(spans, match.start()):
                continue
            number = int(match.group("number"))
            if _qualifier(text, match.start(), spellings) is not None:
                continue
            if number in milestones.get(owner, set()):
                continue
            findings.append((relative, number))
    return findings


def test_qualified_milestone_references_resolve() -> None:
    """A reference that names a subsystem must name one of its milestones."""
    problems = unresolved_qualified_references()
    assert not problems, "unresolved milestone references:\n" + "\n".join(problems)


def test_unqualified_milestone_numbers_belong_to_their_subsystem() -> None:
    """A bare number in a subsystem document names that subsystem's milestone."""
    findings = cross_subsystem_numbers()
    unexpected = [
        f"{relative}: M{number:03d}"
        for relative, number in findings
        if number not in GRANDFATHERED.get(relative, set())
    ]
    assert not unexpected, "cross-subsystem milestone numbers:\n" + "\n".join(
        unexpected
    )


def test_the_grandfathered_exceptions_are_exact() -> None:
    """The grandfathered list holds every exception and nothing else."""
    findings = cross_subsystem_numbers()
    found: dict[str, set[int]] = {}
    for relative, number in findings:
        found.setdefault(relative, set()).add(number)
    stale = {
        relative: sorted(numbers - found.get(relative, set()))
        for relative, numbers in GRANDFATHERED.items()
        if numbers - found.get(relative, set())
    }
    assert not stale, f"stale grandfathered entries: {stale}"


def test_an_ambiguous_identifier_is_rejected() -> None:
    """A number that belongs to another subsystem fails the ownership rule."""
    documents = [
        (
            "plans/closure/routing-selection/999-status.md",
            "routing-selection",
            "The change set carries the M011 counters.\n",
        )
    ]
    findings = cross_subsystem_numbers(documents)
    assert findings == [("plans/closure/routing-selection/999-status.md", 11)]


def test_a_qualified_reference_to_a_missing_milestone_is_rejected() -> None:
    """A reference naming a subsystem and a number nobody owns fails."""
    documents = [
        (
            "plans/closure/routing-selection/999-status.md",
            "routing-selection",
            "The change set carries the coordinator-lifecycle M047 counters.\n",
        )
    ]
    problems = unresolved_qualified_references(documents)
    assert problems, "a reference to a missing milestone was accepted"


def test_a_quotation_is_not_a_reference() -> None:
    """A quoted defective identifier is evidence, not a reference."""
    documents = [
        (
            "plans/implementation/planning-governance/999-example.md",
            "planning-governance",
            'The record calls the milestone "M012" and names it wrongly.\n',
        )
    ]
    assert cross_subsystem_numbers(documents) == []
