# Public Production Milestone 020 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-20--finalization-supervisor-and-postgresql-pool-diagnostics-corrective`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — M020 diagnostics projection, process-local PostgreSQL pool counters, non-shipping runner paced-stream reproduction and matrix executor, fixture updates, Rust and tooling tests, documentation, evidence index, planning updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 020 is closed. The additive `finalization_supervisor` and `database_pool` objects are projected on the authenticated `/api/stats/runtime` response from values the runtime and PostgreSQL pool already own, with bounded scalar fields and documented null behavior. The non-shipping runner now executes the focused SQLite paced-stream reproduction at client concurrency 1,024 and 1,025; on the operator-supplied representative Linux host (Linux `6.8.0-149-generic`, x86_64, 16 logical CPUs, Intel Core i9-9900K, no virtualization) the final release binary (including the M023 shared-coordination fix) observed both runs converge with zero pending requests, zero active reservations, and zero active splits within the bounded 30-second window (0.526 s and 2.563 s). Supervisor `capacity_waits` reached 744 at 1,024 and 750 at 1,025 with zero abandoned registrations. At 1,025, 1,024 requests returned HTTP 200 and one ended as a transport error with no HTTP status; this is recorded as observed and is not reported as all-200 success. No runtime flavour, transport ceiling, default, schema, migration, configuration leaf, protocol, route, public status, dependency, or `scripts/qualification_sbc.py` changed. The `public-production` M008 roadmap row closes through M020 while its original closure record remains `conditionally closed` and immutable; the full 51-cell serving-envelope matrix is recorded through the closed `public-production` M009 evidence and closure.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `/api/stats/runtime` exposes bounded scalar `finalization_supervisor` fields with `last_failure_present` instead of raw failure text and stays authenticated | `rust/src/runtime_lifecycle/diagnostics.rs`, `rust/src/runtime_lifecycle/process.rs`, `rust/src/server/health.rs`, `rust/tests/operations_o003.rs`, `rust/tests/runtime_lifecycle_r009.rs` | pass | Projection carries `active_jobs`, `waiting_registrations`, `capacity`, `capacity_waits`, `abandoned_registrations`, `refused_registrations`, `failed_jobs`, and `last_failure_present`; the lifecycle test asserts scalars and that serialization omits raw failure text; the HTTP test asserts null when no active generation exists; authentication is unchanged. |
| PostgreSQL pool diagnostics expose capacity/in-use/idle and bounded process-local acquire/wait counters; SQLite and featureless builds return null | `rust/src/db/postgres.rs`, `rust/src/db/connection.rs`, `rust/src/db/mod.rs`, `rust/tests/runtime_lifecycle_r009.rs`, `rust/tests/operations_o003.rs` | pass | `PostgresPoolDiagnostics` reports `capacity`, `in_use`, `idle`, `acquire_count`, `wait_count`, `wait_total_ms`, and `wait_max_ms`; counters are atomics recorded only around acquisition waits and never influence admission; the unit test verifies totals and maximum; `database_pool` is `null` for SQLite. |
| Runner provides the focused paced-stream 1,024/1,025 reproduction and matrix execution scaffolding while preserving functional-only and report-schema compatibility | `scripts/qualification_public_scale.py`, `tests/tooling/test_qualification_public_scale.py`, `tests/tooling/fixtures/qualification/public-scale-sqlite.toml`, `tests/tooling/fixtures/qualification/public-scale-postgres-single.toml`, `tests/tooling/fixtures/qualification/public-scale-postgres-multi.toml` | pass | The runner has `--m008-reproduction` and `--run-matrix`, renders loopback provider/billing fixtures, bounds convergence on observable database state, and sanitizes scalar supervisor/pool metrics; focused qualification tests pass; existing functional-only behavior and the 51-cell vocabulary remain. |
| Representative Linux reproduction captures supervisor counters and observes zero pending requests/active reservations/active splits after the bounded window | `artifacts/qualification/public-production-m020/`, `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` | pass | Both runs report `converged: true` on the final binary; at 1,024 `capacity_waits` 0→744, pending/reservations/splits 0, 1,024 HTTP 200; at 1,025 `capacity_waits` 0→750, pending/reservations/splits 0, 1,024 HTTP 200 plus 1 transport error; abandoned registrations 0 before and after; `run_status: pass`, `all_converged: true`, `all_passed: true`. |
| Evidence is sanitized, bounded, and secret-free | `scripts/qualification_public_scale.py`, `artifacts/qualification/public-production-m020/` | pass | Report retains only host hardware/kernel facts, binary and fixture hashes, scalar metrics, status categories, and booleans; it records no DSN, credential, token, password, prompt, body, raw endpoint, raw address, provider account, or provider payload. |
| No runtime flavour, transport ceiling, default, schema, migration, configuration leaf, protocol, route, public status, or dependency changes; qualification SBC runner unchanged | `git diff` against `d61f67aed6958c85000dbabf0c2b41be1279fa72` | pass | Changes are additive diagnostics, pool observations, non-shipping qualification tooling, fixture updates, tests, docs, and planning records; `scripts/qualification_sbc.py` is untouched; no migration, manifest, dependency, or configuration leaf changed. |
| Focused and full Rust/tooling/documentation gates pass | Section 4 below | pass | Format, strict Clippy, no-default check/Clippy, focused tooling checks, and full serial workspace/tooling suites were executed; Section 4 records exact commands and counts. |
| Documentation, plan, closure, roadmap, registry, and guard agree | `architecture/deep-dive-runtime.md`, `docs/api-reference.md`, `docs/deployment.md`, `plans/registry.md`, `plans/subsystems/public-production-roadmap.md`, `tests/tooling/test_closure_record_citations.py` | pass | API and deployment docs describe the additive objects, null behavior, and observed reproduction; the plan declares `implemented`; roadmap M008 closes through M020 and M020 is closed; registry records the closure; this record is registered in the citation guard. |
| `public-production` M008's original closure record stays immutable and conditionally closed; M009 remains separately governed | `plans/closure/public-production/008-status.md`, `plans/subsystems/public-production-roadmap.md` | pass | The M008 finding condition is observed through this milestone; its closure record is unchanged and keeps its original disposition; full serving-envelope qualification is not claimed here. |

