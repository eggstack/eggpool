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
    from collections.abc import Callable, Generator, Mapping, Sequence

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
CAPACITY_AUDIT_SCHEMA = "qualification-public-production-capacity.v1"
CAPACITY_AUDIT_OUTPUT_ROOT = ROOT / "artifacts/qualification/public-production-m038"
DEFAULT_CAPACITY_AUDIT_OUTPUT = CAPACITY_AUDIT_OUTPUT_ROOT / "capacity-audit.json"
CAPACITY_FIXTURE_NAMES: dict[str, str] = {
    "sqlite_single": "public-scale-m038-sqlite.toml",
    "postgres_multi": "public-scale-m038-postgres-multi.toml",
}
CAPACITY_AUDIT_SCENARIO_IDS: tuple[str, ...] = (
    "admission_coordination",
    "settlement_topup_drain",
    "operator_billing_reads",
    "public_surface_load",
    "auth_throttle_hash",
    "financial_concurrency",
)
CAPACITY_AUDIT_EVIDENCE_CLASSES = frozenset(
    {"qualification_evidence", "qualification_failed", "functional_only"}
)
CAPACITY_AUDIT_STATUSES = frozenset(
    {"pass", "fail", "blocked", "not_run", "unmeasured"}
)
CAPACITY_AUDIT_AUDIT_STATUSES = frozenset({"pass", "fail", "not_run"})
CAPACITY_AUDIT_RUN_STATUSES = frozenset({"pass", "fail", "blocked", "functional_only"})
CAPACITY_AUDIT_METRIC_KEYS = (
    "completed_requests",
    "requests_per_second",
    "p50_latency_ms",
    "p95_latency_ms",
    "p99_latency_ms",
    "ttft_p95_ms",
    "error_count",
    "refusal_count",
    "cancelled_count",
    "database_pool_wait_ms",
    "database_lock_wait_ms",
    "failover_seconds",
    "query_count",
    "stabilization_seconds",
)
CAPACITY_UNMEASURED_NAME = re.compile(r"^[a-z0-9_]+(?:\.[a-z0-9_]+)+$")
CAPACITY_FAILOVER_TIMEOUT_SECONDS = 75.0
CAPACITY_PAYMENTS_SIGNING_KEY_ENV = "EGGPOOL_QUALIFICATION_PAYMENTS_SIGNING_KEY"
CAPACITY_PAYMENTS_GRANT_TOKEN_ENV = "EGGPOOL_QUALIFICATION_PAYMENTS_GRANT_TOKEN"
CAPACITY_PAYMENTS_SIGNING_KEY_VALUE = "qcap-payments-signing-key"
CAPACITY_PAYMENTS_GRANT_TOKEN_VALUE = "qcap-payments-grant-token"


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


@dataclass(frozen=True)
class _CapacityScenarioSpec:
    scenario_id: str
    surface: str
    representative_topology: str
    functional_topology: str


CAPACITY_SCENARIO_SPECS: tuple[_CapacityScenarioSpec, ...] = (
    _CapacityScenarioSpec(
        "admission_coordination",
        "admission_coordination",
        "postgres_multi",
        "sqlite_single",
    ),
    _CapacityScenarioSpec(
        "settlement_topup_drain",
        "settlement_and_top_up_delivery",
        "postgres_multi",
        "sqlite_single",
    ),
    _CapacityScenarioSpec(
        "operator_billing_reads",
        "operator_and_billing_reads",
        "postgres_multi",
        "sqlite_single",
    ),
    _CapacityScenarioSpec(
        "public_surface_load",
        "public_site",
        "postgres_multi",
        "sqlite_single",
    ),
    _CapacityScenarioSpec(
        "auth_throttle_hash",
        "authentication",
        "postgres_multi",
        "sqlite_single",
    ),
    _CapacityScenarioSpec(
        "financial_concurrency",
        "financial_write_path",
        "postgres_multi",
        "sqlite_single",
    ),
)
CAPACITY_SCENARIO_BY_ID = {spec.scenario_id: spec for spec in CAPACITY_SCENARIO_SPECS}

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


def _validate_matrix_cells(cells_value: object) -> None:
    if not isinstance(cells_value, list):
        raise SanitizationFailureError("report_matrix_missing")
    cells_items = cast("list[object]", cells_value)
    if len(cells_items) > MAX_JSON_ITEMS:
        raise SanitizationFailureError("report_matrix_exceeds_bound")
    cell_ids: set[str] = set()
    for cell_value in cells_items:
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


def validate_report(report: Mapping[str, JsonValue]) -> None:
    if report.get("schema_version") != "qualification-public-scale.v1":
        raise SanitizationFailureError("report_schema_invalid")
    _validate_matrix_cells(report.get("matrix"))


def _sanitize_report(report: Mapping[str, JsonValue]) -> dict[str, JsonValue]:
    validate_report(report)
    safe_value = sanitize_json(dict(report))
    safe = _mapping(safe_value)
    if safe is None:
        raise SanitizationFailureError("report_sanitizer_rejected")
    typed_safe = cast("dict[str, JsonValue]", dict(safe))
    validate_report(typed_safe)
    return typed_safe


def _capacity_classification(
    *,
    host: Mapping[str, object],
    postgresql: Mapping[str, object],
    inputs: Mapping[str, object],
    repository: Mapping[str, object],
    binary: Mapping[str, object],
) -> dict[str, JsonValue]:
    operating_system = host.get("operating_system")
    virtualization = host.get("virtualization")
    containerized = host.get("containerized")
    host_system = (
        operating_system.casefold() if isinstance(operating_system, str) else ""
    )
    host_representative = (
        host_system == "linux" and virtualization == "none" and containerized is False
    )
    service_version = postgresql.get("service_version")
    postgresql_observed = (
        postgresql.get("service_probe_status") == "pass"
        and isinstance(service_version, str)
        and service_version.strip() not in {"", "not_measured", "unavailable"}
    )
    database_environment = _mapping(inputs.get("database_environment"))
    environment_present = (
        database_environment is not None
        and database_environment.get("name") == FUNCTIONAL_DATABASE_URL_ENV
        and database_environment.get("present") is True
    )
    commit = repository.get("commit")
    clean_commit = (
        isinstance(commit, str)
        and re.fullmatch(r"[0-9a-f]{40}", commit) is not None
        and repository.get("working_tree_dirty") is False
    )
    digest = binary.get("sha256")
    byte_size = binary.get("byte_size")
    binary_recorded = (
        isinstance(digest, str)
        and re.fullmatch(r"[0-9a-f]{64}", digest) is not None
        and type(byte_size) is int
        and byte_size > 0
    )
    reasons: list[str] = []
    if not host_representative:
        reasons.append("representative_linux_hardware_unavailable")
    if not postgresql_observed:
        reasons.append("postgresql_service_not_observed")
    if not environment_present:
        reasons.append("database_environment_missing")
    if not clean_commit:
        reasons.append("clean_commit_identity_unavailable")
    if not binary_recorded:
        reasons.append("binary_identity_unavailable")
    return {
        "representative_linux_hardware": host_representative,
        "postgresql_service_observed": postgresql_observed,
        "database_environment_present": environment_present,
        "clean_commit_identity": clean_commit,
        "binary_identity_recorded": binary_recorded,
        "representative_environment": (
            host_representative
            and postgresql_observed
            and environment_present
            and clean_commit
            and binary_recorded
        ),
        "classification_codes": cast("JsonValue", reasons),
    }


def _capacity_evidence_for(
    classification: Mapping[str, object], run_status: str
) -> tuple[str, bool]:
    if (
        classification.get("representative_environment") is True
        and run_status == "pass"
    ):
        return "qualification_evidence", True
    if classification.get("representative_linux_hardware") is True:
        return "qualification_failed", False
    return "functional_only", False


def _capacity_derived_run_status(
    classification: Mapping[str, object],
    scenarios: Sequence[Mapping[str, object]],
    matrix_cells: Sequence[Mapping[str, object]],
) -> str:
    scenario_statuses = [
        status
        for scenario in scenarios
        if isinstance((status := scenario.get("status")), str)
    ]
    dispositions = [
        disposition
        for cell in matrix_cells
        if isinstance((disposition := cell.get("disposition")), str)
    ]
    if "fail" in scenario_statuses or "fail" in dispositions:
        return "fail"
    all_scenarios_pass = bool(scenarios) and all(
        status == "pass" for status in scenario_statuses
    )
    all_cells_pass = bool(matrix_cells) and all(
        disposition == "pass" for disposition in dispositions
    )
    if classification.get("representative_environment") is True:
        return "pass" if (all_scenarios_pass and all_cells_pass) else "blocked"
    if (
        classification.get("representative_linux_hardware") is False
        and all_scenarios_pass
    ):
        return "functional_only"
    return "blocked"


def _capacity_default_postgres_block(
    fixtures: Mapping[str, FixtureInfo],
) -> dict[str, JsonValue]:
    return {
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
    }


def _capacity_summary(
    scenarios: Sequence[Mapping[str, object]],
    matrix_cells: Sequence[Mapping[str, object]],
) -> dict[str, JsonValue]:
    statuses: list[str] = []
    for scenario in scenarios:
        status = scenario.get("status")
        if isinstance(status, str):
            statuses.append(status)
    dispositions: list[str] = []
    for cell in matrix_cells:
        disposition = cell.get("disposition")
        if isinstance(disposition, str):
            dispositions.append(disposition)
    disposition_counts: dict[str, int] = {}
    for disposition in sorted(DISPOSITIONS):
        count = dispositions.count(disposition)
        if count:
            disposition_counts[disposition] = count
    return {
        "scenario_count": len(scenarios),
        "passed_scenarios": statuses.count("pass"),
        "failed_scenarios": statuses.count("fail"),
        "blocked_scenarios": sum(
            1 for status in statuses if status in {"blocked", "not_run", "unmeasured"}
        ),
        "matrix_cell_count": len(matrix_cells),
        "matrix_disposition_counts": cast("JsonValue", disposition_counts),
    }


def _capacity_scenario_entry(
    spec: _CapacityScenarioSpec,
    *,
    topology: str | None,
    status: str,
    status_category: str,
    audits: Mapping[str, Mapping[str, JsonValue]],
    observations: Mapping[str, JsonValue],
    workload: Mapping[str, JsonValue],
    window_seconds: float | None,
    metrics: Mapping[str, JsonValue],
    representative_environment: bool,
    unmeasured_surfaces: Sequence[str] = (),
) -> tuple[dict[str, JsonValue], list[str]]:
    if status not in CAPACITY_AUDIT_STATUSES:
        raise ValueError("capacity_scenario_status_invalid")
    if not status_category or len(status_category) > 128:
        raise ValueError("capacity_scenario_category_invalid")
    typed_audits: dict[str, JsonValue] = {}
    failed: list[str] = []
    passed: list[str] = []
    for name, audit in audits.items():
        if not name or len(name) > 64:
            raise ValueError("capacity_audit_name_invalid")
        audit_mapping = _mapping(audit)
        if audit_mapping is None:
            raise ValueError("capacity_audit_invalid")
        audit_status = audit_mapping.get("status")
        if audit_status not in CAPACITY_AUDIT_AUDIT_STATUSES:
            raise ValueError("capacity_audit_status_invalid")
        if audit_status == "fail":
            failed.append(name)
        elif audit_status == "pass":
            passed.append(name)
        typed_audits[name] = cast("JsonValue", dict(audit))
    withheld_extra: list[str] = []
    capacity_fact: dict[str, JsonValue] | None = None
    if failed:
        normalized_status = "fail"
        normalized_category = f"correctness_audit_failed_{sorted(failed)[0]}"
        withheld = True
        withheld_code: str | None = "correctness_audit_failed"
    elif status == "pass":
        normalized_status = "pass"
        normalized_category = status_category
        if not passed:
            raise ValueError("passing_capacity_scenario_requires_passing_audit")
        typed_metrics: dict[str, JsonValue] = {}
        for key, value in metrics.items():
            if key not in CAPACITY_AUDIT_METRIC_KEYS:
                raise ValueError("capacity_metric_key_invalid")
            if value is None:
                withheld_extra.append(f"{spec.scenario_id}.{key}")
                typed_metrics[key] = None
            elif (
                isinstance(value, bool)
                or not isinstance(value, (int, float))
                or not math.isfinite(float(value))
                or abs(float(value)) > 1e12
            ):
                raise ValueError("capacity_metric_value_invalid")
            else:
                typed_metrics[key] = value
        if window_seconds is None:
            withheld_extra.append(f"{spec.scenario_id}.window_seconds")
            normalized_window: float | None = None
        elif (
            isinstance(window_seconds, bool)
            or not math.isfinite(float(window_seconds))
            or window_seconds < 0
        ):
            raise ValueError("capacity_window_invalid")
        else:
            normalized_window = float(window_seconds)
        if representative_environment:
            if not typed_metrics or not any(
                value is not None for value in typed_metrics.values()
            ):
                raise ValueError("capacity_metrics_missing")
            if not workload:
                raise ValueError("capacity_workload_missing")
            capacity_fact = {
                "measured": True,
                "correctness_gate": "pass",
                "workload": cast("JsonValue", dict(workload)),
                "window_seconds": normalized_window,
                "metrics": cast("JsonValue", typed_metrics),
            }
            withheld = False
            withheld_code = None
        else:
            withheld = True
            withheld_code = "functional_only_is_not_qualification"
    else:
        normalized_status = status
        normalized_category = status_category
        withheld = True
        withheld_code = status_category
    unmeasured_list: list[str] = []
    for item in [*unmeasured_surfaces, *withheld_extra]:
        if CAPACITY_UNMEASURED_NAME.fullmatch(item) is None:
            raise ValueError("capacity_unmeasured_name_invalid")
        if item not in unmeasured_list:
            unmeasured_list.append(item)
    if capacity_fact is None:
        withheld = True
        marker = f"{spec.scenario_id}.capacity_fact"
        if marker not in unmeasured_list:
            unmeasured_list.append(marker)
    if normalized_status == "unmeasured" and not unmeasured_list:
        unmeasured_list.append(f"{spec.scenario_id}.capacity_fact")
    entry: dict[str, JsonValue] = {
        "scenario_id": spec.scenario_id,
        "surface": spec.surface,
        "topology": topology,
        "status": normalized_status,
        "status_category": normalized_category,
        "audits": cast("JsonValue", typed_audits),
        "observations": cast("JsonValue", dict(observations)),
        "capacity_fact": cast("JsonValue", capacity_fact),
        "capacity_fact_withheld": withheld,
        "withheld_code": withheld_code,
        "unmeasured_surfaces": cast("JsonValue", unmeasured_list),
    }
    return entry, unmeasured_list


