"""Guard M069's model-info CLI documentation truthfulness.

The documented `eggpool modelinfo` commands must match the implemented parser
and service semantics: fact and benchmark commands use flags, not positional
triples; `hide-benchmarks` is per model and hides every benchmark source while
retaining the rows; and the CLI reference does not claim verification against
an old release or promise an external refresh source.
"""

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

CLI_REFERENCE = ROOT / "docs" / "cli-reference.md"
DEPLOYMENT = ROOT / "docs" / "deployment.md"
DEEP_DIVE = ROOT / "architecture" / "deep-dive-model-info.md"
CLI = ROOT / "rust" / "src" / "cli.rs"
OPERATOR = ROOT / "rust" / "src" / "operations" / "operator.rs"
FACTS = ROOT / "rust" / "src" / "operations" / "model_info_facts.rs"
MATRIX = ROOT / "tests" / "fixtures" / "cli" / "contract-matrix.json"

STATUSES = ("fresh", "partial", "sparse_new", "stale", "conflicting", "unmatched")
OLD_POSITIONAL = (
    re.compile(r"modelinfo\s+fact\s+set\s+<[^>]+>\s+<[^>]+>\s+<[^>]+>", re.I),
    re.compile(r"modelinfo\s+benchmark\s+set\s+<[^>]+>\s+<[^>]+>\s+<[^>]+>", re.I),
)


def _normalized(text: str) -> str:
    return " ".join(text.split())


def _deployment_model_information_region() -> str:
    text = DEPLOYMENT.read_text(encoding="utf-8")
    start = text.find("## Model information")
    assert start >= 0, "docs/deployment.md must keep the Model information section"
    end = text.find("\n## ", start + len("## Model information"))
    return text[start:] if end < 0 else text[start:end]


def test_the_cli_reference_does_not_pin_an_old_release_verification() -> None:
    """The stale 0.8.3 verification note is replaced by a parser/help pointer."""
    text = CLI_REFERENCE.read_text(encoding="utf-8")
    assert "0.8.3" not in text, (
        "docs/cli-reference.md still claims verification against an old release"
    )
    assert "rust/src/cli.rs" in text, (
        "docs/cli-reference.md must point at the in-repo parser"
    )
    assert "--help" in text, (
        "docs/cli-reference.md must point at the installed help output"
    )


def test_the_cli_reference_lists_every_modelinfo_command_form() -> None:
    """Every modelinfo command is documented with its real flags."""
    text = CLI_REFERENCE.read_text(encoding="utf-8")
    required = (
        "`eggpool modelinfo aliases <MODEL_ID> [--source <SOURCE>]`",
        "`eggpool modelinfo list [--status <STATUS>]`",
        "`eggpool modelinfo refresh [--provider-catalog-only]`",
        "`eggpool modelinfo repair [--limit <N>]`",
        "`eggpool modelinfo show <MODEL_ID>`",
        "`eggpool modelinfo fact set <MODEL_ID> [--family <FAMILY>] "
        "[--license <LICENSE>] [--display-name <DISPLAY_NAME>] "
        "[--operator-note <OPERATOR_NOTE>] [--json]`",
        "`eggpool modelinfo benchmark set <MODEL_ID> --name <NAME> --score <SCORE> "
        "--source <SOURCE> --observed-at <OBSERVED_AT> [--json]`",
        "`eggpool modelinfo benchmark clear <MODEL_ID> [--name <NAME> --source "
        "<SOURCE>] [--json]`",
        "`eggpool modelinfo hide-benchmarks <MODEL_ID> --hidden <true\\|false> "
        "[--json]`",
    )
    for command in required:
        assert command in text, f"docs/cli-reference.md must document {command}"


