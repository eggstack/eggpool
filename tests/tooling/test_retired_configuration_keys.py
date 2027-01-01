"""Guard the retired `database.worker_threads` configuration key.

ADR-0038 accepted Option A: the leaf leaves the configuration surface, the
loader tolerates the key for one release and ignores its value, and the
operator documents stop promising a read-only stats connection the instance
never had. A retired key that quietly returns is the same defect under a new
name, so this guard fails when the key reappears in a template, in an
operator document, in the reload policy, in the qualification tooling, or in
the runtime source, and when the release naming drifts between the ADR, the
milestone plan, and the crate constants.
"""

import json
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).parents[2]

CONFIG = ROOT / "rust" / "src" / "config.rs"
RUNTIME = ROOT / "rust" / "src" / "runtime.rs"
RELOAD_POLICY = ROOT / "rust" / "src" / "config_reload_policy.rs"
QUALIFICATION = ROOT / "scripts" / "qualification_sbc.py"
QUALIFICATION_FIXTURE = (
    ROOT / "tests" / "tooling" / "fixtures" / "qualification" / "sbc-benchmark.toml"
)
ADR = ROOT / "plans" / "adrs" / "ADR-0038-the-storage-read-isolation-promise.md"
PLAN = (
    ROOT
    / "plans"
    / "implementation"
    / "deployment-capacity"
    / "005-storage-read-isolation-promise-removal.md"
)

# The retired leaf, as it appears in a template, a document, or a source file.
RETIRED_LEAF = re.compile(r"\bworker_threads\b")

# The operator surfaces that must not describe the leaf again. The documents
# are scanned whole, so a new passage fails the guard as well.
SCANNED_FILES = (
    ROOT / "README.md",
    ROOT / "rust" / "config.example.toml",
    ROOT / "rust" / "config.sbc.example.toml",
    RELOAD_POLICY,
    QUALIFICATION,
    QUALIFICATION_FIXTURE,
)

# The documents that must point at the console instead of promising a
# separate read-only stats connection.
OPERATOR_DOCUMENTS = (
    ROOT / "docs" / "providers.md",
    ROOT / "docs" / "deployment.md",
    ROOT / "docs" / "raspberry-pi.md",
    ROOT / "docs" / "opencode-stream-stability.md",
)

# The two releases the tolerance names: the release that removes the key, and
# the release in which the key stops being accepted.
TOLERATED_RELEASE = "0.9.0"
LAST_ACCEPTED_RELEASE = "0.9.1"
RELEASE_PATTERN = re.compile(r"\b0\.9\.\d+\b")

# The only ways the retired field may be used: a presence test and a write.
# A read would consume the value, and the value is never consumed.
PERMITTED_USES = (
    re.compile(r"\s*\.is_some\(\)"),
    re.compile(r"\s*=\s*Some\("),
    re.compile(r"\s*=\s*None\b"),
)

# The only lines in the typed configuration that may name the retired leaf.
CONFIG_FIELD_LINES = (
    '#[serde(skip_serializing, rename = "worker_threads")]',
    'pub const RETIRED_WORKER_THREADS_KEY: &str = "database.worker_threads";',
    "pub retired_worker_threads: Option<u8>,",
    "retired_worker_threads: None,",
)


def _normalized(text: str) -> str:
    """Collapse whitespace runs, so a re-wrapped document still matches."""
    return " ".join(text.split())


def _constant(name: str) -> str:
    """The value of one crate constant that owns a retired-key fact."""
    text = CONFIG.read_text(encoding="utf-8")
    match = re.search(rf'pub const {name}: &str =\s*"([^"]+)";', text)
    assert match is not None, f"the crate must own the constant {name}"
    return match.group(1)


def _operator_document_paths() -> list[Path]:
    """Every operator document in the repository."""
    return sorted((ROOT / "docs").rglob("*.md"))


def test_the_retired_leaf_is_absent_from_every_operator_surface() -> None:
    """No template, document, policy, or qualification file names the leaf."""
    offenders: list[str] = []
    for path in (*SCANNED_FILES, *_operator_document_paths()):
        text = path.read_text(encoding="utf-8")
        for number, line in enumerate(text.splitlines(), start=1):
            if RETIRED_LEAF.search(line):
                relative = path.relative_to(ROOT).as_posix()
                offenders.append(f"{relative}:{number}: {line.strip()}")
    assert not offenders, (
        "the retired configuration leaf must not survive anywhere:\n"
        + "\n".join(offenders)
    )


def test_the_operator_documents_point_at_the_console_storage_card() -> None:
    """The storage topology is described where the operator can read it."""
    for path in OPERATOR_DOCUMENTS:
        text = path.read_text(encoding="utf-8")
        assert "Stats DB" in text, (
            f"{path.relative_to(ROOT).as_posix()} must point at the console "
            "storage card instead of describing the retired leaf"
        )


def test_the_typed_configuration_keeps_the_tolerated_leaf_out_of_the_shape() -> None:
    """The tolerated field exists, is ignored, and is not serialized."""
    lines = {
        line.strip()
        for line in CONFIG.read_text(encoding="utf-8").splitlines()
        if "worker_threads" in line
    }
    assert lines == set(CONFIG_FIELD_LINES), (
        "the typed configuration must name the retired leaf only to tolerate "
        f"it, found {sorted(lines)!r}"
    )


def test_the_runtime_never_reads_the_retired_value() -> None:
    """The retired value is only ever tested for presence or written."""
    offenders: list[str] = []
    for path in sorted((ROOT / "rust" / "src").rglob("*.rs")):
        if path == CONFIG:
            continue
        text = path.read_text(encoding="utf-8")
        for match in re.finditer(r"retired_worker_threads", text):
            tail = text[match.end() :]
            if not any(pattern.match(tail) for pattern in PERMITTED_USES):
                relative = path.relative_to(ROOT).as_posix()
                offenders.append(f"{relative}: {tail[:60]!r}")
    assert not offenders, "the retired value must never be read:\n" + "\n".join(
        offenders
    )


