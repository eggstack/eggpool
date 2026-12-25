# Public Production Milestone 024 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-24--postgresql-pool-coherence-and-qualification-evidence-corrective`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — pool state coherence and coherent diagnostics, capacity-permit node pre-lock coverage, qualification sanitizer depth correction, runtime pool-snapshot validation, M009 evidence erratum, token-rate publication metadata and concurrent regression coverage, documentation and planning updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 024 is closed. The independent review of the staged public-production M009/M020–M023 work found six defects or evidence gaps that survived the prior gates: asynchronous pool permit release and idle-list return could expose an incoherent pool snapshot, capacity permit acquisition omitted the node key from its pre-lock set, the qualification sanitizer silently nulled per-node count maps at depth 7, runtime-diagnostics validation checked key presence rather than snapshot coherence, the retained M009 evidence index overstated several column meanings and pass criteria, and token-rate publication metadata still described multi-mode admission as process-local. The corrective makes `rust/src/db/postgres.rs` pool state one mutex-protected invariant with coherent diagnostics and atomic close/discard behavior, adds the node pre-lock to capacity permit acquisition, raises the sanitizer limit to depth 8 with per-node retention tests, validates pool scalar types and invariant arithmetic in runtime diagnostics, appends a truth-preserving erratum to the M009 evidence index without modifying any retained report or historical closure, and corrects the token-rate operation metadata while adding a concurrent READ COMMITTED publication regression. The appended erratum's every numeric claim was recounted directly from the retained final matrix and is reproduced verbatim in Section 4. No schema, migration, manifest, configuration leaf, protocol, HTTP surface, dependency, runtime flavour, transport ceiling, pool range/timeout, or financial behavior changed; the retained M009 correctness conclusions stand, no full matrix rerun is claimed, and historical closure records of M006, M007, M009, M018, M020, and M023 remain immutable.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Make PostgreSQL pool capacity a single-lock invariant with coherent diagnostics and atomic close/discard | `rust/src/db/postgres.rs:158`, `rust/src/db/postgres.rs:206`, `rust/src/db/postgres.rs:448`, `rust/src/db/postgres.rs:466`, `rust/src/db/postgres.rs:752`, `rust/src/db/postgres.rs:774` | pass | One mutex-protected state carries idle slots, checked-out reservations, and closed flag; acquire checks closed before and after waiting, rolls back a failed connection reservation, lease drop updates state before releasing the permit, discarded leases drop their slot, and close atomically marks closed and drains idle slots. Unit and focused PostgreSQL churn tests observe no `idle + in_use > capacity` snapshot, no connection or permit leak, and discarded clients not reused. |
| Add the node advisory key to capacity permit acquisition's pre-lock set | `rust/src/db/domains/coordination.rs:288`, `rust/src/coordination/postgres_tests.rs:147` | pass | `acquire_capacity_permits` now supplies `node_lock_key(node_id)` alongside its capacity keys; the focused test holds the node advisory lock, observes capacity admission wait, and confirms zero residual advisory locks after completion while existing exact-limit, expiry, and fencing tests stay green. |
| Preserve per-node status and category counts in qualification sanitization while keeping a bounded depth | `scripts/qualification_public_candidate_comparison.py:30`, `tests/tooling/test_qualification_public_scale.py:388`, `tests/tooling/test_qualification_public_scale.py:429` | pass | `MAX_JSON_DEPTH` is 8; depth-bound truncation still applies beyond the bound; a per-node metrics regression proves `status_counts` and `category_counts` leaf values survive. Retained history remains unchanged and still shows the earlier nulls, as the erratum states. |
| Reject malformed or incoherent PostgreSQL pool snapshots in runtime diagnostics validation | `scripts/qualification_public_scale.py:3041`, `tests/tooling/test_qualification_public_scale.py:1409`, `tests/tooling/test_qualification_public_scale.py:1446` | pass | Validation requires every pool key with non-boolean integers, `capacity >= 1`, `0 <= in_use <= capacity`, `0 <= idle <= capacity`, `in_use + idle <= capacity`, and non-negative counters; valid snapshots pass, incoherent/missing/wrong-type/boolean cases fail. |
| Append a truth-preserving M009 evidence erratum with exact recounted facts and an explicit no-rerun boundary | evidence directory `artifacts/qualification/public-production-m009/` (README erratum; retained reports unchanged); Section 4 recount command and output | pass | Erratum records the sanitizer null defect, 36 of 118 incoherent snapshots across 19 cells with maximum idle 18 against capacity 16, 117 of 117 and 110 of 110 nulled per-node count leaves, 10 of 24 load cells passing with 6,687 errors and `fleet_completed >= 1` criterion, refusal-classifier caveat, 39 `none` timeout outcomes, aggregate fleet pool-wait sum, convergence-timing boundary, and `not_run` breakdown; retained JSON and historical closures are byte-identical. |
| Correct stale token-rate publication metadata and verify concurrent READ COMMITTED publication admission on PostgreSQL | `rust/src/db/domains/coordinator_publication.rs:41`, `rust/src/coordination/postgres_tests.rs:256`, `rust/src/coordination/postgres_tests.rs:49` | pass | Operation metadata now states single mode uses the process-local bucket and shared multi-node mode charges the shared token-rate bucket inside the publication transaction; the focused concurrent test passes on disposable PostgreSQL 17.12 with bounded allowance and no spurious storage error, and no production SQL semantics or interface changed. |
| Register new PostgreSQL tests in gating and CI without changing production CI shape | `tests/tooling/test_postgres_test_gating.py`, `.github/workflows/ci.yml`, `rust/src/db/postgres.rs:774` | pass | `postgres_pool_capacity_invariant_holds_under_churn` is listed in the gating test and invoked by the CI PostgreSQL job with ignored exact serial selection; the token-rate and lock-set checks run inside the already-gated disposable-schema fixture parent. |
| Preserve no schema, migration, configuration, protocol, route, runtime, ceiling, dependency, or financial change and keep historical records and the qualification SBC runner immutable | Section 4 diff checks; `git diff` against `d61f67aed6958c85000dbabf0c2b41be1279fa72` | pass | Changes are confined to the named PostgreSQL pool/coordination owners, qualification tooling and tests, M009 README erratum, documentation, planning, and gating/CI registration; schema heads remain v90/v91, `scripts/qualification_sbc.py` is byte-identical, no retained report or historical closure record changed, and no dependency or runtime/ceiling setting changed. |
| Verification gates pass | Section 4 below | pass | Format check, strict Clippy default and no-default, no-default check, full serial Rust workspace suite, focused disposable-PostgreSQL tests, Ruff, Pyright, full tooling suite, release-document validation, and diff checks are recorded with exact outcomes in Section 4. |
| Documentation, plan, closure, roadmap, registry, and guard agree | `architecture/deep-dive-database.md`, `docs/deployment.md`, `plans/implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md`, `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, `tests/tooling/test_closure_record_citations.py` | pass | Architecture and deployment guidance state the coherent pool snapshot and measured limits; the plan declares `implemented`; the roadmap and registry record public-production M024 closed and link this record; this record is registered in the closure citation guard. |

## 3. Production implementation evidence

- `rust/src/db/postgres.rs`: replaces separate idle/permit accounting with one mutex-protected `PoolState` carrying the idle slot list, checked-out reservation count, and closed flag; acquisition reserves before dialing a replacement and rolls back on connect failure or close; lease drop updates state and decides return or discard before releasing the permit; `close` marks closed atomically and drains idle slots; `diagnostics` reads capacity, in-use, and idle from one state snapshot. Error classifications, bounded wait, and pool capacity range/timeout are unchanged.
- `rust/src/db/domains/coordination.rs`: includes `node_lock_key(node_id)` in `acquire_capacity_permits`'s pre-lock key set so the session advisory-lock inventory matches the transaction's node lease work; sorted/deduplicated acquisition, reverse unlock, lease discard on failure, and capacity ordering are unchanged.
- `scripts/qualification_public_candidate_comparison.py`: raises `MAX_JSON_DEPTH` from 6 to 8 so documented per-node `status_counts` and `category_counts` leaves survive sanitization while arbitrary deeper data remains bounded.
- `scripts/qualification_public_scale.py`: `_runtime_entries_valid` validates pool scalar types and arithmetic coherence rather than key presence alone; malformed or incoherent snapshots now fail the existing runtime-diagnostics check without changing the report schema.
- The M009 evidence index `README.md` under `artifacts/qualification/public-production-m009/`: appends the clearly marked M024 corrective evidence erratum with all recount facts, caveats, retained-conclusion statement, and immutable-history boundary; no retained JSON report or historical closure was modified.
- `rust/src/db/domains/coordinator_publication.rs`: corrects token-rate operation-spec wording to match shared multi-mode coordination and existing publication composition; no behavior change in that edit.
- Tests: `rust/src/db/postgres.rs` adds pool state/unit and focused churn coverage; `rust/src/coordination/postgres_tests.rs` adds `capacity_admission_prelocks_the_node_key` and `token_rate_publication_concurrency_is_bounded` inside the disposable-schema fixture; `tests/tooling/test_qualification_public_scale.py` covers sanitizer retention/bound and runtime-snapshot valid/incoherent/missing/wrong-type/boolean cases; `tests/tooling/test_postgres_test_gating.py` and `.github/workflows/ci.yml` register the new ignored PostgreSQL test.

Not implemented by this milestone: a full representative 51-cell matrix rerun, rewriting retained reports or historical closure records, changing transport ceilings, Tokio runtime flavour, provider fan-in, SQLite's single gate, pool capacity range/timeout, or adding a shared capacity queue; public-production M025 and M026 own those improvements and close separately.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema -- --ignored --exact --test-threads=1 --skip postgres_coordination_child_checks
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_concurrent_admission_remains_available -- --ignored --exact --test-threads=1 --skip postgres_coordination_concurrent_admission_child
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --lib db::postgres::tests::postgres_pool_capacity_invariant_holds_under_churn -- --ignored --exact --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
git diff --cached -- scripts/qualification_sbc.py
```

