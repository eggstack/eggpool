"""Non-shipping public-scale qualification matrix and functional smoke.

This runner records the SQLite, PostgreSQL single-node, and PostgreSQL
multi-node matrix. Functional-only checks are explicitly not capacity evidence.
The separate physical SBC refusal in qualification_sbc.py is unchanged.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import http.client
import json
import math
import os
import platform
import re
import select
import shutil
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
import urllib.parse
import uuid
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import IO, TYPE_CHECKING, cast
from urllib.error import URLError
from urllib.parse import parse_qsl, quote, unquote, urlsplit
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
    from collections.abc import Callable, Mapping, Sequence

ROOT = Path(__file__).resolve().parents[1]
FIXTURE_ROOT = ROOT / "tests/tooling/fixtures/qualification"
DEFAULT_OUTPUT_ROOT = ROOT / "artifacts/qualification/public-production-m009"
DEFAULT_MATRIX_OUTPUT = DEFAULT_OUTPUT_ROOT / "matrix.json"
DEFAULT_REPRODUCTION_OUTPUT = (
    ROOT / "artifacts/qualification/public-production-m020/reproduction.json"
)
REPRODUCTION_CONCURRENCY_GRID = (1024, 1025)
SHARED_LIMIT_GLOBAL_REQUESTS = 12
SHARED_LIMIT_MAX_COMPLETIONS = 14
LEADER_FAILOVER_TIMEOUT_SECONDS = 360.0
EXPIRED_NODE_LEASE_TIMEOUT_SECONDS = 45.0
LEADER_TICK_TIMEOUT_SECONDS = 60.0
BLOCKED_PROVISIONING_CATEGORIES = frozenset(
    {
        "representative_linux_hardware_unavailable",
        "postgresql_environment_missing",
        "postgresql_service_unavailable",
        "postgresql_client_unavailable",
        "postgresql_database_privilege_unavailable",
        "postgresql_unix_socket_endpoint_required_for_outage",
    }
)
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
BILLING_PLACEHOLDER = "__PUBLIC_SCALE_BILLING_URL__"
BILLING_TOKEN_ENV = "EGGPOOL_QUALIFICATION_BILLING_TOKEN"
DATABASE_PATH_PLACEHOLDER = "__PUBLIC_SCALE_DATABASE_PATH__"
FUNCTIONAL_DATABASE_URL_ENV = "EGGPOOL_QUALIFICATION_DATABASE_URL"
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
    "access_control",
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
    billing_token_env: str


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


def _safe_loopback_url(
    value: object,
    *,
    allow_placeholder: bool = False,
    placeholder: str = PROVIDER_PLACEHOLDER,
) -> bool:
    if not isinstance(value, str):
        return False
    if allow_placeholder and value == placeholder:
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
    if profile_value != "public-paid":
        raise FixtureRefusalError("public_paid_profile_required")

    billing = _mapping(root.get("billing")) if root is not None else None
    if billing is None:
        raise FixtureRefusalError("billing_configuration_required")
    if billing.get("endpoint") != BILLING_PLACEHOLDER or not _safe_loopback_url(
        billing.get("endpoint"), allow_placeholder=True, placeholder=BILLING_PLACEHOLDER
    ):
        raise FixtureRefusalError("loopback_billing_placeholder_required")
    if "token" in billing:
        raise FixtureRefusalError("inline_billing_credential_refused")
    if billing.get("token_env") != BILLING_TOKEN_ENV:
        raise FixtureRefusalError("named_billing_token_environment_required")
    if billing.get("allowance_accounting") is not True:
        raise FixtureRefusalError("billing_allowance_accounting_required")

    dashboard = _mapping(root.get("dashboard")) if root is not None else None
    if (
        dashboard is None
        or dashboard.get("enabled") is not True
        or dashboard.get("public") is not False
    ):
        raise FixtureRefusalError("private_enabled_dashboard_required")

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
        wire_surfaces = _mapping(provider.get("wire_surfaces"))
        responses_surface = (
            _mapping(wire_surfaces.get("openai_responses"))
            if wire_surfaces is not None
            else None
        )
        if (
            responses_surface is None
            or responses_surface.get("path_template") != "/responses"
        ):
            raise FixtureRefusalError("responses_wire_surface_required")
        model_wire = _mapping(provider.get("model_wire"))
        preference = (
            _mapping(model_wire.get("qscale-responses"))
            if model_wire is not None
            else None
        )
        if (
            preference is None
            or preference.get("preferred_surface") != "openai_responses"
            or preference.get("fixed") is not True
        ):
            raise FixtureRefusalError("responses_model_wire_preference_required")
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
        billing_token_env=cast("str", billing.get("token_env")),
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
    billing_port: int | None = None,
    database_path: Path | None,
) -> str:
    """Render only harness-owned loopback and temporary-path placeholders."""
    content = fixture.path.read_text(encoding="utf-8")
    content = content.replace(PROVIDER_PLACEHOLDER, f"http://127.0.0.1:{provider_port}")
    if BILLING_PLACEHOLDER in content:
        if billing_port is None:
            raise FixtureRefusalError("billing_port_required")
        content = content.replace(
            BILLING_PLACEHOLDER, f"http://127.0.0.1:{billing_port}"
        )
    if DATABASE_PATH_PLACEHOLDER in content:
        if database_path is None:
            raise FixtureRefusalError("sqlite_database_path_required")
        content = content.replace(DATABASE_PATH_PLACEHOLDER, str(database_path))
    content = _render_server_port(content, node.listen_port)
    content = content.replace(
        PUBLIC_ORIGIN_TEMPLATE,
        f"http://127.0.0.1:{node.listen_port}",
    )
    if (
        PROVIDER_PLACEHOLDER in content
        or BILLING_PLACEHOLDER in content
        or DATABASE_PATH_PLACEHOLDER in content
    ):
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


def _first_bounded_line(path: Path, limit: int = 128) -> str | None:
    try:
        with path.open("r", encoding="utf-8", errors="replace") as stream:
            line = stream.readline().strip()
    except OSError:
        return None
    if not line:
        return None
    return line[:limit]


def _linux_cpu_model() -> str | None:
    try:
        content = Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None
    for line in content.splitlines():
        if line.lower().startswith("model name") and ":" in line:
            value = line.split(":", 1)[1].strip()
            if value:
                return value[:128]
    return None


def _linux_memory_total_bytes() -> int | None:
    try:
        content = Path("/proc/meminfo").read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None
    first = content.splitlines()[0] if content else ""
    parts = first.split()
    if len(parts) >= 2 and parts[0].startswith("MemTotal"):
        try:
            kibibytes = int(parts[1])
        except ValueError:
            return None
        if kibibytes > 0:
            return kibibytes * 1024
    return None


def _virtualization_class() -> str:
    detect = shutil.which("systemd-detect-virt")
    if detect is None:
        return "unavailable"
    try:
        completed = subprocess.run(
            [detect], capture_output=True, text=True, timeout=5.0, check=False
        )
    except (OSError, subprocess.TimeoutExpired):
        return "unavailable"
    raw = completed.stdout.strip()
    if raw == "none":
        return "none"
    if re.fullmatch(r"[a-z0-9_-]{1,32}", raw or ""):
        return raw
    return "unknown"


def _host_facts() -> dict[str, JsonValue]:
    system = platform.system() or "unavailable"
    virtualization = _virtualization_class()
    containerized = Path("/.dockerenv").exists() or Path("/run/.containerenv").exists()
    representative = (
        system.casefold() == "linux" and virtualization == "none" and not containerized
    )
    processor = _linux_cpu_model() or platform.processor() or "unavailable"
    return {
        "hardware": {
            "architecture": platform.machine() or "unavailable",
            "processor_class": processor[:128],
            "logical_cpu_count": os.cpu_count(),
            "memory_total_bytes": _linux_memory_total_bytes(),
            "system_vendor": _first_bounded_line(Path("/sys/class/dmi/id/sys_vendor"))
            or "unavailable",
            "product_name": _first_bounded_line(Path("/sys/class/dmi/id/product_name"))
            or "unavailable",
        },
        "operating_system": system,
        "os_release": platform.release() or "unavailable",
        "kernel_version": platform.version()[:MAX_STRING_BYTES],
        "virtualization": virtualization,
        "containerized": containerized,
        "representative_linux_hardware_available": representative,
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
            "service_probe_status": "not_measured",
            "service_probe_category": None,
            "tls_mode": "not_measured",
            "socket_class": "not_measured",
            "pool_max_connections_by_topology": {
                "sqlite_single": None,
                "postgres_single": fixtures["postgres_single"].pool_max_connections,
                "postgres_multi": fixtures["postgres_multi"].pool_max_connections,
            },
            "connection_limit": None,
        },
        "run_mode": "matrix_generation",
        "qualification_evidence": False,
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
    cell_ids: set[str] = set()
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
        cell_id = cell.get("cell_id")
        if not isinstance(cell_id, str) or not cell_id.strip():
            raise SanitizationFailureError("report_cell_id_invalid")
        if cell_id in cell_ids:
            raise SanitizationFailureError("report_cell_id_duplicate")
        cell_ids.add(cell_id)


def _sanitize_report(report: Mapping[str, JsonValue]) -> dict[str, JsonValue]:
    validate_report(report)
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


def _functional_node_configs(
    fixture: FixtureInfo,
    topology: TopologySpec,
    root: Path,
) -> tuple[tuple[NodePlan, Path], ...]:
    node_plans = build_node_plans(topology.node_count, root / "nodes")
    provider_ports = _available_ports(topology.node_count)
    billing_ports = _available_ports(topology.node_count)
    configs: list[tuple[NodePlan, Path]] = []
    for node, provider_port, billing_port in zip(
        node_plans, provider_ports, billing_ports, strict=True
    ):
        database_path = (
            node.directory / "usage.sqlite3" if topology.backend == "sqlite" else None
        )
        config_text = render_fixture(
            fixture,
            node,
            provider_port=provider_port,
            billing_port=billing_port,
            database_path=database_path,
        )
        config_path = node.directory / "config.toml"
        config_path.write_text(config_text, encoding="utf-8")
        configs.append((node, config_path))
    return tuple(configs)


def _functional_smoke_environment(
    topology: TopologySpec,
    root: Path,
    *,
    database_url: str | None = None,
    runtime_index: int | None = None,
) -> dict[str, str]:
    additions = {
        "EGGPOOL_QUALIFICATION_SERVER_KEY": "functional-only-server-key",
        "EGGPOOL_QUALIFICATION_PROVIDER_KEY": "functional-only-provider-key",
        BILLING_TOKEN_ENV: "functional-only-billing-token",
    }
    if topology.backend == "postgres":
        additions[FUNCTIONAL_DATABASE_URL_ENV] = (
            database_url
            if database_url is not None
            else "postgresql://qscale:functional-only@127.0.0.1:1/eggpool"
        )
    environment = _minimal_child_environment(root, additions)
    runtime_name = "runtime" if runtime_index is None else f"r{runtime_index}"
    runtime_dir = root / runtime_name
    environment["EGGPOOL_RUNTIME_DIR"] = str(runtime_dir)
    environment["EGGPOOL_PID_FILE"] = str(runtime_dir / "eggpool.pid")
    return environment


def run_functional_smoke(
    *,
    binary: Path,
    topology: TopologySpec,
    fixture_path: Path,
    database_url: str | None = None,
) -> dict[str, JsonValue]:
    """Run parser checks, SQLite health, or supplied local PostgreSQL startup."""
    health_statuses: list[JsonValue] = []
    result: dict[str, JsonValue] = {
        "evidence_class": "functional_only",
        "qualification_evidence": False,
        "topology": topology.key,
        "status": "blocked",
        "fixture_parser_status": "not_run",
        "runtime_started": False,
        "database_connection_tested": False,
        "database_target_supplied": (
            database_url is not None and topology.backend == "postgres"
        ),
        "nodes_started": 0,
        "nodes_healthy": 0,
        "node_health_statuses": health_statuses,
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
                (root / name).mkdir(mode=0o700, exist_ok=True)
            node_configs = _functional_node_configs(fixture, topology, root)
            node_environments: list[dict[str, str]] = []
            for index, _config in enumerate(node_configs):
                (root / f"r{index}").mkdir(mode=0o700, exist_ok=True)
                node_environments.append(
                    _functional_smoke_environment(
                        topology,
                        root,
                        database_url=database_url,
                        runtime_index=index,
                    )
                )
            with ChildSupervisor() as children:
                for index, (_node, config_path) in enumerate(node_configs):
                    if not _check_config(
                        absolute_binary,
                        config_path,
                        node_environments[index],
                        children,
                    ):
                        result["fixture_parser_status"] = "fail"
                        result["status_category"] = (
                            "shipped_config_parser_rejected_fixture"
                        )
                        return result
                result["fixture_parser_status"] = "pass"
                if topology.backend == "postgres" and database_url is None:
                    result["status_category"] = (
                        "postgresql_runtime_not_attempted_for_database_safety"
                    )
                    result["database_connection_tested"] = False
                    return result

                servers: list[subprocess.Popen[bytes]] = []
                nodes_healthy = 0
                probe_total = 0
                healthy_all = True
                for index, (node, config_path) in enumerate(node_configs):
                    server = children.spawn(
                        (
                            str(absolute_binary),
                            "--config",
                            str(config_path),
                            "serve",
                            "--verbose",
                        ),
                        environment=node_environments[index],
                    )
                    servers.append(server)
                    result["nodes_started"] = len(servers)
                    healthy, status, probe_count = _wait_for_health(
                        server, node.listen_port, SERVER_READY_TIMEOUT_SECONDS
                    )
                    probe_total += probe_count
                    health_statuses.append(status)
                    if healthy:
                        nodes_healthy += 1
                        result["http_health_status"] = status
                    else:
                        healthy_all = False
                        break
                result["nodes_healthy"] = nodes_healthy
                result["health_probe_count"] = probe_total
                result["runtime_started"] = bool(servers)
                if healthy_all:
                    result["database_connection_tested"] = True
                    result["status"] = "pass"
                    result["status_category"] = (
                        "sqlite_health_smoke_completed"
                        if topology.backend == "sqlite"
                        else "postgresql_functional_health_smoke_completed"
                    )
                else:
                    result["status_category"] = (
                        "sqlite_health_boundary_not_observed"
                        if topology.backend == "sqlite"
                        else "postgresql_functional_health_boundary_not_observed"
                    )
                reaped = all(children.stop(server) for server in servers)
                if not reaped:
                    result["status"] = "fail"
                    result["status_category"] = "child_process_not_reaped"
                result["child_reaped"] = bool(servers) and all(
                    server.poll() is not None for server in servers
                )
    except (OSError, RunnerTimeoutError, RuntimeError):
        result["status_category"] = "functional_smoke_process_or_io_failure"
    return result


# ---------------------------------------------------------------------------
# Real load-matrix execution (non-shipping qualification tooling)
# ---------------------------------------------------------------------------

ADMIN_USERNAME = "qscale-admin"
MEMBER_USERNAME = "qscale-member"
POLICY_PROFILE_ID = "qscale-allow"
PLAN_ID = "qscale-plan"
MODEL_NAME = "qscale-responses"
FIXTURE_PROVIDER = "fixture"
ADMIN_PASSWORD = "Qscale-Admin-2026!"
MEMBER_PASSWORD = "Qscale-Member-2026!"
BILLING_TOKEN_VALUE = "qscale-billing-token"
SERVER_KEY_VALUE = "qscale-server-key"
PROVIDER_KEY_VALUE = "qscale-provider-key"
REQUEST_TIMEOUT_SECONDS = 30.0
MAX_RESPONSE_BYTES = 1_048_576
PACED_FIRST_BYTE_SECONDS = 0.025
PACED_DELTA_INTERVAL_SECONDS = 0.025
STREAM_DELTA_EVENTS: tuple[bytes, ...] = (
    b"event: response.output_text.delta\n"
    b'data: {"type":"response.output_text.delta","delta":"o"}\n\n',
    b"event: response.output_text.delta\n"
    b'data: {"type":"response.output_text.delta","delta":"k"}\n\n',
    b"event: response.output_text.delta\n"
    b'data: {"type":"response.output_text.delta","delta":"!"}\n\n',
)
STREAM_TERMINAL_EVENT = (
    b"event: response.completed\n"
    b'data: {"type":"response.completed","response":{"id":"qscale-stream",'
    b'"status":"completed","usage":{"input_tokens":1,"output_tokens":1,'
    b'"total_tokens":2}}}\n\n'
)
FINITE_RESPONSE_BODY = (
    b'{"id":"qscale-responses","object":"response","status":"completed",'
    b'"error":null,"model":"qscale-responses","output":[{"type":"message",'
    b'"id":"msg","status":"completed","role":"assistant","content":'
    b'[{"type":"output_text","text":"ok","annotations":[]}]}],'
    b'"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}}'
)
REQUEST_BODY_FINITE = (
    b'{"model":"qscale-responses","input":"ping","store":false,"max_output_tokens":16}'
)
REQUEST_BODY_STREAM = (
    b'{"model":"qscale-responses","input":"ping","store":false,"stream":true,'
    b'"max_output_tokens":16}'
)
SUPERVISOR_KEYS = (
    "active_jobs",
    "waiting_registrations",
    "capacity",
    "capacity_waits",
    "abandoned_registrations",
    "refused_registrations",
    "failed_jobs",
    "last_failure_present",
)
POOL_KEYS = (
    "capacity",
    "in_use",
    "idle",
    "acquire_count",
    "wait_count",
    "wait_total_ms",
    "wait_max_ms",
)
REFUSAL_MARKERS: tuple[bytes, ...] = (
    b"short_window_rate_limited",
    b"capacity_exhausted",
    b"capacity_queue_full",
    b"No eligible account was available",
    b"no eligible provider remained",
)


class ProvisioningError(RuntimeError):
    """A bounded, secret-free failure during cell provisioning or execution."""

    def __init__(self, category: str) -> None:
        super().__init__(category)
        self.category = category


class BrowserFlowError(RuntimeError):
    """A bounded, secret-free admin browser-flow failure."""


@dataclass(frozen=True)
class RequestOutcome:
    status: int | None
    category: str
    elapsed_ms: float
    ttft_ms: float | None
    refusal_code: str | None = None

    @property
    def completed(self) -> bool:
        return self.category == "completed"

    @property
    def refused(self) -> bool:
        return self.category == "refused"


@dataclass(frozen=True)
class _WaveResult:
    outcomes_by_node: list[list[RequestOutcome]]
    per_node_wall_seconds: list[float]
    total_wall_seconds: float


@dataclass(frozen=True, repr=False)
class _PostgresEndpoint:
    base_url: str = field(repr=False)
    scheme: str
    netloc: str = field(repr=False)
    user: str
    password: str | None = field(default=None, repr=False)
    host: str = ""
    port: int = 5432
    database: str = "postgres"
    sslmode: str = "disable"
    query: str = ""

    def __repr__(self) -> str:
        return "_PostgresEndpoint(<redacted>)"


@dataclass(frozen=True)
class _CellDatabase:
    backend: str
    sqlite_path: Path | None = None
    endpoint: _PostgresEndpoint | None = field(default=None, repr=False)
    database_name: str | None = None
    node_database_url: str | None = field(default=None, repr=False)


@dataclass(frozen=True)
class _HttpReply:
    status: int
    body: bytes
    headers: tuple[tuple[str, str], ...]


def _ms(seconds: float) -> float:
    return round(seconds * 1000.0, 3)


def _scalar(value: object) -> JsonValue:
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    return "unexpected_type"


def _is_refusal_body(status: int, body: bytes) -> bool:
    if status == 429:
        return True
    return any(marker in body for marker in REFUSAL_MARKERS)


def _bounded_error_code(payload: bytes) -> str | None:
    if not payload:
        return None
    try:
        parsed = json.loads(payload[:4096])
    except (ValueError, UnicodeDecodeError):
        return None
    if not isinstance(parsed, dict):
        return None
    parsed_mapping = cast("dict[str, object]", parsed)
    error = parsed_mapping.get("error")
    if not isinstance(error, dict):
        return None
    error_mapping = cast("dict[str, object]", error)
    code = error_mapping.get("code")
    if isinstance(code, str) and re.fullmatch(r"[a-z0-9_]{1,64}", code):
        return code
    return None


def _request_timed(
    *,
    port: int,
    token: str,
    stream: bool,
    timeout: float = REQUEST_TIMEOUT_SECONDS,
    cancel_after_first_chunk: bool = False,
    slow_reader: bool = False,
) -> RequestOutcome:
    started = time.monotonic()
    body = REQUEST_BODY_STREAM if stream else REQUEST_BODY_FINITE
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        headers = {
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "Accept": "text/event-stream" if stream else "application/json",
        }
        connection.request("POST", "/v1/responses", body=body, headers=headers)
        response = connection.getresponse()
        status = response.status
        first_byte: float | None = None
        collected = bytearray()
        terminal = False
        if stream:
            while True:
                chunk = response.read1(4096)
                if not chunk:
                    break
                if first_byte is None:
                    first_byte = time.monotonic()
                    if cancel_after_first_chunk:
                        elapsed = _ms(time.monotonic() - started)
                        return RequestOutcome(
                            status=status,
                            category="cancelled",
                            elapsed_ms=elapsed,
                            ttft_ms=elapsed,
                        )
                if len(collected) < 65536:
                    collected.extend(chunk[: 65536 - len(collected)])
                if slow_reader:
                    time.sleep(0.05)
            terminal = b"response.completed" in bytes(collected)
        else:
            raw = response.read(65536)
            if len(raw) <= 65536:
                collected.extend(raw)
            terminal = status == 200 and b'"status":"completed"' in bytes(collected)
        finished = time.monotonic()
        elapsed_ms = _ms(finished - started)
        ttft_ms = None if first_byte is None else _ms(first_byte - started)
        payload = bytes(collected)
        if status == 200:
            category = "completed" if terminal else "incomplete"
        elif status == 429 or _is_refusal_body(status, payload):
            category = "refused"
        elif 400 <= status < 500:
            category = "client_error"
        elif status >= 500:
            category = "server_error"
        else:
            category = "other"
        return RequestOutcome(
            status=status,
            category=category,
            elapsed_ms=elapsed_ms,
            ttft_ms=ttft_ms,
            refusal_code=None if status == 200 else _bounded_error_code(payload),
        )
    except TimeoutError:
        return RequestOutcome(
            status=None,
            category="timeout",
            elapsed_ms=_ms(time.monotonic() - started),
            ttft_ms=None,
        )
    except (OSError, http.client.HTTPException):
        return RequestOutcome(
            status=None,
            category="transport_error",
            elapsed_ms=_ms(time.monotonic() - started),
            ttft_ms=None,
        )
    finally:
        connection.close()


def _parallel_requests(
    ports: Sequence[int],
    token: str,
    *,
    stream: bool,
    total: int,
    cancel_after_first_chunk: bool = False,
    slow_reader: bool = False,
) -> tuple[list[list[RequestOutcome]], float]:
    per_node: list[list[RequestOutcome]] = [[] for _ in ports]
    if total <= 0 or not ports:
        return per_node, 0.0
    started = time.monotonic()

    def call(index: int) -> tuple[int, RequestOutcome]:
        port_index = index % len(ports)
        outcome = _request_timed(
            port=ports[port_index],
            token=token,
            stream=stream,
            cancel_after_first_chunk=cancel_after_first_chunk,
            slow_reader=slow_reader,
        )
        return port_index, outcome

    with ThreadPoolExecutor(max_workers=total) as pool:
        futures = [pool.submit(call, index) for index in range(total)]
        for future in futures:
            port_index, outcome = future.result()
            per_node[port_index].append(outcome)
    return per_node, time.monotonic() - started


def _percentile(values: list[float], percentile: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    rank = math.ceil(percentile / 100.0 * len(ordered))
    index = max(0, min(len(ordered) - 1, rank - 1))
    return ordered[index]


def _metrics_from_outcomes(
    outcomes: Sequence[RequestOutcome], wall_seconds: float
) -> dict[str, JsonValue]:
    metrics = _unmeasured_metrics()
    completed = sum(1 for outcome in outcomes if outcome.completed)
    refused = sum(1 for outcome in outcomes if outcome.refused)
    cancelled = sum(1 for outcome in outcomes if outcome.category == "cancelled")
    errors = len(outcomes) - completed - refused - cancelled
    latencies = [outcome.elapsed_ms for outcome in outcomes]
    ttfts = [outcome.ttft_ms for outcome in outcomes if outcome.ttft_ms is not None]
    status_counts: dict[str, int] = {}
    category_counts: dict[str, int] = {}
    refusal_code_counts: dict[str, int] = {}
    for outcome in outcomes:
        status_key = "none" if outcome.status is None else str(outcome.status)
        status_counts[status_key] = status_counts.get(status_key, 0) + 1
        category_counts[outcome.category] = category_counts.get(outcome.category, 0) + 1
        if outcome.refusal_code is not None:
            refusal_code_counts[outcome.refusal_code] = (
                refusal_code_counts.get(outcome.refusal_code, 0) + 1
            )
    metrics["completed_requests"] = completed
    metrics["requests_per_second"] = (
        round(completed / wall_seconds, 3) if wall_seconds > 0 else None
    )
    metrics["p50_latency_ms"] = _percentile(latencies, 50.0)
    metrics["p95_latency_ms"] = _percentile(latencies, 95.0)
    metrics["p99_latency_ms"] = _percentile(latencies, 99.0)
    metrics["ttft_p95_ms"] = _percentile(ttfts, 95.0)
    metrics["error_count"] = errors
    metrics["refusal_count"] = refused
    metrics["status_counts"] = cast("JsonValue", status_counts)
    metrics["category_counts"] = cast("JsonValue", category_counts)
    metrics["refusal_code_counts"] = cast("JsonValue", refusal_code_counts)
    metrics["cancelled_count"] = cancelled
    return metrics


def _apply_pool_wait(metrics: dict[str, JsonValue], wait_ms: float | None) -> None:
    if wait_ms is not None:
        metrics["database_pool_wait_ms"] = round(wait_ms, 3)


def _pool_wait_delta(
    before: Mapping[str, JsonValue], after: Mapping[str, JsonValue]
) -> float | None:
    before_pool = _mapping(before.get("database_pool"))
    after_pool = _mapping(after.get("database_pool"))
    if before_pool is None or after_pool is None:
        return None
    before_value = before_pool.get("wait_total_ms")
    after_value = after_pool.get("wait_total_ms")
    if type(before_value) is not int or type(after_value) is not int:
        return None
    delta = after_value - before_value
    return float(delta if delta >= 0 else after_value)


def _http_request(
    port: int,
    method: str,
    path: str,
    *,
    headers: Mapping[str, str] | None = None,
    body: bytes | None = None,
    timeout: float = 10.0,
) -> _HttpReply:
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        connection.request(method, path, body=body, headers=dict(headers or {}))
        response = connection.getresponse()
        raw = response.read(MAX_RESPONSE_BYTES + 1)
        if len(raw) > MAX_RESPONSE_BYTES:
            raw = raw[:MAX_RESPONSE_BYTES]
        return _HttpReply(
            status=response.status,
            body=raw,
            headers=tuple(response.getheaders()),
        )
    finally:
        connection.close()


def _http_get_json(
    port: int, path: str, session_cookie: str
) -> dict[str, object] | None:
    try:
        reply = _http_request(
            port,
            "GET",
            path,
            headers={"Cookie": f"eggpool_session={session_cookie}"},
            timeout=5.0,
        )
    except (OSError, http.client.HTTPException):
        return None
    if reply.status != 200:
        return None
    try:
        parsed = cast("object", json.loads(reply.body.decode("utf-8")))
    except (UnicodeDecodeError, ValueError):
        return None
    mapping = _mapping(parsed)
    return None if mapping is None else dict(mapping)


def _int_mapping_value(mapping: Mapping[str, object], key: str) -> int:
    value = mapping.get(key)
    return value if type(value) is int else 0


def _capture_runtime(port: int, session_cookie: str) -> dict[str, JsonValue]:
    payload = _http_get_json(port, "/api/stats/runtime", session_cookie)
    if payload is None:
        return {
            "observed": False,
            "status": None,
            "supervisor": None,
            "database_pool": None,
            "runtime_manager_present": False,
            "task_count": 0,
            "task_in_tick_count": 0,
            "capacity_key_count": 0,
            "capacity_active_total": 0,
            "capacity_max_observed_total": 0,
            "capacity_queued_total": 0,
            "capacity_overflow_total": 0,
        }
    supervisor_mapping = _mapping(payload.get("finalization_supervisor"))
    pool_mapping = _mapping(payload.get("database_pool"))
    manager_mapping = _mapping(payload.get("runtime_manager"))
    supervisor: JsonValue = None
    if supervisor_mapping is not None:
        supervisor = cast(
            "JsonValue",
            {key: _scalar(supervisor_mapping.get(key)) for key in SUPERVISOR_KEYS},
        )
    pool: JsonValue = None
    if pool_mapping is not None:
        pool = cast(
            "JsonValue",
            {key: _scalar(pool_mapping.get(key)) for key in POOL_KEYS},
        )
    task_count = 0
    task_in_tick_count = 0
    tasks_value = manager_mapping.get("tasks") if manager_mapping is not None else None
    if isinstance(tasks_value, list):
        for item in cast("list[object]", tasks_value):
            task = _mapping(item)
            if task is None:
                continue
            task_count += 1
            if task.get("in_tick") is True:
                task_in_tick_count += 1
    capacity_key_count = 0
    capacity_active_total = 0
    capacity_max_observed_total = 0
    capacity_queued_total = 0
    capacity_overflow_total = 0
    capacity_value = (
        manager_mapping.get("capacity") if manager_mapping is not None else None
    )
    if isinstance(capacity_value, list):
        for item in cast("list[object]", capacity_value):
            entry = _mapping(item)
            if entry is None:
                continue
            capacity_key_count += 1
            capacity_active_total += _int_mapping_value(entry, "active")
            capacity_max_observed_total += _int_mapping_value(entry, "max_observed")
            capacity_queued_total += _int_mapping_value(entry, "queued")
            capacity_overflow_total += _int_mapping_value(entry, "overflow_count")
    return {
        "observed": True,
        "status": _scalar(payload.get("status")),
        "supervisor": supervisor,
        "database_pool": pool,
        "runtime_manager_present": manager_mapping is not None,
        "task_count": task_count,
        "task_in_tick_count": task_in_tick_count,
        "capacity_key_count": capacity_key_count,
        "capacity_active_total": capacity_active_total,
        "capacity_max_observed_total": capacity_max_observed_total,
        "capacity_queued_total": capacity_queued_total,
        "capacity_overflow_total": capacity_overflow_total,
    }


class _BrowserSession:
    """Cookie/CSRF-maintaining loopback HTTP session without redirects."""

    def __init__(self, port: int) -> None:
        self.port = port
        self.cookies: dict[str, str] = {}

    @property
    def origin(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def csrf(self) -> str:
        value = self.cookies.get("eggpool_csrf")
        if value is None:
            raise BrowserFlowError("csrf_cookie_missing")
        return value

    def request(
        self,
        method: str,
        path: str,
        *,
        form: Mapping[str, str] | None = None,
    ) -> _HttpReply:
        headers: dict[str, str] = {
            "Origin": self.origin,
            "Referer": f"{self.origin}{path}",
        }
        body: bytes | None = None
        if form is not None:
            body = urllib.parse.urlencode(dict(form)).encode("utf-8")
            headers["Content-Type"] = "application/x-www-form-urlencoded"
        if self.cookies:
            headers["Cookie"] = "; ".join(
                f"{name}={value}" for name, value in self.cookies.items()
            )
        try:
            reply = _http_request(
                self.port, method, path, headers=headers, body=body, timeout=10.0
            )
        except (OSError, http.client.HTTPException) as error:
            raise BrowserFlowError("browser_transport_failed") from error
        for name, value in reply.headers:
            if name.casefold() != "set-cookie":
                continue
            pair = value.split(";", 1)[0]
            key, separator, cookie_value = pair.partition("=")
            if not separator:
                continue
            key = key.strip()
            if not key:
                continue
            if cookie_value:
                self.cookies[key] = cookie_value
            else:
                self.cookies.pop(key, None)
        return reply

    def login(self, username: str, password: str) -> None:
        reply = self.request(
            "POST", "/login", form={"username": username, "password": password}
        )
        if reply.status != 303:
            raise BrowserFlowError(f"login_status_{reply.status}")
        if "eggpool_session" not in self.cookies or "eggpool_csrf" not in self.cookies:
            raise BrowserFlowError("login_cookies_missing")

    def post_form(self, path: str, fields: Mapping[str, str]) -> _HttpReply:
        merged = dict(fields)
        merged["csrf"] = self.csrf()
        return self.request("POST", path, form=merged)

    def clone_add_cookie(self, name: str, value: str) -> _BrowserSession:
        clone = _BrowserSession(self.port)
        if value:
            clone.cookies[name] = value
        return clone


class _LoopbackServer(ThreadingHTTPServer):
    request_queue_size = 2048
    allow_reuse_address = True


class LoopbackProvider:
    """Loopback-only provider fixture with paced streams and failure cadence."""

    def __init__(
        self,
        *,
        fail_every: int = 0,
        response_delay_seconds: float = 0.0,
    ) -> None:
        self.fail_every = fail_every
        self.response_delay_seconds = response_delay_seconds
        self._lock = threading.Lock()
        self.requests_total = 0
        self.finite_total = 0
        self.stream_total = 0
        self.completed_total = 0
        self.failed_total = 0
        self.active_streams = 0
        self.peak_active_streams = 0
        self.active_requests = 0
        self.peak_active_requests = 0
        provider = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *_args: object) -> None:  # noqa: A002
                return

            def do_GET(self) -> None:  # noqa: N802
                if self.path == "/models":
                    payload = b'{"object":"list","data":[{"id":"qscale-responses"}]}'
                    self._send(200, payload, "application/json")
                    return
                self._send(404, b"not found", "text/plain")

            def do_POST(self) -> None:  # noqa: N802
                provider._handle_post(self)

            def _send(self, status: int, body: bytes, content_type: str) -> None:
                self.send_response(status)
                self.send_header("content-type", content_type)
                self.send_header("content-length", str(len(body)))
                self.send_header("connection", "close")
                self.end_headers()
                with contextlib.suppress(OSError):
                    self.wfile.write(body)

        self.server = _LoopbackServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def _read_body(self, handler: BaseHTTPRequestHandler) -> bytes | None:
        raw_length = handler.headers.get("content-length", "0")
        try:
            length = int(raw_length)
        except ValueError:
            length = 0
        if length < 0 or length > MAX_RESPONSE_BYTES:
            return None
        return handler.rfile.read(length) if length else b""

    def _send_json(
        self, handler: BaseHTTPRequestHandler, status: int, body: bytes
    ) -> None:
        handler.send_response(status)
        handler.send_header("content-type", "application/json")
        handler.send_header("content-length", str(len(body)))
        handler.send_header("connection", "close")
        handler.end_headers()
        with contextlib.suppress(OSError):
            handler.wfile.write(body)

    def _handle_post(self, handler: BaseHTTPRequestHandler) -> None:
        body = self._read_body(handler)
        if body is None:
            self._send_json(handler, 413, b'{"error":"too_large"}')
            return
        if not handler.path.endswith("/responses"):
            self._send_json(handler, 404, b'{"error":"not_found"}')
            return
        streaming = b'"stream":true' in body.replace(b" ", b"")
        with self._lock:
            self.requests_total += 1
            sequence = self.requests_total
            self.active_requests += 1
            self.peak_active_requests = max(
                self.peak_active_requests, self.active_requests
            )
            if streaming:
                self.stream_total += 1
            else:
                self.finite_total += 1
        try:
            if self.fail_every > 0 and sequence % self.fail_every == 0:
                with self._lock:
                    self.failed_total += 1
                self._send_json(
                    handler,
                    503,
                    b'{"error":{"message":"synthetic provider failure",'
                    b'"type":"server_error"}}',
                )
                return
            if not streaming and self.response_delay_seconds > 0:
                time.sleep(self.response_delay_seconds)
            if not streaming:
                with self._lock:
                    self.completed_total += 1
                self._send_json(handler, 200, FINITE_RESPONSE_BODY)
                return
            with self._lock:
                self.active_streams += 1
                self.peak_active_streams = max(
                    self.peak_active_streams, self.active_streams
                )
            terminal = False
            try:
                handler.close_connection = True
                handler.send_response(200)
                handler.send_header("content-type", "text/event-stream")
                handler.send_header("connection", "close")
                handler.end_headers()
                time.sleep(PACED_FIRST_BYTE_SECONDS)
                for index, event in enumerate(STREAM_DELTA_EVENTS):
                    if index:
                        time.sleep(PACED_DELTA_INTERVAL_SECONDS)
                    handler.wfile.write(event)
                    handler.wfile.flush()
                time.sleep(PACED_DELTA_INTERVAL_SECONDS)
                handler.wfile.write(STREAM_TERMINAL_EVENT)
                handler.wfile.flush()
                terminal = True
            except (OSError, ValueError):
                terminal = False
            finally:
                with self._lock:
                    self.active_streams = max(self.active_streams - 1, 0)
                    if terminal:
                        self.completed_total += 1
                    else:
                        self.failed_total += 1
        finally:
            with self._lock:
                self.active_requests = max(self.active_requests - 1, 0)

    @property
    def base_url(self) -> str:
        return f"http://127.0.0.1:{self.server.server_port}"

    def snapshot(self) -> dict[str, int]:
        with self._lock:
            return {
                "requests_total": self.requests_total,
                "finite_total": self.finite_total,
                "stream_total": self.stream_total,
                "completed_total": self.completed_total,
                "failed_total": self.failed_total,
                "active_streams": self.active_streams,
                "peak_active_streams": self.peak_active_streams,
                "active_requests": self.active_requests,
                "peak_active_requests": self.peak_active_requests,
            }

    def __enter__(self) -> LoopbackProvider:
        self.thread.start()
        return self

    def __exit__(self, *_args: object) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2.0)


class LoopbackBilling:
    """Loopback settlement receiver with bounded counters and optional delay."""

    def __init__(self, *, response_delay_seconds: float = 0.0) -> None:
        self.response_delay_seconds = response_delay_seconds
        self._lock = threading.Lock()
        self.requests_total = 0
        receiver = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *_args: object) -> None:  # noqa: A002
                return

            def do_POST(self) -> None:  # noqa: N802
                raw_length = self.headers.get("content-length", "0")
                try:
                    length = int(raw_length)
                except ValueError:
                    length = 0
                if length < 0 or length > MAX_RESPONSE_BYTES:
                    self._send(413, b'{"error":"too_large"}')
                    return
                if length:
                    self.rfile.read(length)
                if receiver.response_delay_seconds > 0:
                    time.sleep(receiver.response_delay_seconds)
                with receiver._lock:
                    receiver.requests_total += 1
                    sequence = receiver.requests_total
                payload = f'{{"reference":"qscale-settlement-{sequence}"}}'.encode()
                self._send(202, payload)

            def _send(self, status: int, body: bytes) -> None:
                self.send_response(status)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(body)))
                self.send_header("connection", "close")
                self.end_headers()
                with contextlib.suppress(OSError):
                    self.wfile.write(body)

        self.server = _LoopbackServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    @property
    def base_url(self) -> str:
        return f"http://127.0.0.1:{self.server.server_port}"

    def snapshot(self) -> dict[str, int]:
        with self._lock:
            return {"requests_total": self.requests_total}

    def __enter__(self) -> LoopbackBilling:
        self.thread.start()
        return self

    def __exit__(self, *_args: object) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2.0)


def _parse_postgres_url(raw: str) -> _PostgresEndpoint:
    parsed = urlsplit(raw)
    if parsed.scheme not in {"postgres", "postgresql"}:
        raise ProvisioningError("postgresql_url_scheme_invalid")
    user = unquote(parsed.username or "")
    password = None if parsed.password is None else unquote(parsed.password)
    host = unquote(parsed.hostname or "")
    if not user or not host:
        raise ProvisioningError("postgresql_url_incomplete")
    port = parsed.port or 5432
    database = unquote(parsed.path.lstrip("/")) or "postgres"
    query = parsed.query
    params = dict(parse_qsl(query, keep_blank_values=True))
    sslmode = params.get("sslmode") or (
        "disable" if host.startswith("/") else "require"
    )
    if host.startswith("/"):
        if sslmode != "disable":
            raise ProvisioningError("postgresql_unix_socket_sslmode_invalid")
    elif sslmode != "require":
        raise ProvisioningError("postgresql_tcp_sslmode_invalid")
    return _PostgresEndpoint(
        base_url=raw,
        scheme=parsed.scheme,
        netloc=parsed.netloc,
        user=user,
        password=password,
        host=host,
        port=port,
        database=database,
        sslmode=sslmode,
        query=query,
    )


def _cell_database_url(
    endpoint: _PostgresEndpoint, database_name: str, *, proxy_dir: Path | None = None
) -> str:
    if re.fullmatch(r"[a-z0-9_]+", database_name) is None:
        raise ProvisioningError("cell_database_name_invalid")
    if proxy_dir is None:
        query = endpoint.query.split("#", 1)[0]
        base = endpoint.base_url.split("#", 1)[0].split("?", 1)[0]
        prefix = base.rsplit("/", 1)[0]
        url = f"{prefix}/{database_name}"
        return f"{url}?{query}" if query else url
    userinfo = quote(endpoint.user, safe="")
    if endpoint.password is not None:
        userinfo = f"{userinfo}:{quote(endpoint.password, safe='')}"
    host = quote(str(proxy_dir), safe="")
    suffix = f"?{endpoint.query}" if endpoint.query else "?sslmode=disable"
    return (
        f"{endpoint.scheme}://{userinfo}@{host}:{endpoint.port}/{database_name}{suffix}"
    )


def _psql_environment(endpoint: _PostgresEndpoint, database: str) -> dict[str, str]:
    environment = {
        "PATH": os.environ.get("PATH", os.defpath),
        "HOME": os.environ.get("HOME", "/tmp"),
        "PGHOST": endpoint.host,
        "PGPORT": str(endpoint.port),
        "PGUSER": endpoint.user,
        "PGDATABASE": database,
        "PGSSLMODE": endpoint.sslmode,
        "PGCONNECT_TIMEOUT": "10",
        "PGOPTIONS": "-c statement_timeout=15000 -c lock_timeout=5000",
    }
    if endpoint.password is not None:
        environment["PGPASSWORD"] = endpoint.password
    return environment


def _psql_exec(
    endpoint: _PostgresEndpoint, database: str, sql: str, *, timeout: float = 30.0
) -> tuple[int, str]:
    psql = shutil.which("psql")
    if psql is None:
        raise ProvisioningError("postgresql_client_unavailable")
    try:
        completed = subprocess.run(
            [
                psql,
                "-X",
                "-q",
                "-A",
                "-t",
                "-F",
                "|",
                "-v",
                "ON_ERROR_STOP=1",
                "-c",
                sql,
            ],
            env=_psql_environment(endpoint, database),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise ProvisioningError("postgresql_client_timeout") from error
    except OSError as error:
        raise ProvisioningError("postgresql_client_unavailable") from error
    return completed.returncode, completed.stdout


def _create_postgres_database(endpoint: _PostgresEndpoint, name: str) -> None:
    if re.fullmatch(r"[a-z0-9_]+", name) is None:
        raise ProvisioningError("cell_database_name_invalid")
    code, _out = _psql_exec(endpoint, endpoint.database, f'CREATE DATABASE "{name}"')
    if code != 0:
        raise ProvisioningError("postgresql_database_create_failed")


def _drop_postgres_database(endpoint: _PostgresEndpoint, name: str) -> None:
    if re.fullmatch(r"[a-z0-9_]+", name) is None:
        return
    with contextlib.suppress(OSError, subprocess.TimeoutExpired, ProvisioningError):
        _psql_exec(
            endpoint,
            endpoint.database,
            f'DROP DATABASE IF EXISTS "{name}" WITH (FORCE)',
        )


def _query_rows(cell_database: _CellDatabase, sql: str) -> list[list[str]]:
    if cell_database.backend == "sqlite":
        if cell_database.sqlite_path is None:
            raise ProvisioningError("sqlite_database_path_missing")
        connection = sqlite3.connect(str(cell_database.sqlite_path), timeout=10.0)
        try:
            connection.execute("PRAGMA busy_timeout = 5000")
            cursor = connection.execute(sql)
            return [
                ["" if value is None else str(value) for value in row]
                for row in cursor.fetchall()
            ]
        except sqlite3.Error as error:
            raise ProvisioningError("sqlite_query_failed") from error
        finally:
            connection.close()
    if cell_database.endpoint is None or cell_database.database_name is None:
        raise ProvisioningError("postgresql_cell_target_missing")
    code, stdout = _psql_exec(cell_database.endpoint, cell_database.database_name, sql)
    if code != 0:
        raise ProvisioningError("postgresql_query_failed")
    rows: list[list[str]] = []
    for line in stdout.splitlines():
        if not line:
            continue
        rows.append(line.split("|"))
    return rows


def _query_count(cell_database: _CellDatabase, sql: str) -> int:
    rows = _query_rows(cell_database, sql)
    if not rows or not rows[0]:
        raise ProvisioningError("count_query_empty")
    try:
        return int(rows[0][0])
    except ValueError as error:
        raise ProvisioningError("count_query_not_integer") from error


def _query_single(cell_database: _CellDatabase, sql: str) -> list[str] | None:
    rows = _query_rows(cell_database, sql)
    if not rows:
        return None
    return rows[0]


@dataclass(frozen=True)
class _CliResult:
    returncode: int
    stdout: str
    stderr: str


@dataclass(frozen=True, repr=False)
class _Credentials:
    admin_token: str = field(repr=False)
    member_token: str = field(repr=False)
    admin_password: str = field(default=ADMIN_PASSWORD, repr=False)
    member_password: str = field(default=MEMBER_PASSWORD, repr=False)

    def __repr__(self) -> str:
        return "_Credentials(<redacted>)"


@dataclass
class _RunningNode:
    plan: NodePlan
    config_path: Path
    environment: dict[str, str]
    process: subprocess.Popen[bytes] | None = None


@dataclass(frozen=True)
class _BrowserFacts:
    tariff_priced: bool
    prepaid_funded: bool
    csrf_verified: bool
    cross_node_session_status: int | None


def _extract_credential(stdout: str) -> str:
    marker = "it is shown once:\n"
    index = stdout.find(marker)
    if index < 0:
        raise ProvisioningError("credential_output_missing")
    remainder = stdout[index + len(marker) :].strip().splitlines()
    if not remainder:
        raise ProvisioningError("credential_output_missing")
    credential = remainder[0].strip()
    if re.fullmatch(r"\S{16,512}", credential) is None:
        raise ProvisioningError("credential_output_unexpected")
    return credential


def _run_cli(
    binary: Path,
    config_path: Path,
    environment: Mapping[str, str],
    argument: Sequence[str],
    *,
    stdin_text: str | None = None,
    timeout: float = 30.0,
) -> _CliResult:
    try:
        completed = subprocess.run(
            [str(binary), "--config", str(config_path), *argument],
            cwd=ROOT,
            env=dict(environment),
            input=stdin_text,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise ProvisioningError("cli_execution_failed") from error
    return _CliResult(
        returncode=completed.returncode,
        stdout=completed.stdout,
        stderr=completed.stderr,
    )


def _require_cli_success(result: _CliResult, category: str) -> str:
    if result.returncode != 0:
        raise ProvisioningError(category)
    return result.stdout


def _provision_cell(
    binary: Path,
    config_path: Path,
    environment: Mapping[str, str],
) -> _Credentials:
    _require_cli_success(
        _run_cli(binary, config_path, environment, ("migrate",)),
        "migrate_failed",
    )
    bootstrap = _run_cli(
        binary,
        config_path,
        environment,
        (
            "users",
            "bootstrap",
            ADMIN_USERNAME,
            "--password-stdin",
            "--show-secret",
        ),
        stdin_text=f"{ADMIN_PASSWORD}\n",
    )
    admin_token = _extract_credential(
        _require_cli_success(bootstrap, "admin_bootstrap_failed")
    )
    _require_cli_success(
        _run_cli(
            binary,
            config_path,
            environment,
            (
                "users",
                "policy",
                "create",
                POLICY_PROFILE_ID,
                "Qscale allow",
                "allow",
                "--actor",
                ADMIN_USERNAME,
            ),
        ),
        "policy_profile_create_failed",
    )
    _require_cli_success(
        _run_cli(
            binary,
            config_path,
            environment,
            (
                "users",
                "policy",
                "rule",
                POLICY_PROFILE_ID,
                MODEL_NAME,
                "allow",
                "--actor",
                ADMIN_USERNAME,
            ),
        ),
        "policy_profile_rule_failed",
    )
    _require_cli_success(
        _run_cli(
            binary,
            config_path,
            environment,
            (
                "users",
                "add",
                MEMBER_USERNAME,
                "--password-stdin",
                "--profile-id",
                POLICY_PROFILE_ID,
                "--actor",
                ADMIN_USERNAME,
            ),
            stdin_text=f"{MEMBER_PASSWORD}\n",
        ),
        "member_create_failed",
    )
    _require_cli_success(
        _run_cli(
            binary,
            config_path,
            environment,
            (
                "users",
                "plan",
                "create",
                PLAN_ID,
                "--name",
                "Qscale plan",
                "--description",
                "Qualification plan",
                "--policy-profile-id",
                POLICY_PROFILE_ID,
                "--actor",
                ADMIN_USERNAME,
            ),
        ),
        "plan_create_failed",
    )
    _require_cli_success(
        _run_cli(
            binary,
            config_path,
            environment,
            (
                "users",
                "plan",
                "assign",
                MEMBER_USERNAME,
                "--plan-id",
                PLAN_ID,
                "--actor",
                ADMIN_USERNAME,
            ),
        ),
        "plan_assign_failed",
    )
    token = _run_cli(
        binary,
        config_path,
        environment,
        (
            "users",
            "token",
            MEMBER_USERNAME,
            "--label",
            "qscale-load",
            "--show-secret",
        ),
    )
    member_token = _extract_credential(
        _require_cli_success(token, "member_token_failed")
    )
    return _Credentials(admin_token=admin_token, member_token=member_token)


def _node_environment(
    topology: TopologySpec,
    root: Path,
    runtime_index: int,
    *,
    database_url: str | None,
    billing_token_env: str,
) -> dict[str, str]:
    additions = {
        "EGGPOOL_QUALIFICATION_SERVER_KEY": SERVER_KEY_VALUE,
        "EGGPOOL_QUALIFICATION_PROVIDER_KEY": PROVIDER_KEY_VALUE,
        billing_token_env: BILLING_TOKEN_VALUE,
    }
    if topology.backend == "postgres" and database_url is not None:
        additions[FUNCTIONAL_DATABASE_URL_ENV] = database_url
    environment = _minimal_child_environment(root, additions)
    runtime_dir = root / f"r{runtime_index}"
    runtime_dir.mkdir(mode=0o700, exist_ok=True)
    environment["EGGPOOL_RUNTIME_DIR"] = str(runtime_dir)
    environment["EGGPOOL_PID_FILE"] = str(runtime_dir / "eggpool.pid")
    return environment


def _render_low_global_limit(content: str, limit: int) -> str:
    changed, replacements = re.subn(
        r"(?m)^(global_requests_per_minute[ \t]*=[ \t]*)\d+",
        rf"\g<1>{limit}",
        content,
        count=1,
    )
    if replacements != 1:
        raise ProvisioningError("global_limit_leaf_missing")
    return changed


def _start_node(
    binary: Path,
    node: _RunningNode,
    children: ChildSupervisor,
) -> None:
    process = children.spawn(
        (str(binary), "--config", str(node.config_path), "serve", "--verbose"),
        environment=node.environment,
    )
    healthy, _status, _probes = _wait_for_health(
        process, node.plan.listen_port, SERVER_READY_TIMEOUT_SECONDS
    )
    if not healthy:
        with contextlib.suppress(Exception):
            children.stop(process)
        raise ProvisioningError("node_health_boundary_not_observed")
    node.process = process


def _graceful_stop_node(node: _RunningNode, children: ChildSupervisor) -> None:
    process = node.process
    if process is None:
        return
    if not children.stop(process):
        raise ProvisioningError("node_stop_timeout")
    node.process = None


def _kill_node(node: _RunningNode, children: ChildSupervisor) -> None:
    process = node.process
    if process is None:
        return
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError, OSError):
        with contextlib.suppress(OSError):
            process.kill()
    try:
        process.wait(timeout=5.0)
    except subprocess.TimeoutExpired as error:
        raise ProvisioningError("node_kill_not_reaped") from error
    node.process = None
    if children.stop(process) is False:
        raise ProvisioningError("node_kill_not_reaped")


def _wait_health(port: int, timeout: float = SERVER_READY_TIMEOUT_SECONDS) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            with urlopen(
                f"http://127.0.0.1:{port}/v1/healthz",
                timeout=min(0.5, max(0.05, deadline - time.monotonic())),
            ) as response:
                if response.status == 200:
                    return True
        except (OSError, URLError, ValueError):
            pass
        time.sleep(0.05)
    return False


def _probe_status(port: int, token: str) -> int | None:
    try:
        reply = _http_request(
            port,
            "POST",
            "/v1/responses",
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
            },
            body=REQUEST_BODY_FINITE,
            timeout=10.0,
        )
    except (OSError, http.client.HTTPException):
        return None
    return reply.status


def _user_id(cell_database: _CellDatabase, username: str) -> str:
    row = _query_single(
        cell_database,
        "SELECT id FROM users WHERE username = '" + username + "'",
    )
    if row is None or not row[0]:
        raise ProvisioningError("user_id_missing")
    return row[0]


def _configure_billing_flows(
    port: int,
    credentials: _Credentials,
    cell_database: _CellDatabase,
) -> tuple[_BrowserSession, _BrowserFacts]:
    session = _BrowserSession(port)
    try:
        session.login(ADMIN_USERNAME, credentials.admin_password)
    except BrowserFlowError as error:
        raise ProvisioningError("admin_login_failed") from error
    page = session.request("GET", "/admin/billing")
    if page.status != 200:
        raise ProvisioningError("admin_billing_page_unavailable")
    try:
        tariff = session.post_form(
            "/admin/billing/tariff",
            {
                "provider_id": FIXTURE_PROVIDER,
                "model_id": MODEL_NAME,
                "input_price": "1000000",
                "output_price": "1000000",
                "cache_read_price": "0",
                "cache_write_price": "0",
            },
        )
    except BrowserFlowError as error:
        raise ProvisioningError("tariff_request_failed") from error
    if tariff.status != 303:
        raise ProvisioningError("tariff_update_refused")
    for username in (ADMIN_USERNAME, MEMBER_USERNAME):
        account_id = _user_id(cell_database, username)
        try:
            adjustment = session.post_form(
                "/admin/billing/adjustment",
                {
                    "account_id": account_id,
                    "bucket": "prepaid",
                    "amount_dollars": "100",
                    "reason": "qualification adjustment",
                },
            )
        except BrowserFlowError as error:
            raise ProvisioningError("adjustment_request_failed") from error
        if adjustment.status != 303:
            raise ProvisioningError("adjustment_refused")
    facts = _BrowserFacts(
        tariff_priced=True,
        prepaid_funded=True,
        csrf_verified=True,
        cross_node_session_status=None,
    )
    return session, facts


def _verify_csrf_rejection(session: _BrowserSession) -> bool:
    bad = session.request(
        "POST",
        "/admin/billing/tariff",
        form={
            "provider_id": FIXTURE_PROVIDER,
            "model_id": MODEL_NAME,
            "input_price": "1000000",
            "output_price": "1000000",
            "cache_read_price": "0",
            "cache_write_price": "0",
            "csrf": "invalid-csrf-token",
        },
    )
    return bad.status == 403


def _cross_node_session_status(port: int, session: _BrowserSession) -> int | None:
    session_token = session.cookies.get("eggpool_session", "")
    if not session_token:
        return None
    other = _BrowserSession(port)
    other.cookies["eggpool_session"] = session_token
    try:
        reply = other.request("GET", "/users")
    except BrowserFlowError:
        return None
    return reply.status


def _set_capacity_cap(session: _BrowserSession) -> bool:
    try:
        reply = session.post_form(
            "/admin/routing/capacity",
            {
                "key_kind": "provider",
                "provider": FIXTURE_PROVIDER,
                "max_concurrent": "2",
                "queue_depth": "1",
                "wait_budget_ms": "50",
                "enabled": "1",
            },
        )
    except BrowserFlowError:
        return False
    return reply.status == 303


def _count_pending_and_active(
    cell_database: _CellDatabase,
) -> tuple[int, int, int]:
    pending = _query_count(
        cell_database, "SELECT COUNT(*) FROM requests WHERE status = 'pending'"
    )
    active = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM reservations "
        "WHERE status = 'active' OR released_at IS NULL",
    )
    active_splits = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_reservation_splits WHERE state = 'active'",
    )
    return pending, active, active_splits


@dataclass(frozen=True)
class _Convergence:
    converged: bool
    waited_seconds: float
    pending_requests: int | None
    active_reservations: int | None
    active_splits: int | None


def _wait_for_convergence(
    cell_database: _CellDatabase,
    timeout_seconds: float,
    *,
    poll_seconds: float = 0.25,
) -> _Convergence:
    started = time.monotonic()
    deadline = started + max(timeout_seconds, 0.5)
    while True:
        try:
            pending, active, splits = _count_pending_and_active(cell_database)
        except ProvisioningError:
            pending = active = splits = -1
        if pending == 0 and active == 0 and splits == 0:
            return _Convergence(
                converged=True,
                waited_seconds=round(time.monotonic() - started, 3),
                pending_requests=0,
                active_reservations=0,
                active_splits=0,
            )
        if time.monotonic() >= deadline:
            return _Convergence(
                converged=False,
                waited_seconds=round(time.monotonic() - started, 3),
                pending_requests=None if pending < 0 else pending,
                active_reservations=None if active < 0 else active,
                active_splits=None if splits < 0 else splits,
            )
        time.sleep(poll_seconds)


class _UnixSocketProxy:
    """Loopback Unix-socket forwarder used to simulate a PostgreSQL outage."""

    def __init__(self, *, target_socket: Path, socket_dir: Path, port: int) -> None:
        self.target_socket = target_socket
        self.socket_dir = socket_dir
        self.socket_path = socket_dir / f".s.PGSQL.{port}"
        self._lock = threading.Lock()
        self._listener: socket.socket | None = None
        self._running = False
        self._accept_thread: threading.Thread | None = None
        self._connections: list[socket.socket] = []
        self._relay_threads: list[threading.Thread] = []
        self.connections_total = 0
        self.outages = 0

    def start(self) -> None:
        with self._lock:
            if self._running:
                return
            self.socket_dir.mkdir(parents=True, exist_ok=True)
            with contextlib.suppress(OSError):
                self.socket_path.unlink()
            listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            listener.bind(str(self.socket_path))
            listener.listen(64)
            listener.settimeout(0.25)
            self._listener = listener
            self._running = True
            thread = threading.Thread(target=self._accept_loop, daemon=True)
            self._accept_thread = thread
            thread.start()

    def _accept_loop(self) -> None:
        while True:
            with self._lock:
                listener = self._listener
                if not self._running or listener is None:
                    return
            try:
                client, _address = listener.accept()
            except TimeoutError:
                continue
            except OSError:
                return
            try:
                upstream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                upstream.settimeout(5.0)
                upstream.connect(str(self.target_socket))
                upstream.settimeout(None)
            except OSError:
                client.close()
                continue
            with self._lock:
                if not self._running:
                    client.close()
                    upstream.close()
                    return
                self.connections_total += 1
                self._connections.extend((client, upstream))
                relay = threading.Thread(
                    target=self._relay, args=(client, upstream), daemon=True
                )
                self._relay_threads.append(relay)
                relay.start()

    def _relay(self, client: socket.socket, upstream: socket.socket) -> None:
        try:
            while True:
                readable, _, _ = select.select([client, upstream], [], [], 0.25)
                if not readable:
                    continue
                for source in readable:
                    target = upstream if source is client else client
                    try:
                        chunk = source.recv(65536)
                    except OSError:
                        return
                    if not chunk:
                        return
                    try:
                        target.sendall(chunk)
                    except OSError:
                        return
        finally:
            with contextlib.suppress(OSError):
                client.close()
            with contextlib.suppress(OSError):
                upstream.close()
            with self._lock:
                self._connections = [
                    item
                    for item in self._connections
                    if item is not client and item is not upstream
                ]

    def stop(self) -> None:
        with self._lock:
            if not self._running:
                return
            self._running = False
            self.outages += 1
            listener = self._listener
            self._listener = None
            accept_thread = self._accept_thread
            self._accept_thread = None
            connections = list(self._connections)
            self._connections.clear()
        if listener is not None:
            with contextlib.suppress(OSError):
                listener.close()
        for connection in connections:
            with contextlib.suppress(OSError):
                connection.shutdown(socket.SHUT_RDWR)
            with contextlib.suppress(OSError):
                connection.close()
        if accept_thread is not None:
            accept_thread.join(timeout=2.0)
        with contextlib.suppress(OSError):
            self.socket_path.unlink()

    def restore(self) -> None:
        self.start()

    def close(self) -> None:
        self.stop()
        with self._lock:
            relays = list(self._relay_threads)
            self._relay_threads.clear()
        for relay in relays:
            relay.join(timeout=1.0)


PROBE_CONVERGENCE_TIMEOUT_SECONDS = 10.0
SCENARIO_WAVE_TIMEOUT_SECONDS = 60.0
ACTIVE_STREAM_BOUNDARY_TIMEOUT_SECONDS = 15.0
LEADER_POLL_SECONDS = 0.5
NODE_LEASE_POLL_SECONDS = 0.25
LEADER_TICK_POLL_SECONDS = 0.25
LEADER_TICK_CONFIRM_SECONDS = 0.15
OUTAGE_READY_TIMEOUT_SECONDS = 12.0
RECOVERY_READY_TIMEOUT_SECONDS = 30.0
INVALID_TOKEN_PROBE_VALUE = "invalid-qualification-token"


@dataclass
class _AuditContext:
    scenario: str | None
    topology_key: str
    is_postgres: bool
    is_multi: bool
    unauthorized_status: int | None = None
    authorized_status: int | None = None
    csrf_verified: bool | None = None
    cross_node_session_status: int | None = None
    expected_live_node_count: int = 0
    outage_observed: bool = False
    outage_ready_status: int | None = None
    outage_all_nodes_fail_closed: bool = False
    outage_wave_total: int = 0
    outage_wave_completed: int = 0
    outage_requests_delta: int | None = None
    outage_recovery_total: int = 0
    outage_recovery_completed: int = 0
    ready_after_restore: bool = False
    failover_verified: bool = False
    old_fencing_epoch: int | None = None
    new_fencing_epoch: int | None = None
    expired_node_lease_observed: bool = False


@dataclass(frozen=True)
class _PostgresPreflight:
    endpoint: _PostgresEndpoint | None
    service_version: str
    service_probe_status: str
    service_probe_category: str | None
    tls_mode: str
    socket_class: str
    pool_single: int | None
    pool_multi: int | None


def _audit_result(
    *,
    status: str,
    observed: int | None,
    violations: int | None,
    category: str | None,
) -> dict[str, JsonValue]:
    return {
        "status": status,
        "observed_count": observed,
        "violation_count": violations,
        "category": category,
    }


def _url_port(base_url: str) -> int:
    parsed = urlsplit(base_url)
    if parsed.port is None:
        raise ProvisioningError("fixture_port_missing")
    return parsed.port


def _runtime_entry(
    port: int, session_cookie: str, node_id: str
) -> dict[str, JsonValue]:
    entry = _capture_runtime(port, session_cookie)
    entry["node_id"] = node_id
    return entry


def _runtime_entry_mapping(runtime_value: JsonValue) -> Mapping[str, object] | None:
    if not isinstance(runtime_value, list):
        return None
    items = cast("list[object]", runtime_value)
    if not items:
        return None
    return _mapping(items[0])


def _runtime_supervisor(runtime_value: JsonValue) -> JsonValue:
    entry = _runtime_entry_mapping(runtime_value)
    if entry is None:
        return None
    supervisor = entry.get("supervisor")
    if isinstance(supervisor, dict):
        return cast("JsonValue", cast("dict[str, JsonValue]", supervisor))
    return None


def _supervisor_scalar(runtime_value: JsonValue, key: str) -> int | None:
    entry = _runtime_entry_mapping(runtime_value)
    if entry is None:
        return None
    supervisor = _mapping(entry.get("supervisor"))
    if supervisor is None:
        return None
    value = supervisor.get(key)
    return value if type(value) is int else None


def _entry_has_supervisor(entry: Mapping[str, JsonValue]) -> bool:
    supervisor = _mapping(entry.get("supervisor"))
    return supervisor is not None and all(key in supervisor for key in SUPERVISOR_KEYS)


def _entry_has_pool(entry: Mapping[str, JsonValue]) -> bool:
    pool = _mapping(entry.get("database_pool"))
    return pool is not None and all(key in pool for key in POOL_KEYS)


def _pool_snapshot_valid(pool: Mapping[str, object]) -> bool:
    values: dict[str, int] = {}
    for key in POOL_KEYS:
        value = pool.get(key)
        if type(value) is not int:
            return False
        values[key] = value
    capacity = values["capacity"]
    in_use = values["in_use"]
    idle = values["idle"]
    if capacity < 1 or in_use < 0 or idle < 0:
        return False
    if in_use > capacity or idle > capacity or in_use + idle > capacity:
        return False
    return all(
        values[key] >= 0
        for key in ("acquire_count", "wait_count", "wait_total_ms", "wait_max_ms")
    )


def _runtime_entries_valid(
    entries: Sequence[Mapping[str, JsonValue]], *, is_postgres: bool
) -> bool:
    for entry in entries:
        if entry.get("observed") is not True:
            return False
        if not _entry_has_supervisor(entry):
            return False
        if is_postgres:
            pool = _mapping(entry.get("database_pool"))
            if pool is None or not _pool_snapshot_valid(pool):
                return False
    return True


def _supervisor_total(
    entries: Sequence[Mapping[str, JsonValue]], key: str
) -> int | None:
    total = 0
    for entry in entries:
        supervisor = _mapping(entry.get("supervisor"))
        if supervisor is None:
            return None
        value = supervisor.get(key)
        if type(value) is not int:
            return None
        total += value
    return total


def _run_wave(
    ports: Sequence[int],
    token: str,
    *,
    stream: bool,
    per_node_total: int,
    load_shape: str,
    cancel_after_first_chunk: bool = False,
    slow_reader: bool = False,
) -> _WaveResult:
    if load_shape == "fleet_distributed" and len(ports) > 1:
        outcomes, wall = _parallel_requests(
            ports,
            token,
            stream=stream,
            total=per_node_total * len(ports),
            cancel_after_first_chunk=cancel_after_first_chunk,
            slow_reader=slow_reader,
        )
        return _WaveResult(
            outcomes_by_node=outcomes,
            per_node_wall_seconds=[wall for _ in ports],
            total_wall_seconds=wall,
        )
    outcomes_by_node: list[list[RequestOutcome]] = []
    walls: list[float] = []
    total_started = time.monotonic()
    for port in ports:
        node_outcomes, wall = _parallel_requests(
            [port],
            token,
            stream=stream,
            total=per_node_total,
            cancel_after_first_chunk=cancel_after_first_chunk,
            slow_reader=slow_reader,
        )
        outcomes_by_node.append(node_outcomes[0])
        walls.append(wall)
    return _WaveResult(
        outcomes_by_node=outcomes_by_node,
        per_node_wall_seconds=walls,
        total_wall_seconds=time.monotonic() - total_started,
    )


def _run_wave_with_action(
    ports: Sequence[int],
    token: str,
    *,
    stream: bool,
    per_node_total: int,
    load_shape: str,
    provider: LoopbackProvider,
    action: Callable[[], None],
) -> tuple[_WaveResult, bool]:
    result_box: list[_WaveResult] = []
    error_box: list[Exception] = []

    def run_wave() -> None:
        try:
            result_box.append(
                _run_wave(
                    ports,
                    token,
                    stream=stream,
                    per_node_total=per_node_total,
                    load_shape=load_shape,
                )
            )
        except Exception as error:  # noqa: BLE001 - re-raised on the caller thread
            error_box.append(error)

    thread = threading.Thread(target=run_wave, daemon=True)
    thread.start()
    observed = False
    deadline = time.monotonic() + ACTIVE_STREAM_BOUNDARY_TIMEOUT_SECONDS
    while time.monotonic() < deadline:
        snapshot = provider.snapshot()
        if snapshot["active_streams"] >= 1:
            observed = True
            break
        if not thread.is_alive():
            break
        time.sleep(0.005)
    action_error: Exception | None = None
    if observed:
        try:
            action()
        except Exception as error:  # noqa: BLE001 - re-raised after the wave joins
            action_error = error
    thread.join(timeout=SCENARIO_WAVE_TIMEOUT_SECONDS)
    if thread.is_alive():
        raise ProvisioningError("scenario_wave_timeout")
    if action_error is not None:
        raise action_error
    if error_box:
        raise error_box[0]
    if not observed:
        raise ProvisioningError("active_stream_boundary_not_observed")
    if not result_box:
        raise ProvisioningError("scenario_wave_result_missing")
    return result_box[0], observed


def _readyz_status(
    port: int, *, timeout: float = OUTAGE_READY_TIMEOUT_SECONDS
) -> int | None:
    try:
        reply = _http_request(port, "GET", "/v1/readyz", timeout=timeout)
    except (OSError, http.client.HTTPException):
        return None
    return reply.status


def _wait_ready(port: int, timeout: float = SERVER_READY_TIMEOUT_SECONDS) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        remaining = max(0.05, deadline - time.monotonic())
        status = _readyz_status(port, timeout=min(5.0, remaining))
        if status == 200:
            return True
        time.sleep(0.2)
    return False


def _leader_row(cell_database: _CellDatabase) -> tuple[str, int] | None:
    row = _query_single(
        cell_database,
        "SELECT holder_id, fencing_epoch FROM coordination_leases "
        "WHERE lease_kind = 'leader' AND lease_key = 'billing_delivery'",
    )
    if row is None or len(row) < 2 or not row[0]:
        return None
    try:
        epoch = int(row[1])
    except ValueError:
        return None
    return row[0], epoch


def _billing_task_in_tick(port: int, session_cookie: str) -> tuple[bool, bool]:
    payload = _http_get_json(port, "/api/stats/runtime", session_cookie)
    if payload is None:
        return False, False
    manager = _mapping(payload.get("runtime_manager"))
    if manager is None:
        return False, False
    tasks_value = manager.get("tasks")
    if not isinstance(tasks_value, list):
        return False, False
    for item in cast("list[object]", tasks_value):
        task = _mapping(item)
        if task is None:
            continue
        if task.get("name") == "billing_delivery":
            return True, task.get("in_tick") is True
    return False, False


def _find_leader_node(
    ports: Sequence[int],
    session_cookie: str,
    cell_database: _CellDatabase,
    timeout: float,
) -> int | None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        row = _leader_row(cell_database)
        if row is not None:
            holder, epoch = row
            for index, port in enumerate(ports):
                found, in_tick = _billing_task_in_tick(port, session_cookie)
                if not (found and in_tick):
                    continue
                time.sleep(LEADER_TICK_CONFIRM_SECONDS)
                row_again = _leader_row(cell_database)
                found_again, in_tick_again = _billing_task_in_tick(port, session_cookie)
                if (
                    row_again is not None
                    and row_again[0] == holder
                    and row_again[1] == epoch
                    and found_again
                    and in_tick_again
                ):
                    return index
        time.sleep(LEADER_TICK_POLL_SECONDS)
    return None


def _wait_expired_node_lease(cell_database: _CellDatabase, timeout: float) -> bool:
    deadline = time.monotonic() + timeout
    query = (
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'node' "
        "AND expires_at <= EXTRACT(EPOCH FROM clock_timestamp())"
    )
    while True:
        try:
            count = _query_count(cell_database, query)
        except ProvisioningError:
            count = -1
        if count >= 1:
            return True
        if time.monotonic() >= deadline:
            return False
        time.sleep(NODE_LEASE_POLL_SECONDS)


def _wait_live_node_leases(
    cell_database: _CellDatabase, expected: int, timeout: float
) -> bool:
    deadline = time.monotonic() + timeout
    query = (
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'node' "
        "AND expires_at > EXTRACT(EPOCH FROM clock_timestamp())"
    )
    while True:
        try:
            count = _query_count(cell_database, query)
        except ProvisioningError:
            count = -1
        if count >= expected:
            return True
        if time.monotonic() >= deadline:
            return False
        time.sleep(NODE_LEASE_POLL_SECONDS)


def _require_live_node_leases(
    cell_database: _CellDatabase, expected: int, timeout: float
) -> None:
    if not _wait_live_node_leases(cell_database, expected, timeout):
        raise ProvisioningError("live_node_leases_unavailable")


def _reset_node_runtime_directory(node: _RunningNode) -> None:
    runtime_dir = Path(node.environment["EGGPOOL_RUNTIME_DIR"])
    shutil.rmtree(runtime_dir, ignore_errors=True)
    runtime_dir.mkdir(mode=0o700, parents=True, exist_ok=True)


def _audit_ledger_postings(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    total = _query_count(cell_database, "SELECT COUNT(*) FROM billing_ledger_postings")
    duplicates = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM (SELECT 1 FROM billing_ledger_postings "
        "GROUP BY account_id, source_kind, source_id, bucket, kind "
        "HAVING COUNT(*) > 1) duplicate_groups",
    )
    zero_amount = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_ledger_postings WHERE amount_microdollars = 0",
    )
    violations = duplicates + zero_amount + (1 if total < 2 else 0)
    return _audit_result(
        status="fail" if violations else "pass",
        observed=total,
        violations=violations,
        category=(
            "ledger_posting_invariant_violated"
            if violations
            else "ledger_postings_balanced"
        ),
    )


def _audit_balance_cache(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    cache_rows = _query_count(
        cell_database, "SELECT COUNT(*) FROM billing_balance_cache"
    )
    mismatches = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM (SELECT c.account_id FROM billing_balance_cache c "
        "LEFT JOIN (SELECT account_id, bucket, SUM(amount_microdollars) AS total "
        "FROM billing_ledger_postings GROUP BY account_id, bucket) p "
        "ON p.account_id = c.account_id AND p.bucket = c.bucket "
        "WHERE c.balance_microdollars <> COALESCE(p.total, 0)) mismatch_rows",
    )
    missing_rows = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM (SELECT DISTINCT p.account_id, p.bucket "
        "FROM billing_ledger_postings p LEFT JOIN billing_balance_cache c "
        "ON c.account_id = p.account_id AND c.bucket = p.bucket "
        "WHERE c.account_id IS NULL) missing_rows",
    )
    negative = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_balance_cache WHERE balance_microdollars < 0",
    )
    violations = mismatches + missing_rows + negative + (1 if cache_rows < 2 else 0)
    return _audit_result(
        status="fail" if violations else "pass",
        observed=cache_rows,
        violations=violations,
        category=(
            "balance_cache_invariant_violated"
            if violations
            else "balance_cache_reconciled"
        ),
    )


def _audit_settlements(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    settlement_rows = _query_count(
        cell_database, "SELECT COUNT(*) FROM billing_settlements"
    )
    orphan_settlements = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_settlements s LEFT JOIN requests r "
        "ON r.proxy_request_id = s.request_id WHERE r.id IS NULL",
    )
    orphan_delivery = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_settlement_delivery d "
        "LEFT JOIN billing_settlements s ON s.settlement_id = d.settlement_id "
        "WHERE s.settlement_id IS NULL",
    )
    lost_settlements = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM requests r WHERE r.status = 'completed' "
        "AND r.user_id IS NOT NULL AND r.tariff_revision IS NOT NULL "
        "AND NOT EXISTS (SELECT 1 FROM billing_settlements s "
        "WHERE s.request_id = r.proxy_request_id)",
    )
    violations = orphan_settlements + orphan_delivery + lost_settlements
    return _audit_result(
        status="fail" if violations else "pass",
        observed=settlement_rows,
        violations=violations,
        category=(
            "settlement_invariant_violated"
            if violations
            else "settlements_complete_and_linked"
        ),
    )


def _audit_credits(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    credit_rows = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_ledger_postings WHERE "
        "kind IN ('grant', 'topup', 'refund') "
        "OR (kind = 'adjustment' AND amount_microdollars > 0)",
    )
    non_positive = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_ledger_postings WHERE "
        "kind IN ('grant', 'topup', 'refund') AND amount_microdollars <= 0",
    )
    duplicates = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM (SELECT 1 FROM billing_ledger_postings WHERE "
        "kind IN ('grant', 'topup', 'refund') "
        "OR (kind = 'adjustment' AND amount_microdollars > 0) "
        "GROUP BY account_id, source_kind, source_id, bucket, kind "
        "HAVING COUNT(*) > 1) duplicate_credit_groups",
    )
    violations = non_positive + duplicates + (1 if credit_rows < 2 else 0)
    return _audit_result(
        status="fail" if violations else "pass",
        observed=credit_rows,
        violations=violations,
        category=(
            "credit_invariant_violated" if violations else "credits_unique_and_positive"
        ),
    )


def _audit_plan_periods(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    rows = _query_count(cell_database, "SELECT COUNT(*) FROM billing_plan_periods")
    if rows == 0:
        return _audit_result(
            status="not_run",
            observed=0,
            violations=0,
            category="no_plan_period_rows_shipped_plan_grant_zero",
        )
    duplicates = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM (SELECT 1 FROM billing_plan_periods "
        "WHERE state = 'open' GROUP BY account_id HAVING COUNT(*) > 1) "
        "duplicate_open_periods",
    )
    negative = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_plan_periods WHERE grant_microdollars < 0",
    )
    violations = duplicates + negative
    return _audit_result(
        status="fail" if violations else "pass",
        observed=rows,
        violations=violations,
        category=(
            "plan_period_invariant_violated" if violations else "plan_periods_bounded"
        ),
    )


def _audit_pending_requests(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    pending = _query_count(
        cell_database, "SELECT COUNT(*) FROM requests WHERE status = 'pending'"
    )
    return _audit_result(
        status="fail" if pending else "pass",
        observed=pending,
        violations=pending,
        category=(
            "pending_requests_unconverged" if pending else "pending_requests_drained"
        ),
    )


def _audit_active_reservations(cell_database: _CellDatabase) -> dict[str, JsonValue]:
    active_rows = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM reservations "
        "WHERE status = 'active' OR released_at IS NULL",
    )
    active_splits = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM billing_reservation_splits WHERE state = 'active'",
    )
    violations = active_rows + active_splits
    return _audit_result(
        status="fail" if violations else "pass",
        observed=active_rows,
        violations=violations,
        category=(
            "active_reservations_stranded" if violations else "reservations_released"
        ),
    )


def _audit_capacity_permits(
    cell_database: _CellDatabase, context: _AuditContext
) -> dict[str, JsonValue]:
    if not context.is_multi:
        return _audit_result(
            status="not_run",
            observed=None,
            violations=None,
            category="single_mode_process_owned_capacity",
        )
    permits = _query_count(
        cell_database, "SELECT COUNT(*) FROM coordination_capacity_permits"
    )
    invalid_policy = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM capacity_policy WHERE enabled = TRUE AND "
        "(max_concurrent < 0 OR queue_depth < 0 OR wait_budget_ms < 0)",
    )
    invalid_live_permits = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_capacity_permits p "
        "LEFT JOIN coordination_leases l "
        "ON l.lease_kind = 'node' AND l.lease_key = p.node_id WHERE "
        "p.slots <= 0 OR (p.expires_at > EXTRACT(EPOCH FROM clock_timestamp()) "
        "AND l.lease_key IS NULL) OR "
        "(p.expires_at > EXTRACT(EPOCH FROM clock_timestamp()) "
        "AND l.expires_at > EXTRACT(EPOCH FROM clock_timestamp()) "
        "AND l.fencing_epoch <> p.node_epoch)",
    )
    violations = invalid_policy + invalid_live_permits
    if context.scenario == "capacity_cap":
        matching_policy = _query_count(
            cell_database,
            "SELECT COUNT(*) FROM capacity_policy WHERE key_kind = 'provider' "
            "AND provider_id = 'fixture' AND enabled = TRUE "
            "AND max_concurrent = 2",
        )
        if matching_policy < 1:
            violations += 1
    return _audit_result(
        status="fail" if violations else "pass",
        observed=permits,
        violations=violations,
        category=(
            "capacity_permit_invariant_violated"
            if violations
            else "capacity_permits_bounded"
        ),
    )


def _audit_task_leader_fencing(
    cell_database: _CellDatabase, context: _AuditContext
) -> dict[str, JsonValue]:
    if not context.is_multi:
        return _audit_result(
            status="not_run",
            observed=None,
            violations=None,
            category="single_mode_no_deployment_leader",
        )
    leader_rows = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'leader'",
    )
    duplicates = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM (SELECT 1 FROM coordination_leases "
        "WHERE lease_kind = 'leader' GROUP BY lease_kind, lease_key "
        "HAVING COUNT(*) > 1) duplicate_leader_groups",
    )
    invalid_epoch = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'leader' "
        "AND fencing_epoch < 1",
    )
    violations = duplicates + invalid_epoch
    if context.scenario == "leader_failover" and not (
        context.failover_verified
        and context.old_fencing_epoch is not None
        and context.new_fencing_epoch is not None
        and context.new_fencing_epoch > context.old_fencing_epoch
    ):
        violations += 1
    return _audit_result(
        status="fail" if violations else "pass",
        observed=leader_rows,
        violations=violations,
        category=(
            "task_leader_fencing_violated"
            if violations
            else "task_leader_fencing_bounded"
        ),
    )


def _audit_shared_limits(
    cell_database: _CellDatabase, context: _AuditContext
) -> dict[str, JsonValue]:
    if not context.is_multi:
        return _audit_result(
            status="not_run",
            observed=None,
            violations=None,
            category="process_local_limits_not_row_backed",
        )
    buckets = _query_count(cell_database, "SELECT COUNT(*) FROM coordination_buckets")
    throttles = _query_count(
        cell_database, "SELECT COUNT(*) FROM coordination_throttles"
    )
    raw_bodies = _query_count(
        cell_database, "SELECT COUNT(*) FROM coordination_raw_body_reservations"
    )
    invalid = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_buckets WHERE tokens < 0",
    )
    invalid += _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_throttles WHERE attempts < 0",
    )
    invalid += _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_raw_body_reservations WHERE bytes <= 0",
    )
    violations = invalid
    if context.scenario == "shared_limit" and buckets == 0:
        violations += 1
    return _audit_result(
        status="fail" if violations else "pass",
        observed=buckets + throttles + raw_bodies,
        violations=violations,
        category=(
            "shared_limit_row_invariant_violated"
            if violations
            else "shared_limit_rows_bounded"
        ),
    )


def _audit_access_control(
    cell_database: _CellDatabase, context: _AuditContext
) -> dict[str, JsonValue]:
    request_rows = _query_count(cell_database, "SELECT COUNT(*) FROM requests")
    anonymous_rows = _query_count(
        cell_database, "SELECT COUNT(*) FROM requests WHERE user_id IS NULL"
    )
    violations = anonymous_rows
    if context.unauthorized_status not in (401, 403):
        violations += 1
    if context.authorized_status != 200:
        violations += 1
    if context.csrf_verified is not True:
        violations += 1
    if context.cross_node_session_status != 200:
        violations += 1
    return _audit_result(
        status="fail" if violations else "pass",
        observed=request_rows,
        violations=violations,
        category=(
            "access_control_violation" if violations else "access_control_verified"
        ),
    )


def _audit_postgres_outage_fail_closed(
    context: _AuditContext,
) -> dict[str, JsonValue]:
    if context.scenario != "postgres_outage":
        return _audit_result(
            status="not_run",
            observed=None,
            violations=None,
            category="not_outage_scenario",
        )
    violations = 0
    if not context.outage_observed:
        violations += 1
    if not context.outage_all_nodes_fail_closed:
        violations += 1
    if context.outage_ready_status is None or context.outage_ready_status == 200:
        violations += 1
    if context.outage_wave_total <= 0 or context.outage_wave_completed != 0:
        violations += 1
    if context.outage_requests_delta != 0:
        violations += 1
    if not context.ready_after_restore:
        violations += 1
    if context.outage_recovery_total <= 0 or context.outage_recovery_completed < 1:
        violations += 1
    return _audit_result(
        status="fail" if violations else "pass",
        observed=context.outage_wave_total,
        violations=violations,
        category=(
            "outage_invariant_violated"
            if violations
            else "outage_fail_closed_and_recovered"
        ),
    )


def _audit_lease_fencing(
    cell_database: _CellDatabase, context: _AuditContext
) -> dict[str, JsonValue]:
    if not context.is_multi:
        return _audit_result(
            status="not_run",
            observed=None,
            violations=None,
            category="single_mode_has_no_shared_node_lease",
        )
    live_node_leases = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'node' "
        "AND expires_at > EXTRACT(EPOCH FROM clock_timestamp())",
    )
    invalid_epoch = _query_count(
        cell_database,
        "SELECT COUNT(*) FROM coordination_leases WHERE lease_kind = 'node' "
        "AND fencing_epoch < 1",
    )
    violations = invalid_epoch
    if live_node_leases < context.expected_live_node_count:
        violations += 1
    if context.scenario == "node_kill" and not context.expired_node_lease_observed:
        violations += 1
    return _audit_result(
        status="fail" if violations else "pass",
        observed=live_node_leases,
        violations=violations,
        category=(
            "lease_fencing_invariant_violated" if violations else "node_leases_fenced"
        ),
    )


def _run_audits(
    cell_database: _CellDatabase, context: _AuditContext
) -> dict[str, JsonValue]:
    functions: dict[str, Callable[[], dict[str, JsonValue]]] = {
        "ledger_postings": lambda: _audit_ledger_postings(cell_database),
        "balance_cache": lambda: _audit_balance_cache(cell_database),
        "settlements": lambda: _audit_settlements(cell_database),
        "credits": lambda: _audit_credits(cell_database),
        "plan_periods": lambda: _audit_plan_periods(cell_database),
        "pending_requests": lambda: _audit_pending_requests(cell_database),
        "active_reservations": lambda: _audit_active_reservations(cell_database),
        "capacity_permits": lambda: _audit_capacity_permits(cell_database, context),
        "task_leader_fencing": lambda: _audit_task_leader_fencing(
            cell_database, context
        ),
        "shared_limits": lambda: _audit_shared_limits(cell_database, context),
        "access_control": lambda: _audit_access_control(cell_database, context),
        "postgres_outage_fail_closed": lambda: _audit_postgres_outage_fail_closed(
            context
        ),
        "lease_fencing": lambda: _audit_lease_fencing(cell_database, context),
    }
    audits: dict[str, JsonValue] = {}
    for name in AUDIT_NAMES:
        try:
            audits[name] = cast("JsonValue", functions[name]())
        except ProvisioningError:
            audits[name] = cast(
                "JsonValue",
                _audit_result(
                    status="fail",
                    observed=None,
                    violations=1,
                    category="audit_query_failed",
                ),
            )
    return audits


def _execute_scenario(
    scenario: str,
    *,
    topology: TopologySpec,
    nodes: Sequence[_RunningNode],
    ports: Sequence[int],
    credentials: _Credentials,
    provider: LoopbackProvider,
    cell_database: _CellDatabase,
    children: ChildSupervisor,
    binary: Path,
    proxy: _UnixSocketProxy | None,
    concurrency: int,
    context: _AuditContext,
    admin_session_cookie: str,
) -> tuple[_WaveResult, dict[str, JsonValue], bool]:
    token = credentials.admin_token
    distributed_shape = "fleet_distributed" if topology.node_count > 1 else "per_node"
    multi = topology.node_count > 1
    if scenario in ("node_stop", "node_kill"):
        completed_action: list[bool] = []

        def action() -> None:
            if scenario == "node_stop":
                _graceful_stop_node(nodes[0], children)
            else:
                _kill_node(nodes[0], children)
            completed_action.append(True)

        wave, active_observed = _run_wave_with_action(
            [ports[0]],
            token,
            stream=True,
            per_node_total=concurrency,
            load_shape="per_node",
            provider=provider,
            action=action,
        )
        down_status = _probe_status(ports[0], token)
        observations: dict[str, JsonValue] = {
            "scenario": scenario,
            "active_stream_observed": active_observed,
            "down_probe_status": down_status,
        }
        survivor_total = 0
        survivor_completed = 0
        if multi:
            survivor_outcomes, _wall = _parallel_requests(
                list(ports[1:]), token, stream=False, total=8
            )
            flat = [item for group in survivor_outcomes for item in group]
            survivor_total = len(flat)
            survivor_completed = sum(1 for item in flat if item.completed)
        expired_observed = False
        if scenario == "node_kill" and multi:
            expired_observed = _wait_expired_node_lease(
                cell_database, EXPIRED_NODE_LEASE_TIMEOUT_SECONDS
            )
        context.expired_node_lease_observed = expired_observed
        _reset_node_runtime_directory(nodes[0])
        _start_node(binary, nodes[0], children)
        restarted_healthy = _wait_health(ports[0])
        ready_after_restart = restarted_healthy and all(
            _wait_ready(port, SERVER_READY_TIMEOUT_SECONDS) for port in ports
        )
        if multi:
            _require_live_node_leases(cell_database, topology.node_count, 10.0)
        observations.update(
            {
                "survivor_total": survivor_total,
                "survivor_completed": survivor_completed,
                "expired_node_lease_observed": expired_observed,
                "restarted_healthy": restarted_healthy,
                "ready_after_restart": ready_after_restart,
            }
        )
        expected = (
            active_observed
            and down_status is None
            and restarted_healthy
            and ready_after_restart
        )
        if multi:
            expected = expected and survivor_total == 8 and survivor_completed >= 1
            if scenario == "node_kill":
                expected = expected and expired_observed
        return wave, observations, expected

    if scenario == "leader_failover":
        pre_wave = _run_wave(
            ports,
            token,
            stream=True,
            per_node_total=8,
            load_shape="fleet_distributed",
        )
        pre_convergence = _wait_for_convergence(cell_database, 15.0)
        leader_index = _find_leader_node(
            ports,
            admin_session_cookie,
            cell_database,
            LEADER_TICK_TIMEOUT_SECONDS,
        )
        leader_tick_observed = leader_index is not None
        observations = {
            "scenario": scenario,
            "leader_tick_observed": leader_tick_observed,
            "killed_node_index": None,
            "old_fencing_epoch": None,
            "new_fencing_epoch": None,
            "stale_leader_row_observed": False,
            "down_probe_status": None,
            "survivor_total": 0,
            "survivor_completed": 0,
            "takeover_waited_seconds": None,
            "failover_verified": False,
            "restarted_healthy": False,
            "ready_after_restart": False,
            "pre_convergence_waited_seconds": pre_convergence.waited_seconds,
        }
        if not pre_convergence.converged:
            return pre_wave, observations, False
        if leader_index is None:
            return pre_wave, observations, False
        old_row = _leader_row(cell_database)
        if old_row is None:
            observations["leader_tick_observed"] = False
            return pre_wave, observations, False
        old_holder, old_epoch = old_row
        context.old_fencing_epoch = old_epoch
        leader_port = ports[leader_index]
        observations["killed_node_index"] = leader_index + 1
        observations["old_fencing_epoch"] = old_epoch
        _kill_node(nodes[leader_index], children)
        down_status = _probe_status(leader_port, token)
        observations["down_probe_status"] = down_status
        stale_row = _leader_row(cell_database)
        stale_observed = (
            stale_row is not None
            and stale_row[0] == old_holder
            and stale_row[1] == old_epoch
        )
        observations["stale_leader_row_observed"] = stale_observed
        survivor_ports = [
            port for index, port in enumerate(ports) if index != leader_index
        ]
        survivor_outcomes, _wall = _parallel_requests(
            survivor_ports, token, stream=False, total=8
        )
        flat = [item for group in survivor_outcomes for item in group]
        survivor_total = len(flat)
        survivor_completed = sum(1 for item in flat if item.completed)
        observations["survivor_total"] = survivor_total
        observations["survivor_completed"] = survivor_completed
        takeover_started = time.monotonic()
        new_holder: str | None = None
        new_epoch: int | None = None
        deadline = takeover_started + LEADER_FAILOVER_TIMEOUT_SECONDS
        while time.monotonic() < deadline:
            row = _leader_row(cell_database)
            if row is not None and row[0] != old_holder and row[1] > old_epoch:
                new_holder, new_epoch = row
                break
            time.sleep(LEADER_POLL_SECONDS)
        observations["takeover_waited_seconds"] = round(
            time.monotonic() - takeover_started, 3
        )
        failover_verified = (
            new_holder is not None and new_epoch is not None and new_epoch > old_epoch
        )
        observations["new_fencing_epoch"] = new_epoch
        observations["failover_verified"] = failover_verified
        context.failover_verified = failover_verified
        context.new_fencing_epoch = new_epoch
        _reset_node_runtime_directory(nodes[leader_index])
        _start_node(binary, nodes[leader_index], children)
        restarted_healthy = _wait_health(leader_port)
        ready_after_restart = restarted_healthy and all(
            _wait_ready(port, SERVER_READY_TIMEOUT_SECONDS) for port in ports
        )
        if multi:
            _require_live_node_leases(cell_database, topology.node_count, 10.0)
        observations["restarted_healthy"] = restarted_healthy
        observations["ready_after_restart"] = ready_after_restart
        expected = (
            leader_tick_observed
            and down_status is None
            and failover_verified
            and restarted_healthy
            and ready_after_restart
            and survivor_total == 8
            and survivor_completed >= 1
        )
        return pre_wave, observations, expected

    if scenario == "postgres_outage":
        if proxy is None:
            raise ProvisioningError(
                "postgresql_unix_socket_endpoint_required_for_outage"
            )
        requests_before = _query_count(cell_database, "SELECT COUNT(*) FROM requests")
        proxy.stop()
        outage_observed = True
        ready_statuses = [
            _readyz_status(port, timeout=OUTAGE_READY_TIMEOUT_SECONDS) for port in ports
        ]
        outage_ready_status = ready_statuses[0] if ready_statuses else None
        all_nodes_fail_closed = bool(ready_statuses) and all(
            status is not None and status != 200 for status in ready_statuses
        )
        wave = _run_wave(
            ports,
            token,
            stream=False,
            per_node_total=concurrency,
            load_shape=distributed_shape,
        )
        outage_wave_total = sum(len(group) for group in wave.outcomes_by_node)
        outage_wave_completed = sum(
            1 for group in wave.outcomes_by_node for item in group if item.completed
        )
        proxy.restore()
        ready_after_restore = all(
            _wait_ready(port, RECOVERY_READY_TIMEOUT_SECONDS) for port in ports
        )
        if ready_after_restore and multi:
            _require_live_node_leases(cell_database, topology.node_count, 20.0)
        requests_after_outage = _query_count(
            cell_database, "SELECT COUNT(*) FROM requests"
        )
        outage_requests_delta = requests_after_outage - requests_before
        recovery_wave = _run_wave(
            ports,
            token,
            stream=False,
            per_node_total=concurrency,
            load_shape=distributed_shape,
        )
        recovery_total = sum(len(group) for group in recovery_wave.outcomes_by_node)
        recovery_completed = sum(
            1
            for group in recovery_wave.outcomes_by_node
            for item in group
            if item.completed
        )
        observations = {
            "scenario": scenario,
            "outage_observed": outage_observed,
            "outage_ready_status": outage_ready_status,
            "outage_ready_statuses": cast("JsonValue", ready_statuses),
            "outage_all_nodes_fail_closed": all_nodes_fail_closed,
            "outage_wave_total": outage_wave_total,
            "outage_wave_completed": outage_wave_completed,
            "outage_requests_delta": outage_requests_delta,
            "ready_after_restore": ready_after_restore,
            "recovery_wave_total": recovery_total,
            "recovery_wave_completed": recovery_completed,
        }
        context.outage_observed = outage_observed
        context.outage_ready_status = outage_ready_status
        context.outage_all_nodes_fail_closed = all_nodes_fail_closed
        context.outage_wave_total = outage_wave_total
        context.outage_wave_completed = outage_wave_completed
        context.outage_requests_delta = outage_requests_delta
        context.outage_recovery_total = recovery_total
        context.outage_recovery_completed = recovery_completed
        context.ready_after_restore = ready_after_restore
        expected = (
            outage_observed
            and all_nodes_fail_closed
            and outage_ready_status is not None
            and outage_ready_status != 200
            and outage_wave_total > 0
            and outage_wave_completed == 0
            and outage_requests_delta == 0
            and ready_after_restore
            and recovery_total > 0
            and recovery_completed >= 1
        )
        return wave, observations, expected

    if scenario == "client_cancellation":
        wave = _run_wave(
            ports,
            token,
            stream=True,
            per_node_total=concurrency,
            load_shape=distributed_shape,
            cancel_after_first_chunk=True,
        )
        cancelled = sum(
            1
            for group in wave.outcomes_by_node
            for item in group
            if item.category == "cancelled"
        )
        total = sum(len(group) for group in wave.outcomes_by_node)
        observations = {
            "scenario": scenario,
            "cancelled_count": cancelled,
            "total": total,
        }
        return wave, observations, cancelled >= 1

    if scenario == "stream_backpressure":
        wave = _run_wave(
            ports,
            token,
            stream=True,
            per_node_total=concurrency,
            load_shape=distributed_shape,
            slow_reader=True,
        )
        completed = sum(
            1 for group in wave.outcomes_by_node for item in group if item.completed
        )
        total = sum(len(group) for group in wave.outcomes_by_node)
        observations = {
            "scenario": scenario,
            "completed_count": completed,
            "total": total,
            "slow_reader_delay_seconds": 0.05,
        }
        return wave, observations, completed >= 1

    if scenario == "pool_saturation":
        wave = _run_wave(
            ports,
            token,
            stream=False,
            per_node_total=concurrency,
            load_shape=distributed_shape,
        )
        completed = sum(
            1 for group in wave.outcomes_by_node for item in group if item.completed
        )
        total = sum(len(group) for group in wave.outcomes_by_node)
        observations = {
            "scenario": scenario,
            "completed_count": completed,
            "total": total,
        }
        return wave, observations, completed >= 1

    if scenario == "provider_failure_timeout":
        provider_before = provider.snapshot()
        wave = _run_wave(
            ports,
            token,
            stream=False,
            per_node_total=concurrency,
            load_shape=distributed_shape,
        )
        provider_after = provider.snapshot()
        completed_delta = (
            provider_after["completed_total"] - provider_before["completed_total"]
        )
        failed_delta = provider_after["failed_total"] - provider_before["failed_total"]
        observations = {
            "scenario": scenario,
            "provider_completed_delta": completed_delta,
            "provider_failed_delta": failed_delta,
        }
        return wave, observations, completed_delta >= 1 and failed_delta >= 1

    if scenario == "shared_limit":
        wave = _run_wave(
            ports,
            token,
            stream=False,
            per_node_total=concurrency,
            load_shape=distributed_shape,
        )
        completed = sum(
            1 for group in wave.outcomes_by_node for item in group if item.completed
        )
        refused = sum(
            1 for group in wave.outcomes_by_node for item in group if item.refused
        )
        total = sum(len(group) for group in wave.outcomes_by_node)
        observations = {
            "scenario": scenario,
            "completed_count": completed,
            "refused_count": refused,
            "total": total,
            "global_limit": SHARED_LIMIT_GLOBAL_REQUESTS,
        }
        expected = (
            completed >= 1
            and refused >= 1
            and completed <= SHARED_LIMIT_MAX_COMPLETIONS
        )
        return wave, observations, expected

    if scenario == "capacity_cap":
        wave = _run_wave(
            ports,
            token,
            stream=False,
            per_node_total=concurrency,
            load_shape=distributed_shape,
        )
        completed = sum(
            1 for group in wave.outcomes_by_node for item in group if item.completed
        )
        refused = sum(
            1 for group in wave.outcomes_by_node for item in group if item.refused
        )
        total = sum(len(group) for group in wave.outcomes_by_node)
        peak_active = provider.snapshot()["peak_active_requests"]
        policy_rows = _query_count(
            cell_database,
            "SELECT COUNT(*) FROM capacity_policy WHERE enabled = TRUE "
            "AND max_concurrent = 2",
        )
        observations = {
            "scenario": scenario,
            "completed_count": completed,
            "refused_count": refused,
            "total": total,
            "provider_peak_active_requests": peak_active,
            "capacity_policy_rows": policy_rows,
        }
        expected = (
            completed >= 1
            and refused >= 1
            and 1 <= peak_active <= 2
            and policy_rows >= 1
        )
        return wave, observations, expected

    raise ProvisioningError("unknown_scenario")


def _postgres_preflight(
    raw_value: str | None, *, pool_single: int | None, pool_multi: int | None
) -> _PostgresPreflight:
    raw = raw_value.strip() if raw_value is not None else ""
    if not raw:
        return _PostgresPreflight(
            endpoint=None,
            service_version="not_measured",
            service_probe_status="missing",
            service_probe_category="postgresql_environment_missing",
            tls_mode="not_measured",
            socket_class="not_measured",
            pool_single=pool_single,
            pool_multi=pool_multi,
        )
    try:
        endpoint = _parse_postgres_url(raw)
    except ProvisioningError as error:
        return _PostgresPreflight(
            endpoint=None,
            service_version="not_measured",
            service_probe_status="blocked",
            service_probe_category=error.category,
            tls_mode="not_measured",
            socket_class="not_measured",
            pool_single=pool_single,
            pool_multi=pool_multi,
        )
    tls_mode = endpoint.sslmode
    socket_class = "unix_socket" if endpoint.host.startswith("/") else "tcp"
    if shutil.which("psql") is None:
        return _PostgresPreflight(
            endpoint=endpoint,
            service_version="not_measured",
            service_probe_status="blocked",
            service_probe_category="postgresql_client_unavailable",
            tls_mode=tls_mode,
            socket_class=socket_class,
            pool_single=pool_single,
            pool_multi=pool_multi,
        )
    try:
        code, stdout = _psql_exec(endpoint, endpoint.database, "SHOW server_version")
    except (OSError, subprocess.TimeoutExpired, ProvisioningError):
        code, stdout = 1, ""
    version_text = stdout.strip().splitlines()[0].strip() if stdout.strip() else ""
    if code != 0 or not version_text:
        return _PostgresPreflight(
            endpoint=endpoint,
            service_version="not_measured",
            service_probe_status="blocked",
            service_probe_category="postgresql_service_unavailable",
            tls_mode=tls_mode,
            socket_class=socket_class,
            pool_single=pool_single,
            pool_multi=pool_multi,
        )
    version = version_text[:128]
    probe_name = f"qscale_preflight_{uuid.uuid4().hex[:8]}"
    try:
        _create_postgres_database(endpoint, probe_name)
    except ProvisioningError:
        return _PostgresPreflight(
            endpoint=endpoint,
            service_version=version,
            service_probe_status="blocked",
            service_probe_category="postgresql_database_privilege_unavailable",
            tls_mode=tls_mode,
            socket_class=socket_class,
            pool_single=pool_single,
            pool_multi=pool_multi,
        )
    _drop_postgres_database(endpoint, probe_name)
    return _PostgresPreflight(
        endpoint=endpoint,
        service_version=version,
        service_probe_status="pass",
        service_probe_category=None,
        tls_mode=tls_mode,
        socket_class=socket_class,
        pool_single=pool_single,
        pool_multi=pool_multi,
    )


def _postgres_report_block(preflight: _PostgresPreflight) -> dict[str, JsonValue]:
    return {
        "service_version": preflight.service_version,
        "service_probe_status": preflight.service_probe_status,
        "service_probe_category": preflight.service_probe_category,
        "tls_mode": preflight.tls_mode,
        "socket_class": preflight.socket_class,
        "pool_max_connections_by_topology": {
            "sqlite_single": None,
            "postgres_single": preflight.pool_single,
            "postgres_multi": preflight.pool_multi,
        },
        "connection_limit": None,
    }


def _fixture_pool_from_report(report: Mapping[str, JsonValue], key: str) -> int | None:
    fixtures = _mapping(report.get("fixtures"))
    if fixtures is None:
        return None
    entry = _mapping(fixtures.get(key))
    if entry is None:
        return None
    value = entry.get("pool_max_connections")
    return value if type(value) is int else None


def _audit_failed(entry: object) -> bool:
    mapping = _mapping(entry)
    return mapping is not None and mapping.get("status") == "fail"


def _execute_cell(
    template: Mapping[str, JsonValue],
    topology: TopologySpec,
    fixture: FixtureInfo,
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    stabilization_seconds: float,
) -> tuple[dict[str, JsonValue], bool]:
    cell = cast("dict[str, JsonValue]", json.loads(json.dumps(template)))
    scenario_value = template.get("failure_scenario")
    scenario = scenario_value if isinstance(scenario_value, str) else None
    workload_value = template.get("workload")
    workload = workload_value if isinstance(workload_value, str) else "finite"
    concurrency_value = template.get("client_concurrency_per_node")
    concurrency = concurrency_value if type(concurrency_value) is int else 64
    load_shape_value = template.get("load_shape")
    load_shape = load_shape_value if isinstance(load_shape_value, str) else "per_node"
    identities_value = template.get("node_identities")
    node_identities: list[str] = []
    if isinstance(identities_value, list):
        for item in cast("list[object]", identities_value):
            if isinstance(item, str):
                node_identities.append(item)
    while len(node_identities) < topology.node_count:
        node_identities.append(f"node-{len(node_identities) + 1}")
    is_postgres = topology.backend == "postgres"
    is_multi = topology.cluster_mode == "multi"
    cell_root = Path(tempfile.mkdtemp(prefix="qsp-"))
    proxy_dir: Path | None = None
    proxy: _UnixSocketProxy | None = None
    database_name: str | None = None
    node_database_url: str | None = None
    cell_database: _CellDatabase | None = None
    created_db = False
    try:
        with contextlib.ExitStack() as stack:
            fail_every = 2 if scenario == "provider_failure_timeout" else 0
            provider_delay = (
                0.1
                if scenario == "capacity_cap"
                else 0.05
                if scenario == "pool_saturation"
                else 0.0
            )
            billing_delay = 1.0 if scenario == "leader_failover" else 0.0
            provider = stack.enter_context(
                LoopbackProvider(
                    fail_every=fail_every,
                    response_delay_seconds=provider_delay,
                )
            )
            billing = stack.enter_context(
                LoopbackBilling(response_delay_seconds=billing_delay)
            )
            children = stack.enter_context(ChildSupervisor())
            try:
                if is_postgres:
                    if endpoint is None:
                        raise ProvisioningError("postgresql_environment_missing")
                    if scenario == "postgres_outage":
                        if not endpoint.host.startswith("/"):
                            raise ProvisioningError(
                                "postgresql_unix_socket_endpoint_required_for_outage"
                            )
                        target_socket = (
                            Path(endpoint.host) / f".s.PGSQL.{endpoint.port}"
                        )
                        if not target_socket.exists():
                            raise ProvisioningError("postgresql_service_unavailable")
                    database_name = f"qscale_{uuid.uuid4().hex[:18]}"
                    try:
                        _create_postgres_database(endpoint, database_name)
                    except ProvisioningError as error:
                        raise ProvisioningError(
                            "postgresql_database_privilege_unavailable"
                        ) from error
                    created_db = True
                    if scenario == "postgres_outage":
                        proxy_dir = Path(tempfile.mkdtemp(prefix="qsp-s-"))
                        proxy = _UnixSocketProxy(
                            target_socket=Path(endpoint.host)
                            / f".s.PGSQL.{endpoint.port}",
                            socket_dir=proxy_dir,
                            port=endpoint.port,
                        )
                        proxy.start()
                        node_url = _cell_database_url(
                            endpoint, database_name, proxy_dir=proxy_dir
                        )
                    else:
                        node_url = _cell_database_url(endpoint, database_name)
                    node_database_url = node_url
                    cell_database = _CellDatabase(
                        backend="postgres",
                        endpoint=endpoint,
                        database_name=database_name,
                        node_database_url=node_url,
                    )
                plans = build_node_plans(topology.node_count, cell_root / "nodes")
                sqlite_db_path = plans[0].directory / "usage.sqlite3"
                if not is_postgres:
                    cell_database = _CellDatabase(
                        backend="sqlite", sqlite_path=sqlite_db_path
                    )
                provider_port = _url_port(provider.base_url)
                billing_port = _url_port(billing.base_url)
                nodes: list[_RunningNode] = []
                for index, plan in enumerate(plans):
                    content = render_fixture(
                        fixture,
                        plan,
                        provider_port=provider_port,
                        billing_port=billing_port,
                        database_path=None if is_postgres else sqlite_db_path,
                    )
                    if scenario == "shared_limit":
                        content = _render_low_global_limit(
                            content, SHARED_LIMIT_GLOBAL_REQUESTS
                        )
                    config_path = plan.directory / "config.toml"
                    config_path.write_text(content, encoding="utf-8")
                    os.chmod(config_path, 0o600)
                    environment = _node_environment(
                        topology,
                        plan.directory,
                        index,
                        database_url=node_database_url if is_postgres else None,
                        billing_token_env=fixture.billing_token_env,
                    )
                    if not _check_config(binary, config_path, environment, children):
                        raise ProvisioningError("config_validation_failed")
                    nodes.append(
                        _RunningNode(
                            plan=plan,
                            config_path=config_path,
                            environment=environment,
                        )
                    )
                credentials = _provision_cell(
                    binary, nodes[0].config_path, nodes[0].environment
                )
                for node in nodes:
                    _start_node(binary, node, children)
                ports = [plan.listen_port for plan in plans]
                if cell_database is None:
                    raise ProvisioningError("cell_database_target_missing")
                if is_multi:
                    _require_live_node_leases(cell_database, len(plans), 10.0)
                session, browser_facts = _configure_billing_flows(
                    ports[0], credentials, cell_database
                )
                admin_session_cookie = session.cookies.get("eggpool_session", "")
                if not admin_session_cookie:
                    raise ProvisioningError("admin_session_cookie_missing")
                try:
                    csrf_verified = _verify_csrf_rejection(session)
                except BrowserFlowError as error:
                    raise ProvisioningError("csrf_probe_failed") from error
                cross_status = _cross_node_session_status(ports[-1], session)
                capacity_policy_set: bool | None = None
                if scenario == "capacity_cap":
                    capacity_policy_set = _set_capacity_cap(session)
                    if not capacity_policy_set:
                        raise ProvisioningError("capacity_policy_update_refused")
                unauthorized_status = _probe_status(ports[0], INVALID_TOKEN_PROBE_VALUE)
                authorized_status = _probe_status(ports[0], credentials.member_token)
                probe_convergence = _wait_for_convergence(
                    cell_database, PROBE_CONVERGENCE_TIMEOUT_SECONDS
                )
                if not probe_convergence.converged:
                    raise ProvisioningError("probe_convergence_timeout")
                runtime_before = [
                    _runtime_entry(
                        ports[index],
                        admin_session_cookie,
                        node_identities[index],
                    )
                    for index in range(len(ports))
                ]
                context = _AuditContext(
                    scenario=scenario,
                    topology_key=topology.key,
                    is_postgres=is_postgres,
                    is_multi=is_multi,
                    unauthorized_status=unauthorized_status,
                    authorized_status=authorized_status,
                    csrf_verified=csrf_verified,
                    cross_node_session_status=cross_status,
                    expected_live_node_count=(topology.node_count if is_multi else 0),
                )
                if scenario is None:
                    wave = _run_wave(
                        ports,
                        credentials.admin_token,
                        stream=workload == "paced_stream",
                        per_node_total=concurrency,
                        load_shape=load_shape,
                    )
                    fleet_completed = sum(
                        1
                        for group in wave.outcomes_by_node
                        for item in group
                        if item.completed
                    )
                    observations: dict[str, JsonValue] = {
                        "scenario": "load",
                        "workload": workload,
                        "load_shape": load_shape,
                        "fleet_completed_count": fleet_completed,
                    }
                    scenario_expected = fleet_completed >= 1
                else:
                    wave, observations, scenario_expected = _execute_scenario(
                        scenario,
                        topology=topology,
                        nodes=nodes,
                        ports=ports,
                        credentials=credentials,
                        provider=provider,
                        cell_database=cell_database,
                        children=children,
                        binary=binary,
                        proxy=proxy,
                        concurrency=concurrency,
                        context=context,
                        admin_session_cookie=admin_session_cookie,
                    )
                convergence = _wait_for_convergence(
                    cell_database, stabilization_seconds
                )
                runtime_after = [
                    _runtime_entry(
                        ports[index],
                        admin_session_cookie,
                        node_identities[index],
                    )
                    for index in range(len(ports))
                ]
                all_outcomes = [
                    item for group in wave.outcomes_by_node for item in group
                ]
                per_node_metrics: list[JsonValue] = []
                deltas: list[float | None] = []
                for index in range(len(ports)):
                    node_outcomes = (
                        wave.outcomes_by_node[index]
                        if index < len(wave.outcomes_by_node)
                        else []
                    )
                    wall = (
                        wave.per_node_wall_seconds[index]
                        if index < len(wave.per_node_wall_seconds)
                        else wave.total_wall_seconds
                    )
                    metrics = _metrics_from_outcomes(node_outcomes, wall)
                    delta = _pool_wait_delta(
                        runtime_before[index], runtime_after[index]
                    )
                    _apply_pool_wait(metrics, delta)
                    if not is_multi:
                        metrics["pending_requests"] = convergence.pending_requests
                        metrics["active_reservations"] = convergence.active_reservations
                    per_node_metrics.append(
                        {"node_id": node_identities[index], "metrics": metrics}
                    )
                    deltas.append(delta)
                fleet_metrics = _metrics_from_outcomes(
                    all_outcomes, wave.total_wall_seconds
                )
                if deltas and all(item is not None for item in deltas):
                    total_wait = sum(item for item in deltas if item is not None)
                    _apply_pool_wait(fleet_metrics, total_wait)
                fleet_metrics["pending_requests"] = convergence.pending_requests
                fleet_metrics["active_reservations"] = convergence.active_reservations
                settlement_rows = _query_count(
                    cell_database, "SELECT COUNT(*) FROM billing_settlements"
                )
                delivery_rows = _query_rows(
                    cell_database,
                    "SELECT state, COUNT(*) FROM billing_settlement_delivery "
                    "GROUP BY state",
                )
                delivery_counts: dict[str, int] = {}
                for row in delivery_rows:
                    if len(row) >= 2:
                        try:
                            delivery_counts[row[0]] = int(row[1])
                        except ValueError:
                            continue
                billing_observations: dict[str, JsonValue] = {
                    "settlement_rows": settlement_rows,
                    "delivery_state_counts": cast("JsonValue", delivery_counts),
                    "ledger_posting_rows": _query_count(
                        cell_database,
                        "SELECT COUNT(*) FROM billing_ledger_postings",
                    ),
                    "balance_cache_rows": _query_count(
                        cell_database,
                        "SELECT COUNT(*) FROM billing_balance_cache",
                    ),
                    "plan_period_rows": _query_count(
                        cell_database,
                        "SELECT COUNT(*) FROM billing_plan_periods",
                    ),
                    "receiver_requests": billing.snapshot()["requests_total"],
                }
                audits = _run_audits(cell_database, context)
                browser_flow: dict[str, JsonValue] = {
                    "admin_login": True,
                    "tariff_priced": browser_facts.tariff_priced,
                    "prepaid_funded": browser_facts.prepaid_funded,
                    "csrf_verified": csrf_verified,
                    "cross_node_session_status": cross_status,
                    "capacity_policy_set": capacity_policy_set,
                }
                convergence_report: dict[str, JsonValue] = {
                    "converged": convergence.converged,
                    "waited_seconds": convergence.waited_seconds,
                    "window_seconds": stabilization_seconds,
                    "pending_requests": convergence.pending_requests,
                    "active_reservations": convergence.active_reservations,
                    "active_splits": convergence.active_splits,
                }
                diagnostics_reconciliation: dict[str, JsonValue] = {
                    "supervisor_present_before": all(
                        _entry_has_supervisor(entry) for entry in runtime_before
                    ),
                    "supervisor_present_after": all(
                        _entry_has_supervisor(entry) for entry in runtime_after
                    ),
                    "database_pool_present_before": all(
                        _entry_has_pool(entry) for entry in runtime_before
                    ),
                    "database_pool_present_after": all(
                        _entry_has_pool(entry) for entry in runtime_after
                    ),
                    "capacity_waits_before_total": _supervisor_total(
                        runtime_before, "capacity_waits"
                    ),
                    "capacity_waits_after_total": _supervisor_total(
                        runtime_after, "capacity_waits"
                    ),
                    "abandoned_registrations_before_total": _supervisor_total(
                        runtime_before, "abandoned_registrations"
                    ),
                    "abandoned_registrations_after_total": _supervisor_total(
                        runtime_after, "abandoned_registrations"
                    ),
                }
                runtime_valid = _runtime_entries_valid(
                    runtime_before, is_postgres=is_postgres
                ) and _runtime_entries_valid(runtime_after, is_postgres=is_postgres)
                failing_audits = [
                    name for name in AUDIT_NAMES if _audit_failed(audits.get(name))
                ]
                if not convergence.converged:
                    disposition = "fail"
                    status_category = "convergence_window_exceeded"
                    stop_matrix = True
                elif failing_audits:
                    disposition = "fail"
                    status_category = f"correctness_audit_failed_{failing_audits[0]}"
                    stop_matrix = True
                elif not runtime_valid:
                    disposition = "fail"
                    status_category = "runtime_diagnostics_missing"
                    stop_matrix = True
                elif not scenario_expected:
                    disposition = "fail"
                    status_category = (
                        f"{scenario}_expectation_violated"
                        if scenario is not None
                        else "load_cell_expectation_violated"
                    )
                    stop_matrix = True
                else:
                    disposition = "pass"
                    status_category = (
                        f"{scenario}_expectation_observed"
                        if scenario is not None
                        else (
                            "paced_stream_load_cell_passed"
                            if workload == "paced_stream"
                            else "finite_load_cell_passed"
                        )
                    )
                    stop_matrix = False
                cell["per_node_metrics"] = cast("JsonValue", per_node_metrics)
                cell["fleet_metrics"] = cast("JsonValue", fleet_metrics)
                cell["correctness_audit"] = cast("JsonValue", audits)
                cell["runtime_before"] = cast("JsonValue", runtime_before)
                cell["runtime_after"] = cast("JsonValue", runtime_after)
                cell["billing_observations"] = cast("JsonValue", billing_observations)
                cell["scenario_observations"] = cast("JsonValue", observations)
                cell["browser_flow"] = cast("JsonValue", browser_flow)
                cell["execution_identity"] = cast(
                    "JsonValue",
                    {
                        "load": "administrator_personal",
                        "access_control_probe": "member_personal",
                    },
                )
                cell["convergence"] = cast("JsonValue", convergence_report)
                cell["diagnostics_reconciliation"] = cast(
                    "JsonValue", diagnostics_reconciliation
                )
                cell["disposition"] = disposition
                cell["status_category"] = status_category
                return cell, stop_matrix
            except ProvisioningError as error:
                if error.category in BLOCKED_PROVISIONING_CATEGORIES:
                    cell["disposition"] = "blocked"
                    cell["status_category"] = error.category
                    return cell, False
                cell["disposition"] = "fail"
                cell["status_category"] = error.category
                return cell, True
            except BrowserFlowError:
                cell["disposition"] = "fail"
                cell["status_category"] = "browser_flow_failed"
                return cell, True
            except (FixtureRefusalError, ValueError, TypeError):
                cell["disposition"] = "fail"
                cell["status_category"] = "runner_configuration_error"
                return cell, True
            except (OSError, RunnerTimeoutError, RuntimeError):
                cell["disposition"] = "fail"
                cell["status_category"] = "runner_execution_error"
                return cell, True
    finally:
        if proxy is not None:
            proxy.close()
        if created_db and endpoint is not None and database_name is not None:
            _drop_postgres_database(endpoint, database_name)
        if proxy_dir is not None:
            shutil.rmtree(proxy_dir, ignore_errors=True)
        shutil.rmtree(cell_root, ignore_errors=True)


def _execution_summary(
    cells: Sequence[Mapping[str, JsonValue]],
    *,
    selected_count: int,
    filtered_out: int,
    selected_topologies: Sequence[str],
    cell_filter_applied: bool,
    stopped_early: bool,
    representative: bool,
) -> dict[str, JsonValue]:
    counts = {"pass": 0, "fail": 0, "blocked": 0, "not_run": 0}
    for cell in cells:
        disposition = cell.get("disposition")
        if isinstance(disposition, str) and disposition in counts:
            counts[disposition] += 1
    return {
        "selected_cell_count": selected_count,
        "passed_cell_count": counts["pass"],
        "failed_cell_count": counts["fail"],
        "blocked_cell_count": counts["blocked"],
        "not_run_cell_count": counts["not_run"],
        "filtered_out_cell_count": filtered_out,
        "stopped_early": stopped_early,
        "representative_linux_hardware_available": representative,
        "topologies_selected": cast("JsonValue", list(selected_topologies)),
        "cell_filter_applied": cell_filter_applied,
    }


def _run_matrix_execution(
    *,
    binary: Path,
    topology_filter: str,
    cell_filter: Sequence[str],
    stabilization_seconds: float,
    output: Path,
) -> int:
    report = build_report(binary=binary, stabilization_seconds=stabilization_seconds)
    host = _mapping(report.get("host"))
    representative = (
        host is not None and host.get("representative_linux_hardware_available") is True
    )
    report["run_mode"] = "matrix_execution"
    report["evidence_class"] = (
        "representative_linux_qualification"
        if representative
        else "qualification_matrix"
    )
    report["qualification_evidence"] = representative
    validate_report(report)
    cells_value = report.get("matrix")
    if not isinstance(cells_value, list):
        raise SanitizationFailureError("report_matrix_missing")
    cells = cast("list[dict[str, JsonValue]]", cells_value)
    by_id = {cast("str", cell.get("cell_id")): cell for cell in cells}
    filter_set = set(cell_filter)
    if cell_filter:
        for cell_id in cell_filter:
            if cell_id not in by_id:
                print("Unknown qualification cell identifier.", file=sys.stderr)
                return 2
    selected_topologies: tuple[str, ...] = (
        TOPOLOGY_KEYS if topology_filter == "all" else (topology_filter,)
    )
    if cell_filter:
        for cell_id in cell_filter:
            if cast("str", by_id[cell_id].get("topology")) not in selected_topologies:
                print(
                    "Selected cell is outside the requested topology.",
                    file=sys.stderr,
                )
                return 2
    selected_ids = {
        cell_id
        for cell_id, cell in by_id.items()
        if cast("str", cell.get("topology")) in selected_topologies
        and (not filter_set or cell_id in filter_set)
    }
    fixtures = {
        topology.key: inspect_fixture(FIXTURE_ROOT / topology.fixture_name, topology)
        for topology in TOPOLOGIES
    }
    preflight: _PostgresPreflight | None = None
    selected_has_postgres = any(
        by_id[cell_id].get("backend") == "postgres" for cell_id in selected_ids
    )
    if representative and selected_has_postgres:
        preflight = _postgres_preflight(
            os.environ.get(FUNCTIONAL_DATABASE_URL_ENV),
            pool_single=_fixture_pool_from_report(report, "postgres_single"),
            pool_multi=_fixture_pool_from_report(report, "postgres_multi"),
        )
        report["postgresql"] = cast("JsonValue", _postgres_report_block(preflight))
    stop_matrix = False
    stopped_cells = 0
    for index, cell in enumerate(cells):
        cell_id = cast("str", cell.get("cell_id"))
        if cell_id not in selected_ids:
            cell["disposition"] = "not_run"
            cell["status_category"] = "cell_filtered_out"
            continue
        if not representative:
            cell["disposition"] = "blocked"
            cell["status_category"] = "representative_linux_hardware_unavailable"
            continue
        backend = cast("str", cell.get("backend"))
        if backend == "postgres" and (
            preflight is None
            or preflight.endpoint is None
            or preflight.service_probe_status != "pass"
        ):
            category = (
                preflight.service_probe_category
                if preflight is not None
                and preflight.service_probe_category is not None
                else "postgresql_service_unavailable"
            )
            cell["disposition"] = "blocked"
            cell["status_category"] = category
            continue
        if stop_matrix:
            cell["disposition"] = "not_run"
            cell["status_category"] = "stopped_after_earlier_cell_failure"
            stopped_cells += 1
            continue
        topology = TOPOLOGY_BY_KEY[cast("str", cell.get("topology"))]
        endpoint = (
            preflight.endpoint
            if preflight is not None and backend == "postgres"
            else None
        )
        executed, should_stop = _execute_cell(
            cell,
            topology,
            fixtures[topology.key],
            binary=binary,
            endpoint=endpoint,
            stabilization_seconds=stabilization_seconds,
        )
        cells[index] = executed
        stop_matrix = should_stop
        print(
            json.dumps(
                {
                    "cell_id": executed.get("cell_id"),
                    "disposition": executed.get("disposition"),
                    "status_category": executed.get("status_category"),
                }
            ),
            file=sys.stderr,
            flush=True,
        )
    validate_report(report)
    final_by_id = {cast("str", cell.get("cell_id")): cell for cell in cells}
    filtered_out = sum(
        1 for cell in cells if cell.get("status_category") == "cell_filtered_out"
    )
    summary = _execution_summary(
        cells,
        selected_count=len(selected_ids),
        filtered_out=filtered_out,
        selected_topologies=selected_topologies,
        cell_filter_applied=bool(cell_filter),
        stopped_early=stopped_cells > 0,
        representative=representative,
    )
    report["execution_summary"] = cast("JsonValue", summary)
    write_report(output, report)
    passed_selected = sum(
        1
        for cell_id in selected_ids
        if final_by_id[cell_id].get("disposition") == "pass"
    )
    all_selected_passed = bool(selected_ids) and passed_selected == len(selected_ids)
    print(
        json.dumps(
            {
                "status": "matrix_executed",
                "cell_count": len(cells),
                "selected_cell_count": len(selected_ids),
                "passed_selected_cells": passed_selected,
                "report_written": True,
            }
        )
    )
    return 0 if all_selected_passed else 2


def _run_m008_reproduction(
    *,
    binary: Path,
    output: Path,
    stabilization_seconds: float,
) -> int:
    report = build_report(binary=binary, stabilization_seconds=stabilization_seconds)
    host = _mapping(report.get("host"))
    representative = (
        host is not None and host.get("representative_linux_hardware_available") is True
    )
    report["run_mode"] = "m008_reproduction"
    report["evidence_class"] = (
        "representative_linux_qualification"
        if representative
        else "qualification_matrix"
    )
    report["qualification_evidence"] = representative
    cells_value = report.get("matrix")
    if not isinstance(cells_value, list):
        raise SanitizationFailureError("report_matrix_missing")
    cells = cast("list[dict[str, JsonValue]]", cells_value)
    for cell in cells:
        if representative:
            cell["disposition"] = "not_run"
            cell["status_category"] = "m008_reproduction_only_not_matrix_execution"
        else:
            cell["disposition"] = "blocked"
            cell["status_category"] = "representative_linux_hardware_unavailable"
    if not representative:
        report["m008_reproduction"] = cast(
            "JsonValue",
            {
                "grid": cast("JsonValue", list(REPRODUCTION_CONCURRENCY_GRID)),
                "all_converged": False,
                "all_passed": False,
                "run_status": "blocked",
                "status_category": "representative_linux_hardware_unavailable",
                "runs": [],
            },
        )
        write_report(output, report)
        print(
            json.dumps(
                {
                    "status": "m008_reproduction",
                    "run_status": "blocked",
                    "report_written": True,
                }
            )
        )
        return 2
    topology = TOPOLOGY_BY_KEY["sqlite_single"]
    fixture = inspect_fixture(FIXTURE_ROOT / topology.fixture_name, topology)
    runs: list[JsonValue] = []
    all_converged = True
    all_passed = True
    for concurrency in REPRODUCTION_CONCURRENCY_GRID:
        template = _cell(
            topology,
            uuid.uuid4().hex,
            fixture,
            workload="paced_stream",
            concurrency=concurrency,
            load_shape="per_node",
            scenario=None,
            disposition="not_run",
            status_category="m008_reproduction_pending_execution",
            stabilization_seconds=stabilization_seconds,
        )
        executed, _stop = _execute_cell(
            template,
            topology,
            fixture,
            binary=binary,
            endpoint=None,
            stabilization_seconds=stabilization_seconds,
        )
        convergence_value = executed.get("convergence")
        convergence_mapping = _mapping(convergence_value)
        converged = (
            convergence_mapping is not None
            and convergence_mapping.get("converged") is True
        )
        passed = executed.get("disposition") == "pass"
        all_converged = all_converged and converged
        all_passed = all_passed and passed
        runs.append(
            cast(
                "JsonValue",
                {
                    "concurrency": concurrency,
                    "cell_id": executed.get("cell_id"),
                    "disposition": executed.get("disposition"),
                    "status_category": executed.get("status_category"),
                    "convergence": convergence_value,
                    "supervisor_before": _runtime_supervisor(
                        executed.get("runtime_before")
                    ),
                    "supervisor_after": _runtime_supervisor(
                        executed.get("runtime_after")
                    ),
                    "capacity_waits_before": _supervisor_scalar(
                        executed.get("runtime_before"), "capacity_waits"
                    ),
                    "capacity_waits_after": _supervisor_scalar(
                        executed.get("runtime_after"), "capacity_waits"
                    ),
                    "abandoned_registrations_before": _supervisor_scalar(
                        executed.get("runtime_before"),
                        "abandoned_registrations",
                    ),
                    "abandoned_registrations_after": _supervisor_scalar(
                        executed.get("runtime_after"),
                        "abandoned_registrations",
                    ),
                    "fleet_metrics": executed.get("fleet_metrics"),
                    "correctness_audit": executed.get("correctness_audit"),
                },
            )
        )
        print(
            json.dumps(
                {
                    "m008_reproduction_concurrency": concurrency,
                    "disposition": executed.get("disposition"),
                    "status_category": executed.get("status_category"),
                    "converged": converged,
                }
            ),
            file=sys.stderr,
            flush=True,
        )
    run_status = "pass" if (all_converged and all_passed) else "fail"
    status_category = (
        "paced_stream_reproduction_complete"
        if run_status == "pass"
        else "paced_stream_reproduction_expectation_violated"
    )
    report["m008_reproduction"] = cast(
        "JsonValue",
        {
            "grid": cast("JsonValue", list(REPRODUCTION_CONCURRENCY_GRID)),
            "all_converged": all_converged,
            "all_passed": all_passed,
            "run_status": run_status,
            "status_category": status_category,
            "runs": runs,
        },
    )
    write_report(output, report)
    print(
        json.dumps(
            {
                "status": "m008_reproduction",
                "run_status": run_status,
                "all_converged": all_converged,
                "all_passed": all_passed,
                "report_written": True,
            }
        )
    )
    return 0 if run_status == "pass" else 2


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
            "Generate the non-shipping public-scale matrix, execute it on "
            "representative Linux hardware, run the M008 paced-stream "
            "reproduction, or run a clearly labelled functional-only smoke. "
            "No capacity claim is produced without measured evidence."
        )
    )
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument(
        "--functional-only",
        action="store_true",
        help=(
            "Run only the functional smoke: parser checks, SQLite health, or "
            "local PostgreSQL startup when a disposable database URL is supplied; "
            "never capacity evidence."
        ),
    )
    modes.add_argument(
        "--run-matrix",
        action="store_true",
        help=(
            "Execute the selected qualification matrix cells and record the "
            "sanitized report; requires representative Linux hardware and a "
            "PostgreSQL service for PostgreSQL cells."
        ),
    )
    modes.add_argument(
        "--m008-reproduction",
        action="store_true",
        help=(
            "Execute the SQLite paced-stream 1,024 and 1,025 reproduction and "
            "record supervisor counters plus bounded convergence."
        ),
    )
    parser.add_argument(
        "--binary",
        type=Path,
        help="Shipped EggPool binary to identify or use for execution modes.",
    )
    parser.add_argument(
        "--topology",
        choices=(*TOPOLOGY_KEYS, "all"),
        default=None,
        help=(
            "Topology for --functional-only (default: sqlite_single), "
            "--run-matrix (default: all), or --m008-reproduction "
            "(sqlite_single only)."
        ),
    )
    parser.add_argument(
        "--cell",
        action="append",
        default=None,
        metavar="CELL_ID",
        help=(
            "Exact matrix cell identifier to execute (repeatable; --run-matrix only)."
        ),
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
            "Bounded convergence and measurement window for execution cells "
            "(default: 30)."
        ),
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help=(
            "Sanitized JSON output path (default: artifacts/.../matrix.json, or "
            "artifacts/.../m020/reproduction.json for --m008-reproduction)."
        ),
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    binary = args.binary.expanduser().resolve() if args.binary is not None else None
    database_url = os.environ.get(FUNCTIONAL_DATABASE_URL_ENV)
    if database_url is not None and not database_url.strip():
        database_url = None
    if args.cell and not args.run_matrix:
        print("--cell requires --run-matrix.", file=sys.stderr)
        return 2
    if args.fixture is not None and not args.functional_only:
        print("--fixture is supported only with --functional-only.", file=sys.stderr)
        return 2
    if args.m008_reproduction and args.topology not in (None, "sqlite_single"):
        print("M008 reproduction uses the SQLite single topology.", file=sys.stderr)
        return 2
    if args.functional_only and args.topology == "all":
        print("--functional-only requires one concrete topology.", file=sys.stderr)
        return 2
    if (
        args.functional_only or args.run_matrix or args.m008_reproduction
    ) and binary is None:
        print("This mode requires --binary.", file=sys.stderr)
        return 2
    output: Path = (
        args.output.expanduser()
        if args.output is not None
        else (
            DEFAULT_REPRODUCTION_OUTPUT
            if args.m008_reproduction
            else DEFAULT_MATRIX_OUTPUT
        )
    )
    try:
        if args.run_matrix:
            assert binary is not None
            topology_filter = cast("str", args.topology) if args.topology else "all"
            raw_cells = cast("list[str] | None", args.cell)
            return _run_matrix_execution(
                binary=binary,
                topology_filter=topology_filter,
                cell_filter=tuple(raw_cells) if raw_cells else (),
                stabilization_seconds=args.stabilization_seconds,
                output=output,
            )
        if args.m008_reproduction:
            assert binary is not None
            return _run_m008_reproduction(
                binary=binary,
                output=output,
                stabilization_seconds=args.stabilization_seconds,
            )
        functional_result: Mapping[str, JsonValue] | None = None
        if args.functional_only:
            assert binary is not None
            topology_key = (
                cast("str", args.topology) if args.topology else "sqlite_single"
            )
            topology = TOPOLOGY_BY_KEY[topology_key]
            fixture_path = (
                args.fixture
                if args.fixture is not None
                else FIXTURE_ROOT / topology.fixture_name
            )
            functional_result = run_functional_smoke(
                binary=binary,
                topology=topology,
                fixture_path=fixture_path,
                database_url=(database_url if topology.backend == "postgres" else None),
            )
        report = build_report(
            binary=binary,
            stabilization_seconds=args.stabilization_seconds,
            functional_only=args.functional_only,
            functional_result=functional_result,
        )
        report["run_mode"] = (
            "functional_only" if args.functional_only else "matrix_generation"
        )
        report["qualification_evidence"] = False
        write_report(output, report)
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
