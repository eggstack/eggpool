"""Hardware-independent contracts for the non-shipping public-scale runner."""

from __future__ import annotations

import json
import os
import select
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
        fixture, node, provider_port=43123, database_path=database_path
    )
    parsed = scale.tomllib.loads(rendered)

    assert parsed["server"]["port"] == node.listen_port
    assert parsed["registration"]["base_url"] == f"http://127.0.0.1:{node.listen_port}"
    assert parsed["providers"]["fixture"]["base_url"] == "http://127.0.0.1:43123"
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


def test_report_sanitizer_bounds_strings_items_depth_and_sensitive_addresses() -> None:
    text = (
        "postgresql://name:secret@db.example.test:5432/db "
        "https://user:pass@host.example.test/path "
        "192.0.2.40:8443 prompt=private body:payload " + "x" * 900
    )
    deep: dict[str, object] = {"leaf": "hidden"}
    for index in range(8):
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
    for _ in range(6):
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