def _capacity_default_scenarios(
    classification: Mapping[str, JsonValue],
) -> list[dict[str, JsonValue]]:
    representative = classification.get("representative_environment") is True
    reasons_value = classification.get("classification_codes")
    first_reason = "representative_environment_unavailable"
    if isinstance(reasons_value, list):
        for item in cast("list[object]", reasons_value):
            if isinstance(item, str):
                first_reason = item
                break
    entries: list[dict[str, JsonValue]] = []
    for spec in CAPACITY_SCENARIO_SPECS:
        entry, _ = _capacity_scenario_entry(
            spec,
            topology=None,
            status="not_run" if representative else "blocked",
            status_category=(
                "capacity_audit_not_executed" if representative else first_reason
            ),
            audits={},
            observations={},
            workload={},
            window_seconds=None,
            metrics={},
            representative_environment=False,
        )
        entries.append(entry)
    return entries


def _capacity_fixture_report() -> dict[str, JsonValue]:
    report: dict[str, JsonValue] = {}
    for key, name in CAPACITY_FIXTURE_NAMES.items():
        info = inspect_fixture(FIXTURE_ROOT / name, TOPOLOGY_BY_KEY[key])
        report[key] = cast(
            "JsonValue",
            {
                "fixture_id": info.fixture_id,
                "sha256": info.sha256,
                "backend": info.backend,
                "cluster_mode": info.cluster_mode,
                "profile": info.profile,
                "pool_max_connections": info.pool_max_connections,
                "provider_max_connections": info.provider_max_connections,
            },
        )
    return report


def build_capacity_audit_report(
    *,
    binary: Path | None,
    stabilization_seconds: float,
    database_url_present: bool = False,
    postgresql: Mapping[str, JsonValue] | None = None,
    scenarios: Sequence[Mapping[str, JsonValue]] | None = None,
    matrix_cells: Sequence[Mapping[str, JsonValue]] | None = None,
    topology: str | None = None,
) -> dict[str, JsonValue]:
    fixtures = {
        topology_key: inspect_fixture(
            FIXTURE_ROOT / item.fixture_name,
            item,
        )
        for topology_key, item in TOPOLOGY_BY_KEY.items()
    }
    capacity_fixtures = _capacity_fixture_report()
    host = _host_facts()
    repository = _repository_facts()
    binary_facts = _binary_facts(binary)
    postgres_block: Mapping[str, JsonValue]
    if postgresql is None:
        postgres_block = _capacity_default_postgres_block(fixtures)
    else:
        postgres_block = dict(postgresql)
    inputs: dict[str, JsonValue] = {
        "database_environment": {
            "name": FUNCTIONAL_DATABASE_URL_ENV,
            "present": bool(database_url_present),
        }
    }
    classification = _capacity_classification(
        host=host,
        postgresql=postgres_block,
        inputs=inputs,
        repository=repository,
        binary=binary_facts,
    )
    if scenarios is None:
        scenario_entries = _capacity_default_scenarios(classification)
    else:
        scenario_entries = [dict(item) for item in scenarios]
    if matrix_cells is None:
        host_representative = (
            classification.get("representative_linux_hardware") is True
        )
        cells = generate_matrix(
            fixtures,
            run_id=uuid.uuid4().hex,
            disposition="not_run" if host_representative else "blocked",
            status_category=(
                "matrix_generated_without_load_execution"
                if host_representative
                else "representative_linux_hardware_unavailable"
            ),
            stabilization_seconds=stabilization_seconds,
        )
    else:
        cells = [dict(item) for item in matrix_cells]
    scenario_mappings = [
        cast("Mapping[str, object]", item) for item in scenario_entries
    ]
    matrix_mappings = [cast("Mapping[str, object]", item) for item in cells]
    derived_status = _capacity_derived_run_status(
        classification, scenario_mappings, matrix_mappings
    )
    evidence_class, qualification = _capacity_evidence_for(
        classification, derived_status
    )
    unmeasured: list[str] = []
    for scenario in scenario_entries:
        listed = scenario.get("unmeasured_surfaces")
        if isinstance(listed, list):
            for item in cast("list[object]", listed):
                if isinstance(item, str) and item not in unmeasured:
                    unmeasured.append(item)
    if topology is None:
        if classification.get("representative_environment") is True:
            topology = "postgres_multi"
        elif classification.get("representative_linux_hardware") is False:
            topology = "sqlite_single"
    summary = _capacity_summary(scenario_mappings, matrix_mappings)
    return {
        "schema_version": CAPACITY_AUDIT_SCHEMA,
        "evidence_class": evidence_class,
        "qualification_evidence": qualification,
        "generated_at_unix_seconds": int(time.time()),
        "run_mode": "capacity_audit",
        "repository": repository,
        "binary": binary_facts,
        "fixtures": _fixture_report(fixtures),
        "capacity_fixtures": capacity_fixtures,
        "host": host,
        "postgresql": cast("JsonValue", dict(postgres_block)),
        "inputs": cast("JsonValue", inputs),
        "classification": classification,
        "topology": topology,
        "matrix": cast("JsonValue", cells),
        "scenarios": cast("JsonValue", scenario_entries),
        "unmeasured_surfaces": cast("JsonValue", unmeasured),
        "run_status": derived_status,
        "execution_summary": cast("JsonValue", summary),
    }


def _capacity_validate_bounded_value(value: object, depth: int = 0) -> None:
    if depth > 4:
        raise SanitizationFailureError("capacity_report_observations_invalid")
    if value is None or isinstance(value, (bool, int)):
        return
    if isinstance(value, float):
        if not math.isfinite(value):
            raise SanitizationFailureError("capacity_report_observations_invalid")
        return
    if isinstance(value, str):
        if len(value.encode("utf-8", "replace")) > MAX_STRING_BYTES:
            raise SanitizationFailureError("capacity_report_observations_invalid")
        return
    if isinstance(value, list):
        items = cast("list[object]", value)
        if len(items) > MAX_JSON_ITEMS:
            raise SanitizationFailureError("capacity_report_observations_invalid")
        for item in items:
            _capacity_validate_bounded_value(item, depth + 1)
        return
    mapping = _mapping(value)
    if mapping is None:
        raise SanitizationFailureError("capacity_report_observations_invalid")
    if len(mapping) > MAX_JSON_ITEMS:
        raise SanitizationFailureError("capacity_report_observations_invalid")
    for key, item in mapping.items():
        if not key or len(key) > 128:
            raise SanitizationFailureError("capacity_report_observations_invalid")
        _capacity_validate_bounded_value(item, depth + 1)


def _capacity_validate_small_mapping(value: object) -> None:
    mapping = _mapping(value)
    if mapping is None or not mapping or len(mapping) > 32:
        raise SanitizationFailureError("capacity_report_workload_invalid")
    for key, item in mapping.items():
        if not key or len(key) > 64:
            raise SanitizationFailureError("capacity_report_workload_invalid")
        if isinstance(item, str):
            if len(item.encode("utf-8", "replace")) > 128:
                raise SanitizationFailureError("capacity_report_workload_invalid")
        elif isinstance(item, float):
            if not math.isfinite(item):
                raise SanitizationFailureError("capacity_report_workload_invalid")
        elif item is not None and not isinstance(item, (bool, int)):
            raise SanitizationFailureError("capacity_report_workload_invalid")


def _capacity_validate_audits(value: object) -> tuple[dict[str, bool], list[str]]:
    audits = _mapping(value)
    if audits is None or len(audits) > 32:
        raise SanitizationFailureError("capacity_report_audits_invalid")
    statuses: dict[str, bool] = {}
    failed: list[str] = []
    for name, entry in audits.items():
        if not name or len(name) > 64:
            raise SanitizationFailureError("capacity_report_audits_invalid")
        mapping = _mapping(entry)
        if mapping is None:
            raise SanitizationFailureError("capacity_report_audits_invalid")
        status = mapping.get("status")
        if status not in CAPACITY_AUDIT_AUDIT_STATUSES:
            raise SanitizationFailureError("capacity_report_audits_invalid")
        observed = mapping.get("observed_count")
        violations = mapping.get("violation_count")
        if observed is not None and type(observed) is not int:
            raise SanitizationFailureError("capacity_report_audits_invalid")
        if violations is not None and type(violations) is not int:
            raise SanitizationFailureError("capacity_report_audits_invalid")
        category = mapping.get("category")
        if category is not None and (
            not isinstance(category, str) or len(category) > 128
        ):
            raise SanitizationFailureError("capacity_report_audits_invalid")
        statuses[name] = status == "pass"
        if status == "fail":
            failed.append(name)
    return statuses, failed


def _capacity_validate_unmeasured_list(value: object) -> list[str]:
    if not isinstance(value, list):
        raise SanitizationFailureError("capacity_report_unmeasured_invalid")
    items = cast("list[object]", value)
    if len(items) > 128:
        raise SanitizationFailureError("capacity_report_unmeasured_invalid")
    result: list[str] = []
    for item in items:
        if (
            not isinstance(item, str)
            or len(item) > 128
            or CAPACITY_UNMEASURED_NAME.fullmatch(item) is None
        ):
            raise SanitizationFailureError("capacity_report_unmeasured_invalid")
        if item in result:
            raise SanitizationFailureError("capacity_report_unmeasured_invalid")
        result.append(item)
    return result


