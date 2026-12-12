"""Guard closure records against unverifiable citations and template drift.

Closure records are the completion gate for a milestone. A citation that points
outside the repository, at a missing file, or beyond its line count cannot be
reproduced by the next reviewer; malformed sections or vocabulary likewise
make the evidence ambiguous. Keep these checks here so every new closure record
uses repository-resolvable evidence and the documented template vocabulary.

The records covered are the public deployment closure records from milestone 35
through milestone 59, plus the three records written by the M010, M011, and M012
corrective milestones, so a record written by a later corrective milestone is
held to the same rules as the ones it corrects.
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


def citation_resolution_problems(text: str, root: Path = ROOT) -> list[str]:
    """Report citations that do not resolve to an in-repository line range."""
    problems: list[str] = []
    for path, start, end in _citations(text):
        citation = f"{path}:{start}" if start == end else f"{path}:{start}-{end}"
        outside_reason = _outside_reason(path, root)
        if outside_reason:
            problems.append(f"{citation}: {outside_reason}")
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
        for problem in citation_resolution_problems(text)
    ]
    assert not problems, "unresolved closure-record citations:\n" + "\n".join(problems)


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
