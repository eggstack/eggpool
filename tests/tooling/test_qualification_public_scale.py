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


def _capacity_pass_audit() -> dict[str, scale.JsonValue]:
    return {
        "status": "pass",
        "observed_count": 1,
        "violation_count": 0,
        "category": "capacity_check_passed",
    }


def _capacity_fail_audit() -> dict[str, scale.JsonValue]:
    return {
        "status": "fail",
        "observed_count": 1,
        "violation_count": 1,
        "category": "capacity_check_failed",
    }


def _capacity_not_run_audit() -> dict[str, scale.JsonValue]:
    return {
        "status": "not_run",
        "observed_count": None,
        "violation_count": None,
        "category": None,
    }


def _capacity_scenario_entries(
    *, representative: bool, failed_scenario: str | None = None
) -> list[dict[str, scale.JsonValue]]:
    entries: list[dict[str, scale.JsonValue]] = []
    for spec in scale.CAPACITY_SCENARIO_SPECS:
        audits = {
            "capacity_checks": (
                _capacity_fail_audit()
                if spec.scenario_id == failed_scenario
                else _capacity_pass_audit()
            )
        }
        entry, _ = scale._capacity_scenario_entry(
            spec,
            topology="postgres_multi" if representative else "sqlite_single",
            status="pass",
            status_category="capacity_functional_check_passed",
            audits=audits,
            observations={"observed_checks": 1},
            workload={"workload": "capacity_audit", "per_node_total": 2},
            window_seconds=1.25,
            metrics={"completed_requests": 8, "error_count": 0},
            representative_environment=representative,
        )
        entries.append(entry)
    return entries


def _capacity_report(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
    *,
    representative: bool,
    host_representative: bool | None = None,
    scenario_representative: bool | None = None,
    scenarios: list[dict[str, scale.JsonValue]] | None = None,
    matrix_cells: list[dict[str, scale.JsonValue]] | None = None,
    failed_scenario: str | None = None,
) -> dict[str, scale.JsonValue]:
    resolved_host_representative = (
        representative if host_representative is None else host_representative
    )
    resolved_scenario_representative = (
        representative if scenario_representative is None else scenario_representative
    )
    monkeypatch.setattr(
        scale, "_host_facts", lambda: _host_facts(resolved_host_representative)
    )
    monkeypatch.setattr(
        scale,
        "_repository_facts",
        lambda: {"commit": "a" * 40, "working_tree_dirty": False},
    )
    fixtures = _inspect_all()
    if scenarios is None:
        scenarios = _capacity_scenario_entries(
            representative=resolved_scenario_representative,
            failed_scenario=failed_scenario,
        )
    if matrix_cells is None:
        if representative and failed_scenario is None:
            matrix_cells = scale.generate_matrix(
                fixtures,
                run_id="abcdef0123456789",
                disposition="pass",
                status_category="finite_load_cell_passed",
                stabilization_seconds=1.0,
            )
        else:
            matrix_cells = scale.generate_matrix(
                fixtures,
                run_id="abcdef0123456789",
                disposition="not_run",
                status_category="capacity_matrix_not_executed",
                stabilization_seconds=1.0,
            )
    if representative:
        postgresql: dict[str, scale.JsonValue] = {
            "service_version": "16.16",
            "service_probe_status": "pass",
            "service_probe_category": None,
            "tls_mode": "disable",
            "socket_class": "unix_socket",
            "pool_max_connections_by_topology": {
                "sqlite_single": None,
                "postgres_single": 16,
                "postgres_multi": 16,
            },
            "connection_limit": None,
        }
    else:
        postgresql = scale._capacity_default_postgres_block(fixtures)
    return scale.build_capacity_audit_report(
        binary=_stub_binary(tmp_path),
        stabilization_seconds=1.0,
        database_url_present=representative,
        postgresql=postgresql,
        scenarios=scenarios,
        matrix_cells=matrix_cells,
        topology="postgres_multi" if representative else "sqlite_single",
    )


def _capacity_scenario_call(
    *,
    spec: scale._CapacityScenarioSpec | None = None,
    status: str = "pass",
    audits: dict[str, dict[str, scale.JsonValue]] | None = None,
    metrics: dict[str, scale.JsonValue] | None = None,
    workload: dict[str, scale.JsonValue] | None = None,
    window_seconds: float | None = 1.0,
    representative: bool = True,
    unmeasured_surfaces: tuple[str, ...] = (),
) -> tuple[dict[str, scale.JsonValue], list[str]]:
    resolved_spec = (
        spec
        if spec is not None
        else scale.CAPACITY_SCENARIO_BY_ID["admission_coordination"]
    )
    return scale._capacity_scenario_entry(
        resolved_spec,
        topology="postgres_multi" if representative else "sqlite_single",
        status=status,
        status_category="capacity_functional_check_passed",
        audits=(
            audits
            if audits is not None
            else {"capacity_checks": _capacity_pass_audit()}
        ),
        observations={"observed_checks": 1},
        workload=workload if workload is not None else {"workload": "capacity_audit"},
        window_seconds=window_seconds,
        metrics=metrics if metrics is not None else {"completed_requests": 8},
        representative_environment=representative,
        unmeasured_surfaces=unmeasured_surfaces,
    )


def _capacity_classification_mapping(
    report: dict[str, scale.JsonValue],
) -> dict[str, scale.JsonValue]:
    return cast("dict[str, scale.JsonValue]", report["classification"])


def _capacity_host_mapping(
    report: dict[str, scale.JsonValue],
) -> dict[str, scale.JsonValue]:
    return cast("dict[str, scale.JsonValue]", report["host"])


def _capacity_first_scenario(
    report: dict[str, scale.JsonValue],
) -> dict[str, scale.JsonValue]:
    scenarios = cast("list[dict[str, scale.JsonValue]]", report["scenarios"])
    return scenarios[0]


def _capacity_first_fact(
    scenario: dict[str, scale.JsonValue],
) -> dict[str, scale.JsonValue]:
    return cast("dict[str, scale.JsonValue]", scenario["capacity_fact"])


