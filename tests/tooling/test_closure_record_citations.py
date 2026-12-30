"""Guard closure records against unverifiable citations and template drift.

Closure records are the completion gate for a milestone. A citation that points
outside the repository, at a missing file, or beyond its line count cannot be
reproduced by the next reviewer; malformed sections or vocabulary likewise
make the evidence ambiguous. Keep these checks here so every new closure record
uses repository-resolvable evidence and the documented template vocabulary.

`CLOSURE_RECORDS` names the records this guard covers, so a later corrective
record is held to the same rules as the records it corrects. Two closure-claim
rules apply to every closure record in the tree: a `closed` record may not
carry a high or critical finding that is still unresolved, and it may not name
a corrective plan that is still open. Both rules exist because a record that
claims more than its evidence supports, or that stays closed while work is
outstanding, misdirects the next reader.
"""

from __future__ import annotations

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
CLOSURE_RECORDS = tuple(
    ROOT / "plans/closure/public-deployment" / f"{number:03}-status.md"
    for number in range(35, 60)
) + (
    ROOT / "plans/closure/routing-selection" / "010-status.md",
    ROOT / "plans/closure/request-admission-wire" / "011-status.md",
    ROOT / "plans/closure/coordinator-lifecycle" / "001-status.md",
    ROOT / "plans/closure/request-admission-wire" / "012-status.md",
    ROOT / "plans/closure/public-production" / "013-status.md",
    ROOT / "plans/closure/public-production" / "014-status.md",
    ROOT / "plans/closure/public-production" / "015-status.md",
    ROOT / "plans/closure/public-production" / "016-status.md",
    ROOT / "plans/closure/public-production" / "009-status.md",
    ROOT / "plans/closure/public-production" / "018-status.md",
    ROOT / "plans/closure/public-production" / "019-status.md",
    ROOT / "plans/closure/public-production" / "020-status.md",
    ROOT / "plans/closure/public-production" / "021-status.md",
    ROOT / "plans/closure/public-production" / "022-status.md",
    ROOT / "plans/closure/public-production" / "023-status.md",
    ROOT / "plans/closure/public-production" / "024-status.md",
    ROOT / "plans/closure/public-production" / "025-status.md",
    ROOT / "plans/closure/public-production" / "026-status.md",
    ROOT / "plans/closure/public-production" / "027-status.md",
    ROOT / "plans/closure/public-production" / "028-status.md",
    ROOT / "plans/closure/public-production" / "029-status.md",
    ROOT / "plans/closure/public-production" / "030-status.md",
    ROOT / "plans/closure/public-production" / "031-status.md",
    ROOT / "plans/closure/public-production" / "032-status.md",
    ROOT / "plans/closure/public-production" / "033-status.md",
    ROOT / "plans/closure/public-production" / "034-status.md",
    ROOT / "plans/closure/public-production" / "035-status.md",
    ROOT / "plans/closure/public-production" / "036-status.md",
    ROOT / "plans/closure/public-production" / "037-status.md",
    ROOT / "plans/closure/dashboard" / "015-status.md",
    ROOT / "plans/closure/operations-cli" / "004-status.md",
    ROOT / "plans/closure/planning-governance" / "003-status.md",
    ROOT / "plans/closure/deployment-capacity" / "008-status.md",
)

RESULT_VALUES = {"pass", "fail", "partial", "not run"}
SEVERITY_VALUES = {"critical", "high", "medium", "low"}
SOURCE_EXTENSIONS = (
    "css",
    "html",
    "ini",
    "js",
    "json",
    "jsonc",
    "lock",
    "md",
    "mdx",
    "py",
    "rst",
    "rs",
    "sh",
    "sql",
    "toml",
    "ts",
    "tsx",
    "txt",
    "xml",
    "yaml",
    "yml",
)
_EXTENSION_PATTERN = "|".join(re.escape(extension) for extension in SOURCE_EXTENSIONS)
CITATION_RE = re.compile(
    rf"(?P<path>https?://[^\s<>\"']*?\.(?:{_EXTENSION_PATTERN})"
    rf"|(?:~?/)?(?:[A-Za-z0-9_.~-]+/)*[A-Za-z0-9_.~-]+\.(?:{_EXTENSION_PATTERN}))"
    r":(?P<start>\d+)(?:-(?P<end>\d+))?(?![A-Za-z0-9_])",
    re.IGNORECASE,
)
FORBIDDEN_EXTERNAL_PATH_RE = re.compile(
    rf"(?P<path>(?<![\w/:])/(?:[A-Za-z0-9_.~-]+/)*[A-Za-z0-9_.~-]+\.(?:{_EXTENSION_PATTERN})"
    rf"|(?<![\w.-])~/(?:[A-Za-z0-9_.~-]+/)*[A-Za-z0-9_.~-]+\.(?:{_EXTENSION_PATTERN})"
    rf"|(?<![\w./-])(?:\./)?artifacts/(?:[A-Za-z0-9_.~-]+/)*[A-Za-z0-9_.~-]+\.(?:{_EXTENSION_PATTERN}))",
    re.IGNORECASE,
)
STATUS_RE = re.compile(r"^Status:.*$", re.MULTILINE)
SECTION_RE = re.compile(r"^##[ \t]+(\d+)\.(?:[ \t]+.*)?$", re.MULTILINE)
CLASS_RE = re.compile(r"^[ \t]*Class:", re.MULTILINE)


