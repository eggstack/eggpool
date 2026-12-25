"""Non-shipping comparison tooling; authorizes no production change.

This comparison tooling is independent of the closed public-production M009
qualification evidence and makes no production change.
"""

from __future__ import annotations

import argparse
import hashlib
import ipaddress
import json
import math
import re
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Literal, TypeAlias, cast

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

ROOT = Path(__file__).resolve().parents[1]
RUNNER = ROOT / "scripts/qualification_sbc.py"
RUNNER_WALL_TIMEOUT_SECONDS = 3600.0
MAX_STRING_BYTES = 512
MAX_JSON_DEPTH = 8
MAX_JSON_ITEMS = 128
PUBLIC_CAPACITY_VALUES = frozenset({"public", "inherit", "local"})
RUNNER_STATUSES = frozenset({"pass", "fail", "blocked"})
SENSITIVE_KEY_PARTS = (
    "apikey",
    "password",
    "secret",
    "body",
    "account",
    "principal",
    "authorization",
    "url",
    "address",
    "hostname",
    "reason",
    "message",
)
TOKEN_METRIC_WORDS = frozenset(
    {
        "input",
        "output",
        "total",
        "prompt",
        "completion",
        "cached",
        "cache",
        "read",
        "write",
        "reasoning",
        "billable",
        "reported",
        "max",
        "min",
        "average",
        "avg",
        "per",
        "request",
        "sum",
        "delta",
        "canonical",
        "upstream",
        "downstream",
        "observed",
        "estimated",
        "uncached",
        "used",
    }
)

JsonValue: TypeAlias = (
    str | int | float | bool | None | list["JsonValue"] | dict[str, "JsonValue"]
)
InvocationStatus: TypeAlias = Literal[
    "completed", "timed_out", "unavailable", "not_invoked"
]

_SECRET_KEYWORD = (
    r"(?:api[\s_-]?key|access[\s_-]?token|refresh[\s_-]?token|auth[\s_-]?token|"
    r"token|password|passwd|secret|prompt|body)"
)
_SECRET_SEPARATOR = (
    r"(?:\s*[:=]\s*|\s+(?:(?:is|was|are|were)\s+set\s+to|set\s+to|"
    r"is|was|are|were|equals)\s+)"
)
_SECRET_VALUE = r"(?:\"[^\"\n]*\"|'[^'\n]*'|[^\s,;]+)"
_SECRET_ASSIGNMENT = re.compile(
    rf"(?i)\b({_SECRET_KEYWORD})({_SECRET_SEPARATOR}){_SECRET_VALUE}"
)
_BEARER = re.compile(r"(?i)bearer\s+\S+")
_TOKEN_LIKE = re.compile(
    r"\b(?:sk-|pk-|epk1_|ghp_|gho_|ghu_|ghs_|ghr_|github_pat_|xox[baprs]-|AKIA)"
    r"[A-Za-z0-9_-]+"
)
_DSN = re.compile(
    r"(?i)\b(?:postgres(?:ql)?|mysql|mariadb|redis|rediss|sqlite)://[^\s\"'<>]+"
)
_URL = re.compile(r"https?://[^\s\"'<>]+", re.IGNORECASE)
_IP_ADDRESS = re.compile(
    r"(?<![\w:])(?:[0-9]{1,3}(?:\.[0-9]{1,3}){3}|::1|(?:[0-9a-f]{0,4}:){2,7}[0-9a-f]{0,4})(?=:[0-9]{1,5}\b|[^\w:]|$)",
    re.IGNORECASE,
)
_HOST_PORT = re.compile(
    r"\b(?:[A-Z0-9](?:[A-Z0-9-]{0,61}[A-Z0-9])?\.)+[A-Z]{2,63}(?::[0-9]{1,5})?\b",
    re.IGNORECASE,
)


def _redact_ip_address(match: re.Match[str]) -> str:
    try:
        ipaddress.ip_address(match.group(0))
    except ValueError:
        return match.group(0)
    return "<address-redacted>"


@dataclass(frozen=True)
class FixtureEvidence:
    path: Path
    sha256: str | None
    declared_capacity: str | None
    toml_parsed: bool
    declares_public_capacity: bool


