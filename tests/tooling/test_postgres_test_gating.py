"""Guard explicit PostgreSQL test gating and CI selection."""

from __future__ import annotations

import re
import shlex
from pathlib import Path

import pytest

ROOT = Path(__file__).parents[2]
POSTGRES_URL_ENV = "EGGPOOL_TEST_POSTGRES_URL"
WORKFLOW_PATH = ROOT / ".github/workflows/ci.yml"

POSTGRES_GATE_TESTS = {
    "rust/tests/persistence_contract.rs": ("postgres_contract_suite_runs_every_case",),
    "rust/tests/postgres_read_compatibility.rs": (
        "postgres_read_paths_match_sqlite_semantics",
    ),
    "rust/tests/postgres_concurrency.rs": (
        "postgres_concurrency_budget_hold_release",
        "postgres_concurrency_expired_budget_holds",
        "postgres_concurrency_admission_split",
        "postgres_concurrency_ledger_postings",
        "postgres_concurrency_credit_replay_conflict",
        "postgres_concurrency_plan_period_uniqueness",
        "postgres_concurrency_settlement_finalization",
        "postgres_concurrency_crash_split_release",
        "postgres_concurrency_reservation_state_guard",
        "postgres_concurrency_generated_ids",
        "postgres_concurrency_transaction_cancellation",
        "postgres_concurrency_checked_locking_primitives",
        "postgres_concurrency_duplicate_publication",
        "postgres_concurrency_concurrent_diagnostic_refresh",
        "postgres_concurrency_guarded_financial_transactions",
        "postgres_concurrency_serialized_command_retry",
    ),
    "rust/tests/multi_instance.rs": (
        "two_nodes_serve_inference_and_sse_over_one_postgres_schema",
        "shared_admission_fairness_is_enforced_across_nodes",
        "shared_global_admission_fairness_is_enforced_across_nodes",
        "shared_public_raw_body_budget_is_enforced_across_nodes",
        "shared_hard_quota_reservation_refuses_other_node_and_reclaims",
        "shared_capacity_permit_limits_upstream_submissions_across_nodes",
        "queued_capacity_request_holds_no_shared_permit_and_expires_without_submission",
        "cancelled_stream_releases_its_shared_capacity_permit",
        "held_request_renews_its_shared_capacity_permit",
        "killed_node_stops_counting_after_lease_expiry_and_survivor_admits",
        "shared_capacity_fails_closed_during_database_outage",
        "shared_member_token_rate_is_enforced_across_nodes",
        "shared_login_failure_throttle_refuses_other_node",
        "cross_node_browser_session_and_admin_csrf",
        "shared_registration_throttle_refuses_other_node",
        "shared_login_throttle_scopes_account_and_ip_across_nodes",
        "shared_personal_token_throttle_refuses_other_node",
        "shared_key_auth_skips_personal_token_throttle_without_a_live_node_lease",
        "db_outage_fails_closed_and_recovers_without_sqlite_fallback",
        "node_kill_expires_node_lease_reclaims_quota_and_fails_over_leader",
        "leader_lease_loss_during_callback_fences_the_stale_effect",
        "member_personal_upstream_self_service_refuses_in_multi_mode",
        "multi_mode_operator_upstream_http_and_cli_mutations_remain_available",
    ),
    "rust/src/coordination/postgres_tests.rs": (
        "postgres_coordination_fixture_uses_a_disposable_schema",
        "postgres_coordination_concurrent_admission_remains_available",
    ),
    "rust/tests/schema_manifest_postgres.rs": (
        "postgres_schema_manifest_matches_migrated_baseline",
        "postgres_schema_manifest_detects_live_drift",
    ),
    "rust/src/task_supervisor.rs": (
        "postgres_maintenance_fixture_uses_a_disposable_schema_and_unique_url_env",
        "postgres_leader_renewal_fixture_uses_a_disposable_schema_and_unique_url_env",
    ),
    "rust/src/db/postgres.rs": (
        "postgres_pool_capacity_invariant_holds_under_churn",
        "postgres_statement_cache_follows_slot_lifecycle",
    ),
}

