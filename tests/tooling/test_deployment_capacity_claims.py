"""Guard the corrected M009 evidence claims against the files they describe.

The M009 closure record and its evidence index once stated more than the
retained reports and the shipped runner contain: the paced-stream fixture's
own counter was called the server's, a simultaneously-open-stream measurement
was graded although none was made, the six local streaming controls were
graded `pass` while every one reports `not-measured`, and the stabilization
window was called 30 seconds while the runner uses 3.0. `docs/deployment.md`
described the startup line as unindented where `rust/src/runtime.rs` prints
the same two spaces `check-config` prints.

This guard reads committed files only and edits no retained report. It is the
record-claim companion to `test_closure_record_citations.py`: that guard
proves a citation resolves, and this one proves the sentences and the code
agree. Keep every phrase here verbatim: a bullet or a row whose wording is
paraphrased stops proving the claim it was written for.
"""

from __future__ import annotations

from pathlib import Path

ROOT = Path(__file__).parents[2]
RECORD = ROOT / "plans/closure/deployment-capacity/009-status.md"
INDEX = ROOT / "artifacts/qualification/deployment-capacity-m009/README.md"
DOC = ROOT / "docs/deployment.md"
RUNTIME = ROOT / "rust/src/runtime.rs"
RUNNER = ROOT / "scripts/qualification_sbc.py"

# A claim the evidence does not support. Each entry is (label, path, phrase)
# and the phrase must not appear anywhere in the file.
OVERSTATED = (
    ("record", RECORD, "the server's observed peak open streams"),
    ("record", RECORD, "Every retained report records the declared posture"),
    ("record", RECORD, "survives a 30-second stabilization window"),
    ("record", RECORD, "| None. ADR-0040 rejects the candidate"),
    ("index", INDEX, "The server's observed peak open streams"),
    (
        "index",
        INDEX,
        "The comparison is a 2x2 factorial over the two candidate dimensions",
    ),
    ("index", INDEX, "survives a 30-second stabilization window"),
    ("index", INDEX, "The 30-second-stabilization diagnostic"),
    (
        "index",
        INDEX,
        "(recorded in every\n  report's own `environment.declared_capacity_posture`)",
    ),
    ("doc", DOC, "without `check-config`'s two-space indent"),
)

# The corrected claim that must be present, so an edit cannot delete the fact
# while leaving only the absence of the old sentence.
SUPPORTED = (
    ("record", RECORD, "the paced-stream fixture's own observed peak"),
    ("record", RECORD, "3.0-second stabilization window"),
    ("record", RECORD, "All six local cells report"),
    ("record", RECORD, "| partial | The fixture declares the posture"),
    ("record", RECORD, "| partial | The grid measures concurrent client requests"),
    ("record", RECORD, "| partial | The local-posture finite control"),
    ("record", RECORD, "Resolved: ADR-0040 rejects the candidate"),
    ("record", RECORD, "69 of the 108 retained JSON reports"),
    ("index", INDEX, "two arms at client concurrency 64, 256, and 1024"),
    ("index", INDEX, "fixture's own observed peak"),
    ("index", INDEX, "1,024 / 1,024"),
    ("index", INDEX, "256 / 256"),
    ("index", INDEX, "not a matched pair with the grid"),
    ("index", INDEX, "69 of"),
    ("doc", DOC, "carrying the same two-space indent `check-config` prints"),
)


def _read(path: Path) -> str:
    """Read one committed file as text."""
    return path.read_text(encoding="utf-8")


def test_no_overstated_evidence_claim_returns() -> None:
    """Every sentence that overstates its evidence stays out of its file."""
    problems = [
        f"{label}: {phrase!r} returned in {path.relative_to(ROOT)}"
        for label, path, phrase in OVERSTATED
        if phrase in _read(path)
    ]
    assert not problems, "overstated evidence claims:\n" + "\n".join(problems)


def test_every_corrected_claim_is_stated() -> None:
    """A corrected claim is still stated rather than merely removed."""
    problems = [
        f"{label}: {phrase!r} is missing from {path.relative_to(ROOT)}"
        for label, path, phrase in SUPPORTED
        if phrase not in _read(path)
    ]
    assert not problems, "missing corrected claims:\n" + "\n".join(problems)


def test_the_documented_startup_indent_matches_the_runtime_print() -> None:
    """The guide describes the indent the serving process actually prints."""
    runtime = _read(RUNTIME)
    doc = _read(DOC)
    assert 'println!("  {line}")' in runtime
    assert "same two-space indent" in doc


def test_the_record_keeps_its_closed_disposition_and_links_no_open_plan() -> None:
    """The record stays closed and names no still-open corrective plan."""
    record = _read(RECORD)
    assert record.count("Status: closed") == 1
    assert "010-m009-evidence-claims-and-record-corrections" not in record


def test_the_runner_records_the_window_and_the_counter_source() -> None:
    """The runner stamps the window it used and says whose counter it records."""
    runner = _read(RUNNER)
    assert '"stabilization_seconds": stabilization_seconds' in runner
    assert '"stabilization_seconds": args.stabilization_seconds' in runner
    assert "not a server-side connection count" in runner
    assert "--stabilization-seconds" in runner