def validate_capacity_audit_report(report: Mapping[str, JsonValue]) -> None:
    if report.get("schema_version") != CAPACITY_AUDIT_SCHEMA:
        raise SanitizationFailureError("capacity_report_schema_invalid")
    required = {
        "schema_version",
        "evidence_class",
        "qualification_evidence",
        "generated_at_unix_seconds",
        "run_mode",
        "repository",
        "binary",
        "fixtures",
        "capacity_fixtures",
        "host",
        "postgresql",
        "inputs",
        "classification",
        "topology",
        "matrix",
        "scenarios",
        "unmeasured_surfaces",
        "run_status",
        "execution_summary",
    }
    if not required.issubset(report):
        raise SanitizationFailureError("capacity_report_schema_incomplete")
    if report.get("run_mode") != "capacity_audit":
        raise SanitizationFailureError("capacity_report_run_mode_invalid")
    generated = report.get("generated_at_unix_seconds")
    if type(generated) is not int or generated < 0:
        raise SanitizationFailureError("capacity_report_timestamp_invalid")
    repository = _mapping(report.get("repository"))
    binary = _mapping(report.get("binary"))
    host = _mapping(report.get("host"))
    postgresql = _mapping(report.get("postgresql"))
    inputs = _mapping(report.get("inputs"))
    fixtures = _mapping(report.get("fixtures"))
    capacity_fixtures = _mapping(report.get("capacity_fixtures"))
    if (
        repository is None
        or binary is None
        or host is None
        or postgresql is None
        or inputs is None
        or fixtures is None
        or capacity_fixtures is None
    ):
        raise SanitizationFailureError("capacity_report_facts_invalid")
    for key in TOPOLOGY_KEYS:
        fixture_entry = _mapping(fixtures.get(key))
        if fixture_entry is None:
            raise SanitizationFailureError("capacity_report_fixture_invalid")
        sha = fixture_entry.get("sha256")
        if not isinstance(sha, str) or re.fullmatch(r"[0-9a-f]{64}", sha) is None:
            raise SanitizationFailureError("capacity_report_fixture_invalid")
    for key in CAPACITY_FIXTURE_NAMES:
        fixture_entry = _mapping(capacity_fixtures.get(key))
        if fixture_entry is None:
            raise SanitizationFailureError("capacity_report_fixture_invalid")
        sha = fixture_entry.get("sha256")
        if not isinstance(sha, str) or re.fullmatch(r"[0-9a-f]{64}", sha) is None:
            raise SanitizationFailureError("capacity_report_fixture_invalid")
    database_environment = _mapping(inputs.get("database_environment"))
    if (
        database_environment is None
        or database_environment.get("name") != FUNCTIONAL_DATABASE_URL_ENV
        or type(database_environment.get("present")) is not bool
    ):
        raise SanitizationFailureError("capacity_report_inputs_invalid")
    computed = _capacity_classification(
        host=host,
        postgresql=postgresql,
        inputs=inputs,
        repository=repository,
        binary=binary,
    )
    declared_host_representative = host.get("representative_linux_hardware_available")
    if (
        type(declared_host_representative) is not bool
        or declared_host_representative is not computed["representative_linux_hardware"]
    ):
        raise SanitizationFailureError("capacity_report_host_facts_invalid")
    declared_classification = _mapping(report.get("classification"))
    if declared_classification is None or cast(
        "JsonValue", dict(declared_classification)
    ) != cast("JsonValue", computed):
        raise SanitizationFailureError("capacity_report_classification_invalid")
    matrix_value = report.get("matrix")
    _validate_matrix_cells(matrix_value)
    matrix_cells = cast("list[object]", matrix_value)
    matrix_mappings: list[Mapping[str, object]] = []
    for cell in matrix_cells:
        cell_mapping = _mapping(cell)
        if cell_mapping is None:
            raise SanitizationFailureError("capacity_report_matrix_invalid")
        matrix_mappings.append(cell_mapping)
    unmeasured = _capacity_validate_unmeasured_list(report.get("unmeasured_surfaces"))
    scenarios_value = report.get("scenarios")
    if not isinstance(scenarios_value, list) or len(scenarios_value) > 64:
        raise SanitizationFailureError("capacity_report_scenarios_invalid")
    if not scenarios_value:
        raise SanitizationFailureError("capacity_report_scenarios_invalid")
    representative_environment = computed.get("representative_environment") is True
    required_scenario = {
        "scenario_id",
        "surface",
        "topology",
        "status",
        "status_category",
        "audits",
        "observations",
        "capacity_fact",
        "capacity_fact_withheld",
        "withheld_code",
        "unmeasured_surfaces",
    }
    scenario_mappings: list[Mapping[str, object]] = []
    seen_ids: set[str] = set()
    for scenario_value in cast("list[object]", scenarios_value):
        scenario = _mapping(scenario_value)
        if scenario is None or not required_scenario.issubset(scenario):
            raise SanitizationFailureError("capacity_report_scenarios_invalid")
        scenario_id = scenario.get("scenario_id")
        if (
            not isinstance(scenario_id, str)
            or scenario_id not in CAPACITY_SCENARIO_BY_ID
        ):
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        if scenario_id in seen_ids:
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        seen_ids.add(scenario_id)
        spec = CAPACITY_SCENARIO_BY_ID[scenario_id]
        if scenario.get("surface") != spec.surface:
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        topology_value = scenario.get("topology")
        if topology_value is not None and (
            not isinstance(topology_value, str) or topology_value not in TOPOLOGY_KEYS
        ):
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        status = scenario.get("status")
        if status not in CAPACITY_AUDIT_STATUSES:
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        category = scenario.get("status_category")
        if not isinstance(category, str) or not category or len(category) > 128:
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        observations = scenario.get("observations")
        if _mapping(observations) is None:
            raise SanitizationFailureError("capacity_report_scenario_invalid")
        _capacity_validate_bounded_value(observations)
        entry_unmeasured = _capacity_validate_unmeasured_list(
            scenario.get("unmeasured_surfaces")
        )
        if len(entry_unmeasured) > 32:
            raise SanitizationFailureError("capacity_report_unmeasured_invalid")
        audit_statuses, failed = _capacity_validate_audits(scenario.get("audits"))
        withheld = scenario.get("capacity_fact_withheld")
        if type(withheld) is not bool:
            raise SanitizationFailureError("capacity_report_capacity_fact_invalid")
        withheld_code = scenario.get("withheld_code")
        if withheld_code is not None and (
            not isinstance(withheld_code, str)
            or not withheld_code
            or len(withheld_code) > 128
        ):
            raise SanitizationFailureError("capacity_report_capacity_fact_invalid")
        capacity_fact = scenario.get("capacity_fact")
        if failed:
            if (
                status != "fail"
                or withheld is not True
                or withheld_code != "correctness_audit_failed"
                or capacity_fact is not None
            ):
                raise SanitizationFailureError(
                    "capacity_report_correctness_gate_invalid"
                )
        elif status == "pass":
            if not any(audit_statuses.values()):
                raise SanitizationFailureError("capacity_report_audits_invalid")
            if representative_environment:
                if withheld is not False or withheld_code is not None:
                    raise SanitizationFailureError(
                        "capacity_report_capacity_fact_invalid"
                    )
                fact = _mapping(capacity_fact)
                if (
                    fact is None
                    or fact.get("measured") is not True
                    or fact.get("correctness_gate") != "pass"
                ):
                    raise SanitizationFailureError(
                        "capacity_report_capacity_fact_invalid"
                    )
                _capacity_validate_small_mapping(fact.get("workload"))
                window = fact.get("window_seconds")
                if window is None:
                    window_marker = f"{scenario_id}.window_seconds"
                    if (
                        window_marker not in unmeasured
                        or window_marker not in entry_unmeasured
                    ):
                        raise SanitizationFailureError(
                            "capacity_report_unmeasured_surface_missing"
                        )
                elif (
                    isinstance(window, bool)
                    or not isinstance(window, (int, float))
                    or not math.isfinite(float(window))
                    or window < 0
                ):
                    raise SanitizationFailureError(
                        "capacity_report_capacity_fact_invalid"
                    )
                metrics = _mapping(fact.get("metrics"))
                if metrics is None or not metrics:
                    raise SanitizationFailureError(
                        "capacity_report_capacity_fact_invalid"
                    )
                measured_values = 0
                for key, value in metrics.items():
                    if key not in CAPACITY_AUDIT_METRIC_KEYS:
                        raise SanitizationFailureError(
                            "capacity_report_capacity_fact_invalid"
                        )
                    if value is None:
                        marker = f"{scenario_id}.{key}"
                        if marker not in unmeasured or marker not in entry_unmeasured:
                            raise SanitizationFailureError(
                                "capacity_report_unmeasured_surface_missing"
                            )
                    elif (
                        isinstance(value, bool)
                        or not isinstance(value, (int, float))
                        or not math.isfinite(float(value))
                        or abs(float(value)) > 1e12
                    ):
                        raise SanitizationFailureError(
                            "capacity_report_capacity_fact_invalid"
                        )
                    else:
                        measured_values += 1
                if measured_values == 0:
                    raise SanitizationFailureError(
                        "capacity_report_capacity_fact_invalid"
                    )
            else:
                if (
                    capacity_fact is not None
                    or withheld is not True
                    or withheld_code != "functional_only_is_not_qualification"
                ):
                    raise SanitizationFailureError(
                        "capacity_report_capacity_fact_invalid"
                    )
        else:
            if (
                capacity_fact is not None
                or withheld is not True
                or not isinstance(withheld_code, str)
                or not withheld_code
            ):
                raise SanitizationFailureError("capacity_report_capacity_fact_invalid")
            if status == "unmeasured" and not any(
                item.startswith(f"{scenario_id}.") for item in entry_unmeasured
            ):
                raise SanitizationFailureError("capacity_report_unmeasured_invalid")
        if capacity_fact is None:
            marker = f"{scenario_id}.capacity_fact"
            if marker not in unmeasured or marker not in entry_unmeasured:
                raise SanitizationFailureError(
                    "capacity_report_unmeasured_surface_missing"
                )
        scenario_mappings.append(scenario)
    if seen_ids != set(CAPACITY_AUDIT_SCENARIO_IDS):
        raise SanitizationFailureError("capacity_report_scenario_set_incomplete")
    run_status = report.get("run_status")
    if not isinstance(run_status, str) or run_status not in CAPACITY_AUDIT_RUN_STATUSES:
        raise SanitizationFailureError("capacity_report_run_status_invalid")
    derived_run_status = _capacity_derived_run_status(
        computed, scenario_mappings, matrix_mappings
    )
    if run_status != derived_run_status:
        raise SanitizationFailureError("capacity_report_run_status_invalid")
    evidence_class = report.get("evidence_class")
    if (
        not isinstance(evidence_class, str)
        or evidence_class not in CAPACITY_AUDIT_EVIDENCE_CLASSES
    ):
        raise SanitizationFailureError("capacity_report_evidence_class_invalid")
    expected_class, expected_evidence = _capacity_evidence_for(computed, run_status)
    if evidence_class != expected_class:
        raise SanitizationFailureError("capacity_report_evidence_class_invalid")
    qualification = report.get("qualification_evidence")
    if type(qualification) is not bool or qualification is not expected_evidence:
        raise SanitizationFailureError("capacity_report_qualification_invalid")
    topology_value = report.get("topology")
    if topology_value is not None and (
        not isinstance(topology_value, str) or topology_value not in TOPOLOGY_KEYS
    ):
        raise SanitizationFailureError("capacity_report_topology_invalid")
    summary = _mapping(report.get("execution_summary"))
    expected_summary = _capacity_summary(scenario_mappings, matrix_mappings)
    if summary is None or cast("JsonValue", dict(summary)) != cast(
        "JsonValue", expected_summary
    ):
        raise SanitizationFailureError("capacity_report_summary_invalid")


def _sanitize_capacity_audit_report(
    report: Mapping[str, JsonValue],
) -> dict[str, JsonValue]:
    validate_capacity_audit_report(report)
    safe_value = sanitize_json(dict(report))
    safe = _mapping(safe_value)
    if safe is None:
        raise SanitizationFailureError("report_sanitizer_rejected")
    typed_safe = cast("dict[str, JsonValue]", dict(safe))
    validate_capacity_audit_report(typed_safe)
    return typed_safe


def write_report(path: Path, report: Mapping[str, JsonValue]) -> None:
    """Sanitize and validate before atomically publishing an artifact."""
    if report.get("schema_version") == CAPACITY_AUDIT_SCHEMA:
        safe = _sanitize_capacity_audit_report(report)
    else:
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
MEMBER_CHANGED_PASSWORD = "Qscale-Member-2026-Changed!"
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
    *,
    member_prepaid_dollars: int = 100,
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
    for username, amount_dollars in (
        (ADMIN_USERNAME, "100"),
        (MEMBER_USERNAME, str(member_prepaid_dollars)),
    ):
        account_id = _user_id(cell_database, username)
        try:
            adjustment = session.post_form(
                "/admin/billing/adjustment",
                {
                    "account_id": account_id,
                    "bucket": "prepaid",
                    "amount_dollars": amount_dollars,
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


class _CapacityCleanupError(RuntimeError):
    """A capacity-audit child or temporary resource could not be torn down."""


@dataclass
class _CapacityOutcome:
    status: str
    status_category: str
    audits: dict[str, dict[str, JsonValue]]
    observations: dict[str, JsonValue]
    workload: dict[str, JsonValue]
    window_seconds: float | None
    metrics: dict[str, JsonValue]
    unmeasured_surfaces: tuple[str, ...] = ()


@dataclass
class _CapacityHarness:
    topology: TopologySpec
    fixture: FixtureInfo
    provider: LoopbackProvider
    billing: LoopbackBilling
    children: ChildSupervisor
    root: Path
    nodes: list[_RunningNode]
    ports: list[int]
    credentials: _Credentials
    database: _CellDatabase
    admin_session: _BrowserSession
    member_session: _BrowserSession
    admin_cookie: str
    csrf_verified: bool
    cross_node_status: int | None
    unauthorized_status: int | None
    authorized_status: int | None

    @property
    def is_multi(self) -> bool:
        return self.topology.cluster_mode == "multi"

    def admin_get(self, path: str) -> _HttpReply:
        return _http_request(
            self.ports[0],
            "GET",
            path,
            headers={"Cookie": f"eggpool_session={self.admin_cookie}"},
            timeout=15.0,
        )

    def runtime_snapshot(self) -> list[dict[str, JsonValue]]:
        return [_capture_runtime(port, self.admin_cookie) for port in self.ports]


def _capacity_gate(
    passed: bool,
    *,
    observed: int | None,
    category_ok: str,
    category_fail: str,
    violations: int = 0,
) -> dict[str, JsonValue]:
    if passed:
        return _audit_result(
            status="pass",
            observed=observed,
            violations=0,
            category=category_ok,
        )
    return _audit_result(
        status="fail",
        observed=observed,
        violations=max(1, violations),
        category=category_fail,
    )


def _capacity_not_run(category: str) -> dict[str, JsonValue]:
    return _audit_result(
        status="not_run",
        observed=None,
        violations=None,
        category=category,
    )


def _capacity_metrics_from_outcomes(
    outcomes: Sequence[RequestOutcome],
    wall_seconds: float,
    *,
    pool_wait_ms: float | None = None,
    lock_wait_ms: float | None = None,
    failover_seconds: float | None = None,
    query_count: int | None = None,
    stabilization_seconds: float | None = None,
) -> dict[str, JsonValue]:
    raw = _metrics_from_outcomes(outcomes, wall_seconds)
    metrics: dict[str, JsonValue] = {
        "completed_requests": raw.get("completed_requests"),
        "requests_per_second": raw.get("requests_per_second"),
        "p50_latency_ms": raw.get("p50_latency_ms"),
        "p95_latency_ms": raw.get("p95_latency_ms"),
        "p99_latency_ms": raw.get("p99_latency_ms"),
        "ttft_p95_ms": raw.get("ttft_p95_ms"),
        "error_count": raw.get("error_count"),
        "refusal_count": raw.get("refusal_count"),
        "cancelled_count": raw.get("cancelled_count"),
        "database_pool_wait_ms": pool_wait_ms,
        "database_lock_wait_ms": lock_wait_ms,
        "failover_seconds": failover_seconds,
        "query_count": query_count,
        "stabilization_seconds": stabilization_seconds,
    }
    return metrics


def _capacity_outcome_from_status(
    status: int | None, elapsed_ms: float, *, refusal_code: str | None = None
) -> RequestOutcome:
    if status == 200:
        category = "completed"
    elif status == 429:
        category = "refused"
    elif status is None:
        category = "transport_error"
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
        ttft_ms=None,
        refusal_code=refusal_code,
    )


def _capacity_outcome(
    *,
    audits: Mapping[str, Mapping[str, JsonValue]],
    observations: Mapping[str, JsonValue],
    workload: Mapping[str, JsonValue],
    metrics: Mapping[str, JsonValue],
    window_seconds: float | None,
    pass_category: str,
    unmeasured_surfaces: Sequence[str] = (),
) -> _CapacityOutcome:
    typed: dict[str, dict[str, JsonValue]] = {
        name: dict(audit) for name, audit in audits.items()
    }
    failed = sorted(
        name for name, audit in typed.items() if audit.get("status") == "fail"
    )
    if failed:
        return _CapacityOutcome(
            status="fail",
            status_category=f"correctness_audit_failed_{failed[0]}"[:128],
            audits=typed,
            observations=dict(observations),
            workload=dict(workload),
            window_seconds=window_seconds,
            metrics=dict(metrics),
            unmeasured_surfaces=tuple(unmeasured_surfaces),
        )
    return _CapacityOutcome(
        status="pass",
        status_category=pass_category,
        audits=typed,
        observations=dict(observations),
        workload=dict(workload),
        window_seconds=window_seconds,
        metrics=dict(metrics),
        unmeasured_surfaces=tuple(unmeasured_surfaces),
    )


def _capacity_wait_for(
    predicate: Callable[[], bool], timeout: float, *, poll_seconds: float = 0.25
) -> bool:
    deadline = time.monotonic() + max(0.1, timeout)
    while True:
        try:
            if predicate():
                return True
        except ProvisioningError:
            pass
        if time.monotonic() >= deadline:
            return False
        time.sleep(poll_seconds)


def _capacity_state_counts(database: _CellDatabase, table: str) -> dict[str, int]:
    allowed = {
        "billing_settlement_delivery": "state",
        "billing_topup_requests": "state",
        "billing_plan_periods": "state",
    }
    column = allowed.get(table)
    if column is None:
        raise ProvisioningError("capacity_state_table_unexpected")
    rows = _query_rows(
        database, f"SELECT {column}, COUNT(*) FROM {table} GROUP BY {column}"
    )
    counts: dict[str, int] = {}
    for row in rows:
        if len(row) < 2:
            continue
        try:
            counts[row[0]] = int(row[1])
        except ValueError:
            continue
    return counts


def _capacity_public_get(
    port: int, path: str
) -> tuple[int | None, bytes, dict[str, str], float]:
    started = time.monotonic()
    try:
        reply = _http_request(port, "GET", path, timeout=15.0)
    except (OSError, http.client.HTTPException):
        return None, b"", {}, round((time.monotonic() - started) * 1000.0, 3)
    headers: dict[str, str] = {}
    for name, value in reply.headers:
        headers[name.casefold()] = value
    elapsed = round((time.monotonic() - started) * 1000.0, 3)
    return reply.status, reply.body, headers, elapsed


def _capacity_public_csrf(port: int, path: str) -> tuple[str, str] | None:
    try:
        reply = _http_request(port, "GET", path, timeout=10.0)
    except (OSError, http.client.HTTPException):
        return None
    if reply.status != 200:
        return None
    cookie: str | None = None
    for name, value in reply.headers:
        if name.casefold() != "set-cookie":
            continue
        pair = value.split(";", 1)[0]
        key, separator, cookie_value = pair.partition("=")
        if separator and key.strip() == "eggpool_public_csrf" and cookie_value:
            cookie = cookie_value.strip()
    match = re.search(rb'name="csrf" value="([0-9a-fA-F]{16,128})"', reply.body)
    if cookie is None or match is None:
        return None
    return cookie, match.group(1).decode("ascii")


def _capacity_public_post(
    port: int,
    path: str,
    fields: Mapping[str, str],
    *,
    csrf_cookie: str | None = None,
    timeout: float = 30.0,
) -> _HttpReply | None:
    headers = {
        "Origin": f"http://127.0.0.1:{port}",
        "Referer": f"http://127.0.0.1:{port}{path}",
        "Content-Type": "application/x-www-form-urlencoded",
    }
    if csrf_cookie is not None:
        headers["Cookie"] = f"eggpool_public_csrf={csrf_cookie}"
    try:
        return _http_request(
            port,
            "POST",
            path,
            headers=headers,
            body=urllib.parse.urlencode(dict(fields)).encode("utf-8"),
            timeout=timeout,
        )
    except (OSError, http.client.HTTPException):
        return None


def _capacity_login_attempt(
    port: int, username: str, password: str, *, timeout: float = 20.0
) -> tuple[int | None, float, bool]:
    started = time.monotonic()
    try:
        reply = _http_request(
            port,
            "POST",
            "/login",
            headers={
                "Origin": f"http://127.0.0.1:{port}",
                "Referer": f"http://127.0.0.1:{port}/login",
                "Content-Type": "application/x-www-form-urlencoded",
            },
            body=urllib.parse.urlencode(
                {"username": username, "password": password}
            ).encode("utf-8"),
            timeout=timeout,
        )
    except (OSError, http.client.HTTPException):
        return None, round((time.monotonic() - started) * 1000.0, 3), False
    session_issued = False
    for name, value in reply.headers:
        if name.casefold() == "set-cookie" and "eggpool_session=" in value:
            session_issued = True
    return reply.status, round((time.monotonic() - started) * 1000.0, 3), session_issued


def _capacity_credit_grant(
    port: int, token: str, payload: Mapping[str, object]
) -> tuple[int | None, dict[str, JsonValue] | None]:
    try:
        reply = _http_request(
            port,
            "POST",
            "/payments/credit",
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
            },
            body=json.dumps(dict(payload)).encode("utf-8"),
            timeout=15.0,
        )
    except (OSError, http.client.HTTPException):
        return None, None
    parsed: dict[str, JsonValue] | None = None
    try:
        decoded = cast("object", json.loads(reply.body.decode("utf-8")))
    except (UnicodeDecodeError, ValueError):
        decoded = None
    mapping = _mapping(decoded)
    if mapping is not None:
        parsed = {key: _scalar(value) for key, value in mapping.items()}
    return reply.status, parsed