def test_the_release_naming_agrees_across_the_adr_the_plan_and_the_constants() -> None:
    """One owner names the release, and the documents agree with it."""
    assert _constant("RETIRED_WORKER_THREADS_KEY") == "database.worker_threads"
    assert (
        _constant("RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE")
        == LAST_ACCEPTED_RELEASE
    )
    for path in (ADR, PLAN):
        body = _normalized(path.read_text(encoding="utf-8"))
        releases = set(RELEASE_PATTERN.findall(body))
        assert releases == {TOLERATED_RELEASE, LAST_ACCEPTED_RELEASE}, (
            f"{path.relative_to(ROOT).as_posix()} must name exactly the two "
            f"tolerance releases, found {sorted(releases)!r}"
        )
        assert f"stops being accepted in {LAST_ACCEPTED_RELEASE}" in body, (
            f"{path.relative_to(ROOT).as_posix()} must name the release in "
            "which the key stops being accepted"
        )


def test_the_check_config_line_reports_the_retired_keys() -> None:
    """The operator rendering keeps its own line."""
    runtime = RUNTIME.read_text(encoding="utf-8")
    assert "Retired keys: {retired_keys}" in runtime, (
        "check-config must keep its retired-key line"
    )


def test_the_reload_policy_carries_no_row_for_the_retired_leaf() -> None:
    """The retired leaf is not a classified configuration path."""
    text = RELOAD_POLICY.read_text(encoding="utf-8")
    assert not RETIRED_LEAF.search(text), (
        "the reload policy must carry no row for the retired leaf"
    )


# M066: the three retired model-info keys.
MODEL_INFO_RETIRED_KEYS = (
    "model_info.refresh_interval_s",
    "model_info.include_in_models_endpoint",
    "model_info.store_raw_observations",
)

MODEL_INFO_TEMPLATES = (
    ROOT / "rust" / "config.example.toml",
    ROOT / "rust" / "config.sbc.example.toml",
    ROOT / "rust" / "config.local.example.toml",
)

COMPATIBILITY_FIXTURE = (
    ROOT / "tests" / "fixtures" / "runtime" / "compatibility-observations.json"
)


def test_the_retired_model_info_keys_are_owned_by_crate_constants() -> None:
    """Each retired model-info key has one crates-owned constant and release."""
    expected = {
        "RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY": "model_info.refresh_interval_s",
        "RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY": (
            "model_info.include_in_models_endpoint"
        ),
        "RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY": (
            "model_info.store_raw_observations"
        ),
    }
    for name, value in expected.items():
        assert _constant(name) == value
        assert _constant(f"{name[:-4]}_LAST_ACCEPTED_RELEASE") == LAST_ACCEPTED_RELEASE


def test_the_model_info_templates_do_not_present_retired_keys_as_active() -> None:
    """No template accepts a retired key as an active [model_info] setting."""
    for path in MODEL_INFO_TEMPLATES:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        model_info = data.get("model_info", {})
        for key in (
            "refresh_interval_s",
            "include_in_models_endpoint",
            "store_raw_observations",
        ):
            assert key not in model_info, (
                f"{path.relative_to(ROOT).as_posix()} presents retired "
                f"model_info.{key} as an active setting"
            )


def test_the_retired_model_info_keys_carry_no_reload_row_or_compatibility_path() -> (
    None
):
    """Reload policy and the compatibility fixture no longer track the keys."""
    policy = RELOAD_POLICY.read_text(encoding="utf-8")
    for key in MODEL_INFO_RETIRED_KEYS:
        assert key not in policy, f"the reload policy still classifies {key}"
    fixture = json.loads(COMPATIBILITY_FIXTURE.read_text(encoding="utf-8"))
    serialized = json.dumps(fixture)
    for key in MODEL_INFO_RETIRED_KEYS:
        assert key not in serialized, f"the compatibility fixture still tracks {key}"


def test_the_retired_model_info_fields_are_only_tolerated() -> None:
    """The typed configuration names the retired keys only to ignore them."""
    lines = {
        line.strip()
        for line in CONFIG.read_text(encoding="utf-8").splitlines()
        if any(
            token in line
            for token in (
                "retired_refresh_interval_s",
                "retired_include_in_models_endpoint",
                "retired_store_raw_observations",
                'rename = "refresh_interval_s"',
                'rename = "include_in_models_endpoint"',
                'rename = "store_raw_observations"',
            )
        )
    }
    expected = {
        '#[serde(skip_serializing, rename = "refresh_interval_s")]',
        "pub retired_refresh_interval_s: Option<u64>,",
        "retired_refresh_interval_s: None,",
        '#[serde(skip_serializing, rename = "include_in_models_endpoint")]',
        "pub retired_include_in_models_endpoint: Option<bool>,",
        "retired_include_in_models_endpoint: None,",
        '#[serde(skip_serializing, rename = "store_raw_observations")]',
        "pub retired_store_raw_observations: Option<bool>,",
        "retired_store_raw_observations: None,",
    }
    assert lines == expected, (
        "the typed configuration must name the retired model-info fields only "
        f"to tolerate them, found {sorted(lines)!r}"
    )
    for key in (
        "RETIRED_MODEL_INFO_REFRESH_INTERVAL_KEY",
        "RETIRED_MODEL_INFO_INCLUDE_IN_MODELS_ENDPOINT_KEY",
        "RETIRED_MODEL_INFO_STORE_RAW_OBSERVATIONS_KEY",
    ):
        assert key in CONFIG.read_text(encoding="utf-8")