def _citations(text: str) -> list[tuple[str, int, int]]:
    """Return source-path citations as (path, first line, last line)."""
    citations: list[tuple[str, int, int]] = []
    for match in CITATION_RE.finditer(text):
        start = int(match.group("start"))
        end = int(match.group("end") or start)
        citations.append((match.group("path"), start, end))
    return citations


def _outside_reason(path: str, root: Path) -> str | None:
    """Explain why a citation path is not a repository-relative path."""
    if path.lower().startswith(("http://", "https://")):
        return "URL file citations are not repository evidence"
    if path.startswith("~/"):
        return "home-relative paths are outside the repository"

    candidate_path = Path(path)
    if candidate_path.is_absolute():
        return "absolute paths are not repository evidence"
    if candidate_path.parts and candidate_path.parts[0] == "artifacts":
        return "artifacts paths are outside the tracked repository evidence"

    resolved_root = root.resolve()
    resolved_path = (resolved_root / candidate_path).resolve()
    try:
        resolved_path.relative_to(resolved_root)
    except ValueError:
        return "path resolves outside the repository"
    return None


# These exact citations are in append-only records written against the old
# persistence layout. The repository module has since been split and removed;
# the three remaining stale line references name code moved out of its former
# owner. Keep this list exact so a new citation or a changed range still has to
# resolve in the current checkout.
HISTORICAL_RELOCATED_CITATIONS: frozenset[tuple[str, str, int, int]] = frozenset(
    {
        (
            "plans/closure/public-deployment/035-status.md",
            "rust/src/db/repositories.rs",
            3288,
            3292,
        ),
        (
            "plans/closure/public-deployment/035-status.md",
            "rust/src/db/repositories.rs",
            3550,
            3565,
        ),
        (
            "plans/closure/public-deployment/036-status.md",
            "rust/src/db/repositories.rs",
            2742,
            2748,
        ),
        (
            "plans/closure/public-deployment/036-status.md",
            "rust/src/db/repositories.rs",
            3540,
            3545,
        ),
        (
            "plans/closure/public-deployment/036-status.md",
            "rust/src/db/repositories.rs",
            2749,
            2760,
        ),
        (
            "plans/closure/public-deployment/036-status.md",
            "rust/src/db/repositories.rs",
            3544,
            3544,
        ),
        (
            "plans/closure/public-deployment/036-status.md",
            "rust/src/db/repositories.rs",
            2749,
            2749,
        ),
        (
            "plans/closure/public-deployment/037-status.md",
            "rust/src/db/repositories.rs",
            2711,
            2735,
        ),
        (
            "plans/closure/public-deployment/043-status.md",
            "rust/src/db/repositories.rs",
            2766,
            2784,
        ),
        (
            "plans/closure/public-deployment/047-status.md",
            "rust/src/public_offering.rs",
            302,
            302,
        ),
        (
            "plans/closure/public-deployment/051-status.md",
            "rust/src/operations/model_info_facts.rs",
            519,
            519,
        ),
        (
            "plans/closure/public-deployment/056-status.md",
            "rust/src/public_site_content.rs",
            1378,
            1378,
        ),
        (
            "plans/closure/request-admission-wire/011-status.md",
            "rust/src/db/repositories.rs",
            1015,
            1036,
        ),
        (
            "plans/closure/request-admission-wire/011-status.md",
            "rust/src/db/repositories.rs",
            1019,
            1022,
        ),
        (
            "plans/closure/request-admission-wire/011-status.md",
            "rust/src/db/repositories.rs",
            1085,
            1085,
        ),
        (
            "plans/closure/request-admission-wire/011-status.md",
            "rust/src/db/repositories.rs",
            1154,
            1154,
        ),
        (
            "plans/closure/dashboard/015-status.md",
            "rust/src/db/repositories.rs",
            831,
            837,
        ),
        (
            "plans/closure/dashboard/015-status.md",
            "rust/src/db/repositories.rs",
            1092,
            1092,
        ),
        (
            "plans/closure/dashboard/015-status.md",
            "rust/src/db/repositories.rs",
            1041,
            1041,
        ),
        (
            "plans/closure/dashboard/015-status.md",
            "rust/src/db/repositories.rs",
            3156,
            3162,
        ),
        (
            "plans/closure/dashboard/015-status.md",
            "rust/src/db/repositories.rs",
            1100,
            1100,
        ),
        (
            "plans/closure/dashboard/015-status.md",
            "rust/src/db/repositories.rs",
            1133,
            1133,
        ),
    }
)


