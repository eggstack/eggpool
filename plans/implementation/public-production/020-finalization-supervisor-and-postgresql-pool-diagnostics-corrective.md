# Public Production Milestone 20 — Finalization-supervisor and PostgreSQL pool diagnostics corrective

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-8--pending-request-convergence-at-high-concurrency`
- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 (storage topology), 13 (operator-public exposure and fail-closed gates), and 14 (settlement evidence).
- `plans/000-long-term-specification.md#5-performance-posture` — capacity and latency claims remain evidence-gated; no unmeasured guarantee.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` — capacity facts and the evidence gate.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime or ceiling change on the measured evidence.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — database access stays behind the persistence adapters; no schema change is needed here.

Primary class: infrastructure

## 1. Objective

Corrective pass for `public-production` M008 finding 1 in `plans/closure/public-production/008-status.md` Section 10 and for the documented diagnostics the representative-hardware qualification depends on. Expose the existing scalar `SupervisorSnapshot` as a bounded top-level `finalization_supervisor` object on `/api/stats/runtime`, expose bounded PostgreSQL pool wait/capacity counters as a top-level `database_pool` object, extend the non-shipping qualification runner with the paced-stream 1,024/1,025 reproduction mode, and execute that reproduction on representative Linux hardware so M008's last condition is observed rather than inferred. No runtime flavour, transport ceiling, provider fan-in, admission default, configuration leaf, schema, migration, protocol, route, or status changes.

## 2. Why this milestone is ready

`public-production` M006, M007, M018, and M019 are closed; `public-production` M008 is conditionally closed with one named medium finding whose required action is the Linux paced-stream reproduction with `capacity_waits` and `abandoned_registrations` captured. Representative Linux hardware and a real PostgreSQL service are available through the operator-supplied Linux host. The missing pieces are additive diagnostics over values the supervisor and pool already own plus the runner reproduction path; no hard dependency is open.

## 3. Current implementation evidence

- `rust/src/coordinator/finalization.rs:973-991` owns `SupervisorSnapshot` with scalar `active_jobs`, `waiting_registrations`, `capacity`, `capacity_waits`, `abandoned_registrations`, `refused_registrations`, `failed_jobs`, and `last_failure`.
- `rust/src/runtime_lifecycle/diagnostics.rs:10-21` projects only `finalization_active_jobs` and `finalization_capacity` into `RuntimeDiagnosticsSnapshot`; `rust/src/runtime_lifecycle/process.rs:429-464` already reads the full snapshot for the active generation.
- `rust/src/server/health.rs:223-338` builds `/api/stats/runtime` without a top-level `finalization_supervisor` object even though `docs/api-reference.md:364` and `docs/deployment.md:2243` describe one.
- `rust/src/db/postgres.rs:124-130,265-330` bounds PostgreSQL connection acquisition with a semaphore and a 5 s timeout but records no wait count, total, or maximum, and exposes no pool capacity/in-use projection.
- `scripts/qualification_public_scale.py` generates the 51-cell matrix and runs functional-only health smokes; it has no load-matrix executor and no paced-stream 1,024/1,025 reproduction mode.
- `plans/closure/public-production/008-status.md` Section 10 finding 1 requires the reproduced grid with `capacity_waits` and `abandoned_registrations` captured and zero pending active reservations after the bounded window.

## 4. Invariants that must not regress

- No transport ceiling, runtime flavour, provider fan-in, admission default, rate default, request-path decision, schema, migration, configuration leaf, route, public status code, or dependency changes.
- `scripts/qualification_sbc.py` remains the sole physical-SBC runner and is unchanged.
- Diagnostics stay bounded and secret-free: scalar counters only, no request id, provider/account name, body, credential, DSN, raw endpoint, or raw error text; `last_failure` is exposed only as `last_failure_present: bool`.
- Every admitted request still reaches one terminal state with one reservation release; the corrective pass observes the existing M008 fix and does not add retry, reconciliation, or scheduling behavior.
- Qualification evidence remains sanitized and bounded; connection details come only from named environment variables and never appear in argv, reports, docs, or logs.
- Historical closure records, accepted ADRs, and migrations remain immutable; M008's closure record keeps its written disposition and is recorded closed in the roadmap milestone table through this corrective milestone.

