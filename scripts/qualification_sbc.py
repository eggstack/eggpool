"""Run bounded SBC qualification on a physical Linux aarch64 SBC.

The runner uses a private temporary root and a loopback-only provider. It
records only bounded, scalar evidence; process output, request bodies,
credentials, hostnames, addresses, and full environment values are excluded.

Usage::

    uv run python scripts/qualification_sbc.py \
        --binary rust/target/release/eggpool \
        --output artifacts/qualification/008-run.json

Extended attribution examples (each invocation is one independent matrix cell)::

    TMPDIR=/mnt/qualification-ssd uv run python scripts/qualification_sbc.py \
        --binary rust/target/release/eggpool \
        --config-fixture tests/tooling/fixtures/qualification/sbc-benchmark.toml \
        --benchmark-samples 30 --concurrency-workers 4 \
        --concurrency-requests 1000 --benchmark-principals 5 \
        --benchmark-budget-mode user-global \
        --output artifacts/qualification/m001-ssd-c4-u5-user-global-1.json

    uv run python scripts/qualification_sbc.py \
        --binary rust/target/release/eggpool \
        --config-fixture tests/tooling/fixtures/qualification/sbc-benchmark.toml \
        --benchmark-samples 30 --concurrency-workers 4 \
        --concurrency-requests 1000 --benchmark-principals 5 \
        --benchmark-budget-mode user-global \
        --competing-io-mib-per-second 1 --competing-io-max-mib 128 \
        --output artifacts/qualification/m001-mmc-competing-c4-u5-user-global-1.json

The synthetic user count is a configured account count; requests are round-robin
authenticated across those personal tokens. The runner records only aggregate
counts and sanitized mount classes. p99 is emitted only with at least 1000
concurrent request observations. Competing writes have explicit rate and total
volume caps and run only during the concurrent batch.

`observed_peak_open_streams` is the loopback fixture's own paced-stream
counter, not a server-side connection count: the fixture records how many paced
streams it is serving at once, so the figure describes the workload the runner
generated. The stabilization window each wait used is recorded as
`repeated_run_stability.stabilization_seconds` on a report whose benchmark
stability summary is written, and on a failure report; it defaults to
`STABILIZATION_SECONDS` and is supplied by `--stabilization-seconds`.

The command is intentionally refused unless Linux/aarch64 and a device-tree
board model are visible. This prevents a hosted ARM VM from being reported as
the mandatory physical SBC evidence.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import http.cookiejar
import json
import os
import platform
import re
import signal
import socket
import sqlite3
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from collections.abc import Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, ClassVar, cast

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_FIXTURE = ROOT / "tests/tooling/fixtures/qualification/sbc.toml"
BENCHMARK_FIXTURE = ROOT / "tests/tooling/fixtures/qualification/sbc-benchmark.toml"
PUBLIC_BENCHMARK_FIXTURE = (
    ROOT / "tests/tooling/fixtures/qualification/sbc-benchmark-public.toml"
)
BENCHMARK_FIXTURES = (BENCHMARK_FIXTURE, PUBLIC_BENCHMARK_FIXTURE)


def _is_benchmark_fixture(path: Path) -> bool:
    """Report whether a config fixture is one of the benchmark fixtures."""
    resolved = path.resolve()
    return any(resolved == fixture.resolve() for fixture in BENCHMARK_FIXTURES)


DEFAULT_OUTPUT = ROOT / "artifacts/qualification/008-run.json"
SCHEMA_V1 = "runtime-q008.v1"
SCHEMA_V2 = "runtime-q008.v2"
SCHEMA_VERSION = SCHEMA_V1
MANIFEST_VERSION = "runtime-q001.v1"
MAX_REASON_BYTES = 768
MAX_HTTP_BODY_BYTES = 128 * 1024
COMMAND_TIMEOUT = 45.0
# Keep measurement requests alive long enough to record multi-second storage
# stalls as latency evidence instead of aborting the run before phase capture.
MEASUREMENT_HTTP_TIMEOUT = 120.0
SAMPLE_SECONDS = 0.20
BENCHMARK_MAX_SAMPLES = 100
BENCHMARK_WARMUPS = 5
CONCURRENCY_BATCH_SIZE = 32
CONCURRENCY_WORKERS = 4
CONCURRENCY_WORKERS_MAX = 1025
CONCURRENCY_REQUESTS_MAX = 4000
P99_MIN_SAMPLES = 1000
PACED_STREAM_FIRST_BYTE_DELAY_MS = 25
PACED_STREAM_DELTA_INTERVAL_MS = 25
PACED_STREAM_DELTA_EVENTS = (
    b"event: response.output_text.delta\n"
    b'data: {"type":"response.output_text.delta","delta":"a"}\n\n',
    b"event: response.output_text.delta\n"
    b'data: {"type":"response.output_text.delta","delta":"b"}\n\n',
    b"event: response.output_text.delta\n"
    b'data: {"type":"response.output_text.delta","delta":"c"}\n\n',
)
PACED_STREAM_TERMINAL_EVENT = (
    b"event: response.completed\n"
    b'data: {"type":"response.completed","response":'
    b'{"id":"q008-stream","status":"completed","usage":'
    b'{"input_tokens":1,"output_tokens":1,"total_tokens":2}}}\n\n'
)
OPEN_STREAM_FIXTURE_SETTLE_TIMEOUT = 5.0
COMPETING_IO_MAX_MIB_PER_SECOND = 4
COMPETING_IO_MAX_MIB = 128
ORDINARY_SERVER_MAX_INITIAL_IO_PRESSURE_PERCENT = 25.0
SYNTHETIC_ADMIN_PASSWORD = "SBC synthetic bootstrap password 123"
STABILIZATION_SECONDS = 3.0
DIAGNOSTIC_MIN_SAMPLES = 10
DIAGNOSTIC_MAX_SAMPLES = 200
PUBLICATION_STORAGE_MIN_SAMPLES = 20
PUBLICATION_STORAGE_MAX_SAMPLES = 200
PUBLICATION_PHASE_SAMPLES = 60
# Qualification-only tuning bounds. The soft threshold must stay at or below
# SQLite's automatic checkpoint ceiling so maintenance precedes the fallback.
QUALIFICATION_CHECKPOINT_INTERVAL_MIN_S = 1.0
QUALIFICATION_CHECKPOINT_INTERVAL_MAX_S = 3600.0
QUALIFICATION_CHECKPOINT_SOFT_MIN_FRAMES = 1
QUALIFICATION_CHECKPOINT_SOFT_MAX_FRAMES = 1000
M007_SOFT_WAL_FRAMES = 256
DIAGNOSTIC_WARMUPS = 5
DIRECT_CONTROL_WARMUPS = 5
DIRECT_CONTROL_SAMPLES = 30
# The phase corpus must remain exactly 60 successful requests even when the
# effective SQLite autocheckpoint produces a multi-second commit tail.
DIAGNOSTIC_TIMEOUT = 30.0
DIAGNOSTIC_SLOWEST_RETAINED = 5
DIAGNOSTIC_FIXTURE_PATH_SUFFIX = "/responses"
WAL_HEADER_BYTES = 32
DIAGNOSTIC_QUIESCENCE_TIMEOUT = 15.0
DIAGNOSTIC_TASK_NAMES = (
    "checkpoint",
    "metrics_flush",
    "catalog_refresh",
    "retention_cleanup",
    "automatic_backup",
)
MODELS = {
    "chat_completions": "q008-chat",
    "responses": "q008-responses",
    "messages": "q008-messages",
}


@dataclass(frozen=True)
class BenchmarkCase:
    """One typed benchmark case: client surface plus terminal expectations.

    The translated case keeps the Responses client surface while requiring
    proof that the loopback fixture observed the Anthropic Messages upstream
    path, so an accidental native Responses route cannot pass as translated.
    """

    key: str
    client_surface: str
    model: str
    streaming: bool
    terminal_marker: bytes | None
    expected_upstream_path: str | None


NATIVE_FINITE_CASE = BenchmarkCase(
    key="native_responses_finite",
    client_surface="responses",
    model=MODELS["responses"],
    streaming=False,
    terminal_marker=None,
    expected_upstream_path=None,
)
NATIVE_STREAMING_CASE = BenchmarkCase(
    key="native_responses_streaming",
    client_surface="responses",
    model=MODELS["responses"],
    streaming=True,
    terminal_marker=b"response.completed",
    expected_upstream_path=None,
)
TRANSLATED_STREAMING_CASE = BenchmarkCase(
    key="translated_responses_to_messages_streaming",
    client_surface="responses",
    model=MODELS["messages"],
    streaming=True,
    terminal_marker=b"response.completed",
    expected_upstream_path="/messages",
)


@dataclass(frozen=True)
class DiagnosticSample:
    """One bounded scalar-only finite-tail diagnostic observation.

    Only sequence numbers and millisecond phase durations are retained.
    Prompts, bodies, headers, credentials, paths, and URLs are never stored.
    """

    sequence: int
    pre_provider_ms: int | None
    provider_service_ms: int | None
    post_provider_ttft_ms: int | None
    client_body_ms: int | None
    total_ms: int
    timed_out: bool
    http_status: int | None
    last_phase: str | None
    wal_bytes_before: int | None = None
    wal_bytes_after: int | None = None
    wal_bytes_delta: int | None = None
    wal_checkpoint_sequence_before: int | None = None
    wal_checkpoint_sequence_after: int | None = None
    wal_checkpoint_sequence_changed: bool | None = None


class QualificationError(RuntimeError):
    """A mandatory SBC qualification observation failed."""


@dataclass(frozen=True)
class CommandResult:
    """Secret-free result for one bounded child-process command."""

    command_id: str
    argv: tuple[str, ...]
    returncode: int | None
    timed_out: bool
    duration_ms: int
    reason: str

    @property
    def status(self) -> str:
        if self.timed_out:
            return "timeout"
        if self.returncode is None:
            return "infrastructure-error"
        return "pass" if self.returncode == 0 else "fail"

    def as_dict(self, root: Path, binary: Path, database: Path) -> dict[str, Any]:
        command: list[str] = []
        for value in self.argv:
            text = str(value).replace(str(root), "<TEMP_ROOT>")
            text = text.replace(str(binary), "<CANDIDATE>")
            command.append(text)
        return {
            "id": self.command_id,
            "command": command,
            "status": self.status,
            "returncode": self.returncode,
            "timed_out": self.timed_out,
            "duration_ms": self.duration_ms,
            "reason": bounded(self.reason.replace(str(database), "<DATABASE>")),
        }


def bounded(value: str) -> str:
    """Keep diagnostics small and remove common secret-shaped values."""
    text = " ".join(value.replace("\x00", " ").split())
    text = re.sub(r"(?i)bearer\s+\S+", "Bearer <redacted>", text)
    text = re.sub(
        r"(?i)(api[_-]?key|token|password|secret)=\S+", r"\1=<redacted>", text
    )
    text = re.sub(r"\bsk-[A-Za-z0-9_-]+", "<redacted>", text)
    text = re.sub(r"\bepk1_[A-Za-z0-9_-]+", "<redacted>", text)
    text = re.sub(r"https?://[^\s/@:]+:[^\s/@]+@", "<url-credentials>@", text)
    return text.encode("utf-8", "replace")[:MAX_REASON_BYTES].decode("utf-8", "replace")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _repository_commit() -> str:
    try:
        result = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return "unavailable"
    value = result.stdout.strip()
    return value if re.fullmatch(r"[0-9a-f]{40}", value) else "unavailable"


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


def _read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8", errors="replace").strip("\x00\n ")
    except OSError:
        return None


def _os_release() -> dict[str, str]:
    values: dict[str, str] = {}
    text = _read_text(Path("/etc/os-release")) or ""
    for line in text.splitlines():
        key, separator, value = line.partition("=")
        if separator and key in {"NAME", "VERSION_ID", "PRETTY_NAME"}:
            values[key] = value.strip('"')[:128]
    return values


def _root_mount_source() -> str | None:
    """Return the sanitized source device for the root filesystem."""
    mounts = _read_text(Path("/proc/mounts")) or ""
    for line in mounts.splitlines():
        fields = line.split()
        if len(fields) >= 3 and fields[1] == "/":
            return fields[0]
    return None


def _root_block_device(source: str | None) -> str | None:
    """Resolve a partition source to its parent block-device name."""
    if not source or not source.startswith("/dev/"):
        return None
    name = Path(source).name
    for pattern in (r"^(mmcblk\d+)p\d+$", r"^(nvme\d+n\d+)p\d+$"):
        match = re.match(pattern, name)
        if match:
            return match.group(1)
    match = re.match(r"^([a-z]+)\d+$", name)
    return match.group(1) if match else name


def _storage_device_class(device: str | None) -> str | None:
    """Return a non-identifying class for a root block device."""
    if not device:
        return None
    if device.startswith("mmcblk"):
        return "mmc"
    if device.startswith("nvme"):
        return "nvme"
    if device.startswith("sd"):
        return "scsi-disk"
    return "block-device"


def _path_storage_metadata(path: Path) -> dict[str, str | None]:
    """Describe the mount holding a qualification path without exposing it."""
    resolved = path.resolve()
    matches: list[tuple[int, str, str]] = []
    mounts = _read_text(Path("/proc/mounts")) or ""
    for line in mounts.splitlines():
        fields = line.split()
        if len(fields) < 3:
            continue
        mountpoint = Path(fields[1].replace("\\040", " "))
        try:
            resolved.relative_to(mountpoint)
        except ValueError:
            continue
        matches.append((len(str(mountpoint)), fields[0], fields[2]))
    if not matches:
        return {
            "filesystem": None,
            "storage_medium_class": None,
            "device_class": None,
        }
    _, source, filesystem = max(matches, key=lambda item: item[0])
    device = _root_block_device(source)
    rotational = (
        _read_text(Path(f"/sys/class/block/{device}/queue/rotational"))
        if device
        else None
    )
    medium = (
        "rotational"
        if rotational == "1"
        else "non-rotational"
        if rotational == "0"
        else "virtual"
        if filesystem in {"tmpfs", "ramfs"}
        else "unavailable"
    )
    return {
        "filesystem": filesystem[:64],
        "storage_medium_class": medium,
        "device_class": _storage_device_class(device),
    }


def host_io_snapshot() -> dict[str, Any]:
    """Read aggregate root-device bytes and Linux I/O pressure, when available."""
    root_device = _root_block_device(_root_mount_source())
    device_stats = (
        _read_text(Path(f"/sys/class/block/{root_device}/stat"))
        if root_device
        else None
    )
    read_bytes = write_bytes = None
    if device_stats:
        fields = device_stats.split()
        if len(fields) >= 7:
            with contextlib.suppress(ValueError):
                read_bytes = int(fields[2]) * 512
                write_bytes = int(fields[6]) * 512
    pressure: dict[str, dict[str, float]] = {}
    pressure_text = _read_text(Path("/proc/pressure/io")) or ""
    for line in pressure_text.splitlines():
        fields = line.split()
        if not fields or fields[0] not in {"some", "full"}:
            continue
        values: dict[str, float] = {}
        for item in fields[1:]:
            key, separator, raw = item.partition("=")
            if separator and key in {"avg10", "avg60", "avg300"}:
                with contextlib.suppress(ValueError):
                    values[key] = float(raw)
        pressure[fields[0]] = values
    return {
        "root_device_read_bytes": read_bytes,
        "root_device_write_bytes": write_bytes,
        "io_pressure": pressure,
    }


def host_io_full_avg10(snapshot: Mapping[str, Any]) -> float | None:
    pressure = snapshot.get("io_pressure")
    if not isinstance(pressure, Mapping):
        return None
    pressure = cast("Mapping[str, Any]", pressure)
    full = pressure.get("full")
    if not isinstance(full, Mapping):
        return None
    full = cast("Mapping[str, Any]", full)
    value = full.get("avg10")
    return float(value) if isinstance(value, (int, float)) else None


def _host_io_delta(
    before: Mapping[str, Any], after: Mapping[str, Any]
) -> dict[str, Any]:
    deltas: dict[str, Any] = {}
    for key in ("root_device_read_bytes", "root_device_write_bytes"):
        start, end = before.get(key), after.get(key)
        deltas[key.removesuffix("_bytes") + "_delta_bytes"] = (
            end - start
            if isinstance(start, int) and isinstance(end, int) and end >= start
            else None
        )
    deltas["io_pressure_before"] = before.get("io_pressure")
    deltas["io_pressure_after"] = after.get("io_pressure")
    return deltas


def board_metadata() -> tuple[dict[str, Any] | None, str | None]:
    """Return board facts, or why physical SBC evidence is unavailable."""
    if platform.system().lower() != "linux":
        return None, "SBC qualification requires Linux on a physical aarch64 SBC"
    architecture = platform.machine().lower()
    if architecture not in {"aarch64", "arm64"}:
        return (
            None,
            "SBC qualification requires aarch64; hosted or translated execution "
            "is refused",
        )
    model = next(
        (
            value
            for value in (
                _read_text(Path("/sys/firmware/devicetree/base/model")),
                _read_text(Path("/proc/device-tree/model")),
            )
            if value
        ),
        None,
    )
    if not model:
        return (
            None,
            "device-tree board model is unavailable; physical SBC evidence "
            "cannot be established",
        )
    mem_total = _read_text(Path("/proc/meminfo")) or ""
    memory_kib = next(
        (
            int(match.group(1))
            for match in re.finditer(r"(?m)^MemTotal:\s+(\d+)\s+kB", mem_total)
        ),
        None,
    )
    frequency_policy = next(
        (
            value
            for value in (
                _read_text(
                    Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
                ),
                _read_text(
                    Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq")
                ),
            )
            if value
        ),
        None,
    )
    governors = _read_text(
        Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
    )
    thermal = _read_text(Path("/sys/class/thermal/thermal_zone0/temp"))
    thermal_celsius = None
    if thermal and thermal.isdigit():
        thermal_celsius = round(int(thermal) / 1000, 1)
    root_source = _root_mount_source()
    root_device = _root_block_device(root_source)
    rotational = (
        _read_text(Path(f"/sys/class/block/{root_device}/queue/rotational"))
        if root_device
        else None
    )
    storage = (
        "rotational"
        if rotational == "1"
        else "non-rotational"
        if rotational == "0"
        else "unavailable"
    )
    filesystem = "unavailable"
    mounts = _read_text(Path("/proc/mounts")) or ""
    for line in mounts.splitlines():
        fields = line.split()
        if len(fields) >= 3 and fields[1] == "/":
            filesystem = fields[2][:64]
            break
    release = _os_release()
    return {
        "board_model": model[:160],
        "soc_cpu_core_count": os.cpu_count(),
        "cpu_frequency_policy": frequency_policy,
        "cpu_governor": governors,
        "ram_bytes": memory_kib * 1024 if memory_kib is not None else None,
        "storage_medium_class": storage,
        "root_storage_device_class": _storage_device_class(root_device),
        "filesystem": filesystem,
        "os": release.get("PRETTY_NAME") or release.get("NAME"),
        "os_version_id": release.get("VERSION_ID"),
        "kernel": platform.release(),
        "architecture": architecture,
        "power_thermal_mode_celsius": thermal_celsius,
        "attestation": "Linux aarch64 plus device-tree board model",
    }, None


def ordinary_server_metadata() -> tuple[dict[str, Any] | None, str | None]:
    """Describe an ordinary Linux host without claiming it is bare metal."""
    if platform.system().lower() != "linux":
        return None, "ordinary-server qualification requires Linux"

    root_source = _root_mount_source()
    root_device = _root_block_device(root_source)
    storage = _path_storage_metadata(Path("/"))
    mem_total = _read_text(Path("/proc/meminfo")) or ""
    memory_kib_match = re.search(r"(?m)^MemTotal:\s+(\d+)\s+kB", mem_total)
    cpu_model = None
    cpu_info = _read_text(Path("/proc/cpuinfo")) or ""
    cpu_match = re.search(r"(?m)^(?:model name|Hardware)\s*:\s*(.+)$", cpu_info)
    if cpu_match:
        cpu_model = cpu_match.group(1).strip()[:160]
    dmi = {
        name: _read_text(Path(f"/sys/devices/virtual/dmi/id/{name}"))
        for name in ("sys_vendor", "product_name", "board_name")
    }
    disk_model = (
        _read_text(Path(f"/sys/class/block/{root_device}/device/model"))
        if root_device
        else None
    )
    mounts = _read_text(Path("/proc/mounts")) or ""
    root_mount_options = None
    for line in mounts.splitlines():
        fields = line.split()
        if len(fields) >= 4 and fields[1] == "/":
            root_mount_options = fields[3][:128]
            break
    try:
        virtualization = subprocess.run(
            ["systemd-detect-virt"],
            capture_output=True,
            text=True,
            timeout=2,
            check=False,
        )
        virtualization_type = (
            "none"
            if virtualization.returncode == 1
            else virtualization.stdout.strip()[:64]
            if virtualization.returncode == 0
            else "unavailable"
        )
    except (OSError, subprocess.TimeoutExpired):
        virtualization_type = "unavailable"
    container_type = (
        _read_text(Path("/run/systemd/container"))
        or ("docker-marker" if Path("/.dockerenv").exists() else None)
        or (
            "container-cgroup"
            if re.search(
                r"(?i)docker|containerd|kubepods|lxc",
                _read_text(Path("/proc/1/cgroup")) or "",
            )
            else "none"
        )
    )
    release = _os_release()
    return {
        "target_class": "ordinary-server",
        "architecture": platform.machine().lower(),
        "kernel": platform.release()[:128],
        "os": release.get("PRETTY_NAME", "unknown"),
        "os_version_id": release.get("VERSION_ID", "unknown"),
        "cpu_model": cpu_model,
        "logical_cpu_count": os.cpu_count(),
        "ram_bytes": int(memory_kib_match.group(1)) * 1024
        if memory_kib_match
        else None,
        "system_vendor": dmi["sys_vendor"],
        "product_name": dmi["product_name"],
        "board_name": dmi["board_name"],
        "root_filesystem": storage["filesystem"],
        "root_storage_medium_class": storage["storage_medium_class"],
        "root_storage_device_class": storage["device_class"],
        "root_storage_device_model": disk_model[:128] if disk_model else None,
        "root_mount_options": root_mount_options,
        "virtualization_type": virtualization_type,
        "container_type": container_type,
        "attestation": (
            "Linux host metadata from procfs, sysfs, DMI and systemd-detect-virt"
        ),
    }, None


class _LoopbackHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    owner: ClassVar[LoopbackProvider]

    def log_message(self, format: str, *_args: object) -> None:  # noqa: A002
        return

    def do_GET(self) -> None:  # noqa: N802
        if self.path == "/models":
            self._respond(
                200,
                json.dumps(
                    {
                        "object": "list",
                        "data": [{"id": model} for model in MODELS.values()],
                    }
                ).encode(),
            )
            return
        self._respond(404, b"not found", "text/plain")

    def do_POST(self) -> None:  # noqa: N802
        diagnostic = self.owner.diagnostic_begin()
        try:
            length = int(self.headers.get("content-length", "0"))
            body = self.rfile.read(min(length, MAX_HTTP_BODY_BYTES))
            delay_ms = self.owner.record(self.path)
            if delay_ms:
                time.sleep(delay_ms / 1000)
            streaming = b'"stream":true' in body.replace(b" ", b"")
            if self.path.endswith("/chat/completions"):
                response = (
                    b'data: {"id":"q008-stream","choices":'
                    b'[{"delta":{"content":"ok"}}]}\n\n'
                    b"data: [DONE]\n\n"
                    if streaming
                    else b'{"id":"q008-chat","object":"chat.completion",'
                    b'"model":"q008-chat",'
                    b'"choices":[{"index":0,"message":{"role":"assistant",'
                    b'"content":"ok"},'
                    b'"finish_reason":"stop"}],"usage":{"prompt_tokens":1,'
                    b'"completion_tokens":1,"total_tokens":2}}'
                )
                self._respond(
                    200,
                    response,
                    "text/event-stream" if streaming else "application/json",
                )
                return
            if self.path.endswith("/responses"):
                response = (
                    b"event: response.output_text.delta\n"
                    b'data: {"type":"response.output_text.delta",'
                    b'"delta":"ok"}\n\n'
                    b"event: response.completed\n"
                    b'data: {"type":"response.completed","response":'
                    b'{"id":"q008-stream",'
                    b'"status":"completed","usage":{"input_tokens":1,'
                    b'"output_tokens":1,'
                    b'"total_tokens":2}}}\n\n'
                    if streaming
                    else b'{"id":"q008-responses","object":"response",'
                    b'"status":"completed",'
                    b'"error":null,'
                    b'"model":"q008-responses","output":[{"type":"message",'
                    b'"id":"msg",'
                    b'"status":"completed","role":"assistant","content":'
                    b'[{"type":"output_text",'
                    b'"text":"ok","annotations":[]}]}],"usage":'
                    b'{"input_tokens":1,"output_tokens":1,"total_tokens":2}}'
                )
                if streaming and self.owner.latency_profile == "paced-stream":
                    self._respond_paced_stream()
                else:
                    self._respond(
                        200,
                        response,
                        "text/event-stream" if streaming else "application/json",
                    )
                return
            if self.path.endswith("/messages"):
                response = (
                    b"event: message_start\n"
                    b'data: {"type":"message_start","message":'
                    b'{"id":"q008-stream"}}\n\n'
                    b"event: content_block_delta\n"
                    b'data: {"type":"content_block_delta","index":0,'
                    b'"delta":{"type":"text_delta","text":"ok"}}\n\n'
                    b"event: message_delta\n"
                    b'data: {"type":"message_delta","delta":'
                    b'{"stop_reason":"end_turn"},'
                    b'"usage":{"input_tokens":1,"output_tokens":1}}\n\n'
                    b"event: message_stop\n"
                    b'data: {"type":"message_stop"}\n\n'
                    if streaming
                    else b'{"id":"q008-messages","type":"message",'
                    b'"role":"assistant",'
                    b'"model":"q008-messages","content":[{"type":"text",'
                    b'"text":"ok"}],'
                    b'"stop_reason":"end_turn","stop_sequence":null,'
                    b'"usage":{"input_tokens":1,"output_tokens":1}}'
                )
                self._respond(
                    200,
                    response,
                    "text/event-stream" if streaming else "application/json",
                )
                return
            self._respond(404, b"not found", "text/plain")
        finally:
            if diagnostic is not None:
                self.owner.diagnostic_end(
                    diagnostic[0], diagnostic[1], time.monotonic_ns()
                )

    def _respond_paced_stream(self) -> None:
        sequence, received_ns = self.owner.paced_stream_begin()
        first_byte_ns = 0
        terminal_ns = 0
        terminal_sent = False
        try:
            # With no content length or chunked encoding, EOF frames this body.
            self.close_connection = True
            self.send_response(200)
            self.send_header("content-type", "text/event-stream")
            self.send_header("connection", "close")
            self.end_headers()
            time.sleep(PACED_STREAM_FIRST_BYTE_DELAY_MS / 1000)
            for index, event in enumerate(PACED_STREAM_DELTA_EVENTS):
                if index:
                    time.sleep(PACED_STREAM_DELTA_INTERVAL_MS / 1000)
                self.wfile.write(event)
                self.wfile.flush()
                if first_byte_ns == 0:
                    first_byte_ns = time.monotonic_ns()
            time.sleep(PACED_STREAM_DELTA_INTERVAL_MS / 1000)
            self.wfile.write(PACED_STREAM_TERMINAL_EVENT)
            self.wfile.flush()
            terminal_ns = time.monotonic_ns()
            terminal_sent = True
        except OSError:
            # A disconnected client is retained only as an integer failure fact.
            pass
        finally:
            self.owner.paced_stream_finish(
                sequence, received_ns, first_byte_ns, terminal_ns, terminal_sent
            )

    def _respond(
        self, status: int, body: bytes, content_type: str = "application/json"
    ) -> None:
        self.send_response(status)
        self.send_header("content-type", content_type)
        self.send_header("content-length", str(len(body)))
        self.send_header("connection", "close")
        self.end_headers()
        self.wfile.write(body)


class LoopbackProvider:
    """Threaded loopback-only provider with fixed-bucket request counters."""

    def __init__(self, latency_profile: str = "instant") -> None:
        if latency_profile not in {"instant", "mixed-0-10-50ms", "paced-stream"}:
            raise ValueError("unknown loopback provider latency profile")
        self.latency_profile = latency_profile
        self.requests = 0
        self._lock = threading.Lock()
        self._diagnostic_condition = threading.Condition(self._lock)
        self._paced_stream_sequence = 0
        self._paced_stream_started = 0
        self._paced_stream_finished = 0
        self._paced_stream_completed = 0
        self._paced_stream_failed = 0
        self._paced_stream_active = 0
        self._paced_stream_peak_active = 0
        self._paced_stream_facts: list[tuple[int, int, int, int]] = []
        self._paced_stream_capacity = DIAGNOSTIC_MAX_SAMPLES
        self._path_counts = {
            "/chat/completions": 0,
            "/responses": 0,
            "/messages": 0,
        }
        self._diagnostic_enabled = False
        self._diagnostic_sequence = 0
        self._diagnostic_timings: list[tuple[int, int, int]] = []
        self._diagnostic_capacity = DIAGNOSTIC_MAX_SAMPLES
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), _LoopbackHandler)
        _LoopbackHandler.owner = self
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def record(self, path: str) -> int:
        """Count one request and return its deterministic synthetic service delay."""
        with self._lock:
            self.requests += 1
            for bucket in self._path_counts:
                if path.endswith(bucket):
                    self._path_counts[bucket] += 1
                    break
            if self.latency_profile == "mixed-0-10-50ms":
                return (0, 0, 0, 10, 10, 50)[(self.requests - 1) % 6]
            return 0

    def begin_paced_stream_batch(self) -> None:
        """Reset bounded per-request facts before one measured batch."""
        with self._diagnostic_condition:
            if self._paced_stream_active:
                raise QualificationError("paced-stream fixture still has open streams")
            self._paced_stream_sequence = 0
            self._paced_stream_started = 0
            self._paced_stream_finished = 0
            self._paced_stream_completed = 0
            self._paced_stream_failed = 0
            self._paced_stream_peak_active = 0
            self._paced_stream_facts = []

    def paced_stream_begin(self) -> tuple[int, int]:
        """Count one open stream and retain no request content."""
        with self._diagnostic_condition:
            self._paced_stream_sequence += 1
            self._paced_stream_started += 1
            self._paced_stream_active += 1
            self._paced_stream_peak_active = max(
                self._paced_stream_peak_active, self._paced_stream_active
            )
            return self._paced_stream_sequence, time.monotonic_ns()

    def paced_stream_finish(
        self,
        sequence: int,
        received_ns: int,
        first_byte_ns: int,
        terminal_ns: int,
        terminal_sent: bool,
    ) -> None:
        """Retain bounded integer timing facts and publish a counted boundary."""
        with self._diagnostic_condition:
            self._paced_stream_finished += 1
            self._paced_stream_completed += int(terminal_sent)
            self._paced_stream_failed += int(not terminal_sent)
            self._paced_stream_active = max(self._paced_stream_active - 1, 0)
            self._paced_stream_facts.append(
                (sequence, received_ns, first_byte_ns, terminal_ns)
            )
            while len(self._paced_stream_facts) > self._paced_stream_capacity:
                self._paced_stream_facts.pop(0)
            self._diagnostic_condition.notify_all()

    def wait_for_paced_streams_settled(self, timeout: float) -> bool:
        """Wait for the fixture's observable open-stream count to reach zero."""
        with self._diagnostic_condition:
            return self._diagnostic_condition.wait_for(
                lambda: self._paced_stream_active == 0, timeout
            )

    def paced_stream_snapshot(self) -> dict[str, int]:
        with self._lock:
            return {
                "started_count": self._paced_stream_started,
                "finished_count": self._paced_stream_finished,
                "completed_count": self._paced_stream_completed,
                "failed_count": self._paced_stream_failed,
                "active_count": self._paced_stream_active,
                "peak_active_streams": self._paced_stream_peak_active,
                "retained_fact_count": len(self._paced_stream_facts),
            }

    def paced_stream_facts(self) -> list[tuple[int, int, int, int]]:
        with self._lock:
            return list(self._paced_stream_facts)

    def path_counts(self) -> dict[str, int]:
        with self._lock:
            return dict(self._path_counts)

    def upstream_count(self, suffix: str) -> int:
        with self._lock:
            return int(self._path_counts.get(suffix, 0))

    def start_diagnostic(self, capacity: int = DIAGNOSTIC_MAX_SAMPLES) -> None:
        """Enable bounded provider-boundary timing for one diagnostic batch.

        Only integer sequence numbers and monotonic-nanosecond timestamps are
        retained. Bodies, paths, headers, credentials, and URLs are never
        stored.
        """
        with self._lock:
            self._diagnostic_enabled = True
            self._diagnostic_sequence = 0
            self._diagnostic_timings = []
            self._diagnostic_capacity = max(1, min(capacity, DIAGNOSTIC_MAX_SAMPLES))

    def stop_diagnostic(self) -> None:
        with self._lock:
            self._diagnostic_enabled = False

    def diagnostic_begin(self) -> tuple[int, int] | None:
        """Assign a diagnostic sequence number and receive timestamp, if armed."""
        with self._lock:
            if not self._diagnostic_enabled:
                return None
            self._diagnostic_sequence += 1
            return (self._diagnostic_sequence, time.monotonic_ns())

    def diagnostic_end(self, sequence: int, received_ns: int, finished_ns: int) -> None:
        """Retain one bounded timing tuple of integers only."""
        with self._diagnostic_condition:
            if not self._diagnostic_enabled:
                return
            self._diagnostic_timings.append((sequence, received_ns, finished_ns))
            while len(self._diagnostic_timings) > self._diagnostic_capacity:
                self._diagnostic_timings.pop(0)
            self._diagnostic_condition.notify_all()

    def wait_for_diagnostic_count(self, count: int, timeout: float) -> bool:
        """Wait for an observable fixture boundary, bounded by ``timeout``."""
        with self._diagnostic_condition:
            return self._diagnostic_condition.wait_for(
                lambda: len(self._diagnostic_timings) >= count, timeout
            )

    def diagnostic_timings(self) -> list[tuple[int, int, int]]:
        with self._lock:
            return list(self._diagnostic_timings)

    def diagnostic_timing_count(self) -> int:
        with self._lock:
            return len(self._diagnostic_timings)

    @property
    def base_url(self) -> str:
        return f"http://127.0.0.1:{self.server.server_port}"

    def __enter__(self) -> LoopbackProvider:
        self.thread.start()
        return self

    def __exit__(self, *_args: object) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)