def test_old_positional_forms_and_per_source_hide_are_absent() -> None:
    """The obsolete positional triples and hide-by-source form are gone."""
    for path, text in (
        ("docs/cli-reference.md", CLI_REFERENCE.read_text(encoding="utf-8")),
        (
            "docs/deployment.md Model information",
            _deployment_model_information_region(),
        ),
        (
            "architecture/deep-dive-model-info.md",
            DEEP_DIVE.read_text(encoding="utf-8"),
        ),
    ):
        normalized = _normalized(text)
        for pattern in OLD_POSITIONAL:
            assert not pattern.search(normalized), (
                f"{path} still documents an old positional command: {pattern.pattern}"
            )
        assert "hide-benchmarks <source>" not in normalized.lower(), (
            f"{path} still documents hide-benchmarks by source"
        )
        assert "hide-benchmarks <SOURCE>" not in normalized, (
            f"{path} still documents hide-benchmarks by source"
        )

    reference = CLI_REFERENCE.read_text(encoding="utf-8")
    for line in reference.splitlines():
        if "eggpool modelinfo hide-benchmarks" in line:
            assert "--hidden" in line, (
                "every documented hide-benchmarks command requires --hidden"
            )
    region = _deployment_model_information_region()
    for line in region.splitlines():
        if "eggpool modelinfo hide-benchmarks" in line:
            assert "--hidden" in line, (
                "every deployment hide-benchmarks example requires --hidden"
            )


def test_the_docs_state_the_all_source_hide_and_republish_semantics() -> None:
    """Hide covers every benchmark source for one model and keeps the rows."""
    reference = _normalized(CLI_REFERENCE.read_text(encoding="utf-8"))
    deployment = _normalized(_deployment_model_information_region())
    deep_dive = _normalized(DEEP_DIVE.read_text(encoding="utf-8"))

    for label, text in (
        ("docs/cli-reference.md", reference),
        ("docs/deployment.md", deployment),
        ("architecture/deep-dive-model-info.md", deep_dive),
    ):
        for phrase in (
            "every benchmark source for one model",
            "--hidden false",
            "audited",
        ):
            assert phrase in text, f"{label} must state {phrase!r}"

    for label, text in (
        ("docs/cli-reference.md", reference),
        ("docs/deployment.md", deployment),
    ):
        assert "stored rows are kept" in text, (
            f"{label} must state that hidden benchmark rows stay stored"
        )
        assert "every benchmark source" in text
    assert "keep the stored rows" in deep_dive

    for stale in (
        "Hiding a benchmark source removes that source's rows",
        "Hide one benchmark source",
        "per-source hide",
        "removes that source's rows",
    ):
        for label, text in (
            ("docs/cli-reference.md", reference),
            ("docs/deployment.md", deployment),
            ("architecture/deep-dive-model-info.md", deep_dive),
        ):
            assert stale not in text, f"{label} still carries the stale claim {stale!r}"


def test_the_docs_state_fact_benchmark_and_audit_semantics() -> None:
    """Fact/benchmark rules, the 32-row bound, and auditing are documented."""
    reference = _normalized(CLI_REFERENCE.read_text(encoding="utf-8"))
    deployment = _normalized(_deployment_model_information_region())
    deep_dive = _normalized(DEEP_DIVE.read_text(encoding="utf-8"))

    for label, text in (
        ("docs/cli-reference.md", reference),
        ("docs/deployment.md", deployment),
        ("architecture/deep-dive-model-info.md", deep_dive),
    ):
        for phrase in (
            "at least one field",
            "existing catalog model",
            "unchanged",
            "blank",
            "InvalidBenchmarkSelector",
            "--name",
            "--score",
            "--source",
            "--observed-at",
            "audited",
            "32",
        ):
            assert phrase in text, f"{label} must state {phrase!r}"

    facts = FACTS.read_text(encoding="utf-8")
    match = re.search(r"pub const MAX_BENCHMARKS_PER_MODEL: usize = (\d+);", facts)
    assert match is not None, "the benchmark-row bound must be crate-owned"
    limit = match.group(1)
    for label, text in (
        ("docs/cli-reference.md", reference),
        ("docs/deployment.md", deployment),
        ("architecture/deep-dive-model-info.md", deep_dive),
    ):
        assert limit in text, f"{label} must state the {limit}-row bound"