POSTGRES_MIGRATION_GATE_TESTS = (
    "postgres_empty_to_head_migrates_once_then_noops",
    "postgres_existing_v87_upgrades_through_v92",
    "postgres_version_ahead_is_refused",
    "postgres_concurrent_migrators_serialize",
    "postgres_baseline_failure_rolls_back",
    "postgres_coordination_failure_rolls_back_v88_only",
    "postgres_ledger_name_mismatch_is_refused",
)

POSTGRES_HELPERS_BY_FILE = {
    "rust/tests/persistence_contract.rs": ("postgres_contract_case_worker",),
    "rust/tests/postgres_read_compatibility.rs": ("postgres_read_compat_case_worker",),
    "rust/tests/postgres_concurrency.rs": ("postgres_concurrency_case_worker",),
    "rust/src/coordination/postgres_tests.rs": (
        "postgres_coordination_child_checks",
        "postgres_coordination_concurrent_admission_child",
    ),
    "rust/src/task_supervisor.rs": (
        "postgres_maintenance_child_checks",
        "postgres_leader_renewal_child_checks",
    ),
    "rust/tests/postgres_migrations.rs": (
        "postgres_migrations_case_worker",
        "postgres_migrations_case_cleanup",
    ),
    "rust/tests/schema_manifest_postgres.rs": (
        "postgres_schema_manifest_case_worker",
        "postgres_schema_manifest_case_cleanup",
    ),
}

# Keep this exact-name list mirrored by the PostgreSQL job's `--skip` arguments.
POSTGRES_HELPER_TESTS = tuple(
    helper for helpers in POSTGRES_HELPERS_BY_FILE.values() for helper in helpers
)

URL_ABSENT_RETURN_PATTERNS = (
    re.compile(
        r"(?is)\blet\s+Ok\([^)]*\)\s*=\s*(?:std::)?env::var\("
        r"\s*[\"']EGGPOOL_TEST_POSTGRES_URL[\"']\s*\)\s*else\s*"
        r"\{[^}]*\breturn(?:\s+None)?\s*;"
    ),
    re.compile(
        r"(?is)(?:eprintln!|println!)\s*\([^;]*(?:skipping|skip)[^;]*"
        r"(?:EGGPOOL_TEST_POSTGRES_URL|POSTGRES_URL_ENV)[^;]*\);"
        r"\s*return(?:\s+None)?\s*;"
    ),
    re.compile(
        r"(?is)match\s+(?:std::)?env::var\([^)]*"
        r"(?:EGGPOOL_TEST_POSTGRES_URL|POSTGRES_URL_ENV)[^)]*\)\s*\{"
        r".{0,900}?\breturn(?:\s+None)?\s*;"
    ),
    re.compile(
        r"(?is)\bif\s+(?:std::)?env::var\(\s*[\"']EGGPOOL_TEST_POSTGRES_URL[\"']"
        r"\s*\)\s*\.is_err\(\)\s*\{[^}]*\breturn(?:\s+None)?\s*;"
    ),
)


def _source(relative_path: str) -> str:
    return (ROOT / relative_path).read_text(encoding="utf-8")


def _assert_no_silent_url_return(source: str, source_name: str) -> None:
    for pattern in URL_ABSENT_RETURN_PATTERNS:
        assert not pattern.search(source), (
            f"{source_name} can return successfully when {POSTGRES_URL_ENV} is absent"
        )


def _assert_ignored_test(source: str, test_name: str) -> None:
    test = re.search(rf"(?m)^\s*(?:async\s+)?fn\s+{re.escape(test_name)}\s*\(", source)
    assert test, f"missing PostgreSQL test {test_name}"
    attributes = source[max(0, test.start() - 500) : test.start()]
    assert re.search(
        r'#\[ignore\s*=\s*"[^"\n]*EGGPOOL_TEST_POSTGRES_URL[^"\n]*"\]',
        attributes,
    ), f"{test_name} must be ignored with an EGGPOOL_TEST_POSTGRES_URL reason"