def _capacity_first_metrics(
    scenario: dict[str, scale.JsonValue],
) -> dict[str, scale.JsonValue]:
    return cast("dict[str, scale.JsonValue]", _capacity_first_fact(scenario)["metrics"])


def test_capacity_audit_additions_preserve_existing_defaults() -> None:
    assert scale.DEFAULT_OUTPUT_ROOT.parts[-1] == "public-production-m009"
    assert scale.DEFAULT_MATRIX_OUTPUT == scale.DEFAULT_OUTPUT_ROOT / "matrix.json"
    assert scale.DEFAULT_REPRODUCTION_OUTPUT.parts[-2:] == (
        "public-production-m020",
        "reproduction.json",
    )
    assert scale.CAPACITY_AUDIT_OUTPUT_ROOT.parts[-1] == "public-production-m038"
    assert (
        scale.DEFAULT_CAPACITY_AUDIT_OUTPUT
        == scale.CAPACITY_AUDIT_OUTPUT_ROOT / "capacity-audit.json"
    )
    assert scale.TOPOLOGY_BY_KEY["sqlite_single"].fixture_name == (
        "public-scale-sqlite.toml"
    )
    assert scale.TOPOLOGY_BY_KEY["postgres_single"].fixture_name == (
        "public-scale-postgres-single.toml"
    )
    assert scale.TOPOLOGY_BY_KEY["postgres_multi"].fixture_name == (
        "public-scale-postgres-multi.toml"
    )
    assert (
        len(
            scale.generate_matrix(
                _inspect_all(),
                run_id="abcdef0123456789",
                disposition="blocked",
                status_category="representative_linux_hardware_unavailable",
                stabilization_seconds=1.0,
            )
        )
        == 51
    )


def test_capacity_fixtures_are_loopback_disposable_and_environment_named() -> None:
    assert set(scale.CAPACITY_FIXTURE_NAMES) == {"sqlite_single", "postgres_multi"}

    for key, name in scale.CAPACITY_FIXTURE_NAMES.items():
        topology = scale.TOPOLOGY_BY_KEY[key]
        path = scale.FIXTURE_ROOT / name
        info = scale.inspect_fixture(path, topology)
        content = path.read_text(encoding="utf-8")

        assert info.backend == topology.backend
        assert info.cluster_mode == topology.cluster_mode
        assert info.profile == "public-paid"
        assert "[payments]" in content
        assert scale.CAPACITY_PAYMENTS_SIGNING_KEY_ENV in content
        assert scale.CAPACITY_PAYMENTS_GRANT_TOKEN_ENV in content
        assert scale.CAPACITY_PAYMENTS_SIGNING_KEY_VALUE not in content
        assert scale.CAPACITY_PAYMENTS_GRANT_TOKEN_VALUE not in content
        assert "postgresql://" not in content


@pytest.mark.parametrize(
    "other_mode", ["--functional-only", "--run-matrix", "--m008-reproduction"]
)
def test_capacity_audit_mode_is_mutually_exclusive(
    tmp_path: Path, other_mode: str
) -> None:
    with pytest.raises(SystemExit) as exit_info:
        scale.main(
            [
                "--capacity-audit",
                other_mode,
                "--binary",
                str(_stub_binary(tmp_path)),
            ]
        )
    assert exit_info.value.code == 2


def test_capacity_audit_cli_validates_arguments_and_uses_default_output(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    binary = _stub_binary(tmp_path)

    assert scale.main(["--capacity-audit"]) == 2
    for flag, value in (
        ("--cell", "sqlite_single-finite-c64-per_node"),
        ("--fixture", str(binary)),
        ("--topology", "all"),
    ):
        output = tmp_path / "rejected.json"
        assert (
            scale.main(
                [
                    "--capacity-audit",
                    flag,
                    value,
                    "--binary",
                    str(binary),
                    "--output",
                    str(output),
                ]
            )
            == 2
        )
        assert not output.exists()

    captured: dict[str, object] = {}

    def fake_audit(*, binary: Path, stabilization_seconds: float, output: Path) -> int:
        captured["binary"] = binary
        captured["stabilization_seconds"] = stabilization_seconds
        captured["output"] = output
        return 0

    monkeypatch.setattr(scale, "_run_capacity_audit", fake_audit)
    assert scale.main(["--capacity-audit", "--binary", str(binary)]) == 0
    assert cast("Path", captured["binary"]).name == "eggpool"
    assert captured["stabilization_seconds"] == 30.0
    assert captured["output"] == scale.DEFAULT_CAPACITY_AUDIT_OUTPUT

    with pytest.raises(SystemExit) as exit_info:
        scale.main(["--help"])
    assert exit_info.value.code == 0
    assert "--capacity-audit" in capsys.readouterr().out


def test_capacity_audit_functional_cli_withholds_capacity_facts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(False))
    monkeypatch.setattr(
        scale,
        "_repository_facts",
        lambda: {"commit": "unavailable", "working_tree_dirty": True},
    )
    monkeypatch.delenv(scale.FUNCTIONAL_DATABASE_URL_ENV, raising=False)
    captured: dict[str, object] = {}

    def fake_scenarios(
        *,
        binary: Path,
        topology_key: str,
        endpoint: scale._PostgresEndpoint | None,
        representative_environment: bool,
        stabilization_seconds: float,
    ) -> list[dict[str, scale.JsonValue]]:
        del binary, stabilization_seconds
        captured["topology_key"] = topology_key
        captured["endpoint"] = endpoint
        captured["representative_environment"] = representative_environment
        return _capacity_scenario_entries(representative=False)

    monkeypatch.setattr(scale, "_run_capacity_scenarios", fake_scenarios)
    output = tmp_path / "functional-capacity.json"

    exit_code = scale.main(
        [
            "--capacity-audit",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--stabilization-seconds",
            "1",
            "--output",
            str(output),
        ]
    )

    assert exit_code == 0
    assert captured == {
        "topology_key": "sqlite_single",
        "endpoint": None,
        "representative_environment": False,
    }
    written = output.read_text(encoding="utf-8")
    report = cast("dict[str, scale.JsonValue]", json.loads(written))
    scale.validate_capacity_audit_report(report)
    assert report["schema_version"] == scale.CAPACITY_AUDIT_SCHEMA
    assert report["run_mode"] == "capacity_audit"
    assert report["evidence_class"] == "functional_only"
    assert report["qualification_evidence"] is False
    assert report["run_status"] == "functional_only"
    assert report["topology"] == "sqlite_single"
    classification = _capacity_classification_mapping(report)
    assert classification["representative_linux_hardware"] is False
    assert classification["representative_environment"] is False
    assert classification["postgresql_service_observed"] is False
    assert classification["database_environment_present"] is False
    assert classification["clean_commit_identity"] is False
    assert classification["binary_identity_recorded"] is True
    assert set(cast("list[str]", classification["classification_codes"])) >= {
        "representative_linux_hardware_unavailable",
        "postgresql_service_not_observed",
        "database_environment_missing",
        "clean_commit_identity_unavailable",
    }
    matrix = cast("list[dict[str, scale.JsonValue]]", report["matrix"])
    assert len(matrix) == 51
    assert {cell["disposition"] for cell in matrix} == {"blocked"}
    assert {cell["status_category"] for cell in matrix} == {
        "representative_linux_hardware_unavailable"
    }
    scenarios = cast("list[dict[str, scale.JsonValue]]", report["scenarios"])
    assert len(scenarios) == 6
    for scenario in scenarios:
        assert scenario["status"] == "pass"
        assert scenario["capacity_fact"] is None
        assert scenario["capacity_fact_withheld"] is True
        assert scenario["withheld_code"] == "functional_only_is_not_qualification"
        assert f"{scenario['scenario_id']}.capacity_fact" in cast(
            "list[str]", scenario["unmeasured_surfaces"]
        )
    assert {
        f"{scenario_id}.capacity_fact"
        for scenario_id in scale.CAPACITY_AUDIT_SCENARIO_IDS
    } <= set(cast("list[str]", report["unmeasured_surfaces"]))
    assert "postgresql://" not in written
    assert "eggpool?sslmode" not in written


