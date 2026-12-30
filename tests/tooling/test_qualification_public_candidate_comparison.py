"""Hardware-independent tests for paired qualification report handling."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import TYPE_CHECKING

import pytest

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

from scripts import qualification_public_candidate_comparison as comparison


def _workload() -> comparison.Workload:
    return comparison.Workload(
        concurrency_workers=7,
        concurrency_requests=42,
        provider_latency_profile="paced-stream",
        benchmark_samples=12,
        timeout_seconds=45.0,
        target_class="ordinary-server",
    )


def _runner_report(status: str = "pass", offset: int = 0) -> dict[str, object]:
    return {
        "status": status,
        "environment": {
            "target_class": "ordinary-server",
            "architecture": "x86_64",
            "logical_cpu_count": 8,
        },
        "benchmark": {
            "runs": {
                "concurrent_native_responses_finite": {
                    "request_count": 42,
                    "completed": 42 - offset,
                    "p50_elapsed_ms": 17 + offset,
                    "p95_elapsed_ms": 31 + offset,
                },
                "concurrent_native_responses_streaming": {
                    "status": "measured",
                    "terminal_markers": 42 - offset,
                },
            },
            "resource_summary": {
                "baseline_rss_bytes": 1000 + offset,
                "peak_rss_bytes": 2000 + offset,
            },
        },
    }


def _execution(
    report: Mapping[str, object] | None,
    *,
    invocation_status: comparison.InvocationStatus = "completed",
    return_code: int | None = 0,
) -> comparison.RunnerExecution:
    return comparison.RunnerExecution(invocation_status, return_code, report)


def _fixture(path: Path, contents: str) -> comparison.FixtureEvidence:
    path.write_text(contents, encoding="utf-8")
    return comparison.inspect_fixture(path)


def _binary(path: Path, contents: bytes) -> comparison.BinaryIdentity:
    path.write_bytes(contents)
    return comparison.binary_identity(path)


def _assembled_report(
    tmp_path: Path,
    baseline: comparison.RunnerExecution | None = None,
    candidate: comparison.RunnerExecution | None = None,
) -> dict[str, comparison.JsonValue]:
    fixture = _fixture(
        tmp_path / "public.toml",
        '[deployment]\ncapacity = "public"\n',
    )
    return comparison.assemble_report(
        fixture,
        _workload(),
        _binary(tmp_path / "baseline", b"baseline"),
        _binary(tmp_path / "candidate", b"candidate"),
        baseline or _execution(_runner_report(offset=0)),
        candidate or _execution(_runner_report(offset=2)),
    )


def _walk_keys(value: object) -> list[str]:
    if isinstance(value, dict):
        keys = [str(key) for key in value]
        for item in value.values():
            keys.extend(_walk_keys(item))
        return keys
    if isinstance(value, list):
        return [key for item in value for key in _walk_keys(item)]
    return []


def test_public_capacity_fixture_is_accepted_and_digested(tmp_path: Path) -> None:
    fixture = _fixture(
        tmp_path / "public.toml",
        '[deployment]\ncapacity = "public"\n',
    )

    assert fixture.declares_public_capacity
    assert fixture.declared_capacity == "public"
    assert fixture.sha256 is not None
    assert fixture.toml_parsed


@pytest.mark.parametrize(
    ("contents", "declared_capacity"),
    [
        ('[deployment]\ncapacity = "inherit"\n', "inherit"),
        ('[deployment]\ncapacity = "local"\n', "local"),
        ("[server]\nport = 8080\n", None),
    ],
)
def test_non_public_or_missing_capacity_is_refused_before_runner(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
    contents: str,
    declared_capacity: str | None,
) -> None:
    fixture_path = tmp_path / "fixture.toml"
    fixture_path.write_text(contents, encoding="utf-8")

    def unexpected_runner_call(*args: object, **kwargs: object) -> None:
        raise AssertionError("runner must not be invoked for a refused fixture")

    monkeypatch.setattr(comparison.subprocess, "run", unexpected_runner_call)
    output = tmp_path / "paired.json"
    result = comparison.main(
        [
            "--baseline-binary",
            str(tmp_path / "baseline"),
            "--candidate-binary",
            str(tmp_path / "candidate"),
            "--config-fixture",
            str(fixture_path),
            "--output",
            str(output),
            "--concurrency-workers",
            "7",
            "--concurrency-requests",
            "42",
            "--provider-latency-profile",
            "paced-stream",
            "--benchmark-samples",
            "12",
            "--timeout",
            "45",
            "--target-class",
            "ordinary-server",
        ]
    )

    assert result != 0
    assert '[deployment].capacity = "public"' in capsys.readouterr().err
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["configuration"]["declared_capacity"] == declared_capacity
    assert report["baseline"]["invocation_status"] == "not_invoked"
    assert report["candidate"]["invocation_status"] == "not_invoked"


def test_parser_requires_each_comparison_shaping_argument() -> None:
    parser = comparison._parser()
    required_dests = {
        "concurrency_workers",
        "concurrency_requests",
        "benchmark_samples",
        "provider_latency_profile",
    }
    actions = {action.dest: action for action in parser._actions}
    for dest in required_dests:
        assert actions[dest].required
        assert actions[dest].default is None

    with pytest.raises(SystemExit):
        parser.parse_args(
            [
                "--baseline-binary",
                "/baseline",
                "--candidate-binary",
                "/candidate",
                "--config-fixture",
                "/fixture.toml",
                "--output",
                "/report.json",
                "--timeout",
                "45",
                "--target-class",
                "ordinary-server",
            ]
        )


def test_both_runner_reports_produce_only_paired_observed_figures(
    tmp_path: Path,
) -> None:
    report = _assembled_report(tmp_path)

    comparison_block = report["comparison"]
    assert isinstance(comparison_block, dict)
    assert comparison_block["both_sides_ran"] is True
    assert comparison_block["shared_workload_inputs_identical"] is True
    assert comparison_block["observed_figures_present"] is True
    assert comparison_block["comparable_evidence_present"] is True
    observed = comparison_block["observed_figures"]
    assert isinstance(observed, dict)
    baseline = observed["baseline"]
    candidate = observed["candidate"]
    assert isinstance(baseline, dict)
    assert isinstance(candidate, dict)
    assert baseline["runs"] == _runner_report(offset=0)["benchmark"]["runs"]
    assert candidate["runs"] == _runner_report(offset=2)["benchmark"]["runs"]
    assert report["configuration"]["declared_capacity"] == "public"
    assert report["baseline"]["runner_status"] == "pass"
    assert report["candidate"]["runner_status"] == "pass"


@pytest.mark.parametrize(
    ("failed_execution", "runner_status"),
    [
        (_execution(None, invocation_status="unavailable", return_code=None), None),
        (_execution(_runner_report("fail"), return_code=1), "fail"),
        (_execution(_runner_report("blocked"), return_code=1), "blocked"),
    ],
)
def test_missing_failed_or_blocked_side_withholds_both_sides_figures(
    tmp_path: Path,
    failed_execution: comparison.RunnerExecution,
    runner_status: str | None,
) -> None:
    report = _assembled_report(tmp_path, candidate=failed_execution)

    comparison_block = report["comparison"]
    assert isinstance(comparison_block, dict)
    assert comparison_block["both_sides_ran"] is False
    assert comparison_block["comparable_evidence_present"] is False
    assert comparison_block["observed_figures_present"] is False
    assert comparison_block["observed_figures"] is None
    assert report["baseline"]["benchmark_figures"] is None
    assert report["candidate"]["benchmark_figures"] is None
    assert report["candidate"]["runner_status"] == runner_status


def test_report_has_no_verdict_or_go_no_go_fields(tmp_path: Path) -> None:
    report = _assembled_report(tmp_path)
    forbidden = {
        "verdict",
        "go_no_go",
        "go/no-go",
        "guarantee",
        "sla",
        "pass",
        "fail",
    }

    assert all(key.casefold() not in forbidden for key in _walk_keys(report))
    assert report["comparison"]["comparable_evidence_present"] is True


def test_bounded_text_redacts_dsn_addresses_prompts_and_bodies() -> None:
    value = comparison._bounded_text(
        "postgresql://user:pass@db.example.test:5432/name "
        "http://192.0.2.25:8181/v1 "
        "192.0.2.25:8181 prompt=private body:payload "
        "host.example.test:8181"
    )

    assert "db.example.test" not in value
    assert "user:pass" not in value
    assert "192.0.2.25" not in value
    assert "private" not in value
    assert "payload" not in value
    assert "host.example.test" not in value
    assert len(value.encode("utf-8")) <= comparison.MAX_STRING_BYTES


def test_runner_arguments_are_identical_except_for_binary(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    fixture_path = tmp_path / "fixture.toml"
    fixture_path.write_text('[deployment]\ncapacity = "public"\n', encoding="utf-8")
    baseline_path = tmp_path / "baseline"
    candidate_path = tmp_path / "candidate"
    baseline_path.write_bytes(b"baseline")
    candidate_path.write_bytes(b"candidate")
    commands: list[list[str]] = []

    def fake_run(
        command: Sequence[str], **kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        command_list = list(command)
        commands.append(command_list)
        report_path = Path(command_list[command_list.index("--output") + 1])
        report_path.write_text(json.dumps(_runner_report()), encoding="utf-8")
        return subprocess.CompletedProcess(command_list, 0, "", "")

    monkeypatch.setattr(comparison.subprocess, "run", fake_run)
    result = comparison.main(
        [
            "--baseline-binary",
            str(baseline_path),
            "--candidate-binary",
            str(candidate_path),
            "--config-fixture",
            str(fixture_path),
            "--output",
            str(tmp_path / "paired.json"),
            "--concurrency-workers",
            "7",
            "--concurrency-requests",
            "42",
            "--provider-latency-profile",
            "paced-stream",
            "--benchmark-samples",
            "12",
            "--timeout",
            "45",
            "--target-class",
            "ordinary-server",
        ]
    )

    assert result == 0
    assert len(commands) == 2
    baseline_command = commands[0].copy()
    candidate_command = commands[1].copy()
    baseline_binary_index = baseline_command.index("--binary")
    candidate_binary_index = candidate_command.index("--binary")
    assert baseline_command.pop(baseline_binary_index + 1) == str(
        baseline_path.resolve()
    )
    assert candidate_command.pop(candidate_binary_index + 1) == str(
        candidate_path.resolve()
    )
    assert baseline_command == candidate_command


def test_sanitizer_preserves_token_metrics_and_drops_secret_keys() -> None:
    raw: dict[str, object] = {
        "usage": {
            "input_tokens": 12,
            "output_tokens": 7,
            "total_tokens": 19,
            "prompt_tokens": 12,
            "completion_tokens": 7,
            "prompt_token_count": 12,
            "token_count": 19,
            "cache_read_input_tokens": 3,
            "max_output_tokens": 64,
        },
        "api_token": "credential-one",
        "access_token": "credential-two",
        "refresh_token": "credential-three",
        "token": "credential-four",
        "prompt": "private prompt body",
        "system_prompt": "private system prompt",
    }

    safe = comparison.sanitize_json(raw)

    assert isinstance(safe, dict)
    usage = safe["usage"]
    assert isinstance(usage, dict)
    assert usage == {
        "input_tokens": 12,
        "output_tokens": 7,
        "total_tokens": 19,
        "prompt_tokens": 12,
        "completion_tokens": 7,
        "prompt_token_count": 12,
        "token_count": 19,
        "cache_read_input_tokens": 3,
        "max_output_tokens": 64,
    }
    for key in (
        "api_token",
        "access_token",
        "refresh_token",
        "token",
        "prompt",
        "system_prompt",
    ):
        assert key not in safe


def test_benchmark_figures_retain_nested_token_metrics() -> None:
    report = _runner_report()
    benchmark = report["benchmark"]
    assert isinstance(benchmark, dict)
    runs = benchmark["runs"]
    assert isinstance(runs, dict)
    streaming = runs["concurrent_native_responses_streaming"]
    assert isinstance(streaming, dict)
    streaming["usage"] = {
        "input_tokens": 42,
        "output_tokens": 17,
        "total_tokens": 59,
    }

    figures = comparison._benchmark_figures(_execution(report))

    assert isinstance(figures, dict)
    safe_runs = figures["runs"]
    assert isinstance(safe_runs, dict)
    safe_streaming = safe_runs["concurrent_native_responses_streaming"]
    assert isinstance(safe_streaming, dict)
    assert safe_streaming["usage"] == {
        "input_tokens": 42,
        "output_tokens": 17,
        "total_tokens": 59,
    }


@pytest.mark.parametrize(
    ("text", "secret"),
    [
        ("the password is hunter2", "hunter2"),
        ("the api key was abc123secret", "abc123secret"),
        ("the access token equals tokenvalue99", "tokenvalue99"),
        ("the secret was set to huntersetvalue", "huntersetvalue"),
        ("the password is set to hunter2", "hunter2"),
        ('password = "two word secret"', "two word secret"),
        ("token was 'quoted secret'", "quoted secret"),
        ("bare credential ghp_abcdefgh12345678", "ghp_abcdefgh12345678"),
        ("bearer AKIAABCDEFGHIJKLMNOP", "AKIAABCDEFGHIJKLMNOP"),
    ],
)
def test_bounded_text_redacts_prose_and_token_like_secrets(
    text: str, secret: str
) -> None:
    redacted = comparison._bounded_text(text)

    assert secret not in redacted


def test_bounded_keys_preserve_prefix_colliding_and_normalized_keys() -> None:
    prefix = "k" * (comparison.MAX_STRING_BYTES + 40)
    raw: dict[str, object] = {
        f"{prefix}-one": 1,
        f"{prefix}-two": 2,
        "normalized  key": 3,
        "normalized key": 4,
    }

    safe = comparison.sanitize_json(raw)

    assert isinstance(safe, dict)
    assert sorted(safe.values()) == [1, 2, 3, 4]
    keys = list(safe)
    assert len(keys) == 4
    assert len(set(keys)) == 4
    assert all(len(key.encode("utf-8")) <= comparison.MAX_STRING_BYTES for key in keys)
    assert comparison.sanitize_json(raw) == safe