def _ignored_url_test_names(source: str) -> set[str]:
    names: set[str] = set()
    for match in re.finditer(
        r'#\[ignore\s*=\s*"[^"\n]*EGGPOOL_TEST_POSTGRES_URL[^"\n]*"\]', source
    ):
        tail = source[match.end() : match.end() + 500]
        function = re.search(r"\b(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(", tail)
        if function is not None:
            names.add(function.group(1))
    return names


def _inventory_names(relative_path: str) -> set[str]:
    return set(POSTGRES_GATE_TESTS.get(relative_path, ())) | set(
        POSTGRES_HELPERS_BY_FILE.get(relative_path, ())
    )


def _assert_gate_inventory_complete(sources: dict[str, str]) -> None:
    paths = sorted(set(POSTGRES_GATE_TESTS) | set(POSTGRES_HELPERS_BY_FILE))
    for relative_path in paths:
        source = sources.get(relative_path)
        if source is None:
            source = _source(relative_path)
        discovered = _ignored_url_test_names(source)
        expected = _inventory_names(relative_path)
        assert discovered == expected, (
            f"{relative_path} ignored URL-gated test inventory is incomplete: "
            f"missing={sorted(expected - discovered)} "
            f"unlisted={sorted(discovered - expected)}"
        )


def _assert_migration_tests_ignored(source: str) -> None:
    macro = re.search(
        r"(?s)macro_rules!\s+postgres_migration_test\s*\{(.*?)\n\s*\}",
        source,
    )
    assert macro, "missing PostgreSQL migration test macro"
    assert re.search(
        r'#\[ignore\s*=\s*"[^"\n]*EGGPOOL_TEST_POSTGRES_URL[^"\n]*"\]',
        macro.group(1),
    ), "migration parents must be ignored with an EGGPOOL_TEST_POSTGRES_URL reason"
    for name in POSTGRES_MIGRATION_GATE_TESTS:
        assert re.search(
            rf"postgres_migration_test!\s*\(\s*{re.escape(name)}\s*,",
            source,
        ), f"missing PostgreSQL migration parent {name}"
    invoked = set(
        re.findall(
            r"postgres_migration_test!\s*\(\s*([A-Za-z_][A-Za-z0-9_]*)\s*,",
            source,
        )
    )
    expected = set(POSTGRES_MIGRATION_GATE_TESTS)
    assert invoked == expected, (
        "PostgreSQL migration test inventory is incomplete: "
        f"missing={sorted(expected - invoked)} "
        f"unlisted={sorted(invoked - expected)}"
    )


def _run_commands(postgres_job: str) -> list[str]:
    return re.findall(r"(?m)^\s*- run:\s*(.+)$", postgres_job)


def _postgres_job(workflow: str) -> str:
    job = re.search(r"(?ms)^  postgres:\n(.*?)(?=^  [\w-]+:\n|\Z)", workflow)
    assert job, "CI workflow must define a PostgreSQL job"
    return job.group(1)


def _assert_job_has_url_and_nonempty_check(postgres_job: str) -> None:
    assert re.search(rf"(?m)^\s+{POSTGRES_URL_ENV}:\s*\S+", postgres_job), (
        f"PostgreSQL CI job must set {POSTGRES_URL_ENV}"
    )
    assert re.search(rf'test\s+-n\s+"\${POSTGRES_URL_ENV}"', postgres_job), (
        f"PostgreSQL CI job must fail when {POSTGRES_URL_ENV} is empty"
    )


def _assert_ignored_invocation(commands: list[str], selector: str) -> None:
    matching = [command for command in commands if selector in command]
    assert matching, f"CI is missing PostgreSQL parent selector {selector}"
    assert any(
        "--ignored" in command and "--test-threads=1" in command for command in matching
    ), f"CI selector {selector} must use --ignored and serial tests"