def _capacity_seed_plan_grant(
    database: _CellDatabase, plan_id: str, grant_microdollars: int
) -> None:
    if plan_id != PLAN_ID or grant_microdollars <= 0:
        raise ProvisioningError("capacity_plan_grant_seed_refused")
    if database.backend == "sqlite":
        if database.sqlite_path is None:
            raise ProvisioningError("capacity_sqlite_path_missing")
        connection = sqlite3.connect(str(database.sqlite_path), timeout=10.0)
        try:
            connection.execute("PRAGMA busy_timeout = 5000")
            connection.execute(
                "UPDATE commercial_plans SET grant_microdollars = ? WHERE id = ?",
                (grant_microdollars, plan_id),
            )
            connection.commit()
        except sqlite3.Error as error:
            raise ProvisioningError("capacity_plan_grant_seed_failed") from error
        finally:
            connection.close()
        return
    if database.endpoint is None or database.database_name is None:
        raise ProvisioningError("capacity_postgres_target_missing")
    if re.fullmatch(r"[a-z0-9_-]{1,64}", plan_id) is None:
        raise ProvisioningError("capacity_plan_grant_seed_refused")
    code, _stdout = _psql_exec(
        database.endpoint,
        database.database_name,
        f"UPDATE commercial_plans SET grant_microdollars = {int(grant_microdollars)} "
        f"WHERE id = '{plan_id}'",
    )
    if code != 0:
        raise ProvisioningError("capacity_plan_grant_seed_failed")