def citation_resolution_problems(
    text: str, root: Path = ROOT, record: str | None = None
) -> list[str]:
    """Report citations that do not resolve, except exact frozen source relocations."""
    problems: list[str] = []
    for path, start, end in _citations(text):
        citation = f"{path}:{start}" if start == end else f"{path}:{start}-{end}"
        outside_reason = _outside_reason(path, root)
        if outside_reason:
            problems.append(f"{citation}: {outside_reason}")
            continue
        if (record, path, start, end) in HISTORICAL_RELOCATED_CITATIONS:
            continue

        resolved_path = (root.resolve() / path).resolve()
        if not resolved_path.is_file():
            problems.append(f"{citation}: cited file does not exist in the repository")
            continue
        try:
            line_count = len(resolved_path.read_text(encoding="utf-8").splitlines())
        except (OSError, UnicodeError) as error:
            problems.append(f"{citation}: cited file cannot be read ({error})")
            continue
        if start < 1 or end < start or end > line_count:
            problems.append(
                f"{citation}: line range is outside the file's 1-{line_count} lines"
            )
    return problems


def outside_repository_citation_problems(text: str, root: Path = ROOT) -> list[str]:
    """Report source-path citations that leave the repository boundary."""
    problems: list[str] = []
    cited_paths: set[str] = set()
    for path, start, end in _citations(text):
        cited_paths.add(path)
        reason = _outside_reason(path, root)
        if reason:
            citation = f"{path}:{start}" if start == end else f"{path}:{start}-{end}"
            problems.append(f"{citation}: {reason}")

    for match in FORBIDDEN_EXTERNAL_PATH_RE.finditer(text):
        path = match.group("path")
        if path in cited_paths:
            continue
        reason = _outside_reason(path, root)
        if reason:
            problems.append(f"{path}: {reason}")
    return problems


def record_shape_problems(text: str) -> list[str]:
    """Check the status declaration and the ordered twelve-section structure."""
    problems: list[str] = []
    statuses = STATUS_RE.findall(text)
    if len(statuses) != 1:
        problems.append(f"expected exactly one Status: line, found {len(statuses)}")

    sections = [int(number) for number in SECTION_RE.findall(text)]
    expected_sections = list(range(1, 13))
    if sections != expected_sections:
        problems.append(
            f"expected numbered sections 1 through 12 in order, found {sections}"
        )
    if CLASS_RE.search(text):
        problems.append("Class: lines are not part of the closure-record template")
    return problems


def _section_body(text: str, number: int) -> str | None:
    """Return one numbered section's body, stopping at the next level-two heading."""
    heading = re.compile(rf"^##[ \t]+{number}\.(?:[ \t]+.*)?$", re.MULTILINE)
    match = heading.search(text)
    if not match:
        return None
    following_heading = re.search(r"^##[ \t]+", text[match.end() :], re.MULTILINE)
    end = match.end() + following_heading.start() if following_heading else len(text)
    return text[match.end() : end]