def _http(
    url: str,
    *,
    method: str = "GET",
    body: bytes | None = None,
    headers: Mapping[str, str] | None = None,
    timeout: float = 5.0,
) -> tuple[int, bytes]:
    request = urllib.request.Request(
        url, data=body, headers=dict(headers or {}), method=method
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            return response.status, response.read(MAX_HTTP_BODY_BYTES)
    except urllib.error.HTTPError as error:
        return error.code, error.read(MAX_HTTP_BODY_BYTES)


def _timed_http(
    url: str,
    *,
    method: str = "GET",
    body: bytes | None = None,
    headers: Mapping[str, str] | None = None,
    timeout: float = MEASUREMENT_HTTP_TIMEOUT,
) -> tuple[int, bytes, int, int | None]:
    """Return a bounded response plus total and first-byte timings."""
    request = urllib.request.Request(
        url, data=body, headers=dict(headers or {}), method=method
    )
    started = time.monotonic()
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            first = response.read(1)
            ttft_ms = round((time.monotonic() - started) * 1000) if first else None
            body_value = first + response.read(MAX_HTTP_BODY_BYTES - len(first))
            return (
                response.status,
                body_value,
                round((time.monotonic() - started) * 1000),
                ttft_ms,
            )
    except urllib.error.HTTPError as error:
        return (
            error.code,
            error.read(MAX_HTTP_BODY_BYTES),
            round((time.monotonic() - started) * 1000),
            None,
        )


def _safe_http_error_class(body: bytes) -> str:
    """Classify a client-visible error without retaining its text."""
    lowered = body[:MAX_HTTP_BODY_BYTES].decode("utf-8", errors="ignore").lower()
    if "not enforceable" in lowered or "cannot be proven" in lowered:
        return "budget-not-enforceable"
    if "budget limit reached" in lowered:
        return "budget-exceeded"
    if "budget" in lowered or "limit reached" in lowered:
        return "budget-other"
    if "admission" in lowered or "backpressure" in lowered or "capacity" in lowered:
        return "admission"
    if "model" in lowered and ("forbidden" in lowered or "not allowed" in lowered):
        return "model-policy"
    if "authentication" in lowered or "unauthorized" in lowered:
        return "authentication"
    return "unclassified"


def _qualification_budget_rule_counts(database: Path) -> str:
    """Return only rule-row counts from the disposable qualification database."""
    try:
        with sqlite3.connect(f"file:{database}?mode=ro", uri=True, timeout=1) as db:
            users = int(
                db.execute("SELECT count(*) FROM user_budget_rules").fetchone()[0]
            )
            instance = int(
                db.execute("SELECT count(*) FROM instance_budget_rules").fetchone()[0]
            )
    except (OSError, sqlite3.Error, TypeError, ValueError):
        return "rules=unavailable"
    return f"user_rules={users},instance_rules={instance}"


def _run(
    command_id: str,
    argv: Sequence[str],
    *,
    env: Mapping[str, str],
    timeout: float,
    input_text: str | None = None,
) -> CommandResult:
    started = time.monotonic()
    try:
        result = subprocess.run(
            list(argv),
            cwd=ROOT,
            env=dict(env),
            input=input_text,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
            start_new_session=True,
        )
    except subprocess.TimeoutExpired as error:
        return CommandResult(
            command_id,
            tuple(str(item) for item in argv),
            None,
            True,
            round((time.monotonic() - started) * 1000),
            str(error),
        )
    except OSError as error:
        return CommandResult(
            command_id,
            tuple(str(item) for item in argv),
            None,
            False,
            round((time.monotonic() - started) * 1000),
            f"command could not start: {type(error).__name__}",
        )
    return CommandResult(
        command_id,
        tuple(str(item) for item in argv),
        result.returncode,
        False,
        round((time.monotonic() - started) * 1000),
        result.stderr or result.stdout,
    )


def _command(
    command_id: str,
    binary: Path,
    config: Path,
    env: Mapping[str, str],
    args: Sequence[str],
    timeout: float,
    input_text: str | None = None,
) -> CommandResult:
    return _run(
        command_id,
        (str(binary), "--config", str(config), *args),
        env=env,
        timeout=timeout,
        input_text=input_text,
    )


def _wait_ready(process: subprocess.Popen[str], url: str, timeout: float) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise QualificationError(
                f"candidate exited during startup with code {process.returncode}"
            )
        try:
            status, _ = _http(url, timeout=1)
            if status == 200:
                return
        except OSError:
            pass
        time.sleep(0.1)
    raise QualificationError("candidate readiness timed out")


def _stop(process: subprocess.Popen[str] | None, timeout: float) -> int | None:
    if process is None or process.poll() is not None:
        return None if process is None else process.returncode
    try:
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(timeout=timeout)
    except (ProcessLookupError, subprocess.TimeoutExpired):
        if process.poll() is None:
            try:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait(timeout=2)
            except (ProcessLookupError, subprocess.TimeoutExpired):
                return None
    return process.returncode


def _proc_value(pid: int, key: str) -> int | None:
    text = _read_text(Path(f"/proc/{pid}/status")) or ""
    match = re.search(rf"(?m)^{re.escape(key)}:\s+(\d+)\s+kB", text)
    return int(match.group(1)) * 1024 if match else None


def _proc_count(pid: int, key: str) -> int | None:
    text = _read_text(Path(f"/proc/{pid}/status")) or ""
    match = re.search(rf"(?m)^{re.escape(key)}:\s+(\d+)", text)
    return int(match.group(1)) if match else None


def _proc_cpu(pid: int) -> tuple[int, int] | None:
    text = _read_text(Path(f"/proc/{pid}/stat"))
    if not text:
        return None
    fields = text.rsplit(")", 1)[-1].split()
    if len(fields) < 13:
        return None
    return int(fields[11]) + int(fields[12]), int(
        os.sysconf(os.sysconf_names["SC_CLK_TCK"])
    )


def _db_counts(database: Path) -> dict[str, Any]:
    counts: dict[str, Any] = {
        "requests": None,
        "attempts": None,
        "reservations": None,
        "pending_requests": None,
        "active_reservations": None,
        "request_statuses": {},
    }
    if not database.is_file():
        return counts
    try:
        connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True, timeout=2)
        try:
            for table in ("requests", "request_attempts", "reservations"):
                counts[table] = int(
                    connection.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
                )
            counts["attempts"] = counts.pop("request_attempts")
            rows = connection.execute(
                "SELECT status, COUNT(*) FROM requests GROUP BY status"
            ).fetchall()
            counts["request_statuses"] = {
                str(status): int(number) for status, number in rows
            }
            counts["pending_requests"] = counts["request_statuses"].get("pending", 0)
            counts["active_reservations"] = int(
                connection.execute(
                    "SELECT COUNT(*) FROM reservations WHERE status = 'active'"
                ).fetchone()[0]
            )
        finally:
            connection.close()
    except sqlite3.Error:
        counts["read_error"] = True
    return counts


def _sqlite_integrity_checks(database: Path) -> dict[str, Any]:
    """Run read-only SQLite integrity and foreign-key checks after shutdown."""
    try:
        connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True, timeout=2)
        try:
            quick_check = [
                str(row[0]) for row in connection.execute("PRAGMA quick_check")
            ]
            if len(quick_check) != 1 or quick_check[0].lower() != "ok":
                raise QualificationError("SQLite quick_check failed")
            foreign_key_violations = sum(
                1 for _ in connection.execute("PRAGMA foreign_key_check")
            )
            if foreign_key_violations:
                raise QualificationError("SQLite foreign_key_check found violations")
            return {
                "quick_check": "ok",
                "foreign_key_violations": foreign_key_violations,
            }
        finally:
            connection.close()
    except sqlite3.Error as error:
        raise QualificationError("SQLite integrity check could not complete") from error


def _runtime_observations(value: Mapping[str, Any]) -> dict[str, Any]:
    manager = value.get("runtime_manager")
    manager_map: dict[str, Any] = (
        cast("dict[str, Any]", manager) if isinstance(manager, dict) else {}
    )
    active = manager_map.get("active_generation")
    active_map: dict[str, Any] = (
        cast("dict[str, Any]", active) if isinstance(active, dict) else {}
    )
    retiring = manager_map.get("retiring_generations")
    retiring_list: list[Any] = (
        cast("list[Any]", retiring) if isinstance(retiring, list) else []
    )
    tasks = manager_map.get("tasks") or value.get("background_tasks")
    task_list: list[Any] = cast("list[Any]", tasks) if isinstance(tasks, list) else []
    task_maps = [
        cast("dict[str, Any]", task) for task in task_list if isinstance(task, dict)
    ]

    def retiring_sum(key: str) -> int:
        total = 0
        for raw_item in retiring_list:
            if not isinstance(raw_item, dict):
                continue
            item = cast("dict[str, Any]", raw_item)
            number = item.get(key)
            if isinstance(number, int):
                total += number
        return total

    return {
        "runtime_tasks": len(task_list),
        "running_tasks": sum(1 for task in task_maps if task.get("running")),
        "generation_count": 1 + len(retiring_list) if active_map else None,
        "active_generation_id": active_map.get("generation_id"),
        "active_leases": active_map.get("active_leases"),
        "retiring_generations": len(retiring_list) if active_map else None,
        "retiring_leases": retiring_sum("active_leases"),
        "terminal_references": retiring_sum("terminal_references"),
        "finalization_jobs": active_map.get("finalization_active_jobs"),
        "finalization_capacity": active_map.get("finalization_capacity"),
        "wire_flights": manager_map.get("wire_flights"),
    }


def _runtime_task_snapshot(value: Mapping[str, Any]) -> dict[str, dict[str, Any]]:
    """Return only the fixed, database-relevant task scalars."""
    manager = value.get("runtime_manager")
    manager_map: dict[str, Any] = (
        cast("dict[str, Any]", manager) if isinstance(manager, dict) else {}
    )
    tasks = manager_map.get("tasks") or value.get("background_tasks")
    task_list: list[Any] = cast("list[Any]", tasks) if isinstance(tasks, list) else []
    allowed = set(DIAGNOSTIC_TASK_NAMES)
    snapshot: dict[str, dict[str, Any]] = {}
    for raw_task in task_list:
        if not isinstance(raw_task, dict):
            continue
        task = cast("dict[str, Any]", raw_task)
        name = task.get("name")
        if name in allowed:
            snapshot[str(name)] = {
                "tick_count": task.get("tick_count")
                if isinstance(task.get("tick_count"), int)
                else None,
                "in_tick": task.get("in_tick")
                if isinstance(task.get("in_tick"), bool)
                else None,
            }
    return snapshot


def _runtime_json(
    runtime_url: str,
    server_api_key: str = "q008-server-key",
    *,
    session_cookie: str | None = None,
) -> dict[str, Any] | None:
    try:
        headers = (
            {"Cookie": session_cookie}
            if session_cookie is not None
            else {"Authorization": f"Bearer {server_api_key}"}
        )
        status, body = _http(runtime_url, headers=headers)
        if status != 200:
            return None
        value = json.loads(body.decode("utf-8"))
    except (OSError, ValueError):
        return None
    return cast("dict[str, Any]", value) if isinstance(value, dict) else None