def test_capacity_audit_representative_cli_records_measured_facts(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(True))
    monkeypatch.setattr(
        scale,
        "_repository_facts",
        lambda: {"commit": "a" * 40, "working_tree_dirty": False},
    )
    endpoint = scale._parse_postgres_url(
        "postgresql://qscalefunctional@localhost/eggpool?sslmode=require"
    )
    preflight = scale._PostgresPreflight(
        endpoint=endpoint,
        service_version="16.16",
        service_probe_status="pass",
        service_probe_category=None,
        tls_mode="require",
        socket_class="tcp",
        pool_single=16,
        pool_multi=16,
    )
    monkeypatch.setattr(
        scale, "_postgres_preflight", lambda *_args, **_kwargs: preflight
    )
    monkeypatch.setenv(
        scale.FUNCTIONAL_DATABASE_URL_ENV,
        "postgresql://qscalefunctional@localhost/eggpool?sslmode=require",
    )
    captured_matrix: dict[str, object] = {}
    captured_scenarios: dict[str, object] = {}

    def fake_matrix(
        *,
        binary: Path,
        endpoint: scale._PostgresEndpoint,
        stabilization_seconds: float,
    ) -> list[dict[str, scale.JsonValue]]:
        del binary
        captured_matrix["endpoint"] = endpoint
        captured_matrix["stabilization_seconds"] = stabilization_seconds
        return scale.generate_matrix(
            _inspect_all(),
            run_id="abcdef0123456789",
            disposition="pass",
            status_category="finite_load_cell_passed",
            stabilization_seconds=stabilization_seconds,
        )

    def fake_scenarios(
        *,
        binary: Path,
        topology_key: str,
        endpoint: scale._PostgresEndpoint | None,
        representative_environment: bool,
        stabilization_seconds: float,
    ) -> list[dict[str, scale.JsonValue]]:
        del binary, stabilization_seconds
        captured_scenarios["topology_key"] = topology_key
        captured_scenarios["endpoint"] = endpoint
        captured_scenarios["representative_environment"] = representative_environment
        return _capacity_scenario_entries(representative=True)

    monkeypatch.setattr(scale, "_capacity_execute_matrix", fake_matrix)
    monkeypatch.setattr(scale, "_run_capacity_scenarios", fake_scenarios)
    output = tmp_path / "representative-capacity.json"

    exit_code = scale.main(
        [
            "--capacity-audit",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--stabilization-seconds",
            "2",
            "--output",
            str(output),
        ]
    )

    assert exit_code == 0
    assert captured_matrix["endpoint"] is endpoint
    assert captured_matrix["stabilization_seconds"] == 2.0
    assert captured_scenarios["topology_key"] == "postgres_multi"
    assert captured_scenarios["endpoint"] is endpoint
    assert captured_scenarios["representative_environment"] is True
    written = output.read_text(encoding="utf-8")
    report = cast("dict[str, scale.JsonValue]", json.loads(written))
    scale.validate_capacity_audit_report(report)
    assert report["evidence_class"] == "qualification_evidence"
    assert report["qualification_evidence"] is True
    assert report["run_status"] == "pass"
    assert report["topology"] == "postgres_multi"
    classification = _capacity_classification_mapping(report)
    assert classification == {
        "representative_linux_hardware": True,
        "postgresql_service_observed": True,
        "database_environment_present": True,
        "clean_commit_identity": True,
        "binary_identity_recorded": True,
        "representative_environment": True,
        "classification_codes": [],
    }
    scenarios = cast("list[dict[str, scale.JsonValue]]", report["scenarios"])
    assert len(scenarios) == 6
    for scenario in scenarios:
        assert scenario["status"] == "pass"
        assert scenario["capacity_fact_withheld"] is False
        assert scenario["withheld_code"] is None
        fact = _capacity_first_fact(scenario)
        assert fact["measured"] is True
        assert fact["correctness_gate"] == "pass"
        assert "capacity_fact" not in " ".join(
            cast("list[str]", scenario["unmeasured_surfaces"])
        )
    summary = cast("dict[str, object]", report["execution_summary"])
    assert summary["scenario_count"] == 6
    assert summary["passed_scenarios"] == 6
    assert summary["matrix_cell_count"] == 51
    assert summary["matrix_disposition_counts"] == {"pass": 51}
    assert "postgresql://" not in written
    assert "qscalefunctional" not in written