### M009 erratum recount

Run from the repository root; exact output follows the command:

```bash
python3 - <<'PY'
import json
from collections import Counter
from pathlib import Path

root = Path("artifacts/qualification/public-production-m009")
cells = json.loads((root / "matrix-linux-2026-12-24-final.json").read_text())["matrix"]

snapshots = [(c, phase, node) for c in cells if c["backend"].startswith("postgres")
             for phase in ("runtime_before", "runtime_after") for node in c[phase]]
incoherent = [(c, phase, n) for c, phase, n in snapshots
              if n["database_pool"]["idle"] + n["database_pool"]["in_use"] > n["database_pool"]["capacity"]]
max_idle = max(snapshots, key=lambda item: item[2]["database_pool"]["idle"])
print("snapshots total=%d before=%d after=%d" % (
    len(snapshots), sum(phase == "runtime_before" for _, phase, _ in snapshots),
    sum(phase == "runtime_after" for _, phase, _ in snapshots)))
print("incoherent=%d after_only=%s cells=%d by_topology=%s" % (
    len(incoherent), all(phase == "runtime_after" for _, phase, _ in incoherent),
    len({c["cell_id"] for c, _, _ in incoherent}),
    dict(sorted(Counter(c["topology"] for c, _, _ in incoherent).items()))))
print("max_idle=%d capacity=%d cell=%s node=%s in_use=%d phase=%s" % (
    max_idle[2]["database_pool"]["idle"], max_idle[2]["database_pool"]["capacity"],
    max_idle[0]["cell_id"], max_idle[2]["node_id"], max_idle[2]["database_pool"]["in_use"], max_idle[1]))

status_leaves = status_nulls = category_leaves = category_nulls = 0
for c in cells:
    for node in c["per_node_metrics"]:
        for key, value in (node["metrics"].get("status_counts") or {}).items():
            status_leaves += 1
            status_nulls += value is None
        for key, value in (node["metrics"].get("category_counts") or {}).items():
            category_leaves += 1
            category_nulls += value is None
print("per_node_status_leaves=%d null=%d" % (status_leaves, status_nulls))
print("per_node_category_leaves=%d null=%d" % (category_leaves, category_nulls))

load = [c for c in cells if c["status_category"] in {"finite_load_cell_passed", "paced_stream_load_cell_passed"}]
with_errors = [c for c in load if c["fleet_metrics"]["error_count"] > 0]
print("load_cells=%d all_pass=%s error_cells=%d total_errors=%d error_cell_refusal_counts=%s" % (
    len(load), all(c["disposition"] == "pass" for c in load), len(with_errors),
    sum(c["fleet_metrics"]["error_count"] for c in with_errors),
    sorted({c["fleet_metrics"]["refusal_count"] for c in with_errors})))

target = next(c for c in cells if c["cell_id"] == "postgres_multi-finite-c1024-fleet_distributed")
print("none_cell=%s status_counts=%s category_counts=%s p99_ms=%s" % (
    target["cell_id"], target["fleet_metrics"]["status_counts"],
    target["fleet_metrics"]["category_counts"], target["fleet_metrics"]["p99_latency_ms"]))

audit = Counter(entry["status"] for c in cells for entry in c["correctness_audit"].values())
not_run = Counter((name, entry["category"]) for c in cells
                  for name, entry in c["correctness_audit"].items() if entry["status"] == "not_run")
print("audits pass=%d not_run=%d" % (audit["pass"], audit["not_run"]))
for (name, category), count in sorted(not_run.items()):
    print("not_run %s/%s=%d" % (name, category, count))
node_waits = [node["metrics"]["database_pool_wait_ms"] for node in target["per_node_metrics"]]
print("fleet_pool_wait_ms=%s node_waits=%s" % (
    target["fleet_metrics"]["database_pool_wait_ms"], node_waits))
convergence = [c["convergence"]["waited_seconds"] for c in cells]
print("convergence_min=%s max=%s" % (min(convergence), max(convergence)))
PY
```