## 3. Production implementation evidence

- `rust/src/runtime_lifecycle/diagnostics.rs` adds `FinalizationSupervisorDiagnostics` and includes it in `RuntimeDiagnosticsSnapshot`; `rust/src/runtime_lifecycle/process.rs` projects the active generation's `SupervisorSnapshot` fields and converts `last_failure` to the boolean `last_failure_present`; `rust/src/server/health.rs` emits top-level `finalization_supervisor` and `database_pool` with null fallbacks.
- `rust/src/db/postgres.rs` adds bounded `PoolWaitCounters` atomics (`acquire_count`, `wait_count`, `wait_total_us`, `wait_max_us`), records waits only when `try_acquire_owned` would block, and exposes `diagnostics()` with capacity, in-use, idle, and millisecond counters; `rust/src/db/connection.rs` exposes `postgres_pool_diagnostics()` returning `None` for SQLite or when the feature is absent; `rust/src/db/mod.rs` re-exports the bounded type.
- `scripts/qualification_public_scale.py` adds the paced-stream reproduction mode, loopback provider pacing, matrix execution scaffolding, bounded observable database convergence, and sanitizer/validation coverage for supervisor and pool facts; fixture updates add the public-paid/commercial-plan/billing prerequisites needed for the matrix path without adding production configuration leaves.
- `rust/tests/runtime_lifecycle_r009.rs` adds the scalar projection/serialized-redaction test and SQLite null test; `rust/tests/operations_o003.rs` asserts both top-level keys are present and null without an active runtime; `rust/src/db/postgres.rs` carries the bounded wait-counter unit test; `tests/tooling/test_qualification_public_scale.py` adds fixture prerequisite, reproduction selection, sanitization, convergence-audit, and matrix tests.
- The retained reproduction report under `artifacts/qualification/public-production-m020/` and its evidence index record the final Linux host, binary/fixture hashes, exact sanitized command, and both runs. No runtime behavior, admission default, finalization capacity (256), transport ceiling, or PostgreSQL pool default changed.