def test_capacity_report_defaults_are_blocked_when_unexecuted(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(False))
    monkeypatch.setattr(
        scale,
        "_repository_facts",
        lambda: {"commit": "unavailable", "working_tree_dirty": True},
    )

    report = scale.build_capacity_audit_report(binary=None, stabilization_seconds=1.0)

    scale.validate_capacity_audit_report(report)
    assert report["evidence_class"] == "functional_only"
    assert report["qualification_evidence"] is False
    assert report["run_status"] == "blocked"
    scenarios = cast("list[dict[str, scale.JsonValue]]", report["scenarios"])
    assert len(scenarios) == 6
    for scenario in scenarios:
        assert scenario["status"] == "blocked"
        assert scenario["capacity_fact"] is None
        assert scenario["withheld_code"] == (
            "representative_linux_hardware_unavailable"
        )
        assert f"{scenario['scenario_id']}.capacity_fact" in cast(
            "list[str]", scenario["unmeasured_surfaces"]
        )


def test_capacity_host_representative_without_postgresql_is_qualification_failed(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(True))
    monkeypatch.setattr(
        scale,
        "_repository_facts",
        lambda: {"commit": "a" * 40, "working_tree_dirty": False},
    )

    report = scale.build_capacity_audit_report(
        binary=_stub_binary(tmp_path),
        stabilization_seconds=1.0,
        database_url_present=False,
        scenarios=_capacity_scenario_entries(representative=False),
        matrix_cells=scale.generate_matrix(
            _inspect_all(),
            run_id="abcdef0123456789",
            disposition="not_run",
            status_category="capacity_matrix_not_executed",
            stabilization_seconds=1.0,
        ),
        topology="sqlite_single",
    )

    scale.validate_capacity_audit_report(report)
    classification = _capacity_classification_mapping(report)
    assert classification["representative_linux_hardware"] is True
    assert classification["postgresql_service_observed"] is False
    assert classification["database_environment_present"] is False
    assert classification["representative_environment"] is False
    assert set(cast("list[str]", classification["classification_codes"])) == {
        "postgresql_service_not_observed",
        "database_environment_missing",
    }
    assert report["run_status"] == "blocked"
    assert report["evidence_class"] == "qualification_failed"
    assert report["qualification_evidence"] is False