def _wait_for_diagnostic_quiescence(
    runtime_url: str,
    *,
    timeout: float = DIAGNOSTIC_QUIESCENCE_TIMEOUT,
    server_api_key: str = "q008-server-key",
    session_cookie: str | None = None,
) -> dict[str, dict[str, Any]]:
    """Wait for startup checkpoint/metrics work and a quiescent task window."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = _runtime_json(
            runtime_url, server_api_key, session_cookie=session_cookie
        )
        tasks = _runtime_task_snapshot(value or {})
        checkpoint = tasks.get("checkpoint")
        metrics_flush = tasks.get("metrics_flush")
        if (
            checkpoint is not None
            and metrics_flush is not None
            and isinstance(checkpoint.get("tick_count"), int)
            and checkpoint["tick_count"] >= 1
            and isinstance(metrics_flush.get("tick_count"), int)
            and metrics_flush["tick_count"] >= 1
            and all(task.get("in_tick") is False for task in tasks.values())
        ):
            return tasks
        time.sleep(0.1)
    raise QualificationError("database task quiescence was not reached")


def _task_tick_deltas(
    before: Mapping[str, Mapping[str, Any]],
    after: Mapping[str, Mapping[str, Any]],
) -> dict[str, dict[str, Any]]:
    result: dict[str, dict[str, Any]] = {}
    for name in DIAGNOSTIC_TASK_NAMES:
        initial = before.get(name)
        final = after.get(name)
        if initial is None and final is None:
            continue
        initial_count = initial.get("tick_count") if initial else None
        final_count = final.get("tick_count") if final else None
        delta = (
            final_count - initial_count
            if isinstance(initial_count, int) and isinstance(final_count, int)
            else None
        )
        result[name] = {
            "baseline_tick_count": initial_count,
            "final_tick_count": final_count,
            "tick_count_delta": delta,
            "final_in_tick": final.get("in_tick") if final else None,
        }
    return result


def _wal_snapshot(database: Path) -> dict[str, Any]:
    """Read bounded WAL/file metadata without opening SQLite or checkpointing."""
    wal = database.with_name(database.name + "-wal")
    shm = database.with_name(database.name + "-shm")
    snapshot: dict[str, Any] = {
        "database_present": database.is_file(),
        "database_bytes": database.stat().st_size if database.is_file() else None,
        "wal_present": wal.is_file(),
        "wal_bytes": wal.stat().st_size if wal.is_file() else None,
        "shm_present": shm.is_file(),
        "shm_bytes": shm.stat().st_size if shm.is_file() else None,
        "wal_page_size": None,
        "wal_checkpoint_sequence": None,
    }
    if not wal.is_file():
        return snapshot
    try:
        with wal.open("rb") as stream:
            header = stream.read(WAL_HEADER_BYTES)
    except OSError:
        return snapshot
    if len(header) < 16 or header[:4] not in {b"\x37\x7f\x06\x82", b"\x37\x7f\x06\x83"}:
        return snapshot
    page_size = int.from_bytes(header[8:12], "big")
    if page_size == 1:
        page_size = 65_536
    if page_size < 512 or page_size > 65_536 or page_size & (page_size - 1):
        return snapshot
    snapshot["wal_page_size"] = page_size
    snapshot["wal_checkpoint_sequence"] = int.from_bytes(header[12:16], "big")
    return snapshot


def _database_file_sizes(database: Path) -> dict[str, int]:
    """Return fixed-name SQLite file sizes without retaining filesystem paths."""
    return {
        name: (path.stat().st_size if path.exists() else 0)
        for name, path in (
            ("database", database),
            ("journal", Path(f"{database}-journal")),
            ("wal", Path(f"{database}-wal")),
            ("shm", Path(f"{database}-shm")),
        )
    }


def resource_sample(
    label: str,
    process: subprocess.Popen[str],
    database: Path,
    runtime_url: str,
    *,
    duration: float = SAMPLE_SECONDS,
    server_api_key: str = "q008-server-key",
    session_cookie: str | None = None,
    include_peak: bool = False,
) -> dict[str, Any]:
    """Capture a bounded procfs/runtime/database snapshot.

    Ordinary Q008 qualification keeps the pre-benchmark shape without
    ``peak_rss_bytes``. Benchmark mode sets ``include_peak`` to capture
    ``VmHWM`` alongside the existing RSS snapshot.
    """
    pid = process.pid
    first = _proc_cpu(pid)
    started = time.monotonic()
    time.sleep(duration)
    second = _proc_cpu(pid)
    elapsed = max(time.monotonic() - started, 0.001)
    cpu_percent = None
    if first and second and first[1] == second[1]:
        cpu_percent = round(max(second[0] - first[0], 0) / first[1] / elapsed * 100, 2)
    runtime_read_error = False
    try:
        _, body = _http(
            runtime_url,
            headers=(
                {"Cookie": session_cookie}
                if session_cookie is not None
                else {"Authorization": f"Bearer {server_api_key}"}
            ),
        )
        runtime_value = json.loads(body.decode("utf-8"))
        runtime = (
            cast("dict[str, Any]", runtime_value)
            if isinstance(runtime_value, dict)
            else {}
        )
    except (OSError, ValueError):
        runtime_read_error = True
        runtime = {}
    db = _db_counts(database)
    fd_count = None
    with contextlib.suppress(OSError):
        fd_count = len(list(Path(f"/proc/{pid}/fd").iterdir()))
    sample = {
        "label": label,
        "sample_window_ms": round(duration * 1000),
        "rss_bytes": _proc_value(pid, "VmRSS"),
        "virtual_bytes": _proc_value(pid, "VmSize"),
        "cpu_percent": cpu_percent,
        "open_fd_count": fd_count,
        "thread_count": _proc_count(pid, "Threads"),
        "db_bytes": database.stat().st_size if database.exists() else 0,
        "wal_bytes": database.with_name(database.name + "-wal").stat().st_size
        if database.with_name(database.name + "-wal").exists()
        else 0,
        "runtime_read_error": runtime_read_error,
        **_runtime_observations(runtime),
        **db,
    }
    if include_peak:
        sample["peak_rss_bytes"] = _proc_value(pid, "VmHWM")
    return sample


def _cadence_scalar(content: str, section: str, key: str) -> str | None:
    """Extract one bounded scalar from a rendered TOML section, if present."""
    section_match = re.search(
        rf"(?ms)^\[{re.escape(section)}\]\s*(.*?)(?=^\[|\Z)", content
    )
    if not section_match:
        return None
    match = re.search(rf"(?m)^{re.escape(key)}\s*=\s*(.+?)\s*$", section_match.group(1))
    if not match:
        return None
    return match.group(1).strip()[:64]


def benchmark_cadence_facts(content: str) -> dict[str, Any]:
    """Record background cadence/enablement scalars for benchmark reports."""
    return {
        "server_access_log": _cadence_scalar(content, "server", "access_log"),
        "server_threads": _cadence_scalar(content, "server", "threads"),
        "database_busy_timeout_ms": _cadence_scalar(
            content, "database", "busy_timeout_ms"
        ),
        "database_wal": _cadence_scalar(content, "database", "wal"),
        "database_synchronous": _cadence_scalar(content, "database", "synchronous"),
        "models_refresh_interval_s": _cadence_scalar(
            content, "models", "refresh_interval_s"
        ),
        "models_startup_refresh": _cadence_scalar(content, "models", "startup_refresh"),
        "model_info_enabled": _cadence_scalar(content, "model_info", "enabled"),
        "model_info_startup_refresh": _cadence_scalar(
            content, "model_info", "startup_refresh"
        ),
        "metrics_write_mode": _cadence_scalar(content, "metrics", "write_mode"),
        "metrics_flush_interval_s": _cadence_scalar(
            content, "metrics", "flush_interval_s"
        ),
        "metrics_aggregate_only": _cadence_scalar(content, "metrics", "aggregate_only"),
        "metrics_max_buffered_events": _cadence_scalar(
            content, "metrics", "max_buffered_events"
        ),
        "metrics_event_loop_lag_enabled": _cadence_scalar(
            content, "metrics", "event_loop_lag_enabled"
        ),
        "metrics_cleanup_interval_s": _cadence_scalar(
            content, "metrics", "cleanup_interval_s"
        ),
        "routing_trace_mode": _cadence_scalar(content, "routing.trace", "mode"),
        "routing_trace_sample_rate": _cadence_scalar(
            content, "routing.trace", "sample_rate"
        ),
        "backup_enabled": _cadence_scalar(content, "backup", "enabled"),
        "backup_interval_s": _cadence_scalar(content, "backup", "interval_s"),
    }


def _percentile(values: Sequence[int], percentile: int) -> int | None:
    """Return a nearest-rank percentile without retaining benchmark samples."""
    if not values:
        return None
    ordered = sorted(values)
    rank = max(1, (len(ordered) * percentile + 99) // 100)
    return ordered[min(rank - 1, len(ordered) - 1)]


def _timing_summary(
    elapsed_ms: Sequence[int], ttft_ms: Sequence[int], *, include_p99: bool = False
) -> dict[str, Any]:
    """Return aggregate timing scalars and discard per-request observations."""
    summary: dict[str, Any] = {
        "sample_count": len(elapsed_ms),
        "p50_elapsed_ms": _percentile(elapsed_ms, 50),
        "p95_elapsed_ms": _percentile(elapsed_ms, 95),
        "minimum_elapsed_ms": min(elapsed_ms) if elapsed_ms else None,
        "maximum_elapsed_ms": max(elapsed_ms) if elapsed_ms else None,
    }
    if ttft_ms:
        summary.update(
            {
                "p50_ttft_ms": _percentile(ttft_ms, 50),
                "p95_ttft_ms": _percentile(ttft_ms, 95),
            }
        )
    if include_p99 and len(elapsed_ms) >= P99_MIN_SAMPLES:
        summary["p99_elapsed_ms"] = _percentile(elapsed_ms, 99)
    if include_p99 and len(ttft_ms) >= P99_MIN_SAMPLES:
        summary["p99_ttft_ms"] = _percentile(ttft_ms, 99)
    return summary


def _cpu_batch_summary(
    first: tuple[int, int] | None,
    second: tuple[int, int] | None,
    elapsed_seconds: float,
) -> dict[str, Any]:
    """Summarize process CPU ticks observed over one request batch."""
    if not first or not second or first[1] != second[1]:
        return {
            "cpu_ticks": None,
            "cpu_time_ms": None,
            "cpu_percent": None,
        }
    ticks = max(second[0] - first[0], 0)
    clock_hz = first[1]
    return {
        "cpu_ticks": ticks,
        "cpu_time_ms": round(ticks / clock_hz * 1000),
        "cpu_percent": round(ticks / clock_hz / max(elapsed_seconds, 0.001) * 100, 2),
    }


def _diagnose_sample_count(value: str) -> int:
    try:
        count = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            "diagnostic samples must be an integer"
        ) from error
    if not DIAGNOSTIC_MIN_SAMPLES <= count <= DIAGNOSTIC_MAX_SAMPLES:
        raise argparse.ArgumentTypeError(
            "diagnostic samples must be between "
            f"{DIAGNOSTIC_MIN_SAMPLES} and {DIAGNOSTIC_MAX_SAMPLES}"
        )
    return count


def _publication_storage_sample_count(value: str) -> int:
    try:
        count = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            "publication-storage diagnostic samples must be an integer"
        ) from error
    if not PUBLICATION_STORAGE_MIN_SAMPLES <= count <= PUBLICATION_STORAGE_MAX_SAMPLES:
        raise argparse.ArgumentTypeError(
            "publication-storage diagnostic samples must be between "
            f"{PUBLICATION_STORAGE_MIN_SAMPLES} and {PUBLICATION_STORAGE_MAX_SAMPLES}"
        )
    return count


def _qualification_wal_autocheckpoint_pages(value: str) -> int:
    try:
        pages = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            "qualification wal_autocheckpoint must be an integer in 0..100000"
        ) from error
    if not 0 <= pages <= 100_000:
        raise argparse.ArgumentTypeError(
            "qualification wal_autocheckpoint must be an integer in 0..100000"
        )
    return pages


def _qualification_checkpoint_interval_s(value: str) -> float:
    try:
        interval = float(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            "qualification checkpoint interval must be seconds in 1..3600"
        ) from error
    if not (
        QUALIFICATION_CHECKPOINT_INTERVAL_MIN_S
        <= interval
        <= QUALIFICATION_CHECKPOINT_INTERVAL_MAX_S
    ):
        raise argparse.ArgumentTypeError(
            "qualification checkpoint interval must be seconds in 1..3600"
        )
    return interval


def _qualification_checkpoint_soft_frames(value: str) -> int:
    try:
        frames = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            "qualification checkpoint soft threshold must be an integer in 1..1000"
        ) from error
    if not (
        QUALIFICATION_CHECKPOINT_SOFT_MIN_FRAMES
        <= frames
        <= QUALIFICATION_CHECKPOINT_SOFT_MAX_FRAMES
    ):
        raise argparse.ArgumentTypeError(
            "qualification checkpoint soft threshold must be an integer in 1..1000"
        )
    return frames


def _ns_to_ms(earlier_ns: int | None, later_ns: int | None) -> int | None:
    if earlier_ns is None or later_ns is None:
        return None
    return max(0, round((later_ns - earlier_ns) / 1_000_000))


def _phase_values(samples: Sequence[DiagnosticSample], field: str) -> list[int]:
    values: list[int] = []
    for sample in samples:
        value = getattr(sample, field)
        if isinstance(value, int):
            values.append(value)
    return values


def _diagnostic_phase_summary(
    samples: Sequence[DiagnosticSample], *, include_wal: bool = False
) -> dict[str, Any]:
    """Aggregate bounded scalar phase evidence; discard per-request detail.

    Retains sample counts, p50/p95/max per phase, and the five slowest
    scalar-only records. Never emits p99 and never retains bodies, headers,
    paths, credentials, or URLs.
    """
    ordered = sorted(samples, key=lambda item: item.total_ms, reverse=True)
    slowest: list[dict[str, Any]] = []
    for item in ordered[:DIAGNOSTIC_SLOWEST_RETAINED]:
        slowest.append(
            {
                "sequence": item.sequence,
                "pre_provider_ms": item.pre_provider_ms,
                "provider_service_ms": item.provider_service_ms,
                "post_provider_ttft_ms": item.post_provider_ttft_ms,
                "client_body_ms": item.client_body_ms,
                "total_ms": item.total_ms,
                "timed_out": item.timed_out,
                "http_status": item.http_status,
                "last_phase": item.last_phase,
            }
        )
        if include_wal:
            slowest[-1].update(
                {
                    "wal_bytes_before": item.wal_bytes_before,
                    "wal_bytes_after": item.wal_bytes_after,
                    "wal_bytes_delta": item.wal_bytes_delta,
                    "wal_checkpoint_sequence_before": (
                        item.wal_checkpoint_sequence_before
                    ),
                    "wal_checkpoint_sequence_after": item.wal_checkpoint_sequence_after,
                    "wal_checkpoint_sequence_changed": (
                        item.wal_checkpoint_sequence_changed
                    ),
                }
            )
    total_values = [item.total_ms for item in samples]
    pre_values = _phase_values(samples, "pre_provider_ms")
    service_values = _phase_values(samples, "provider_service_ms")
    post_values = _phase_values(samples, "post_provider_ttft_ms")
    body_values = _phase_values(samples, "client_body_ms")
    timeout_count = sum(1 for item in samples if item.timed_out)
    completed_count = sum(
        1 for item in samples if not item.timed_out and item.http_status == 200
    )
    result: dict[str, Any] = {
        "sample_count": len(samples),
        "completed_count": completed_count,
        "timeout_count": timeout_count,
        "failed_count": len(samples) - completed_count - timeout_count,
        "p50_total_ms": _percentile(total_values, 50),
        "p95_total_ms": _percentile(total_values, 95),
        "maximum_total_ms": max(total_values) if total_values else None,
        "p50_pre_provider_ms": _percentile(pre_values, 50),
        "p95_pre_provider_ms": _percentile(pre_values, 95),
        "maximum_pre_provider_ms": max(pre_values) if pre_values else None,
        "p50_provider_service_ms": _percentile(service_values, 50),
        "p95_provider_service_ms": _percentile(service_values, 95),
        "maximum_provider_service_ms": (
            max(service_values) if service_values else None
        ),
        "p50_post_provider_ttft_ms": _percentile(post_values, 50),
        "p95_post_provider_ttft_ms": _percentile(post_values, 95),
        "maximum_post_provider_ttft_ms": max(post_values) if post_values else None,
        "p50_client_body_ms": _percentile(body_values, 50),
        "p95_client_body_ms": _percentile(body_values, 95),
        "maximum_client_body_ms": max(body_values) if body_values else None,
        "slowest_five": slowest,
    }
    if include_wal:
        checkpoint_changed = [
            item.total_ms
            for item in samples
            if item.wal_checkpoint_sequence_changed is True
        ]
        checkpoint_unchanged = [
            item.total_ms
            for item in samples
            if item.wal_checkpoint_sequence_changed is False
        ]
        result.update(
            {
                "wal_checkpoint_sequence_change_count": len(checkpoint_changed),
                "wal_checkpoint_sequence_unchanged_count": len(checkpoint_unchanged),
                "maximum_total_ms_with_checkpoint_sequence_change": max(
                    checkpoint_changed, default=None
                ),
                "maximum_total_ms_without_checkpoint_sequence_change": max(
                    checkpoint_unchanged, default=None
                ),
            }
        )
    return result


def _qualification_database_snapshot(value: Mapping[str, Any]) -> dict[str, Any]:
    """Validate and project the feature-only runtime database snapshot."""
    snapshot_value = value.get("database_qualification")
    snapshot = (
        cast("dict[str, Any]", snapshot_value)
        if isinstance(snapshot_value, dict)
        else None
    )
    if not isinstance(snapshot, dict):
        raise QualificationError(
            "Plan 239 requires a qualification-db-diagnostics candidate build"
        )
    effective_value = snapshot.get("effective")
    effective = (
        cast("dict[str, Any]", effective_value)
        if isinstance(effective_value, dict)
        else None
    )
    if not isinstance(effective, dict):
        raise QualificationError("qualification database pragma snapshot is missing")
    required_effective: dict[str, Any] = {
        "journal_mode": effective.get("journal_mode"),
        "synchronous": effective.get("synchronous"),
        "page_size": effective.get("page_size"),
        "wal_autocheckpoint_pages": effective.get("wal_autocheckpoint_pages"),
    }

    if not isinstance(required_effective["journal_mode"], str) or not isinstance(
        required_effective["synchronous"], str
    ):
        raise QualificationError("qualification pragma names are not scalar")
    page_size = required_effective["page_size"]
    autocheckpoint_pages = required_effective["wal_autocheckpoint_pages"]
    if not (
        isinstance(page_size, int)
        and page_size >= 0
        and isinstance(autocheckpoint_pages, int)
        and autocheckpoint_pages >= 0
    ):
        raise QualificationError("qualification pragma values are not scalar")
    latest = snapshot.get("latest_record_seq")
    capacity = snapshot.get("collector_capacity")
    if (
        not isinstance(latest, int)
        or latest < 0
        or not isinstance(capacity, int)
        or not 1 <= capacity <= 256
    ):
        raise QualificationError("qualification collector metadata is invalid")
    return {
        "schema_version": snapshot.get("schema_version"),
        "collector_capacity": capacity,
        "effective": required_effective,
        "latest_record_seq": latest,
    }


def _qualification_worker_io_attribution(value: Mapping[str, Any]) -> dict[str, Any]:
    snapshot = value.get("database_qualification")
    if not isinstance(snapshot, Mapping):
        raise QualificationError("M008 worker I/O attribution snapshot is missing")
    snapshot = cast("Mapping[str, Any]", snapshot)
    raw = snapshot.get("worker_io_attribution")
    if not isinstance(raw, Mapping):
        raise QualificationError("M008 worker I/O attribution projection is invalid")
    raw = cast("Mapping[str, Any]", raw)
    if not isinstance(raw.get("enabled"), bool) or not isinstance(
        raw.get("failed"), bool
    ):
        raise QualificationError("M008 worker I/O attribution projection is invalid")
    if raw["failed"]:
        raise QualificationError("M008 worker I/O attribution collection failed")
    expected_bounds = [0, 4096, 16384, 65536, 262144, 1048576, 4194304, None]
    bounds = raw.get("histogram_upper_bounds_bytes")
    if bounds != expected_bounds:
        raise QualificationError("M008 worker I/O histogram bounds are invalid")
    result: dict[str, Any] = {
        "enabled": raw["enabled"],
        "histogram_upper_bounds_bytes": expected_bounds,
    }
    for kind in ("publication", "finalization", "other"):
        bucket = raw.get(kind)
        if not isinstance(bucket, Mapping):
            raise QualificationError("M008 worker I/O bucket is invalid")
        bucket = cast("Mapping[str, Any]", bucket)
        fields: dict[str, Any] = {
            name: bucket.get(name)
            for name in ("count", "sum_write_bytes", "max_write_bytes")
        }
        histogram = bucket.get("histogram")
        if not all(isinstance(item, int) and item >= 0 for item in fields.values()):
            raise QualificationError("M008 worker I/O bucket is not scalar")
        if not isinstance(histogram, list):
            raise QualificationError("M008 worker I/O histogram is invalid")
        histogram = cast("list[Any]", histogram)
        if len(histogram) != 8 or not all(
            isinstance(item, int) and item >= 0 for item in histogram
        ):
            raise QualificationError("M008 worker I/O histogram is invalid")
        fields["histogram"] = cast("list[int]", histogram)
        if sum(cast("list[int]", histogram)) != fields["count"]:
            raise QualificationError("M008 worker I/O histogram count does not match")
        result[kind] = fields
    return result


def _worker_io_attribution_deltas(
    before: Mapping[str, Any], after: Mapping[str, Any]
) -> dict[str, Any]:
    if before.get("enabled") != after.get("enabled"):
        raise QualificationError("M008 worker I/O attribution state changed mid-run")
    result: dict[str, Any] = {
        "enabled": after["enabled"],
        "histogram_upper_bounds_bytes": after["histogram_upper_bounds_bytes"],
    }
    for kind in ("publication", "finalization", "other"):
        prior = cast("Mapping[str, int]", before[kind])
        current = cast("Mapping[str, int]", after[kind])
        delta: dict[str, Any] = {}
        for name in ("count", "sum_write_bytes"):
            value = current[name] - prior[name]
            if value < 0:
                raise QualificationError("M008 worker I/O aggregate decreased")
            delta[name] = value
        prior_histogram = cast("list[int]", prior["histogram"])
        current_histogram = cast("list[int]", current["histogram"])
        histogram_delta = [
            after_count - before_count
            for before_count, after_count in zip(
                prior_histogram, current_histogram, strict=True
            )
        ]
        if any(item < 0 for item in histogram_delta):
            raise QualificationError("M008 worker I/O histogram decreased")
        if sum(histogram_delta) != delta["count"]:
            raise QualificationError("M008 worker I/O histogram delta does not match")
        delta["histogram"] = histogram_delta
        upper_bounds = [0, 4096, 16384, 65536, 262144, 1048576, 4194304, None]
        delta["max_write_bytes_upper_bound"] = next(
            (
                upper_bounds[index]
                for index in range(7, -1, -1)
                if histogram_delta[index]
            ),
            0,
        )
        result[kind] = delta
    return result


def _qualification_checkpoint_maintenance(
    value: Mapping[str, Any],
) -> dict[str, Any] | None:
    """Validate the additive M001 maintenance projection, if present.

    Older qualification builds omit the object; that absence is tolerated so
    historical artifacts still parse. A present object must carry the full
    bounded scalar shape.
    """
    snapshot_value = value.get("database_qualification")
    snapshot = (
        cast("dict[str, Any]", snapshot_value)
        if isinstance(snapshot_value, dict)
        else None
    )
    if not isinstance(snapshot, dict):
        raise QualificationError(
            "Plan 239 requires a qualification-db-diagnostics candidate build"
        )
    maintenance_value = snapshot.get("checkpoint_maintenance")
    if maintenance_value is None:
        return None
    if not isinstance(maintenance_value, dict):
        raise QualificationError("qualification checkpoint maintenance is invalid")
    maintenance = cast("dict[str, Any]", maintenance_value)
    required: dict[str, Any] = {
        name: maintenance.get(name)
        for name in (
            "soft_threshold_frames",
            "not_due",
            "gate_busy",
            "below_threshold",
            "checkpointed",
            "failures",
            "last_log_frames",
            "last_checkpointed_frames",
        )
    }
    if not all(isinstance(item, int) and item >= 0 for item in required.values()):
        raise QualificationError("qualification checkpoint maintenance is not scalar")
    if not (
        QUALIFICATION_CHECKPOINT_SOFT_MIN_FRAMES
        <= required["soft_threshold_frames"]
        <= QUALIFICATION_CHECKPOINT_SOFT_MAX_FRAMES
    ):
        raise QualificationError("qualification checkpoint soft threshold is invalid")
    return required


_M007_COUNTERS = (
    "event_wakes",
    "noop_observations",
    "passive_attempts",
    "passive_progress",
    "passive_completed",
    "busy_or_incomplete",
    "failures",
    "elapsed_count",
)


def _qualification_dedicated_checkpointer(
    value: Mapping[str, Any], *, enabled: bool
) -> dict[str, Any]:
    """Validate the feature-only M007 scalar projection."""
    snapshot_value = value.get("database_qualification")
    snapshot = (
        cast("dict[str, Any]", snapshot_value)
        if isinstance(snapshot_value, dict)
        else None
    )
    dedicated_value = snapshot.get("dedicated_checkpointer") if snapshot else None
    if not isinstance(dedicated_value, dict):
        raise QualificationError("M007 dedicated-checkpointer evidence is missing")
    dedicated = cast("dict[str, Any]", dedicated_value)
    if dedicated.get("enabled") is not enabled:
        raise QualificationError("M007 topology toggle did not match the requested run")
    primary_auto = dedicated.get("primary_wal_autocheckpoint_pages")
    if type(primary_auto) is not int or primary_auto != 1000:
        raise QualificationError("M007 primary auto-checkpoint ceiling changed")
    if enabled and (
        dedicated.get("dedicated_journal_mode") != "wal"
        or dedicated.get("dedicated_synchronous") != "NORMAL"
        or dedicated.get("dedicated_wal_autocheckpoint_pages") != 0
    ):
        raise QualificationError("M007 dedicated connection pragmas are invalid")
    result: dict[str, Any] = {
        "enabled": enabled,
        "primary_wal_autocheckpoint_pages": primary_auto,
        "dedicated_journal_mode": dedicated.get("dedicated_journal_mode"),
        "dedicated_synchronous": dedicated.get("dedicated_synchronous"),
        "dedicated_wal_autocheckpoint_pages": dedicated.get(
            "dedicated_wal_autocheckpoint_pages"
        ),
    }
    for name in _M007_COUNTERS + (
        "max_log_frames",
        "max_checkpointed_frames",
        "last_log_frames",
        "last_checkpointed_frames",
        "elapsed_max_us",
    ):
        counter = dedicated.get(name)
        if type(counter) is not int or counter < 0:
            raise QualificationError(f"M007 scalar {name} is invalid")
        result[name] = counter
    for name in ("elapsed_p95_upper_bound_us", "process_thread_count"):
        item = dedicated.get(name)
        if item is not None and (type(item) is not int or item < 0):
            raise QualificationError(f"M007 scalar {name} is invalid")
        result[name] = item
    result["close_result"] = dedicated.get("close_result")
    return result


def _dedicated_checkpointer_deltas(
    baseline: Mapping[str, Any], final: Mapping[str, Any]
) -> dict[str, Any]:
    """Compare bounded cumulative M007 counters across one request batch."""
    result: dict[str, Any] = {}
    for name in _M007_COUNTERS:
        result[name] = final[name] - baseline[name]
    result["maximum_log_frames"] = final["max_log_frames"]
    result["maximum_checkpointed_frames"] = final["max_checkpointed_frames"]
    result["last_log_frames"] = final["last_log_frames"]
    result["last_checkpointed_frames"] = final["last_checkpointed_frames"]
    result["elapsed_max_us"] = final["elapsed_max_us"]
    result["elapsed_p95_upper_bound_us"] = final["elapsed_p95_upper_bound_us"]
    result["thread_count_before"] = baseline["process_thread_count"]
    result["thread_count_after"] = final["process_thread_count"]
    return result


def _m007_candidate_gates_pass(benchmark: Mapping[str, Any]) -> bool:
    """Require every evaluated candidate phase and convergence gate to pass."""
    phase_gates = benchmark.get("candidate_phase_gates")
    if not isinstance(phase_gates, dict):
        return False
    typed_phase_gates = cast("dict[str, object]", phase_gates)
    if not all(value is True for value in typed_phase_gates.values()):
        return False
    steady_state = benchmark.get("steady_state_300_requests")
    if steady_state is None:
        return True
    if not isinstance(steady_state, dict):
        return False
    typed_steady_state = cast("dict[str, object]", steady_state)
    steady_gates = typed_steady_state.get("gates")
    if not isinstance(steady_gates, dict):
        return False
    typed_steady_gates = cast("dict[str, object]", steady_gates)
    return all(value is True for value in typed_steady_gates.values())


def _checkpoint_maintenance_deltas(
    baseline: Mapping[str, Any] | None, final: Mapping[str, Any] | None
) -> dict[str, Any] | None:
    """Bounded tick deltas between two maintenance projections."""
    if baseline is None or final is None:
        return None
    deltas: dict[str, Any] = {
        "soft_threshold_frames": final["soft_threshold_frames"],
    }
    for name in (
        "not_due",
        "gate_busy",
        "below_threshold",
        "checkpointed",
        "failures",
    ):
        delta = final[name] - baseline[name]
        if not isinstance(delta, int) or delta < 0:
            raise QualificationError("qualification checkpoint ticks are not ordered")
        deltas[f"{name}_delta"] = delta
    deltas["last_log_frames"] = final["last_log_frames"]
    deltas["last_checkpointed_frames"] = final["last_checkpointed_frames"]
    return deltas


def _qualification_records_after(
    value: Mapping[str, Any], baseline_sequence: int
) -> list[dict[str, Any]]:
    """Return only bounded, fixed-shape records newer than the baseline."""
    snapshot_value = value.get("database_qualification")
    snapshot = (
        cast("dict[str, Any]", snapshot_value)
        if isinstance(snapshot_value, dict)
        else None
    )
    if snapshot is None or not isinstance(snapshot.get("records"), list):
        raise QualificationError("qualification database records are missing")
    records: list[dict[str, Any]] = []
    previous_sequence = baseline_sequence
    raw_records = cast("list[Any]", snapshot["records"])
    for raw_value in raw_records:
        if not isinstance(raw_value, dict):
            raise QualificationError("qualification database record is not an object")
        raw = cast("dict[str, Any]", raw_value)
        record = {
            "record_seq": raw.get("record_seq"),
            "kind": raw.get("kind"),
            "gate_wait_us": raw.get("gate_wait_us"),
            "worker_queue_us": raw.get("worker_queue_us"),
            "begin_us": raw.get("begin_us"),
            "body_us": raw.get("body_us"),
            "commit_us": raw.get("commit_us"),
            "worker_return_us": raw.get("worker_return_us"),
            "total_us": raw.get("total_us"),
            "success": raw.get("success"),
        }
        sequence = record["record_seq"]
        if not isinstance(sequence, int) or sequence <= baseline_sequence:
            continue
        if sequence <= previous_sequence or record["kind"] not in {
            "publication",
            "finalization",
            "other",
        }:
            raise QualificationError("qualification database records are not ordered")
        phase_values = [
            record[name]
            for name in (
                "gate_wait_us",
                "worker_queue_us",
                "begin_us",
                "body_us",
                "worker_return_us",
                "total_us",
            )
        ]
        if not all(
            isinstance(phase_value, int) and phase_value >= 0
            for phase_value in phase_values
        ):
            raise QualificationError("qualification database phase is not scalar")
        if record["commit_us"] is not None and (
            not isinstance(record["commit_us"], int) or record["commit_us"] < 0
        ):
            raise QualificationError("qualification database commit phase is invalid")
        if not isinstance(record["success"], bool):
            raise QualificationError("qualification database success flag is invalid")
        records.append(record)
        previous_sequence = sequence
    return records


def _transaction_phase_summary(records: Sequence[Mapping[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {"sample_count": len(records)}
    for field in (
        "gate_wait_us",
        "worker_queue_us",
        "begin_us",
        "body_us",
        "commit_us",
        "worker_return_us",
        "total_us",
    ):
        values = [value[field] for value in records if isinstance(value[field], int)]
        result[f"p50_{field}"] = _percentile(values, 50)
        result[f"p95_{field}"] = _percentile(values, 95)
        result[f"maximum_{field}"] = max(values) if values else None
    return result


def _correlate_transaction_phases(
    run: Mapping[str, Any], records: Sequence[Mapping[str, Any]], sample_count: int
) -> dict[str, Any]:
    foreground: list[dict[str, Any]] = [
        dict(record)
        for record in records
        if record["kind"] in {"publication", "finalization"}
    ]
    if len(foreground) != sample_count * 2:
        raise QualificationError(
            "Plan 239 expected exactly one publication and finalization "
            "record per request"
        )
    if any(not record["success"] for record in foreground):
        raise QualificationError("Plan 239 foreground transaction did not succeed")
    publication: list[dict[str, Any]] = [
        record for record in foreground if record["kind"] == "publication"
    ]
    finalization: list[dict[str, Any]] = [
        record for record in foreground if record["kind"] == "finalization"
    ]
    if len(publication) != sample_count or len(finalization) != sample_count:
        raise QualificationError(
            "Plan 239 foreground records are missing or duplicated"
        )

    slowest: list[dict[str, Any]] = []
    slowest_value = run.get("slowest_five", [])
    if not isinstance(slowest_value, list):
        raise QualificationError("Plan 239 slowest request evidence is invalid")
    for item_value in cast("list[Any]", slowest_value):
        if not isinstance(item_value, dict):
            raise QualificationError("Plan 239 slowest request evidence is invalid")
        item = cast("dict[str, Any]", item_value)
        if not isinstance(item.get("sequence"), int):
            raise QualificationError("Plan 239 slowest request evidence is invalid")
        request_sequence = item["sequence"]
        if not 1 <= request_sequence <= sample_count:
            raise QualificationError("Plan 239 request sequence is out of bounds")
        publication_record = cast("dict[str, Any]", publication[request_sequence - 1])
        finalization_record = cast("dict[str, Any]", finalization[request_sequence - 1])
        pre_provider = item.get("pre_provider_ms")
        post_provider = item.get("post_provider_ttft_ms")
        slowest.append(
            {
                "request_sequence": request_sequence,
                "pre_provider_ms": pre_provider,
                "provider_service_ms": item.get("provider_service_ms"),
                "post_provider_ttft_ms": post_provider,
                "total_ms": item.get("total_ms"),
                "wal_checkpoint_sequence_changed": item.get(
                    "wal_checkpoint_sequence_changed"
                ),
                "publication": dict(publication_record),
                "finalization": dict(finalization_record),
                "pre_provider_unattributed_us": (
                    max(pre_provider * 1000 - publication_record["total_us"], 0)
                    if isinstance(pre_provider, int)
                    else None
                ),
                "post_provider_unattributed_us": (
                    max(post_provider * 1000 - finalization_record["total_us"], 0)
                    if isinstance(post_provider, int)
                    else None
                ),
            }
        )
    publication_records = publication
    finalization_records = finalization
    return {
        "foreground_record_count": len(foreground),
        "publication_phase_summary": _transaction_phase_summary(publication_records),
        "finalization_phase_summary": _transaction_phase_summary(finalization_records),
        "slowest_five_correlated": slowest,
    }


def _diagnostic_timed_post(
    url: str,
    body: bytes,
    headers: Mapping[str, str],
    timeout: float,
) -> tuple[int | None, bytes, int, int | None, int, bool, str | None]:
    """POST with monotonic T0/T3/T4 capture using the shared urllib client.

    Returns ``(status, body, t0_ns, t3_ns, t4_ns, timed_out, last_phase)``.
    Timeouts preserve whatever phase timestamps exist; they are never
    silently discarded.
    """
    payload = urllib.request.Request(
        url, data=body, headers=dict(headers), method="POST"
    )
    started_ns = time.monotonic_ns()
    try:
        with urllib.request.urlopen(payload, timeout=timeout) as response:
            first = response.read(1)
            first_ns: int | None = time.monotonic_ns() if first else None
            rest = response.read(MAX_HTTP_BODY_BYTES - len(first))
            finished_ns = time.monotonic_ns()
            last_phase: str | None = "completed" if first else "provider_finished"
            return (
                response.status,
                first + rest,
                started_ns,
                first_ns,
                finished_ns,
                False,
                last_phase,
            )
    except urllib.error.HTTPError as error:
        finished_ns = time.monotonic_ns()
        try:
            error_body = error.read(MAX_HTTP_BODY_BYTES)
        except OSError:
            error_body = b""
        return (
            error.code,
            error_body,
            started_ns,
            None,
            finished_ns,
            False,
            "http_error",
        )
    except (OSError, TimeoutError) as error:
        finished_ns = time.monotonic_ns()
        timed_out = isinstance(error, TimeoutError) or "timed out" in str(error).lower()
        return (
            None,
            b"",
            started_ns,
            None,
            finished_ns,
            timed_out,
            "timeout" if timed_out else "client_start",
        )


def _finite_diagnostic_payload() -> bytes:
    return json.dumps(
        {"model": MODELS["responses"], "input": "ping", "store": False}
    ).encode()


def _diagnostic_headers(api_token: str = "q008-server-key") -> dict[str, str]:
    return {
        "Authorization": f"Bearer {api_token}",
        "Content-Type": "application/json",
    }


def _combine_diagnostic_sample(
    sequence: int,
    t0_ns: int,
    provider_timing: tuple[int, int, int] | None,
    t3_ns: int | None,
    t4_ns: int,
    status: int | None,
    timed_out: bool,
    last_phase: str | None,
    *,
    wal_before: Mapping[str, Any] | None = None,
    wal_after: Mapping[str, Any] | None = None,
) -> DiagnosticSample:
    t1_ns = provider_timing[1] if provider_timing is not None else None
    t2_ns = provider_timing[2] if provider_timing is not None else None
    observed_phase = last_phase
    if provider_timing is None and not timed_out and observed_phase == "completed":
        observed_phase = "unknown"
    elif provider_timing is None and timed_out:
        observed_phase = "timeout"
    return DiagnosticSample(
        sequence=sequence,
        pre_provider_ms=_ns_to_ms(t0_ns, t1_ns),
        provider_service_ms=_ns_to_ms(t1_ns, t2_ns),
        post_provider_ttft_ms=_ns_to_ms(t2_ns, t3_ns),
        client_body_ms=_ns_to_ms(t3_ns, t4_ns),
        total_ms=max(0, round((t4_ns - t0_ns) / 1_000_000)),
        timed_out=timed_out,
        http_status=status,
        last_phase=observed_phase,
        wal_bytes_before=(
            wal_before.get("wal_bytes") if wal_before is not None else None
        ),
        wal_bytes_after=(wal_after.get("wal_bytes") if wal_after is not None else None),
        wal_bytes_delta=(
            wal_after.get("wal_bytes", 0) - wal_before.get("wal_bytes", 0)
            if wal_before is not None
            and wal_after is not None
            and isinstance(wal_before.get("wal_bytes"), int)
            and isinstance(wal_after.get("wal_bytes"), int)
            else None
        ),
        wal_checkpoint_sequence_before=(
            wal_before.get("wal_checkpoint_sequence")
            if wal_before is not None
            else None
        ),
        wal_checkpoint_sequence_after=(
            wal_after.get("wal_checkpoint_sequence") if wal_after is not None else None
        ),
        wal_checkpoint_sequence_changed=(
            wal_before.get("wal_checkpoint_sequence")
            != wal_after.get("wal_checkpoint_sequence")
            if wal_before is not None
            and wal_after is not None
            and isinstance(wal_before.get("wal_checkpoint_sequence"), int)
            and isinstance(wal_after.get("wal_checkpoint_sequence"), int)
            else None
        ),
    )


def _drain_new_provider_timings(
    provider: LoopbackProvider, before: int
) -> list[tuple[int, int, int]]:
    return provider.diagnostic_timings()[before:]


def _direct_provider_control(
    provider: LoopbackProvider,
    *,
    timeout: float = DIAGNOSTIC_TIMEOUT,
) -> dict[str, Any]:
    """Issue a matched finite corpus directly to the fixture provider.

    Uses the same Python HTTP client and the same loopback provider as the
    EggPool path, with fixed fixture paths only. Five warm-ups are
    unrecorded; 30 requests are measured. This is a fixture/host control,
    never a benchmark score comparison.
    """
    target = provider.base_url + DIAGNOSTIC_FIXTURE_PATH_SUFFIX
    payload = _finite_diagnostic_payload()
    headers = _diagnostic_headers()
    for _ in range(DIRECT_CONTROL_WARMUPS):
        with contextlib.suppress(OSError):
            _diagnostic_timed_post(target, payload, headers, timeout)
    provider.start_diagnostic(capacity=DIRECT_CONTROL_SAMPLES)
    samples: list[DiagnosticSample] = []
    try:
        for sequence in range(1, DIRECT_CONTROL_SAMPLES + 1):
            before = provider.diagnostic_timing_count()
            status, _, t0_ns, t3_ns, t4_ns, timed_out, last_phase = (
                _diagnostic_timed_post(target, payload, headers, timeout)
            )
            new_timings = _drain_new_provider_timings(provider, before)
            provider_timing = new_timings[-1] if new_timings else None
            samples.append(
                _combine_diagnostic_sample(
                    sequence,
                    t0_ns,
                    provider_timing,
                    t3_ns,
                    t4_ns,
                    status,
                    timed_out,
                    last_phase,
                )
            )
    finally:
        provider.stop_diagnostic()
    summary = _diagnostic_phase_summary(samples)
    return {
        "status": "measured",
        "request_target": "fixture-provider-direct",
        "fixture_path_suffix": DIAGNOSTIC_FIXTURE_PATH_SUFFIX,
        "warmup_count": DIRECT_CONTROL_WARMUPS,
        "interpretation": (
            "fixture/host control only; do not compare absolute latency "
            "to EggPool as a benchmark score"
        ),
        **summary,
    }


def _diagnostic_finite_warmup(port: int, api_token: str = "q008-server-key") -> None:
    for _ in range(DIAGNOSTIC_WARMUPS):
        status, body, _, _ = _benchmark_request(
            port, MODELS["responses"], False, "responses", api_token=api_token
        )
        if status != 200 or not body:
            raise QualificationError(
                f"diagnostic warm-up returned HTTP {status} without a body"
            )


def _diagnostic_finite_batch(
    port: int,
    provider: LoopbackProvider,
    samples: int,
    process: subprocess.Popen[str] | None = None,
    database: Path | None = None,
    *,
    timeout: float = DIAGNOSTIC_TIMEOUT,
    warmup: bool = True,
    wal_diagnostics: bool = True,
    api_token: str = "q008-server-key",
) -> dict[str, Any]:
    """Run a sequential native-finite diagnostic batch with phase attribution.

    Five warm-ups are unrecorded. The measured batch contains only sequential
    native Responses finite requests so provider-boundary correlation does
    not require propagating an ID through production headers.
    """
    if not DIAGNOSTIC_MIN_SAMPLES <= samples <= DIAGNOSTIC_MAX_SAMPLES:
        raise ValueError(
            "diagnostic sample count must be "
            f"{DIAGNOSTIC_MIN_SAMPLES}..{DIAGNOSTIC_MAX_SAMPLES}"
        )
    url = f"http://127.0.0.1:{port}/v1/responses"
    payload = _finite_diagnostic_payload()
    headers = _diagnostic_headers(api_token)
    if warmup:
        _diagnostic_finite_warmup(port, api_token)
    provider.start_diagnostic(capacity=samples)
    observations: list[DiagnosticSample] = []
    wal_before = (
        _wal_snapshot(database) if database is not None and wal_diagnostics else None
    )
    first_cpu = _proc_cpu(process.pid) if process is not None else None
    started = time.monotonic()
    try:
        for sequence in range(1, samples + 1):
            before = provider.diagnostic_timing_count()
            status, _, t0_ns, t3_ns, t4_ns, timed_out, last_phase = (
                _diagnostic_timed_post(url, payload, headers, timeout)
            )
            new_timings = _drain_new_provider_timings(provider, before)
            provider_timing = new_timings[-1] if new_timings else None
            wal_after = (
                _wal_snapshot(database)
                if database is not None and wal_diagnostics
                else None
            )
            observations.append(
                _combine_diagnostic_sample(
                    sequence,
                    t0_ns,
                    provider_timing,
                    t3_ns,
                    t4_ns,
                    status,
                    timed_out,
                    last_phase,
                    wal_before=wal_before,
                    wal_after=wal_after,
                )
            )
            wal_before = wal_after
    finally:
        provider.stop_diagnostic()
    elapsed_seconds = max(time.monotonic() - started, 0.001)
    second_cpu = _proc_cpu(process.pid) if process is not None else None
    summary = _diagnostic_phase_summary(
        observations,
        include_wal=database is not None and wal_diagnostics,
    )
    return {
        "status": "measured",
        "model": MODELS["responses"],
        "client_surface": "responses",
        "streaming": False,
        "warmup_count": DIAGNOSTIC_WARMUPS,
        "sequential": True,
        "cpu": _cpu_batch_summary(first_cpu, second_cpu, elapsed_seconds),
        "batch_elapsed_ms": round(elapsed_seconds * 1000),
        "interpretation": (
            "bounded provider-boundary phase attribution; T0 client start, "
            "T1 provider receive, T2 provider finish, T3 first byte, T4 done"
        ),
        **summary,
    }


def _benchmark_request(
    port: int,
    model: str,
    streaming: bool,
    client_surface: str = "responses",
    api_token: str = "q008-server-key",
) -> tuple[int, bytes, int, int | None]:
    return _request_timed(port, client_surface, model, streaming, api_token)


def _sequential_benchmark(
    process: subprocess.Popen[str],
    port: int,
    case: BenchmarkCase,
    samples: int,
    provider: LoopbackProvider | None = None,
    *,
    # Backward-compatible keyword spellings retained for tooling callers.
    model: str | None = None,
    streaming: bool | None = None,
    terminal_marker: bytes | None = None,
    api_token: str = "q008-server-key",
) -> tuple[dict[str, Any], bool]:
    """Run warm-ups and a sequential batch, retaining only aggregate scalars.

    The typed ``case`` carries the client surface, model, stream flag, expected
    client-side terminal marker, and expected fixture upstream path. Legacy
    ``model``/``streaming``/``terminal_marker`` keywords override the case when
    supplied so older ad-hoc invocations keep working.
    """
    active_model = model if model is not None else case.model
    active_streaming = streaming if streaming is not None else case.streaming
    legacy_override = (
        model is not None or streaming is not None or terminal_marker is not None
    )
    active_marker = terminal_marker if legacy_override else case.terminal_marker
    # Derive upstream proof from the active model even under legacy overrides
    # so translated cases cannot pass as native.
    expected_upstream = case.expected_upstream_path
    upstream_before = (
        provider.upstream_count(expected_upstream)
        if provider is not None and expected_upstream is not None
        else None
    )
    for _ in range(BENCHMARK_WARMUPS):
        status, body, _, _ = _benchmark_request(
            port, active_model, active_streaming, case.client_surface, api_token
        )
        if (
            status != 200
            or not body
            or (active_marker is not None and active_marker not in body)
        ):
            return (
                {
                    "status": "not-measured",
                    "reason": (
                        "fixture route was not accepted during warm-up"
                        if active_marker is None
                        else "fixture warm-up lacked expected client terminal evidence"
                    ),
                    "warmup_http_status": status,
                    "model": active_model,
                    "streaming": active_streaming,
                },
                False,
            )
    started = time.monotonic()
    first_cpu: tuple[int, int] | None = None
    elapsed_ms: list[int] = []
    ttft_ms: list[int] = []
    for _ in range(samples):
        status, body, elapsed, ttft = _benchmark_request(
            port, active_model, active_streaming, case.client_surface, api_token
        )
        elapsed_ms.append(elapsed)
        if ttft is not None:
            ttft_ms.append(ttft)
        if (
            status != 200
            or not body
            or (active_marker is not None and active_marker not in body)
        ):
            raise QualificationError(
                f"benchmark request returned HTTP {status} or lacked terminal evidence"
            )
    second_cpu = _proc_cpu(process.pid)
    elapsed_seconds = max(time.monotonic() - started, 0.001)
    result: dict[str, Any] = {
        "status": "measured",
        "model": active_model,
        "streaming": active_streaming,
        "warmup_count": BENCHMARK_WARMUPS,
        "cpu": _cpu_batch_summary(first_cpu, second_cpu, elapsed_seconds),
        **_timing_summary(elapsed_ms, ttft_ms),
    }
    if expected_upstream is not None:
        if provider is None or upstream_before is None:
            raise QualificationError(
                "translated benchmark requires a loopback upstream proof"
            )
        upstream_after = provider.upstream_count(expected_upstream)
        upstream_delta = upstream_after - upstream_before
        expected_minimum = BENCHMARK_WARMUPS + samples
        result["expected_upstream_path"] = expected_upstream
        result["upstream_request_delta"] = upstream_delta
        if upstream_delta < expected_minimum:
            return (
                {
                    "status": "not-measured",
                    "reason": (
                        "translated samples did not reach the fixture "
                        f"{expected_upstream} path"
                    ),
                    "model": active_model,
                    "streaming": active_streaming,
                    "expected_upstream_path": expected_upstream,
                    "upstream_request_delta": upstream_delta,
                },
                False,
            )
        result["upstream_proof"] = "fixture Messages path observed"
    return (result, True)


def _concurrent_finite_benchmark(
    process: subprocess.Popen[str],
    port: int,
    api_token: str = "q008-server-key",
    *,
    client_concurrency: int = CONCURRENCY_WORKERS,
    request_count: int = CONCURRENCY_BATCH_SIZE,
    competing_io_dir: Path | None = None,
    competing_io_mib_per_second: int = 0,
    competing_io_max_mib: int = 0,
    api_tokens: Sequence[str] = (),
    expected_rate_limited_count: int | None = None,
) -> dict[str, Any]:
    """Run a bounded finite batch with optional same-filesystem I/O load."""
    if not 1 <= client_concurrency <= CONCURRENCY_WORKERS_MAX:
        raise ValueError(
            "concurrent benchmark workers must be between 1 and "
            f"{CONCURRENCY_WORKERS_MAX}"
        )
    if not client_concurrency <= request_count <= CONCURRENCY_REQUESTS_MAX:
        raise ValueError(
            "concurrent benchmark requests must be between worker count and 4000"
        )
    if (competing_io_mib_per_second == 0) != (competing_io_max_mib == 0):
        raise ValueError("competing I/O rate and volume must both be zero or nonzero")
    if not 0 <= competing_io_mib_per_second <= COMPETING_IO_MAX_MIB_PER_SECOND:
        raise ValueError("competing I/O rate must be between 0 and 4 MiB/s")
    if not 0 <= competing_io_max_mib <= COMPETING_IO_MAX_MIB:
        raise ValueError("competing I/O volume must be between 0 and 128 MiB")
    if competing_io_max_mib and competing_io_dir is None:
        raise ValueError("competing I/O requires a qualification temporary root")

    io_stop = threading.Event()
    io_ready = threading.Event()
    io_result: dict[str, Any] = {"bytes_written": 0, "elapsed_ms": 0}
    io_thread: threading.Thread | None = None
    if competing_io_max_mib:
        assert competing_io_dir is not None
        io_path = competing_io_dir / "qualification-competing-io.tmp"

        def write_competing_io() -> None:
            io_started = time.monotonic()
            written = 0
            try:
                with io_path.open("wb") as output:
                    io_ready.set()
                    limit = competing_io_max_mib * 1024 * 1024
                    while not io_stop.is_set() and written < limit:
                        chunk_size = min(64 * 1024, limit - written)
                        output.write(b"\0" * chunk_size)
                        written += chunk_size
                        if written % (1024 * 1024) == 0:
                            output.flush()
                            os.fsync(output.fileno())
                        target_elapsed = written / (
                            competing_io_mib_per_second * 1024 * 1024
                        )
                        remaining = target_elapsed - (time.monotonic() - io_started)
                        if remaining > 0:
                            io_stop.wait(remaining)
                    output.flush()
                    os.fsync(output.fileno())
            except OSError as error:
                io_result["error"] = type(error).__name__
            finally:
                io_result["bytes_written"] = written
                io_result["elapsed_ms"] = round((time.monotonic() - io_started) * 1000)

        io_thread = threading.Thread(
            target=write_competing_io, name="qualification-competing-io", daemon=True
        )
        io_thread.start()
        if not io_ready.wait(timeout=5):
            io_stop.set()
            io_thread.join(timeout=5)
            raise QualificationError("competing I/O worker did not become ready")

    host_io_before = host_io_snapshot()
    first_cpu = _proc_cpu(process.pid)
    started = time.monotonic()

    active_tokens = tuple(api_tokens) or (api_token,)

    def request_once(item: int) -> tuple[int, bytes, int, int | None]:
        return _benchmark_request(
            port,
            MODELS["responses"],
            False,
            api_token=active_tokens[item % len(active_tokens)],
        )

    try:
        first_cpu = _proc_cpu(process.pid)
        with ThreadPoolExecutor(max_workers=client_concurrency) as executor:
            results = list(executor.map(request_once, range(request_count)))
    finally:
        io_stop.set()
        if io_thread is not None:
            io_thread.join(timeout=120)
            if io_thread.is_alive():
                raise QualificationError("competing I/O worker did not stop")
    if "error" in io_result:
        raise QualificationError("competing I/O worker failed")
    elapsed_seconds = max(time.monotonic() - started, 0.001)
    second_cpu = _proc_cpu(process.pid)
    host_io_after = host_io_snapshot()
    elapsed_ms = [result[2] for result in results]
    ttft_ms = [result[3] for result in results if result[3] is not None]
    completed = sum(1 for status, body, _, _ in results if status == 200 and body)
    rate_limited = sum(
        1
        for status, body, _, _ in results
        if status == 429 and b"short_window_rate_limited" in body
    )
    status_counts: dict[str, int] = {}
    for status, _, _, _ in results:
        key = str(status)
        status_counts[key] = status_counts.get(key, 0) + 1
    expected_throttle_pass = _expected_short_window_throttle_counts(
        results, expected_rate_limited_count, request_count
    )
    return {
        "status": "measured"
        if completed == request_count or expected_throttle_pass
        else "fail",
        "request_count": request_count,
        "client_concurrency": client_concurrency,
        "completed_count": completed,
        "failed_count": request_count - completed,
        "rate_limited_count": rate_limited,
        "expected_rate_limited_count": expected_rate_limited_count,
        "expected_throttle_pass": expected_throttle_pass,
        "http_status_counts": status_counts,
        "batch_elapsed_ms": round(elapsed_seconds * 1000),
        "requests_per_second": round(request_count / elapsed_seconds, 3),
        "cpu": _cpu_batch_summary(first_cpu, second_cpu, elapsed_seconds),
        "host_io": _host_io_delta(host_io_before, host_io_after),
        "timings": _timing_summary(elapsed_ms, ttft_ms, include_p99=True),
        "competing_io": {
            "enabled": bool(competing_io_max_mib),
            "configured_mib_per_second": competing_io_mib_per_second,
            "maximum_mib": competing_io_max_mib,
            "bytes_written": io_result["bytes_written"],
            "elapsed_ms": io_result["elapsed_ms"],
            "storage": (
                _path_storage_metadata(competing_io_dir)
                if competing_io_dir is not None
                else None
            ),
        },
    }


def _open_stream_not_measured(
    reason: str, client_concurrency: int, request_count: int
) -> dict[str, Any]:
    """Return a scalar-only cell when an open-stream run did not start."""
    return {
        "status": "not-measured",
        "reason": reason,
        "client_concurrency": client_concurrency,
        "request_count": request_count,
        "started_count": 0,
        "finished_count": 0,
        "completed_count": 0,
        "timed_out_count": 0,
        "failed_count": 0,
        "observed_peak_open_streams": 0,
        "timings": _timing_summary([], []),
        "transport_ceiling_status_counts": {},
        "fixture_request_counters": {"request_count": 0, "path_counts": {}},
        "fixture_stream_counters": {
            "started_count": 0,
            "finished_count": 0,
            "completed_count": 0,
            "failed_count": 0,
            "active_count": 0,
            "peak_active_streams": 0,
            "retained_fact_count": 0,
        },
    }


def _concurrent_open_stream_benchmark(
    provider: LoopbackProvider,
    port: int,
    *,
    client_concurrency: int = CONCURRENCY_WORKERS,
    request_count: int = CONCURRENCY_BATCH_SIZE,
    api_token: str = "q008-server-key",
    api_tokens: Sequence[str] = (),
) -> dict[str, Any]:
    """Measure concurrently held native Responses streams against the fixture."""
    if provider.latency_profile != "paced-stream":
        return _open_stream_not_measured(
            "paced-stream profile is opt-in via "
            "--provider-latency-profile paced-stream",
            client_concurrency,
            request_count,
        )
    if not 1 <= client_concurrency <= CONCURRENCY_WORKERS_MAX:
        return _open_stream_not_measured(
            "requested client concurrency is outside the bounded worker range "
            f"1..{CONCURRENCY_WORKERS_MAX}",
            client_concurrency,
            request_count,
        )
    if not client_concurrency <= request_count <= CONCURRENCY_REQUESTS_MAX:
        return _open_stream_not_measured(
            "request count must be between client concurrency and "
            f"{CONCURRENCY_REQUESTS_MAX}",
            client_concurrency,
            request_count,
        )
    try:
        provider.begin_paced_stream_batch()
    except QualificationError:
        return _open_stream_not_measured(
            "paced-stream fixture still has open streams",
            client_concurrency,
            request_count,
        )

    requests_before = provider.requests
    paths_before = provider.path_counts()
    active_tokens = tuple(api_tokens) or (api_token,)
    started_lock = threading.Lock()
    client_started = 0

    def request_once(item: int) -> tuple[int, int, int | None, bool, bool]:
        nonlocal client_started
        with started_lock:
            client_started += 1
        started_at = time.monotonic()
        try:
            status, body, elapsed_ms, ttft_ms = _benchmark_request(
                port,
                NATIVE_STREAMING_CASE.model,
                True,
                NATIVE_STREAMING_CASE.client_surface,
                active_tokens[item % len(active_tokens)],
            )
        except (OSError, urllib.error.URLError) as error:
            reason = error.reason if isinstance(error, urllib.error.URLError) else error
            return (
                0,
                round((time.monotonic() - started_at) * 1000),
                None,
                isinstance(reason, TimeoutError),
                False,
            )
        terminal_seen = (
            status == 200
            and NATIVE_STREAMING_CASE.terminal_marker is not None
            and NATIVE_STREAMING_CASE.terminal_marker in body
        )
        return status, elapsed_ms, ttft_ms, False, terminal_seen

    results: list[tuple[int, int, int | None, bool, bool]] = []
    pool_error: str | None = None
    try:
        with ThreadPoolExecutor(max_workers=client_concurrency) as executor:
            futures = [
                executor.submit(request_once, item) for item in range(request_count)
            ]
            results = [future.result() for future in futures]
    except (OSError, RuntimeError) as error:
        pool_error = type(error).__name__

    fixture_settled = provider.wait_for_paced_streams_settled(
        OPEN_STREAM_FIXTURE_SETTLE_TIMEOUT
    )
    fixture_streams = provider.paced_stream_snapshot()
    paths_after = provider.path_counts()
    path_counts = {
        path: paths_after[path] - paths_before[path] for path in paths_before
    }
    request_delta = provider.requests - requests_before
    elapsed_ms = [result[1] for result in results]
    ttft_ms = [result[2] for result in results if result[2] is not None]
    status_counts: dict[str, int] = {}
    for status, _, _, _, _ in results:
        status_key = str(status)
        status_counts[status_key] = status_counts.get(status_key, 0) + 1
    completed = sum(1 for result in results if result[4])
    timed_out = sum(1 for result in results if result[3])
    missing_terminal = sum(
        1 for status, _, _, _, terminal in results if status == 200 and not terminal
    )
    reason: str | None = None
    if pool_error is not None or client_started != request_count:
        status = "not-measured"
        reason = (
            "client worker pool could not start the configured batch "
            f"({pool_error or 'incomplete worker start'})"
        )
    elif not fixture_settled:
        status = "not-measured"
        reason = "fixture streams did not reach the counted settled boundary"
    elif missing_terminal:
        status = "fail"
        reason = (
            "one or more HTTP 200 streams lacked response.completed terminal evidence"
        )
    elif timed_out:
        status = "fail"
        reason = "one or more open streams exceeded the request timeout"
    elif any(result[0] == 0 for result in results):
        status = "not-measured"
        reason = (
            "the host could not complete every client request to the loopback fixture"
        )
    else:
        status = "measured"

    result: dict[str, Any] = {
        "status": status,
        "client_concurrency": client_concurrency,
        "request_count": request_count,
        "started_count": client_started,
        "finished_count": len(results),
        "completed_count": completed,
        "timed_out_count": timed_out,
        "failed_count": request_count - completed,
        # The fixture's own paced counter, not a server-side connection
        # count: the loopback provider records how many paced streams it is
        # serving at once, so this figure describes the generated workload.
        "observed_peak_open_streams": fixture_streams["peak_active_streams"],
        "timings": _timing_summary(elapsed_ms, ttft_ms),
        "transport_ceiling_status_counts": status_counts,
        "fixture_request_counters": {
            "request_count": request_delta,
            "path_counts": path_counts,
        },
        "fixture_stream_counters": fixture_streams,
    }
    if reason is not None:
        result["reason"] = reason
    return result


def _expected_short_window_throttle_counts(
    results: Sequence[tuple[int, bytes, int, int | None]],
    expected_rate_limited_count: int | None,
    request_count: int,
) -> bool:
    if expected_rate_limited_count is None or len(results) != request_count:
        return False
    admitted = sum(status == 200 and bool(body) for status, body, _, _ in results)
    limited = sum(
        status == 429 and b"short_window_rate_limited" in body
        for status, body, _, _ in results
    )
    return (
        admitted == request_count - expected_rate_limited_count
        and limited == expected_rate_limited_count
        and all(status in {200, 429} for status, _, _, _ in results)
    )


def _command_token(
    binary: Path, config: Path, env: Mapping[str, str], username: str, timeout: float
) -> str:
    """Issue one synthetic personal token without retaining it in reports."""
    try:
        result = subprocess.run(
            [
                str(binary),
                "--config",
                str(config),
                "users",
                "token",
                username,
                "--label",
                "SBC qualification",
                "--show-secret",
            ],
            cwd=ROOT,
            env=dict(env),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise QualificationError(
            "synthetic personal token could not be issued"
        ) from error
    match = re.search(r"epk1_[A-Za-z0-9_-]+", result.stdout)
    if result.returncode != 0 or match is None:
        raise QualificationError("synthetic personal token issuance failed")
    return match.group(0)


def _synthetic_admin_session_cookie(port: int, password: str, timeout: float) -> str:
    """Create an ephemeral browser session for protected runtime diagnostics."""
    jar = http.cookiejar.CookieJar()
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    origin = f"http://127.0.0.1:{port}"
    try:
        opener.open(f"{origin}/login", timeout=timeout).read()
        login = urllib.request.Request(
            f"{origin}/login",
            data=urllib.parse.urlencode(
                {"username": "sbc-admin", "password": password}
            ).encode(),
            headers={
                "Content-Type": "application/x-www-form-urlencoded",
                "Origin": origin,
                "Referer": f"{origin}/login",
            },
            method="POST",
        )
        opener.open(login, timeout=timeout).read()
    except (OSError, urllib.error.URLError, TimeoutError) as error:
        raise QualificationError(
            "synthetic admin browser session could not be created"
        ) from error
    cookie = next((item for item in jar if item.name == "eggpool_session"), None)
    if cookie is None:
        raise QualificationError("synthetic admin browser session was not issued")
    return f"eggpool_session={cookie.value}"


def _configure_benchmark_principals(
    *,
    binary: Path,
    config: Path,
    env: Mapping[str, str],
    port: int,
    admin_password: str,
    admin_token: str,
    principal_count: int,
    budget_mode: str,
    request_count: int,
    timeout: float,
) -> list[str]:
    """Create disposable managed principals and optional hard request budgets."""
    if not 1 <= principal_count <= 49:
        raise ValueError("benchmark principal count must be between 1 and 49")
    if budget_mode not in {"none", "user", "global", "user-global"}:
        raise ValueError("invalid benchmark budget mode")
    tokens = [admin_token]
    if principal_count > 1:
        try:
            profile_result = subprocess.run(
                [
                    str(binary),
                    "--config",
                    str(config),
                    "users",
                    "policy",
                    "create",
                    "sbc-qualification",
                    "SBC Qualification",
                    "allow",
                    "--actor",
                    "sbc-admin",
                ],
                cwd=ROOT,
                env=dict(env),
                capture_output=True,
                text=True,
                timeout=timeout,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise QualificationError("synthetic model profile setup failed") from error
        if profile_result.returncode != 0:
            raise QualificationError("synthetic model profile setup failed")
        jar = http.cookiejar.CookieJar()
        opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
        origin = f"http://127.0.0.1:{port}"
        try:
            opener.open(f"{origin}/login", timeout=timeout).read()
            login = urllib.request.Request(
                f"{origin}/login",
                data=urllib.parse.urlencode(
                    {"username": "sbc-admin", "password": admin_password}
                ).encode(),
                headers={
                    "Content-Type": "application/x-www-form-urlencoded",
                    "Origin": origin,
                    "Referer": f"{origin}/login",
                },
                method="POST",
            )
            response = opener.open(login, timeout=timeout)
            response.read()
            if not any(cookie.name == "eggpool_session" for cookie in jar):
                raise QualificationError("synthetic admin session was not issued")
            for index in range(1, principal_count):
                users_page = opener.open(f"{origin}/users", timeout=timeout).read()
                html = users_page.decode("utf-8", errors="replace")
                form = re.search(
                    r'<form[^>]+action="/admin/users/create"[^>]*>(.*?)</form>',
                    html,
                    re.DOTALL,
                )
                csrf = (
                    re.search(r'name="csrf" value="([^"]+)"', form.group(1))
                    if form is not None
                    else None
                )
                if csrf is None:
                    raise QualificationError("synthetic user form was unavailable")
                username = f"sbc-member-{index:02d}"
                member_password = f"SBC qualification member passphrase {index:02d}"
                create = urllib.request.Request(
                    f"{origin}/admin/users/create",
                    data=urllib.parse.urlencode(
                        {
                            "username": username,
                            "password": member_password,
                            "profile_id": "sbc-qualification",
                            "csrf": csrf.group(1),
                        }
                    ).encode(),
                    headers={
                        "Content-Type": "application/x-www-form-urlencoded",
                        "Origin": origin,
                        "Referer": f"{origin}/users",
                    },
                    method="POST",
                )
                created = opener.open(create, timeout=timeout)
                created.read()
                tokens.append(_command_token(binary, config, env, username, timeout))
        except (OSError, urllib.error.URLError) as error:
            raise QualificationError(
                "synthetic managed principals could not be set up"
            ) from error

    if budget_mode in {"user", "user-global"}:
        # Q008 runs functional smoke, sequential surface samples, the concurrent
        # batch, and post-recovery requests. Keep the hard ceiling above those
        # bounded checks so a successful benchmark does not accidentally turn
        # its settlement verification into a budget-denial test.
        max_requests = str(request_count * 3 + 100)
        for username in ["sbc-admin"] + [
            f"sbc-member-{index:02d}" for index in range(1, principal_count)
        ]:
            try:
                result = subprocess.run(
                    [
                        str(binary),
                        "--config",
                        str(config),
                        "users",
                        "budget",
                        "set",
                        username,
                        "--window",
                        "day",
                        "--max-requests",
                        max_requests,
                        "--enforcement",
                        "hard",
                        "--actor",
                        "sbc-admin",
                    ],
                    cwd=ROOT,
                    env=dict(env),
                    capture_output=True,
                    text=True,
                    timeout=timeout,
                    check=False,
                )
            except (OSError, subprocess.TimeoutExpired) as error:
                raise QualificationError(
                    "synthetic user budget setup failed"
                ) from error
            if result.returncode != 0:
                raise QualificationError("synthetic user budget setup failed")
    if budget_mode in {"global", "user-global"}:
        try:
            result = subprocess.run(
                [
                    str(binary),
                    "--config",
                    str(config),
                    "users",
                    "global-budget",
                    "set",
                    "--window",
                    "day",
                    "--max-requests",
                    str(request_count * 3 + 100),
                    "--enforcement",
                    "hard",
                    "--actor",
                    "sbc-admin",
                ],
                cwd=ROOT,
                env=dict(env),
                capture_output=True,
                text=True,
                timeout=timeout,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise QualificationError("synthetic global budget setup failed") from error
        if result.returncode != 0:
            raise QualificationError("synthetic global budget setup failed")
    return tokens


def _benchmark_sample_count(value: str) -> int:
    try:
        count = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            "benchmark samples must be an integer"
        ) from error
    if not 1 <= count <= BENCHMARK_MAX_SAMPLES:
        raise argparse.ArgumentTypeError(
            f"benchmark samples must be between 1 and {BENCHMARK_MAX_SAMPLES}"
        )
    return count


def _declared_capacity_posture(content: str) -> str | None:
    """Return the capacity posture a rendered config declares, if any.

    The value is read from the rendered fixture itself so a report states
    which posture produced it rather than leaving a reader to infer one
    from the deployment profile. Only the posture vocabulary is read; no
    other configuration value leaves the runner this way.
    """
    section = ""
    for line in content.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            section = stripped[1:-1].strip()
            continue
        if section != "deployment":
            continue
        key, separator, value = stripped.partition("=")
        if not separator:
            continue
        if key.strip() == "capacity":
            return value.strip().strip('"').strip("'")
    return None


def _fixture_capacity_posture(fixture: Path) -> str | None:
    """Return the posture a fixture declares, or `None` when it is unreadable.

    A failed cell keeps the posture it ran under, so the stub is read from the
    same fixture the run would have rendered. Failure is not an error here: a
    report that cannot name the posture states `None` rather than guessing one.
    """
    try:
        return _declared_capacity_posture(fixture.read_text(encoding="utf-8"))
    except (OSError, UnicodeError):
        return None


def _render_fixture(
    fixture: Path,
    destination: Path,
    *,
    port: int,
    upstream: str,
    database: Path,
    backup_dir: Path,
) -> str:
    content = fixture.read_text(encoding="utf-8")
    replacements = {
        "__SBC_PORT__": str(port),
        "__SBC_UPSTREAM__": upstream,
        "__SBC_DATABASE__": str(database),
        "__SBC_BACKUP_DIR__": str(backup_dir),
    }
    for marker, replacement in replacements.items():
        content = content.replace(marker, replacement)
    if "__SBC_" in content:
        raise QualificationError(
            "SBC qualification config fixture has unresolved placeholders"
        )
    destination.write_text(content, encoding="utf-8")
    return content


def _rehome_archive(
    archive: Path,
    destination: Path,
    *,
    source_database: Path,
    target_database: Path,
    source_backup: Path,
    target_backup: Path,
    target_config: Path,
) -> None:
    with zipfile.ZipFile(archive) as source:
        members = {name: source.read(name) for name in source.namelist()}
    if "config.toml" not in members or "META" not in members:
        raise QualificationError("backup archive omitted required config/META members")
    metadata = members["META"].decode("utf-8")
    metadata = re.sub(
        r"(?m)^config_path = .*?$",
        f"config_path = {json.dumps(str(target_config))}",
        metadata,
    )
    metadata = re.sub(
        r"(?m)^db_path = .*?$",
        f"db_path = {json.dumps(str(target_database))}",
        metadata,
    )
    config = members["config.toml"].decode("utf-8")
    config = config.replace(str(source_database), str(target_database)).replace(
        str(source_backup), str(target_backup)
    )
    members["META"] = metadata.encode()
    members["config.toml"] = config.encode()
    with zipfile.ZipFile(destination, "w", compression=zipfile.ZIP_STORED) as target:
        for name, data in members.items():
            target.writestr(name, data)


def _environment(root: Path, config: Path) -> dict[str, str]:
    values = {
        "PATH": os.environ.get("PATH", ""),
        "HOME": str(root / "home"),
        "XDG_CONFIG_HOME": str(root / "config-home"),
        "XDG_DATA_HOME": str(root / "data-home"),
        "XDG_STATE_HOME": str(root / "state-home"),
        "XDG_RUNTIME_DIR": str(root / "runtime"),
        "XDG_BACKUP_HOME": str(root / "backups"),
        "EGGPOOL_CONFIG": str(config),
        "EGGPOOL_RUNTIME_DIR": str(root / "runtime"),
        "EGGPOOL_PID_FILE": str(root / "runtime" / "eggpool.pid"),
        "EGGPOOL_LOG_FILE": str(root / "state-home" / "eggpool.log"),
        "TZ": "UTC",
        "LC_ALL": "C",
        "LANG": "C",
        "PYTHONHASHSEED": "0",
        "RUST_BACKTRACE": "0",
    }
    return values


def _dedicated_checkpointer_close_succeeded(logs: str) -> bool:
    """Find the successful worker-close marker across both server streams."""
    return any(
        "M007 dedicated checkpointer close complete" in line and "success=true" in line
        for line in logs.splitlines()
    )


def _dedicated_checkpointer_server_environment(
    environment: Mapping[str, str], mode: str | None
) -> dict[str, str]:
    """Scope the feature toggle to the qualified long-running server only."""
    server_environment = dict(environment)
    if mode is not None:
        server_environment["EGGPOOL_QUALIFICATION_DEDICATED_CHECKPOINTER"] = (
            "1" if mode == "candidate" else "0"
        )
    return server_environment


def _persist_journal_server_environment(
    environment: Mapping[str, str], mode: str | None, attribution: bool = False
) -> dict[str, str]:
    """Set M008 toggles for processes that open the benchmark database writable."""
    server_environment = dict(environment)
    if mode is not None:
        server_environment["EGGPOOL_QUALIFICATION_PERSIST_JOURNAL"] = (
            "1" if mode == "candidate" else "0"
        )
    if attribution:
        server_environment["EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION"] = "1"
    return server_environment


def _persist_journal_read_only_environment(
    environment: Mapping[str, str],
) -> dict[str, str]:
    """Keep read-only backup verification outside candidate startup mode."""
    read_only_environment = dict(environment)
    read_only_environment.pop("EGGPOOL_QUALIFICATION_PERSIST_JOURNAL", None)
    read_only_environment.pop("EGGPOOL_QUALIFICATION_WORKER_IO_ATTRIBUTION", None)
    return read_only_environment


def _request_timed(
    port: int,
    surface: str,
    model: str,
    streaming: bool,
    api_token: str = "q008-server-key",
) -> tuple[int, bytes, int, int | None]:
    paths = {
        "chat_completions": "/v1/chat/completions",
        "responses": "/v1/responses",
        "messages": "/v1/messages",
    }
    if surface == "messages":
        payload: dict[str, Any] = {
            "model": model,
            "max_tokens": 16,
            "messages": [{"role": "user", "content": "ping"}],
        }
    elif surface == "responses":
        payload = {"model": model, "input": "ping", "store": False}
    else:
        payload = {"model": model, "messages": [{"role": "user", "content": "ping"}]}
    if streaming:
        payload["stream"] = True
    return _timed_http(
        f"http://127.0.0.1:{port}{paths[surface]}",
        method="POST",
        body=json.dumps(payload).encode(),
        headers={
            "Authorization": f"Bearer {api_token}",
            "Content-Type": "application/json",
        },
    )


def run_qualification(
    *,
    binary: Path,
    config_fixture: Path = DEFAULT_FIXTURE,
    timeout: float = COMMAND_TIMEOUT,
    expected_sha256: str | None = None,
    candidate_origin: str = "supplied-candidate",
    build_elapsed_ms: int | None = None,
    benchmark_samples: int = 0,
    diagnose_finite_tail: int | None = None,
    diagnose_publication_storage: int | None = None,
    diagnose_publication_phases: bool = False,
    qualification_wal_autocheckpoint_pages: int | None = None,
    qualification_checkpoint_interval_s: float | None = None,
    qualification_checkpoint_soft_frames: int | None = None,
    diagnose_checkpoint_maintenance: bool = False,
    qualification_dedicated_checkpointer_mode: str | None = None,
    diagnose_dedicated_checkpointer_steady_state: bool = False,
    qualification_persist_journal_mode: str | None = None,
    diagnose_persist_journal_steady_state: bool = False,
    diagnose_worker_io_attribution: bool = False,
    diagnostic_database_dir: Path | None = None,
    concurrency_workers: int = CONCURRENCY_WORKERS,
    concurrency_requests: int = CONCURRENCY_BATCH_SIZE,
    competing_io_mib_per_second: int = 0,
    competing_io_max_mib: int = 0,
    benchmark_principals: int = 1,
    benchmark_budget_mode: str = "none",
    admission_fairness_rate_per_minute_per_principal: int | None = None,
    target_class: str = "sbc",
    provider_latency_profile: str = "instant",
    stabilization_seconds: float = STABILIZATION_SECONDS,
) -> dict[str, Any]:
    """Run SBC qualification and return a bounded machine-readable report."""
    if benchmark_samples < 0 or benchmark_samples > BENCHMARK_MAX_SAMPLES:
        raise ValueError(
            f"benchmark sample count must be 0 or 1..{BENCHMARK_MAX_SAMPLES}"
        )
    if not stabilization_seconds > 0:
        raise ValueError("stabilization seconds must be greater than zero")
    if not 1 <= concurrency_workers <= CONCURRENCY_WORKERS_MAX:
        raise ValueError(
            f"concurrency workers must be between 1 and {CONCURRENCY_WORKERS_MAX}"
        )
    if not concurrency_workers <= concurrency_requests <= CONCURRENCY_REQUESTS_MAX:
        raise ValueError("concurrency requests must be between workers and 4000")
    if (competing_io_mib_per_second == 0) != (competing_io_max_mib == 0):
        raise ValueError("competing I/O rate and volume must both be zero or nonzero")
    if not 0 <= competing_io_mib_per_second <= COMPETING_IO_MAX_MIB_PER_SECOND:
        raise ValueError("competing I/O rate must be between 0 and 4 MiB/s")
    if not 0 <= competing_io_max_mib <= COMPETING_IO_MAX_MIB:
        raise ValueError("competing I/O volume must be between 0 and 128 MiB")
    if not 1 <= benchmark_principals <= 49:
        raise ValueError("benchmark principals must be between 1 and 49")
    if benchmark_budget_mode not in {"none", "user", "global", "user-global"}:
        raise ValueError("invalid benchmark budget mode")
    if admission_fairness_rate_per_minute_per_principal is not None and not (
        1 <= admission_fairness_rate_per_minute_per_principal <= 60_000
    ):
        raise ValueError("admission fairness rate must be between 1 and 60000")
    if admission_fairness_rate_per_minute_per_principal is not None and (
        benchmark_samples <= 0
        or benchmark_budget_mode != "user-global"
        or benchmark_principals < 2
        or concurrency_requests < benchmark_principals
    ):
        raise ValueError(
            "active fairness qualification requires benchmark mode, multiple "
            "principals, and user-global budgets"
        )
    if target_class not in {"sbc", "ordinary-server"}:
        raise ValueError("target class must be sbc or ordinary-server")
    if provider_latency_profile not in {
        "instant",
        "mixed-0-10-50ms",
        "paced-stream",
    }:
        raise ValueError("invalid provider latency profile")
    if benchmark_samples == 0 and (
        concurrency_workers != CONCURRENCY_WORKERS
        or concurrency_requests != CONCURRENCY_BATCH_SIZE
        or competing_io_max_mib
        or benchmark_principals != 1
        or benchmark_budget_mode != "none"
    ):
        raise ValueError("extended concurrency options require benchmark mode")
    if diagnose_finite_tail is not None and not (
        DIAGNOSTIC_MIN_SAMPLES <= diagnose_finite_tail <= DIAGNOSTIC_MAX_SAMPLES
    ):
        raise ValueError(
            "diagnostic sample count must be "
            f"{DIAGNOSTIC_MIN_SAMPLES}..{DIAGNOSTIC_MAX_SAMPLES}"
        )
    if diagnose_finite_tail is not None and benchmark_samples <= 0:
        raise ValueError("diagnostic finite-tail mode requires benchmark mode")
    if diagnose_publication_storage is not None and not (
        PUBLICATION_STORAGE_MIN_SAMPLES
        <= diagnose_publication_storage
        <= PUBLICATION_STORAGE_MAX_SAMPLES
    ):
        raise ValueError(
            "publication-storage diagnostic sample count must be "
            f"{PUBLICATION_STORAGE_MIN_SAMPLES}..{PUBLICATION_STORAGE_MAX_SAMPLES}"
        )
    if diagnose_publication_storage is not None and diagnose_finite_tail is not None:
        raise ValueError(
            "publication-storage and finite-tail diagnostics are exclusive"
        )
    if diagnose_publication_phases and (
        diagnose_finite_tail is not None or diagnose_publication_storage is not None
    ):
        raise ValueError(
            "Plan 239 phase diagnostics are exclusive with other diagnostics"
        )
    if diagnose_publication_phases and benchmark_samples > 0:
        raise ValueError("Plan 239 phase diagnostics do not run the benchmark corpus")
    if diagnose_publication_phases and not _is_benchmark_fixture(config_fixture):
        raise ValueError("Plan 239 phase diagnostics require the benchmark fixture")
    if (
        qualification_wal_autocheckpoint_pages is not None
        and not diagnose_publication_phases
    ):
        raise ValueError(
            "qualification wal_autocheckpoint requires Plan 239 phase diagnostics"
        )
    if (
        qualification_checkpoint_interval_s is not None
        or qualification_checkpoint_soft_frames is not None
    ) and not diagnose_publication_phases:
        raise ValueError(
            "qualification checkpoint tuning requires Plan 239 phase diagnostics"
        )
    if diagnose_checkpoint_maintenance and not diagnose_publication_phases:
        raise ValueError(
            "checkpoint maintenance diagnostics require Plan 239 phase diagnostics"
        )
    if qualification_dedicated_checkpointer_mode not in {
        None,
        "control",
        "candidate",
    }:
        raise ValueError("M007 topology mode must be control or candidate")
    if qualification_dedicated_checkpointer_mode is not None:
        if not diagnose_publication_phases:
            raise ValueError("M007 topology runs require publication phase diagnostics")
        if qualification_wal_autocheckpoint_pages not in {None, 1000}:
            raise ValueError(
                "M007 topology runs require primary wal_autocheckpoint=1000"
            )
        if qualification_checkpoint_soft_frames not in {None, M007_SOFT_WAL_FRAMES}:
            raise ValueError("M007 topology runs require a 256-frame threshold")
    if diagnose_dedicated_checkpointer_steady_state and (
        qualification_dedicated_checkpointer_mode != "candidate"
    ):
        raise ValueError(
            "M007 steady-state mode requires the enabled candidate topology"
        )
    if qualification_persist_journal_mode not in {None, "control", "candidate"}:
        raise ValueError("M008 journal mode must be control or candidate")
    if qualification_persist_journal_mode is not None:
        if not diagnose_publication_phases:
            raise ValueError("M008 journal runs require publication phase diagnostics")
        if diagnostic_database_dir is None:
            raise ValueError("M008 journal runs require --diagnostic-database-dir")
        if qualification_dedicated_checkpointer_mode is not None:
            raise ValueError("M007 and M008 qualification modes are mutually exclusive")
        if qualification_wal_autocheckpoint_pages not in {None, 1000}:
            raise ValueError("M008 requires the configured 1000-page WAL control")
        if (
            qualification_checkpoint_interval_s is not None
            or qualification_checkpoint_soft_frames not in {None, M007_SOFT_WAL_FRAMES}
        ):
            raise ValueError("M008 uses the existing production checkpoint policy")
    if (
        diagnose_persist_journal_steady_state
        and qualification_persist_journal_mode != "candidate"
    ):
        raise ValueError("M008 steady-state mode requires the candidate")
    if diagnose_worker_io_attribution and qualification_persist_journal_mode is None:
        raise ValueError("worker I/O attribution requires an M008 mode")
    if diagnose_worker_io_attribution and (
        not diagnose_publication_phases or diagnose_persist_journal_steady_state
    ):
        raise ValueError(
            "worker I/O attribution is limited to a separate 60-request M008 phase"
        )
    if diagnose_publication_storage is not None and benchmark_samples > 0:
        raise ValueError(
            "publication-storage diagnostic mode does not run the benchmark corpus"
        )
    if benchmark_samples > 0 and not _is_benchmark_fixture(config_fixture):
        raise ValueError("benchmark corpus requires the benchmark fixture")
    if diagnose_publication_storage is not None:
        if not _is_benchmark_fixture(config_fixture):
            raise ValueError(
                "publication-storage diagnostic mode requires the benchmark fixture"
            )
    elif diagnostic_database_dir is not None and not diagnose_publication_phases:
        raise ValueError(
            "diagnostic database directory requires publication-phase or "
            "publication-storage mode"
        )
    benchmark_mode = (
        benchmark_samples > 0
        or diagnose_publication_storage is not None
        or diagnose_publication_phases
    )
    report: dict[str, Any] = {
        "schema_version": SCHEMA_V2 if benchmark_mode else SCHEMA_V1,
        "plan": (
            "SBC qualification"
            if target_class == "sbc"
            else "ordinary-server qualification"
        ),
        "manifest": MANIFEST_VERSION,
        "status": "blocked",
        "functional": [],
        "resource_samples": [],
        "commands": [],
        "findings": [],
    }
    if target_class == "sbc":
        board, block_reason = board_metadata()
    else:
        board, block_reason = ordinary_server_metadata()
    if block_reason:
        report["reason"] = block_reason
        report["environment"] = {
            "system": platform.system(),
            "architecture": platform.machine(),
        }
        return report
    environment = cast("dict[str, Any]", board)
    report["environment"] = environment
    if target_class == "ordinary-server" and benchmark_mode:
        preflight_io = host_io_snapshot()
        environment["preflight_io"] = preflight_io
        pressure = host_io_full_avg10(preflight_io)
        if (
            pressure is None
            or pressure >= ORDINARY_SERVER_MAX_INITIAL_IO_PRESSURE_PERCENT
        ):
            report["status"] = "blocked"
            report["reason"] = (
                "ordinary-server benchmark stopped before load because initial "
                "full I/O pressure is missing or at/above the 25% avg10 gate"
            )
            return report
    if not binary.is_file():
        report["status"] = "fail"
        report["reason"] = "candidate binary does not exist"
        return report
    candidate_hash = sha256(binary)
    report["candidate"] = {
        "sha256": candidate_hash,
        "build_profile": "release",
        "build_mode": candidate_origin,
        "binary_size_bytes": binary.stat().st_size,
    }
    if benchmark_mode:
        report["candidate"]["repository_commit_sha"] = _repository_commit()
    if build_elapsed_ms is not None:
        report["candidate"]["build_elapsed_ms"] = build_elapsed_ms
    if expected_sha256 and candidate_hash != expected_sha256.lower():
        report["status"] = "fail"
        report["reason"] = "candidate SHA-256 does not match --expected-sha256"
        return report
    try:
        rust = subprocess.run(
            ["rustc", "--version"],
            capture_output=True,
            text=True,
            timeout=5,
            check=False,
        )
        report["candidate"]["rust_toolchain"] = bounded(rust.stdout)
    except (OSError, subprocess.TimeoutExpired):
        report["candidate"]["rust_toolchain"] = "unavailable"

    process: subprocess.Popen[str] | None = None
    with tempfile.TemporaryDirectory(prefix="eggpool-q008-") as temporary:
        root = Path(temporary)
        for name in (
            "home",
            "config-home",
            "data-home",
            "state-home",
            "runtime",
            "backups",
            "recovery",
        ):
            (root / name).mkdir()
        database = root / "data-home" / "usage.sqlite3"
        if target_class == "ordinary-server" and benchmark_samples:
            database_storage = _path_storage_metadata(database)
            report["environment"]["qualification_database_storage"] = database_storage
            if (
                database_storage["storage_medium_class"] != "non-rotational"
                or database_storage["device_class"] not in {"nvme", "scsi-disk"}
                or database_storage["filesystem"] in {"tmpfs", "ramfs", "overlay"}
            ):
                report["status"] = "blocked"
                report["reason"] = (
                    "ordinary-server benchmark database must use durable "
                    "SSD/NVMe storage, not an ephemeral filesystem"
                )
                return report
        backup_dir = root / "backups"
        config = root / "config.toml"
        recovery_root = root / "recovery"
        recovery_root.mkdir(exist_ok=True)
        port = free_port()
        base_env = _environment(root, config)
        env = _persist_journal_server_environment(
            base_env,
            qualification_persist_journal_mode,
            diagnose_worker_io_attribution,
        )
        if qualification_wal_autocheckpoint_pages is not None:
            env["EGGPOOL_QUALIFICATION_WAL_AUTOCHECKPOINT_PAGES"] = str(
                qualification_wal_autocheckpoint_pages
            )
        if qualification_checkpoint_interval_s is not None:
            env["EGGPOOL_QUALIFICATION_CHECKPOINT_INTERVAL_S"] = str(
                qualification_checkpoint_interval_s
            )
        if qualification_checkpoint_soft_frames is not None:
            env["EGGPOOL_QUALIFICATION_CHECKPOINT_SOFT_FRAMES"] = str(
                qualification_checkpoint_soft_frames
            )
        commands: list[CommandResult] = []
        samples: list[dict[str, Any]] = []
        workload_timings: dict[str, list[int]] = {
            "finite_elapsed_ms": [],
            "finite_ttft_ms": [],
            "streaming_elapsed_ms": [],
            "streaming_ttft_ms": [],
            "second_workload_elapsed_ms": [],
            "second_workload_ttft_ms": [],
        }
        with (
            contextlib.ExitStack() as resources,
            LoopbackProvider(provider_latency_profile) as provider,
        ):
            if (
                diagnose_publication_storage is not None or diagnose_publication_phases
            ) and diagnostic_database_dir is not None:
                try:
                    isolated_database_root = Path(
                        resources.enter_context(
                            tempfile.TemporaryDirectory(
                                dir=str(diagnostic_database_dir),
                                prefix="eggpool-q008-db-",
                            )
                        )
                    )
                except (OSError, TypeError) as error:
                    raise QualificationError(
                        "diagnostic database filesystem is unavailable"
                    ) from error
                database = isolated_database_root / "usage.sqlite3"
            content = _render_fixture(
                config_fixture,
                config,
                port=port,
                upstream=provider.base_url,
                database=database,
                backup_dir=backup_dir,
            )
            report["environment"]["declared_capacity_posture"] = (
                _declared_capacity_posture(content)
            )
            for command_id, args in (
                ("version", ("version",)),
                ("help", ("--help",)),
                ("check-config", ("check-config",)),
                ("migrate", ("migrate",)),
            ):
                result = _command(command_id, binary, config, env, args, timeout)
                commands.append(result)
                if result.status != "pass":
                    raise QualificationError(f"{command_id}: {result.reason}")
            # Managed identity retires the shared server key for inference
            # and catalog: fresh databases are `fresh_uninitialized`,
            # so the runner bootstraps one synthetic administrator and uses
            # the issued personal token for managed inference. The password
            # and token never enter the report; only a redacted pass marker
            # is recorded. Mirrors `qualification_live_provider.py` Q007.
            bootstrap_started = time.monotonic()
            try:
                bootstrap_proc = subprocess.run(
                    [
                        str(binary),
                        "--config",
                        str(config),
                        "users",
                        "bootstrap",
                        "sbc-admin",
                        "--password-stdin",
                        "--show-secret",
                    ],
                    cwd=ROOT,
                    env=dict(env),
                    input=f"{SYNTHETIC_ADMIN_PASSWORD}\n",
                    capture_output=True,
                    text=True,
                    timeout=timeout,
                    check=False,
                )
            except (OSError, subprocess.TimeoutExpired) as error:
                raise QualificationError(
                    "synthetic administrator bootstrap could not start"
                ) from error
            bootstrap_ms = round((time.monotonic() - bootstrap_started) * 1000)
            if bootstrap_proc.returncode != 0:
                raise QualificationError(
                    "synthetic administrator bootstrap failed: "
                    + bounded(bootstrap_proc.stderr or bootstrap_proc.stdout)
                )
            token_match = re.search(r"epk1_[A-Za-z0-9_-]+", bootstrap_proc.stdout)
            if token_match is None:
                raise QualificationError(
                    "synthetic administrator bootstrap returned no personal token"
                )
            agent_token = token_match.group(0)
            commands.append(
                CommandResult(
                    "bootstrap-admin",
                    (str(binary), "--config", str(config), "users", "bootstrap"),
                    0,
                    False,
                    bootstrap_ms,
                    "synthetic administrator bootstrap complete",
                )
            )
            server_env = _dedicated_checkpointer_server_environment(
                env, qualification_dedicated_checkpointer_mode
            )
            log_out = (root / "stdout.log").open("w", encoding="utf-8")
            log_err = (root / "stderr.log").open("w", encoding="utf-8")
            try:
                started = time.monotonic()
                process = subprocess.Popen(
                    [str(binary), "--config", str(config), "serve", "--verbose"],
                    cwd=ROOT,
                    env=server_env,
                    stdin=subprocess.DEVNULL,
                    stdout=log_out,
                    stderr=log_err,
                    start_new_session=True,
                    text=True,
                )
                _wait_ready(process, f"http://127.0.0.1:{port}/v1/healthz", timeout)
                report["startup_to_ready_ms"] = round(
                    (time.monotonic() - started) * 1000
                )
                diagnostic_session_cookie = (
                    _synthetic_admin_session_cookie(
                        port, SYNTHETIC_ADMIN_PASSWORD, timeout
                    )
                    if diagnose_publication_phases
                    or diagnose_publication_storage is not None
                    else None
                )
                for step_id, path in (
                    ("startup-readyz", "/v1/readyz"),
                    ("model-listing", "/v1/models"),
                ):
                    if step_id == "model-listing":
                        status, body = _http(
                            f"http://127.0.0.1:{port}{path}",
                            headers={"Authorization": f"Bearer {agent_token}"},
                        )
                    else:
                        status, body = _http(
                            f"http://127.0.0.1:{port}{path}",
                            headers={"Authorization": "Bearer q008-server-key"},
                        )
                    passed = status == 200 and (
                        step_id != "model-listing"
                        or all(model.encode() in body for model in MODELS.values())
                    )
                    report["functional"].append(
                        {
                            "id": step_id,
                            "status": "pass" if passed else "fail",
                            "http_status": status,
                            "body_bytes": len(body),
                        }
                    )
                    if not passed:
                        raise QualificationError(f"{step_id} returned HTTP {status}")
                samples.append(
                    resource_sample(
                        "before-warmup",
                        process,
                        database,
                        f"http://127.0.0.1:{port}/api/stats/runtime",
                        include_peak=benchmark_mode,
                    )
                )
                time.sleep(2.25)
                samples.append(
                    resource_sample(
                        "after-warmup",
                        process,
                        database,
                        f"http://127.0.0.1:{port}/api/stats/runtime",
                        include_peak=benchmark_mode,
                    )
                )
                for surface, model in MODELS.items():
                    status, body, elapsed_ms, ttft_ms = _request_timed(
                        port, surface, model, False, agent_token
                    )
                    passed = status == 200 and len(body) > 0
                    report["functional"].append(
                        {
                            "id": f"{surface}-finite",
                            "status": "pass" if passed else "fail",
                            "http_status": status,
                            "body_bytes": len(body),
                            "elapsed_ms": elapsed_ms,
                            "ttft_ms": ttft_ms,
                        }
                    )
                    workload_timings["finite_elapsed_ms"].append(elapsed_ms)
                    if ttft_ms is not None:
                        workload_timings["finite_ttft_ms"].append(ttft_ms)
                    if not passed:
                        raise QualificationError(
                            f"{surface} finite request returned HTTP {status}"
                        )
                for surface, model in MODELS.items():
                    status, body, elapsed_ms, ttft_ms = _request_timed(
                        port, surface, model, True, agent_token
                    )
                    markers = {
                        "chat_completions": b"[DONE]",
                        "responses": b"response.completed",
                        "messages": b"message_stop",
                    }
                    passed = status == 200 and markers[surface] in body
                    report["functional"].append(
                        {
                            "id": f"{surface}-stream",
                            "status": "pass" if passed else "fail",
                            "http_status": status,
                            "body_bytes": len(body),
                            "terminal_evidence": markers[surface] in body,
                            "elapsed_ms": elapsed_ms,
                            "ttft_ms": ttft_ms,
                        }
                    )
                    workload_timings["streaming_elapsed_ms"].append(elapsed_ms)
                    if ttft_ms is not None:
                        workload_timings["streaming_ttft_ms"].append(ttft_ms)
                    if not passed:
                        raise QualificationError(
                            f"{surface} stream lacked terminal evidence"
                        )
                for command_id, args in (
                    ("accounts-list", ("accounts", "list")),
                    ("modelinfo-list", ("modelinfo", "list")),
                    ("operator-stats", ("stats", "explain-dashboard", "--json")),
                    ("transcoding-stats", ("stats", "transcoding", "--json")),
                    ("runtime-status", ("runtime-status", "--json")),
                ):
                    result = _command(command_id, binary, config, env, args, timeout)
                    commands.append(result)
                    if result.status != "pass":
                        # Managed mode fences `/api/stats/runtime` behind a
                        # browser session: the server-key CLI is
                        # rejected with 401. That rejection is the expected
                        # managed fencing proof, not a qualification failure.
                        # Procfs/DB/WAL metrics are already captured via
                        # `resource_sample` (with `runtime_read_error` set);
                        # the full runtime projection remains available via
                        # browser session.
                        if command_id == "runtime-status" and (
                            "401" in result.reason
                            or "authentication failed" in result.reason.lower()
                            or "unauthorized" in result.reason.lower()
                        ):
                            report["functional"].append(
                                {
                                    "id": command_id,
                                    "status": "pass",
                                    "note": (
                                        "managed-fencing: server-key rejected, "
                                        "browser session required"
                                    ),
                                }
                            )
                            continue
                        raise QualificationError(f"{command_id}: {result.reason}")
                    report["functional"].append({"id": command_id, "status": "pass"})
                for path in (
                    "/",
                    "/static/dashboard.css",
                    "/static/dashboard.js",
                    "/static/chart.js",
                    "/static/favicon.svg",
                    "/static/theme.css?theme=Nord",
                ):
                    status, body = _http(
                        f"http://127.0.0.1:{port}{path}",
                        headers={"Authorization": "Bearer q008-server-key"},
                    )
                    # Managed mode fences the dashboard shell (`/`) behind a
                    # browser session; a 401 without a session is
                    # the expected fencing proof. Static assets stay public
                    # and must still pass.
                    if path == "/" and status == 401:
                        report["functional"].append(
                            {
                                "id": "dashboard-page",
                                "status": "pass",
                                "http_status": status,
                                "body_bytes": len(body),
                                "note": (
                                    "managed-fencing: dashboard shell "
                                    "requires browser session"
                                ),
                            }
                        )
                        continue
                    passed = status == 200 and len(body) > 0
                    dashboard_id = path.strip("/").replace("/", "-") or "page"
                    report["functional"].append(
                        {
                            "id": f"dashboard-{dashboard_id}",
                            "status": "pass" if passed else "fail",
                            "http_status": status,
                            "body_bytes": len(body),
                        }
                    )
                    if not passed:
                        raise QualificationError(
                            f"dashboard path {path} returned HTTP {status}"
                        )
                samples.append(
                    resource_sample(
                        "after-first-workload",
                        process,
                        database,
                        f"http://127.0.0.1:{port}/api/stats/runtime",
                        include_peak=benchmark_mode,
                    )
                )
                if diagnose_publication_phases:
                    benchmark_process = process
                    benchmark: dict[str, Any] = {
                        "sample_count": PUBLICATION_PHASE_SAMPLES,
                        "config_fixture": Path(config_fixture).name,
                        "diagnostic_mode": (
                            "persistence_m008_persist_journal"
                            if qualification_persist_journal_mode is not None
                            else "persistence_m007_dedicated_checkpointer"
                            if qualification_dedicated_checkpointer_mode is not None
                            else "publication_commit_checkpoint_phase"
                        ),
                        "wal_autocheckpoint_override_pages": (
                            qualification_wal_autocheckpoint_pages
                        ),
                        "cadence": benchmark_cadence_facts(content),
                        "runs": {},
                    }
                    if qualification_dedicated_checkpointer_mode is not None:
                        benchmark["dedicated_checkpointer_mode"] = (
                            qualification_dedicated_checkpointer_mode
                        )
                        benchmark["paired_binary_sha256"] = candidate_hash
                        benchmark["soft_threshold_frames"] = M007_SOFT_WAL_FRAMES
                        concurrency = _concurrent_finite_benchmark(
                            benchmark_process, port, agent_token
                        )
                        if concurrency["status"] != "measured":
                            raise QualificationError(
                                "M007 concurrency-4 benchmark did not complete"
                            )
                        benchmark["runs"]["concurrency_4"] = concurrency
                    if qualification_persist_journal_mode is not None:
                        benchmark["persist_journal_mode"] = (
                            qualification_persist_journal_mode
                        )
                        benchmark["sqlite_topology"] = {
                            "connections": 1,
                            "application_gates": 1,
                            "workers": 1,
                        }
                        benchmark["paired_binary_sha256"] = candidate_hash
                        benchmark["worker_io_attribution"] = (
                            diagnose_worker_io_attribution
                        )
                        if diagnose_persist_journal_steady_state:
                            concurrency = _concurrent_finite_benchmark(
                                process, port, agent_token
                            )
                            if concurrency["status"] != "measured":
                                raise QualificationError(
                                    "M008 concurrency-4 workload did not complete"
                                )
                            benchmark["runs"]["concurrency_4"] = concurrency
                    diagnostic_runtime_url = (
                        f"http://127.0.0.1:{port}/api/stats/runtime"
                    )
                    samples.append(
                        resource_sample(
                            "publication-phases-before-quiescence",
                            benchmark_process,
                            database,
                            diagnostic_runtime_url,
                            session_cookie=diagnostic_session_cookie,
                            include_peak=True,
                        )
                    )
                    benchmark["runs"]["direct_provider_control"] = (
                        _direct_provider_control(provider)
                    )
                    _diagnostic_finite_warmup(port, agent_token)
                    baseline_tasks = _wait_for_diagnostic_quiescence(
                        diagnostic_runtime_url,
                        session_cookie=diagnostic_session_cookie,
                    )
                    baseline_runtime = _runtime_json(
                        diagnostic_runtime_url,
                        session_cookie=diagnostic_session_cookie,
                    )
                    if baseline_runtime is None:
                        raise QualificationError(
                            "runtime snapshot was unavailable before Plan 239 batch"
                        )
                    baseline_database = _qualification_database_snapshot(
                        baseline_runtime
                    )
                    file_sizes_before = (
                        _database_file_sizes(database)
                        if qualification_persist_journal_mode is not None
                        else None
                    )
                    baseline_worker_io = (
                        _qualification_worker_io_attribution(baseline_runtime)
                        if qualification_persist_journal_mode is not None
                        else {"enabled": False}
                    )
                    if qualification_persist_journal_mode is not None and (
                        baseline_worker_io["enabled"] != diagnose_worker_io_attribution
                    ):
                        raise QualificationError("M008 attribution toggle mismatch")
                    baseline_sequence = baseline_database["latest_record_seq"]
                    baseline_maintenance = _qualification_checkpoint_maintenance(
                        baseline_runtime
                    )
                    m007_enabled = (
                        qualification_dedicated_checkpointer_mode == "candidate"
                    )
                    baseline_m007 = (
                        _qualification_dedicated_checkpointer(
                            baseline_runtime, enabled=m007_enabled
                        )
                        if qualification_dedicated_checkpointer_mode is not None
                        else None
                    )
                    if diagnose_checkpoint_maintenance and baseline_maintenance is None:
                        raise QualificationError(
                            "M001 maintenance evidence requires a candidate build "
                            "with the checkpoint_maintenance projection"
                        )
                    phase_run = _diagnostic_finite_batch(
                        port,
                        provider,
                        PUBLICATION_PHASE_SAMPLES,
                        benchmark_process,
                        database,
                        warmup=False,
                        wal_diagnostics=(
                            qualification_persist_journal_mode != "candidate"
                        ),
                        api_token=agent_token,
                    )
                    if (
                        phase_run["completed_count"] != PUBLICATION_PHASE_SAMPLES
                        or phase_run["timeout_count"] != 0
                        or phase_run["failed_count"] != 0
                    ):
                        raise QualificationError(
                            "Plan 239 measured batch did not contain 60 "
                            "successful requests: "
                            f"completed={phase_run['completed_count']}, "
                            f"timeouts={phase_run['timeout_count']}, "
                            f"failed={phase_run['failed_count']}"
                        )
                    final_runtime = _runtime_json(
                        diagnostic_runtime_url,
                        session_cookie=diagnostic_session_cookie,
                    )
                    if final_runtime is None:
                        raise QualificationError(
                            "runtime snapshot was unavailable after Plan 239 batch"
                        )
                    final_database = _qualification_database_snapshot(final_runtime)
                    final_worker_io = (
                        _qualification_worker_io_attribution(final_runtime)
                        if qualification_persist_journal_mode is not None
                        else {"enabled": False}
                    )
                    final_maintenance = _qualification_checkpoint_maintenance(
                        final_runtime
                    )
                    if diagnose_checkpoint_maintenance and final_maintenance is None:
                        raise QualificationError(
                            "M001 maintenance evidence requires a candidate build "
                            "with the checkpoint_maintenance projection"
                        )
                    maintenance_deltas = _checkpoint_maintenance_deltas(
                        baseline_maintenance, final_maintenance
                    )
                    records = _qualification_records_after(
                        final_runtime, baseline_sequence
                    )
                    correlation = _correlate_transaction_phases(
                        phase_run, records, PUBLICATION_PHASE_SAMPLES
                    )
                    final_m007 = (
                        _qualification_dedicated_checkpointer(
                            final_runtime, enabled=m007_enabled
                        )
                        if qualification_dedicated_checkpointer_mode is not None
                        else None
                    )
                    file_sizes_after = _database_file_sizes(database)
                    benchmark["effective"] = final_database["effective"]
                    if qualification_persist_journal_mode is not None:
                        expected_mode = (
                            "persist"
                            if qualification_persist_journal_mode == "candidate"
                            else "wal"
                        )
                        expected_sync = (
                            "EXTRA"
                            if qualification_persist_journal_mode == "candidate"
                            else "NORMAL"
                        )
                        actual = final_database["effective"]
                        if (
                            str(actual["journal_mode"]).lower() != expected_mode
                            or str(actual["synchronous"]).upper() != expected_sync
                        ):
                            raise QualificationError(
                                "M008 effective journal/synchronous pragmas "
                                "do not match mode"
                            )
                        benchmark["wal_checkpoint_metrics"] = (
                            "not_applicable"
                            if qualification_persist_journal_mode == "candidate"
                            else "applicable"
                        )
                        assert file_sizes_before is not None
                        benchmark["journal_file_bytes"] = {
                            "before": file_sizes_before,
                            "after_60_request_phase": file_sizes_after,
                            "delta": {
                                name: file_sizes_after[name] - file_sizes_before[name]
                                for name in file_sizes_after
                            },
                        }
                    benchmark["collector"] = {
                        "schema_version": final_database["schema_version"],
                        "capacity": final_database["collector_capacity"],
                        "baseline_record_seq": baseline_sequence,
                        "final_record_seq": final_database["latest_record_seq"],
                        "records_after_baseline": len(records),
                    }
                    if qualification_persist_journal_mode is not None:
                        attribution = _worker_io_attribution_deltas(
                            baseline_worker_io, final_worker_io
                        )
                        benchmark["worker_io_attribution"] = attribution
                    benchmark["runs"]["publication_phase_diagnostic"] = {
                        **phase_run,
                        **correlation,
                    }
                    if (
                        qualification_persist_journal_mode == "candidate"
                        and not diagnose_worker_io_attribution
                    ):
                        publication = correlation["publication_phase_summary"]
                        finalization = correlation["finalization_phase_summary"]
                        max_gate_wait = max(
                            publication["maximum_gate_wait_us"] or 0,
                            finalization["maximum_gate_wait_us"] or 0,
                        )
                        gates: dict[str, bool] = {
                            "request_p95_below_100_ms": (
                                isinstance(phase_run.get("p95_total_ms"), int)
                                and phase_run["p95_total_ms"] < 100
                            ),
                            "request_max_below_500_ms": (
                                isinstance(phase_run.get("maximum_total_ms"), int)
                                and phase_run["maximum_total_ms"] < 500
                            ),
                            "publication_commit_max_below_500_ms": (
                                (publication["maximum_commit_us"] or 0) < 500_000
                            ),
                            "finalization_commit_max_below_500_ms": (
                                (finalization["maximum_commit_us"] or 0) < 500_000
                            ),
                            "foreground_gate_wait_max_below_50_ms": (
                                max_gate_wait < 50_000
                            ),
                            "no_candidate_wal_or_shm": (
                                qualification_persist_journal_mode != "candidate"
                                or (
                                    file_sizes_after["wal"] == 0
                                    and file_sizes_after["shm"] == 0
                                )
                            ),
                        }
                        benchmark["candidate_phase_gates"] = gates
                        if not all(gates.values()):
                            report["findings"].append(
                                "M008 60-request candidate phase missed "
                                "one or more gates"
                            )
                    if baseline_m007 is not None and final_m007 is not None:
                        m007_deltas = _dedicated_checkpointer_deltas(
                            baseline_m007, final_m007
                        )
                        benchmark["dedicated_checkpointer"] = {
                            "baseline": baseline_m007,
                            "after_60_request_phase": final_m007,
                            "deltas": m007_deltas,
                        }
                        if m007_enabled:
                            publication = correlation["publication_phase_summary"]
                            finalization = correlation["finalization_phase_summary"]
                            max_gate_wait = max(
                                publication["maximum_gate_wait_us"] or 0,
                                finalization["maximum_gate_wait_us"] or 0,
                            )
                            gates = {
                                "request_p95_below_100_ms": (
                                    isinstance(phase_run.get("p95_total_ms"), int)
                                    and phase_run["p95_total_ms"] < 100
                                ),
                                "request_max_below_500_ms": (
                                    isinstance(phase_run.get("maximum_total_ms"), int)
                                    and phase_run["maximum_total_ms"] < 500
                                ),
                                "publication_commit_max_below_50_ms": (
                                    (publication["maximum_commit_us"] or 0) < 50_000
                                ),
                                "finalization_commit_max_below_50_ms": (
                                    (finalization["maximum_commit_us"] or 0) < 50_000
                                ),
                                "foreground_gate_wait_max_below_50_ms": (
                                    max_gate_wait < 50_000
                                ),
                                "passive_checkpoint_progress": (
                                    m007_deltas["passive_progress"] > 0
                                ),
                                "checkpoint_failures_zero": (
                                    m007_deltas["failures"] == 0
                                ),
                                "maximum_wal_frames_below_1000": (
                                    m007_deltas["maximum_log_frames"] < 1000
                                ),
                            }
                            benchmark["candidate_phase_gates"] = gates
                            if not all(gates.values()):
                                report["findings"].append(
                                    "M007 60-request phase missed gates"
                                )
                        if diagnose_dedicated_checkpointer_steady_state:
                            windows: list[dict[str, Any]] = [
                                {
                                    "window": 1,
                                    "requests": PUBLICATION_PHASE_SAMPLES,
                                    "summary": phase_run,
                                    "dedicated": final_m007,
                                    "wal": _wal_snapshot(database),
                                }
                            ]
                            for window_number in range(2, 6):
                                window = _diagnostic_finite_batch(
                                    port,
                                    provider,
                                    PUBLICATION_PHASE_SAMPLES,
                                    benchmark_process,
                                    database,
                                    warmup=False,
                                )
                                if (
                                    window["completed_count"]
                                    != PUBLICATION_PHASE_SAMPLES
                                    or window["timeout_count"] != 0
                                    or window["failed_count"] != 0
                                ):
                                    raise QualificationError(
                                        "M007 300-request steady-state window did not "
                                        "complete"
                                    )
                                window_runtime = _runtime_json(
                                    diagnostic_runtime_url, "q008-server-key"
                                )
                                if window_runtime is None:
                                    raise QualificationError(
                                        "M007 runtime snapshot missing after a "
                                        "steady-state window"
                                    )
                                window_m007 = _qualification_dedicated_checkpointer(
                                    window_runtime, enabled=True
                                )
                                windows.append(
                                    {
                                        "window": window_number,
                                        "requests": PUBLICATION_PHASE_SAMPLES,
                                        "summary": window,
                                        "dedicated": window_m007,
                                        "wal": _wal_snapshot(database),
                                    }
                                )
                            stabilized = resource_sample(
                                "m007-after-300-request-stabilization",
                                benchmark_process,
                                database,
                                diagnostic_runtime_url,
                                duration=stabilization_seconds,
                                include_peak=True,
                            )
                            samples.append(stabilized)
                            steady_runtime = _runtime_json(
                                diagnostic_runtime_url, "q008-server-key"
                            )
                            if steady_runtime is None:
                                raise QualificationError(
                                    "M007 runtime snapshot missing after stabilization"
                                )
                            steady_m007 = _qualification_dedicated_checkpointer(
                                steady_runtime, enabled=True
                            )
                            progress_windows = sum(
                                window["dedicated"]["passive_progress"]
                                > prior["passive_progress"]
                                for prior, window in zip(
                                    [final_m007]
                                    + [item["dedicated"] for item in windows[1:-1]],
                                    windows[1:],
                                    strict=True,
                                )
                            )
                            steady_gates = {
                                "five_60_request_windows": len(windows) == 5,
                                "all_requests_below_500_ms": all(
                                    isinstance(
                                        item["summary"].get("maximum_total_ms"), int
                                    )
                                    and item["summary"]["maximum_total_ms"] < 500
                                    for item in windows
                                ),
                                "checkpoint_progress_in_multiple_windows": (
                                    progress_windows >= 2
                                ),
                                "wal_frames_below_safety_ceiling": (
                                    steady_m007["max_log_frames"] < 1000
                                ),
                                "checkpoint_caught_up_after_writes": (
                                    steady_m007["last_checkpointed_frames"]
                                    >= steady_m007["last_log_frames"]
                                ),
                                "requests_and_reservations_converged": (
                                    stabilized["pending_requests"] in {0, None}
                                    and stabilized["active_reservations"] in {0, None}
                                ),
                                "checkpoint_failures_zero": steady_m007["failures"]
                                == 0,
                            }
                            benchmark["steady_state_300_requests"] = {
                                "window_count": len(windows),
                                "request_count": sum(
                                    item["requests"] for item in windows
                                ),
                                "windows": windows,
                                "final_dedicated": steady_m007,
                                "passive_progress_windows": progress_windows,
                                "stabilized_resources": {
                                    "thread_count": stabilized["thread_count"],
                                    "rss_bytes": stabilized["rss_bytes"],
                                    "peak_rss_bytes": stabilized.get("peak_rss_bytes"),
                                    "pending_requests": stabilized["pending_requests"],
                                    "active_reservations": stabilized[
                                        "active_reservations"
                                    ],
                                },
                                "gates": steady_gates,
                            }
                            if not all(steady_gates.values()):
                                report["findings"].append(
                                    "M007 300-request steady-state corpus missed "
                                    "one or more stated gates"
                                )
                    if diagnose_persist_journal_steady_state:
                        windows: list[dict[str, Any]] = [
                            {
                                "window": 1,
                                "summary": phase_run,
                                "file_bytes": file_sizes_after,
                            }
                        ]
                        for _ in range(4):
                            window = _diagnostic_finite_batch(
                                port,
                                provider,
                                PUBLICATION_PHASE_SAMPLES,
                                benchmark_process,
                                database,
                                warmup=False,
                                wal_diagnostics=False,
                            )
                            if (
                                window["completed_count"] != PUBLICATION_PHASE_SAMPLES
                                or window["timeout_count"] != 0
                                or window["failed_count"] != 0
                            ):
                                raise QualificationError(
                                    "M008 300-request steady-state corpus "
                                    "did not complete"
                                )
                            windows.append(
                                {
                                    "window": len(windows) + 1,
                                    "summary": window,
                                    "file_bytes": _database_file_sizes(database),
                                }
                            )
                        stabilized = resource_sample(
                            "m008-after-300-request-stabilization",
                            benchmark_process,
                            database,
                            diagnostic_runtime_url,
                            duration=stabilization_seconds,
                            include_peak=True,
                        )
                        samples.append(stabilized)
                        steady_gates = {
                            "five_60_request_windows": len(windows) == 5,
                            "all_window_p95_below_100_ms": all(
                                isinstance(item["summary"].get("p95_total_ms"), int)
                                and item["summary"]["p95_total_ms"] < 100
                                for item in windows
                            ),
                            "all_requests_below_500_ms": all(
                                isinstance(item["summary"].get("maximum_total_ms"), int)
                                and item["summary"]["maximum_total_ms"] < 500
                                for item in windows
                            ),
                            "requests_and_reservations_converged": (
                                stabilized["pending_requests"] in {0, None}
                                and stabilized["active_reservations"] in {0, None}
                            ),
                            "no_wal_or_shm_workload_path": all(
                                item["file_bytes"]["wal"] == 0
                                and item["file_bytes"]["shm"] == 0
                                for item in windows
                            ),
                            "rollback_journal_not_monotonically_growing": not all(
                                prior["file_bytes"]["journal"]
                                < current["file_bytes"]["journal"]
                                for prior, current in zip(
                                    windows, windows[1:], strict=False
                                )
                            ),
                        }
                        benchmark["steady_state_300_requests"] = {
                            "window_count": len(windows),
                            "request_count": sum(
                                item["summary"]["completed_count"] for item in windows
                            ),
                            "windows": windows,
                            "journal_max_bytes": max(
                                item["file_bytes"]["journal"] for item in windows
                            ),
                            "journal_final_bytes": windows[-1]["file_bytes"]["journal"],
                            "stabilized_resources": {
                                "thread_count": stabilized["thread_count"],
                                "rss_bytes": stabilized["rss_bytes"],
                                "peak_rss_bytes": stabilized.get("peak_rss_bytes"),
                                "pending_requests": stabilized["pending_requests"],
                                "active_reservations": stabilized[
                                    "active_reservations"
                                ],
                            },
                            "gates": steady_gates,
                        }
                        if not all(steady_gates.values()):
                            report["findings"].append(
                                "M008 300-request steady-state corpus "
                                "missed a stated gate"
                            )
                    if diagnose_checkpoint_maintenance:
                        benchmark["checkpoint_tuning"] = {
                            "poll_interval_s": qualification_checkpoint_interval_s,
                            "soft_threshold_frames": (
                                qualification_checkpoint_soft_frames
                            ),
                        }
                        benchmark["checkpoint_maintenance"] = {
                            "baseline": baseline_maintenance,
                            "final": final_maintenance,
                            "deltas": maintenance_deltas,
                        }
                    final_tasks = _runtime_task_snapshot(final_runtime)
                    task_deltas = _task_tick_deltas(baseline_tasks, final_tasks)
                    # Maintenance ticks are the measured subject, not
                    # contamination: per-record gate-wait phases already
                    # capture any foreground wait behind PASSIVE work.
                    exempt_tasks: set[str] = (
                        {"checkpoint"}
                        if diagnose_checkpoint_maintenance
                        or qualification_dedicated_checkpointer_mode is not None
                        or qualification_persist_journal_mode is not None
                        else set()
                    )
                    benchmark["task_quiescence"] = {
                        "wait_timeout_s": DIAGNOSTIC_QUIESCENCE_TIMEOUT,
                        "fixed_task_names": list(DIAGNOSTIC_TASK_NAMES),
                        "baseline": baseline_tasks,
                        "final": final_tasks,
                        "deltas": task_deltas,
                        "background_db_activity": any(
                            value.get("tick_count_delta", 0) > 0
                            for name, value in task_deltas.items()
                            if name not in exempt_tasks
                            and isinstance(value.get("tick_count_delta"), int)
                        ),
                    }
                    if benchmark["task_quiescence"]["background_db_activity"]:
                        raise QualificationError(
                            "Plan 239 measured batch was contaminated by a "
                            "background task"
                        )
                    samples.append(
                        resource_sample(
                            "after-publication-phases-diagnostic",
                            benchmark_process,
                            database,
                            diagnostic_runtime_url,
                            session_cookie=diagnostic_session_cookie,
                            include_peak=True,
                        )
                    )
                    stabilized = resource_sample(
                        "after-publication-phases-stabilization",
                        benchmark_process,
                        database,
                        diagnostic_runtime_url,
                        session_cookie=diagnostic_session_cookie,
                        duration=stabilization_seconds,
                        include_peak=True,
                    )
                    samples.append(stabilized)
                    if stabilized["pending_requests"] not in {0, None} or stabilized[
                        "active_reservations"
                    ] not in {0, None}:
                        raise QualificationError(
                            "Plan 239 request/reservation state did not converge"
                        )
                    benchmark["resource_summary"] = {
                        "final_pending_requests": stabilized["pending_requests"],
                        "final_active_reservations": stabilized["active_reservations"],
                        "final_finalization_jobs": stabilized["finalization_jobs"],
                        "final_rss_bytes": stabilized["rss_bytes"],
                        "final_peak_rss_bytes": stabilized.get("peak_rss_bytes"),
                    }
                    benchmark["interpretation"] = (
                        "qualification-only transaction phase correlation; no "
                        "production SQLite policy or performance threshold applied"
                    )
                    report["benchmark"] = benchmark
                elif diagnose_publication_storage is not None:
                    benchmark_process = process
                    benchmark: dict[str, Any] = {
                        "sample_count": diagnose_publication_storage,
                        "config_fixture": Path(config_fixture).name,
                        "diagnostic_mode": "publication_storage",
                        "database_storage": (
                            "isolated-filesystem"
                            if diagnostic_database_dir is not None
                            else "qualification-root"
                        ),
                        "cadence": benchmark_cadence_facts(content),
                        "runs": {},
                    }
                    diagnostic_runtime_url = (
                        f"http://127.0.0.1:{port}/api/stats/runtime"
                    )
                    samples.append(
                        resource_sample(
                            "publication-storage-before-quiescence",
                            benchmark_process,
                            database,
                            diagnostic_runtime_url,
                            include_peak=True,
                        )
                    )
                    direct_control = _direct_provider_control(provider)
                    benchmark["runs"]["direct_provider_control"] = direct_control
                    _diagnostic_finite_warmup(port)
                    baseline_tasks = _wait_for_diagnostic_quiescence(
                        diagnostic_runtime_url
                    )
                    publication_storage = _diagnostic_finite_batch(
                        port,
                        provider,
                        diagnose_publication_storage,
                        benchmark_process,
                        database,
                        warmup=False,
                    )
                    benchmark["runs"]["publication_storage_diagnostic"] = (
                        publication_storage
                    )
                    final_runtime = _runtime_json(
                        diagnostic_runtime_url, "q008-server-key"
                    )
                    final_tasks = _runtime_task_snapshot(final_runtime or {})
                    if not final_tasks:
                        raise QualificationError(
                            "runtime task snapshot was unavailable after diagnostic"
                        )
                    task_deltas = _task_tick_deltas(baseline_tasks, final_tasks)
                    benchmark["task_quiescence"] = {
                        "wait_timeout_s": DIAGNOSTIC_QUIESCENCE_TIMEOUT,
                        "fixed_task_names": list(DIAGNOSTIC_TASK_NAMES),
                        "baseline": baseline_tasks,
                        "final": final_tasks,
                        "deltas": task_deltas,
                        "background_db_activity": any(
                            value.get("tick_count_delta", 0) > 0
                            for value in task_deltas.values()
                            if isinstance(value.get("tick_count_delta"), int)
                        ),
                    }
                    benchmark["interpretation"] = (
                        "diagnostic-only publication/storage localization; no "
                        "runtime change or performance threshold applied"
                    )
                    samples.append(
                        resource_sample(
                            "after-publication-storage-diagnostic",
                            benchmark_process,
                            database,
                            diagnostic_runtime_url,
                            include_peak=True,
                        )
                    )
                    stabilized = resource_sample(
                        "after-publication-storage-stabilization",
                        benchmark_process,
                        database,
                        diagnostic_runtime_url,
                        duration=stabilization_seconds,
                        include_peak=True,
                    )
                    samples.append(stabilized)
                    if stabilized["pending_requests"] not in {0, None} or stabilized[
                        "active_reservations"
                    ] not in {0, None}:
                        raise QualificationError(
                            "publication/storage diagnostic state did not converge"
                        )
                    benchmark["resource_summary"] = {
                        "final_pending_requests": stabilized["pending_requests"],
                        "final_active_reservations": stabilized["active_reservations"],
                        "final_finalization_jobs": stabilized["finalization_jobs"],
                        "final_rss_bytes": stabilized["rss_bytes"],
                        "final_peak_rss_bytes": stabilized.get("peak_rss_bytes"),
                    }
                    report["benchmark"] = benchmark
                elif benchmark_samples:
                    benchmark_process = process
                    benchmark: dict[str, Any] = {
                        "sample_count": benchmark_samples,
                        "concurrency_batch_size": concurrency_requests,
                        "client_concurrency": concurrency_workers,
                        "database_storage": _path_storage_metadata(database),
                        "config_fixture": Path(config_fixture).name,
                        "provider_latency_profile": provider_latency_profile,
                        "cadence": benchmark_cadence_facts(content),
                        "runs": {},
                    }
                    benchmark_snapshots: list[dict[str, Any]] = []

                    def benchmark_sample(
                        label: str, duration: float = SAMPLE_SECONDS
                    ) -> None:
                        benchmark_snapshots.append(
                            resource_sample(
                                label,
                                benchmark_process,
                                database,
                                f"http://127.0.0.1:{port}/api/stats/runtime",
                                duration=duration,
                                include_peak=True,
                            )
                        )
                        samples.append(benchmark_snapshots[-1])

                    benchmark_sample("benchmark-baseline")
                    finite, finite_measured = _sequential_benchmark(
                        benchmark_process,
                        port,
                        NATIVE_FINITE_CASE,
                        benchmark_samples,
                        provider,
                        api_token=agent_token,
                    )
                    if not finite_measured:
                        raise QualificationError(
                            "native finite benchmark warm-up failed"
                        )
                    benchmark["runs"]["native_responses_finite"] = finite
                    benchmark_sample("after-native-responses-finite")
                    streaming, streaming_measured = _sequential_benchmark(
                        benchmark_process,
                        port,
                        NATIVE_STREAMING_CASE,
                        benchmark_samples,
                        provider,
                        api_token=agent_token,
                    )
                    if not streaming_measured:
                        raise QualificationError(
                            "native streaming benchmark warm-up failed"
                        )
                    benchmark["runs"]["native_responses_streaming"] = streaming
                    benchmark_sample("after-native-responses-streaming")
                    translated, translated_measured = _sequential_benchmark(
                        benchmark_process,
                        port,
                        TRANSLATED_STREAMING_CASE,
                        benchmark_samples,
                        provider,
                        api_token=agent_token,
                    )
                    benchmark["runs"]["translated_responses_to_messages_streaming"] = (
                        translated
                    )
                    if translated_measured:
                        benchmark_sample("after-translated-streaming")
                    principal_tokens = _configure_benchmark_principals(
                        binary=binary,
                        config=config,
                        env=env,
                        port=port,
                        admin_password=SYNTHETIC_ADMIN_PASSWORD,
                        admin_token=agent_token,
                        principal_count=benchmark_principals,
                        budget_mode=benchmark_budget_mode,
                        request_count=concurrency_requests,
                        timeout=timeout,
                    )
                    benchmark["principal_count"] = benchmark_principals
                    benchmark["budget_mode"] = benchmark_budget_mode
                    open_streams = (
                        _concurrent_open_stream_benchmark(
                            provider,
                            port,
                            client_concurrency=concurrency_workers,
                            request_count=concurrency_requests,
                            api_tokens=principal_tokens,
                        )
                        if provider_latency_profile == "paced-stream"
                        else _open_stream_not_measured(
                            "paced-stream profile is opt-in via "
                            "--provider-latency-profile paced-stream",
                            concurrency_workers,
                            concurrency_requests,
                        )
                    )
                    benchmark["runs"]["concurrent_native_responses_streaming"] = (
                        open_streams
                    )
                    if provider_latency_profile == "paced-stream":
                        benchmark_sample("after-concurrent-open-streams")
                    expected_rate_limited_count = None
                    if admission_fairness_rate_per_minute_per_principal is not None:
                        # Keep setup and warm-up work outside the measured policy.
                        # Rehash installs the limiter immediately before the
                        # concurrent batch, whose fresh principals each start
                        # with exactly one token at the selected 1/minute rate.
                        with config.open("a", encoding="utf-8") as config_file:
                            config_file.write(
                                "\n[admission_fairness]\n"
                                "requests_per_minute_per_principal = "
                                f"{admission_fairness_rate_per_minute_per_principal}\n"
                            )
                        rehash_result = _command(
                            "activate-admission-fairness",
                            binary,
                            config,
                            env,
                            ("rehash", "--json"),
                            timeout,
                        )
                        commands.append(rehash_result)
                        if rehash_result.status != "pass":
                            raise QualificationError(
                                "could not activate the measured admission policy"
                            )
                        expected_rate_limited_count = (
                            concurrency_requests - benchmark_principals
                        )
                        benchmark["admission_fairness"] = {
                            "requests_per_minute_per_principal": (
                                admission_fairness_rate_per_minute_per_principal
                            ),
                            "configuration": "live rehash immediately before batch",
                            "expected_initially_admitted": benchmark_principals,
                            "expected_rate_limited": expected_rate_limited_count,
                        }
                    concurrent = _concurrent_finite_benchmark(
                        benchmark_process,
                        port,
                        agent_token,
                        client_concurrency=concurrency_workers,
                        request_count=concurrency_requests,
                        competing_io_dir=root,
                        competing_io_mib_per_second=competing_io_mib_per_second,
                        competing_io_max_mib=competing_io_max_mib,
                        api_tokens=principal_tokens,
                        expected_rate_limited_count=expected_rate_limited_count,
                    )
                    benchmark["runs"]["concurrent_native_responses_finite"] = concurrent
                    if diagnose_finite_tail is not None:
                        benchmark_sample("before-finite-tail-diagnostic")
                        direct_control = _direct_provider_control(provider)
                        benchmark["runs"]["direct_provider_control"] = direct_control
                        finite_tail = _diagnostic_finite_batch(
                            port,
                            provider,
                            diagnose_finite_tail,
                            benchmark_process,
                        )
                        benchmark["runs"]["finite_tail_diagnostic"] = finite_tail
                        benchmark["finite_tail_diagnostic"] = {
                            "diagnostic_sample_count": diagnose_finite_tail,
                            "config_fixture": Path(config_fixture).name,
                            "direct_control_sample_count": DIRECT_CONTROL_SAMPLES,
                            "direct_control_warmups": DIRECT_CONTROL_WARMUPS,
                        }
                        benchmark_sample("after-finite-tail-diagnostic")
                    benchmark_sample("after-concurrency-4")
                    benchmark_sample(
                        "after-benchmark-stabilization", stabilization_seconds
                    )
                    stabilized = benchmark_snapshots[-1]
                    if stabilized["pending_requests"] not in {0, None} or stabilized[
                        "active_reservations"
                    ] not in {0, None}:
                        raise QualificationError(
                            "benchmark state did not converge after stabilization"
                        )
                    peak_values = [
                        int(value)
                        for value in (
                            sample.get("peak_rss_bytes")
                            for sample in benchmark_snapshots
                        )
                        if isinstance(value, int)
                    ]
                    benchmark["resource_summary"] = {
                        "baseline_rss_bytes": benchmark_snapshots[0]["rss_bytes"],
                        "final_rss_bytes": stabilized["rss_bytes"],
                        "baseline_peak_rss_bytes": benchmark_snapshots[0].get(
                            "peak_rss_bytes"
                        ),
                        "peak_rss_bytes": max(peak_values, default=None),
                        "final_pending_requests": stabilized["pending_requests"],
                        "final_active_reservations": stabilized["active_reservations"],
                        "final_finalization_jobs": stabilized["finalization_jobs"],
                    }
                    benchmark["interpretation"] = (
                        "descriptive loopback characterization; no performance "
                        "threshold applied"
                    )
                    report["benchmark"] = benchmark
                config.write_text(
                    content.replace("flush_interval_s = 2", "flush_interval_s = 3"),
                    encoding="utf-8",
                )
                result = _command(
                    "rehash", binary, config, env, ("rehash", "--json"), timeout
                )
                commands.append(result)
                if result.status != "pass":
                    raise QualificationError(f"rehash: {result.reason}")
                report["functional"].append(
                    {"id": "rehash-runtime-status", "status": "pass"}
                )
                result = _command(
                    "backup",
                    binary,
                    config,
                    _persist_journal_read_only_environment(env),
                    ("backup", "--output-dir", str(backup_dir)),
                    timeout,
                )
                commands.append(result)
                if result.status != "pass":
                    raise QualificationError(f"backup: {result.reason}")
                archives = sorted(backup_dir.glob("eggpool-backup-*.zip"))
                if not archives:
                    raise QualificationError("backup did not publish an archive")
                archive = archives[-1]
                with zipfile.ZipFile(archive) as archive_reader:
                    member_count = len(archive_reader.namelist())
                report["backup"] = {
                    "elapsed_ms": commands[-1].duration_ms,
                    "archive_size_bytes": archive.stat().st_size,
                    "archive_sha256": sha256(archive),
                    "member_count": member_count,
                }
                samples.append(
                    resource_sample(
                        "after-rehash-backup",
                        process,
                        database,
                        f"http://127.0.0.1:{port}/api/stats/runtime",
                        include_peak=benchmark_mode,
                    )
                )
                result = _command(
                    "stop-before-recovery",
                    binary,
                    config,
                    env,
                    ("stop", "--timeout", "30"),
                    timeout,
                )
                commands.append(result)
                if result.status != "pass":
                    raise QualificationError(f"stop-before-recovery: {result.reason}")
                if process.poll() is None:
                    raise QualificationError("candidate did not stop before recovery")
                report["functional"].append(
                    {"id": "graceful-stop-before-recovery", "status": "pass"}
                )
                process = None
                recovery_config = recovery_root / "config.toml"
                recovery_database = recovery_root / "usage.sqlite3"
                recovery_backup = recovery_root / "backups"
                recovery_backup.mkdir()
                recovery_archive = recovery_root / "recovered.zip"
                _rehome_archive(
                    archive,
                    recovery_archive,
                    source_database=database,
                    target_database=recovery_database,
                    source_backup=backup_dir,
                    target_backup=recovery_backup,
                    target_config=recovery_config,
                )
                recovery_config.write_text(
                    content.replace(str(database), str(recovery_database)).replace(
                        str(backup_dir), str(recovery_backup)
                    ),
                    encoding="utf-8",
                )
                recovery_env = _environment(recovery_root, recovery_config)
                result = _command(
                    "recover",
                    binary,
                    recovery_config,
                    recovery_env,
                    ("recover", str(recovery_archive)),
                    timeout,
                    input_text="y\n",
                )
                commands.append(result)
                if result.status != "pass" or not recovery_database.is_file():
                    raise QualificationError(f"recover: {result.reason}")
                report["functional"].append(
                    {
                        "id": "backup-recover-isolated",
                        "status": "pass",
                        "recovered_database": True,
                    }
                )
                result = _command(
                    "vacuum", binary, config, env, ("db", "vacuum"), timeout
                )
                commands.append(result)
                if result.status != "pass":
                    raise QualificationError(f"vacuum: {result.reason}")
                report["functional"].append(
                    {"id": "bounded-maintenance", "status": "pass"}
                )
                process = subprocess.Popen(
                    [str(binary), "--config", str(config), "serve", "--verbose"],
                    cwd=ROOT,
                    env=server_env,
                    stdin=subprocess.DEVNULL,
                    stdout=log_out,
                    stderr=log_err,
                    start_new_session=True,
                    text=True,
                )
                _wait_ready(process, f"http://127.0.0.1:{port}/v1/healthz", timeout)
                report["functional"].append(
                    {"id": "restart-reconcile", "status": "pass"}
                )
                for surface, model in list(MODELS.items())[:2]:
                    status, body, elapsed_ms, ttft_ms = _request_timed(
                        port, surface, model, False, agent_token
                    )
                    if status != 200 or not body:
                        raise QualificationError(
                            f"second workload {surface} failed with HTTP {status} "
                            f"({_safe_http_error_class(body)}; "
                            f"{_qualification_budget_rule_counts(database)})"
                        )
                    workload_timings["second_workload_elapsed_ms"].append(elapsed_ms)
                    if ttft_ms is not None:
                        workload_timings["second_workload_ttft_ms"].append(ttft_ms)
                samples.append(
                    resource_sample(
                        "after-second-workload",
                        process,
                        database,
                        f"http://127.0.0.1:{port}/api/stats/runtime",
                        include_peak=benchmark_mode,
                    )
                )
                result = _command(
                    "stop", binary, config, env, ("stop", "--timeout", "30"), timeout
                )
                commands.append(result)
                if result.status != "pass":
                    raise QualificationError(f"stop: {result.reason}")
                if process.poll() is None:
                    raise QualificationError(
                        "stop reported success but candidate remained running"
                    )
                report["functional"].append(
                    {"id": "graceful-shutdown", "status": "pass"}
                )
                if qualification_persist_journal_mode is not None:
                    report["database_integrity"] = _sqlite_integrity_checks(database)
                counts = _db_counts(database)
                if counts.get("pending_requests") not in {0, None} or counts.get(
                    "active_reservations"
                ) not in {0, None}:
                    raise QualificationError(
                        "request/reservation state did not converge"
                    )
                report["durable"] = counts
                report["status"] = "pass"
                if benchmark_samples:
                    benchmark_summary = cast(
                        "Mapping[str, Any]", report.get("benchmark", {})
                    )
                    runs = cast("Mapping[str, Any]", benchmark_summary.get("runs", {}))
                    concurrent = cast(
                        "Mapping[str, Any]",
                        runs.get("concurrent_native_responses_finite", {}),
                    )
                    if concurrent.get("status") != "measured":
                        report["status"] = "fail"
                    streaming = cast(
                        "Mapping[str, Any]",
                        runs.get("concurrent_native_responses_streaming", {}),
                    )
                    if (
                        benchmark_summary.get("provider_latency_profile")
                        == "paced-stream"
                        and streaming.get("status") != "measured"
                    ):
                        report["status"] = "fail"
                report["python_reference"] = {
                    "status": "not-run",
                    "reason": "optional same-board comparison was not supplied",
                }
                report["repeated_run_stability"] = {
                    "status": "pass",
                    "samples": len(samples),
                    "stabilization_seconds": stabilization_seconds,
                    "logical_leaks": False,
                    "rss_bytes": [sample["rss_bytes"] for sample in samples],
                    "fd_counts": [sample["open_fd_count"] for sample in samples],
                    "thread_counts": [sample["thread_count"] for sample in samples],
                    "interpretation": (
                        "bounded samples for release characterization; no fixed "
                        "performance threshold applied"
                    ),
                }
                report["request_workload_timings"] = {
                    "sample_count": sum(
                        len(values) for values in workload_timings.values()
                    ),
                    "elapsed_ms": workload_timings,
                    "interpretation": (
                        "bounded client-observed timings; first-byte values are "
                        "diagnostic characterization, not an SLA"
                    ),
                }
            finally:
                _stop(process, min(timeout, 5))
                log_out.close()
                log_err.close()
            if qualification_dedicated_checkpointer_mode == "candidate":
                server_logs = "\n".join(
                    (root / name).read_text(encoding="utf-8")
                    for name in ("stdout.log", "stderr.log")
                )
                close_observed = (
                    "M007 dedicated checkpointer close complete" in server_logs
                )
                close_succeeded = _dedicated_checkpointer_close_succeeded(server_logs)
                report["dedicated_close_result"] = {
                    "observed": close_observed,
                    "success": close_succeeded,
                }
                if not close_succeeded:
                    raise QualificationError(
                        "M007 dedicated connection close did not report success"
                    )
            environment["loopback_provider_requests"] = provider.requests
            if benchmark_mode:
                environment["loopback_provider_path_counts"] = provider.path_counts()
        report["resource_samples"] = samples
        report["commands"] = [item.as_dict(root, binary, database) for item in commands]
        report["isolated_temporary_root"] = True
        if benchmark_mode:
            end_board, _ = (
                board_metadata()
                if target_class == "sbc"
                else ordinary_server_metadata()
            )
            if end_board:
                report["environment"]["power_thermal_mode_celsius_end"] = end_board.get(
                    "power_thermal_mode_celsius"
                )
                report["environment"]["cpu_frequency_policy_end"] = end_board.get(
                    "cpu_frequency_policy"
                )
                report["environment"]["cpu_governor_end"] = end_board.get(
                    "cpu_governor"
                )
                if report["environment"].get("cpu_governor") != end_board.get(
                    "cpu_governor"
                ):
                    report["findings"].append(
                        "CPU frequency governor changed during run"
                    )
    if qualification_dedicated_checkpointer_mode == "candidate" and not (
        _m007_candidate_gates_pass(
            cast("Mapping[str, Any]", report.get("benchmark", {}))
        )
    ):
        report["status"] = "fail"
    if (
        qualification_persist_journal_mode == "candidate"
        and not diagnose_worker_io_attribution
    ):
        benchmark_report = cast("Mapping[str, Any]", report.get("benchmark", {}))
        raw_phase_gates = benchmark_report.get("candidate_phase_gates", {})
        phase_gates: Mapping[str, Any] = (
            cast("Mapping[str, Any]", raw_phase_gates)
            if isinstance(raw_phase_gates, Mapping)
            else {}
        )
        steady_report = cast("Any", benchmark_report.get("steady_state_300_requests"))
        steady_gates: Mapping[str, Any] = {}
        if isinstance(steady_report, Mapping):
            raw_steady_gates = cast("Any", steady_report).get("gates", {})
            if isinstance(raw_steady_gates, Mapping):
                steady_gates = cast("Mapping[str, Any]", raw_steady_gates)
        if not phase_gates or not all(value is True for value in phase_gates.values()):
            report["status"] = "fail"
        if diagnose_persist_journal_steady_state and (
            not all(value is True for value in steady_gates.values())
        ):
            report["status"] = "fail"
    return report


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--config-fixture", type=Path, default=DEFAULT_FIXTURE)
    parser.add_argument(
        "--target-class",
        choices=("sbc", "ordinary-server"),
        default="sbc",
        help="Host evidence profile; SBC remains the default qualification target.",
    )
    parser.add_argument("--expected-sha256")
    parser.add_argument(
        "--build-elapsed-ms",
        type=int,
        help="Elapsed time for an on-device release build, if measured.",
    )
    parser.add_argument(
        "--candidate-origin",
        choices=("on-device-release-build", "q005-qualified-aarch64-copy"),
        default="q005-qualified-aarch64-copy",
        help="How the release candidate was produced on or for the SBC.",
    )
    parser.add_argument("--timeout", type=float, default=COMMAND_TIMEOUT)
    parser.add_argument(
        "--benchmark-samples",
        type=_benchmark_sample_count,
        default=0,
        metavar="N",
        help="Run the optional physical-SBC benchmark with 1..100 samples.",
    )
    parser.add_argument(
        "--concurrency-workers",
        type=int,
        default=CONCURRENCY_WORKERS,
        metavar="N",
        help=(
            "Concurrent finite/open-stream workers, 1.."
            f"{CONCURRENCY_WORKERS_MAX} (benchmark mode only)."
        ),
    )
    parser.add_argument(
        "--provider-latency-profile",
        choices=("instant", "mixed-0-10-50ms", "paced-stream"),
        default="instant",
        help=(
            "Loopback upstream service profile; mixed cycles 0/0/0/10/10/50 ms, "
            "paced-stream delays first byte and paces native Responses deltas."
        ),
    )
    parser.add_argument(
        "--stabilization-seconds",
        type=float,
        default=STABILIZATION_SECONDS,
        metavar="SECONDS",
        help=(
            "Stabilization wait before a settling sample, in seconds "
            f"(default {STABILIZATION_SECONDS:g})."
        ),
    )
    parser.add_argument(
        "--concurrency-requests",
        type=int,
        default=CONCURRENCY_BATCH_SIZE,
        metavar="N",
        help=(
            "Concurrent finite/open-stream requests, workers.."
            f"{CONCURRENCY_REQUESTS_MAX} (benchmark mode only). "
            "p99 is reported only at 1000 or more completed observations."
        ),
    )
    parser.add_argument(
        "--competing-io-mib-per-second",
        type=int,
        default=0,
        metavar="N",
        help="Rate cap for same-filesystem competing writes, 1..4 MiB/s.",
    )
    parser.add_argument(
        "--competing-io-max-mib",
        type=int,
        default=0,
        metavar="N",
        help="Total competing-write cap, 1..128 MiB; requires a nonzero rate.",
    )
    parser.add_argument(
        "--benchmark-principals",
        type=int,
        default=1,
        metavar="N",
        help="Synthetic managed accounts used by the concurrent batch, 1..49.",
    )
    parser.add_argument(
        "--benchmark-budget-mode",
        choices=("none", "user", "global", "user-global"),
        default="none",
        help="Apply no budget, hard per-user, hard global, or both request budgets.",
    )
    parser.add_argument(
        "--admission-fairness-rate-per-minute-per-principal",
        type=int,
        metavar="N",
        help=(
            "For an ordinary-server benchmark, enable the 60-second short-window "
            "limiter immediately before the concurrent batch and measure expected "
            "429 rejections at this per-principal rate."
        ),
    )
    parser.add_argument(
        "--diagnose-finite-tail",
        type=_diagnose_sample_count,
        default=None,
        metavar="N",
        help=(
            "Run the diagnostic-only sequential finite-tail batch with 10..200 "
            "samples; requires --benchmark-samples and the benchmark fixture."
        ),
    )
    parser.add_argument(
        "--diagnose-publication-storage",
        type=_publication_storage_sample_count,
        default=None,
        metavar="N",
        help=(
            "Run the Plan 238 publication/storage diagnostic with 20..200 "
            "samples; requires the benchmark fixture and physical SBC gate."
        ),
    )
    parser.add_argument(
        "--diagnose-publication-phases",
        action="store_true",
        help=(
            "Run the Plan 239 qualification-only 60-request publication/"
            "finalization phase diagnostic; requires the benchmark fixture."
        ),
    )
    parser.add_argument(
        "--qualification-wal-autocheckpoint-pages",
        type=_qualification_wal_autocheckpoint_pages,
        default=None,
        metavar="N",
        help=(
            "Set the feature-only startup wal_autocheckpoint override for "
            "Plan 239 phase diagnostics (0..100000)."
        ),
    )
    parser.add_argument(
        "--qualification-checkpoint-interval-s",
        type=_qualification_checkpoint_interval_s,
        default=None,
        metavar="SECONDS",
        help=(
            "Set the feature-only maintenance checkpoint poll interval for "
            "persistence M001 tuning (1..3600 seconds); requires "
            "--diagnose-publication-phases."
        ),
    )
    parser.add_argument(
        "--qualification-checkpoint-soft-frames",
        type=_qualification_checkpoint_soft_frames,
        default=None,
        metavar="N",
        help=(
            "Set the feature-only WAL-frame soft threshold for persistence "
            "M001 tuning (1..1000); requires --diagnose-publication-phases."
        ),
    )
    parser.add_argument(
        "--diagnose-checkpoint-maintenance",
        action="store_true",
        help=(
            "Record M001 maintenance tick/frame evidence in the Plan 239 "
            "phase report and exempt checkpoint ticks from the contamination "
            "rule; requires --diagnose-publication-phases."
        ),
    )
    parser.add_argument(
        "--diagnose-dedicated-checkpointer",
        choices=("control", "candidate"),
        default=None,
        help=(
            "Run one M007 60-request same-binary topology phase; pair three "
            "control and three candidate invocations with "
            "--diagnose-publication-phases."
        ),
    )
    parser.add_argument(
        "--diagnose-dedicated-checkpointer-steady-state",
        action="store_true",
        help=(
            "On an M007 candidate invocation, extend the first 60-request "
            "phase to five bounded windows (300 requests total)."
        ),
    )
    parser.add_argument(
        "--diagnose-persist-journal",
        choices=("control", "candidate"),
        help="Run one isolated M008 WAL/NORMAL control or PERSIST/EXTRA phase.",
    )
    parser.add_argument(
        "--diagnose-persist-journal-steady-state",
        action="store_true",
        help="Run five bounded 60-request windows for an M008 candidate.",
    )
    parser.add_argument(
        "--diagnose-worker-io-attribution",
        action="store_true",
        help="Enable supplemental worker write_bytes attribution.",
    )
    parser.add_argument(
        "--diagnostic-database-dir",
        type=Path,
        default=None,
        metavar="DIR",
        help=(
            "Create only the diagnostic SQLite files in a temporary child of "
            "DIR; requires --diagnose-publication-phases or "
            "--diagnose-publication-storage."
        ),
    )
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    try:
        report = run_qualification(
            binary=args.binary,
            config_fixture=args.config_fixture,
            timeout=args.timeout,
            expected_sha256=args.expected_sha256,
            candidate_origin=args.candidate_origin,
            build_elapsed_ms=args.build_elapsed_ms,
            benchmark_samples=args.benchmark_samples,
            diagnose_finite_tail=args.diagnose_finite_tail,
            diagnose_publication_storage=args.diagnose_publication_storage,
            diagnose_publication_phases=args.diagnose_publication_phases,
            qualification_wal_autocheckpoint_pages=(
                args.qualification_wal_autocheckpoint_pages
            ),
            qualification_checkpoint_interval_s=(
                args.qualification_checkpoint_interval_s
            ),
            qualification_checkpoint_soft_frames=(
                args.qualification_checkpoint_soft_frames
            ),
            diagnose_checkpoint_maintenance=args.diagnose_checkpoint_maintenance,
            qualification_dedicated_checkpointer_mode=(
                args.diagnose_dedicated_checkpointer
            ),
            diagnose_dedicated_checkpointer_steady_state=(
                args.diagnose_dedicated_checkpointer_steady_state
            ),
            qualification_persist_journal_mode=args.diagnose_persist_journal,
            diagnose_persist_journal_steady_state=args.diagnose_persist_journal_steady_state,
            diagnose_worker_io_attribution=args.diagnose_worker_io_attribution,
            diagnostic_database_dir=args.diagnostic_database_dir,
            concurrency_workers=args.concurrency_workers,
            concurrency_requests=args.concurrency_requests,
            competing_io_mib_per_second=args.competing_io_mib_per_second,
            competing_io_max_mib=args.competing_io_max_mib,
            benchmark_principals=args.benchmark_principals,
            benchmark_budget_mode=args.benchmark_budget_mode,
            admission_fairness_rate_per_minute_per_principal=(
                args.admission_fairness_rate_per_minute_per_principal
            ),
            target_class=args.target_class,
            provider_latency_profile=args.provider_latency_profile,
            stabilization_seconds=args.stabilization_seconds,
        )
    except (OSError, QualificationError, ValueError, sqlite3.Error) as error:
        requested_benchmark = (
            args.diagnose_publication_storage is not None
            or args.diagnose_publication_phases
        )
        with contextlib.suppress(TypeError, ValueError):
            requested_benchmark = (
                requested_benchmark or int(str(args.benchmark_samples)) > 0
            )
        report = {
            "schema_version": SCHEMA_V2 if requested_benchmark else SCHEMA_V1,
            "plan": "SBC qualification",
            "manifest": MANIFEST_VERSION,
            "status": "fail",
            "reason": bounded(str(error)),
            # A failed cell keeps the posture it ran under and the window the
            # runner used, so a stub is readable without a second run.
            "environment": {
                "declared_capacity_posture": _fixture_capacity_posture(
                    args.config_fixture
                )
            },
            "repeated_run_stability": {
                "stabilization_seconds": args.stabilization_seconds
            },
        }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    print(json.dumps({"status": report.get("status"), "output": str(args.output)}))
    return 0 if report.get("status") == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(main())