Not implemented by this milestone: the full 51-cell SQLite/PostgreSQL single/multi serving-envelope matrix, PostgreSQL pool/service-version measurement in the focused reproduction, hosted CI execution, and any runtime/transport-ceiling decision (a separate accepted ADR remains required).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_qualification_public_scale.py tests/tooling/test_postgres_sql_portability.py tests/tooling/test_postgres_test_gating.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Linux reproduction command (sanitized; run from the repository root on the Linux host with a placeholder report path, loopback SQLite fixture, and no database URL):

```bash
cargo build --manifest-path rust/Cargo.toml --locked --release
ulimit -n 65535
python3 scripts/qualification_public_scale.py --m008-reproduction \
  --binary rust/target/release/eggpool --stabilization-seconds 30 \
  --output <reproduction-report-path>
```

### Results

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo check --workspace --all-targets --no-default-features` and no-default Clippy: pass.
- Focused qualification/portability/gating tooling tests: 72 passed.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, and `uv run pyright scripts/`: pass.
- Locked release build for the representative host: pass; final binary `77986392` bytes, SHA-256 `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e` (includes the M021/M022/M023 corrective fixes in the same worktree); fixture hashes `sqlite_single` `2924166a09f45f24f0e512a1648ddcecdab51003e40d62798e8e7e9b8295dbad`, `postgres_single` `91ced9f3b9deb754a40346fffddcbe608894a97b2c6862b622aa8e4fa964c289`, `postgres_multi` `fed4ab955f68c0c5ab94e6adf12af7b5bc0cd8f83b42693c34f0ee8bf88b4510`.
- Linux paced-stream reproduction (final binary): both runs exited 0 with `run_status: pass`, `all_converged: true`, `all_passed: true`; 1,024 run 1,024 HTTP 200 and 0 errors; 1,025 run 1,024 HTTP 200 and 1 `transport_error` with no HTTP status; convergence waited 0.526 s and 2.563 s of a 30 s window; supervisor `capacity_waits` 744 and 750; `abandoned_registrations` 0.
- Full serial Rust workspace suite: pass; 139 test binaries reported `ok`, aggregate 2,234 passed, 0 failed, 61 ignored.
- Full tooling suite (`uv run pytest tests/tooling/ -q --tb=short --maxfail=1`): 686 passed, 1 skipped; `uv run python scripts/validate_release_docs.py`: pass; `git diff --check`: pass.

## 5. Invariant review

- **No ceiling or runtime change:** the finalization supervisor capacity, transport ceilings, PostgreSQL pool size defaults, admission defaults, and runtime flavour are unchanged; the reproduction records observed behavior only.
- **Additive diagnostics only:** the two `/api/stats/runtime` objects are derived from existing values, bounded, scalar, and nullable; no request-path decision reads them, no new route or configuration leaf exists, and authentication is unchanged.
- **Observable-only pool counters:** counters are atomics incremented around existing acquisition waits and never gate or influence acquisition; they are process-local and reset on restart.
- **No secret disclosure:** the report carries no raw failure text, DSN, credential, token, prompt, body, endpoint, account, or provider payload; `last_failure_present` is a boolean.
- **Scope boundary:** no schema, migration, manifest, dependency, protocol, route, or `scripts/qualification_sbc.py` change; M008 closure history is unchanged and the roadmap records closure through M020 only.
- **Evidence reproducibility:** host/kernel/hardware facts, commit, dirty-tree state, binary SHA-256/size, and fixture SHA-256 values are recorded; the working tree is dirty against `d61f67ae` because the change set is uncommitted.

## 6. Failure and recovery review

- **Reproduction convergence failure:** the runner fails a cell when pending requests, active reservations, or active splits remain after the bounded observation window; it never reports a failed convergence as pass. Both observed runs converged.
- **Transport error at 1,025:** the one observed `transport_error` is recorded with `status_counts: {"200": 1024, "none": 1}` and `error_count: 1`; it is not hidden or reinterpreted as HTTP 200, and the shipped 1,024 connection ceiling was not changed.
- **Diagnostics sampling failure:** `/api/stats/runtime` serializes null for an unavailable supervisor or SQLite/featureless pool; sampling changes no server behavior.
- **Child/process cleanup:** the runner stops and reaps each node and provider child on completion or failure; the report records `child_reaped` semantics and both runs exited cleanly.
- **Restart behavior:** pool counters are process-local and lost on restart by design; the supervisor projection reads the active generation only; no durable state or lease behavior changed.

## 7. Migration and compatibility review

No schema or migration change; SQLite head v90 and PostgreSQL head v91 remain. The two new top-level response objects are additive; existing consumers ignoring unknown keys are unaffected, SQLite returns `database_pool: null`, and a closed/no-generation runtime returns `finalization_supervisor: null`. The runner report stays on `qualification-public-scale.v1` with additive sections and sanitization. Rollback removes the additive diagnostics and non-shipping tooling without touching persistent data.

## 8. Security review

- No authentication or authorization change; `/api/stats/runtime` remains authenticated exactly as before.
- Diagnostics expose only bounded scalar counters and a boolean failure-presence flag; raw failure text, request identifiers, credentials, prompts, bodies, endpoints, account names, and provider payloads are not projected.
- The reproduction uses loopback-only provider/billing fixtures and SQLite; no external provider, credential, DSN, or raw address is stored in the report or docs.
- The tool remains non-shipping and non-CI; `scripts/qualification_sbc.py` and its physical-SBC refusal remain untouched.

## 9. Documentation and operations

- `docs/api-reference.md` documents the additive `finalization_supervisor` and `database_pool` shapes, null behavior, scalar bounds, and unchanged authentication.
- `docs/deployment.md` documents the corrective diagnostics and the observed Linux reproduction without making a ceiling or general serving-envelope claim; the M020 evidence index records commands, host, hashes, and limits.
- `architecture/deep-dive-runtime.md` describes the startup recovery/observability additions where diagnostics are documented.
- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` is `implemented`; the roadmap adds the M020 body and status row, closes M008's roadmap row through M020, and records the dependency/risk updates; `plans/registry.md` records the closure and removed the obsolete M009 blocked entry; `tests/tooling/test_closure_record_citations.py` registers this record; `.gitignore` re-includes the M020 evidence directory.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The M020 reproduction exercises the SQLite single-node topology only and records PostgreSQL service metrics as `not_measured`; it is not the full 51-cell or PostgreSQL/multi-instance serving-envelope matrix. | No PostgreSQL or fleet capacity envelope is established by this evidence. | Retain this record for the M008 focused condition and rely on `public-production` M009's representative matrix for the separate serving-envelope qualification. |
| low | At 1,025 client concurrency the run records 1,024 HTTP 200 and one transport error with no HTTP status; the report is not an all-200 result. | A reader could overstate success by ignoring the single error. | The record and evidence index state the exact status counts; any ceiling change requires a separate accepted ADR under ADR-0039/ADR-0040. |
| low | The measured release binary includes the M021/M022/M023 fixes in the same uncommitted worktree, and the report records `working_tree_dirty: true` against baseline `d61f67ae`. | Reproduction at the exact dirty worktree requires the recorded binary hash and fixture hashes. | Use the recorded hashes and baseline to reproduce; the change set and later closures record the complete state. |

No critical, high, or medium finding is open, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. The `public-production` M008 focused condition is observed on representative Linux hardware, so the roadmap's M008 row closes through M020 while `plans/closure/public-production/008-status.md` remains immutable at `conditionally closed`. The full serving-envelope qualification remains separately recorded through `public-production` M009; no runtime or ceiling change is authorized.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` is registered with status `implemented`.
- `plans/subsystems/public-production-roadmap.md` adds the M020 body, closes the M008 status row through M020, adds the M020 closed row, and updates dependencies, risks, completion, and closure notes.
- `plans/registry.md` Public production active row and implemented-plan table record M020 implemented and closed through `plans/closure/public-production/020-status.md`, and update M008/M009 status wording; the obsolete blocked M009 row is removed with the unblock audit note.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