## 5. Scope

### In scope

- Add a bounded `FinalizationSupervisorDiagnostics` projection to `RuntimeDiagnosticsSnapshot` and a top-level `finalization_supervisor` object to `/api/stats/runtime` (null when no process diagnostics exist).
- Add atomic PostgreSQL pool acquire/wait counters and a top-level `database_pool` projection on `/api/stats/runtime` (null for SQLite).
- Add the paced-stream 1,024/1,025 reproduction mode and real matrix execution support to `scripts/qualification_public_scale.py`.
- Execute the paced-stream 1,024/1,025 reproduction on representative Linux hardware with the shipped release binary and capture the supervisor counters plus zero pending active reservations after the bounded window.
- Update docs, tooling/Rust tests, closure record, roadmap, and registry.

### Explicitly out of scope

- Any change to the M008 convergence logic, finalization capacity (256), transport ceilings (1,024/1,024), or PostgreSQL pool size defaults.
- Any production load-matrix execution claim without real host execution; unmeasured cells stay truthful.
- Any schema migration, configuration leaf, new route, new public status, or new dependency.
- Any serving-envelope claim that exceeds the measured Linux evidence.

## 6. Required production changes

- `rust/src/coordinator/finalization.rs`: no behavior change; `SupervisorSnapshot` remains the source.
- `rust/src/runtime_lifecycle/diagnostics.rs`: add `FinalizationSupervisorDiagnostics` (scalar fields and `last_failure_present`) and include it in `RuntimeDiagnosticsSnapshot`.
- `rust/src/runtime_lifecycle/process.rs`: populate the projection from the active generation's supervisor snapshot in `ProcessRuntime::diagnostics`.
- `rust/src/server/health.rs`: include top-level `finalization_supervisor` and `database_pool` values in `runtime_status_value`; keep both bounded and sanitized.
- `rust/src/db/postgres.rs` and `rust/src/db/connection.rs`: add atomic `acquire_count`, `wait_count`, `wait_total_us`, `wait_max_us` counters, measure semaphore wait duration with `std::time::Instant`, and expose `postgres_pool_diagnostics()` with `capacity`, `in_use`, `idle`, and the counters in milliseconds.
- `scripts/qualification_public_scale.py`: add the paced-stream reproduction mode and matrix execution scaffolding that drives the shipped binary, loopback provider, and fresh database; keep functional-only behavior and report schema v1 compatible.
- `tests/tooling/fixtures/qualification/public-scale-*.toml`: only if a shipped qualification prerequisite (billing/wire surface) requires it for the matrix executor; no production config leaf.

## 7. Ordered work packages

### Work package A — Bounded diagnostics projection

Intent: make the existing supervisor and pool facts observable without adding state or behavior.

Required changes: diagnostics struct, process projection, HTTP projection, pool counters, unit/integration assertions.

Acceptance evidence: Rust tests assert the top-level keys, scalar shapes, null behavior, and that no raw failure text appears.

### Work package B — Runner paced-stream reproduction mode

Intent: execute the recorded SQLite paced-stream grid at 1,024 and 1,025 client concurrency against a real loopback stream fixture and capture supervisor counters plus pending/reservation convergence.

Required changes: runner mode, loopback provider pacing open streams, bounded convergence wait on observable database state, sanitized report section, tooling tests.

Acceptance evidence: focused tooling tests plus a real Linux host report.

### Work package C — Representative Linux reproduction and evidence

Intent: run the reproduction on the available Linux host with the release binary and record exact host/kernel/binary/fixture facts.

Required changes: host sync/build, PostgreSQL service setup as needed, reproduction run, sanitized artifact under a new evidence directory, evidence index.

Acceptance evidence: report showing 1,024 and 1,025 runs with supervisor counters and zero pending active reservations after the bounded window.

### Work package D — Documentation, closure, and gates

Intent: close the corrective pass honestly and keep guards green.