def _pipe_tables(section: str) -> list[list[list[str]]]:
    """Split a section into contiguous Markdown pipe tables and their cells."""
    tables: list[list[list[str]]] = []
    current: list[list[str]] = []
    for line in [*section.splitlines(), ""]:
        if line.lstrip().startswith("|"):
            current.append(
                [cell.strip() for cell in line.strip().strip("|").split("|")]
            )
        elif current:
            tables.append(current)
            current = []
    return tables


def _is_separator_row(cells: list[str]) -> bool:
    return bool(cells) and all(
        re.fullmatch(r":?-{3,}:?", cell.replace(" ", "")) for cell in cells
    )


def _vocabulary_problems(
    text: str, section_number: int, column_name: str, allowed_values: set[str]
) -> list[str]:
    """Check every data cell under a named column in a numbered section."""
    section = _section_body(text, section_number)
    if section is None:
        return [f"section {section_number} is missing"]

    problems: list[str] = []
    matching_tables: list[tuple[list[list[str]], int]] = []
    expected_column = column_name.casefold()
    for table in _pipe_tables(section):
        for row in table:
            headers = [cell.strip().strip(chr(96)).casefold() for cell in row]
            if expected_column in headers:
                matching_tables.append((table, headers.index(expected_column)))
                break
    if not matching_tables:
        return [f"section {section_number} has no {column_name} table column"]

    checked_cells = 0
    for table, column_index in matching_tables:
        for row in table[1:]:
            if _is_separator_row(row) or not any(cell.strip() for cell in row):
                continue
            checked_cells += 1
            if column_index >= len(row):
                problems.append(
                    f"section {section_number} {column_name} cell is missing from a row"
                )
                continue
            value = row[column_index].strip().strip(chr(96)).casefold()
            if value not in allowed_values:
                problems.append(
                    f"section {section_number} {column_name} cell {value!r} is outside "
                    f"the vocabulary {sorted(allowed_values)}"
                )
    if not checked_cells:
        problems.append(f"section {section_number} has no {column_name} data cells")
    return problems


def section_two_result_problems(text: str) -> list[str]:
    """Check section 2 result cells against the documented four-value vocabulary."""
    return _vocabulary_problems(text, 2, "Result", RESULT_VALUES)


def section_ten_severity_problems(text: str) -> list[str]:
    """Check section 10 severity cells against the documented four-value vocabulary."""
    return _vocabulary_problems(text, 10, "Severity", SEVERITY_VALUES)


# A citation that resolves can still name the wrong line. Each entry pins,
# for one cited `path:line`, the symbol the record says the line contains.
# The table stays explicit rather than generic: a rule that asked every row
# for a backticked identifier would read a neighbouring symbol and accept a
# different test that happens to sit near the cited line.
ANCHORS: tuple[tuple[str, str, int, str], ...] = (
    (
        "plans/closure/deployment-capacity/008-status.md",
        "rust/src/deployment.rs",
        1459,
        "fn declared_public_scenario_uses_the_effective_global_rate_and_one_second",
    ),
    (
        "plans/closure/deployment-capacity/008-status.md",
        "rust/src/deployment.rs",
        1481,
        "fn local_and_inherited_postures_do_not_get_a_scenario",
    ),
)


def citation_anchor_problems(
    text: str, record: str, path: str, line: int, symbol: str, root: Path = ROOT
) -> list[str]:
    """Report a citation that does not name the symbol the record attributes."""
    problems: list[str] = []
    cited_lines = {start for cited, start, _end in _citations(text) if cited == path}
    if line not in cited_lines:
        problems.append(f"{record}: the record does not cite {path}:{line}")
    resolved = (root / path).resolve()
    if not resolved.is_file():
        problems.append(f"{path}:{line}: cited file does not exist in the repository")
        return problems
    lines = resolved.read_text(encoding="utf-8").splitlines()
    if not 1 <= line <= len(lines):
        problems.append(
            f"{path}:{line}: line is outside the file's 1-{len(lines)} lines"
        )
        return problems
    if symbol not in lines[line - 1]:
        problems.append(f"{path}:{line}: the line does not contain {symbol}")
    return problems


def _anchor_problems() -> list[str]:
    """Read every anchored record once and check each pinned citation."""
    problems: list[str] = []
    texts: dict[str, str] = {}
    for record, path, line, symbol in ANCHORS:
        if record not in texts:
            texts[record] = (ROOT / record).read_text(encoding="utf-8")
        problems.extend(
            citation_anchor_problems(texts[record], record, path, line, symbol)
        )
    return problems


