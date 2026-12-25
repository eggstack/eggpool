"""Hardware-independent contracts for the non-shipping public-scale runner."""

from __future__ import annotations

import json
import os
import select
import sqlite3
import subprocess
import sys
from typing import TYPE_CHECKING, cast

import pytest

if TYPE_CHECKING:
    from collections.abc import Callable
    from pathlib import Path

from scripts import qualification_public_candidate_comparison as comparison
from scripts import qualification_public_scale as scale


def _fixture_path(topology_key: str) -> Path:
    return scale.FIXTURE_ROOT / scale.TOPOLOGY_BY_KEY[topology_key].fixture_name


def _inspect_all() -> dict[str, scale.FixtureInfo]:
    return {
        topology.key: scale.inspect_fixture(_fixture_path(topology.key), topology)
        for topology in scale.TOPOLOGIES
    }


def test_all_topologies_and_required_failure_scenarios_are_in_matrix() -> None:
    cells = scale.generate_matrix(
        _inspect_all(),
        run_id="abcdef0123456789",
        disposition="blocked",
        status_category="representative_linux_hardware_unavailable",
        stabilization_seconds=17.0,
    )

    assert len(cells) == 51
    assert {cell["topology"] for cell in cells} == set(scale.TOPOLOGY_KEYS)
    assert {cell["workload"] for cell in cells} >= {"finite", "paced_stream"}
    for topology in scale.TOPOLOGIES:
        topology_cells = [cell for cell in cells if cell["topology"] == topology.key]
        load_cells = [
            cell for cell in topology_cells if cell["failure_scenario"] is None
        ]
        assert {cell["client_concurrency_per_node"] for cell in load_cells} == {
            64,
            256,
            1024,
        }
        expected_shapes = (
            {"per_node", "fleet_distributed"}
            if topology.node_count > 1
            else {"per_node"}
        )
        assert {cell["load_shape"] for cell in load_cells} == expected_shapes
        scenarios = {
            cast("str", cell["failure_scenario"])
            for cell in topology_cells
            if cell["failure_scenario"] is not None
        }
        assert scenarios == set(scale.SCENARIOS[topology.key])
        assert all(cell["disposition"] == "blocked" for cell in topology_cells)
        assert all(
            cell["stabilization_window_seconds"] == 17.0 for cell in topology_cells
        )
        assert all(
            all(
                audit["status"] == "not_run"
                for audit in cast(
                    "dict[str, dict[str, object]]", cell["correctness_audit"]
                ).values()
            )
            for cell in topology_cells
        )

    cell_ids = [cast("str", cell["cell_id"]) for cell in cells]
    node_ids = [
        identity
        for cell in cells
        for identity in cast("list[str]", cell["node_identities"])
    ]
    assert len(cell_ids) == len(set(cell_ids))
    assert len(node_ids) == len(set(node_ids))


def test_fixtures_meet_public_posture_and_topology_contract() -> None:
    fixtures = _inspect_all()

    assert set(fixtures) == set(scale.TOPOLOGY_KEYS)
    for topology in scale.TOPOLOGIES:
        fixture = fixtures[topology.key]
        assert fixture.backend == topology.backend
        assert fixture.cluster_mode == topology.cluster_mode
        assert fixture.profile in scale.PUBLIC_PROFILES
        assert fixture.provider_max_connections >= 64
        if topology.backend == "postgres":
            assert fixture.pool_max_connections == 16
        else:
            assert fixture.pool_max_connections is None


@pytest.mark.parametrize(
    ("topology_key", "edit", "expected_category"),
    [
        (
            "sqlite_single",
            lambda text: text.replace('capacity = "public"', 'capacity = "local"'),
            "public_capacity_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace('host = "127.0.0.1"', 'host = "0.0.0.0"'),
            "loopback_server_bind_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                'path = "__PUBLIC_SCALE_DATABASE_PATH__"',
                'path = "/tmp/not-disposable.sqlite3"',
            ),
            "sqlite_path_must_be_temporary_template",
        ),
        (
            "sqlite_single",
            lambda text: text.replace("max_connections = 64", "max_connections = 32"),
            "public_upstream_fan_in_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                'base_url = "__PUBLIC_SCALE_PROVIDER_URL__"',
                'base_url = "https://provider.example.test/v1"',
            ),
            "loopback_provider_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                "[database]\n",
                '[database]\nurl = "postgresql://name:secret@db.example/db"\n',
            ),
            "inline_database_url_refused",
        ),
        (
            "postgres_single",
            lambda text: text.replace('mode = "single"', 'mode = "multi"'),
            "cluster_topology_mismatch",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                'profile = "public-paid"', 'profile = "public-invited"'
            ),
            "public_paid_profile_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                "allowance_accounting = true", "allowance_accounting = false"
            ),
            "billing_allowance_accounting_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                'token_env = "EGGPOOL_QUALIFICATION_BILLING_TOKEN"',
                'token_env = "OTHER_BILLING_TOKEN"',
            ),
            "named_billing_token_environment_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace("public = false", "public = true"),
            "private_enabled_dashboard_required",
        ),
        (
            "sqlite_single",
            lambda text: text.replace(
                'path_template = "/responses"', 'path_template = "/chat"'
            ),
            "responses_wire_surface_required",
        ),
    ],
)
def test_fixture_refusals_happen_before_any_child_can_start(
    tmp_path: Path,
    topology_key: str,
    edit: Callable[[str], str],
    expected_category: str,
) -> None:
    topology = scale.TOPOLOGY_BY_KEY[topology_key]
    fixture_path = _fixture_path(topology_key)
    text = fixture_path.read_text(encoding="utf-8")
    refused_path = tmp_path / "refused.toml"
    refused_path.write_text(edit(text), encoding="utf-8")

    with pytest.raises(scale.FixtureRefusalError) as error:
        scale.inspect_fixture(refused_path, topology)
    assert error.value.category == expected_category
    assert not (tmp_path / "child-started").exists()


def test_matrix_report_has_schema_and_host_truthful_dispositions() -> None:
    report = scale.build_report(binary=None, stabilization_seconds=30.0)
    scale.validate_report(report)

    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    if scale.platform.system().casefold() != "linux":
        assert {cell["disposition"] for cell in cells} == {"blocked"}
        assert {cell["status_category"] for cell in cells} == {
            "representative_linux_hardware_unavailable"
        }
    else:
        assert {cell["disposition"] for cell in cells} == {"not_run"}
        assert {cell["status_category"] for cell in cells} == {
            "matrix_generated_without_load_execution"
        }
    assert report["evidence_class"] == "qualification_matrix"


def test_node_plans_have_unique_ids_ports_and_private_directories(
    tmp_path: Path,
) -> None:
    first = scale.build_node_plans(2, tmp_path / "nodes")
    second = scale.build_node_plans(2, tmp_path / "nodes")
    all_plans = (*first, *second)

    assert len({plan.node_id for plan in all_plans}) == 4
    assert len({plan.listen_port for plan in all_plans}) == 4
    assert len({plan.temp_directory_id for plan in all_plans}) == 4
    assert len({plan.directory for plan in all_plans}) == 4
    assert all(plan.directory.stat().st_mode & 0o777 == 0o700 for plan in all_plans)


