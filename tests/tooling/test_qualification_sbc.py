"""Contract tests for the guarded SBC qualification runner."""

from __future__ import annotations

import argparse
import json
import platform
import sqlite3
import stat
import time
import urllib.request
from pathlib import Path

import pytest

from scripts.qualification_sbc import (
    BENCHMARK_FIXTURE,
    BENCHMARK_MAX_SAMPLES,
    CONCURRENCY_BATCH_SIZE,
    CONCURRENCY_WORKERS,
    CONCURRENCY_WORKERS_MAX,
    DEFAULT_FIXTURE,
    DIAGNOSTIC_FIXTURE_PATH_SUFFIX,
    DIAGNOSTIC_MAX_SAMPLES,
    DIAGNOSTIC_MIN_SAMPLES,
    DIRECT_CONTROL_SAMPLES,
    MEASUREMENT_HTTP_TIMEOUT,
    NATIVE_FINITE_CASE,
    NATIVE_STREAMING_CASE,
    PUBLIC_BENCHMARK_FIXTURE,
    PUBLICATION_PHASE_SAMPLES,
    PUBLICATION_STORAGE_MAX_SAMPLES,
    PUBLICATION_STORAGE_MIN_SAMPLES,
    SCHEMA_V1,
    SCHEMA_V2,
    SCHEMA_VERSION,
    STABILIZATION_SECONDS,
    TRANSLATED_STREAMING_CASE,
    CommandResult,
    DiagnosticSample,
    LoopbackProvider,
    QualificationError,
    _benchmark_sample_count,
    _checkpoint_maintenance_deltas,
    _combine_diagnostic_sample,
    _concurrent_finite_benchmark,
    _concurrent_open_stream_benchmark,
    _correlate_transaction_phases,
    _declared_capacity_posture,
    _dedicated_checkpointer_close_succeeded,
    _dedicated_checkpointer_deltas,
    _dedicated_checkpointer_server_environment,
    _diagnose_sample_count,
    _diagnostic_phase_summary,
    _direct_provider_control,
    _expected_short_window_throttle_counts,
    _http,
    _is_benchmark_fixture,
    _m007_candidate_gates_pass,
    _ns_to_ms,
    _percentile,
    _persist_journal_read_only_environment,
    _persist_journal_server_environment,
    _publication_storage_sample_count,
    _qualification_checkpoint_interval_s,
    _qualification_checkpoint_maintenance,
    _qualification_checkpoint_soft_frames,
    _qualification_database_snapshot,
    _qualification_dedicated_checkpointer,
    _qualification_records_after,
    _qualification_wal_autocheckpoint_pages,
    _qualification_worker_io_attribution,
    _root_block_device,
    _runtime_task_snapshot,
    _sqlite_integrity_checks,
    _storage_device_class,
    _task_tick_deltas,
    _timed_http,
    _timing_summary,
    _wal_snapshot,
    _worker_io_attribution_deltas,
    benchmark_cadence_facts,
    bounded,
    main,
    ordinary_server_metadata,
    resource_sample,
    run_qualification,
)


def test_m023_throttle_measurement_requires_expected_429_code_and_admission_count() -> (
    None
):
    results = [
        (200, b"{}", 3, None),
        (200, b"{}", 4, None),
        (429, b'{"code":"short_window_rate_limited"}', 1, None),
        (429, b'{"code":"short_window_rate_limited"}', 1, None),
    ]
    assert _expected_short_window_throttle_counts(results, 2, 4)
    assert not _expected_short_window_throttle_counts(results, 1, 4)
    wrong_code = [*results[:-1], (429, b'{"code":"budget_exceeded"}', 1, None)]
    assert not _expected_short_window_throttle_counts(wrong_code, 2, 4)


def test_q008_refuses_non_linux_or_non_aarch64_without_claiming_pass() -> None:
    report = run_qualification(binary=Path("/not/a/candidate"))
    if platform.system().lower() != "linux" or platform.machine().lower() not in {
        "aarch64",
        "arm64",
    }:
        assert report["status"] == "blocked"
        assert "physical" in report["reason"] or "aarch64" in report["reason"]
    else:
        assert report["status"] in {"blocked", "fail"}


def test_q008_fixture_is_loopback_safe_and_secret_free() -> None:
    text = DEFAULT_FIXTURE.read_text(encoding="utf-8")
    assert "__SBC_UPSTREAM__" in text
    assert 'api_key = "q008-server-key"' in text
    assert 'api_key = "q008-provider-key"' in text
    assert "https://" not in text


def test_q008_redacts_credentials_and_bounds_diagnostics() -> None:
    value = bounded(
        "Bearer q008-provider-key token=secret https://user:pass@example.test/x "
        + "x" * 3000
    )
    assert "q008-provider-key" not in value
    assert "user:pass" not in value
    assert len(value.encode()) <= 768


def test_q008_command_result_redacts_diagnostic_database_path(tmp_path: Path) -> None:
    database = tmp_path / "db" / "usage.sqlite3"
    result = CommandResult(
        command_id="check-config",
        argv=("eggpool", "check-config"),
        returncode=1,
        timed_out=False,
        duration_ms=1,
        reason=f"Database path {database} failed",
    )
    report = json.dumps(result.as_dict(tmp_path, Path("/tmp/eggpool"), database))
    assert str(database) not in report
    assert "<DATABASE>" in report


def test_q008_storage_metadata_uses_root_device_without_identity() -> None:
    assert _root_block_device("/dev/mmcblk0p2") == "mmcblk0"
    assert _root_block_device("/dev/nvme0n1p3") == "nvme0n1"
    assert _storage_device_class("mmcblk0") == "mmc"
    assert _storage_device_class("nvme0n1") == "nvme"


def test_ordinary_server_profile_records_host_and_durable_storage_facts() -> None:
    report, reason = ordinary_server_metadata()
    if platform.system().lower() != "linux":
        assert report is None
        assert reason
        return
    assert reason is None
    assert report is not None
    assert report["target_class"] == "ordinary-server"
    assert "virtualization_type" in report
    assert "container_type" in report
    assert "root_filesystem" in report
    assert "root_storage_device_class" in report


def test_m008_worker_ceiling_is_bounded_and_defaults_stay_unchanged() -> None:
    from scripts.qualification_sbc import _parser

    assert CONCURRENCY_WORKERS_MAX == 1025
    assert CONCURRENCY_WORKERS == 4
    assert CONCURRENCY_BATCH_SIZE == 32
    parser = _parser()
    args = parser.parse_args(["--binary", "/not/a/candidate"])
    assert args.concurrency_workers == CONCURRENCY_WORKERS
    assert args.concurrency_requests == CONCURRENCY_BATCH_SIZE
    assert args.provider_latency_profile == "instant"
    assert f"1..{CONCURRENCY_WORKERS_MAX}" in parser.format_help()

    with pytest.raises(ValueError, match=f"1 and {CONCURRENCY_WORKERS_MAX}"):
        _concurrent_finite_benchmark(
            None,
            0,
            client_concurrency=CONCURRENCY_WORKERS_MAX + 1,
            request_count=CONCURRENCY_WORKERS_MAX + 1,
        )
    with pytest.raises(ValueError, match=f"1 and {CONCURRENCY_WORKERS_MAX}"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            concurrency_workers=CONCURRENCY_WORKERS_MAX + 1,
            concurrency_requests=CONCURRENCY_WORKERS_MAX + 1,
        )