def test_the_status_list_matches_the_cli_validator() -> None:
    """The documented status vocabulary is the validator's own vocabulary."""
    operator = OPERATOR.read_text(encoding="utf-8")
    match = re.search(
        r"pub const VALID_MODEL_INFO_STATUSES: \[&str; \d+\] = \[(.*?)\];",
        operator,
        re.S,
    )
    assert match is not None, "the status vocabulary must be crate-owned"
    statuses = tuple(re.findall(r'"([^"]+)"', match.group(1)))
    assert statuses == STATUSES, (
        f"the model-info status vocabulary changed: {statuses!r}"
    )
    reference = _normalized(CLI_REFERENCE.read_text(encoding="utf-8"))
    deep_dive = _normalized(DEEP_DIVE.read_text(encoding="utf-8"))
    for status in statuses:
        assert status in reference, f"docs/cli-reference.md must list status {status}"
        assert status in deep_dive, (
            f"architecture/deep-dive-model-info.md must list status {status}"
        )


def test_the_docs_do_not_promise_an_external_refresh() -> None:
    """Only local provider-catalog materialization is described."""
    reference = _normalized(CLI_REFERENCE.read_text(encoding="utf-8"))
    deployment = _normalized(_deployment_model_information_region())
    deep_dive = _normalized(DEEP_DIVE.read_text(encoding="utf-8"))

    for stale in (
        "Trigger model-info source refresh",
        "external model-info source refresh",
        "model-info enrichment pass",
        "bounded external pass",
        "external fetch engine",
    ):
        for label, text in (
            ("docs/cli-reference.md", reference),
            ("docs/deployment.md", deployment),
            ("architecture/deep-dive-model-info.md", deep_dive),
        ):
            assert stale not in text, f"{label} still claims {stale!r}"

    for label, text in (
        ("docs/cli-reference.md", reference),
        ("docs/deployment.md", deployment),
        ("architecture/deep-dive-model-info.md", deep_dive),
    ):
        assert "provider catalog" in text, (
            f"{label} must name the local provider catalog as the producer"
        )
    assert "no external fetcher" in reference
    assert "no external model-info fetcher" in deployment
    assert "no external fetcher" in deep_dive


def test_the_deep_dive_lists_the_complete_operator_paths() -> None:
    """The architecture note no longer narrows the CLI to the read subset."""
    text = _normalized(DEEP_DIVE.read_text(encoding="utf-8"))
    for phrase in (
        "console facts form",
        "eggpool modelinfo aliases",
        "eggpool modelinfo list",
        "eggpool modelinfo show",
        "eggpool modelinfo refresh",
        "eggpool modelinfo repair",
        "eggpool modelinfo fact set",
        "eggpool modelinfo benchmark set",
        "eggpool modelinfo benchmark clear",
        "eggpool modelinfo hide-benchmarks",
        "neither is the sole mutation path",
    ):
        assert phrase in text, f"deep-dive-model-info.md must state {phrase!r}"
    assert "is the only mutation path" not in text


def test_the_cli_help_source_states_the_implemented_semantics() -> None:
    """The clap help comments carry the truthful semantics."""
    source = CLI.read_text(encoding="utf-8")
    for phrase in (
        "At least one field is required",
        "model must already exist in the catalog",
        "omitted",
        "blank value is refused",
        "requires --name, --score, --source, and --observed-at",
        "At most 32 benchmark rows",
        "pair --name with --source",
        "omit both",
        "only one of --name or --source",
        "Requires --hidden <true|false>",
        "every benchmark source",
        "stored rows are kept",
        "skip canonical and alias work",
        "counts are zero",
    ):
        assert phrase in source, f"rust/src/cli.rs help must state {phrase!r}"


def test_the_frozen_cli_matrix_keeps_its_original_modelinfo_rows() -> None:
    """M069 corrects documentation only and does not enlarge the frozen matrix."""
    matrix = json.loads(MATRIX.read_text(encoding="utf-8"))
    modelinfo = {
        row["path"]: sorted(row["options"])
        for row in matrix["commands"]
        if row["path"].startswith("modelinfo")
    }
    assert modelinfo == {
        "modelinfo": [],
        "modelinfo aliases": ["--source"],
        "modelinfo list": ["--status"],
        "modelinfo refresh": ["--provider-catalog-only"],
        "modelinfo repair": ["--limit"],
        "modelinfo show": [],
    }