def test_rendered_fixture_uses_only_reserved_loopback_ports_and_temp_db(
    tmp_path: Path,
) -> None:
    fixture = scale.inspect_fixture(
        _fixture_path("sqlite_single"), scale.TOPOLOGY_BY_KEY["sqlite_single"]
    )
    node = scale.build_node_plans(1, tmp_path / "nodes")[0]
    database_path = node.directory / "usage.sqlite3"

    rendered = scale.render_fixture(
        fixture,
        node,
        provider_port=43123,
        billing_port=43124,
        database_path=database_path,
    )
    parsed = scale.tomllib.loads(rendered)

    assert parsed["server"]["port"] == node.listen_port
    assert parsed["registration"]["base_url"] == f"http://127.0.0.1:{node.listen_port}"
    assert parsed["providers"]["fixture"]["base_url"] == "http://127.0.0.1:43123"
    assert parsed["billing"]["endpoint"] == "http://127.0.0.1:43124"
    assert parsed["database"]["path"] == str(database_path)


def test_functional_smoke_environment_supplies_a_database_name_for_postgres_only(
    tmp_path: Path,
) -> None:
    postgres = scale._functional_smoke_environment(
        scale.TOPOLOGY_BY_KEY["postgres_single"], tmp_path
    )
    sqlite = scale._functional_smoke_environment(
        scale.TOPOLOGY_BY_KEY["sqlite_single"], tmp_path
    )

    assert postgres["EGGPOOL_QUALIFICATION_DATABASE_URL"] == (
        "postgresql://qscale:functional-only@127.0.0.1:1/eggpool"
    )
    assert "EGGPOOL_QUALIFICATION_DATABASE_URL" not in sqlite
    for environment in (postgres, sqlite):
        assert (
            environment["EGGPOOL_QUALIFICATION_SERVER_KEY"]
            == "functional-only-server-key"
        )
        assert (
            environment["EGGPOOL_QUALIFICATION_PROVIDER_KEY"]
            == "functional-only-provider-key"
        )


def test_functional_smoke_environment_uses_supplied_database_url_only_for_postgres(
    tmp_path: Path,
) -> None:
    supplied = "postgresql://qscale:functional-only@127.0.0.1:1/eggpool"
    postgres = scale._functional_smoke_environment(
        scale.TOPOLOGY_BY_KEY["postgres_single"], tmp_path, database_url=supplied
    )
    multi = scale._functional_smoke_environment(
        scale.TOPOLOGY_BY_KEY["postgres_multi"], tmp_path, database_url=supplied
    )
    sqlite = scale._functional_smoke_environment(
        scale.TOPOLOGY_BY_KEY["sqlite_single"], tmp_path, database_url=supplied
    )

    assert postgres["EGGPOOL_QUALIFICATION_DATABASE_URL"] == supplied
    assert multi["EGGPOOL_QUALIFICATION_DATABASE_URL"] == supplied
    assert "EGGPOOL_QUALIFICATION_DATABASE_URL" not in sqlite


def test_functional_multi_node_configs_render_unique_loopback_ports(
    tmp_path: Path,
) -> None:
    topology = scale.TOPOLOGY_BY_KEY["postgres_multi"]
    fixture = scale.inspect_fixture(_fixture_path("postgres_multi"), topology)

    configs = scale._functional_node_configs(fixture, topology, tmp_path)

    assert len(configs) == 2
    ports: list[int] = []
    for node, config_path in configs:
        parsed = scale.tomllib.loads(config_path.read_text(encoding="utf-8"))
        assert parsed["server"]["host"] == "127.0.0.1"
        assert parsed["server"]["port"] == node.listen_port
        assert (
            parsed["registration"]["base_url"] == f"http://127.0.0.1:{node.listen_port}"
        )
        ports.append(node.listen_port)
    assert len(set(ports)) == 2


