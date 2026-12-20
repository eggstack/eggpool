"""Non-shipping public-scale qualification matrix and functional smoke.

This runner records the SQLite, PostgreSQL single-node, and PostgreSQL
multi-node matrix. Functional-only checks are explicitly not capacity evidence.
The separate physical SBC refusal in qualification_sbc.py is unchanged.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import json
import os
import platform
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time
import tomllib
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import IO, TYPE_CHECKING, cast
from urllib.error import URLError
from urllib.parse import urlsplit
from urllib.request import urlopen

try:
    from scripts.qualification_public_candidate_comparison import (
        MAX_JSON_ITEMS,
        MAX_STRING_BYTES,
        JsonValue,
        sanitize_json,
    )
except ModuleNotFoundError:
    from qualification_public_candidate_comparison import (
        MAX_JSON_ITEMS,
        MAX_STRING_BYTES,
        JsonValue,
        sanitize_json,
    )

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

ROOT = Path(__file__).resolve().parents[1]
FIXTURE_ROOT = ROOT / "tests/tooling/fixtures/qualification"
DEFAULT_OUTPUT_ROOT = ROOT / "artifacts/qualification/public-production-m009"
DEFAULT_MATRIX_OUTPUT = DEFAULT_OUTPUT_ROOT / "matrix.json"
DEFAULT_STABILIZATION_SECONDS = 30.0
CONFIG_CHECK_TIMEOUT_SECONDS = 20.0
SERVER_READY_TIMEOUT_SECONDS = 20.0
CHILD_STOP_TIMEOUT_SECONDS = 2.0
TOPOLOGY_KEYS = ("sqlite_single", "postgres_single", "postgres_multi")
WORKLOADS = ("finite", "paced_stream")
CONCURRENCY_LEVELS = (64, 256, 1024)
DISPOSITIONS = frozenset({"pass", "fail", "blocked", "not_run"})
PUBLIC_PROFILES = frozenset({"public-invited", "public-paid"})
ENVIRONMENT_NAME = re.compile(r"^[A-Z_][A-Z0-9_]{0,127}$")
PROVIDER_PLACEHOLDER = "__PUBLIC_SCALE_PROVIDER_URL__"
DATABASE_PATH_PLACEHOLDER = "__PUBLIC_SCALE_DATABASE_PATH__"
PUBLIC_ORIGIN_TEMPLATE = "http://127.0.0.1:11300"


@dataclass(frozen=True)
class TopologySpec:
    key: str
    backend: str
    cluster_mode: str
    node_count: int
    fixture_name: str


TOPOLOGIES: tuple[TopologySpec, ...] = (
    TopologySpec(
        "sqlite_single",
        "sqlite",
        "single",
        1,
        "public-scale-sqlite.toml",
    ),
    TopologySpec(
        "postgres_single",
        "postgres",
        "single",
        1,
        "public-scale-postgres-single.toml",
    ),
    TopologySpec(
        "postgres_multi",
        "postgres",
        "multi",
        2,
        "public-scale-postgres-multi.toml",
    ),
)
TOPOLOGY_BY_KEY = {topology.key: topology for topology in TOPOLOGIES}

SCENARIOS: dict[str, tuple[str, ...]] = {
    "sqlite_single": (
        "node_stop",
        "node_kill",
        "client_cancellation",
        "stream_backpressure",
        "pool_saturation",
        "provider_failure_timeout",
        "shared_limit",
        "capacity_cap",
    ),
    "postgres_single": (
        "node_stop",
        "node_kill",
        "postgres_outage",
        "client_cancellation",
        "stream_backpressure",
        "pool_saturation",
        "provider_failure_timeout",
        "shared_limit",
        "capacity_cap",
    ),
    "postgres_multi": (
        "node_stop",
        "node_kill",
        "leader_failover",
        "postgres_outage",
        "client_cancellation",
        "stream_backpressure",
        "pool_saturation",
        "provider_failure_timeout",
        "shared_limit",
        "capacity_cap",
    ),
}
SCENARIO_WORKLOAD = {
    "node_stop": "paced_stream",
    "node_kill": "paced_stream",
    "leader_failover": "paced_stream",
    "postgres_outage": "finite",
    "client_cancellation": "paced_stream",
    "stream_backpressure": "paced_stream",
    "pool_saturation": "finite",
    "provider_failure_timeout": "finite",
    "shared_limit": "finite",
    "capacity_cap": "finite",
}
AUDIT_NAMES = (
    "ledger_postings",
    "balance_cache",
    "settlements",
    "credits",
    "plan_periods",
    "pending_requests",
    "active_reservations",
    "capacity_permits",
    "task_leader_fencing",
    "shared_limits",
    "authorization",
    "postgres_outage_fail_closed",
    "lease_fencing",
)


class FixtureRefusalError(ValueError):
    """A safe fixture refusal category; raw fixture values are never exposed."""

    def __init__(self, category: str) -> None:
        super().__init__(category)
        self.category = category


class RunnerTimeoutError(RuntimeError):
    """A bounded child-process timeout without its raw process output."""


class SanitizationFailureError(RuntimeError):
    """An artifact could not be safely reduced to the report schema."""


@dataclass(frozen=True)
class FixtureInfo:
    path: Path
    fixture_id: str
    sha256: str
    backend: str
    cluster_mode: str
    profile: str
    pool_max_connections: int | None
    provider_max_connections: int


@dataclass(frozen=True)
class NodePlan:
    node_id: str
    listen_port: int
    temp_directory_id: str
    directory: Path


def _mapping(value: object) -> Mapping[str, object] | None:
    if not isinstance(value, dict):
        return None
    source = cast("dict[object, object]", value)
    result: dict[str, object] = {}
    for key, item in source.items():
        if not isinstance(key, str):
            return None
        result[key] = item
    return result


def _safe_loopback_url(value: object, *, allow_placeholder: bool = False) -> bool:
    if not isinstance(value, str):
        return False
    if allow_placeholder and value == PROVIDER_PLACEHOLDER:
        return True
    try:
        parsed = urlsplit(value)
    except ValueError:
        return False
    try:
        port = parsed.port
    except ValueError:
        return False
    return (
        parsed.scheme in {"http", "https"}
        and parsed.hostname in {"127.0.0.1", "::1", "localhost"}
        and parsed.username is None
        and parsed.password is None
        and port != 0
        and not parsed.query
        and not parsed.fragment
    )


def inspect_fixture(path: Path, topology: TopologySpec) -> FixtureInfo:
    """Validate public posture, loopback safety, and disposable storage."""
    try:
        raw = path.read_bytes()
        document = tomllib.loads(raw.decode("utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
        raise FixtureRefusalError("fixture_unreadable_or_invalid_toml") from None

    root = _mapping(document)
    deployment = _mapping(root.get("deployment")) if root is not None else None
    if deployment is None or deployment.get("capacity") != "public":
        raise FixtureRefusalError("public_capacity_required")
    profile_value = deployment.get("profile")
    if not isinstance(profile_value, str) or profile_value not in PUBLIC_PROFILES:
        raise FixtureRefusalError("operator_public_profile_required")

    registration = _mapping(root.get("registration")) if root is not None else None
    origin = registration.get("base_url") if registration is not None else None
    if origin != PUBLIC_ORIGIN_TEMPLATE or not _safe_loopback_url(origin):
        raise FixtureRefusalError("loopback_public_origin_template_required")

    database = _mapping(root.get("database")) if root is not None else None
    if database is None:
        raise FixtureRefusalError("database_backend_required")
    backend_value = database.get("backend")
    if not isinstance(backend_value, str):
        raise FixtureRefusalError("database_backend_required")
    if "url" in database:
        raise FixtureRefusalError("inline_database_url_refused")
    if topology.key == "postgres_multi" and backend_value != "postgres":
        raise FixtureRefusalError("sqlite_fallback_refused")
    if backend_value != topology.backend:
        raise FixtureRefusalError("database_topology_mismatch")
    if backend_value == "sqlite":
        if database.get("path") != DATABASE_PATH_PLACEHOLDER:
            raise FixtureRefusalError("sqlite_path_must_be_temporary_template")
    elif backend_value == "postgres":
        if "path" in database:
            raise FixtureRefusalError("postgres_sqlite_path_refused")
        url_env = database.get("url_env")
        if not isinstance(url_env, str) or ENVIRONMENT_NAME.fullmatch(url_env) is None:
            raise FixtureRefusalError("named_database_url_environment_required")
        if (
            type(database.get("pool_max_connections")) is not int
            or not 1 <= cast("int", database.get("pool_max_connections")) <= 64
        ):
            raise FixtureRefusalError("postgres_pool_size_invalid")

    cluster = _mapping(root.get("cluster")) if root is not None else None
    cluster_mode = cluster.get("mode") if cluster is not None else None
    if cluster_mode != topology.cluster_mode:
        raise FixtureRefusalError("cluster_topology_mismatch")

    server = _mapping(root.get("server")) if root is not None else None
    if server is None or "api_key" in server:
        raise FixtureRefusalError("server_credential_must_use_environment")
    server_key_env = server.get("api_key_env")
    if (
        not isinstance(server_key_env, str)
        or ENVIRONMENT_NAME.fullmatch(server_key_env) is None
    ):
        raise FixtureRefusalError("server_credential_must_use_environment")
    if server.get("host") not in {"127.0.0.1", "::1", "localhost"}:
        raise FixtureRefusalError("loopback_server_bind_required")
    server_port = server.get("port")
    if type(server_port) is not int or not 1 <= server_port <= 65535:
        raise FixtureRefusalError("server_port_invalid")

    providers = _mapping(root.get("providers")) if root is not None else None
    if not providers:
        raise FixtureRefusalError("loopback_provider_required")
    provider_max_connections = 0
    for provider_value in providers.values():
        provider = _mapping(provider_value)
        if provider is None or not _safe_loopback_url(
            provider.get("base_url"), allow_placeholder=True
        ):
            raise FixtureRefusalError("loopback_provider_required")
        if "proxy_url" in provider or "proxy_url_env" in provider:
            raise FixtureRefusalError("provider_proxy_refused")
        max_connections = provider.get("max_connections")
        if type(max_connections) is not int or not 1 <= max_connections <= 1024:
            raise FixtureRefusalError("provider_pool_size_invalid")
        accounts_value = provider.get("accounts", [])
        if not isinstance(accounts_value, list) or not accounts_value:
            raise FixtureRefusalError("environment_account_credentials_required")
        enabled_account = False
        for account_value in cast("list[object]", accounts_value):
            account = _mapping(account_value)
            key_env = account.get("api_key_env") if account is not None else None
            enabled_value = (
                account.get("enabled", True) if account is not None else None
            )
            if (
                account is None
                or "api_key" in account
                or not isinstance(key_env, str)
                or ENVIRONMENT_NAME.fullmatch(key_env) is None
                or type(enabled_value) is not bool
                or "proxy_url" in account
                or "proxy_url_env" in account
            ):
                raise FixtureRefusalError("environment_account_credentials_required")
            enabled_account = enabled_account or enabled_value
        if enabled_account:
            provider_max_connections = max(provider_max_connections, max_connections)
    if provider_max_connections < 64:
        raise FixtureRefusalError("public_upstream_fan_in_required")

    pool_size_value = database.get("pool_max_connections")
    pool_size = pool_size_value if type(pool_size_value) is int else None
    return FixtureInfo(
        path=path.resolve(),
        fixture_id=path.name,
        sha256=hashlib.sha256(raw).hexdigest(),
        backend=backend_value,
        cluster_mode=cast("str", cluster_mode),
        profile=profile_value,
        pool_max_connections=pool_size,
        provider_max_connections=provider_max_connections,
    )


def _available_ports(count: int) -> tuple[int, ...]:
    sockets: list[socket.socket] = []
    ports: list[int] = []
    try:
        for _ in range(count):
            probe = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            probe.bind(("127.0.0.1", 0))
            sockets.append(probe)
            ports.append(int(probe.getsockname()[1]))
    finally:
        for probe in sockets:
            probe.close()
    return tuple(ports)


def build_node_plans(node_count: int, temp_root: Path) -> tuple[NodePlan, ...]:
    """Create unique harness IDs, loopback ports, and private node dirs."""
    if node_count < 1 or node_count > 8:
        raise ValueError("node count must be between 1 and 8")
    temp_root.mkdir(parents=True, exist_ok=True)
    run_id = uuid.uuid4().hex
    ports = _available_ports(node_count)
    plans: list[NodePlan] = []
    for index, port in enumerate(ports, start=1):
        directory_id = uuid.uuid4().hex
        directory = temp_root / directory_id
        directory.mkdir(mode=0o700)
        plans.append(
            NodePlan(
                node_id=f"{run_id[:12]}-node-{index:02d}",
                listen_port=port,
                temp_directory_id=directory_id,
                directory=directory,
            )
        )
    return tuple(plans)


def _render_server_port(content: str, listen_port: int) -> str:
    server_section = re.search(
        r"(?ms)^\[server\][ \t]*\n(?P<body>.*?)(?=^\[|\Z)", content
    )
    if server_section is None:
        raise FixtureRefusalError("server_section_missing")
    body = server_section.group("body")
    changed, replacements = re.subn(
        r"(?m)^(port[ \t]*=[ \t]*)\d+([ \t]*(?:#.*)?$)",
        rf"\g<1>{listen_port}\g<2>",
        body,
        count=1,
    )
    if replacements != 1:
        raise FixtureRefusalError("server_port_missing")
    return (
        content[: server_section.start("body")]
        + changed
        + content[server_section.end("body") :]
    )


def render_fixture(
    fixture: FixtureInfo,
    node: NodePlan,
    *,
    provider_port: int,
    database_path: Path | None,
) -> str:
    """Render only harness-owned loopback and temporary-path placeholders."""
    content = fixture.path.read_text(encoding="utf-8")
    content = content.replace(PROVIDER_PLACEHOLDER, f"http://127.0.0.1:{provider_port}")
    if DATABASE_PATH_PLACEHOLDER in content:
        if database_path is None:
            raise FixtureRefusalError("sqlite_database_path_required")
        content = content.replace(DATABASE_PATH_PLACEHOLDER, str(database_path))
    content = _render_server_port(content, node.listen_port)
    content = content.replace(
        PUBLIC_ORIGIN_TEMPLATE,
        f"http://127.0.0.1:{node.listen_port}",
    )
    if PROVIDER_PLACEHOLDER in content or DATABASE_PATH_PLACEHOLDER in content:
        raise FixtureRefusalError("fixture_template_not_fully_rendered")
    return content


def _node_identity_list(
    topology: TopologySpec, run_id: str, cell_key: str
) -> list[str]:
    return [
        f"{run_id[:8]}-{cell_key}-node-{index:02d}"
        for index in range(1, topology.node_count + 1)
    ]


def _unmeasured_metrics() -> dict[str, JsonValue]:
    return {
        "completed_requests": None,
        "requests_per_second": None,
        "p50_latency_ms": None,
        "p95_latency_ms": None,
        "p99_latency_ms": None,
        "ttft_p95_ms": None,
        "error_count": None,
        "refusal_count": None,
        "database_pool_wait_ms": None,
        "database_lock_wait_ms": None,
        "shared_limit_overhead_ms": None,
        "lease_overhead_ms": None,
        "capacity_permit_acquisitions": None,
        "expired_capacity_permits": None,
        "pending_requests": None,
        "active_reservations": None,
    }


def _audit_not_run() -> dict[str, JsonValue]:
    return {name: {"status": "not_run", "observed_count": None} for name in AUDIT_NAMES}


def _cell(
    topology: TopologySpec,
    run_id: str,
    fixture: FixtureInfo,
    *,
    workload: str,
    concurrency: int,
    load_shape: str,
    scenario: str | None,
    disposition: str,
    status_category: str,
    stabilization_seconds: float,
) -> dict[str, JsonValue]:
    cell_key = f"{workload}-c{concurrency}-{load_shape}"
    cell_id = f"{topology.key}-{cell_key}" + (f"-{scenario}" if scenario else "")
    aggregate = concurrency * topology.node_count
    per_node: list[JsonValue] = [
        {"node_id": node_id, "metrics": _unmeasured_metrics()}
        for node_id in _node_identity_list(topology, run_id, cell_id)
    ]
    return {
        "cell_id": cell_id,
        "topology": topology.key,
        "backend": topology.backend,
        "cluster_mode": topology.cluster_mode,
        "node_count": topology.node_count,
        "node_identity_kind": "runner_label_not_database_node_id",
        "node_identities": cast(
            "JsonValue", _node_identity_list(topology, run_id, cell_id)
        ),
        "fixture_id": fixture.fixture_id,
        "fixture_sha256": fixture.sha256,
        "client_concurrency_per_node": concurrency,
        "aggregate_client_concurrency": aggregate,
        "load_shape": load_shape,
        "workload": workload,
        "failure_scenario": scenario,
        "stabilization_window_seconds": stabilization_seconds,
        "per_node_metrics": per_node,
        "fleet_metrics": _unmeasured_metrics(),
        "correctness_audit": _audit_not_run(),
        "disposition": disposition,
        "status_category": status_category,
    }


def generate_matrix(
    fixture_info: Mapping[str, FixtureInfo],
    *,
    run_id: str,
    disposition: str,
    status_category: str,
    stabilization_seconds: float = DEFAULT_STABILIZATION_SECONDS,
) -> list[dict[str, JsonValue]]:
    """Generate finite, paced-stream, failure, and shared-limit/cap cells."""
    if disposition not in DISPOSITIONS:
        raise ValueError("unknown cell disposition")
    cells: list[dict[str, JsonValue]] = []
    for topology in TOPOLOGIES:
        fixture = fixture_info[topology.key]
        load_shapes = (
            ("per_node", "fleet_distributed")
            if topology.node_count > 1
            else ("per_node",)
        )
        for workload in WORKLOADS:
            for concurrency in CONCURRENCY_LEVELS:
                for load_shape in load_shapes:
                    cells.append(
                        _cell(
                            topology,
                            run_id,
                            fixture,
                            workload=workload,
                            concurrency=concurrency,
                            load_shape=load_shape,
                            scenario=None,
                            disposition=disposition,
                            status_category=status_category,
                            stabilization_seconds=stabilization_seconds,
                        )
                    )
        for scenario in SCENARIOS[topology.key]:
            cells.append(
                _cell(
                    topology,
                    run_id,
                    fixture,
                    workload=SCENARIO_WORKLOAD[scenario],
                    concurrency=64,
                    load_shape="scenario",
                    scenario=scenario,
                    disposition=disposition,
                    status_category=status_category,
                    stabilization_seconds=stabilization_seconds,
                )
            )
    return cells


def _host_facts() -> dict[str, JsonValue]:
    return {
        "hardware": {
            "architecture": platform.machine() or "unavailable",
            "processor_class": platform.processor() or "unavailable",
            "logical_cpu_count": os.cpu_count(),
        },
        "operating_system": platform.system() or "unavailable",
        "os_release": platform.release() or "unavailable",
        "kernel_version": platform.version()[:MAX_STRING_BYTES],
        "representative_linux_hardware_available": False,
    }


def _repository_facts() -> dict[str, JsonValue]:
    try:
        result = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=5.0,
            check=False,
        )
        commit = result.stdout.strip()
        if result.returncode != 0 or re.fullmatch(r"[0-9a-f]{40}", commit) is None:
            commit = "unavailable"
        status = subprocess.run(
            ["git", "status", "--porcelain"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=5.0,
            check=False,
        )
        dirty = status.returncode == 0 and bool(status.stdout.strip())
    except (OSError, subprocess.TimeoutExpired):
        return {"commit": "unavailable", "working_tree_dirty": None}
    return {"commit": commit, "working_tree_dirty": dirty}


def _binary_facts(binary: Path | None) -> dict[str, JsonValue]:
    if binary is None:
        return {"name": None, "sha256": None, "byte_size": None}
    try:
        digest = hashlib.sha256()
        size = 0
        with binary.open("rb") as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(block)
                size += len(block)
    except OSError:
        return {"name": binary.name, "sha256": None, "byte_size": None}
    return {"name": binary.name, "sha256": digest.hexdigest(), "byte_size": size}


def _fixture_report(fixtures: Mapping[str, FixtureInfo]) -> dict[str, JsonValue]:
    return {
        key: {
            "fixture_id": info.fixture_id,
            "sha256": info.sha256,
            "backend": info.backend,
            "cluster_mode": info.cluster_mode,
            "profile": info.profile,
            "pool_max_connections": info.pool_max_connections,
            "provider_max_connections": info.provider_max_connections,
        }
        for key, info in fixtures.items()
    }


def _matrix_disposition(functional_only: bool) -> tuple[str, str]:
    if functional_only:
        return "not_run", "functional_only_is_not_qualification"
    if platform.system().casefold() != "linux":
        return "blocked", "representative_linux_hardware_unavailable"
    return "not_run", "matrix_generated_without_load_execution"


def build_report(
    *,
    binary: Path | None,
    stabilization_seconds: float,
    functional_only: bool = False,
    functional_result: Mapping[str, JsonValue] | None = None,
) -> dict[str, JsonValue]:
    fixtures = {
        topology.key: inspect_fixture(
            FIXTURE_ROOT / topology.fixture_name,
            topology,
        )
        for topology in TOPOLOGIES
    }
    disposition, status_category = _matrix_disposition(functional_only)
    run_id = uuid.uuid4().hex
    report: dict[str, JsonValue] = {
        "schema_version": "qualification-public-scale.v1",
        "evidence_class": "functional_only"
        if functional_only
        else "qualification_matrix",
        "generated_at_unix_seconds": int(time.time()),
        "repository": _repository_facts(),
        "binary": _binary_facts(binary),
        "fixtures": _fixture_report(fixtures),
        "host": _host_facts(),
        "postgresql": {
            "service_version": "not_measured",
            "non_secret_settings": {
                "single_node_pool_max_connections": fixtures[
                    "postgres_single"
                ].pool_max_connections,
                "multi_node_pool_max_connections": fixtures[
                    "postgres_multi"
                ].pool_max_connections,
                "connection_limit": None,
                "tls_mode": "not_measured",
            },
        },
        "topologies": [
            {
                "topology": topology.key,
                "backend": topology.backend,
                "cluster_mode": topology.cluster_mode,
                "minimum_node_count": topology.node_count,
                "fixture_id": fixtures[topology.key].fixture_id,
                "fixture_sha256": fixtures[topology.key].sha256,
            }
            for topology in TOPOLOGIES
        ],
        "matrix": cast(
            "JsonValue",
            generate_matrix(
                fixtures,
                run_id=run_id,
                disposition=disposition,
                status_category=status_category,
                stabilization_seconds=stabilization_seconds,
            ),
        ),
    }
    if functional_result is not None:
        report["functional_only"] = cast("JsonValue", dict(functional_result))
    return report


def validate_report(report: Mapping[str, JsonValue]) -> None:
    if report.get("schema_version") != "qualification-public-scale.v1":
        raise SanitizationFailureError("report_schema_invalid")
    cells_value = report.get("matrix")
    if not isinstance(cells_value, list):
        raise SanitizationFailureError("report_matrix_missing")
    if len(cells_value) > MAX_JSON_ITEMS:
        raise SanitizationFailureError("report_matrix_exceeds_bound")
    for cell_value in cells_value:
        cell = _mapping(cell_value)
        if cell is None:
            raise SanitizationFailureError("report_cell_invalid")
        if cell.get("disposition") not in DISPOSITIONS:
            raise SanitizationFailureError("report_disposition_invalid")
        required = {
            "cell_id",
            "topology",
            "backend",
            "node_count",
            "client_concurrency_per_node",
            "aggregate_client_concurrency",
            "workload",
            "stabilization_window_seconds",
            "per_node_metrics",
            "fleet_metrics",
            "correctness_audit",
            "fixture_sha256",
        }
        if not required.issubset(cell):
            raise SanitizationFailureError("report_cell_schema_incomplete")


def _sanitize_report(report: Mapping[str, JsonValue]) -> dict[str, JsonValue]:
    safe_value = sanitize_json(dict(report))
    safe = _mapping(safe_value)
    if safe is None:
        raise SanitizationFailureError("report_sanitizer_rejected")
    typed_safe = cast("dict[str, JsonValue]", dict(safe))
    validate_report(typed_safe)
    return typed_safe


def write_report(path: Path, report: Mapping[str, JsonValue]) -> None:
    """Sanitize and validate before atomically publishing an artifact."""
    safe = _sanitize_report(report)
    serialized = json.dumps(safe, indent=2, sort_keys=True, allow_nan=False) + "\n"
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f".{path.name}.{uuid.uuid4().hex}.tmp")
    try:
        with temporary.open("x", encoding="utf-8") as stream:
            stream.write(serialized)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    except BaseException:
        with contextlib.suppress(OSError):
            temporary.unlink(missing_ok=True)
        raise


def _minimal_child_environment(
    root: Path, additions: Mapping[str, str] | None = None
) -> dict[str, str]:
    environment = {
        "PATH": os.defpath,
        "HOME": str(root),
        "TMPDIR": str(root),
        "XDG_CONFIG_HOME": str(root / "config-home"),
        "XDG_DATA_HOME": str(root / "data-home"),
        "XDG_STATE_HOME": str(root / "state-home"),
    }
    if additions is not None:
        for name, value in additions.items():
            if ENVIRONMENT_NAME.fullmatch(name) is None:
                raise ValueError("child environment additions must be named strings")
            environment[name] = value
    return environment


class ChildSupervisor:
    """Own every process group spawned by one run and always reap it."""

    def __init__(self) -> None:
        self._children: list[subprocess.Popen[bytes]] = []

    def __enter__(self) -> ChildSupervisor:
        return self

    def __exit__(self, _exc_type: object, _exc: object, _traceback: object) -> bool:
        self.stop_all()
        return False

    def spawn(
        self,
        command: Sequence[str],
        *,
        environment: Mapping[str, str],
        stdout: int | IO[bytes] | None = subprocess.DEVNULL,
        stderr: int | IO[bytes] | None = subprocess.DEVNULL,
    ) -> subprocess.Popen[bytes]:
        process = subprocess.Popen(
            list(command),
            cwd=ROOT,
            env=dict(environment),
            stdin=subprocess.DEVNULL,
            stdout=stdout,
            stderr=stderr,
            start_new_session=True,
        )
        self._children.append(process)
        return process

    def wait(self, process: subprocess.Popen[bytes], timeout: float) -> int:
        try:
            return process.wait(timeout=timeout)
        except subprocess.TimeoutExpired as error:
            raise RunnerTimeoutError("child_process_timeout") from error

    def stop(
        self,
        process: subprocess.Popen[bytes],
        timeout: float = CHILD_STOP_TIMEOUT_SECONDS,
    ) -> bool:
        if process.poll() is None:
            try:
                os.killpg(process.pid, signal.SIGTERM)
            except (ProcessLookupError, PermissionError, OSError):
                with contextlib.suppress(OSError):
                    process.terminate()
            try:
                process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except (ProcessLookupError, PermissionError, OSError):
                    with contextlib.suppress(OSError):
                        process.kill()
                try:
                    process.wait(timeout=timeout)
                except subprocess.TimeoutExpired:
                    return False
        if process.poll() is None:
            return False
        process.wait()
        return True

    def stop_all(self) -> None:
        failed = [
            process for process in reversed(self._children) if not self.stop(process)
        ]
        self._children.clear()
        if failed:
            raise RuntimeError("unable to reap all qualification child processes")


def _check_config(
    binary: Path,
    config: Path,
    environment: Mapping[str, str],
    children: ChildSupervisor,
) -> bool:
    process = children.spawn(
        (str(binary), "--config", str(config), "check-config"),
        environment=environment,
    )
    return children.wait(process, CONFIG_CHECK_TIMEOUT_SECONDS) == 0


def _wait_for_health(
    process: subprocess.Popen[bytes], port: int, timeout: float
) -> tuple[bool, int | None, int]:
    deadline = time.monotonic() + timeout
    probes = 0
    while time.monotonic() < deadline:
        if process.poll() is not None:
            return False, None, probes
        probes += 1
        try:
            with urlopen(
                f"http://127.0.0.1:{port}/v1/healthz",
                timeout=min(0.5, max(0.05, deadline - time.monotonic())),
            ) as response:
                if response.status == 200:
                    return True, response.status, probes
        except (OSError, URLError, ValueError):
            pass
    return False, None, probes


def _functional_smoke_environment(topology: TopologySpec, root: Path) -> dict[str, str]:
    additions = {
        "EGGPOOL_QUALIFICATION_SERVER_KEY": "functional-only-server-key",
        "EGGPOOL_QUALIFICATION_PROVIDER_KEY": "functional-only-provider-key",
    }
    if topology.backend == "postgres":
        additions["EGGPOOL_QUALIFICATION_DATABASE_URL"] = (
            "postgresql://qscale:functional-only@127.0.0.1:1/eggpool"
        )
    return _minimal_child_environment(root, additions)


def run_functional_smoke(
    *,
    binary: Path,
    topology: TopologySpec,
    fixture_path: Path,
) -> dict[str, JsonValue]:
    """Run parser-only PostgreSQL or a one-node SQLite health smoke."""
    result: dict[str, JsonValue] = {
        "evidence_class": "functional_only",
        "qualification_evidence": False,
        "topology": topology.key,
        "status": "blocked",
        "fixture_parser_status": "not_run",
        "runtime_started": False,
        "database_connection_tested": False,
        "nodes_started": 0,
        "http_health_status": None,
        "status_category": "not_run",
    }
    try:
        fixture = inspect_fixture(fixture_path, topology)
    except FixtureRefusalError as error:
        result["status_category"] = error.category
        return result
    result["fixture_id"] = fixture.fixture_id
    result["fixture_sha256"] = fixture.sha256
    absolute_binary = binary.expanduser().resolve()
    if not absolute_binary.is_file():
        result["status_category"] = "binary_unavailable"
        return result

    try:
        with tempfile.TemporaryDirectory(prefix="eggpool-public-scale-") as root_text:
            root = Path(root_text)
            for name in ("config-home", "data-home", "state-home"):
                (root / name).mkdir()
            node_plans = build_node_plans(topology.node_count, root / "nodes")
            node = node_plans[0]
            provider_port = _available_ports(1)[0]
            database_path = (
                node.directory / "usage.sqlite3"
                if topology.backend == "sqlite"
                else None
            )
            config_text = render_fixture(
                fixture,
                node,
                provider_port=provider_port,
                database_path=database_path,
            )
            config_path = node.directory / "config.toml"
            config_path.write_text(config_text, encoding="utf-8")
            environment = _functional_smoke_environment(topology, root)
            with ChildSupervisor() as children:
                if not _check_config(
                    absolute_binary, config_path, environment, children
                ):
                    result["fixture_parser_status"] = "fail"
                    result["status_category"] = "shipped_config_parser_rejected_fixture"
                    return result
                result["fixture_parser_status"] = "pass"
                if topology.backend == "postgres":
                    result["status_category"] = (
                        "postgresql_runtime_not_attempted_for_database_safety"
                    )
                    result["database_connection_tested"] = False
                    return result

                server = children.spawn(
                    (
                        str(absolute_binary),
                        "--config",
                        str(config_path),
                        "serve",
                        "--verbose",
                    ),
                    environment=environment,
                )
                healthy, status, probe_count = _wait_for_health(
                    server, node.listen_port, SERVER_READY_TIMEOUT_SECONDS
                )
                result["runtime_started"] = True
                result["nodes_started"] = 1
                result["health_probe_count"] = probe_count
                if healthy:
                    result["http_health_status"] = status
                    result["database_connection_tested"] = True
                    result["status"] = "pass"
                    result["status_category"] = "sqlite_health_smoke_completed"
                else:
                    result["status_category"] = "sqlite_health_boundary_not_observed"
                if not children.stop(server):
                    result["status"] = "fail"
                    result["status_category"] = "child_process_not_reaped"
                result["child_reaped"] = server.poll() is not None
    except (OSError, RunnerTimeoutError, RuntimeError):
        result["status_category"] = "functional_smoke_process_or_io_failure"
    return result


def _positive_seconds(value: str) -> float:
    try:
        parsed = float(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("seconds must be a positive number") from error
    if not 0 < parsed <= 600:
        raise argparse.ArgumentTypeError("seconds must be between 0 and 600")
    return parsed


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Generate the non-shipping public-scale matrix or run a clearly "
            "labelled functional-only smoke. No capacity claim is produced."
        )
    )
    parser.add_argument(
        "--functional-only",
        action="store_true",
        help="Run only the config-parser/SQLite health smoke; never capacity evidence.",
    )
    parser.add_argument(
        "--binary",
        type=Path,
        help="Shipped EggPool binary to identify or use for functional-only smoke.",
    )
    parser.add_argument(
        "--topology",
        choices=TOPOLOGY_KEYS,
        default="sqlite_single",
        help="Topology for --functional-only (default: sqlite_single).",
    )
    parser.add_argument(
        "--fixture",
        type=Path,
        help="Override the selected functional-only fixture.",
    )
    parser.add_argument(
        "--stabilization-seconds",
        type=_positive_seconds,
        default=DEFAULT_STABILIZATION_SECONDS,
        help=(
            "Recorded measurement window for future qualification cells (default: 30)."
        ),
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_MATRIX_OUTPUT,
        help="Sanitized JSON output path (default: artifacts/.../matrix.json).",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    binary = args.binary.expanduser().resolve() if args.binary is not None else None
    functional_result: Mapping[str, JsonValue] | None = None
    if args.functional_only:
        if binary is None:
            print("Functional-only mode requires --binary.", file=sys.stderr)
            return 2
        topology = TOPOLOGY_BY_KEY[args.topology]
        fixture_path = (
            args.fixture
            if args.fixture is not None
            else FIXTURE_ROOT / topology.fixture_name
        )
        functional_result = run_functional_smoke(
            binary=binary,
            topology=topology,
            fixture_path=fixture_path,
        )
    try:
        report = build_report(
            binary=binary,
            stabilization_seconds=args.stabilization_seconds,
            functional_only=args.functional_only,
            functional_result=functional_result,
        )
        write_report(args.output, report)
    except (
        FixtureRefusalError,
        OSError,
        SanitizationFailureError,
        ValueError,
        TypeError,
    ):
        print("Public-scale report was not published.", file=sys.stderr)
        return 2

    matrix = report.get("matrix")
    cell_count = len(matrix) if isinstance(matrix, list) else 0
    status = "functional_only" if args.functional_only else "matrix_recorded"
    print(
        json.dumps({"status": status, "cell_count": cell_count, "report_written": True})
    )
    if args.functional_only and functional_result is not None:
        return 0 if functional_result.get("status") == "pass" else 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