def _assert_helper_exclusions(commands: list[str], helpers: tuple[str, ...]) -> None:
    tokens = [shlex.split(command) for command in commands]
    for helper in helpers:
        assert any(
            token == "--skip"
            and index + 1 < len(command)
            and command[index + 1] == helper
            for command in tokens
            for index, token in enumerate(command)
        ), f"CI must exclude exact subprocess helper {helper} with --skip"


def _assert_subprocess_invocations_are_exact(sources: dict[str, str]) -> None:
    for relative_path in POSTGRES_HELPERS_BY_FILE:
        source = sources[relative_path]
        invocations = list(re.finditer(r"current_exe\(\)", source))
        assert invocations, f"{relative_path} must invoke its PostgreSQL child helper"
        for invocation in invocations:
            command = source[invocation.start() : invocation.start() + 1800]
            command = command.split(".output()", maxsplit=1)[0]
            assert '"--ignored"' in command and '"--exact"' in command, (
                f"{relative_path} must pass --ignored and --exact to its child helper"
            )


def _validate_fixture(source: str, workflow: str) -> None:
    _assert_no_silent_url_return(source, "fixture")
    _assert_ignored_test(source, "sample_parent")
    job = _postgres_job(workflow)
    _assert_job_has_url_and_nonempty_check(job)
    commands = _run_commands(job)
    _assert_ignored_invocation(commands, "--test sample")
    _assert_helper_exclusions(commands, ("sample_worker",))


def test_postgres_gates_and_ci_helpers_are_explicit() -> None:
    sources = {path: _source(path) for path in POSTGRES_GATE_TESTS}
    sources.update({path: _source(path) for path in POSTGRES_HELPERS_BY_FILE})
    for relative_path, source in sources.items():
        _assert_no_silent_url_return(source, relative_path)
    _assert_gate_inventory_complete(sources)

    for relative_path, test_names in POSTGRES_GATE_TESTS.items():
        for test_name in test_names:
            _assert_ignored_test(sources[relative_path], test_name)

    migration_source = _source("rust/tests/postgres_migrations.rs")
    _assert_no_silent_url_return(migration_source, "rust/tests/postgres_migrations.rs")
    _assert_migration_tests_ignored(migration_source)

    for relative_path, helpers in POSTGRES_HELPERS_BY_FILE.items():
        source = _source(relative_path)
        for helper in helpers:
            _assert_ignored_test(source, helper)

    _assert_subprocess_invocations_are_exact(sources)

    job = _postgres_job(WORKFLOW_PATH.read_text(encoding="utf-8"))
    _assert_job_has_url_and_nonempty_check(job)
    commands = _run_commands(job)
    for target in (
        "persistence_contract",
        "postgres_read_compatibility",
        "postgres_migrations",
        "schema_manifest_postgres",
        "postgres_concurrency",
        "multi_instance",
    ):
        _assert_ignored_invocation(commands, f"--test {target}")
    _assert_ignored_invocation(
        commands,
        "coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema",
    )
    _assert_ignored_invocation(
        commands,
        "coordination::postgres_tests::postgres_coordination_concurrent_admission_remains_available",
    )
    _assert_ignored_invocation(
        commands,
        "task_supervisor::postgres_maintenance_tests::postgres_maintenance_fixture_uses_a_disposable_schema_and_unique_url_env",
    )
    _assert_ignored_invocation(
        commands,
        "task_supervisor::postgres_leader_renewal_tests::postgres_leader_renewal_fixture_uses_a_disposable_schema_and_unique_url_env",
    )
    _assert_ignored_invocation(
        commands,
        "db::postgres::tests::postgres_pool_capacity_invariant_holds_under_churn",
    )
    _assert_ignored_invocation(
        commands,
        "db::postgres::tests::postgres_statement_cache_follows_slot_lifecycle",
    )
    _assert_helper_exclusions(commands, POSTGRES_HELPER_TESTS)

    for target in ("postgres_configuration", "cluster_mode"):
        matching = [command for command in commands if f"--test {target}" in command]
        assert matching, f"CI should retain the non-database {target} tests"
        assert all("--test-threads=1" in command for command in matching)
        assert all("--ignored" not in command for command in matching)

    assert "embeddings_api" not in job
    assert "dashboard_ttft_qualification" not in job