```text
snapshots total=118 before=59 after=59
incoherent=36 after_only=True cells=19 by_topology={'postgres_multi': 34, 'postgres_single': 2}
max_idle=18 capacity=16 cell=postgres_multi-paced_stream-c64-scenario-stream_backpressure node=a852f854-postgres_multi-paced_stream-c64-scenario-stream_backpressure-node-02 in_use=0 phase=runtime_after
per_node_status_leaves=117 null=117
per_node_category_leaves=110 null=110
load_cells=24 all_pass=True error_cells=10 total_errors=6687 error_cell_refusal_counts=[0]
none_cell=postgres_multi-finite-c1024-fleet_distributed status_counts={'200': 345, '500': 532, '503': 1132, 'none': 39} category_counts={'completed': 345, 'server_error': 1664, 'timeout': 39} p99_ms=30030.267
audits pass=447 not_run=216
not_run capacity_permits/single_mode_process_owned_capacity=29
not_run lease_fencing/single_mode_has_no_shared_node_lease=29
not_run plan_periods/no_plan_period_rows_shipped_plan_grant_zero=51
not_run postgres_outage_fail_closed/not_outage_scenario=49
not_run shared_limits/process_local_limits_not_row_backed=29
not_run task_leader_fencing/single_mode_no_deployment_leader=29
fleet_pool_wait_ms=29754908.0 node_waits=[15097640.0, 14657268.0]
convergence_min=0.005 max=2.027
```