@contextlib.contextmanager
def _open_capacity_harness(
    *,
    binary: Path,
    topology_key: str,
    endpoint: _PostgresEndpoint | None,
    provider_delay_seconds: float = 0.0,
    billing_delay_seconds: float = 0.0,
    member_prepaid_dollars: int = 100,
) -> Generator[_CapacityHarness]:
    topology = TOPOLOGY_BY_KEY[topology_key]
    fixture = inspect_fixture(
        FIXTURE_ROOT / CAPACITY_FIXTURE_NAMES[topology_key], topology
    )
    is_postgres = topology.backend == "postgres"
    is_multi = topology.cluster_mode == "multi"
    try:
        root = Path(tempfile.mkdtemp(prefix="qcap-", dir="/tmp"))
    except OSError:
        root = Path(tempfile.mkdtemp(prefix="qcap-"))
    provider: LoopbackProvider | None = None
    billing: LoopbackBilling | None = None
    children: ChildSupervisor | None = None
    provider_started = False
    billing_started = False
    database_name: str | None = None
    created_db = False
    nodes: list[_RunningNode] = []
    pending_error: BaseException | None = None
    cleanup_failure: Exception | None = None
    stopped = False

    def stop_children() -> None:
        nonlocal stopped, cleanup_failure
        if stopped or children is None:
            return
        stopped = True
        for node in nodes:
            if node.process is not None:
                try:
                    _graceful_stop_node(node, children)
                except Exception as error:  # noqa: BLE001 - recorded and re-raised
                    if cleanup_failure is None:
                        cleanup_failure = error
        try:
            children.stop_all()
        except Exception as error:  # noqa: BLE001 - recorded and re-raised
            if cleanup_failure is None:
                cleanup_failure = error

    try:
        provider = LoopbackProvider(response_delay_seconds=provider_delay_seconds)
        provider.__enter__()
        provider_started = True
        billing = LoopbackBilling(response_delay_seconds=billing_delay_seconds)
        billing.__enter__()
        billing_started = True
        children = ChildSupervisor()
        cell_database: _CellDatabase | None = None
        if is_postgres:
            if endpoint is None:
                raise ProvisioningError("postgresql_environment_missing")
            database_name = f"qcap_{uuid.uuid4().hex[:18]}"
            try:
                _create_postgres_database(endpoint, database_name)
            except ProvisioningError as error:
                raise ProvisioningError(
                    "postgresql_database_privilege_unavailable"
                ) from error
            created_db = True
            node_database_url = _cell_database_url(endpoint, database_name)
            cell_database = _CellDatabase(
                backend="postgres",
                endpoint=endpoint,
                database_name=database_name,
                node_database_url=node_database_url,
            )
        else:
            node_database_url = None
        plans = build_node_plans(topology.node_count, root / "nodes")
        sqlite_db_path = plans[0].directory / "usage.sqlite3"
        if not is_postgres:
            cell_database = _CellDatabase(backend="sqlite", sqlite_path=sqlite_db_path)
        provider_port = _url_port(provider.base_url)
        billing_port = _url_port(billing.base_url)
        for index, plan in enumerate(plans):
            content = render_fixture(
                fixture,
                plan,
                provider_port=provider_port,
                billing_port=billing_port,
                database_path=None if is_postgres else sqlite_db_path,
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
            environment[CAPACITY_PAYMENTS_SIGNING_KEY_ENV] = (
                CAPACITY_PAYMENTS_SIGNING_KEY_VALUE
            )
            environment[CAPACITY_PAYMENTS_GRANT_TOKEN_ENV] = (
                CAPACITY_PAYMENTS_GRANT_TOKEN_VALUE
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
        admin_session, _browser_facts = _configure_billing_flows(
            ports[0],
            credentials,
            cell_database,
            member_prepaid_dollars=member_prepaid_dollars,
        )
        admin_cookie = admin_session.cookies.get("eggpool_session", "")
        if not admin_cookie:
            raise ProvisioningError("admin_session_cookie_missing")
        member_session = _BrowserSession(ports[0])
        try:
            member_session.login(MEMBER_USERNAME, credentials.member_password)
        except BrowserFlowError as error:
            raise ProvisioningError("member_login_failed") from error
        try:
            changed = member_session.post_form(
                "/account/password",
                {
                    "current_password": credentials.member_password,
                    "new_password": MEMBER_CHANGED_PASSWORD,
                },
            )
        except BrowserFlowError as error:
            raise ProvisioningError("member_password_change_failed") from error
        if changed.status != 303:
            raise ProvisioningError("member_password_change_failed")
        member_session = _BrowserSession(ports[0])
        try:
            member_session.login(MEMBER_USERNAME, MEMBER_CHANGED_PASSWORD)
        except BrowserFlowError as error:
            raise ProvisioningError("member_password_change_failed") from error
        if member_session.request("GET", "/my-account").status != 200:
            raise ProvisioningError("member_password_change_failed")
        replaced_token = _run_cli(
            binary,
            nodes[0].config_path,
            nodes[0].environment,
            (
                "users",
                "token",
                MEMBER_USERNAME,
                "--label",
                "qscale-load-postchange",
                "--show-secret",
            ),
        )
        member_token = _extract_credential(
            _require_cli_success(replaced_token, "member_token_failed")
        )
        credentials = _Credentials(
            admin_token=credentials.admin_token,
            member_token=member_token,
            admin_password=credentials.admin_password,
            member_password=MEMBER_CHANGED_PASSWORD,
        )
        try:
            csrf_verified = _verify_csrf_rejection(admin_session)
        except BrowserFlowError as error:
            raise ProvisioningError("csrf_probe_failed") from error
        cross_status = _cross_node_session_status(ports[-1], admin_session)
        unauthorized_status = _probe_status(ports[0], INVALID_TOKEN_PROBE_VALUE)
        authorized_status = _probe_status(ports[0], credentials.member_token)
        probe_convergence = _wait_for_convergence(
            cell_database, PROBE_CONVERGENCE_TIMEOUT_SECONDS
        )
        if not probe_convergence.converged:
            raise ProvisioningError("probe_convergence_timeout")
        harness = _CapacityHarness(
            topology=topology,
            fixture=fixture,
            provider=provider,
            billing=billing,
            children=children,
            root=root,
            nodes=nodes,
            ports=ports,
            credentials=credentials,
            database=cell_database,
            admin_session=admin_session,
            member_session=member_session,
            admin_cookie=admin_cookie,
            csrf_verified=csrf_verified,
            cross_node_status=cross_status,
            unauthorized_status=unauthorized_status,
            authorized_status=authorized_status,
        )
        try:
            yield harness
        except BaseException as error:
            pending_error = error
    except BaseException as error:
        if pending_error is None:
            pending_error = error
    finally:
        stop_children()
        if created_db and endpoint is not None and database_name is not None:
            _drop_postgres_database(endpoint, database_name)
        if provider is not None and provider_started:
            with contextlib.suppress(Exception):
                provider.__exit__(None, None, None)
        if billing is not None and billing_started:
            with contextlib.suppress(Exception):
                billing.__exit__(None, None, None)
        shutil.rmtree(root, ignore_errors=True)
    if cleanup_failure is not None:
        raise _CapacityCleanupError(
            "capacity_child_cleanup_failed"
        ) from cleanup_failure
    if pending_error is not None:
        raise pending_error


def _capacity_audit_context(
    harness: _CapacityHarness,
    *,
    scenario: str | None = None,
    expected_live_nodes: int | None = None,
) -> _AuditContext:
    expected = (
        expected_live_nodes
        if expected_live_nodes is not None
        else (len(harness.nodes) if harness.is_multi else 0)
    )
    return _AuditContext(
        scenario=scenario,
        topology_key=harness.topology.key,
        is_postgres=harness.topology.backend == "postgres",
        is_multi=harness.is_multi,
        unauthorized_status=harness.unauthorized_status,
        authorized_status=harness.authorized_status,
        csrf_verified=harness.csrf_verified,
        cross_node_session_status=harness.cross_node_status,
        expected_live_node_count=expected,
    )


def _capacity_base_audits(
    database: _CellDatabase, context: _AuditContext
) -> dict[str, dict[str, JsonValue]]:
    raw = _run_audits(database, context)
    merged: dict[str, dict[str, JsonValue]] = {}
    for name, entry in raw.items():
        mapping = _mapping(entry)
        if mapping is not None:
            merged[name] = cast("dict[str, JsonValue]", dict(mapping))
    return merged


def _capacity_pool_delta(
    before: Sequence[Mapping[str, JsonValue]],
    after: Sequence[Mapping[str, JsonValue]],
) -> float | None:
    if len(before) != len(after) or not before:
        return None
    total = 0.0
    for before_entry, after_entry in zip(before, after, strict=False):
        delta = _pool_wait_delta(before_entry, after_entry)
        if delta is None:
            return None
        total += delta
    return total


def _capacity_scenario_admission(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    topology_key: str,
    stabilization_seconds: float,
) -> _CapacityOutcome:
    del stabilization_seconds
    with _open_capacity_harness(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
        provider_delay_seconds=0.05,
    ) as h:
        started = time.monotonic()
        runtime_before = h.runtime_snapshot()
        hot_total = 8
        distinct_total = 8
        with ThreadPoolExecutor(max_workers=2) as pool:
            hot_future = pool.submit(
                _parallel_requests,
                h.ports,
                h.credentials.admin_token,
                stream=False,
                total=hot_total,
            )
            distinct_future = pool.submit(
                _parallel_requests,
                h.ports,
                h.credentials.member_token,
                stream=False,
                total=distinct_total,
            )
            hot_groups, hot_wall = hot_future.result()
            distinct_groups, distinct_wall = distinct_future.result()
        hot_outcomes = [outcome for group in hot_groups for outcome in group]
        distinct_outcomes = [outcome for group in distinct_groups for outcome in group]
        large_body = json.dumps(
            {
                "model": MODEL_NAME,
                "input": "q" * 262144,
                "max_output_tokens": 16,
            }
        ).encode("utf-8")
        large_started = time.monotonic()
        try:
            large_reply = _http_request(
                h.ports[0],
                "POST",
                "/v1/responses",
                headers={
                    "Authorization": f"Bearer {h.credentials.admin_token}",
                    "Content-Type": "application/json",
                    "Accept": "application/json",
                },
                body=large_body,
                timeout=30.0,
            )
            large_status: int | None = large_reply.status
        except (OSError, http.client.HTTPException):
            large_status = None
        large_ms = round((time.monotonic() - large_started) * 1000.0, 3)
        large_outcome = _capacity_outcome_from_status(large_status, large_ms)
        capacity_policy_set = _set_capacity_cap(h.admin_session)
        cap_outcomes: list[RequestOutcome] = []
        if capacity_policy_set:
            cap_groups, _cap_wall = _parallel_requests(
                h.ports,
                h.credentials.admin_token,
                stream=False,
                total=8,
            )
            cap_outcomes = [outcome for group in cap_groups for outcome in group]
        expired_observed = False
        survivor_completed = 0
        restarted_healthy = False
        live_leases_ok = True
        if h.is_multi and len(h.nodes) >= 2:
            _wait_for_convergence(h.database, 15.0)
            _kill_node(h.nodes[-1], h.children)
            expired_observed = _wait_expired_node_lease(
                h.database, EXPIRED_NODE_LEASE_TIMEOUT_SECONDS
            )
            survivor_groups, _survivor_wall = _parallel_requests(
                [h.ports[0]],
                h.credentials.admin_token,
                stream=False,
                total=2,
            )
            survivor_completed = sum(
                1 for group in survivor_groups for outcome in group if outcome.completed
            )
            _reset_node_runtime_directory(h.nodes[-1])
            _start_node(binary, h.nodes[-1], h.children)
            restarted_healthy = _wait_health(h.ports[-1])
            live_leases_ok = _wait_live_node_leases(h.database, len(h.nodes), 15.0)
        convergence = _wait_for_convergence(h.database, 30.0)
        runtime_after = h.runtime_snapshot()
        elapsed = max(0.001, time.monotonic() - started)
        all_outcomes = [
            *hot_outcomes,
            *distinct_outcomes,
            *cap_outcomes,
            large_outcome,
        ]
        pool_delta = _capacity_pool_delta(runtime_before, runtime_after)
        hot_errors = sum(1 for outcome in hot_outcomes if not outcome.completed)
        distinct_errors = sum(
            1
            for outcome in distinct_outcomes
            if not outcome.completed and not outcome.refused
        )
        cap_errors = sum(
            1
            for outcome in cap_outcomes
            if not outcome.completed and not outcome.refused
        )
        context = _capacity_audit_context(
            h, scenario="node_kill" if h.is_multi else None
        )
        context.expired_node_lease_observed = expired_observed
        audits = _capacity_base_audits(h.database, context)
        audits["admission_fairness"] = _capacity_gate(
            hot_errors == 0
            and distinct_errors == 0
            and any(o.completed for o in hot_outcomes)
            and any(o.completed for o in distinct_outcomes),
            observed=len(hot_outcomes) + len(distinct_outcomes),
            category_ok="independent_principals_completed",
            category_fail="admission_fairness_violated",
            violations=hot_errors + distinct_errors,
        )
        audits["large_request"] = _capacity_gate(
            large_status == 200,
            observed=large_status,
            category_ok="large_request_completed",
            category_fail="large_request_refused",
            violations=0 if large_status == 200 else 1,
        )
        audits["capacity_cap"] = _capacity_gate(
            capacity_policy_set
            and cap_errors == 0
            and any(o.completed for o in cap_outcomes),
            observed=len(cap_outcomes),
            category_ok="capacity_cap_bounded",
            category_fail="capacity_cap_violated",
            violations=0 if capacity_policy_set else 1,
        )
        if h.is_multi:
            audits["node_lease_loss"] = _capacity_gate(
                expired_observed
                and survivor_completed >= 1
                and restarted_healthy
                and live_leases_ok,
                observed=survivor_completed,
                category_ok="node_lease_loss_fenced",
                category_fail="node_lease_loss_violated",
                violations=0,
            )
        else:
            audits["node_lease_loss"] = _capacity_not_run(
                "single_node_has_no_shared_lease"
            )
        audits["convergence"] = _capacity_gate(
            convergence.converged,
            observed=convergence.pending_requests,
            category_ok="reservations_and_requests_converged",
            category_fail="convergence_window_exceeded",
            violations=0 if convergence.converged else 1,
        )
        observations: dict[str, JsonValue] = {
            "hot_completed": sum(1 for o in hot_outcomes if o.completed),
            "hot_total": len(hot_outcomes),
            "hot_refused": sum(1 for o in hot_outcomes if o.refused),
            "distinct_completed": sum(1 for o in distinct_outcomes if o.completed),
            "distinct_refused": sum(1 for o in distinct_outcomes if o.refused),
            "distinct_total": len(distinct_outcomes),
            "hot_wall_ms": round(hot_wall * 1000.0, 3),
            "distinct_wall_ms": round(distinct_wall * 1000.0, 3),
            "large_request_status": large_status,
            "large_request_bytes": len(large_body),
            "large_request_ms": large_ms,
            "capacity_policy_set": capacity_policy_set,
            "capacity_completed": sum(1 for o in cap_outcomes if o.completed),
            "capacity_refused": sum(1 for o in cap_outcomes if o.refused),
            "capacity_errors": cap_errors,
            "expired_node_lease_observed": expired_observed,
            "survivor_completed": survivor_completed,
            "restarted_healthy": restarted_healthy,
            "live_node_leases_observed": live_leases_ok,
            "converged": convergence.converged,
            "converged_waited_seconds": convergence.waited_seconds,
        }
        metrics = _capacity_metrics_from_outcomes(
            all_outcomes,
            elapsed,
            pool_wait_ms=pool_delta,
        )
        workload: dict[str, JsonValue] = {
            "hot_requests": hot_total,
            "distinct_requests": distinct_total,
            "large_request_bytes": len(large_body),
            "capacity_cap_requests": len(cap_outcomes),
            "capacity_max_concurrent": 2,
        }
        return _capacity_outcome(
            audits=audits,
            observations=observations,
            workload=workload,
            metrics=metrics,
            window_seconds=round(elapsed, 3),
            pass_category="admission_coordination_exercised",
        )


def _capacity_scenario_settlement(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    topology_key: str,
    stabilization_seconds: float,
) -> _CapacityOutcome:
    del stabilization_seconds
    with _open_capacity_harness(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
        billing_delay_seconds=0.3,
        member_prepaid_dollars=5,
    ) as h:
        started = time.monotonic()
        runtime_before = h.runtime_snapshot()
        consent_reply = h.member_session.post_form(
            "/account/billing/consent", {"accepted": "on"}
        )
        auto_reply = h.member_session.post_form(
            "/account/billing/auto-topup",
            {
                "enabled": "on",
                "amount_dollars": "5",
                "threshold_dollars": "5",
            },
        )
        leader_index: int | None = None
        old_holder: str | None = None
        old_epoch: int | None = None
        if h.is_multi:
            leader_index = _find_leader_node(
                h.ports,
                h.admin_cookie,
                h.database,
                LEADER_TICK_TIMEOUT_SECONDS,
            )
            row = _leader_row(h.database)
            if leader_index is not None and row is not None:
                old_holder, old_epoch = row
        with ThreadPoolExecutor(max_workers=2) as pool:
            admin_future = pool.submit(
                _run_wave,
                h.ports,
                h.credentials.admin_token,
                stream=False,
                per_node_total=2,
                load_shape="fleet_distributed",
            )
            member_future = pool.submit(
                _parallel_requests,
                h.ports,
                h.credentials.member_token,
                stream=False,
                total=1,
            )
            admin_wave = admin_future.result()
            member_groups, _member_wall = member_future.result()
        admin_outcomes = [
            outcome for group in admin_wave.outcomes_by_node for outcome in group
        ]
        member_outcomes = [outcome for group in member_groups for outcome in group]
        settled_outcomes = [*admin_outcomes, *member_outcomes]
        failover_verified = False
        new_holder: str | None = None
        new_epoch: int | None = None
        takeover_waited: float | None = None
        restarted_healthy = not h.is_multi
        live_leases_ok = True
        if (
            h.is_multi
            and leader_index is not None
            and old_holder is not None
            and old_epoch is not None
        ):
            _kill_node(h.nodes[leader_index], h.children)
            takeover_started = time.monotonic()
            deadline = takeover_started + CAPACITY_FAILOVER_TIMEOUT_SECONDS
            while time.monotonic() < deadline:
                row = _leader_row(h.database)
                if row is not None and row[0] != old_holder and row[1] > old_epoch:
                    new_holder, new_epoch = row
                    break
                time.sleep(LEADER_POLL_SECONDS)
            takeover_waited = round(time.monotonic() - takeover_started, 3)
            failover_verified = (
                new_holder is not None
                and new_epoch is not None
                and new_epoch > old_epoch
            )
            _reset_node_runtime_directory(h.nodes[leader_index])
            _start_node(binary, h.nodes[leader_index], h.children)
            restarted_healthy = _wait_health(h.ports[leader_index])
            live_leases_ok = _wait_live_node_leases(h.database, len(h.nodes), 15.0)
        peak_pending = 0
        drain_started = time.monotonic()

        def delivery_drained() -> bool:
            nonlocal peak_pending
            settlement_states = _capacity_state_counts(
                h.database, "billing_settlement_delivery"
            )
            peak_pending = max(peak_pending, settlement_states.get("pending", 0))
            settlement_rows = _query_count(
                h.database, "SELECT COUNT(*) FROM billing_settlements"
            )
            if settlement_rows < 1:
                return False
            if settlement_states.get("delivered", 0) != settlement_rows:
                return False
            topup_states = _capacity_state_counts(h.database, "billing_topup_requests")
            topup_rows = _query_count(
                h.database, "SELECT COUNT(*) FROM billing_topup_requests"
            )
            return (
                topup_rows >= 1
                and topup_states.get("delivered", 0) == topup_rows
                and topup_states.get("failed", 0) == 0
                and topup_states.get("pending", 0) == 0
            )

        drain_ok = _capacity_wait_for(delivery_drained, 180.0)
        drain_waited = round(time.monotonic() - drain_started, 3)
        _wait_for_convergence(h.database, 30.0)
        runtime_after = h.runtime_snapshot()
        settlement_states = _capacity_state_counts(
            h.database, "billing_settlement_delivery"
        )
        settlement_rows = _query_count(
            h.database, "SELECT COUNT(*) FROM billing_settlements"
        )
        topup_states = _capacity_state_counts(h.database, "billing_topup_requests")
        topup_rows = _query_count(
            h.database, "SELECT COUNT(*) FROM billing_topup_requests"
        )
        context = _capacity_audit_context(
            h, scenario="leader_failover" if h.is_multi else None
        )
        context.old_fencing_epoch = old_epoch
        context.new_fencing_epoch = new_epoch
        context.failover_verified = failover_verified
        audits = _capacity_base_audits(h.database, context)
        audits["auto_topup_enrollment"] = _capacity_gate(
            consent_reply.status == 303 and auto_reply.status == 303,
            observed=2,
            category_ok="auto_topup_enrolled",
            category_fail="auto_topup_enrollment_refused",
            violations=sum(
                1
                for status in (consent_reply.status, auto_reply.status)
                if status != 303
            ),
        )
        audits["settlement_drain"] = _capacity_gate(
            drain_ok
            and settlement_rows >= 1
            and settlement_states.get("delivered", 0) == settlement_rows
            and settlement_states.get("failed", 0) == 0
            and settlement_states.get("pending", 0) == 0,
            observed=settlement_rows,
            category_ok="settlements_drained_to_delivered",
            category_fail="settlement_drain_incomplete",
            violations=0,
        )
        audits["topup_delivery"] = _capacity_gate(
            topup_rows >= 1
            and topup_states.get("delivered", 0) == topup_rows
            and topup_states.get("failed", 0) == 0
            and topup_states.get("pending", 0) == 0,
            observed=topup_rows,
            category_ok="topup_delivered_once",
            category_fail="topup_delivery_incomplete",
            violations=0,
        )
        if h.is_multi:
            audits["leader_failover_bound"] = _capacity_gate(
                failover_verified
                and takeover_waited is not None
                and takeover_waited <= CAPACITY_FAILOVER_TIMEOUT_SECONDS
                and restarted_healthy
                and live_leases_ok,
                observed=new_epoch,
                category_ok="leader_failover_within_bound",
                category_fail="leader_failover_exceeded",
                violations=0,
            )
        else:
            audits["leader_failover_bound"] = _capacity_not_run(
                "single_node_has_no_deployment_leader_rotation"
            )
        elapsed = max(0.001, time.monotonic() - started)
        pool_delta = _capacity_pool_delta(runtime_before, runtime_after)
        metrics = _capacity_metrics_from_outcomes(
            settled_outcomes,
            elapsed,
            pool_wait_ms=pool_delta,
            failover_seconds=takeover_waited if h.is_multi else None,
        )
        observations: dict[str, JsonValue] = {
            "consent_status": consent_reply.status,
            "auto_topup_status": auto_reply.status,
            "leader_tick_observed": leader_index is not None,
            "old_fencing_epoch": old_epoch,
            "new_fencing_epoch": new_epoch,
            "failover_verified": failover_verified,
            "takeover_waited_seconds": takeover_waited,
            "restarted_healthy": restarted_healthy,
            "live_node_leases_observed": live_leases_ok,
            "settlement_rows": settlement_rows,
            "settlement_state_counts": cast("JsonValue", settlement_states),
            "peak_pending_deliveries": peak_pending,
            "topup_rows": topup_rows,
            "topup_state_counts": cast("JsonValue", topup_states),
            "drain_ok": drain_ok,
            "drain_waited_seconds": drain_waited,
        }
        workload: dict[str, JsonValue] = {
            "billable_requests": len(settled_outcomes),
            "receiver_delay_ms": 300,
            "topup_threshold_dollars": 5,
        }
        return _capacity_outcome(
            audits=audits,
            observations=observations,
            workload=workload,
            metrics=metrics,
            window_seconds=round(elapsed, 3),
            pass_category="settlement_and_topup_drained",
        )


def _capacity_scenario_operator_reads(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    topology_key: str,
    stabilization_seconds: float,
) -> _CapacityOutcome:
    del stabilization_seconds
    with _open_capacity_harness(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
    ) as h:
        started = time.monotonic()
        runtime_before = h.runtime_snapshot()
        seeded = 0
        seed_failures = 0
        for index in range(16):
            name = f"qcap-op-{index:02d}"
            result = _run_cli(
                binary,
                h.nodes[0].config_path,
                h.nodes[0].environment,
                (
                    "users",
                    "add",
                    name,
                    "--password-stdin",
                    "--profile-id",
                    POLICY_PROFILE_ID,
                    "--actor",
                    ADMIN_USERNAME,
                ),
                stdin_text=f"{h.credentials.member_password}\n",
            )
            if result.returncode != 0:
                seed_failures += 1
                continue
            seeded += 1
            if index < 8:
                assigned = _run_cli(
                    binary,
                    h.nodes[0].config_path,
                    h.nodes[0].environment,
                    (
                        "users",
                        "plan",
                        "assign",
                        name,
                        "--plan-id",
                        PLAN_ID,
                        "--actor",
                        ADMIN_USERNAME,
                    ),
                )
                if assigned.returncode != 0:
                    seed_failures += 1
        snapshot_initial_row = _query_single(
            h.database,
            "SELECT pending_count, failed_count FROM billing_diagnostic_snapshot "
            "WHERE singleton = 1",
        )
        snapshot_initial_present = snapshot_initial_row is not None
        read_paths = ("/users", "/admin/plans", "/admin/billing", "/api/status")
        read_statuses: list[tuple[str, int | None]] = []
        read_latencies: list[float] = []
        billing_readings: list[dict[str, JsonValue]] = []
        wave_pool = ThreadPoolExecutor(max_workers=1)
        wave_future = wave_pool.submit(
            _run_wave,
            h.ports,
            h.credentials.admin_token,
            stream=False,
            per_node_total=2,
            load_shape="fleet_distributed",
        )
        try:
            for round_index in range(3):
                for path_index, path in enumerate(read_paths):
                    port = h.ports[(round_index + path_index) % len(h.ports)]
                    read_started = time.monotonic()
                    try:
                        reply = _http_request(
                            port,
                            "GET",
                            path,
                            headers={"Cookie": f"eggpool_session={h.admin_cookie}"},
                            timeout=15.0,
                        )
                        status: int | None = reply.status
                    except (OSError, http.client.HTTPException):
                        status = None
                        reply = None
                    latency_ms = round((time.monotonic() - read_started) * 1000.0, 3)
                    read_statuses.append((path, status))
                    read_latencies.append(latency_ms)
                    if (
                        path == "/api/status"
                        and reply is not None
                        and reply.status == 200
                    ):
                        try:
                            decoded = cast(
                                "object",
                                json.loads(reply.body.decode("utf-8")),
                            )
                        except (UnicodeDecodeError, ValueError):
                            decoded = None
                        payload = _mapping(decoded)
                        billing = (
                            _mapping(payload.get("billing"))
                            if payload is not None
                            else None
                        )
                        if billing is not None:
                            billing_readings.append(
                                {
                                    "configured": _scalar(billing.get("configured")),
                                    "pending": _scalar(billing.get("pending")),
                                    "failed": _scalar(billing.get("failed")),
                                }
                            )
            admin_wave = wave_future.result()
        finally:
            wave_pool.shutdown(wait=True)
        wave_outcomes = [
            outcome for group in admin_wave.outcomes_by_node for outcome in group
        ]
        snapshot_exists = _capacity_wait_for(
            lambda: (
                _query_count(
                    h.database,
                    "SELECT COUNT(*) FROM billing_diagnostic_snapshot",
                )
                > 0
            ),
            30.0,
        )
        summary_match = False
        snapshot_values: list[str] | None = None
        status_pending: JsonValue = None
        status_failed: JsonValue = None
        if snapshot_exists:
            for _attempt in range(5):
                snapshot_values = _query_single(
                    h.database,
                    "SELECT pending_count, failed_count "
                    "FROM billing_diagnostic_snapshot WHERE singleton = 1",
                )
                status_reply = h.admin_get("/api/status")
                if status_reply.status == 200:
                    try:
                        decoded_status = cast(
                            "object",
                            json.loads(status_reply.body.decode("utf-8")),
                        )
                    except (UnicodeDecodeError, ValueError):
                        decoded_status = None
                    status_mapping = _mapping(decoded_status)
                    billing_mapping = (
                        _mapping(status_mapping.get("billing"))
                        if status_mapping is not None
                        else None
                    )
                    if billing_mapping is not None:
                        status_pending = _scalar(billing_mapping.get("pending"))
                        status_failed = _scalar(billing_mapping.get("failed"))
                if snapshot_values is not None and len(snapshot_values) >= 2:
                    try:
                        expected_pending = int(snapshot_values[0])
                        expected_failed = int(snapshot_values[1])
                    except ValueError:
                        break
                    if (
                        status_pending == expected_pending
                        and status_failed == expected_failed
                    ):
                        summary_match = True
                        break
                time.sleep(0.25)
        initial_unknown_ok = True
        initial_unknown_observed = False
        if billing_readings:
            first_billing = billing_readings[0]
            if not snapshot_initial_present:
                initial_unknown_observed = True
                initial_unknown_ok = (
                    first_billing.get("pending") is None
                    and first_billing.get("failed") is None
                )
            else:
                initial_unknown_ok = (
                    type(first_billing.get("pending")) is int
                    and type(first_billing.get("failed")) is int
                )
        else:
            initial_unknown_ok = False
        bad_reads = sum(1 for _p, status in read_statuses if status != 200)
        billing_configured = all(
            isinstance(reading.get("configured"), bool) for reading in billing_readings
        )
        _wait_for_convergence(h.database, 30.0)
        runtime_after = h.runtime_snapshot()
        context = _capacity_audit_context(h)
        audits = _capacity_base_audits(h.database, context)
        audits["operator_pages"] = _capacity_gate(
            bad_reads == 0 and billing_configured and bool(billing_readings),
            observed=len(read_statuses),
            category_ok="operator_pages_bounded",
            category_fail="operator_page_failed",
            violations=bad_reads + (0 if billing_configured else 1),
        )
        audits["summary_unknown_not_zero"] = _capacity_gate(
            initial_unknown_ok,
            observed=len(billing_readings),
            category_ok=(
                "summary_unknown_observed_not_zero"
                if initial_unknown_observed
                else "summary_complete_values_integer"
            ),
            category_fail="summary_fabricated_zero",
            violations=0 if initial_unknown_ok else 1,
        )
        audits["summary_freshness"] = _capacity_gate(
            snapshot_exists and summary_match,
            observed=len(snapshot_values) if snapshot_values is not None else None,
            category_ok="summary_matches_complete_snapshot",
            category_fail="summary_snapshot_mismatch",
            violations=0 if snapshot_exists and summary_match else 1,
        )
        elapsed = max(0.001, time.monotonic() - started)
        pool_delta = _capacity_pool_delta(runtime_before, runtime_after)
        read_outcomes = [
            _capacity_outcome_from_status(status, 0.0)
            for _path, status in read_statuses
        ]
        all_outcomes = [*read_outcomes, *wave_outcomes]
        metrics = _capacity_metrics_from_outcomes(
            all_outcomes,
            elapsed,
            pool_wait_ms=pool_delta,
        )
        metrics["query_count"] = None
        observations: dict[str, JsonValue] = {
            "seeded_members": seeded,
            "seed_failures": seed_failures,
            "read_count": len(read_statuses),
            "bad_reads": bad_reads,
            "initial_snapshot_present": snapshot_initial_present,
            "initial_unknown_observed": initial_unknown_observed,
            "snapshot_exists_after_wait": snapshot_exists,
            "summary_values_matched": summary_match,
            "status_pending_matches_snapshot": status_pending
            == (
                int(snapshot_values[0])
                if snapshot_values and snapshot_values[0].isdigit()
                else None
            ),
            "status_failed_matches_snapshot": status_failed
            == (
                int(snapshot_values[1])
                if snapshot_values
                and len(snapshot_values) > 1
                and snapshot_values[1].isdigit()
                else None
            ),
            "billing_readings": cast("JsonValue", billing_readings[:4]),
        }
        workload: dict[str, JsonValue] = {
            "admin_paths": 4,
            "read_rounds": 3,
            "seeded_members": seeded,
            "concurrent_inference_requests": 4,
        }
        return _capacity_outcome(
            audits=audits,
            observations=observations,
            workload=workload,
            metrics=metrics,
            window_seconds=round(elapsed, 3),
            pass_category="operator_and_billing_reads_bounded",
            unmeasured_surfaces=(
                "operator_billing_reads.query_count",
                "operator_billing_reads.stale_summary_window",
            ),
        )


def _capacity_scenario_public_surface(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    topology_key: str,
    stabilization_seconds: float,
) -> _CapacityOutcome:
    del stabilization_seconds
    with _open_capacity_harness(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
    ) as h:
        started = time.monotonic()
        runtime_before = h.runtime_snapshot()
        offering_statuses: list[int] = []
        for model_id in (MODEL_NAME, "qscale-mini"):
            try:
                reply = h.admin_session.post_form(
                    "/admin/site/offering",
                    {"action": "add", "model_id": model_id},
                )
                offering_statuses.append(reply.status)
            except BrowserFlowError:
                offering_statuses.append(0)
        try:
            stats_state_status = h.admin_session.post_form(
                "/admin/site/state", {"stats_enabled": "1"}
            ).status
        except BrowserFlowError:
            stats_state_status = 0
        try:
            warmup_reply = _http_request(
                h.ports[0],
                "POST",
                "/v1/responses",
                headers={
                    "Authorization": f"Bearer {h.credentials.admin_token}",
                    "Content-Type": "application/json",
                    "Accept": "application/json",
                },
                body=REQUEST_BODY_FINITE,
                timeout=15.0,
            )
            warmup_status: int | None = warmup_reply.status
        except (OSError, http.client.HTTPException):
            warmup_status = None
        public_paths: tuple[tuple[str, str], ...] = (
            ("site_home", "/site"),
            ("models_directory", "/site/models"),
            ("stats", "/site/stats?period=1h"),
            ("pricing", "/site/pricing"),
            ("model_page", f"/site/models/{MODEL_NAME}"),
            (
                "compare",
                f"/site/models/compare?model_a={MODEL_NAME}&model_b=qscale-mini",
            ),
            ("docs", "/site/docs"),
            ("robots", "/site/robots.txt"),
            ("sitemap", "/site/sitemap.xml"),
        )
        wave_pool = ThreadPoolExecutor(max_workers=1)
        wave_future = wave_pool.submit(
            _run_wave,
            h.ports,
            h.credentials.admin_token,
            stream=False,
            per_node_total=2,
            load_shape="fleet_distributed",
        )
        try:
            path_statuses: dict[str, list[int | None]] = {
                name: [] for name, _path in public_paths
            }
            path_bodies: dict[str, bytes] = {}
            path_headers: dict[str, dict[str, str]] = {}
            public_outcomes: list[RequestOutcome] = []
            for round_index in range(3):
                for path_index, (name, path) in enumerate(public_paths):
                    port = h.ports[(round_index + path_index) % len(h.ports)]
                    status, body, headers, elapsed_ms = _capacity_public_get(port, path)
                    path_statuses[name].append(status)
                    if name not in path_bodies and status == 200:
                        path_bodies[name] = body
                        path_headers[name] = headers
                    public_outcomes.append(
                        _capacity_outcome_from_status(status, elapsed_ms)
                    )
            admin_wave = wave_future.result()
        finally:
            wave_pool.shutdown(wait=True)
        wave_outcomes = [
            outcome for group in admin_wave.outcomes_by_node for outcome in group
        ]
        html_responses = 0
        csp_ok = 0
        script_free = 0
        for name, body in path_bodies.items():
            lowered = body.lower()
            if b"<html" in lowered or b"<!doctype" in lowered:
                html_responses += 1
                headers = path_headers.get(name, {})
                csp = headers.get("content-security-policy", "").lower()
                if "default-src 'none'" in csp:
                    csp_ok += 1
                if b"<script" not in lowered:
                    script_free += 1
        models_body = path_bodies.get("models_directory", b"")
        model_body = path_bodies.get("model_page", b"")
        compare_body = path_bodies.get("compare", b"")
        sitemap_body = path_bodies.get("sitemap", b"")
        stats_body = path_bodies.get("stats", b"")
        models_contains_both = (
            MODEL_NAME.encode() in models_body and b"qscale-mini" in models_body
        )
        model_contains_id = MODEL_NAME.encode() in model_body
        compare_contains_both = (
            MODEL_NAME.encode() in compare_body and b"qscale-mini" in compare_body
        )
        sitemap_contains_model = MODEL_NAME.encode() in sitemap_body
        stats_has_table = b"<table" in stats_body.lower()
        paths_ok = sum(
            1
            for name, _path in public_paths
            if path_statuses[name]
            and all(status == 200 for status in path_statuses[name])
        )
        public_errors = sum(
            1
            for status in [item for values in path_statuses.values() for item in values]
            if status != 200
        )
        _wait_for_convergence(h.database, 30.0)
        runtime_after = h.runtime_snapshot()
        context = _capacity_audit_context(h)
        audits = _capacity_base_audits(h.database, context)
        audits["offering_configuration"] = _capacity_gate(
            len(offering_statuses) == 2
            and all(status == 303 for status in offering_statuses)
            and stats_state_status == 303,
            observed=len(offering_statuses) + 1,
            category_ok="public_offering_published",
            category_fail="public_offering_refused",
            violations=sum(1 for status in offering_statuses if status != 303)
            + (0 if stats_state_status == 303 else 1),
        )
        audits["stats_activity"] = _capacity_gate(
            warmup_status == 200,
            observed=warmup_status,
            category_ok="public_stats_warmup_completed",
            category_fail="public_stats_warmup_failed",
            violations=0 if warmup_status == 200 else 1,
        )
        audits["public_surfaces"] = _capacity_gate(
            paths_ok == len(public_paths),
            observed=len(public_paths),
            category_ok="public_surfaces_served",
            category_fail="public_surface_refused",
            violations=len(public_paths) - paths_ok,
        )
        audits["public_content_security"] = _capacity_gate(
            html_responses > 0
            and csp_ok == html_responses
            and script_free == html_responses,
            observed=html_responses,
            category_ok="public_csp_and_script_free",
            category_fail="public_csp_or_script_violated",
            violations=(html_responses - csp_ok) + (html_responses - script_free),
        )
        audits["public_directory_content"] = _capacity_gate(
            models_contains_both
            and model_contains_id
            and compare_contains_both
            and sitemap_contains_model
            and stats_has_table,
            observed=5,
            category_ok="public_directory_content_rendered",
            category_fail="public_directory_content_missing",
            violations=0,
        )
        elapsed = max(0.001, time.monotonic() - started)
        pool_delta = _capacity_pool_delta(runtime_before, runtime_after)
        all_outcomes = [*public_outcomes, *wave_outcomes]
        metrics = _capacity_metrics_from_outcomes(
            all_outcomes, elapsed, pool_wait_ms=pool_delta
        )
        observations: dict[str, JsonValue] = {
            "offering_statuses": cast("JsonValue", offering_statuses),
            "stats_state_status": stats_state_status,
            "warmup_status": warmup_status,
            "paths_total": len(public_paths),
            "paths_fully_ok": paths_ok,
            "public_errors": public_errors,
            "html_responses": html_responses,
            "csp_ok": csp_ok,
            "script_free": script_free,
            "models_directory_contains_both": models_contains_both,
            "model_page_contains_id": model_contains_id,
            "compare_contains_both": compare_contains_both,
            "sitemap_contains_model": sitemap_contains_model,
            "stats_has_table": stats_has_table,
        }
        for name, _path in public_paths:
            statuses = path_statuses[name]
            observations[f"{name}_status"] = statuses[0] if statuses else None
        workload: dict[str, JsonValue] = {
            "public_paths": len(public_paths),
            "read_rounds": 3,
            "concurrent_inference_requests": 4,
        }
        return _capacity_outcome(
            audits=audits,
            observations=observations,
            workload=workload,
            metrics=metrics,
            window_seconds=round(elapsed, 3),
            pass_category="public_surfaces_bounded",
        )


def _capacity_scenario_auth(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    topology_key: str,
    stabilization_seconds: float,
) -> _CapacityOutcome:
    del stabilization_seconds
    with _open_capacity_harness(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
    ) as h:
        started = time.monotonic()
        runtime_before = h.runtime_snapshot()
        wrong_password = "Wrong-Qscale-Pass-2026!"
        known_status, known_ms, known_session = _capacity_login_attempt(
            h.ports[0], MEMBER_USERNAME, wrong_password
        )
        unknown_status, unknown_ms, unknown_session = _capacity_login_attempt(
            h.ports[0], "qcap-unknown-login", wrong_password
        )
        burst_username = "qcap-login-burst"
        burst_statuses: list[int | None] = []
        for _attempt in range(14):
            status, _elapsed, _issued = _capacity_login_attempt(
                h.ports[0], burst_username, wrong_password
            )
            burst_statuses.append(status)
            if status == 429:
                break
        attempts_to_refusal = (
            burst_statuses.index(429) + 1 if 429 in burst_statuses else None
        )
        hash_usernames = [f"qcap-hash-{index:02d}" for index in range(12)]
        hash_statuses: list[int | None] = []
        health_statuses: list[int | None] = []
        health_latencies: list[float] = []
        with ThreadPoolExecutor(max_workers=12) as pool:
            hash_futures = [
                pool.submit(_capacity_login_attempt, h.ports[0], name, wrong_password)
                for name in hash_usernames
            ]
            deadline = time.monotonic() + 10.0
            while time.monotonic() < deadline:
                probe_started = time.monotonic()
                try:
                    health_reply = _http_request(
                        h.ports[0], "GET", "/v1/healthz", timeout=5.0
                    )
                    health_statuses.append(health_reply.status)
                except (OSError, http.client.HTTPException):
                    health_statuses.append(None)
                health_latencies.append(
                    round((time.monotonic() - probe_started) * 1000.0, 3)
                )
                if all(future.done() for future in hash_futures):
                    break
                if len(health_statuses) >= 64:
                    break
            for future in hash_futures:
                status, _elapsed, _issued = future.result()
                hash_statuses.append(status)
        health_all_ok = bool(health_statuses) and all(
            status == 200 for status in health_statuses
        )
        health_max_ms = max(health_latencies) if health_latencies else None
        registration_statuses: list[int | None] = []
        csrf_pair = _capacity_public_csrf(h.ports[0], "/site/register")
        if csrf_pair is not None:
            cookie, token = csrf_pair
            for index in range(7):
                username = f"qcap-reg-{index:02d}"
                reply = _capacity_public_post(
                    h.ports[0],
                    "/site/register",
                    {
                        "username": username,
                        "email": f"{username}@example.test",
                        "password": "Qscale-Reg-Pass-2026!",
                        "csrf": token,
                    },
                    csrf_cookie=cookie,
                )
                status = reply.status if reply is not None else None
                registration_statuses.append(status)
                if status == 429:
                    break
        registration_429 = 429 in registration_statuses
        registration_admitted = sum(
            1 for status in registration_statuses if status in (200, 303)
        )
        registration_bad = sum(
            1 for status in registration_statuses if status is None or status >= 500
        )
        try:
            invite_reply = _http_request(
                h.ports[0], "GET", "/site/invite", timeout=10.0
            )
            invite_status: int | None = invite_reply.status
        except (OSError, http.client.HTTPException):
            invite_status = None
        throttle_before = (
            _query_count(h.database, "SELECT COUNT(*) FROM coordination_throttles")
            if h.is_multi
            else 0
        )
        invalid_personal_token = "epk1_0123456789abcdef_qcapinvalid"
        personal_statuses: list[int | None] = []
        for _attempt in range(31):
            try:
                personal_reply = _http_request(
                    h.ports[0],
                    "POST",
                    "/v1/responses",
                    headers={
                        "Authorization": f"Bearer {invalid_personal_token}",
                        "Content-Type": "application/json",
                        "Accept": "application/json",
                    },
                    body=REQUEST_BODY_FINITE,
                    timeout=10.0,
                )
                personal_statuses.append(personal_reply.status)
            except (OSError, http.client.HTTPException):
                personal_statuses.append(None)
        throttle_after = (
            _query_count(h.database, "SELECT COUNT(*) FROM coordination_throttles")
            if h.is_multi
            else 0
        )
        personal_bad = sum(
            1 for status in personal_statuses if status not in (401, 403)
        )
        _wait_for_convergence(h.database, 30.0)
        runtime_after = h.runtime_snapshot()
        context = _capacity_audit_context(h)
        audits = _capacity_base_audits(h.database, context)
        audits["login_enumeration_resistance"] = _capacity_gate(
            known_status is not None
            and known_status == unknown_status
            and known_status not in (200, 303)
            and not known_session
            and not unknown_session,
            observed=2,
            category_ok="login_enumeration_resisted",
            category_fail="login_enumeration_violated",
            violations=0,
        )
        burst_before_refusal = (
            burst_statuses[: attempts_to_refusal - 1]
            if attempts_to_refusal is not None
            else burst_statuses
        )
        audits["login_throttle"] = _capacity_gate(
            attempts_to_refusal is not None
            and all(
                status is not None and 400 <= status < 500
                for status in burst_before_refusal
            ),
            observed=len(burst_statuses),
            category_ok="login_throttle_refused_burst",
            category_fail="login_throttle_not_observed",
            violations=0 if attempts_to_refusal is not None else 1,
        )
        audits["hash_worker_responsiveness"] = _capacity_gate(
            health_all_ok
            and health_max_ms is not None
            and health_max_ms <= 5000.0
            and all(
                status is not None and 400 <= status < 500 for status in hash_statuses
            ),
            observed=len(health_statuses),
            category_ok="hash_workers_contained",
            category_fail="hash_workers_unresponsive",
            violations=0,
        )
        audits["registration_throttle"] = _capacity_gate(
            csrf_pair is not None and registration_429 and registration_bad == 0,
            observed=len(registration_statuses),
            category_ok="registration_throttle_refused_burst",
            category_fail="registration_throttle_not_observed",
            violations=registration_bad + (0 if registration_429 else 1),
        )
        audits["personal_token_throttle"] = _capacity_gate(
            len(personal_statuses) == 31
            and personal_bad == 0
            and (not h.is_multi or throttle_after > throttle_before),
            observed=len(personal_statuses),
            category_ok="personal_token_attempts_bounded",
            category_fail="personal_token_throttle_unobserved",
            violations=personal_bad,
        )
        if invite_status == 404:
            audits["invitation_surface"] = _capacity_not_run(
                "invitations_disabled_in_fixture"
            )
            unmeasured = ("auth_throttle_hash.invitation_throttle",)
        else:
            audits["invitation_surface"] = _capacity_gate(
                invite_status is not None and invite_status < 500,
                observed=invite_status,
                category_ok="invitation_surface_bounded",
                category_fail="invitation_surface_failed",
                violations=0
                if invite_status is not None and invite_status < 500
                else 1,
            )
            unmeasured = ()
        elapsed = max(0.001, time.monotonic() - started)
        pool_delta = _capacity_pool_delta(runtime_before, runtime_after)
        login_latencies = [
            known_ms,
            unknown_ms,
            *(latency for latency in health_latencies),
        ]
        completed_requests = (
            sum(1 for status in health_statuses if status == 200)
            + registration_admitted
        )
        error_count = registration_bad + sum(
            1
            for status in [
                known_status,
                unknown_status,
                *burst_statuses,
                *hash_statuses,
                *personal_statuses,
            ]
            if status is None or status >= 500
        )
        refusal_count = sum(
            1 for status in [*burst_statuses, *registration_statuses] if status == 429
        )
        metrics: dict[str, JsonValue] = {
            "completed_requests": completed_requests,
            "requests_per_second": round(completed_requests / elapsed, 3),
            "p50_latency_ms": _percentile(login_latencies, 50.0),
            "p95_latency_ms": _percentile(login_latencies, 95.0),
            "p99_latency_ms": _percentile(login_latencies, 99.0),
            "ttft_p95_ms": None,
            "error_count": error_count,
            "refusal_count": refusal_count,
            "cancelled_count": 0,
            "database_pool_wait_ms": pool_delta,
            "database_lock_wait_ms": None,
            "failover_seconds": None,
            "query_count": None,
            "stabilization_seconds": None,
        }
        observations: dict[str, JsonValue] = {
            "known_login_status": known_status,
            "unknown_login_status": unknown_status,
            "known_login_ms": known_ms,
            "unknown_login_ms": unknown_ms,
            "known_login_session_issued": known_session,
            "unknown_login_session_issued": unknown_session,
            "login_burst_statuses": cast("JsonValue", burst_statuses),
            "login_refusal_attempt": attempts_to_refusal,
            "hash_burst_statuses": cast("JsonValue", hash_statuses),
            "health_probe_count": len(health_statuses),
            "health_all_ok": health_all_ok,
            "health_max_latency_ms": health_max_ms,
            "registration_attempt_count": len(registration_statuses),
            "registration_statuses": cast("JsonValue", registration_statuses),
            "registration_admitted": registration_admitted,
            "registration_429_observed": registration_429,
            "invite_status": invite_status,
            "personal_token_attempt_count": len(personal_statuses),
            "personal_token_refused_count": sum(
                1 for status in personal_statuses if status in (401, 403)
            ),
            "personal_token_bad_count": personal_bad,
            "personal_token_throttle_rows_delta": throttle_after - throttle_before,
        }
        workload: dict[str, JsonValue] = {
            "login_burst_attempts": len(burst_statuses),
            "hash_burst_attempts": len(hash_usernames),
            "registration_attempts": len(registration_statuses),
            "personal_token_attempts": len(personal_statuses),
        }
        return _capacity_outcome(
            audits=audits,
            observations=observations,
            workload=workload,
            metrics=metrics,
            window_seconds=round(elapsed, 3),
            pass_category="authentication_contained",
            unmeasured_surfaces=unmeasured,
        )


def _capacity_scenario_financial(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint | None,
    topology_key: str,
    stabilization_seconds: float,
) -> _CapacityOutcome:
    del stabilization_seconds
    with _open_capacity_harness(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
    ) as h:
        started = time.monotonic()
        runtime_before = h.runtime_snapshot()
        member_id = _user_id(h.database, MEMBER_USERNAME)
        _capacity_seed_plan_grant(h.database, PLAN_ID, 20_000_000)
        grant_reply = h.admin_session.post_form(
            "/admin/billing/grant",
            {
                "account_id": member_id,
                "plan_id": PLAN_ID,
                "period_start": "2020-01-01 00:00:00",
                "period_end": "2020-01-02 00:00:00",
            },
        )
        plan_grant_ok = grant_reply.status == 303

        def payment_work() -> dict[str, JsonValue]:
            payload: dict[str, object] = {
                "reference": "qcap-grant-ref-1",
                "account_id": member_id,
                "amount_microdollars": 5_000_000,
                "purpose": "topup",
            }
            with ThreadPoolExecutor(max_workers=2) as grants:
                first_future = grants.submit(
                    _capacity_credit_grant,
                    h.ports[0],
                    CAPACITY_PAYMENTS_GRANT_TOKEN_VALUE,
                    payload,
                )
                second_future = grants.submit(
                    _capacity_credit_grant,
                    h.ports[0],
                    CAPACITY_PAYMENTS_GRANT_TOKEN_VALUE,
                    payload,
                )
                first_status, first_payload = first_future.result()
                second_status, second_payload = second_future.result()
            credit_statuses = [first_status, second_status]
            credit_outcomes: list[str] = []
            for parsed in (first_payload, second_payload):
                if parsed is not None:
                    value = parsed.get("status")
                    credit_outcomes.append(
                        value if isinstance(value, str) else "unknown"
                    )
                else:
                    credit_outcomes.append("unknown")
            conflict_payload: dict[str, object] = {
                "reference": "qcap-grant-ref-1",
                "account_id": member_id,
                "amount_microdollars": 6_000_000,
                "purpose": "topup",
            }
            conflict_status, _conflict_result = _capacity_credit_grant(
                h.ports[0],
                CAPACITY_PAYMENTS_GRANT_TOKEN_VALUE,
                conflict_payload,
            )
            positive_adjustment = h.admin_session.post_form(
                "/admin/billing/adjustment",
                {
                    "account_id": member_id,
                    "bucket": "prepaid",
                    "amount_dollars": "10",
                    "reason": "qualification credit adjustment",
                },
            )
            return {
                "credit_statuses": cast("JsonValue", credit_statuses),
                "credit_outcomes": cast("JsonValue", credit_outcomes),
                "credit_conflict_status": conflict_status,
                "adjustment_positive_status": positive_adjustment.status,
            }

        with ThreadPoolExecutor(max_workers=3) as pool:
            admin_future = pool.submit(
                _parallel_requests,
                h.ports,
                h.credentials.admin_token,
                stream=False,
                total=4,
            )
            member_future = pool.submit(
                _parallel_requests,
                h.ports,
                h.credentials.member_token,
                stream=False,
                total=2,
            )
            payment_future = pool.submit(payment_work)
            admin_groups, admin_wall = admin_future.result()
            member_groups, member_wall = member_future.result()
            payment_result = payment_future.result()
        admin_outcomes = [outcome for group in admin_groups for outcome in group]
        member_outcomes = [outcome for group in member_groups for outcome in group]
        wave_outcomes = [*admin_outcomes, *member_outcomes]
        expiry_started = time.monotonic()
        expiry_ok = False
        if plan_grant_ok:
            expiry_ok = _capacity_wait_for(
                lambda: (
                    _query_count(
                        h.database,
                        "SELECT COUNT(*) FROM billing_plan_periods "
                        "WHERE state = 'open'",
                    )
                    == 0
                    and _query_count(
                        h.database,
                        "SELECT COUNT(*) FROM billing_plan_periods",
                    )
                    >= 1
                ),
                40.0,
            )
        expiry_waited = round(time.monotonic() - expiry_started, 3)
        _capacity_wait_for(
            lambda: (
                _audit_pending_requests(h.database).get("status") == "pass"
                and _audit_active_reservations(h.database).get("status") == "pass"
                and _audit_settlements(h.database).get("status") == "pass"
                and _audit_ledger_postings(h.database).get("status") == "pass"
                and _audit_balance_cache(h.database).get("status") == "pass"
            ),
            60.0,
        )
        runtime_after = h.runtime_snapshot()
        plan_state_counts = _capacity_state_counts(h.database, "billing_plan_periods")
        plan_period_rows = _query_count(
            h.database, "SELECT COUNT(*) FROM billing_plan_periods"
        )
        credit_outcomes_value = payment_result.get("credit_outcomes")
        credit_outcome_list: list[str] = []
        if isinstance(credit_outcomes_value, list):
            for item in cast("list[object]", credit_outcomes_value):
                if isinstance(item, str):
                    credit_outcome_list.append(item)
        applied_count = credit_outcome_list.count("applied")
        replayed_count = credit_outcome_list.count("replayed")
        credit_statuses_value = payment_result.get("credit_statuses")
        credit_status_list: list[JsonValue] = []
        if isinstance(credit_statuses_value, list):
            for item in cast("list[object]", credit_statuses_value):
                credit_status_list.append(_scalar(item))
        credit_ok = (
            credit_status_list == [200, 200]
            and applied_count == 1
            and replayed_count == 1
            and payment_result.get("credit_conflict_status") == 409
        )
        adjustments_ok = payment_result.get("adjustment_positive_status") == 303
        wave_errors = sum(1 for outcome in wave_outcomes if not outcome.completed)
        context = _capacity_audit_context(h)
        audits = _capacity_base_audits(h.database, context)
        audits["payment_replay"] = _capacity_gate(
            credit_ok,
            observed=len(credit_outcome_list),
            category_ok="payment_applied_replayed_and_conflicted",
            category_fail="payment_replay_invariant_violated",
            violations=0 if credit_ok else 1,
        )
        audits["plan_period_expiry"] = _capacity_gate(
            plan_grant_ok and expiry_ok,
            observed=plan_period_rows,
            category_ok="plan_period_granted_and_expired",
            category_fail="plan_period_expiry_incomplete",
            violations=0 if plan_grant_ok and expiry_ok else 1,
        )
        audits["admin_adjustments"] = _capacity_gate(
            adjustments_ok,
            observed=1,
            category_ok="adjustments_posted",
            category_fail="adjustment_refused",
            violations=0 if adjustments_ok else 1,
        )
        audits["financial_wave"] = _capacity_gate(
            wave_errors == 0 and bool(wave_outcomes),
            observed=len(wave_outcomes),
            category_ok="financial_load_completed",
            category_fail="financial_load_failed",
            violations=wave_errors,
        )
        elapsed = max(0.001, time.monotonic() - started)
        pool_delta = _capacity_pool_delta(runtime_before, runtime_after)
        metrics = _capacity_metrics_from_outcomes(
            wave_outcomes, elapsed, pool_wait_ms=pool_delta
        )
        observations: dict[str, JsonValue] = {
            "plan_grant_status": grant_reply.status,
            "plan_period_rows": plan_period_rows,
            "plan_period_state_counts": cast("JsonValue", plan_state_counts),
            "plan_expiry_observed": expiry_ok,
            "plan_expiry_waited_seconds": expiry_waited,
            "credit_statuses": cast("JsonValue", credit_status_list),
            "credit_outcomes": cast("JsonValue", credit_outcome_list),
            "credit_applied_count": applied_count,
            "credit_replayed_count": replayed_count,
            "credit_conflict_status": payment_result.get("credit_conflict_status"),
            "adjustment_positive_status": payment_result.get(
                "adjustment_positive_status"
            ),
            "wave_completed": sum(1 for o in wave_outcomes if o.completed),
            "wave_error_count": wave_errors,
            "admin_wall_ms": round(admin_wall * 1000.0, 3),
            "member_wall_ms": round(member_wall * 1000.0, 3),
        }
        workload: dict[str, JsonValue] = {
            "admin_wave_requests": len(admin_outcomes),
            "member_wave_requests": len(member_outcomes),
            "credit_replay_requests": 2,
            "plan_grant_periods": 1,
        }
        return _capacity_outcome(
            audits=audits,
            observations=observations,
            workload=workload,
            metrics=metrics,
            window_seconds=round(elapsed, 3),
            pass_category="financial_write_path_held",
        )


CAPACITY_SCENARIO_RUNNERS: dict[
    str,
    Callable[..., _CapacityOutcome],
] = {
    "admission_coordination": _capacity_scenario_admission,
    "settlement_topup_drain": _capacity_scenario_settlement,
    "operator_billing_reads": _capacity_scenario_operator_reads,
    "public_surface_load": _capacity_scenario_public_surface,
    "auth_throttle_hash": _capacity_scenario_auth,
    "financial_concurrency": _capacity_scenario_financial,
}


def _run_capacity_scenarios(
    *,
    binary: Path,
    topology_key: str,
    endpoint: _PostgresEndpoint | None,
    representative_environment: bool,
    stabilization_seconds: float,
) -> list[dict[str, JsonValue]]:
    entries: list[dict[str, JsonValue]] = []
    for spec in CAPACITY_SCENARIO_SPECS:
        runner = CAPACITY_SCENARIO_RUNNERS[spec.scenario_id]
        try:
            outcome = runner(
                binary=binary,
                endpoint=endpoint,
                topology_key=topology_key,
                stabilization_seconds=stabilization_seconds,
            )
        except ProvisioningError as error:
            category = error.category[:128]
            blocked = category in BLOCKED_PROVISIONING_CATEGORIES
            outcome = _CapacityOutcome(
                status="blocked" if blocked else "fail",
                status_category=category,
                audits={
                    "scenario_execution": _audit_result(
                        status="not_run",
                        observed=None,
                        violations=None,
                        category=category,
                    )
                },
                observations={"scenario_exception_category": category},
                workload={},
                window_seconds=None,
                metrics={},
            )
        except BrowserFlowError:
            category = "browser_flow_failed"
            outcome = _CapacityOutcome(
                status="fail",
                status_category=category,
                audits={
                    "scenario_execution": _audit_result(
                        status="not_run",
                        observed=None,
                        violations=None,
                        category=category,
                    )
                },
                observations={"scenario_exception_category": category},
                workload={},
                window_seconds=None,
                metrics={},
            )
        except RunnerTimeoutError:
            category = "scenario_timeout"
            outcome = _CapacityOutcome(
                status="fail",
                status_category=category,
                audits={
                    "scenario_execution": _audit_result(
                        status="not_run",
                        observed=None,
                        violations=None,
                        category=category,
                    )
                },
                observations={"scenario_exception_category": category},
                workload={},
                window_seconds=None,
                metrics={},
            )
        entry, _unmeasured = _capacity_scenario_entry(
            spec,
            topology=topology_key,
            status=outcome.status,
            status_category=outcome.status_category,
            audits=outcome.audits,
            observations=outcome.observations,
            workload=outcome.workload,
            window_seconds=outcome.window_seconds,
            metrics=outcome.metrics,
            representative_environment=representative_environment,
            unmeasured_surfaces=outcome.unmeasured_surfaces,
        )
        entries.append(entry)
    return entries


def _capacity_execute_matrix(
    *,
    binary: Path,
    endpoint: _PostgresEndpoint,
    stabilization_seconds: float,
) -> list[dict[str, JsonValue]]:
    fixtures = {
        topology.key: inspect_fixture(FIXTURE_ROOT / topology.fixture_name, topology)
        for topology in TOPOLOGIES
    }
    cells = generate_matrix(
        fixtures,
        run_id=uuid.uuid4().hex,
        disposition="not_run",
        status_category="capacity_matrix_pending",
        stabilization_seconds=stabilization_seconds,
    )
    _validate_matrix_cells(cells)
    stop_matrix = False
    for index, cell in enumerate(cells):
        if stop_matrix:
            cell["disposition"] = "not_run"
            cell["status_category"] = "stopped_after_earlier_cell_failure"
            continue
        topology = TOPOLOGY_BY_KEY[cast("str", cell.get("topology"))]
        cell_endpoint = endpoint if topology.backend == "postgres" else None
        executed, should_stop = _execute_cell(
            cell,
            topology,
            fixtures[topology.key],
            binary=binary,
            endpoint=cell_endpoint,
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
    _validate_matrix_cells(cells)
    return cells


def _run_capacity_audit(
    *, binary: Path, stabilization_seconds: float, output: Path
) -> int:
    fixtures = {
        topology.key: inspect_fixture(FIXTURE_ROOT / topology.fixture_name, topology)
        for topology in TOPOLOGIES
    }
    database_url = os.environ.get(FUNCTIONAL_DATABASE_URL_ENV)
    if database_url is not None and not database_url.strip():
        database_url = None
    database_present = database_url is not None
    preflight = _postgres_preflight(
        database_url if database_present else "",
        pool_single=fixtures["postgres_single"].pool_max_connections,
        pool_multi=fixtures["postgres_multi"].pool_max_connections,
    )
    postgres_block = _postgres_report_block(preflight)
    host = _host_facts()
    repository = _repository_facts()
    binary_facts = _binary_facts(binary)
    inputs: dict[str, JsonValue] = {
        "database_environment": {
            "name": FUNCTIONAL_DATABASE_URL_ENV,
            "present": database_present,
        }
    }
    classification = _capacity_classification(
        host=host,
        postgresql=postgres_block,
        inputs=inputs,
        repository=repository,
        binary=binary_facts,
    )
    representative_environment = (
        classification.get("representative_environment") is True
    )
    endpoint: _PostgresEndpoint | None = None
    matrix_cells: list[dict[str, JsonValue]] | None = None
    if representative_environment:
        topology_key = "postgres_multi"
        endpoint = preflight.endpoint
        if endpoint is None:
            raise ProvisioningError("postgresql_service_unavailable")
        matrix_cells = _capacity_execute_matrix(
            binary=binary,
            endpoint=endpoint,
            stabilization_seconds=stabilization_seconds,
        )
    else:
        topology_key = "sqlite_single"
        endpoint = None
    scenario_entries = _run_capacity_scenarios(
        binary=binary,
        topology_key=topology_key,
        endpoint=endpoint,
        representative_environment=representative_environment,
        stabilization_seconds=stabilization_seconds,
    )
    report = build_capacity_audit_report(
        binary=binary,
        stabilization_seconds=stabilization_seconds,
        database_url_present=database_present,
        postgresql=postgres_block,
        scenarios=scenario_entries,
        matrix_cells=matrix_cells,
        topology=topology_key,
    )
    write_report(output, report)
    print(
        json.dumps(
            {
                "status": report.get("run_status"),
                "evidence_class": report.get("evidence_class"),
                "qualification_evidence": report.get("qualification_evidence"),
                "scenario_count": len(scenario_entries),
                "report_written": True,
            }
        )
    )
    return 0 if report.get("run_status") in {"pass", "functional_only"} else 2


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
            "reproduction, run a clearly labelled functional-only smoke, or "
            "record the M032-M038 capacity audit. No capacity claim is "
            "produced without measured evidence."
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
    modes.add_argument(
        "--capacity-audit",
        action="store_true",
        help=(
            "Run the M032-M038 capacity audit scenarios and record the "
            "sanitized report; representative capacity facts require "
            "representative Linux hardware, clean evidence, and a live "
            "PostgreSQL service."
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
            "Sanitized JSON output path (default: artifacts/.../matrix.json, "
            "artifacts/.../m020/reproduction.json for --m008-reproduction, or "
            "artifacts/.../public-production-m038/capacity-audit.json for "
            "--capacity-audit)."
        ),
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    binary = args.binary.expanduser().resolve() if args.binary is not None else None
    database_url = os.environ.get(FUNCTIONAL_DATABASE_URL_ENV)
    if database_url is not None and not database_url.strip():
        database_url = None
    if args.capacity_audit:
        if (
            args.cell is not None
            or args.fixture is not None
            or args.topology is not None
        ):
            print(
                "--capacity-audit does not accept --cell, --fixture, or --topology.",
                file=sys.stderr,
            )
            return 2
        if binary is None:
            print("This mode requires --binary.", file=sys.stderr)
            return 2
        capacity_output: Path = (
            args.output.expanduser()
            if args.output is not None
            else DEFAULT_CAPACITY_AUDIT_OUTPUT
        )
        try:
            return _run_capacity_audit(
                binary=binary,
                stabilization_seconds=args.stabilization_seconds,
                output=capacity_output,
            )
        except (
            FixtureRefusalError,
            OSError,
            SanitizationFailureError,
            ValueError,
            TypeError,
            ProvisioningError,
            BrowserFlowError,
            RunnerTimeoutError,
            _CapacityCleanupError,
        ):
            print("Capacity audit report was not published.", file=sys.stderr)
            return 2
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