def _closure_record_texts() -> list[tuple[str, str]]:
    """Read the assigned closure records with repository-relative labels."""
    records: list[tuple[str, str]] = []
    for path in CLOSURE_RECORDS:
        if not path.is_file():
            raise AssertionError(f"missing closure record: {path.relative_to(ROOT)}")
        records.append(
            (path.relative_to(ROOT).as_posix(), path.read_text(encoding="utf-8"))
        )
    return records


def test_all_closure_record_citations_resolve_inside_repository() -> None:
    """Every cited source file and the cited line range must exist in this checkout."""
    problems = [
        f"{record}: {problem}"
        for record, text in _closure_record_texts()
        for problem in citation_resolution_problems(text, record=record)
    ]
    assert not problems, "unresolved closure-record citations:\n" + "\n".join(problems)


def test_historical_citation_exemptions_are_exact() -> None:
    """Only the recorded pre-split source citations are exempted."""
    record = "plans/closure/public-deployment/035-status.md"
    assert not citation_resolution_problems(
        "Evidence rust/src/db/repositories.rs:3288-3292", record=record
    )
    assert citation_resolution_problems(
        "Evidence rust/src/db/repositories.rs:3288-3293", record=record
    )
    assert citation_resolution_problems(
        "Evidence rust/src/db/repositories.rs:3288-3292"
    )


def test_closure_record_citations_never_leave_repository() -> None:
    """No closure-record citation may point to an absolute, external, or
    artifact path."""
    problems = [
        f"{record}: {problem}"
        for record, text in _closure_record_texts()
        for problem in outside_repository_citation_problems(text)
    ]
    assert not problems, "outside-repository closure-record citations:\n" + "\n".join(
        problems
    )


def test_closure_records_keep_the_template_shape() -> None:
    """Each record has one status, ordered sections 1-12, and no Class declaration."""
    problems = [
        f"{record}: {problem}"
        for record, text in _closure_record_texts()
        for problem in record_shape_problems(text)
    ]
    assert not problems, "closure-record shape violations:\n" + "\n".join(problems)


def test_closure_records_use_the_template_vocabularies() -> None:
    """Result and severity cells use only their respective documented values."""
    problems = [
        f"{record}: {problem}"
        for record, text in _closure_record_texts()
        for problem in (
            *section_two_result_problems(text),
            *section_ten_severity_problems(text),
        )
    ]
    assert not problems, "closure-record vocabulary violations:\n" + "\n".join(problems)


def test_anchored_citations_name_the_symbol_they_attribute() -> None:
    """A cited line contains the symbol the record says it names."""
    problems = _anchor_problems()
    assert not problems, "unanchored closure-record citations:\n" + "\n".join(problems)


def test_a_resolvable_but_wrong_cited_line_is_rejected() -> None:
    """A citation that exists yet names another line fails the anchor check."""
    record = "plans/closure/deployment-capacity/008-status.md"
    problems = citation_anchor_problems(
        "Evidence: `rust/src/deployment.rs:1066`.\n",
        record,
        "rust/src/deployment.rs",
        1066,
        "fn declared_public_scenario_uses_the_effective_global_rate_and_one_second",
    )
    assert problems, "a resolvable line that names another test was accepted"


def test_non_line_references_are_not_citations() -> None:
    """Links, milestone/date tokens, and double-colon items are not citations."""
    sample = (
        "[template](plans/closure/README.md#rules) M043 2026-12-09 "
        "rust/src/config.rs::PublicStatsConfig::author_for_model"
    )
    assert _citations(sample) == []


def test_unresolvable_citations_are_rejected() -> None:
    """Missing files and a citation range beyond the cited file both fail."""
    own_path = Path(__file__).resolve().relative_to(ROOT).as_posix()
    own_line_count = len(Path(__file__).read_text(encoding="utf-8").splitlines())
    sample = (
        "missing citation: rust/src/__closure_citation_sample_missing__.rs:1; "
        f"bad range: {own_path}:1-{own_line_count + 1}; "
        f"bad line: {own_path}:{own_line_count + 1}"
    )
    problems = citation_resolution_problems(sample)
    assert problems, "unresolvable citations were accepted"


def test_absolute_citations_are_rejected() -> None:
    """The reported temporary evidence path is not repository evidence."""
    problems = outside_repository_citation_problems(
        "Evidence: /tmp/m043-closure-evidence.md"
    )
    assert problems, "an absolute citation was accepted"