The `fleet_completed >= 1` pass criterion is in `scripts/qualification_public_scale.py:4543`; the refusal classifier, fleet wait aggregation, and convergence-timing meanings are recorded in the appended erratum and in the retained tooling.

### Results

- `cargo fmt --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,258 passed, 0 failed, 63 ignored across 139 test binaries.
- Focused disposable PostgreSQL 17.12 tests (URL supplied only through `EGGPOOL_TEST_POSTGRES_URL`; disposable database created and dropped): pass — `postgres_coordination_fixture_uses_a_disposable_schema` (including its child checks, which ran `capacity_admission_prelocks_the_node_key` and `token_rate_publication_concurrency_is_bounded`), `postgres_coordination_concurrent_admission_remains_available`, and `postgres_pool_capacity_invariant_holds_under_churn` each passed 1/1.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, full tooling pytest, `uv run python scripts/validate_release_docs.py`, and `git diff --check`: pass — 126 files already formatted, Ruff check clean, Pyright 0 errors, tooling pytest 698 passed and 1 skipped, release-doc validation passed, and `git diff --check` clean; `scripts/qualification_sbc.py` remains unchanged.
- Historical preservation: `git diff` shows no change to any retained M009 JSON report, the historical closure records of public-production M006, M007, M009, M018, M020, and M023, or `scripts/qualification_sbc.py`; the only evidence-index change is the appended M024 erratum.

## 5. Invariant review

- **Pool capacity invariant:** every observable PostgreSQL pool snapshot satisfies `idle + in_use <= capacity` with non-negative values and `capacity >= 1`; concurrent acquire/drop/discard/close churn passes the focused test.
- **Bounded waiting and refusal semantics:** the semaphore, bounded acquire timeout, `DatabaseError::BackendBusy` refusal, closed-pool refusal, and discarded-lease behavior remain intact; reservation rollback happens on connect failure or close.
- **Shared coordination lock ordering:** sorted, deduplicated session advisory locks are still acquired before `BEGIN` under `SERIALIZABLE`, replayed within the bounded attempt limit, unlocked in reverse order, and discarded with the lease on partial-acquire or unlock failure; capacity acquisition now includes the node key and leaves zero residual locks.
- **Capacity permit accounting:** permits still join the live node lease and epoch and allocate all-or-nothing in canonical key order; exact limits, expiry, fencing, and cleanup remain green.
- **Bounded sanitizer and validator:** the sanitizer depth bound remains a hard limit while preserving documented per-node diagnostic leaves; runtime validation is a pure, deterministic check over report JSON with no network or database access and rejects malformed or incoherent snapshots.
- **Immutable history and byte-identical runner:** no retained JSON, historical closure, accepted ADR, migration, configuration leaf, runtime flavour, transport ceiling, or `scripts/qualification_sbc.py` changed; the appended M009 README erratum is the only evidence-index change and retains the original conclusions and no-rerun boundary.
- **No compatibility or behavior change:** no schema, migration, checksum, configuration surface, HTTP surface, dependency, runtime, or financial behavior changed; pool capacity range 1–64 and 5 s acquire timeout stay unchanged and SQLite paths remain behaviorally identical.

## 6. Failure and recovery review

- **Closed pool during wait or connect:** acquire checks the closed state before and after the bounded wait and rolls back the reservation, returning `DatabaseError::Closed` without returning a dead slot; a failed connection attempt rolls back its reservation before releasing the permit.
- **Lease drop and discard:** drop updates in-use/idle/closed state under the pool-state lock and decides return or discard before releasing the permit, so a concurrent acquire cannot observe an incoherent snapshot; discarded leases abort their connection task and drop their slot; closed pools drain idle slots and later drops discard.
- **Capacity pre-lock contention and cancellation:** the added node key follows the existing sorted/deduplicated acquisition and reverse-unlock path; cancellation or unlock failure discards the lease as before, and the lock inventory is empty after completion.
- **Sanitizer and diagnostics validation failure:** sanitizer depth remains deterministic and bounded; malformed, missing-key, wrong-type, boolean, or incoherent pool snapshots fail `_runtime_entries_valid` and the existing matrix disposition path rather than being accepted silently.
- **Concurrent token-rate publication:** the regression uses observable transaction boundaries and bounded timeouts, not fixed sleeps; concurrent READ COMMITTED publication-style admission enforces bounded allowance with no stale-snapshot replay storm and no spurious storage failure.
- **Historical evidence ambiguity:** where retained data is permanently ambiguous (per-node count maps nulled and `none` outcomes merged), the erratum records the exact limitation and the fleet-level evidence instead of rewriting history; no new capacity claim follows from the erratum.

## 7. Migration and compatibility review

No schema migration, baseline, checksum, manifest, configuration leaf, route, protocol, dependency, or stored data changed; SQLite head v90 and PostgreSQL head v91 remain. Operator diagnostics keep the same JSON field names; only pool snapshots become coherent. The sanitizer change preserves more previously nulled diagnostic data in future reports, so existing reports remain valid. Historical evidence JSON and closure records are not migrated or rewritten. Pool capacity range and acquire timeout are unchanged and SQLite paths are identical. Rollback removes the pool-state fix, pre-lock addition, sanitizer/validator changes, metadata edit, tests, erratum, and planning changes with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, public route, CSRF, audit, or disclosure behavior changed.
- Pool diagnostics remain secret-free and bounded; the validator rejects malformed and incoherent snapshots without introducing new report fields or leaking values.
- Capacity lock keys remain derived from existing bounded identifiers and passed as parameter bindings; the added node key uses the existing helper and is not projected into responses, logs, or evidence.
- Focused PostgreSQL tests use a disposable local database with the URL supplied only through `EGGPOOL_TEST_POSTGRES_URL`; no DSN, credential, token, password, prompt, body, raw endpoint/address, upstream account, or provider payload is printed or stored by this milestone, and `scripts/qualification_sbc.py` is untouched.
- No secret-handling or authorization path is relaxable by client input; the corrective is internal and fail-closed.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` records the coherent pool-state invariant, one-snapshot diagnostics, and bounded pool snapshot validation.
- `docs/deployment.md` states the coherent pool diagnostics and measured-overload boundary linked to the retained M009 evidence.
- The M009 evidence index `README.md` under `artifacts/qualification/public-production-m009/` carries the appended M024 erratum with every named caveat, exact recounted facts, retained conclusions, and immutable-history boundary.
- `plans/implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md` declares `implemented`; `plans/subsystems/public-production-roadmap.md` marks public-production M024 closed and adds the closure note; `plans/registry.md` records public-production M024 implemented/closed and updates the Public production subsystem row; `tests/tooling/test_closure_record_citations.py` registers this record.
- Operator guidance remains sizing from measured facts without a capacity SLA; the erratum explains the pass criterion, classifier caveat, wait aggregation, and timing boundaries.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The retained final matrix remains historically inaccurate in its stored per-node count maps and incoherent pool snapshots because historical reports are immutable, and no full matrix rerun was performed for public-production M024. | Operators reading the retained report must use the appended erratum; the matrix remains measured evidence with raw degradation, not a fresh zero-error capacity result. | Read the retained final matrix with the M009 evidence index erratum; any new capacity claim, pool/runtime/ceiling change, or post-fix matrix result requires a new evidence-backed run under the accepted ADR process. |
| low | Focused PostgreSQL verification ran on one local PostgreSQL 17.12 disposable database; retained representative requalification used PostgreSQL 16.16 on one Linux host, and other PostgreSQL versions, TLS modes, multi-host latency, and hardware are not directly exercised. | A different backend version, TLS deployment, or network topology could show different behavior. | Keep the new PostgreSQL gating tests active and treat any version/topology-specific failure as a new corrective finding with its own evidence. |
| low | The retained representative reports were generated from an uncommitted worktree binary at baseline `d61f67ae`; public-production M024 changes no retained report and records only a tooling/code fix without a rerun. | Reproduction requires the recorded binary/fixture hashes and erratum; a later qualification should start from a committed baseline. | Use the recorded M009 evidence index hashes and erratum for interpretation; generate new reports from a committed baseline when a release qualification needs commit-pinned evidence. |

No critical or high finding is open. The medium finding records an evidence-interpretation boundary and absent rerun, not an unresolved correctness defect, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M024 is implemented and closed, resolving the independent review findings without reopening public-production M006, M007, M009, M018, M020, or M023 closures. The pool capacity invariant, coherent diagnostics, capacity node pre-lock, sanitizer retention, runtime pool validation, appended M009 erratum, and token-rate publication truth are in place with focused tests and all repository gates. Historical closures, retained evidence JSON, accepted ADRs, and `scripts/qualification_sbc.py` are unchanged; no runtime, transport-ceiling, configuration, schema, migration, protocol, route, or dependency change is authorized.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` marks public-production M024 closed with this closure link, records the closure note, and closes the roadmap after public-production M024–M026.
- `plans/registry.md` updates the Public production subsystem row to closed, records public-production M024 as implemented with this closure link after public-production M023, and preserves public-production M026/M025 rows in numeric order.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
- The M009 evidence index `README.md` under `artifacts/qualification/public-production-m009/` receives only the appended M024 erratum; retained reports and historical closure records are untouched.