def test_capacity_audit_cleanup_failure_fails_closed_without_report(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(scale, "_host_facts", lambda: _host_facts(False))
    monkeypatch.setattr(
        scale,
        "_repository_facts",
        lambda: {"commit": "unavailable", "working_tree_dirty": True},
    )
    monkeypatch.delenv(scale.FUNCTIONAL_DATABASE_URL_ENV, raising=False)

    def fail_cleanup(**_kwargs: object) -> list[dict[str, scale.JsonValue]]:
        raise scale._CapacityCleanupError("capacity_child_cleanup_failed")

    monkeypatch.setattr(scale, "_run_capacity_scenarios", fail_cleanup)
    output = tmp_path / "cleanup-capacity.json"

    exit_code = scale.main(
        [
            "--capacity-audit",
            "--binary",
            str(_stub_binary(tmp_path)),
            "--stabilization-seconds",
            "1",
            "--output",
            str(output),
        ]
    )

    assert exit_code == 2
    assert not output.exists()
    assert "Capacity audit report was not published." in capsys.readouterr().err


def test_capacity_scenario_runner_records_bounded_failures(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def raise_provisioning(**_kwargs: object) -> scale._CapacityOutcome:
        raise scale.ProvisioningError("postgresql_service_unavailable")

    def raise_browser(**_kwargs: object) -> scale._CapacityOutcome:
        raise scale.BrowserFlowError("login_step_failed")

    def raise_timeout(**_kwargs: object) -> scale._CapacityOutcome:
        raise scale.RunnerTimeoutError("scenario_timeout")

    def raise_unknown_provisioning(**_kwargs: object) -> scale._CapacityOutcome:
        raise scale.ProvisioningError("unknown_provisioning_category")

    def return_pass(**_kwargs: object) -> scale._CapacityOutcome:
        return scale._capacity_outcome(
            audits={"capacity_checks": _capacity_pass_audit()},
            observations={"observed_checks": 1},
            workload={"workload": "capacity_audit"},
            metrics={"completed_requests": 8},
            window_seconds=1.0,
            pass_category="capacity_functional_check_passed",
        )

    runners: dict[str, Callable[..., scale._CapacityOutcome]] = {
        "admission_coordination": raise_provisioning,
        "settlement_topup_drain": raise_browser,
        "operator_billing_reads": raise_timeout,
        "public_surface_load": return_pass,
        "auth_throttle_hash": raise_unknown_provisioning,
        "financial_concurrency": return_pass,
    }
    for scenario_id, runner in runners.items():
        monkeypatch.setitem(scale.CAPACITY_SCENARIO_RUNNERS, scenario_id, runner)

    entries = scale._run_capacity_scenarios(
        binary=_stub_binary(tmp_path),
        topology_key="sqlite_single",
        endpoint=None,
        representative_environment=False,
        stabilization_seconds=1.0,
    )

    assert [entry["scenario_id"] for entry in entries] == list(
        scale.CAPACITY_AUDIT_SCENARIO_IDS
    )
    by_id = {cast("str", entry["scenario_id"]): entry for entry in entries}
    blocked = by_id["admission_coordination"]
    assert blocked["status"] == "blocked"
    assert blocked["status_category"] == "postgresql_service_unavailable"
    blocked_audit = cast("dict[str, dict[str, scale.JsonValue]]", blocked["audits"])[
        "scenario_execution"
    ]
    assert blocked_audit["status"] == "not_run"
    assert blocked_audit["observed_count"] is None
    assert blocked_audit["violation_count"] is None
    assert blocked_audit["category"] == "postgresql_service_unavailable"
    assert by_id["settlement_topup_drain"]["status"] == "fail"
    assert by_id["settlement_topup_drain"]["status_category"] == "browser_flow_failed"
    assert by_id["operator_billing_reads"]["status"] == "fail"
    assert by_id["operator_billing_reads"]["status_category"] == "scenario_timeout"
    assert by_id["auth_throttle_hash"]["status"] == "fail"
    assert (
        by_id["auth_throttle_hash"]["status_category"]
        == "unknown_provisioning_category"
    )
    for scenario_id in ("public_surface_load", "financial_concurrency"):
        entry = by_id[scenario_id]
        assert entry["status"] == "pass"
        assert entry["capacity_fact"] is None
        assert entry["withheld_code"] == "functional_only_is_not_qualification"
        assert f"{scenario_id}.capacity_fact" in cast(
            "list[str]", entry["unmeasured_surfaces"]
        )
    for entry in entries:
        if entry["status"] in {"blocked", "fail"}:
            assert entry["capacity_fact"] is None
            assert f"{entry['scenario_id']}.capacity_fact" in cast(
                "list[str]", entry["unmeasured_surfaces"]
            )
    report = _capacity_report(
        monkeypatch,
        tmp_path,
        representative=False,
        scenarios=entries,
    )
    scale.validate_capacity_audit_report(report)
    assert report["evidence_class"] == "functional_only"
    assert report["qualification_evidence"] is False
    assert report["run_status"] == "fail"
    summary = cast("dict[str, object]", report["execution_summary"])
    assert summary["failed_scenarios"] == 3
    assert summary["blocked_scenarios"] == 1
    assert summary["passed_scenarios"] == 2


def test_capacity_scenarios_propagate_cleanup_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def raise_cleanup(**_kwargs: object) -> scale._CapacityOutcome:
        raise scale._CapacityCleanupError("capacity_child_cleanup_failed")

    monkeypatch.setitem(
        scale.CAPACITY_SCENARIO_RUNNERS, "admission_coordination", raise_cleanup
    )

    with pytest.raises(scale._CapacityCleanupError):
        scale._run_capacity_scenarios(
            binary=_stub_binary(tmp_path),
            topology_key="sqlite_single",
            endpoint=None,
            representative_environment=False,
            stabilization_seconds=1.0,
        )


def test_capacity_matrix_execution_passes_endpoint_only_to_postgresql_cells(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    postgres_endpoint = scale._parse_postgres_url(
        "postgresql://qscale@localhost/eggpool?sslmode=require"
    )
    seen: list[tuple[str, object]] = []

    def fake_execute(
        template: dict[str, scale.JsonValue],
        topology: scale.TopologySpec,
        fixture: scale.FixtureInfo,
        *,
        binary: Path,
        endpoint: object,
        stabilization_seconds: float,
    ) -> tuple[dict[str, scale.JsonValue], bool]:
        del fixture, binary, stabilization_seconds
        executed = cast("dict[str, scale.JsonValue]", json.loads(json.dumps(template)))
        executed["disposition"] = "pass"
        executed["status_category"] = "finite_load_cell_passed"
        seen.append((topology.key, endpoint))
        return executed, False

    monkeypatch.setattr(scale, "_execute_cell", fake_execute)

    cells = scale._capacity_execute_matrix(
        binary=_stub_binary(tmp_path),
        endpoint=postgres_endpoint,
        stabilization_seconds=1.0,
    )

    assert len(cells) == 51
    assert {cell["disposition"] for cell in cells} == {"pass"}
    assert len(seen) == 51
    for topology_key, endpoint in seen:
        if topology_key == "sqlite_single":
            assert endpoint is None
        else:
            assert endpoint is postgres_endpoint
    assert {cell["topology"] for cell in cells} == set(scale.TOPOLOGY_KEYS)


def test_capacity_matrix_execution_marks_remaining_cells_after_failure(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    postgres_endpoint = scale._parse_postgres_url(
        "postgresql://qscale@localhost/eggpool?sslmode=require"
    )
    calls = 0

    def fake_execute(
        template: dict[str, scale.JsonValue],
        topology: scale.TopologySpec,
        fixture: scale.FixtureInfo,
        *,
        binary: Path,
        endpoint: object,
        stabilization_seconds: float,
    ) -> tuple[dict[str, scale.JsonValue], bool]:
        nonlocal calls
        del topology, fixture, binary, endpoint, stabilization_seconds
        calls += 1
        executed = cast("dict[str, scale.JsonValue]", json.loads(json.dumps(template)))
        if calls == 3:
            executed["disposition"] = "fail"
            executed["status_category"] = "finite_load_cell_failed"
            return executed, True
        executed["disposition"] = "pass"
        executed["status_category"] = "finite_load_cell_passed"
        return executed, False

    monkeypatch.setattr(scale, "_execute_cell", fake_execute)

    cells = scale._capacity_execute_matrix(
        binary=_stub_binary(tmp_path),
        endpoint=postgres_endpoint,
        stabilization_seconds=1.0,
    )

    assert calls == 3
    assert [cell["disposition"] for cell in cells[:3]] == ["pass", "pass", "fail"]
    for cell in cells[3:]:
        assert cell["disposition"] == "not_run"
        assert cell["status_category"] == "stopped_after_earlier_cell_failure"


def test_capacity_report_rejects_forged_or_inconsistent_fields(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    def _mutate_schema(report: dict[str, scale.JsonValue]) -> None:
        report["schema_version"] = "qualification-public-production-capacity.v2"

    def _mutate_run_mode(report: dict[str, scale.JsonValue]) -> None:
        report["run_mode"] = "matrix_generation"

    def _mutate_missing_required(report: dict[str, scale.JsonValue]) -> None:
        del report["classification"]

    def _mutate_classification(report: dict[str, scale.JsonValue]) -> None:
        _capacity_classification_mapping(report)["representative_environment"] = True

    def _mutate_host_flag(report: dict[str, scale.JsonValue]) -> None:
        _capacity_host_mapping(report)["representative_linux_hardware_available"] = True

    def _mutate_evidence_class(report: dict[str, scale.JsonValue]) -> None:
        report["evidence_class"] = "qualification_evidence"

    def _mutate_qualification(report: dict[str, scale.JsonValue]) -> None:
        report["qualification_evidence"] = True

    def _mutate_run_status(report: dict[str, scale.JsonValue]) -> None:
        report["run_status"] = "pass"

    def _mutate_summary(report: dict[str, scale.JsonValue]) -> None:
        summary = cast("dict[str, scale.JsonValue]", report["execution_summary"])
        summary["scenario_count"] = 99

    def _mutate_topology(report: dict[str, scale.JsonValue]) -> None:
        report["topology"] = "bogus_topology"

    def _mutate_fixture_sha(report: dict[str, scale.JsonValue]) -> None:
        fixtures = cast("dict[str, dict[str, scale.JsonValue]]", report["fixtures"])
        fixtures["sqlite_single"]["sha256"] = "short"

    def _mutate_inputs(report: dict[str, scale.JsonValue]) -> None:
        inputs = cast("dict[str, dict[str, scale.JsonValue]]", report["inputs"])
        inputs["database_environment"]["present"] = "yes"

    def _mutate_functional_fact(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        scenario["capacity_fact"] = {"measured": True}

    def _mutate_withheld_code(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        scenario["withheld_code"] = None

    def _mutate_missing_unmeasured(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        scenario["unmeasured_surfaces"] = []
        report["unmeasured_surfaces"] = []

    def _mutate_oversized_observation(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        observations = cast("dict[str, scale.JsonValue]", scenario["observations"])
        observations["detail_text"] = "x" * 1024

    def _mutate_scenario_id(report: dict[str, scale.JsonValue]) -> None:
        _capacity_first_scenario(report)["scenario_id"] = "unknown_scenario"

    def _mutate_duplicate_scenario(report: dict[str, scale.JsonValue]) -> None:
        scenarios = cast("list[dict[str, scale.JsonValue]]", report["scenarios"])
        scenarios[1]["scenario_id"] = scenarios[0]["scenario_id"]

    def _mutate_missing_scenario(report: dict[str, scale.JsonValue]) -> None:
        scenarios = cast("list[dict[str, scale.JsonValue]]", report["scenarios"])
        scenarios.pop()

    def _mutate_audit_status(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        audits = cast("dict[str, dict[str, scale.JsonValue]]", scenario["audits"])
        audits["capacity_checks"]["status"] = "bogus"

    def _mutate_failed_audit_on_pass(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        audits = cast("dict[str, dict[str, scale.JsonValue]]", scenario["audits"])
        audits["capacity_checks"] = _capacity_fail_audit()

    def _mutate_unmeasured_name(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        cast("list[str]", scenario["unmeasured_surfaces"]).append("bad")

    def _mutate_scenario_status(report: dict[str, scale.JsonValue]) -> None:
        _capacity_first_scenario(report)["status"] = "bogus"

    def _mutate_scenario_surface(report: dict[str, scale.JsonValue]) -> None:
        _capacity_first_scenario(report)["surface"] = "wrong_surface"

    cases: list[tuple[Callable[[dict[str, scale.JsonValue]], None], str]] = [
        (_mutate_schema, "capacity_report_schema_invalid"),
        (_mutate_run_mode, "capacity_report_run_mode_invalid"),
        (_mutate_missing_required, "capacity_report_schema_incomplete"),
        (_mutate_classification, "capacity_report_classification_invalid"),
        (_mutate_host_flag, "capacity_report_host_facts_invalid"),
        (_mutate_evidence_class, "capacity_report_evidence_class_invalid"),
        (_mutate_qualification, "capacity_report_qualification_invalid"),
        (_mutate_run_status, "capacity_report_run_status_invalid"),
        (_mutate_summary, "capacity_report_summary_invalid"),
        (_mutate_topology, "capacity_report_topology_invalid"),
        (_mutate_fixture_sha, "capacity_report_fixture_invalid"),
        (_mutate_inputs, "capacity_report_inputs_invalid"),
        (_mutate_functional_fact, "capacity_report_capacity_fact_invalid"),
        (_mutate_withheld_code, "capacity_report_capacity_fact_invalid"),
        (_mutate_missing_unmeasured, "capacity_report_unmeasured_surface_missing"),
        (_mutate_oversized_observation, "capacity_report_observations_invalid"),
        (_mutate_scenario_id, "capacity_report_scenario_invalid"),
        (_mutate_duplicate_scenario, "capacity_report_scenario_invalid"),
        (_mutate_missing_scenario, "capacity_report_scenario_set_incomplete"),
        (_mutate_audit_status, "capacity_report_audits_invalid"),
        (_mutate_failed_audit_on_pass, "capacity_report_correctness_gate_invalid"),
        (_mutate_unmeasured_name, "capacity_report_unmeasured_invalid"),
        (_mutate_scenario_status, "capacity_report_scenario_invalid"),
        (_mutate_scenario_surface, "capacity_report_scenario_invalid"),
    ]
    for mutate, expected in cases:
        report = _capacity_report(monkeypatch, tmp_path, representative=False)
        mutate(report)
        with pytest.raises(scale.SanitizationFailureError) as excinfo:
            scale.validate_capacity_audit_report(report)
        assert str(excinfo.value) == expected


def test_capacity_report_rejects_invalid_representative_facts(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    cases: list[tuple[Callable[[dict[str, scale.JsonValue]], None], str]] = []

    def add_metric_case(name: str, value: scale.JsonValue, expected: str) -> None:
        def mutate(report: dict[str, scale.JsonValue]) -> None:
            _capacity_first_metrics(_capacity_first_scenario(report))[name] = value

        cases.append((mutate, expected))

    add_metric_case("unknown_metric", 1, "capacity_report_capacity_fact_invalid")
    add_metric_case(
        "completed_requests", float("nan"), "capacity_report_capacity_fact_invalid"
    )
    add_metric_case("completed_requests", True, "capacity_report_capacity_fact_invalid")
    add_metric_case("completed_requests", 1e13, "capacity_report_capacity_fact_invalid")
    add_metric_case(
        "completed_requests", None, "capacity_report_unmeasured_surface_missing"
    )

    def mutate_window_negative(report: dict[str, scale.JsonValue]) -> None:
        fact = _capacity_first_fact(_capacity_first_scenario(report))
        fact["window_seconds"] = -1.0

    def mutate_window_missing(report: dict[str, scale.JsonValue]) -> None:
        fact = _capacity_first_fact(_capacity_first_scenario(report))
        fact["window_seconds"] = None

    def mutate_workload_empty(report: dict[str, scale.JsonValue]) -> None:
        fact = _capacity_first_fact(_capacity_first_scenario(report))
        fact["workload"] = {}

    def mutate_measured_false(report: dict[str, scale.JsonValue]) -> None:
        fact = _capacity_first_fact(_capacity_first_scenario(report))
        fact["measured"] = False

    def mutate_gate_fail(report: dict[str, scale.JsonValue]) -> None:
        fact = _capacity_first_fact(_capacity_first_scenario(report))
        fact["correctness_gate"] = "fail"

    def mutate_withheld_true(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        scenario["capacity_fact_withheld"] = True

    def mutate_failed_audit_pass(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        audits = cast("dict[str, dict[str, scale.JsonValue]]", scenario["audits"])
        audits["capacity_checks"] = _capacity_fail_audit()

    def mutate_fail_with_fact(report: dict[str, scale.JsonValue]) -> None:
        scenario = _capacity_first_scenario(report)
        scenario["status"] = "fail"
        scenario["capacity_fact_withheld"] = True
        scenario["withheld_code"] = "correctness_audit_failed"

    cases.extend(
        [
            (mutate_window_negative, "capacity_report_capacity_fact_invalid"),
            (mutate_window_missing, "capacity_report_unmeasured_surface_missing"),
            (mutate_workload_empty, "capacity_report_workload_invalid"),
            (mutate_measured_false, "capacity_report_capacity_fact_invalid"),
            (mutate_gate_fail, "capacity_report_capacity_fact_invalid"),
            (mutate_withheld_true, "capacity_report_capacity_fact_invalid"),
            (mutate_failed_audit_pass, "capacity_report_correctness_gate_invalid"),
            (mutate_fail_with_fact, "capacity_report_capacity_fact_invalid"),
        ]
    )
    for mutate, expected in cases:
        report = _capacity_report(monkeypatch, tmp_path, representative=True)
        mutate(report)
        with pytest.raises(scale.SanitizationFailureError) as excinfo:
            scale.validate_capacity_audit_report(report)
        assert str(excinfo.value) == expected


def test_capacity_scenario_entry_enforces_audit_gate_and_validation() -> None:
    failed_entry, failed_unmeasured = _capacity_scenario_call(
        audits={"fairness": _capacity_fail_audit()},
        representative=True,
    )
    assert failed_entry["status"] == "fail"
    assert failed_entry["status_category"] == "correctness_audit_failed_fairness"
    assert failed_entry["withheld_code"] == "correctness_audit_failed"
    assert failed_entry["capacity_fact"] is None
    assert failed_entry["capacity_fact_withheld"] is True
    assert "admission_coordination.capacity_fact" in failed_unmeasured
    assert failed_entry["unmeasured_surfaces"] == failed_unmeasured

    functional_entry, functional_unmeasured = _capacity_scenario_call(
        metrics={"completed_requests": 8, "query_count": None},
        representative=False,
    )
    assert functional_entry["status"] == "pass"
    assert functional_entry["withheld_code"] == "functional_only_is_not_qualification"
    assert functional_entry["capacity_fact"] is None
    assert functional_entry["capacity_fact_withheld"] is True
    assert "admission_coordination.capacity_fact" in functional_unmeasured
    assert "admission_coordination.query_count" in functional_unmeasured

    invalid_calls: list[
        tuple[Callable[[], tuple[dict[str, scale.JsonValue], list[str]]], str]
    ] = [
        (
            lambda: _capacity_scenario_call(
                audits={"capacity_checks": _capacity_not_run_audit()}
            ),
            "passing_capacity_scenario_requires_passing_audit",
        ),
        (
            lambda: _capacity_scenario_call(metrics={}),
            "capacity_metrics_missing",
        ),
        (
            lambda: _capacity_scenario_call(metrics={"completed_requests": None}),
            "capacity_metrics_missing",
        ),
        (
            lambda: _capacity_scenario_call(metrics={"unknown_metric": 1}),
            "capacity_metric_key_invalid",
        ),
        (
            lambda: _capacity_scenario_call(
                metrics={"completed_requests": float("nan")}
            ),
            "capacity_metric_value_invalid",
        ),
        (
            lambda: _capacity_scenario_call(metrics={"completed_requests": True}),
            "capacity_metric_value_invalid",
        ),
        (
            lambda: _capacity_scenario_call(metrics={"completed_requests": 1e13}),
            "capacity_metric_value_invalid",
        ),
        (
            lambda: _capacity_scenario_call(workload={}),
            "capacity_workload_missing",
        ),
        (
            lambda: _capacity_scenario_call(window_seconds=-1.0),
            "capacity_window_invalid",
        ),
        (
            lambda: _capacity_scenario_call(unmeasured_surfaces=("bad",)),
            "capacity_unmeasured_name_invalid",
        ),
        (
            lambda: _capacity_scenario_call(status="bogus"),
            "capacity_scenario_status_invalid",
        ),
        (
            lambda: _capacity_scenario_call(
                audits={"capacity_checks": {"status": "bogus"}}
            ),
            "capacity_audit_status_invalid",
        ),
    ]
    for call, expected in invalid_calls:
        with pytest.raises(ValueError) as excinfo:
            call()
        assert str(excinfo.value) == expected


def test_capacity_report_sanitizer_removes_sensitive_keys_and_values(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    report = _capacity_report(monkeypatch, tmp_path, representative=False)
    scenario = _capacity_first_scenario(report)
    observations = cast("dict[str, scale.JsonValue]", scenario["observations"])
    observations["authorization"] = "Bearer epk1_abcdef0123456789"
    observations["client_url"] = "postgresql://qscale:secret@127.0.0.1:5432/eggpool"
    observations["reason"] = "api_key=supersecret"
    observations["detail_text"] = (
        "Bearer epk1_abcdef0123456789 api_key=supersecret "
        "postgresql://qscale:secret@127.0.0.1:5432/eggpool"
    )

    safe = scale._sanitize_capacity_audit_report(report)

    safe_scenario = _capacity_first_scenario(safe)
    safe_observations = cast(
        "dict[str, scale.JsonValue]", safe_scenario["observations"]
    )
    assert set(safe_observations) == {"observed_checks", "detail_text"}
    detail = cast("str", safe_observations["detail_text"])
    assert "epk1_" not in detail
    assert "supersecret" not in detail
    assert "postgresql://" not in detail
    assert "qscale" not in detail
    assert "127.0.0.1" not in detail
    serialized = json.dumps(safe)
    assert "postgresql://" not in serialized
    assert "epk1_" not in serialized
    assert "supersecret" not in serialized
    assert safe["evidence_class"] == "functional_only"
    assert safe["qualification_evidence"] is False
    assert _capacity_classification_mapping(
        cast("dict[str, scale.JsonValue]", safe)
    ) == _capacity_classification_mapping(report)

    output = tmp_path / "sanitized-capacity.json"
    scale.write_report(output, report)
    written = output.read_text(encoding="utf-8")
    assert "postgresql://" not in written
    assert "epk1_" not in written
    assert "supersecret" not in written
    scale.validate_capacity_audit_report(
        cast("dict[str, scale.JsonValue]", json.loads(written))
    )


def test_capacity_scenario_functional_report_uses_local_sqlite_audits(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    database = _sqlite_audit_database(tmp_path / "capacity-valid.sqlite3")
    audits = scale._run_audits(database, _sqlite_audit_context())
    assert isinstance(audits["ledger_postings"], dict)
    scenario_audits = {
        name: cast("dict[str, scale.JsonValue]", entry)
        for name, entry in audits.items()
    }
    assert all(
        audit["status"] in {"pass", "not_run"} for audit in scenario_audits.values()
    )
    entries: list[dict[str, scale.JsonValue]] = []
    for spec in scale.CAPACITY_SCENARIO_SPECS:
        entry, _ = scale._capacity_scenario_entry(
            spec,
            topology="sqlite_single",
            status="pass",
            status_category="capacity_functional_check_passed",
            audits=scenario_audits,
            observations={"observed_checks": len(scenario_audits)},
            workload={"workload": "capacity_functional_check", "per_node_total": 2},
            window_seconds=1.0,
            metrics={"completed_requests": 4, "error_count": 0},
            representative_environment=False,
        )
        entries.append(entry)
    report = _capacity_report(
        monkeypatch,
        tmp_path,
        representative=False,
        scenarios=entries,
    )
    scale.validate_capacity_audit_report(report)
    assert report["evidence_class"] == "functional_only"
    assert report["qualification_evidence"] is False
    assert report["run_status"] == "functional_only"
    for scenario in cast("list[dict[str, scale.JsonValue]]", report["scenarios"]):
        assert scenario["status"] == "pass"
        assert scenario["topology"] == "sqlite_single"
        assert scenario["capacity_fact"] is None
        assert scenario["withheld_code"] == "functional_only_is_not_qualification"

    fault_database = _sqlite_audit_database(
        tmp_path / "capacity-fault.sqlite3", fault="pending_request"
    )
    fault_audits = scale._run_audits(fault_database, _sqlite_audit_context())
    fault_mapping = {
        name: cast("dict[str, scale.JsonValue]", entry)
        for name, entry in fault_audits.items()
    }
    assert fault_mapping["pending_requests"]["status"] == "fail"
    fault_entries: list[dict[str, scale.JsonValue]] = []
    for spec in scale.CAPACITY_SCENARIO_SPECS:
        entry, _ = scale._capacity_scenario_entry(
            spec,
            topology="sqlite_single",
            status="pass",
            status_category="capacity_functional_check_passed",
            audits=fault_mapping,
            observations={"observed_checks": len(fault_mapping)},
            workload={"workload": "capacity_functional_check", "per_node_total": 2},
            window_seconds=1.0,
            metrics={"completed_requests": 4, "error_count": 0},
            representative_environment=False,
        )
        assert entry["status"] == "fail"
        assert entry["capacity_fact"] is None
        assert entry["capacity_fact_withheld"] is True
        assert entry["withheld_code"] == "correctness_audit_failed"
        assert f"{spec.scenario_id}.capacity_fact" in cast(
            "list[str]", entry["unmeasured_surfaces"]
        )
        fault_entries.append(entry)
    fault_report = _capacity_report(
        monkeypatch,
        tmp_path,
        representative=False,
        scenarios=fault_entries,
    )
    scale.validate_capacity_audit_report(fault_report)
    assert fault_report["run_status"] == "fail"
    assert fault_report["evidence_class"] == "functional_only"
    assert fault_report["qualification_evidence"] is False