def _sample_parent_fixture() -> str:
    return (
        '#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]\n'
        "#[test]\nfn sample_parent() {}"
    )


def test_guard_rejects_silent_return_fixture() -> None:
    source = 'let Ok(url) = env::var("EGGPOOL_TEST_POSTGRES_URL") else { return; };'
    with pytest.raises(AssertionError, match="can return successfully"):
        _validate_fixture(source, _correct_fixture_workflow())


def test_guard_rejects_missing_ignored_ci_invocation_fixture() -> None:
    source = _sample_parent_fixture()
    workflow = _correct_fixture_workflow().replace("--ignored ", "")
    with pytest.raises(AssertionError, match="must use --ignored"):
        _validate_fixture(source, workflow)


def test_guard_rejects_unexcluded_worker_fixture() -> None:
    source = _sample_parent_fixture()
    workflow = _correct_fixture_workflow().replace(" --skip sample_worker", "")
    with pytest.raises(AssertionError, match="exclude exact subprocess helper"):
        _validate_fixture(source, workflow)


def test_guard_accepts_correct_fixture() -> None:
    source = _sample_parent_fixture()
    _validate_fixture(source, _correct_fixture_workflow())


def test_guard_rejects_env_var_is_err_silent_return_fixture() -> None:
    source = (
        '#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]\n'
        "#[test]\n"
        "fn sample_parent() {\n"
        '    if env::var("EGGPOOL_TEST_POSTGRES_URL").is_err() {\n'
        "        return;\n"
        "    }\n"
        "}\n"
    )
    with pytest.raises(AssertionError, match="can return successfully"):
        _assert_no_silent_url_return(source, "fixture")


def test_guard_rejects_unlisted_ignored_url_test(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    relative_path = "rust/tests/sample.rs"
    source = (
        '#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]\n'
        "#[test]\n"
        "fn listed_parent() {}\n"
        '#[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]\n'
        "#[test]\n"
        "fn unlisted_parent() {}\n"
    )
    assert _ignored_url_test_names(source) == {"listed_parent", "unlisted_parent"}
    monkeypatch.setitem(POSTGRES_GATE_TESTS, relative_path, ("listed_parent",))
    with pytest.raises(AssertionError, match="unlisted_parent"):
        _assert_gate_inventory_complete({relative_path: source})


def test_guard_rejects_unlisted_migration_macro_test() -> None:
    source = (
        "macro_rules! postgres_migration_test {\n"
        "    ($name:ident, $case:ident) => {\n"
        '        #[ignore = "requires EGGPOOL_TEST_POSTGRES_URL"]\n'
        '        #[tokio::test(flavor = "current_thread")]\n'
        "        async fn $name() {}\n"
        "    };\n"
        "}\n"
        "postgres_migration_test!("
        "postgres_empty_to_head_migrates_once_then_noops, EmptyToHead);\n"
        "postgres_migration_test!(postgres_unlisted_macro_case, Unlisted);\n"
    )
    with pytest.raises(AssertionError, match="postgres_unlisted_macro_case"):
        _assert_migration_tests_ignored(source)


def _correct_fixture_workflow() -> str:
    return (
        "  postgres:\n"
        "    env:\n"
        "      EGGPOOL_TEST_POSTGRES_URL: postgresql://example/test\n"
        "    steps:\n"
        '      - run: test -n "$EGGPOOL_TEST_POSTGRES_URL"\n'
        "      - run: cargo test --test sample -- --ignored --test-threads=1 "
        "--skip sample_worker\n"
    )