def test_artifact_citations_are_rejected() -> None:
    """Untracked visual artifacts cannot be used as closure evidence."""
    problems = outside_repository_citation_problems(
        "Evidence: artifacts/m035-visual/pages/site-stats.html"
    )
    assert problems, "an artifacts citation was accepted"


def test_url_file_citations_are_rejected() -> None:
    """A URL with file-and-line citation syntax is not repository evidence."""
    problems = outside_repository_citation_problems(
        "Evidence: https://example.invalid/evidence.md:3"
    )
    assert problems, "a URL file citation was accepted"


def test_home_relative_citations_are_rejected() -> None:
    """A home-relative file citation is outside the repository boundary."""
    problems = outside_repository_citation_problems("Evidence: ~/evidence.md:3")
    assert problems, "a home-relative citation was accepted"


def test_duplicate_status_lines_are_rejected() -> None:
    """Two status declarations make the record's disposition ambiguous."""
    problems = record_shape_problems("Status: closed\nStatus: blocked\n")
    assert problems, "duplicate Status: lines were accepted"


def test_missing_numbered_section_is_rejected() -> None:
    """A closure record missing one required numbered section fails its shape check."""
    sample = "Status: closed\n" + "\n".join(
        f"## {number}. Section" for number in range(1, 13) if number != 7
    )
    problems = record_shape_problems(sample)
    assert problems, "a missing numbered section was accepted"


def test_class_line_is_rejected() -> None:
    """Class is not a field in the closure-record template."""
    sample = "Status: closed\nClass: audit\n" + "\n".join(
        f"## {number}. Section" for number in range(1, 13)
    )
    problems = record_shape_problems(sample)
    assert problems, "a Class: line was accepted"


def test_invalid_section_two_result_is_rejected() -> None:
    """Section 2 rejects result values not listed in the closure template."""
    sample = (
        "## 2. Requirement-to-evidence matrix\n"
        "| Requirement | Evidence | Result | Notes |\n"
        "| --- | --- | --- | --- |\n"
        "| Example | example.rs:1 | verified | Example |\n"
        "## 3. Production implementation evidence\n"
    )
    problems = section_two_result_problems(sample)
    assert problems, "an out-of-vocabulary section 2 result was accepted"


def test_invalid_section_ten_severity_is_rejected() -> None:
    """Section 10 rejects severity values not listed in the closure template."""
    sample = (
        "## 10. Unresolved findings\n"
        "| Severity | Finding | Impact | Required action |\n"
        "| --- | --- | --- | --- |\n"
        "| urgent | Example | Example | Example |\n"
        "## 11. Roadmap disposition\n"
    )
    problems = section_ten_severity_problems(sample)
    assert problems, "an out-of-vocabulary section 10 severity was accepted"


OPEN_PLAN_STATUSES = ("ready", "active", "blocked", "closing")
RESOLVED_ACTION_RE = re.compile(r"^resolved\b", re.IGNORECASE)
PLAN_LINK_RE = re.compile(
    r"plans/implementation/(?P<subsystem>[A-Za-z0-9\-]+)/(?P<number>\d{3})-[A-Za-z0-9\-]+\.md"
)


def _records() -> list[tuple[str, str, int, str, str]]:
    """Return (relative path, subsystem, number, disposition, text) per record."""
    records: list[tuple[str, str, int, str, str]] = []
    for path in sorted((ROOT / "plans/closure").glob("*/*-status.md")):
        text = path.read_text(encoding="utf-8")
        statuses = STATUS_RE.findall(text)
        disposition = statuses[0].split(":", 1)[1].strip() if statuses else ""
        number = re.match(r"(\d{3})", path.name)
        if number is None:
            continue
        records.append(
            (
                path.relative_to(ROOT).as_posix(),
                path.parent.name,
                int(number.group(1)),
                disposition,
                text,
            )
        )
    return records


def _plan_statuses() -> dict[str, str]:
    """Return the declared status of every implementation plan."""
    statuses: dict[str, str] = {}
    for path in sorted((ROOT / "plans/implementation").glob("*/*.md")):
        if path.name == "README.md":
            continue
        match = re.search(
            r"^Status:\s*([A-Za-z]+)", path.read_text(encoding="utf-8"), re.MULTILINE
        )
        if match is not None:
            statuses[path.relative_to(ROOT).as_posix()] = match.group(1).casefold()
    return statuses