def test_m010_stabilization_window_defaults_and_reaches_the_runner(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    from scripts.qualification_sbc import _parser

    parser = _parser()
    args = parser.parse_args(["--binary", "/not/a/candidate"])
    assert STABILIZATION_SECONDS == 3.0
    assert args.stabilization_seconds == STABILIZATION_SECONDS
    assert "--stabilization-seconds" in parser.format_help()

    recorded: dict[str, object] = {}

    def record(**kwargs: object) -> dict[str, object]:
        recorded.update(kwargs)
        return {"status": "pass"}

    monkeypatch.setattr("scripts.qualification_sbc.run_qualification", record)
    output = tmp_path / "stamped.json"
    assert (
        main(
            [
                "--binary",
                "/not/a/candidate",
                "--stabilization-seconds",
                "12.5",
                "--output",
                str(output),
            ]
        )
        == 0
    )
    assert recorded["stabilization_seconds"] == 12.5
    assert json.loads(output.read_text(encoding="utf-8")) == {"status": "pass"}

    with pytest.raises(ValueError, match="greater than zero"):
        run_qualification(binary=Path("/not/a/candidate"), stabilization_seconds=0.0)


def test_m010_failed_cell_records_the_window_and_the_posture(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    def refuse(**_kwargs: object) -> dict[str, object]:
        raise QualificationError("synthetic cell failure")

    monkeypatch.setattr("scripts.qualification_sbc.run_qualification", refuse)
    output = tmp_path / "failed.json"
    assert (
        main(
            [
                "--binary",
                "/not/a/candidate",
                "--config-fixture",
                str(PUBLIC_BENCHMARK_FIXTURE),
                "--stabilization-seconds",
                "7.5",
                "--output",
                str(output),
            ]
        )
        == 1
    )
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["status"] == "fail"
    assert report["reason"] == "synthetic cell failure"
    assert report["environment"]["declared_capacity_posture"] == "public"
    assert report["repeated_run_stability"]["stabilization_seconds"] == 7.5


def test_mixed_provider_latency_buckets_remain_unchanged() -> None:
    provider = LoopbackProvider("mixed-0-10-50ms")
    assert [provider.record("/responses") for _ in range(6)] == [0, 0, 0, 10, 10, 50]


def test_m008_paced_stream_has_no_length_and_exposes_bounded_integer_facts() -> None:
    with LoopbackProvider("paced-stream") as provider:
        request = urllib.request.Request(
            f"{provider.base_url}/v1/responses",
            data=json.dumps(
                {"model": "q008-responses", "input": "ping", "stream": True}
            ).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        delta_times: list[int] = []
        active_during_delta: list[int] = []
        with urllib.request.urlopen(request, timeout=5) as response:
            assert response.headers.get("Content-Length") is None
            assert response.headers.get("Transfer-Encoding") is None
            first_byte = response.read(1)
            assert first_byte
            lines: list[bytes] = []
            while line := response.readline():
                lines.append(line)
                if b'"type":"response.output_text.delta"' in line:
                    delta_times.append(time.monotonic_ns())
                    active_during_delta.append(
                        provider.paced_stream_snapshot()["active_count"]
                    )
        body = first_byte + b"".join(lines)
        assert body.count(b"response.output_text.delta") == 6
        assert b"response.completed" in body
        assert len(delta_times) == 3
        assert delta_times[-1] - delta_times[0] >= 15_000_000
        assert any(active_count > 0 for active_count in active_during_delta)
        assert provider.wait_for_paced_streams_settled(timeout=5)
        facts = provider.paced_stream_facts()
        assert len(facts) == 1
        assert all(type(value) is int for value in facts[0])
        _sequence, received_ns, first_byte_ns, terminal_ns = facts[0]
        assert received_ns <= first_byte_ns <= terminal_ns
        assert provider.paced_stream_snapshot()["completed_count"] == 1


def test_m008_paced_stream_facts_evict_at_existing_diagnostic_capacity() -> None:
    provider = LoopbackProvider("paced-stream")
    provider.begin_paced_stream_batch()
    for _ in range(DIAGNOSTIC_MAX_SAMPLES + 2):
        sequence, received_ns = provider.paced_stream_begin()
        provider.paced_stream_finish(
            sequence, received_ns, received_ns + 1, received_ns + 2, True
        )
    facts = provider.paced_stream_facts()
    assert len(facts) == DIAGNOSTIC_MAX_SAMPLES
    assert facts[0][0] == 3
    assert facts[-1][0] == DIAGNOSTIC_MAX_SAMPLES + 2
    assert all(type(value) is int for fact in facts for value in fact)


def test_m008_paced_profile_keeps_finite_responses_bytes_unchanged() -> None:
    body = json.dumps(
        {"model": "q008-responses", "input": "ping", "store": False}
    ).encode()
    replies: list[tuple[int, bytes]] = []
    for profile in ("instant", "paced-stream"):
        with LoopbackProvider(profile) as provider:
            replies.append(
                _http(
                    f"{provider.base_url}/v1/responses",
                    method="POST",
                    body=body,
                    headers={"Content-Type": "application/json"},
                )
            )
    assert replies[0][0] == replies[1][0] == 200
    assert replies[0][1] == replies[1][1]


def test_m008_concurrent_open_stream_batch_counts_terminal_evidence() -> None:
    with LoopbackProvider("paced-stream") as provider:
        result = _concurrent_open_stream_benchmark(
            provider,
            provider.server.server_port,
            client_concurrency=4,
            request_count=4,
        )
    assert result["status"] == "measured"
    assert result["client_concurrency"] == 4
    assert result["started_count"] == result["finished_count"] == 4
    assert result["completed_count"] == 4
    assert result["timed_out_count"] == 0
    assert result["observed_peak_open_streams"] >= 2
    assert result["timings"]["sample_count"] == 4
    assert result["timings"]["p50_ttft_ms"] is not None
    assert result["fixture_request_counters"]["request_count"] == 4
    assert result["fixture_request_counters"]["path_counts"]["/responses"] == 4
    assert result["fixture_stream_counters"]["completed_count"] == 4


def test_m008_open_stream_missing_terminal_marker_fails_cell(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def no_terminal(*_args: object, **_kwargs: object) -> tuple[int, bytes, int, int]:
        return 200, b"data: incomplete", 1, 1

    monkeypatch.setattr("scripts.qualification_sbc._benchmark_request", no_terminal)
    with LoopbackProvider("paced-stream") as provider:
        result = _concurrent_open_stream_benchmark(
            provider,
            provider.server.server_port,
            client_concurrency=2,
            request_count=2,
        )
    assert result["status"] == "fail"
    assert result["completed_count"] == 0
    assert "lacked response.completed" in result["reason"]


def test_m008_unreachable_open_stream_batch_is_not_measured_with_reason(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def unreachable(
        *_args: object, **_kwargs: object
    ) -> tuple[int, bytes, int, int | None]:
        raise ConnectionRefusedError("loopback fixture unavailable")

    monkeypatch.setattr("scripts.qualification_sbc._benchmark_request", unreachable)
    with LoopbackProvider("paced-stream") as provider:
        result = _concurrent_open_stream_benchmark(
            provider,
            provider.server.server_port,
            client_concurrency=2,
            request_count=2,
        )
    assert result["status"] == "not-measured"
    assert result["started_count"] == result["finished_count"] == 2
    assert result["reason"]
    assert result["fixture_stream_counters"]["started_count"] == 0


def test_q008_missing_candidate_is_blocked_before_mutation_on_linux_sbc(
    tmp_path: Path,
) -> None:
    output = tmp_path / "q008.json"
    exit_code = main(["--binary", str(tmp_path / "missing"), "--output", str(output)])
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["schema_version"] == SCHEMA_VERSION
    if report["status"] == "blocked":
        assert exit_code == 1
    else:
        assert report["status"] == "fail"


def test_q008_candidate_sha_is_checked_when_hardware_gate_is_available(
    tmp_path: Path,
) -> None:
    candidate = tmp_path / "candidate"
    candidate.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
    candidate.chmod(candidate.stat().st_mode | stat.S_IXUSR)
    report = run_qualification(binary=candidate, expected_sha256="0" * 64)
    if report["status"] != "blocked":
        assert report["status"] == "fail"
        assert "SHA-256" in report["reason"]


def test_q008_benchmark_sample_contract_is_bounded_and_has_no_p99() -> None:
    assert _benchmark_sample_count("1") == 1
    assert _benchmark_sample_count(str(BENCHMARK_MAX_SAMPLES)) == BENCHMARK_MAX_SAMPLES
    with pytest.raises(argparse.ArgumentTypeError):
        _benchmark_sample_count("0")
    with pytest.raises(argparse.ArgumentTypeError):
        _benchmark_sample_count(str(BENCHMARK_MAX_SAMPLES + 1))

    assert _percentile([1, 2, 3, 4], 50) == 2
    assert _percentile([1, 2, 3, 4], 95) == 4
    summary = _timing_summary([1, 2, 3, 4], [1, 2, 3, 4])
    assert summary["sample_count"] == 4
    assert "p99_elapsed_ms" not in summary
    assert summary["p50_ttft_ms"] == 2


def test_q008_default_mode_selects_v1_and_benchmark_mode_selects_v2() -> None:
    assert SCHEMA_V1 == "runtime-q008.v1"
    assert SCHEMA_V2 == "runtime-q008.v2"
    assert SCHEMA_VERSION == SCHEMA_V1
    ordinary = run_qualification(binary=Path("/not/a/candidate"), benchmark_samples=0)
    assert ordinary["schema_version"] == SCHEMA_V1
    assert "benchmark" not in ordinary
    extended = run_qualification(
        binary=Path("/not/a/candidate"),
        benchmark_samples=30,
        config_fixture=BENCHMARK_FIXTURE,
    )
    assert extended["schema_version"] == SCHEMA_V2
    assert "benchmark" not in extended


def test_q008_ordinary_fixture_retains_aggressive_lifecycle_cadence() -> None:
    text = DEFAULT_FIXTURE.read_text(encoding="utf-8")
    assert "refresh_interval_s = 1" in text
    assert "flush_interval_s = 2" in text
    assert "enabled = true" in text
    assert "interval_s = 2" in text
    assert "startup_delay_s = 1" in text


def test_q008_benchmark_fixture_uses_low_wear_steady_state_cadence() -> None:
    assert BENCHMARK_FIXTURE.is_file()
    text = BENCHMARK_FIXTURE.read_text(encoding="utf-8")
    assert "refresh_interval_s = 300" in text
    assert "refresh_interval_s = 1" not in text
    assert "flush_interval_s = 120" in text
    assert "enabled = false" in text
    assert "interval_s = 86400" in text
    assert "access_log = false" in text
    assert "threads = 1" in text
    assert 'synchronous = "NORMAL"' in text
    assert "aggregate_only = true" in text
    assert "max_buffered_events = 250" in text
    assert "event_loop_lag_enabled = false" in text
    assert "cleanup_interval_s = 86400" in text
    assert 'mode = "off"' in text
    # Same synthetic provider/models/wire surfaces/loopback placeholders remain.
    assert "__SBC_UPSTREAM__" in text
    assert "__SBC_PORT__" in text
    assert "__SBC_DATABASE__" in text
    assert "__SBC_BACKUP_DIR__" in text
    assert 'preferred_surface = "anthropic_messages"' in text
    assert 'id = "q008-messages"' in text


def test_q008_benchmark_fixture_is_loopback_safe_and_secret_free() -> None:
    text = BENCHMARK_FIXTURE.read_text(encoding="utf-8")
    assert 'api_key = "q008-server-key"' in text
    assert 'api_key = "q008-provider-key"' in text
    assert "https://" not in text


def test_q008_public_benchmark_fixture_declares_the_public_capacity_posture() -> None:
    """The public baseline fixture declares its posture rather than implying it."""
    assert PUBLIC_BENCHMARK_FIXTURE.is_file()
    text = PUBLIC_BENCHMARK_FIXTURE.read_text(encoding="utf-8")
    assert "[deployment]" in text
    assert 'capacity = "public"' in text
    # The declared-public upstream fan-in prerequisite is 64.
    assert "max_connections = 32" in text
    assert text.count("[[providers.fixture.accounts]]") == 2
    assert "enabled = true" in text
    # The declared-public provider-wait ceiling is ten seconds.
    assert "pool_timeout_s = 10.0" in text
    # A declared rate is a public-capacity prerequisite in its own right.
    assert "[admission_fairness]" in text
    assert "requests_per_minute_per_principal = 60000" in text
    assert "global_requests_per_minute = 600000" in text
    # The fixture stays loopback-only and secret-free.
    assert "__SBC_UPSTREAM__" in text
    assert "https://" not in text


def test_q008_declared_capacity_posture_is_read_from_the_rendered_config() -> None:
    """The posture a report states comes from the fixture that produced it."""
    public = PUBLIC_BENCHMARK_FIXTURE.read_text(encoding="utf-8")
    assert _declared_capacity_posture(public) == "public"
    local = BENCHMARK_FIXTURE.read_text(encoding="utf-8")
    assert _declared_capacity_posture(local) is None
    assert _declared_capacity_posture('[deployment]\ncapacity = "local"\n') == "local"


def test_q008_benchmark_corpus_accepts_the_public_capacity_fixture() -> None:
    """Both benchmark fixtures may carry the benchmark corpus."""
    assert _is_benchmark_fixture(BENCHMARK_FIXTURE)
    assert _is_benchmark_fixture(PUBLIC_BENCHMARK_FIXTURE)
    assert not _is_benchmark_fixture(DEFAULT_FIXTURE)
    accepted = run_qualification(
        binary=Path("/not/a/candidate"),
        benchmark_samples=30,
        config_fixture=PUBLIC_BENCHMARK_FIXTURE,
    )
    assert accepted["schema_version"] == SCHEMA_V2


def test_q008_benchmark_corpus_still_refuses_a_non_benchmark_fixture() -> None:
    """A fixture that is not a benchmark fixture cannot carry the corpus."""
    with pytest.raises(
        ValueError, match="benchmark corpus requires the benchmark fixture"
    ):
        run_qualification(
            binary=Path("/not/a/candidate"),
            benchmark_samples=30,
            config_fixture=DEFAULT_FIXTURE,
        )


def test_q008_translated_case_expects_client_terminal_and_messages_proof() -> None:
    assert NATIVE_FINITE_CASE.client_surface == "responses"
    assert NATIVE_FINITE_CASE.model == "q008-responses"
    assert NATIVE_STREAMING_CASE.terminal_marker == b"response.completed"
    assert NATIVE_STREAMING_CASE.expected_upstream_path is None
    # Translated case stays on the Responses client surface but expects the
    # downstream Responses terminal marker, never the provider grammar.
    assert TRANSLATED_STREAMING_CASE.client_surface == "responses"
    assert TRANSLATED_STREAMING_CASE.model == "q008-messages"
    assert TRANSLATED_STREAMING_CASE.streaming is True
    assert TRANSLATED_STREAMING_CASE.terminal_marker == b"response.completed"
    assert b"message_stop" not in TRANSLATED_STREAMING_CASE.terminal_marker
    assert TRANSLATED_STREAMING_CASE.expected_upstream_path == "/messages"


def test_q008_loopback_provider_counts_fixed_upstream_buckets() -> None:
    provider = LoopbackProvider()
    try:
        provider.record("/chat/completions")
        provider.record("/responses")
        provider.record("/responses")
        provider.record("/messages")
        provider.record("/not/a/retained/url")
        counts = provider.path_counts()
        assert counts == {
            "/chat/completions": 1,
            "/responses": 2,
            "/messages": 1,
        }
        assert provider.upstream_count("/messages") == 1
        assert provider.requests == 5
        # No arbitrary URLs, bodies, headers, or prompts are retained.
        assert "/not/a/retained/url" not in str(counts)
    finally:
        provider.server.server_close()


def test_q008_benchmark_cadence_facts_record_background_scalars() -> None:
    text = BENCHMARK_FIXTURE.read_text(encoding="utf-8")
    facts = benchmark_cadence_facts(text)
    assert facts["models_refresh_interval_s"] == "300"
    assert facts["metrics_flush_interval_s"] == "120"
    assert facts["backup_enabled"] == "false"
    assert facts["backup_interval_s"] == "86400"
    assert facts["server_threads"] == "1"
    ordinary_text = DEFAULT_FIXTURE.read_text(encoding="utf-8")
    ordinary_facts = benchmark_cadence_facts(ordinary_text)
    assert ordinary_facts["models_refresh_interval_s"] == "1"
    assert ordinary_facts["metrics_flush_interval_s"] == "2"
    assert ordinary_facts["backup_enabled"] == "true"
    payload = json.dumps(facts, sort_keys=True)
    assert "q008-provider-key" not in payload
    assert "q008-server-key" not in payload


def test_q008_ordinary_samples_omit_peak_while_benchmark_captures_it(
    tmp_path: Path,
) -> None:
    import os

    class _Process:
        pid = os.getpid()

    database = tmp_path / "usage.sqlite3"
    ordinary_sample = resource_sample(
        "ordinary",
        _Process(),  # type: ignore[arg-type]
        database,
        "http://127.0.0.1:9/api/stats/runtime",
        duration=0.01,
        include_peak=False,
    )
    assert "peak_rss_bytes" not in ordinary_sample
    benchmark_sample = resource_sample(
        "benchmark",
        _Process(),  # type: ignore[arg-type]
        database,
        "http://127.0.0.1:9/api/stats/runtime",
        duration=0.01,
        include_peak=True,
    )
    assert "peak_rss_bytes" in benchmark_sample


def test_q008_reports_contain_no_credentials_or_bodies(tmp_path: Path) -> None:
    output = tmp_path / "q008.json"
    exit_code = main(["--binary", str(tmp_path / "missing"), "--output", str(output)])
    assert exit_code == 1
    payload = output.read_text(encoding="utf-8")
    assert "q008-provider-key" not in payload
    assert "q008-server-key" not in payload
    report = json.loads(payload)
    assert report["schema_version"] == SCHEMA_V1
    assert "benchmark" not in report


def test_237_diagnostic_sample_bound_is_10_to_200() -> None:
    assert DIAGNOSTIC_MIN_SAMPLES == 10
    assert DIAGNOSTIC_MAX_SAMPLES == 200
    assert _diagnose_sample_count("10") == 10
    assert _diagnose_sample_count("60") == 60
    assert _diagnose_sample_count("200") == 200
    for invalid in ("9", "0", "201", "abc", "-1"):
        with pytest.raises(argparse.ArgumentTypeError):
            _diagnose_sample_count(invalid)
    with pytest.raises(ValueError, match="diagnostic sample count"):
        run_qualification(binary=Path("/not/a/candidate"), diagnose_finite_tail=9)
    with pytest.raises(ValueError, match="requires benchmark mode"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            benchmark_samples=0,
            diagnose_finite_tail=60,
        )


def test_237_diagnostic_mode_defaults_off_and_keeps_schemas() -> None:
    from scripts.qualification_sbc import _parser

    args = _parser().parse_args(["--binary", "/not/a/candidate"])
    assert args.diagnose_finite_tail is None
    assert args.diagnose_publication_storage is None
    assert args.diagnostic_database_dir is None
    ordinary = run_qualification(binary=Path("/not/a/candidate"), benchmark_samples=0)
    assert ordinary["schema_version"] == SCHEMA_V1
    assert ordinary["schema_version"] == "runtime-q008.v1"
    benchmark_only = run_qualification(
        binary=Path("/not/a/candidate"),
        benchmark_samples=30,
        config_fixture=BENCHMARK_FIXTURE,
    )
    assert benchmark_only["schema_version"] == SCHEMA_V2
    assert benchmark_only["schema_version"] == "runtime-q008.v2"
    # Diagnostic mode never changes the Q008 schema contract: benchmark stays v2.
    diagnostic_fail_fast = run_qualification(
        binary=Path("/not/a/candidate"),
        benchmark_samples=30,
        config_fixture=BENCHMARK_FIXTURE,
        diagnose_finite_tail=60,
    )
    assert diagnostic_fail_fast["schema_version"] == SCHEMA_V2
    assert "benchmark" not in diagnostic_fail_fast


def test_237_monotonic_phase_arithmetic_is_exact() -> None:
    assert _ns_to_ms(0, 5_000_000) == 5
    assert _ns_to_ms(5_000_000, 8_000_000) == 3
    assert _ns_to_ms(None, 8_000_000) is None
    assert _ns_to_ms(8_000_000, None) is None
    sample = _combine_diagnostic_sample(
        1, 0, (1, 5_000_000, 8_000_000), 12_000_000, 15_000_000, 200, False, "completed"
    )
    assert sample.pre_provider_ms == 5
    assert sample.provider_service_ms == 3
    assert sample.post_provider_ttft_ms == 4
    assert sample.client_body_ms == 3
    assert sample.total_ms == 15
    assert sample.timed_out is False
    missing = _combine_diagnostic_sample(
        2, 1_000_000, None, None, 6_000_000, None, True, "timeout"
    )
    assert missing.pre_provider_ms is None
    assert missing.provider_service_ms is None
    assert missing.post_provider_ttft_ms is None
    assert missing.total_ms == 5
    assert missing.timed_out is True
    assert missing.last_phase == "timeout"


def test_237_diagnostic_summary_is_bounded_with_slowest_five_and_no_p99() -> None:
    samples = [
        DiagnosticSample(
            sequence=index,
            pre_provider_ms=1,
            provider_service_ms=1,
            post_provider_ttft_ms=1,
            client_body_ms=1,
            total_ms=index,
            timed_out=False,
            http_status=200,
            last_phase="completed",
        )
        for index in range(1, 8)
    ]
    summary = _diagnostic_phase_summary(samples)
    assert summary["sample_count"] == 7
    assert summary["completed_count"] == 7
    assert summary["timeout_count"] == 0
    assert len(summary["slowest_five"]) == 5
    assert [item["total_ms"] for item in summary["slowest_five"]] == [7, 6, 5, 4, 3]
    for item in summary["slowest_five"]:
        assert set(item) == {
            "sequence",
            "pre_provider_ms",
            "provider_service_ms",
            "post_provider_ttft_ms",
            "client_body_ms",
            "total_ms",
            "timed_out",
            "http_status",
            "last_phase",
        }
    payload = json.dumps(summary, sort_keys=True)
    assert "p99" not in payload
    assert "prompt" not in payload
    assert "body" not in payload or "client_body_ms" in payload
    assert "Authorization" not in payload
    assert "http://" not in payload


def test_237_direct_provider_control_uses_only_fixed_fixture_paths() -> None:
    assert DIAGNOSTIC_FIXTURE_PATH_SUFFIX == "/responses"
    assert DIRECT_CONTROL_SAMPLES == 30
    with LoopbackProvider() as provider:
        before = dict(provider.path_counts())
        summary = _direct_provider_control(provider)
        after = provider.path_counts()
    assert summary["status"] == "measured"
    assert summary["sample_count"] == DIRECT_CONTROL_SAMPLES
    assert summary["warmup_count"] == 5
    assert summary["fixture_path_suffix"] == "/responses"
    assert summary["request_target"] == "fixture-provider-direct"
    assert summary["p50_total_ms"] is not None
    assert summary["p95_total_ms"] is not None
    assert summary["maximum_total_ms"] is not None
    assert summary["p50_provider_service_ms"] is not None
    assert "p99" not in json.dumps(summary)
    # 5 warm-ups + 30 measured, all on the fixed /responses bucket.
    assert after["/responses"] - before["/responses"] == 35
    assert after["/chat/completions"] == before["/chat/completions"]
    assert after["/messages"] == before["/messages"]
    payload = json.dumps(summary, sort_keys=True)
    assert "http://" not in payload
    assert "/not/a/retained/url" not in payload


def test_237_timing_queues_retain_only_bounded_scalar_tuples() -> None:
    import urllib.request

    with LoopbackProvider() as provider:
        provider.start_diagnostic(capacity=10)
        try:
            secret_body = json.dumps(
                {"model": "q008-responses", "input": "secret-prompt-body"}
            ).encode()
            request = urllib.request.Request(
                provider.base_url + "/responses",
                data=secret_body,
                headers={"Authorization": "Bearer secret-header-value"},
                method="POST",
            )
            with urllib.request.urlopen(request, timeout=5) as response:
                response.read()
            assert provider.wait_for_diagnostic_count(1, timeout=5)
            timings = provider.diagnostic_timings()
            assert len(timings) == 1
            sequence, received_ns, finished_ns = timings[0]
            assert isinstance(sequence, int)
            assert isinstance(received_ns, int)
            assert isinstance(finished_ns, int)
            assert finished_ns >= received_ns
            rendered = json.dumps(timings)
            assert "secret-prompt-body" not in rendered
            assert "secret-header-value" not in rendered
            assert "/responses" not in rendered
            assert "http://" not in rendered
        finally:
            provider.stop_diagnostic()
        # Disabled provider records no further timings.
        assert provider.diagnostic_begin() is None


def test_237_timeout_records_remain_with_bounded_scalar_state() -> None:
    samples = [
        DiagnosticSample(
            sequence=1,
            pre_provider_ms=4000,
            provider_service_ms=None,
            post_provider_ttft_ms=None,
            client_body_ms=None,
            total_ms=5000,
            timed_out=True,
            http_status=None,
            last_phase="timeout",
        ),
        DiagnosticSample(
            sequence=2,
            pre_provider_ms=2,
            provider_service_ms=1,
            post_provider_ttft_ms=1,
            client_body_ms=1,
            total_ms=5,
            timed_out=False,
            http_status=200,
            last_phase="completed",
        ),
    ]
    summary = _diagnostic_phase_summary(samples)
    assert summary["sample_count"] == 2
    assert summary["timeout_count"] == 1
    assert summary["completed_count"] == 1
    assert summary["failed_count"] == 0
    assert summary["maximum_total_ms"] == 5000
    assert summary["slowest_five"][0]["sequence"] == 1
    assert summary["slowest_five"][0]["timed_out"] is True
    assert summary["slowest_five"][0]["last_phase"] == "timeout"
    payload = json.dumps(summary, sort_keys=True)
    assert "p99" not in payload


def test_237_plan_236_behavior_unchanged_when_diagnostic_off(tmp_path: Path) -> None:
    output = tmp_path / "q008.json"
    exit_code = main(
        [
            "--binary",
            str(tmp_path / "missing"),
            "--benchmark-samples",
            "30",
            "--output",
            str(output),
        ]
    )
    assert exit_code == 1
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["schema_version"] == SCHEMA_V2
    assert "benchmark" not in report
    assert "finite_tail_diagnostic" not in report
    assert "direct_provider_control" not in report
    assert "diagnose" not in json.dumps(report)


def test_238_publication_storage_sample_bound_and_schema() -> None:
    assert PUBLICATION_STORAGE_MIN_SAMPLES == 20
    assert PUBLICATION_STORAGE_MAX_SAMPLES == 200
    assert _publication_storage_sample_count("20") == 20
    assert _publication_storage_sample_count("60") == 60
    assert _publication_storage_sample_count("200") == 200
    for invalid in ("19", "0", "201", "abc"):
        with pytest.raises(argparse.ArgumentTypeError):
            _publication_storage_sample_count(invalid)
    report = run_qualification(
        binary=Path("/not/a/candidate"),
        config_fixture=BENCHMARK_FIXTURE,
        diagnose_publication_storage=60,
    )
    assert report["schema_version"] == SCHEMA_V2
    assert "benchmark" not in report
    with pytest.raises(ValueError, match="does not run the benchmark corpus"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            config_fixture=BENCHMARK_FIXTURE,
            benchmark_samples=30,
            diagnose_publication_storage=60,
        )


def _qualification_record(sequence: int, kind: str) -> dict[str, object]:
    return {
        "record_seq": sequence,
        "kind": kind,
        "gate_wait_us": 1,
        "worker_queue_us": 2,
        "begin_us": 3,
        "body_us": 4,
        "commit_us": 5,
        "worker_return_us": 6,
        "total_us": 7,
        "success": True,
    }


def test_239_phase_mode_is_bounded_and_feature_only(tmp_path: Path) -> None:
    assert PUBLICATION_PHASE_SAMPLES == 60
    assert _qualification_wal_autocheckpoint_pages("0") == 0
    assert _qualification_wal_autocheckpoint_pages("100000") == 100000
    for invalid in ("-1", "100001", "1.5", "secret"):
        with pytest.raises(argparse.ArgumentTypeError):
            _qualification_wal_autocheckpoint_pages(invalid)
    with pytest.raises(ValueError, match="benchmark fixture"):
        run_qualification(
            binary=Path("/not/a/candidate"), diagnose_publication_phases=True
        )
    with pytest.raises(ValueError, match="do not run the benchmark corpus"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            config_fixture=BENCHMARK_FIXTURE,
            benchmark_samples=30,
            diagnose_publication_phases=True,
        )
    phase_tmpfs = run_qualification(
        binary=Path("/not/a/candidate"),
        config_fixture=BENCHMARK_FIXTURE,
        diagnose_publication_phases=True,
        diagnostic_database_dir=tmp_path,
    )
    assert phase_tmpfs["schema_version"] == SCHEMA_V2
    with pytest.raises(ValueError, match="publication-phase or publication-storage"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            diagnostic_database_dir=tmp_path,
        )


def test_m008_runner_requires_isolated_phase_and_projects_server_toggle(
    tmp_path: Path,
) -> None:
    candidate_environment = _persist_journal_server_environment(
        {"PATH": "/bin"}, "candidate", True
    )
    backup_environment = _persist_journal_read_only_environment(candidate_environment)
    assert backup_environment == {"PATH": "/bin"}
    assert candidate_environment["EGGPOOL_QUALIFICATION_PERSIST_JOURNAL"] == "1"
    assert candidate_environment["EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION"] == "1"
    assert (
        _persist_journal_server_environment({}, "control")[
            "EGGPOOL_QUALIFICATION_PERSIST_JOURNAL"
        ]
        == "0"
    )
    assert (
        _persist_journal_server_environment({}, "candidate")[
            "EGGPOOL_QUALIFICATION_PERSIST_JOURNAL"
        ]
        == "1"
    )
    assert (
        _persist_journal_server_environment({}, "candidate", True)[
            "EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION"
        ]
        == "1"
    )
    with pytest.raises(ValueError, match="publication phase diagnostics"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            qualification_persist_journal_mode="candidate",
            diagnostic_database_dir=tmp_path,
        )
    with pytest.raises(ValueError, match="diagnostic-database-dir"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            config_fixture=BENCHMARK_FIXTURE,
            diagnose_publication_phases=True,
            qualification_persist_journal_mode="candidate",
        )
    with pytest.raises(ValueError, match="M007 and M008"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            config_fixture=BENCHMARK_FIXTURE,
            diagnose_publication_phases=True,
            qualification_dedicated_checkpointer_mode="control",
            qualification_persist_journal_mode="control",
            diagnostic_database_dir=tmp_path,
        )


def test_m008_worker_io_attribution_is_bounded_and_differenced() -> None:
    before = {
        "database_qualification": {
            "worker_io_attribution": {
                "enabled": True,
                "failed": False,
                "histogram_upper_bounds_bytes": [
                    0,
                    4096,
                    16384,
                    65536,
                    262144,
                    1048576,
                    4194304,
                    None,
                ],
                "publication": {
                    "count": 0,
                    "sum_write_bytes": 0,
                    "max_write_bytes": 0,
                    "histogram": [0] * 8,
                },
                "finalization": {
                    "count": 0,
                    "sum_write_bytes": 0,
                    "max_write_bytes": 0,
                    "histogram": [0] * 8,
                },
                "other": {
                    "count": 2,
                    "sum_write_bytes": 8,
                    "max_write_bytes": 4,
                    "histogram": [0, 2, 0, 0, 0, 0, 0, 0],
                },
            }
        }
    }
    after = json.loads(json.dumps(before))
    after["database_qualification"]["worker_io_attribution"]["publication"] = {
        "count": 60,
        "sum_write_bytes": 600,
        "max_write_bytes": 20,
        "histogram": [0, 60, 0, 0, 0, 0, 0, 0],
    }
    after["database_qualification"]["worker_io_attribution"]["finalization"] = {
        "count": 60,
        "sum_write_bytes": 300,
        "max_write_bytes": 12,
        "histogram": [0, 60, 0, 0, 0, 0, 0, 0],
    }
    result = _worker_io_attribution_deltas(
        _qualification_worker_io_attribution(before),
        _qualification_worker_io_attribution(after),
    )
    assert result["publication"]["count"] == 60
    assert result["publication"]["sum_write_bytes"] == 600
    assert result["finalization"]["count"] == 60
    assert result["finalization"]["max_write_bytes_upper_bound"] == 4096


def test_m008_sqlite_integrity_checks_are_read_only_and_fail_on_foreign_key_rows(
    tmp_path: Path,
) -> None:
    database = tmp_path / "integrity.sqlite3"
    with sqlite3.connect(database) as connection:
        connection.execute("PRAGMA foreign_keys = ON")
        connection.execute("CREATE TABLE parent (id INTEGER PRIMARY KEY)")
        connection.execute(
            "CREATE TABLE child (parent_id INTEGER REFERENCES parent(id))"
        )
        connection.execute("INSERT INTO parent VALUES (1)")
        connection.execute("INSERT INTO child VALUES (1)")
    assert _sqlite_integrity_checks(database) == {
        "quick_check": "ok",
        "foreign_key_violations": 0,
    }
    with sqlite3.connect(database) as connection:
        connection.execute("PRAGMA foreign_keys = OFF")
        connection.execute("INSERT INTO child VALUES (2)")
    with pytest.raises(QualificationError, match="foreign_key_check"):
        _sqlite_integrity_checks(database)


def _maintenance_runtime(
    maintenance: dict[str, object] | None,
) -> dict[str, object]:
    snapshot: dict[str, object] = {
        "schema_version": "sqlite-db-phase.v1",
        "collector_capacity": 256,
        "effective": {
            "journal_mode": "wal",
            "synchronous": "NORMAL",
            "page_size": 4096,
            "wal_autocheckpoint_pages": 1000,
        },
        "latest_record_seq": 4,
        "records": [],
    }
    if maintenance is not None:
        snapshot["checkpoint_maintenance"] = maintenance
    return {"database_qualification": snapshot}


def _maintenance_projection(
    soft: int = 256,
    not_due: int = 0,
    gate_busy: int = 0,
    below: int = 0,
    checkpointed: int = 0,
    failures: int = 0,
    log_frames: int = 0,
    checkpointed_frames: int = 0,
) -> dict[str, object]:
    return {
        "soft_threshold_frames": soft,
        "not_due": not_due,
        "gate_busy": gate_busy,
        "below_threshold": below,
        "checkpointed": checkpointed,
        "failures": failures,
        "last_log_frames": log_frames,
        "last_checkpointed_frames": checkpointed_frames,
    }


def test_m001_checkpoint_tuning_bounds_and_maintenance_projection() -> None:
    assert _qualification_checkpoint_interval_s("1") == 1.0
    assert _qualification_checkpoint_interval_s("3600") == 3600.0
    for invalid in ("0", "0.5", "3600.5", "-4", "secret"):
        with pytest.raises(argparse.ArgumentTypeError):
            _qualification_checkpoint_interval_s(invalid)
    assert _qualification_checkpoint_soft_frames("1") == 1
    assert _qualification_checkpoint_soft_frames("1000") == 1000
    for invalid in ("0", "1001", "1.5", "secret"):
        with pytest.raises(argparse.ArgumentTypeError):
            _qualification_checkpoint_soft_frames(invalid)
    with pytest.raises(ValueError, match="phase diagnostics"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            qualification_checkpoint_interval_s=5.0,
        )
    with pytest.raises(ValueError, match="phase diagnostics"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            qualification_checkpoint_soft_frames=128,
        )
    with pytest.raises(ValueError, match="phase diagnostics"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            diagnose_checkpoint_maintenance=True,
        )
    # Older builds omit the additive projection; historical artifacts parse.
    assert _qualification_checkpoint_maintenance(_maintenance_runtime(None)) is None
    parsed = _qualification_checkpoint_maintenance(
        _maintenance_runtime(_maintenance_projection(soft=128, below=3))
    )
    assert parsed is not None
    assert parsed["soft_threshold_frames"] == 128
    assert parsed["below_threshold"] == 3
    broken = _maintenance_projection()
    broken["failures"] = -1
    with pytest.raises(QualificationError, match="not scalar"):
        _qualification_checkpoint_maintenance(_maintenance_runtime(broken))
    unbounded = _maintenance_projection(soft=5000)
    with pytest.raises(QualificationError, match="soft threshold"):
        _qualification_checkpoint_maintenance(_maintenance_runtime(unbounded))
    baseline = _maintenance_projection(soft=128, below=3, gate_busy=1)
    final = _maintenance_projection(
        soft=128,
        below=5,
        gate_busy=1,
        checkpointed=2,
        log_frames=300,
        checkpointed_frames=290,
    )
    deltas = _checkpoint_maintenance_deltas(baseline, final)
    assert deltas is not None
    assert deltas["below_threshold_delta"] == 2
    assert deltas["checkpointed_delta"] == 2
    assert deltas["gate_busy_delta"] == 0
    assert deltas["last_log_frames"] == 300
    assert deltas["last_checkpointed_frames"] == 290
    assert _checkpoint_maintenance_deltas(None, final) is None
    assert "sql" not in json.dumps(deltas).lower()


def _m007_runtime(enabled: bool) -> dict[str, object]:
    dedicated: dict[str, object] = {
        "enabled": enabled,
        "primary_wal_autocheckpoint_pages": 1000,
        "dedicated_journal_mode": "wal" if enabled else None,
        "dedicated_synchronous": "NORMAL" if enabled else None,
        "dedicated_wal_autocheckpoint_pages": 0 if enabled else None,
        "event_wakes": 10,
        "noop_observations": 3,
        "passive_attempts": 2,
        "passive_progress": 2,
        "passive_completed": 2,
        "busy_or_incomplete": 0,
        "failures": 0,
        "max_log_frames": 512,
        "max_checkpointed_frames": 512,
        "last_log_frames": 32,
        "last_checkpointed_frames": 32,
        "elapsed_count": 3,
        "elapsed_max_us": 500,
        "elapsed_p95_upper_bound_us": 1000,
        "close_result": None,
        "process_thread_count": 8,
    }
    return {"database_qualification": {"dedicated_checkpointer": dedicated}}


def test_m007_feature_projection_and_same_binary_mode_validation() -> None:
    control = _qualification_dedicated_checkpointer(_m007_runtime(False), enabled=False)
    candidate = _qualification_dedicated_checkpointer(_m007_runtime(True), enabled=True)
    deltas = _dedicated_checkpointer_deltas(control, candidate)
    assert deltas["passive_progress"] == 0
    assert deltas["maximum_log_frames"] == 512
    assert deltas["last_checkpointed_frames"] == 32
    with pytest.raises(QualificationError, match="toggle"):
        _qualification_dedicated_checkpointer(_m007_runtime(False), enabled=True)
    with pytest.raises(ValueError, match="publication phase"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            qualification_dedicated_checkpointer_mode="control",
        )
    with pytest.raises(ValueError, match="candidate topology"):
        run_qualification(
            binary=Path("/not/a/candidate"),
            config_fixture=BENCHMARK_FIXTURE,
            diagnose_publication_phases=True,
            qualification_dedicated_checkpointer_mode="control",
            diagnose_dedicated_checkpointer_steady_state=True,
        )


def test_239_phase_records_correlate_exactly_and_remain_scalar_only() -> None:
    records: list[dict[str, object]] = []
    for request in range(1, PUBLICATION_PHASE_SAMPLES + 1):
        records.append(_qualification_record(request * 2 - 1, "publication"))
        records.append(_qualification_record(request * 2, "finalization"))
    runtime = {
        "database_qualification": {
            "schema_version": "sqlite-db-phase.v1",
            "collector_capacity": 256,
            "effective": {
                "journal_mode": "wal",
                "synchronous": "NORMAL",
                "page_size": 4096,
                "wal_autocheckpoint_pages": 777,
            },
            "latest_record_seq": 120,
            "records": records,
        }
    }
    snapshot = _qualification_database_snapshot(runtime)
    assert snapshot["effective"]["wal_autocheckpoint_pages"] == 777
    retained = _qualification_records_after(runtime, 0)
    run = {
        "slowest_five": [
            {
                "sequence": sequence,
                "pre_provider_ms": 10,
                "provider_service_ms": 1,
                "post_provider_ttft_ms": 2,
                "total_ms": 13,
                "wal_checkpoint_sequence_changed": sequence == 60,
            }
            for sequence in range(60, 55, -1)
        ]
    }
    correlated = _correlate_transaction_phases(run, retained, PUBLICATION_PHASE_SAMPLES)
    assert correlated["foreground_record_count"] == 120
    assert correlated["publication_phase_summary"]["sample_count"] == 60
    assert correlated["finalization_phase_summary"]["sample_count"] == 60
    assert len(correlated["slowest_five_correlated"]) == 5
    assert correlated["slowest_five_correlated"][0]["request_sequence"] == 60
    payload = json.dumps(correlated, sort_keys=True)
    assert "p99" not in payload
    assert "sql" not in payload.lower()
    assert "request_id" not in payload
    assert "secret" not in payload


def test_239_phase_records_reject_missing_or_duplicate_foreground_records() -> None:
    records = [
        _qualification_record(1, "publication"),
        _qualification_record(2, "finalization"),
    ]
    run = {"slowest_five": []}
    with pytest.raises(QualificationError, match="exactly one publication"):
        _correlate_transaction_phases(run, records, PUBLICATION_PHASE_SAMPLES)
    records = [
        _qualification_record(1, "publication"),
        _qualification_record(1, "finalization"),
    ]
    runtime = {
        "database_qualification": {
            "effective": {
                "journal_mode": "wal",
                "synchronous": "NORMAL",
                "page_size": 4096,
                "wal_autocheckpoint_pages": 1000,
            },
            "latest_record_seq": 1,
            "records": records,
        }
    }
    with pytest.raises(QualificationError, match="ordered"):
        _qualification_records_after(runtime, 0)


def test_238_runtime_task_snapshot_is_fixed_name_and_scalar_only() -> None:
    value = {
        "background_tasks": [
            {"name": "checkpoint", "tick_count": 2, "in_tick": False},
            {"name": "metrics_flush", "tick_count": 1, "in_tick": True},
            {"name": "secret-task", "tick_count": 99, "in_tick": False},
        ]
    }
    snapshot = _runtime_task_snapshot(value)
    assert snapshot == {
        "checkpoint": {"tick_count": 2, "in_tick": False},
        "metrics_flush": {"tick_count": 1, "in_tick": True},
    }
    deltas = _task_tick_deltas(
        snapshot,
        {
            "checkpoint": {"tick_count": 3, "in_tick": False},
            "metrics_flush": {"tick_count": 1, "in_tick": False},
        },
    )
    assert deltas["checkpoint"]["tick_count_delta"] == 1
    assert deltas["metrics_flush"]["tick_count_delta"] == 0
    assert "secret-task" not in json.dumps(deltas)


def test_238_wal_snapshot_is_bounded_and_invalid_headers_are_unavailable(
    tmp_path: Path,
) -> None:
    database = tmp_path / "usage.sqlite3"
    wal = tmp_path / "usage.sqlite3-wal"
    shm = tmp_path / "usage.sqlite3-shm"
    database.write_bytes(b"db")
    shm.write_bytes(b"shm")
    wal.write_bytes(b"short")
    invalid = _wal_snapshot(database)
    assert invalid["database_bytes"] == 2
    assert invalid["wal_bytes"] == 5
    assert invalid["shm_bytes"] == 3
    assert invalid["wal_page_size"] is None
    assert invalid["wal_checkpoint_sequence"] is None

    header = bytearray(32)
    header[:4] = b"\x37\x7f\x06\x82"
    header[8:12] = (4096).to_bytes(4, "big")
    header[12:16] = (7).to_bytes(4, "big")
    wal.write_bytes(header + b"ignored beyond fixed header")
    valid = _wal_snapshot(database)
    assert valid["wal_page_size"] == 4096
    assert valid["wal_checkpoint_sequence"] == 7


def test_238_diagnostic_summary_retains_wal_scalars_without_p99() -> None:
    samples = [
        DiagnosticSample(
            sequence=1,
            pre_provider_ms=10,
            provider_service_ms=1,
            post_provider_ttft_ms=1,
            client_body_ms=1,
            total_ms=13,
            timed_out=False,
            http_status=200,
            last_phase="completed",
            wal_bytes_before=100,
            wal_bytes_after=120,
            wal_bytes_delta=20,
            wal_checkpoint_sequence_before=1,
            wal_checkpoint_sequence_after=2,
            wal_checkpoint_sequence_changed=True,
        ),
        DiagnosticSample(
            sequence=2,
            pre_provider_ms=2,
            provider_service_ms=1,
            post_provider_ttft_ms=1,
            client_body_ms=1,
            total_ms=5,
            timed_out=False,
            http_status=200,
            last_phase="completed",
            wal_bytes_before=120,
            wal_bytes_after=120,
            wal_bytes_delta=0,
            wal_checkpoint_sequence_before=2,
            wal_checkpoint_sequence_after=2,
            wal_checkpoint_sequence_changed=False,
        ),
    ]
    summary = _diagnostic_phase_summary(samples, include_wal=True)
    assert summary["wal_checkpoint_sequence_change_count"] == 1
    assert summary["maximum_total_ms_with_checkpoint_sequence_change"] == 13
    assert summary["maximum_total_ms_without_checkpoint_sequence_change"] == 5
    assert summary["slowest_five"][0]["wal_bytes_delta"] == 20
    payload = json.dumps(summary, sort_keys=True)
    assert "p99" not in payload
    assert "usage.sqlite3" not in payload


def test_measurement_http_timeout_preserves_long_latency_observations(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    observed: dict[str, float] = {}

    class Response:
        status = 200

        def __enter__(self) -> Response:
            return self

        def __exit__(self, *_args: object) -> None:
            return None

        def read(self, _limit: int = -1) -> bytes:
            if not getattr(self, "_read_once", False):
                self._read_once = True
                return b"o"
            return b"k"

    def fake_urlopen(_request: object, *, timeout: float) -> Response:
        observed["timeout"] = timeout
        return Response()

    monkeypatch.setattr(
        "scripts.qualification_sbc.urllib.request.urlopen", fake_urlopen
    )
    status, body, _elapsed_ms, _ttft_ms = _timed_http("http://127.0.0.1/test")

    assert status == 200
    assert body == b"ok"
    assert observed["timeout"] == MEASUREMENT_HTTP_TIMEOUT
    assert MEASUREMENT_HTTP_TIMEOUT > 5.0


def test_m007_toggle_is_scoped_to_server_environment() -> None:
    base = {"PATH": "/usr/bin"}

    control = _dedicated_checkpointer_server_environment(base, "control")
    candidate = _dedicated_checkpointer_server_environment(base, "candidate")
    ordinary = _dedicated_checkpointer_server_environment(base, None)

    assert control["EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER"] == "0"
    assert candidate["EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER"] == "1"
    assert "EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER" not in ordinary
    assert "EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER" not in base


def test_m007_close_marker_is_found_in_server_output_stream() -> None:
    marker = "INFO M007 dedicated checkpointer close complete success=true"

    assert _dedicated_checkpointer_close_succeeded(marker)
    assert not _dedicated_checkpointer_close_succeeded(
        "INFO M007 dedicated checkpointer close complete success=false"
    )
    assert not _dedicated_checkpointer_close_succeeded("server stopped")


def test_m007_candidate_disposition_requires_all_qualification_gates() -> None:
    passing = {"candidate_phase_gates": {"latency": True, "wal": True}}
    assert _m007_candidate_gates_pass(passing)
    assert not _m007_candidate_gates_pass(
        {"candidate_phase_gates": {"latency": True, "wal": False}}
    )
    assert not _m007_candidate_gates_pass(
        {
            "candidate_phase_gates": {"latency": True},
            "steady_state_300_requests": {"gates": {"convergence": False}},
        }
    )
    assert not _m007_candidate_gates_pass({})