@dataclass(frozen=True)
class Workload:
    concurrency_workers: int
    concurrency_requests: int
    provider_latency_profile: str
    benchmark_samples: int
    timeout_seconds: float
    target_class: str


@dataclass(frozen=True)
class BinaryIdentity:
    path: Path
    sha256: str | None
    byte_size: int | None


@dataclass(frozen=True)
class RunnerExecution:
    invocation_status: InvocationStatus
    return_code: int | None
    report: Mapping[str, object] | None


class ComparisonArguments(argparse.Namespace):
    baseline_binary: Path
    candidate_binary: Path
    config_fixture: Path
    output: Path
    concurrency_workers: int
    concurrency_requests: int
    provider_latency_profile: str
    benchmark_samples: int
    timeout: float
    target_class: str


def _truncate_utf8(text: str, max_bytes: int) -> str:
    return text.encode("utf-8", "replace")[:max_bytes].decode("utf-8", "ignore")


def _bounded_text(value: str) -> str:
    text = " ".join(value.replace("\x00", " ").split())
    text = _BEARER.sub("Bearer <redacted>", text)
    text = _SECRET_ASSIGNMENT.sub(r"\1\2<redacted>", text)
    text = _TOKEN_LIKE.sub("<redacted>", text)
    text = _DSN.sub("<dsn-redacted>", text)
    text = _URL.sub("<url-redacted>", text)
    text = _IP_ADDRESS.sub(_redact_ip_address, text)
    text = _HOST_PORT.sub("<host-redacted>", text)
    return _truncate_utf8(text, MAX_STRING_BYTES)


def _absolute_path(path: Path) -> Path:
    expanded = path.expanduser()
    if not expanded.is_absolute():
        expanded = Path.cwd() / expanded
    try:
        return expanded.resolve()
    except OSError:
        return expanded.absolute()


def _as_mapping(value: object) -> Mapping[str, object] | None:
    if not isinstance(value, dict):
        return None
    candidate = cast("dict[object, object]", value)
    safe: dict[str, object] = {}
    for key, item in candidate.items():
        if not isinstance(key, str):
            return None
        safe[key] = item
    return safe


def inspect_fixture(path: Path) -> FixtureEvidence:
    """Read only the fixture digest and its allowlisted capacity value."""
    absolute_path = _absolute_path(path)
    try:
        content = absolute_path.read_bytes()
    except OSError:
        return FixtureEvidence(absolute_path, None, None, False, False)

    digest = hashlib.sha256(content).hexdigest()
    try:
        document: object = tomllib.loads(content.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError):
        return FixtureEvidence(absolute_path, digest, None, False, False)

    root = _as_mapping(document)
    deployment = _as_mapping(root.get("deployment")) if root is not None else None
    raw_capacity = deployment.get("capacity") if deployment is not None else None
    if raw_capacity is None:
        declared_capacity = None
    elif isinstance(raw_capacity, str) and raw_capacity in PUBLIC_CAPACITY_VALUES:
        declared_capacity = raw_capacity
    else:
        declared_capacity = "<unrecognized>"

    return FixtureEvidence(
        absolute_path,
        digest,
        declared_capacity,
        True,
        raw_capacity == "public",
    )


def binary_identity(path: Path) -> BinaryIdentity:
    """Compute a bounded identity without reading or emitting binary contents."""
    absolute_path = _absolute_path(path)
    digest = hashlib.sha256()
    size = 0
    try:
        with absolute_path.open("rb") as stream:
            while chunk := stream.read(1024 * 1024):
                digest.update(chunk)
                size += len(chunk)
    except OSError:
        return BinaryIdentity(absolute_path, None, None)
    return BinaryIdentity(absolute_path, digest.hexdigest(), size)