def _finding_rows(text: str) -> list[tuple[str, str]]:
    """Return the severity and required action of every finding row."""
    section = _section_body(text, 10)
    if section is None:
        return []
    rows: list[tuple[str, str]] = []
    for table in _pipe_tables(section):
        for row in table:
            if len(row) < 4 or _is_separator_row(row):
                continue
            if row[0].strip().casefold() == "severity":
                continue
            rows.append((row[0], row[3]))
    return rows


def unresolved_severity_findings(text: str) -> list[str]:
    """Report a high or critical finding whose required action is not closed."""
    problems: list[str] = []
    for severity, action in _finding_rows(text):
        value = severity.strip().strip(chr(96)).casefold()
        if value not in ("high", "critical"):
            continue
        if RESOLVED_ACTION_RE.match(action.strip()):
            continue
        problems.append(f"a {value} finding without a resolved required action")
    return problems


def open_corrective_plans(
    text: str, subsystem: str, number: int, statuses: dict[str, str]
) -> list[str]:
    """Report a corrective plan the record names that is still open."""
    problems: list[str] = []
    for match in PLAN_LINK_RE.finditer(text):
        if (
            match.group("subsystem") == subsystem
            and int(match.group("number")) == number
        ):
            continue
        prefix = (
            f"plans/implementation/{match.group('subsystem')}/{match.group('number')}-"
        )
        for plan, status in sorted(statuses.items()):
            if not plan.startswith(prefix):
                continue
            if status in OPEN_PLAN_STATUSES:
                problems.append(f"{plan} is {status}")
    return problems


def test_a_closed_record_carries_no_unresolved_high_severity_finding() -> None:
    """A closed record may not leave a high or critical finding open."""
    problems = [
        f"{relative}: {problem}"
        for relative, _subsystem, _number, disposition, text in _records()
        if disposition.startswith("closed")
        for problem in unresolved_severity_findings(text)
    ]
    assert not problems, "unresolved high-severity findings:\n" + "\n".join(problems)


def test_a_closed_record_names_no_open_corrective_plan() -> None:
    """A closed record may not name a corrective plan that is still open."""
    statuses = _plan_statuses()
    problems = [
        f"{relative}: {problem}"
        for relative, subsystem, number, disposition, text in _records()
        if disposition.startswith("closed")
        for problem in open_corrective_plans(text, subsystem, number, statuses)
    ]
    assert not problems, "open corrective plans in a closed record:\n" + "\n".join(
        problems
    )


def test_an_unresolved_high_finding_is_rejected() -> None:
    """A closed record with an open high finding fails the closure-claim rule."""
    sample = (
        "Status: closed\n"
        "## 10. Unresolved findings\n"
        "| Severity | Finding | Impact | Required action |\n"
        "| --- | --- | --- | --- |\n"
        "| high | The figure is wrong | The published number misleads | Fix it |\n"
    )
    problems = unresolved_severity_findings(sample)
    assert problems, "an unresolved high finding was accepted"


def test_a_resolved_high_finding_is_accepted() -> None:
    """A high finding whose required action is resolved is not a defect."""
    sample = (
        "Status: closed\n"
        "## 10. Unresolved findings\n"
        "| Severity | Finding | Impact | Required action |\n"
        "| --- | --- | --- | --- |\n"
        "| high | The figure was wrong | It misled | Resolved by the fix |\n"
    )
    assert not unresolved_severity_findings(sample)


def test_a_closed_record_naming_an_open_plan_is_rejected() -> None:
    """A closed record that names a plan still in flight fails the rule."""
    statuses = {"plans/implementation/request-admission-wire/012-plan.md": "ready"}
    sample = (
        "The corrective plan `plans/implementation/request-admission-wire/012-plan.md` "
        "owns the remaining work.\n"
    )
    problems = open_corrective_plans(sample, "routing-selection", 10, statuses)
    assert problems, "an open corrective plan in a closed record was accepted"


def test_a_closed_record_naming_its_own_plan_is_accepted() -> None:
    """The record's own source plan is not a corrective plan."""
    statuses = {"plans/implementation/routing-selection/010-plan.md": "implemented"}
    sample = (
        "The source plan `plans/implementation/routing-selection/010-plan.md` "
        "carries the implementation.\n"
    )
    assert not open_corrective_plans(sample, "routing-selection", 10, statuses)