def test_postgres_functional_smoke_without_database_url_stops_after_parser(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    binary = tmp_path / "eggpool"
    binary.write_bytes(b"")
    checked: list[Path] = []

    def fake_check_config(
        _binary: Path, config: Path, _environment: object, _children: object
    ) -> bool:
        checked.append(config)
        return True

    monkeypatch.setattr(scale, "_check_config", fake_check_config)

    result = scale.run_functional_smoke(
        binary=binary,
        topology=scale.TOPOLOGY_BY_KEY["postgres_multi"],
        fixture_path=_fixture_path("postgres_multi"),
        database_url=None,
    )

    assert result["fixture_parser_status"] == "pass"
    assert len(checked) == 2
    assert result["database_target_supplied"] is False
    assert result["runtime_started"] is False
    assert result["nodes_started"] == 0
    assert result["status"] == "blocked"
    assert (
        result["status_category"]
        == "postgresql_runtime_not_attempted_for_database_safety"
    )


def test_functional_report_retains_database_target_flag_after_sanitization() -> None:
    report = scale.build_report(
        binary=None,
        stabilization_seconds=1.0,
        functional_only=True,
        functional_result={
            "evidence_class": "functional_only",
            "qualification_evidence": False,
            "database_target_supplied": True,
            "nodes_healthy": 1,
            "node_health_statuses": [200],
        },
    )

    safe = scale._sanitize_report(report)

    functional = scale._mapping(safe["functional_only"])
    assert functional is not None
    assert functional["database_target_supplied"] is True
    assert functional["nodes_healthy"] == 1
    assert functional["node_health_statuses"] == [200]


def test_report_sanitizer_bounds_strings_items_depth_and_sensitive_addresses() -> None:
    text = (
        "postgresql://name:secret@db.example.test:5432/db "
        "https://user:pass@host.example.test/path "
        "192.0.2.40:8443 prompt=private body:payload " + "x" * 900
    )
    deep: dict[str, object] = {"leaf": "hidden"}
    for index in range(comparison.MAX_JSON_DEPTH + 2):
        deep = {f"level{index}": deep}
    raw: dict[str, object] = {
        "dsn": "postgresql://name:secret@db.example.test/db",
        "address": "192.0.2.40",
        "free_text": text,
        "items": list(range(comparison.MAX_JSON_ITEMS + 9)),
        "deep": deep,
    }

    safe = comparison._sanitize_json(raw)
    assert isinstance(safe, dict)
    assert "address" not in safe
    assert len(cast("list[object]", safe["items"])) == comparison.MAX_JSON_ITEMS
    nested = safe["deep"]
    for _ in range(comparison.MAX_JSON_DEPTH):
        nested = cast("dict[str, object]", nested)[
            next(iter(cast("dict[str, object]", nested)))
        ]
    assert nested is None
    serialized = json.dumps(safe)
    for prohibited in (
        "secret@",
        "db.example.test",
        "host.example.test",
        "192.0.2.40",
        "private",
        "payload",
    ):
        assert prohibited not in serialized
    bounded = cast("str", safe["free_text"])
    assert len(bounded.encode("utf-8")) <= comparison.MAX_STRING_BYTES


def test_report_sanitizer_preserves_per_node_status_and_category_counts() -> None:
    report: dict[str, object] = {
        "matrix": [
            {
                "per_node_metrics": [
                    {
                        "node_id": "node-1",
                        "metrics": {
                            "status_counts": {"200": 64},
                            "category_counts": {"completed": 64},
                            "refusal_code_counts": {"capacity_exhausted": 2},
                        },
                    }
                ]
            }
        ]
    }

    safe = comparison._sanitize_json(report)

    assert isinstance(safe, dict)
    cell = cast("list[dict[str, object]]", safe["matrix"])[0]
    node = cast("list[dict[str, object]]", cell["per_node_metrics"])[0]
    metrics = cast("dict[str, object]", node["metrics"])
    assert metrics["status_counts"] == {"200": 64}
    assert metrics["category_counts"] == {"completed": 64}
    assert metrics["refusal_code_counts"] == {"capacity_exhausted": 2}


def test_invalid_report_is_rejected_before_publication(tmp_path: Path) -> None:
    report = scale.build_report(binary=None, stabilization_seconds=30.0)
    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    cells[0]["disposition"] = "pass-but-not-a-disposition"
    target = tmp_path / "missing-parent" / "report.json"

    with pytest.raises(
        scale.SanitizationFailureError, match="report_disposition_invalid"
    ):
        scale.write_report(target, report)
    assert not target.parent.exists()


def _ready_child(children: scale.ChildSupervisor, code: str) -> subprocess.Popen[bytes]:
    process = children.spawn(
        (sys.executable, "-c", code),
        environment={"PATH": os.defpath},
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    assert process.stdout is not None
    readable, _, _ = select.select([process.stdout], [], [], 5.0)
    assert readable, "qualification child did not reach its ready boundary"
    assert process.stdout.readline() == b"ready\n"
    return process


@pytest.mark.parametrize("interrupt", [False, True])
def test_child_supervisor_reaps_after_timeout_or_interruption(interrupt: bool) -> None:
    process: subprocess.Popen[bytes] | None = None
    try:
        with scale.ChildSupervisor() as children:
            process = _ready_child(
                children, "import time; print('ready', flush=True); time.sleep(60)"
            )
            if interrupt:
                raise KeyboardInterrupt
            with pytest.raises(scale.RunnerTimeoutError):
                children.wait(process, 0.03)
    except KeyboardInterrupt:
        assert interrupt

    assert process is not None
    assert process.poll() is not None
    if process.stdout is not None:
        process.stdout.close()


def test_child_supervisor_escalates_and_reaps_a_term_ignoring_child() -> None:
    with scale.ChildSupervisor() as children:
        process = _ready_child(
            children,
            "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); "
            "print('ready', flush=True); time.sleep(60)",
        )
        assert children.stop(process, timeout=0.03)
    assert process.poll() is not None
    if process.stdout is not None:
        process.stdout.close()


def test_help_is_available_without_a_binary() -> None:
    with pytest.raises(SystemExit) as exit_info:
        scale.main(["--help"])
    assert exit_info.value.code == 0


def _host_facts(representative: bool) -> dict[str, scale.JsonValue]:
    return {
        "hardware": {
            "architecture": "x86_64",
            "processor_class": "test processor",
            "logical_cpu_count": 16,
            "memory_total_bytes": 16_000_000_000,
            "system_vendor": "test vendor",
            "product_name": "test product",
        },
        "operating_system": "Linux" if representative else "Darwin",
        "os_release": "6.8.0",
        "kernel_version": "test",
        "virtualization": "none" if representative else "unavailable",
        "containerized": False,
        "representative_linux_hardware_available": representative,
    }


def _stub_binary(tmp_path: Path) -> Path:
    binary = tmp_path / "eggpool"
    binary.write_bytes(b"stub")
    return binary


def test_fixtures_report_billing_token_environment_and_profile() -> None:
    fixtures = _inspect_all()

    assert {fixture.profile for fixture in fixtures.values()} == {"public-paid"}
    assert {fixture.billing_token_env for fixture in fixtures.values()} == {
        scale.BILLING_TOKEN_ENV
    }


def test_postgres_preflight_rejects_missing_and_malformed_environment() -> None:
    missing = scale._postgres_preflight("  ", pool_single=16, pool_multi=16)
    scheme = scale._postgres_preflight(
        "mysql://qscale@localhost/eggpool", pool_single=16, pool_multi=16
    )
    unix_tls = scale._postgres_preflight(
        "postgresql://qscale@%2Fvar%2Frun%2Fpostgresql/eggpool?sslmode=require",
        pool_single=16,
        pool_multi=16,
    )
    tcp_plain = scale._postgres_preflight(
        "postgresql://qscale@localhost/eggpool?sslmode=disable",
        pool_single=16,
        pool_multi=16,
    )

    assert missing.endpoint is None
    assert missing.service_probe_status == "missing"
    assert missing.service_probe_category == "postgresql_environment_missing"
    assert scheme.endpoint is None
    assert scheme.service_probe_category == "postgresql_url_scheme_invalid"
    for preflight in (unix_tls, tcp_plain):
        assert preflight.endpoint is None
        assert preflight.service_probe_status == "blocked"
    assert unix_tls.service_probe_category == "postgresql_unix_socket_sslmode_invalid"
    assert tcp_plain.service_probe_category == "postgresql_tcp_sslmode_invalid"
    unix_endpoint = scale._parse_postgres_url(
        "postgresql://qscale@%2Fvar%2Frun%2Fpostgresql/eggpool?sslmode=disable"
    )
    tcp_endpoint = scale._parse_postgres_url(
        "postgresql://qscale@localhost/eggpool?sslmode=require"
    )
    assert unix_endpoint.host == "/var/run/postgresql"
    assert unix_endpoint.sslmode == "disable"
    assert tcp_endpoint.host == "localhost"
    assert tcp_endpoint.sslmode == "require"


def test_postgres_report_block_is_secret_free_and_names_safe_fields() -> None:
    block = scale._postgres_report_block(
        scale._PostgresPreflight(
            endpoint=None,
            service_version="16.16",
            service_probe_status="pass",
            service_probe_category=None,
            tls_mode="disable",
            socket_class="unix_socket",
            pool_single=16,
            pool_multi=16,
        )
    )

    assert set(block) == {
        "service_version",
        "service_probe_status",
        "service_probe_category",
        "tls_mode",
        "socket_class",
        "pool_max_connections_by_topology",
        "connection_limit",
    }
    assert block["service_version"] == "16.16"
    assert block["pool_max_connections_by_topology"] == {
        "sqlite_single": None,
        "postgres_single": 16,
        "postgres_multi": 16,
    }
    serialized = json.dumps(block)
    assert "postgresql://" not in serialized
    assert "non_secret_settings" not in serialized


def test_non_representative_matrix_execution_blocks_selected_cells(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(False))
    output = tmp_path / "matrix.json"

    exit_code = scale.main(
        [
            "--run-matrix",
            "--topology",
            "sqlite_single",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--stabilization-seconds",
            "1",
            "--output",
            str(output),
        ]
    )

    assert exit_code == 2
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["run_mode"] == "matrix_execution"
    assert report["qualification_evidence"] is False
    cells = cast("list[dict[str, object]]", report["matrix"])
    sqlite_cells = [cell for cell in cells if cell["topology"] == "sqlite_single"]
    other_cells = [cell for cell in cells if cell["topology"] != "sqlite_single"]
    assert len(sqlite_cells) == 14
    assert len(other_cells) == 37
    assert {cell["disposition"] for cell in sqlite_cells} == {"blocked"}
    assert {cell["status_category"] for cell in sqlite_cells} == {
        "representative_linux_hardware_unavailable"
    }
    assert {cell["disposition"] for cell in other_cells} == {"not_run"}
    assert {cell["status_category"] for cell in other_cells} == {"cell_filtered_out"}
    summary = cast("dict[str, object]", report["execution_summary"])
    assert summary["selected_cell_count"] == 14
    assert summary["blocked_cell_count"] == 14
    assert summary["filtered_out_cell_count"] == 37
    assert summary["passed_cell_count"] == 0


def test_matrix_execution_rejects_unknown_and_out_of_topology_cells(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(False))
    report = scale.build_report(binary=None, stabilization_seconds=1.0)
    cells = cast("list[dict[str, object]]", report["matrix"])
    postgres_cell = next(
        cast("str", cell["cell_id"])
        for cell in cells
        if cell["topology"] == "postgres_single"
    )
    binary = _stub_binary(tmp_path)
    unknown_output = tmp_path / "unknown.json"
    outside_output = tmp_path / "outside.json"

    unknown_code = scale.main(
        [
            "--run-matrix",
            "--topology",
            "sqlite_single",
            "--cell",
            "sqlite_single-not-a-real-cell",
            "--binary",
            str(binary),
            "--output",
            str(unknown_output),
        ]
    )
    outside_code = scale.main(
        [
            "--run-matrix",
            "--topology",
            "sqlite_single",
            "--cell",
            postgres_cell,
            "--binary",
            str(binary),
            "--output",
            str(outside_output),
        ]
    )

    assert unknown_code == 2
    assert outside_code == 2
    assert not unknown_output.exists()
    assert not outside_output.exists()


def test_representative_matrix_executes_selected_cells_and_filters_others(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(True))
    calls: list[str] = []

    def fake_execute(
        template: dict[str, scale.JsonValue],
        topology: scale.TopologySpec,
        fixture: scale.FixtureInfo,
        *,
        binary: Path,
        endpoint: object,
        stabilization_seconds: float,
    ) -> tuple[dict[str, scale.JsonValue], bool]:
        del topology, fixture, binary, endpoint, stabilization_seconds
        executed = cast("dict[str, scale.JsonValue]", json.loads(json.dumps(template)))
        executed["disposition"] = "pass"
        executed["status_category"] = "finite_load_cell_passed"
        calls.append(cast("str", executed["cell_id"]))
        return executed, False

    monkeypatch.setattr(scale, "_execute_cell", fake_execute)
    binary = _stub_binary(tmp_path)
    topology_output = tmp_path / "topology.json"
    single_output = tmp_path / "single.json"

    topology_code = scale.main(
        [
            "--run-matrix",
            "--topology",
            "sqlite_single",
            "--binary",
            str(binary),
            "--output",
            str(topology_output),
        ]
    )

    assert topology_code == 0
    assert len(calls) == 14
    report = json.loads(topology_output.read_text(encoding="utf-8"))
    assert report["qualification_evidence"] is True
    assert report["evidence_class"] == "representative_linux_qualification"
    summary = cast("dict[str, object]", report["execution_summary"])
    assert summary["selected_cell_count"] == 14
    assert summary["passed_cell_count"] == 14
    assert summary["filtered_out_cell_count"] == 37
    assert summary["stopped_early"] is False

    calls.clear()
    selected_cell = cast(
        "str",
        next(
            cell["cell_id"]
            for cell in cast("list[dict[str, object]]", report["matrix"])
            if cell["topology"] == "sqlite_single"
        ),
    )
    single_code = scale.main(
        [
            "--run-matrix",
            "--topology",
            "sqlite_single",
            "--cell",
            selected_cell,
            "--binary",
            str(binary),
            "--output",
            str(single_output),
        ]
    )
    assert single_code == 0
    assert calls == [selected_cell]
    single_report = json.loads(single_output.read_text(encoding="utf-8"))
    single_summary = cast("dict[str, object]", single_report["execution_summary"])
    assert single_summary["selected_cell_count"] == 1
    assert single_summary["passed_cell_count"] == 1
    assert single_summary["filtered_out_cell_count"] == 50
    assert single_summary["cell_filter_applied"] is True


def test_postgres_preflight_failure_blocks_postgres_cells_but_runs_sqlite(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(True))
    calls: list[str] = []

    def fake_preflight(
        raw_value: str | None, *, pool_single: int | None, pool_multi: int | None
    ) -> scale._PostgresPreflight:
        del raw_value
        return scale._PostgresPreflight(
            endpoint=None,
            service_version="not_measured",
            service_probe_status="blocked",
            service_probe_category="postgresql_service_unavailable",
            tls_mode="not_measured",
            socket_class="not_measured",
            pool_single=pool_single,
            pool_multi=pool_multi,
        )

    def fake_execute(
        template: dict[str, scale.JsonValue],
        topology: scale.TopologySpec,
        fixture: scale.FixtureInfo,
        *,
        binary: Path,
        endpoint: object,
        stabilization_seconds: float,
    ) -> tuple[dict[str, scale.JsonValue], bool]:
        del topology, fixture, binary, endpoint, stabilization_seconds
        executed = cast("dict[str, scale.JsonValue]", json.loads(json.dumps(template)))
        executed["disposition"] = "pass"
        executed["status_category"] = "finite_load_cell_passed"
        calls.append(cast("str", executed["topology"]))
        return executed, False

    monkeypatch.setattr(scale, "_postgres_preflight", fake_preflight)
    monkeypatch.setattr(scale, "_execute_cell", fake_execute)
    output = tmp_path / "matrix.json"

    exit_code = scale.main(
        [
            "--run-matrix",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--output",
            str(output),
        ]
    )

    assert exit_code == 2
    assert calls == ["sqlite_single"] * 14
    report = json.loads(output.read_text(encoding="utf-8"))
    postgres_block = cast("dict[str, object]", report["postgresql"])
    assert postgres_block["service_probe_status"] == "blocked"
    assert postgres_block["service_probe_category"] == "postgresql_service_unavailable"
    assert "non_secret_settings" not in postgres_block
    cells = cast("list[dict[str, object]]", report["matrix"])
    sqlite_cells = [cell for cell in cells if cell["topology"] == "sqlite_single"]
    postgres_cells = [cell for cell in cells if cell["topology"] != "sqlite_single"]
    assert {cell["disposition"] for cell in sqlite_cells} == {"pass"}
    assert {cell["disposition"] for cell in postgres_cells} == {"blocked"}
    assert {cell["status_category"] for cell in postgres_cells} == {
        "postgresql_service_unavailable"
    }
    summary = cast("dict[str, object]", report["execution_summary"])
    assert summary["passed_cell_count"] == 14
    assert summary["blocked_cell_count"] == 37


def test_non_representative_m008_reproduction_is_blocked(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(False))
    output = tmp_path / "reproduction.json"

    exit_code = scale.main(
        [
            "--m008-reproduction",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--output",
            str(output),
        ]
    )

    assert exit_code == 2
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["run_mode"] == "m008_reproduction"
    assert report["qualification_evidence"] is False
    reproduction = cast("dict[str, object]", report["m008_reproduction"])
    assert reproduction["run_status"] == "blocked"
    assert reproduction["status_category"] == (
        "representative_linux_hardware_unavailable"
    )
    assert reproduction["runs"] == []
    cells = cast("list[dict[str, object]]", report["matrix"])
    assert {cell["disposition"] for cell in cells} == {"blocked"}
    assert {cell["status_category"] for cell in cells} == {
        "representative_linux_hardware_unavailable"
    }


def _fake_runtime_entry(capacity_waits: int) -> dict[str, scale.JsonValue]:
    return {
        "observed": True,
        "status": "ok",
        "node_id": "node-1",
        "supervisor": {
            "active_jobs": 0,
            "waiting_registrations": 0,
            "capacity": 64,
            "capacity_waits": capacity_waits,
            "abandoned_registrations": 0,
            "refused_registrations": 0,
            "failed_jobs": 0,
            "last_failure_present": False,
        },
        "database_pool": None,
        "runtime_manager_present": True,
        "task_count": 4,
        "task_in_tick_count": 0,
        "capacity_key_count": 3,
        "capacity_active_total": 2,
        "capacity_max_observed_total": 2,
        "capacity_queued_total": 0,
        "capacity_overflow_total": 0,
    }


@pytest.mark.parametrize(
    ("fail_concurrency", "expected_exit", "expected_status"),
    [
        (None, 0, "pass"),
        (1025, 2, "fail"),
    ],
)
def test_m008_reproduction_executes_both_paced_stream_grid_values(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    fail_concurrency: int | None,
    expected_exit: int,
    expected_status: str,
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(True))
    seen: list[int] = []

    def fake_execute(
        template: dict[str, scale.JsonValue],
        topology: scale.TopologySpec,
        fixture: scale.FixtureInfo,
        *,
        binary: Path,
        endpoint: object,
        stabilization_seconds: float,
    ) -> tuple[dict[str, scale.JsonValue], bool]:
        del topology, fixture, binary, endpoint, stabilization_seconds
        executed = cast("dict[str, scale.JsonValue]", json.loads(json.dumps(template)))
        concurrency = cast("int", executed["client_concurrency_per_node"])
        seen.append(concurrency)
        failed = fail_concurrency == concurrency
        executed["disposition"] = "fail" if failed else "pass"
        executed["status_category"] = (
            "load_cell_expectation_violated"
            if failed
            else "paced_stream_load_cell_passed"
        )
        executed["convergence"] = {
            "converged": not failed,
            "waited_seconds": 2.5,
            "window_seconds": 30.0,
            "pending_requests": 0,
            "active_reservations": 0,
            "active_splits": 0,
        }
        executed["runtime_before"] = [_fake_runtime_entry(0)]
        executed["runtime_after"] = [_fake_runtime_entry(3)]
        executed["fleet_metrics"] = {
            "status_counts": {"completed": concurrency},
            "latency_ms": {"p50": 12.0, "p95": 40.0, "p99": 80.0},
        }
        executed["correctness_audit"] = {
            name: {
                "status": "not_run" if name == "plan_periods" else "pass",
                "observed_count": 1,
                "violation_count": 0,
                "category": "test_audit",
            }
            for name in scale.AUDIT_NAMES
        }
        return executed, False

    monkeypatch.setattr(scale, "_execute_cell", fake_execute)
    output = tmp_path / "reproduction.json"

    exit_code = scale.main(
        [
            "--m008-reproduction",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--output",
            str(output),
        ]
    )

    assert exit_code == expected_exit
    assert seen == [1024, 1025]
    report = json.loads(output.read_text(encoding="utf-8"))
    assert report["qualification_evidence"] is True
    reproduction = cast("dict[str, object]", report["m008_reproduction"])
    assert reproduction["run_status"] == expected_status
    assert reproduction["grid"] == [1024, 1025]
    runs = cast("list[dict[str, object]]", reproduction["runs"])
    assert [run["concurrency"] for run in runs] == [1024, 1025]
    assert {run["disposition"] for run in runs} == {
        "pass" if fail_concurrency is None else "pass",
        "pass" if fail_concurrency is None else "fail",
    }
    for run in runs:
        assert run["capacity_waits_before"] == 0
        assert run["capacity_waits_after"] == 3
        supervisor = cast("dict[str, object]", run["supervisor_after"])
        assert supervisor["capacity_waits"] == 3
        audit = cast("dict[str, dict[str, object]]", run["correctness_audit"])
        assert set(audit) == set(scale.AUDIT_NAMES)
        assert audit["ledger_postings"]["status"] == "pass"
        fleet_metrics = cast("dict[str, object]", run["fleet_metrics"])
        status_counts = cast("dict[str, object]", fleet_metrics["status_counts"])
        assert sum(cast("dict[str, int]", status_counts).values()) > 0
    assert reproduction["all_converged"] is (fail_concurrency is None)
    assert reproduction["all_passed"] is (fail_concurrency is None)
    cells = cast("list[dict[str, object]]", report["matrix"])
    assert {cell["disposition"] for cell in cells} == {"not_run"}
    assert {cell["status_category"] for cell in cells} == {
        "m008_reproduction_only_not_matrix_execution"
    }


def test_execute_cell_blocks_postgres_without_endpoint_or_unix_socket_outage(
    tmp_path: Path,
) -> None:
    topology = scale.TOPOLOGY_BY_KEY["postgres_single"]
    fixture = scale.inspect_fixture(_fixture_path("postgres_single"), topology)
    binary = _stub_binary(tmp_path)
    load_template = scale._cell(
        topology,
        "run",
        fixture,
        workload="finite",
        concurrency=64,
        load_shape="per_node",
        scenario=None,
        disposition="not_run",
        status_category="matrix_generated_without_load_execution",
        stabilization_seconds=1.0,
    )
    outage_template = scale._cell(
        topology,
        "run",
        fixture,
        workload="finite",
        concurrency=64,
        load_shape="scenario",
        scenario="postgres_outage",
        disposition="not_run",
        status_category="matrix_generated_without_load_execution",
        stabilization_seconds=1.0,
    )
    tcp_endpoint = scale._parse_postgres_url(
        "postgresql://qscale@127.0.0.1:1/eggpool?sslmode=require"
    )

    missing, stop_missing = scale._execute_cell(
        load_template,
        topology,
        fixture,
        binary=binary,
        endpoint=None,
        stabilization_seconds=1.0,
    )
    outage, stop_outage = scale._execute_cell(
        outage_template,
        topology,
        fixture,
        binary=binary,
        endpoint=tcp_endpoint,
        stabilization_seconds=1.0,
    )

    assert stop_missing is False
    assert missing["disposition"] == "blocked"
    assert missing["status_category"] == "postgresql_environment_missing"
    assert stop_outage is False
    assert outage["disposition"] == "blocked"
    assert outage["status_category"] == (
        "postgresql_unix_socket_endpoint_required_for_outage"
    )


def _sqlite_audit_database(path: Path, fault: str | None = None) -> scale._CellDatabase:
    connection = sqlite3.connect(str(path))
    try:
        connection.executescript(
            """
            CREATE TABLE billing_ledger_postings (
                account_id TEXT, source_kind TEXT, source_id TEXT,
                bucket TEXT, kind TEXT, amount_microdollars INTEGER
            );
            CREATE TABLE billing_balance_cache (
                account_id TEXT, bucket TEXT, balance_microdollars INTEGER
            );
            CREATE TABLE billing_settlements (
                settlement_id TEXT, request_id TEXT
            );
            CREATE TABLE billing_settlement_delivery (
                settlement_id TEXT, state TEXT
            );
            CREATE TABLE requests (
                id TEXT, proxy_request_id TEXT, status TEXT,
                user_id TEXT, tariff_revision INTEGER
            );
            CREATE TABLE billing_plan_periods (
                account_id TEXT, state TEXT, grant_microdollars INTEGER
            );
            CREATE TABLE reservations (
                status TEXT, released_at INTEGER, request_id TEXT
            );
            CREATE TABLE billing_reservation_splits (
                request_id TEXT, state TEXT
            );
            """
        )
        connection.executemany(
            "INSERT INTO billing_ledger_postings VALUES (?, ?, ?, ?, ?, ?)",
            [
                ("a1", "adjustment", "adj1", "available", "adjustment", 100000000),
                ("a1", "request", "req1", "available", "charge", -100),
                ("a2", "adjustment", "adj2", "available", "adjustment", 100000000),
                ("a2", "request", "req2", "available", "charge", -50),
            ],
        )
        connection.executemany(
            "INSERT INTO billing_balance_cache VALUES (?, ?, ?)",
            [("a1", "available", 99999900), ("a2", "available", 99999950)],
        )
        connection.executemany(
            "INSERT INTO requests VALUES (?, ?, ?, ?, ?)",
            [
                ("r1", "req1", "completed", "u1", 1),
                ("r2", "req2", "completed", "u2", 1),
            ],
        )
        connection.executemany(
            "INSERT INTO billing_settlements VALUES (?, ?)",
            [("s1", "req1"), ("s2", "req2")],
        )
        connection.executemany(
            "INSERT INTO billing_settlement_delivery VALUES (?, ?)",
            [("s1", "delivered"), ("s2", "delivered")],
        )
        connection.executemany(
            "INSERT INTO reservations VALUES (?, ?, ?)",
            [("released", 1, "r1"), ("released", 2, "r2")],
        )
        connection.executemany(
            "INSERT INTO billing_reservation_splits VALUES (?, ?)",
            [("r1", "released"), ("r2", "released")],
        )
        if fault == "duplicate_ledger":
            connection.execute(
                "INSERT INTO billing_ledger_postings VALUES (?, ?, ?, ?, ?, ?)",
                ("a1", "adjustment", "adj1", "available", "adjustment", 100000000),
            )
        elif fault == "zero_ledger":
            connection.execute(
                "INSERT INTO billing_ledger_postings VALUES (?, ?, ?, ?, ?, ?)",
                ("a1", "request", "reqz", "available", "charge", 0),
            )
        elif fault == "cache_mismatch":
            connection.execute(
                "UPDATE billing_balance_cache SET balance_microdollars = 1 "
                "WHERE account_id = 'a2'"
            )
        elif fault == "lost_settlement":
            connection.execute(
                "DELETE FROM billing_settlement_delivery WHERE settlement_id = 's1'"
            )
            connection.execute(
                "DELETE FROM billing_settlements WHERE settlement_id = 's1'"
            )
        elif fault == "orphan_settlement":
            connection.execute(
                "INSERT INTO billing_settlements VALUES ('s3', 'req-missing')"
            )
            connection.execute(
                "INSERT INTO billing_settlement_delivery VALUES ('s3', 'delivered')"
            )
        elif fault == "credits_non_positive":
            connection.execute(
                "INSERT INTO billing_ledger_postings VALUES (?, ?, ?, ?, ?, ?)",
                ("a1", "grant", "gneg", "available", "grant", -5),
            )
            connection.execute(
                "UPDATE billing_balance_cache SET balance_microdollars = "
                "balance_microdollars - 5 WHERE account_id = 'a1'"
            )
        elif fault == "pending_request":
            connection.execute(
                "INSERT INTO requests VALUES ('r3', 'req3', 'pending', 'u1', 1)"
            )
        elif fault == "active_reservation":
            connection.execute("INSERT INTO reservations VALUES ('active', NULL, 'r1')")
        elif fault == "anonymous_request":
            connection.execute(
                "INSERT INTO requests VALUES ('r4', 'req4', 'client_error', NULL, 1)"
            )
        elif fault == "plan_period_negative":
            connection.execute(
                "INSERT INTO billing_plan_periods VALUES ('a1', 'open', -1)"
            )
        elif fault == "plan_period_duplicate":
            connection.executemany(
                "INSERT INTO billing_plan_periods VALUES (?, ?, ?)",
                [("a1", "open", 100), ("a1", "open", 100)],
            )
        connection.commit()
    finally:
        connection.close()
    return scale._CellDatabase(backend="sqlite", sqlite_path=path)


def _sqlite_audit_context() -> scale._AuditContext:
    return scale._AuditContext(
        scenario=None,
        topology_key="sqlite_single",
        is_postgres=False,
        is_multi=False,
        unauthorized_status=401,
        authorized_status=200,
        csrf_verified=True,
        cross_node_session_status=200,
    )


def test_sqlite_correctness_audits_pass_on_a_consistent_dataset(
    tmp_path: Path,
) -> None:
    database = _sqlite_audit_database(tmp_path / "valid.sqlite3")

    audits = scale._run_audits(database, _sqlite_audit_context())

    assert set(audits) == set(scale.AUDIT_NAMES)
    for name in (
        "ledger_postings",
        "balance_cache",
        "settlements",
        "credits",
        "pending_requests",
        "active_reservations",
        "access_control",
    ):
        entry = cast("dict[str, object]", audits[name])
        assert entry["status"] == "pass", name
        assert entry["violation_count"] == 0, name
    plan_periods = cast("dict[str, object]", audits["plan_periods"])
    assert plan_periods["status"] == "not_run"
    assert plan_periods["category"] == "no_plan_period_rows_shipped_plan_grant_zero"
    for name in (
        "capacity_permits",
        "task_leader_fencing",
        "shared_limits",
        "postgres_outage_fail_closed",
        "lease_fencing",
    ):
        entry = cast("dict[str, object]", audits[name])
        assert entry["status"] == "not_run", name


@pytest.mark.parametrize(
    ("fault", "expected_failures"),
    [
        (
            "duplicate_ledger",
            ("ledger_postings", "balance_cache", "credits"),
        ),
        ("zero_ledger", ("ledger_postings",)),
        ("cache_mismatch", ("balance_cache",)),
        ("lost_settlement", ("settlements",)),
        ("orphan_settlement", ("settlements",)),
        ("credits_non_positive", ("credits",)),
        ("pending_request", ("pending_requests",)),
        ("active_reservation", ("active_reservations",)),
        ("anonymous_request", ("access_control",)),
        ("plan_period_negative", ("plan_periods",)),
        ("plan_period_duplicate", ("plan_periods",)),
    ],
)
def test_sqlite_correctness_audits_detect_injected_violations(
    tmp_path: Path, fault: str, expected_failures: tuple[str, ...]
) -> None:
    database = _sqlite_audit_database(tmp_path / f"{fault}.sqlite3", fault=fault)

    audits = scale._run_audits(database, _sqlite_audit_context())

    failed = {
        name
        for name, entry in audits.items()
        if cast("dict[str, object]", entry)["status"] == "fail"
    }
    assert failed == set(expected_failures)
    if fault == "active_reservation":
        entry = cast("dict[str, object]", audits["active_reservations"])
        assert entry["violation_count"] == 1


def test_access_control_audit_fails_when_probe_or_csrf_facts_are_missing(
    tmp_path: Path,
) -> None:
    database = _sqlite_audit_database(tmp_path / "access.sqlite3")
    context = _sqlite_audit_context()
    context.unauthorized_status = 200
    context.csrf_verified = False
    context.cross_node_session_status = 500

    audit = scale._audit_access_control(database, context)

    assert audit["status"] == "fail"
    assert cast("int", audit["violation_count"]) >= 3


def test_sanitizer_preserves_bounded_audit_and_supervisor_keys() -> None:
    report = scale.build_report(binary=None, stabilization_seconds=1.0)
    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    cell = cells[0]
    cell["runtime_before"] = [_fake_runtime_entry(0)]
    cell["runtime_after"] = [_fake_runtime_entry(4)]
    cell["correctness_audit"] = {
        name: {
            "status": "pass",
            "observed_count": 1,
            "violation_count": 0,
            "category": "test_audit",
        }
        for name in scale.AUDIT_NAMES
    }

    safe = scale._sanitize_report(report)

    safe_cells = cast("list[dict[str, scale.JsonValue]]", safe["matrix"])
    safe_cell = safe_cells[0]
    audit = cast("dict[str, dict[str, object]]", safe_cell["correctness_audit"])
    assert set(audit) == set(scale.AUDIT_NAMES)
    assert all(entry["status"] == "pass" for entry in audit.values())
    runtime_before = cast("list[dict[str, object]]", safe_cell["runtime_before"])
    supervisor = cast("dict[str, object]", runtime_before[0]["supervisor"])
    assert set(supervisor) == set(scale.SUPERVISOR_KEYS)
    runtime_after = cast("list[dict[str, object]]", safe_cell["runtime_after"])
    after_supervisor = cast("dict[str, object]", runtime_after[0]["supervisor"])
    assert after_supervisor["capacity_waits"] == 4


@pytest.mark.parametrize(
    "arguments",
    [
        ["--cell", "sqlite_single-x"],
        ["--m008-reproduction", "--topology", "postgres_multi"],
        ["--m008-reproduction", "--fixture", "fixture.toml"],
        ["--functional-only", "--topology", "all"],
        ["--run-matrix"],
    ],
)
def test_execution_argument_validation_exits_two(
    arguments: list[str], capsys: pytest.CaptureFixture[str]
) -> None:
    exit_code = scale.main(arguments)

    assert exit_code == 2
    assert capsys.readouterr().err


def test_request_bodies_declare_positive_output_cap_for_budget_proof() -> None:
    for body in (scale.REQUEST_BODY_FINITE, scale.REQUEST_BODY_STREAM):
        parsed = cast("dict[str, object]", json.loads(body))
        assert parsed["model"] == scale.MODEL_NAME
        assert type(parsed["max_output_tokens"]) is int
        assert cast("int", parsed["max_output_tokens"]) > 0


def _runtime_entry_with_pool(
    pool: dict[str, scale.JsonValue] | None,
) -> dict[str, scale.JsonValue]:
    entry = _fake_runtime_entry(0)
    entry["database_pool"] = pool
    return entry


def _valid_pool_snapshot() -> dict[str, scale.JsonValue]:
    return {
        "capacity": 16,
        "in_use": 4,
        "idle": 12,
        "acquire_count": 100,
        "wait_count": 3,
        "wait_total_ms": 12,
        "wait_max_ms": 5,
    }


def test_runtime_entries_require_coherent_pool_snapshot() -> None:
    assert scale._runtime_entries_valid(
        [_runtime_entry_with_pool(_valid_pool_snapshot())], is_postgres=True
    )
    assert scale._runtime_entries_valid([_fake_runtime_entry(0)], is_postgres=False)
    assert (
        scale._runtime_entries_valid([_runtime_entry_with_pool(None)], is_postgres=True)
        is False
    )


@pytest.mark.parametrize(
    "pool",
    [
        {**_valid_pool_snapshot(), "capacity": 0, "in_use": 0, "idle": 0},
        {
            **_valid_pool_snapshot(),
            "capacity": 0,
            "in_use": 1,
            "idle": 0,
        },
        {**_valid_pool_snapshot(), "in_use": 17, "idle": 0},
        {**_valid_pool_snapshot(), "in_use": 4, "idle": 13},
        {**_valid_pool_snapshot(), "in_use": 9, "idle": 8},
        {**_valid_pool_snapshot(), "in_use": -1, "idle": 0},
        {**_valid_pool_snapshot(), "wait_count": -1},
        {**_valid_pool_snapshot(), "in_use": True},
        {**_valid_pool_snapshot(), "idle": "12"},
        {key: value for key, value in _valid_pool_snapshot().items() if key != "idle"},
    ],
)
def test_runtime_entries_reject_incoherent_pool_snapshots(
    pool: dict[str, scale.JsonValue],
) -> None:
    entry = _runtime_entry_with_pool(pool)
    assert scale._runtime_entries_valid([entry], is_postgres=True) is False


def test_runtime_capture_uses_admin_session_cookie_and_maps_diagnostics(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    captured: list[dict[str, object]] = []
    payload = {
        "status": "ok",
        "finalization_supervisor": {
            "active_jobs": 1,
            "waiting_registrations": 2,
            "capacity": 256,
            "capacity_waits": 7,
            "abandoned_registrations": 0,
            "refused_registrations": 1,
            "failed_jobs": 0,
            "last_failure_present": False,
            "raw_failure": "must-not-be-selected",
        },
        "database_pool": {
            "capacity": 16,
            "in_use": 4,
            "idle": 12,
            "acquire_count": 100,
            "wait_count": 3,
            "wait_total_ms": 12,
            "wait_max_ms": 5,
        },
        "runtime_manager": {"tasks": [{"name": "billing_delivery", "in_tick": True}]},
    }

    def fake_request(
        port: int,
        method: str,
        path: str,
        *,
        headers: dict[str, str] | None = None,
        body: bytes | None = None,
        timeout: float = 10.0,
    ) -> scale._HttpReply:
        del port, body, timeout
        captured.append(
            {"method": method, "path": path, "headers": dict(headers or {})}
        )
        return scale._HttpReply(
            status=200,
            body=json.dumps(payload).encode("utf-8"),
            headers=(),
        )

    monkeypatch.setattr(scale, "_http_request", fake_request)
    entry = scale._capture_runtime(11300, "admin-session-cookie")
    found, in_tick = scale._billing_task_in_tick(11300, "admin-session-cookie")

    assert found is True
    assert in_tick is True
    assert entry["observed"] is True
    assert captured[0]["method"] == "GET"
    assert captured[0]["path"] == "/api/stats/runtime"
    headers = cast("dict[str, str]", captured[0]["headers"])
    assert headers == {"Cookie": "eggpool_session=admin-session-cookie"}
    assert "Authorization" not in headers
    supervisor = cast("dict[str, object]", entry["supervisor"])
    assert set(supervisor) == set(scale.SUPERVISOR_KEYS)
    assert supervisor["capacity_waits"] == 7
    pool = cast("dict[str, object]", entry["database_pool"])
    assert set(pool) == set(scale.POOL_KEYS)
    assert pool["wait_max_ms"] == 5


def test_scenario_waves_use_administrator_personal_credential(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    captured_tokens: list[str] = []
    credentials = scale._Credentials(
        admin_token="admin-personal-credential",
        member_token="member-personal-credential",
    )

    def fake_wave(
        ports: object,
        token: str,
        *,
        stream: bool,
        per_node_total: int,
        load_shape: str,
        cancel_after_first_chunk: bool = False,
        slow_reader: bool = False,
    ) -> scale._WaveResult:
        del ports, stream, per_node_total, load_shape, slow_reader
        assert cancel_after_first_chunk is True
        captured_tokens.append(token)
        outcome = scale.RequestOutcome(
            status=200,
            category="cancelled",
            elapsed_ms=1.0,
            ttft_ms=1.0,
        )
        return scale._WaveResult(
            outcomes_by_node=[[outcome]],
            per_node_wall_seconds=[0.01],
            total_wall_seconds=0.01,
        )

    monkeypatch.setattr(scale, "_run_wave", fake_wave)
    wave, observations, expected = scale._execute_scenario(
        "client_cancellation",
        topology=scale.TOPOLOGY_BY_KEY["sqlite_single"],
        nodes=[],
        ports=[11300],
        credentials=credentials,
        provider=cast("scale.LoopbackProvider", None),
        cell_database=scale._CellDatabase(backend="sqlite", sqlite_path=None),
        children=cast("scale.ChildSupervisor", None),
        binary=scale.ROOT / "unused",
        proxy=None,
        concurrency=4,
        context=_sqlite_audit_context(),
        admin_session_cookie="admin-session-cookie",
    )

    assert captured_tokens == ["admin-personal-credential"]
    assert observations["cancelled_count"] == 1
    assert expected is True
    assert sum(len(group) for group in wave.outcomes_by_node) == 1


def _valid_report() -> dict[str, scale.JsonValue]:
    return cast(
        "dict[str, scale.JsonValue]",
        scale.build_report(binary=None, stabilization_seconds=1.0),
    )


def test_report_validation_rejects_oversized_raw_matrix_before_sanitization(
    tmp_path: Path,
) -> None:
    report = _valid_report()
    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    template = dict(cells[0])
    oversized: list[scale.JsonValue] = []
    for index in range(comparison.MAX_JSON_ITEMS + 1):
        clone = dict(template)
        clone["cell_id"] = f"oversized-cell-{index}"
        oversized.append(cast("scale.JsonValue", clone))
    report["matrix"] = cast("scale.JsonValue", oversized)
    target = tmp_path / "oversized.json"

    with pytest.raises(
        scale.SanitizationFailureError, match="report_matrix_exceeds_bound"
    ):
        scale.write_report(target, report)
    assert not target.exists()


def test_report_validation_rejects_duplicate_cell_ids_before_publication(
    tmp_path: Path,
) -> None:
    report = _valid_report()
    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    cells[1]["cell_id"] = cells[0]["cell_id"]
    target = tmp_path / "duplicate.json"

    with pytest.raises(
        scale.SanitizationFailureError, match="report_cell_id_duplicate"
    ):
        scale.write_report(target, report)
    assert not target.exists()


@pytest.mark.parametrize("bad_id", [None, "", "   ", 17])
def test_report_validation_rejects_malformed_cell_id(
    tmp_path: Path, bad_id: object
) -> None:
    report = _valid_report()
    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    cells[0]["cell_id"] = cast("scale.JsonValue", bad_id)
    target = tmp_path / "malformed.json"

    with pytest.raises(scale.SanitizationFailureError, match="report_cell_id_invalid"):
        scale.write_report(target, report)
    assert not target.exists()


def test_matrix_execution_validates_duplicate_cell_ids_before_indexing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    report = _valid_report()
    cells = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    cells[1]["cell_id"] = cells[0]["cell_id"]
    executed: list[str] = []

    def fake_execute(
        cell: dict[str, scale.JsonValue],
        topology: scale.TopologySpec,
        fixture: scale.FixtureInfo,
        *,
        binary: Path,
        endpoint: object,
        stabilization_seconds: float,
    ) -> tuple[dict[str, scale.JsonValue], bool]:
        del topology, fixture, binary, endpoint, stabilization_seconds
        executed.append(cast("str", cell.get("cell_id")))
        return cell, False

    monkeypatch.setattr(scale, "build_report", lambda **kwargs: report)
    monkeypatch.setattr(scale, "_execute_cell", fake_execute)
    with pytest.raises(
        scale.SanitizationFailureError, match="report_cell_id_duplicate"
    ):
        scale._run_matrix_execution(
            binary=tmp_path / "binary",
            topology_filter="all",
            cell_filter=[],
            stabilization_seconds=1.0,
            output=tmp_path / "matrix.json",
        )
    assert executed == []


def test_psql_timeout_converts_to_provisioning_failure_and_recorded_audit(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    endpoint = scale._parse_postgres_url(
        "postgresql://qscale@127.0.0.1:1/eggpool?sslmode=require"
    )

    def fake_run(*args: object, **kwargs: object) -> subprocess.CompletedProcess[str]:
        del args, kwargs
        raise subprocess.TimeoutExpired(["psql"], 30.0)

    monkeypatch.setattr(scale.shutil, "which", lambda name: "/usr/bin/psql")
    monkeypatch.setattr(scale.subprocess, "run", fake_run)

    with pytest.raises(scale.ProvisioningError) as excinfo:
        scale._psql_exec(endpoint, "eggpool", "SELECT 1")
    assert excinfo.value.category == "postgresql_client_timeout"

    database = scale._CellDatabase(
        backend="postgres", endpoint=endpoint, database_name="eggpool"
    )
    audits = scale._run_audits(database, _sqlite_audit_context())
    assert set(audits) == set(scale.AUDIT_NAMES)
    assert any(
        cast("dict[str, object]", entry).get("category") == "audit_query_failed"
        for entry in audits.values()
    )


@pytest.mark.parametrize(("waited", "raises"), [(True, False), (False, True)])
def test_require_live_node_leases_raises_on_lease_wait_timeout(
    monkeypatch: pytest.MonkeyPatch, waited: bool, raises: bool
) -> None:
    database = scale._CellDatabase(backend="sqlite", sqlite_path=None)
    calls: list[tuple[int, float]] = []

    def fake_wait(
        cell_database: scale._CellDatabase, expected: int, timeout: float
    ) -> bool:
        del cell_database
        calls.append((expected, timeout))
        return waited

    monkeypatch.setattr(scale, "_wait_live_node_leases", fake_wait)
    if raises:
        with pytest.raises(scale.ProvisioningError) as excinfo:
            scale._require_live_node_leases(database, 3, 10.0)
        assert excinfo.value.category == "live_node_leases_unavailable"
    else:
        scale._require_live_node_leases(database, 3, 10.0)
    assert calls == [(3, 10.0)]