Required changes: docs updates, M020 closure record, roadmap M008 row closed through M020, registry updates, citation guard registration, full gates.

Acceptance evidence: full gates and consistent planning records.

## 8. Failure, cancellation, restart, contention semantics

- If the reproduction shows any pending row with a successful active reservation after the bounded convergence window, the cell fails and the finding stays open; no pass is fabricated.
- If the Linux host or binary is unavailable, the reproduction stays not run and the plan remains open.
- Diagnostics sampling is read-only; no sampling failure changes server behavior. `/api/stats/runtime` stays authenticated exactly as before.
- Pool counters are process-local atomics and are lost on restart; they never influence pool acquisition or admission decisions.

## 9. Compatibility and migration

No schema migration, configuration leaf, protocol change, route addition, status change, or dependency change. The two new `/api/stats/runtime` keys are additive; existing consumers and tests keep working. SQLite reports `database_pool: null`; a server without process diagnostics reports `finalization_supervisor: null`. Rollback is the reverse code change; artifacts and closure history stay immutable.

## 10. Required tests

- Rust: `rust/tests/operations_o003.rs` runtime status projection test extended for the top-level keys and scalar bounds; a focused test or existing lifecycle test asserting a live process projects scalar `finalization_supervisor` fields; pool wait counter unit test without dialing a real server where practical.
- Tooling: `tests/tooling/test_qualification_public_scale.py` matrix execution/reproduction selection, sanitization of supervisor/pool metrics, and convergence audit behavior.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Plus the exact Linux reproduction invocation recorded in the closure record and evidence index.

## 12. Documentation updates

- `docs/api-reference.md` — state the additive `finalization_supervisor` and `database_pool` objects on `/api/stats/runtime`.
- `docs/deployment.md` — state the corrective diagnostics boundary and the observed Linux reproduction result without any ceiling change.
- `architecture/deep-dive-database.md` and `architecture/deep-dive-request-lifecycle.md` — only where diagnostics are described.
- `plans/closure/public-production/020-status.md`, roadmap §12, and `plans/registry.md`.

## 13. Acceptance criteria

- `/api/stats/runtime` exposes bounded scalar `finalization_supervisor` and `database_pool` objects (null when not applicable), with no raw failure text and no change to authentication.
- The paced-stream 1,024/1,025 reproduction executes on representative Linux hardware with the shipped release binary, captures `capacity_waits` and `abandoned_registrations`, and observes zero pending requests with active reservations after the bounded convergence window.
- No production runtime flavour, ceiling, default, schema, migration, config leaf, route, status, or dependency changes; `scripts/qualification_sbc.py` remains unchanged.
- Full gates pass and the closure record/roadmap/registry are consistent.

## 14. Stop conditions

Stop and report rather than improvise when: the diagnostic projection would require changing request-path behavior or adding state; the reproduction needs a sleep-based correctness path or bypasses admission/finalization; the Linux host or PostgreSQL service is unavailable; an artifact would contain a secret, credential, DSN, prompt, body, raw endpoint, or raw address; a convergence failure is observed and cannot be attributed to the existing M008 owner.

## 15. Closure evidence required

- Exact host/kernel/architecture, commit, binary SHA-256, fixture SHA-256, and exact reproduction command; sanitized report under a new qualification evidence directory.
- Supervisor counter values before/after each concurrency run and the zero-pending-active-reservation observation with the bounded window.
- Focused Rust and tooling test results, full Rust/tooling/release-doc gates, and confirmation no production behavior changed beyond additive diagnostics.
- Closure record, roadmap M008/M020 rows, and registry updates.

## 16. Handoff notes

- The host toolchain may need `PATH=$HOME/.cargo/bin:$PATH`; sync the current working tree (including M020 edits) before building the measured binary.
- PostgreSQL connection details come only from environment variables; use a disposable local database and never print or store the DSN.
- Keep `scripts/qualification_sbc.py` untouched, tests serial (`--test-threads=1`), and historical closure records/artifacts immutable.
- The repository working tree is dirty against baseline `d61f67ae`; record that truthfully in the report and closure.