def _positive_sample_count(value: str) -> int:
    samples = int(value)
    if samples < 1:
        raise argparse.ArgumentTypeError("benchmark samples must be positive")
    return samples


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-binary", type=Path, required=True)
    parser.add_argument("--candidate-binary", type=Path, required=True)
    parser.add_argument("--config-fixture", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--concurrency-workers", type=int, required=True)
    parser.add_argument("--concurrency-requests", type=int, required=True)
    parser.add_argument(
        "--provider-latency-profile",
        choices=("instant", "mixed-0-10-50ms", "paced-stream"),
        required=True,
    )
    parser.add_argument(
        "--benchmark-samples", type=_positive_sample_count, required=True
    )
    parser.add_argument("--timeout", type=float, required=True)
    parser.add_argument(
        "--target-class",
        choices=("sbc", "ordinary-server"),
        required=True,
    )
    return parser


def _workload(args: ComparisonArguments) -> Workload:
    return Workload(
        concurrency_workers=args.concurrency_workers,
        concurrency_requests=args.concurrency_requests,
        provider_latency_profile=args.provider_latency_profile,
        benchmark_samples=args.benchmark_samples,
        timeout_seconds=args.timeout,
        target_class=args.target_class,
    )


def _common_runner_args(
    fixture: FixtureEvidence, workload: Workload, report_path: Path
) -> list[str]:
    return [
        "--config-fixture",
        str(fixture.path),
        "--concurrency-workers",
        str(workload.concurrency_workers),
        "--concurrency-requests",
        str(workload.concurrency_requests),
        "--provider-latency-profile",
        workload.provider_latency_profile,
        "--benchmark-samples",
        str(workload.benchmark_samples),
        "--timeout",
        str(workload.timeout_seconds),
        "--target-class",
        workload.target_class,
        "--output",
        str(report_path),
    ]


def _read_runner_report(path: Path) -> Mapping[str, object] | None:
    try:
        decoded: object = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return None
    return _as_mapping(decoded)


def _invoke_runner(
    binary: BinaryIdentity, common_args: Sequence[str], report_path: Path
) -> RunnerExecution:
    try:
        report_path.unlink(missing_ok=True)
    except OSError:
        return RunnerExecution("unavailable", None, None)

    command = [sys.executable, str(RUNNER), "--binary", str(binary.path), *common_args]
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=RUNNER_WALL_TIMEOUT_SECONDS,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return RunnerExecution("timed_out", None, None)
    except OSError:
        return RunnerExecution("unavailable", None, None)

    report = _read_runner_report(report_path)
    if report is None:
        return RunnerExecution("unavailable", result.returncode, None)
    return RunnerExecution("completed", result.returncode, report)


def _token_metric_key(key: str) -> bool:
    words = [word for word in re.split(r"[^a-z0-9]+", key.casefold()) if word]
    if not words:
        return False
    if "tokens" in words:
        return all(
            word == "tokens" or word in TOKEN_METRIC_WORDS or word.isdigit()
            for word in words
        )
    if len(words) >= 2 and words[-2:] == ["token", "count"]:
        return all(word in TOKEN_METRIC_WORDS or word.isdigit() for word in words[:-2])
    return False


def _sensitive_key(key: str) -> bool:
    if _token_metric_key(key):
        return False
    normalized = re.sub(r"[^a-z0-9]", "", key.casefold())
    if "token" in normalized or "prompt" in normalized:
        return True
    return any(part in normalized for part in SENSITIVE_KEY_PARTS)


def _bounded_key(key: str) -> str:
    bounded = _bounded_text(key)
    raw = key.encode("utf-8", "replace")
    if bounded == key and len(raw) <= MAX_STRING_BYTES:
        return bounded
    digest = hashlib.sha256(raw).hexdigest()[:16]
    suffix = f"~{digest}"
    prefix = _truncate_utf8(bounded, MAX_STRING_BYTES - len(suffix))
    return f"{prefix}{suffix}"


def _unique_bounded_key(key: str, used: set[str]) -> str:
    candidate = _bounded_key(key)
    if candidate not in used:
        used.add(candidate)
        return candidate
    raw = key.encode("utf-8", "replace")
    counter = 0
    while True:
        material = raw if counter == 0 else raw + f"\x00{counter}".encode()
        suffix = f"~{hashlib.sha256(material).hexdigest()[:16]}"
        prefix = _truncate_utf8(candidate, MAX_STRING_BYTES - len(suffix))
        alternative = f"{prefix}{suffix}"
        if alternative not in used:
            used.add(alternative)
            return alternative
        counter += 1


def _sanitize_json(value: object, depth: int = 0) -> JsonValue:
    if depth > MAX_JSON_DEPTH:
        return None
    if value is None or isinstance(value, (bool, int)):
        return value
    if isinstance(value, float):
        return value if math.isfinite(value) else None
    if isinstance(value, str):
        return _bounded_text(value)
    if isinstance(value, list):
        items = cast("list[object]", value)
        return [_sanitize_json(item, depth + 1) for item in items[:MAX_JSON_ITEMS]]
    if isinstance(value, dict):
        entries = cast("dict[object, object]", value)
        safe: dict[str, JsonValue] = {}
        used_keys: set[str] = set()
        for key, item in list(entries.items())[:MAX_JSON_ITEMS]:
            if isinstance(key, str) and not _sensitive_key(key):
                safe[_unique_bounded_key(key, used_keys)] = _sanitize_json(
                    item, depth + 1
                )
        return safe
    return None


def sanitize_json(value: object) -> JsonValue:
    """Bound, redact, and validate an external value before publication."""
    return _sanitize_json(value)


def _contains_number(value: JsonValue) -> bool:
    if isinstance(value, bool) or value is None:
        return False
    if isinstance(value, (int, float)):
        return True
    if isinstance(value, list):
        return any(_contains_number(item) for item in value)
    if isinstance(value, dict):
        return any(_contains_number(item) for item in value.values())
    return False


def _runner_status(execution: RunnerExecution) -> str | None:
    if execution.report is None:
        return None
    value = execution.report.get("status")
    if isinstance(value, str) and value in RUNNER_STATUSES:
        return value
    return None


def _host_identity(execution: RunnerExecution) -> JsonValue:
    if execution.report is None:
        return None
    environment = _as_mapping(execution.report.get("environment"))
    if environment is None:
        return None
    safe = _sanitize_json(environment)
    return safe if isinstance(safe, dict) else None


def _benchmark_figures(execution: RunnerExecution) -> JsonValue:
    if execution.report is None:
        return None
    benchmark = _as_mapping(execution.report.get("benchmark"))
    if benchmark is None:
        return None
    runs = _as_mapping(benchmark.get("runs"))
    if runs is None:
        return None

    safe_runs = _sanitize_json(runs)
    resource_summary_value = benchmark.get("resource_summary")
    resource_summary_mapping = _as_mapping(resource_summary_value)
    resource_summary = (
        _sanitize_json(resource_summary_mapping)
        if resource_summary_mapping is not None
        else None
    )
    figures: dict[str, JsonValue] = {
        "runs": safe_runs,
        "resource_summary": resource_summary,
    }
    return (
        figures
        if _contains_number(safe_runs) or _contains_number(resource_summary)
        else None
    )


def _execution_succeeded(execution: RunnerExecution) -> bool:
    return (
        execution.invocation_status == "completed"
        and execution.return_code == 0
        and _runner_status(execution) == "pass"
    )


def _identity_json(identity: BinaryIdentity) -> dict[str, JsonValue]:
    return {
        "absolute_path": _bounded_text(str(identity.path)),
        "sha256": identity.sha256,
        "byte_size": identity.byte_size,
    }


def _execution_json(
    identity: BinaryIdentity,
    execution: RunnerExecution,
    figures: JsonValue,
) -> dict[str, JsonValue]:
    return {
        "binary": _identity_json(identity),
        "invocation_status": execution.invocation_status,
        "process_return_code": execution.return_code,
        "runner_status": _runner_status(execution),
        "benchmark_figures": figures,
    }


def assemble_report(
    fixture: FixtureEvidence,
    workload: Workload,
    baseline_binary: BinaryIdentity,
    candidate_binary: BinaryIdentity,
    baseline_execution: RunnerExecution,
    candidate_execution: RunnerExecution,
) -> dict[str, JsonValue]:
    """Assemble only paired facts; withhold one-sided figures."""
    both_sides_ran = _execution_succeeded(baseline_execution) and _execution_succeeded(
        candidate_execution
    )

    baseline_figures: JsonValue = None
    candidate_figures: JsonValue = None
    if _execution_succeeded(baseline_execution) and _execution_succeeded(
        candidate_execution
    ):
        baseline_figures = _benchmark_figures(baseline_execution)
        candidate_figures = _benchmark_figures(candidate_execution)

    figures_present = baseline_figures is not None and candidate_figures is not None
    observed_figures: JsonValue = (
        {"baseline": baseline_figures, "candidate": candidate_figures}
        if figures_present
        else None
    )
    workload_json: dict[str, JsonValue] = {
        "concurrency_workers": workload.concurrency_workers,
        "concurrency_requests": workload.concurrency_requests,
        "provider_latency_profile": workload.provider_latency_profile,
        "benchmark_samples": workload.benchmark_samples,
        "timeout_seconds": workload.timeout_seconds,
        "target_class": workload.target_class,
        "runner_wall_timeout_seconds": RUNNER_WALL_TIMEOUT_SECONDS,
    }
    return {
        "schema_version": "qualification-public-candidate-comparison.v1",
        "configuration": {
            "fixture_path": _bounded_text(str(fixture.path)),
            "fixture_sha256": fixture.sha256,
            "declared_capacity": fixture.declared_capacity,
            "toml_parsed": fixture.toml_parsed,
            "capacity_requirement_met": fixture.declares_public_capacity,
        },
        "workload": workload_json,
        "host_identity": {
            "baseline": _host_identity(baseline_execution),
            "candidate": _host_identity(candidate_execution),
        },
        "baseline": _execution_json(
            baseline_binary, baseline_execution, baseline_figures
        ),
        "candidate": _execution_json(
            candidate_binary, candidate_execution, candidate_figures
        ),
        "comparison": {
            "both_sides_ran": both_sides_ran,
            "shared_workload_inputs_identical": True,
            "observed_figures_present": figures_present,
            "comparable_evidence_present": figures_present,
            "observed_figures": observed_figures,
        },
    }


def _write_report(path: Path, report: Mapping[str, JsonValue]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(report, indent=2, sort_keys=True, allow_nan=False) + "\n",
        encoding="utf-8",
    )


def main(argv: Sequence[str] | None = None) -> int:
    args = cast("ComparisonArguments", _parser().parse_args(argv))
    fixture = inspect_fixture(args.config_fixture)
    workload = _workload(args)
    baseline_binary = binary_identity(args.baseline_binary)
    candidate_binary = binary_identity(args.candidate_binary)

    if not fixture.declares_public_capacity:
        message = (
            "Refusing comparison: config fixture must declare "
            '[deployment].capacity = "public".'
        )
        print(message, file=sys.stderr)
        not_invoked = RunnerExecution("not_invoked", None, None)
        report = assemble_report(
            fixture,
            workload,
            baseline_binary,
            candidate_binary,
            not_invoked,
            not_invoked,
        )
        try:
            _write_report(args.output, report)
        except (OSError, ValueError):
            print("Unable to write the comparison report.", file=sys.stderr)
        return 2

    try:
        with tempfile.TemporaryDirectory(
            prefix="eggpool-public-comparison-"
        ) as temp_dir:
            runner_report = Path(temp_dir) / "runner-report.json"
            common_args = _common_runner_args(fixture, workload, runner_report)
            baseline_execution = _invoke_runner(
                baseline_binary, common_args, runner_report
            )
            candidate_execution = _invoke_runner(
                candidate_binary, common_args, runner_report
            )
    except OSError:
        baseline_execution = RunnerExecution("unavailable", None, None)
        candidate_execution = RunnerExecution("unavailable", None, None)

    report = assemble_report(
        fixture,
        workload,
        baseline_binary,
        candidate_binary,
        baseline_execution,
        candidate_execution,
    )
    try:
        _write_report(args.output, report)
    except (OSError, ValueError):
        print("Unable to write the comparison report.", file=sys.stderr)
        return 2

    comparison_block = report["comparison"]
    if not isinstance(comparison_block, dict):
        return 2
    if comparison_block.get("comparable_evidence_present") is True:
        return 0
    print(
        "Comparison report written without paired benchmark figures.", file=sys.stderr
    )
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
