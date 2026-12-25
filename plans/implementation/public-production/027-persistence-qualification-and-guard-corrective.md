# Public Production Milestone 27 — Persistence, qualification and guard corrective (cycle 1)

Status: implemented

Repository baseline: `856d6b48` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-27--persistence-qualification-and-guard-corrective-cycle-1`
- `plans/subsystems/public-production-roadmap.md#milestone-26--overload-backendbusy-mapping-and-operator-scaling-guidance`
- `plans/subsystems/public-production-roadmap.md#milestone-24--postgresql-pool-coherence-and-qualification-evidence-corrective`

Improvement references (corrective plan; original plans and closures):

- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md` and `plans/closure/public-production/026-status.md`
- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` and `plans/closure/public-production/020-status.md`
- `plans/implementation/public-production/021-postgresql-shared-sql-read-path-compatibility-corrective.md` and `plans/closure/public-production/021-status.md`
- `plans/implementation/public-production/022-crash-reconciliation-billing-split-release-corrective.md` and `plans/closure/public-production/022-status.md`
- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` and `plans/closure/public-production/023-status.md`
- `plans/implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md` and `plans/closure/public-production/024-status.md`
- `plans/implementation/public-production/025-postgresql-coordination-hot-path-scaling-improvement.md` and `plans/closure/public-production/025-status.md`
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md` and `plans/closure/public-production/009-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep storage topology, fail-closed public gates, settlement evidence, and truthful qualification evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — overload, qualification, and scaling claims must match measured facts without claiming an unmeasured capacity guarantee.
- `plans/001-terminology-and-domain-model.md` — maintain the persistence, qualification, and public-serving vocabulary.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — shared persistence and bounded PostgreSQL pool.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — multi-instance public serving over shared PostgreSQL.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — measured ceilings/runtime flavour remain unchanged and degradation is documented honestly.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite one connection/gate/worker and WAL/NORMAL boundaries remain unchanged.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement evidence and reconciliation money semantics remain unchanged.

Primary class: infrastructure

## 1. Objective

Correct the eleven evidence-backed defects found in the first post-M026 bug-hunt cycle: restore backend-accurate SQLite busy classification, make the finalization drain wait for retained work to reach quiescence before reporting a recorded failure while preserving the R004 failed-generation-resident close contract, make qualification sanitization and report validation lossless and publication-safe, make PostgreSQL qualification and guard tooling fail closed and honest, and close the reconciliation active-split convergence gap. Land regression coverage that exercises the production paths and guard behavior, with no schema, migration, configuration, protocol, runtime, transport-ceiling, provider, or capacity-claim change.

## 2. Why this milestone is ready

M009, M020–M026 are implemented and closed, so the persistence, finalization, qualification, and planning surfaces are stable and bounded. Every finding in this corrective plan was reproduced against the current tree and is locally repairable without an architecture decision or new dependency. The repairs are testable with focused Rust and Python targets, existing deterministic fixtures, and the existing serial/gate matrix. No schema migration, new configuration leaf, accepted-ADR change, or external service is required.

## 3. Current implementation evidence and unclosed findings

This corrective plan closes the following findings recorded in the cycle-1 audit. Each finding names its reproduction/evidence and why the earlier verification missed it:

- **F01 — SQLite busy misclassified as PostgreSQL overload (high).** `rust/src/db/connection.rs:3976` maps both `sql::Error::Busy` and `sql::Error::Serialization` to `DatabaseError::BackendBusy`; SQLite creates `Busy` and PostgreSQL creates `Serialization` (`rust/src/db/sql.rs:99-135`, `:177`, `:1769`). Earlier M026 tests covered the endpoint mapping with a directly constructed `DatabaseError::Busy` and a legacy `with_transaction` path, not the real `sql_call`/checked-transaction mapping.
- **F02 — Finalization drain reports a recorded failure before retained work settles (high).** `rust/src/coordinator/finalization.rs:1240`, `:1704-1719`, `:1771-1774`; `rust/src/runtime_lifecycle/generation.rs:286-309`. `drain_with_timeout` returned `FinalizationDrainError::WorkerFailure` on the first poll whenever any earlier job had failed, without waiting for active jobs or waiting registrations, so close could report a failed drain while retained finalization was still running and `force_close` could release transports under it. The per-generation failure record itself is the R004 retirement contract (`rust/tests/runtime_lifecycle_r004.rs:181-243`: a failed retained finalization keeps the old generation resident in `FailedClose` with its transport open), which the audit initially misread as poisoning; the correction preserves that contract and makes the drain wait for quiescence before reporting the failure. Existing tests did not exercise a recorded failure while another job or waiting registration remained.
- **F03 — Candidate-comparison sanitizer drops token/prompt metrics (high).** `scripts/qualification_public_candidate_comparison.py:34-49`, `:316-318`, `:379-405`. Substring matching on `token` and `prompt` deletes `input_tokens`, `output_tokens`, `prompt_tokens`, `token_count`, and nested usage metrics, and can make `_benchmark_figures` lose evidence. Sanitizer tests covered obvious secret keys, not numeric token metrics.
- **F04 — Candidate-comparison sanitizer leaks prose secrets and collides bounded keys (high).** `scripts/qualification_public_candidate_comparison.py:58-60`, `:304-339`. Assignment regexes require `key:value`/`key=value`, missing prose such as `the password is hunter2`, and bounded keys sharing the first 512 bytes overwrite one another. Existing tests did not cover prose patterns or prefix-colliding JSON keys.
- **F05 — Report validation runs after sanitization and accepts duplicate cell IDs (high).** `scripts/qualification_public_scale.py:896-953`, `:4809`, `:4825`, `:4923`. `write_report` sanitizes before validation, so an oversized matrix can be silently truncated to the 128-item bound, and duplicate `cell_id` values are accepted and collapsed in `by_id`/`final_by_id`. Existing report tests used small unique-ID fixtures.
- **F06 — `psql` timeout escapes runner error handling (medium).** `scripts/qualification_public_scale.py:2166-2192`, `:2214-2240`, `:3742-3778`, `:4742-4761`, `:5299-5305`. `subprocess.TimeoutExpired` is not converted at `_psql_exec`, so a hung client bypasses audit/cell failure handling and can prevent report publication. Existing tests did not force a timeout.
- **F07 — Active-reservation audit double counts terminal active rows (medium).** `scripts/qualification_public_scale.py:3475-3501`. `violations = active_rows + terminal_active + active_splits` counts an active reservation on a terminal request twice; the existing fault test asserted only the failure set.
- **F08 — PostgreSQL portability guard gaps (medium).** `tests/tooling/test_postgres_sql_portability.py:29-64`. The guard scans only `087_postgres_baseline.sql`, misses later paired PostgreSQL migrations such as `091_capacity_policy.sql`, ignores qualified boolean references, and skips every `SUM` containing `CASE` even when boolean arithmetic is mixed outside the `CASE`. Existing self-tests exercised only the narrow accepted/forbidden forms.
- **F09 — PostgreSQL gating inventory gaps (medium).** `tests/tooling/test_postgres_test_gating.py:15-62`, `:98-114`. Nine ignored URL-gated tests in `rust/tests/postgres_concurrency.rs` and `rust/tests/multi_instance.rs` are missing from the inventory, and the URL-absent return pattern omits the `env::var(...).is_err()` form. There was no completeness assertion over ignored URL-gated functions.
- **F10 — Scenario restarts discard live-lease wait result (low).** `scripts/qualification_public_scale.py:3278-3295`, call sites at `:3847`, `:3962`, `:4007`, `:4480`. `_wait_live_node_leases` returns a boolean that four scenario paths ignore, so a lease timeout can be silently accepted. Focused tests did not pin those callers.
- **F11 — Reconciliation treats terminal requests with active splits as converged (low).** `rust/src/db/domains/coordinator_reconciliation.rs:91-103`; `rust/src/coordinator/reconciliation.rs:261-282`. `converged_terminal` excludes open attempts and active reservations but not active `billing_reservation_splits`, so a terminal request with an active split can be skipped by convergence selection. Existing reconciliation fixtures did not seed that shape.

Why verification missed these: M026's focused tests validated the error mapping at the endpoint/constructed-variant seam rather than through the backend-aware SQL mapper; the finalization tests paused only one job and never combined a recorded failure with active or waiting retained work; qualification sanitizer tests exercised direct secret keys rather than the metric/substring boundary and prose; report/runner tests omitted raw-size and timeout faults; guard self-tests covered only the baseline and simple boolean aggregates; and reconciliation tests omitted terminal-plus-active-split rows. This corrective adds path-level regressions and guard self-tests rather than weakening any invariant.

## 4. Invariants that must not regress

- PostgreSQL `DatabaseError::BackendBusy` is the only overload signal mapped to HTTP 503/`Retry-After: 5`/`service_busy`; mapping remains limited to direct publication/finalization paths, and SQLite busy is `DatabaseError::Busy` with no retry hint.
- A finalization failure in a generation surfaces from retirement close as `FinalizationDrainError::WorkerFailure`, keeping the R004 failed-generation-resident posture (failed slot in `FailedClose`, provider transport open until process exit); the drain waits for retained jobs and waiting registrations to reach quiescence before reporting the recorded failure, and no failure is lost when it occurs during the drain.
- Qualification reports never publish credentials, raw secrets, or dropped token/prompt metrics; sanitization is deterministic, bounded, and collision-safe; validation checks the raw report's limits and identity uniqueness before any transform.
- Qualification failures remain truthful: a timeout, missing lease, duplicate cell, invalid report, or audit violation is recorded or raised through the existing report path rather than silently ignored.
- Query/reconciliation semantics and money movement stay unchanged; the reconciliation predicate only excludes terminal requests with active splits from the already-converged set.
- No schema, migration, checksum, configuration leaf, route, protocol, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, or historical closure/evidence JSON changes; `scripts/qualification_sbc.py` stays unchanged.
- Strict Clippy `-D warnings`, default and no-default check/clippy parity, serial Rust tests, Ruff, Pyright, tooling pytest, release-doc validation, and `git diff --check` remain green.

## 5. Scope

### In scope

- Backend-aware SQL-row error mapping in `rust/src/db/connection.rs` for F01 and a real SQLite path regression.
- Finalization drain quiescence-before-failure-report change in `rust/src/coordinator/finalization.rs` for F02 and supervisor regressions.
- Qualification sanitizer fixes in `scripts/qualification_public_candidate_comparison.py` for F03/F04 and focused regression tests.
- Qualification runner report validation, `psql` timeout conversion, active-reservation audit count, and live-lease wait enforcement in `scripts/qualification_public_scale.py` for F05/F06/F07/F10 and focused tests.
- PostgreSQL portability and gating guard repairs in `tests/tooling/test_postgres_sql_portability.py` and `tests/tooling/test_postgres_test_gating.py` for F08/F09 and guard self-tests.
- Reconciliation active-split predicate in `rust/src/db/domains/coordinator_reconciliation.rs` for F11 and a SQLite fixture regression.
- Planning registration, closure record, and citation registration for this corrective milestone.

### Explicitly out of scope

- Broadening `BackendBusy` mapping into middleware/publication-read paths.
- New runtime/transport ceilings, provider changes, shared capacity queue, new schema/indexes, migrations, configuration leaves, or capacity qualification reruns.
- Reworking `scripts/qualification_sbc.py`, historical closure records, retained evidence JSON, or accepted ADRs.
- Altering settlement money semantics beyond excluding active-split terminal requests from the converged selection.

## 6. Required production changes

- **F01, `rust/src/db/connection.rs`:** make the SQL error mapper aware of the active backend. Map SQLite `sql::Error::Busy` to `DatabaseError::Busy` using a bounded `SqliteFailure` with `DatabaseBusy`/`SQLITE_BUSY` and the existing detail, while PostgreSQL `sql::Error::Serialization` (and any PostgreSQL-only busy classification) remains `DatabaseError::BackendBusy`. Preserve public error types and secret-free detail bounds; do not change SQLite transaction retry behavior beyond the mapped class.
- **F02, `rust/src/coordinator/finalization.rs`:** evaluate `active_jobs == 0 && waiting_registrations == 0` first in `drain_with_timeout`; only at quiescence report `WorkerFailure` when `failed_jobs > 0` (using the retained `last_failure` detail), otherwise return the snapshot. Keep the per-generation failure record and the R004 failed-generation-resident close contract unchanged: a generation that recorded a failure still fails retirement close and keeps its transport open until process exit. Preserve the timeout branch (aggregate active + waiting count) and the bounded retry policy.
- **F03/F04, `scripts/qualification_public_candidate_comparison.py`:** replace substring secret filtering with a metric-aware key classifier that preserves known numeric token metrics (including nested usage fields) while dropping credential/body/prompt-content keys. Extend prose redaction for natural-language secret assignments and quoted/token-like values without touching ordinary metric prose. Make bounded JSON keys collision-safe using a deterministic hash suffix so distinct long keys remain distinct and stable.
- **F05/F06/F07/F10, `scripts/qualification_public_scale.py`:** validate the raw report's item bounds, schema, and unique non-empty string `cell_id` values before `_sanitize_report`; reject duplicate IDs before map construction in `_run_matrix_execution`; catch `subprocess.TimeoutExpired` in `_psql_exec` and raise a typed `ProvisioningError("postgresql_client_timeout")`; count each active-reservation violation once while retaining diagnostic detail; add a `_require_live_node_leases`-style helper that raises `ProvisioningError("live_node_leases_unavailable")` on timeout and use it at all four scenario call sites.
- **F08/F09, tooling guards:** scan every `rust/assets/db/postgres/*.sql` PostgreSQL schema/migration file, derive boolean columns from creation and additive migration forms, inspect qualified references and mixed `CASE`/boolean `SUM` expressions, and expand the gating inventory with the nine missing tests plus the `env::var(...).is_err()` return pattern and a completeness check. Keep the guards portable and deterministic without changing CI selectors unless a discovered gap proves necessary.
- **F11, `rust/src/db/domains/coordinator_reconciliation.rs`:** add a `NOT EXISTS` predicate that excludes terminal requests having an active `billing_reservation_splits` row from `converged_terminal`, preserving existing open-attempt/active-reservation exclusions and the coordinator's no-op money semantics. Update the owner documentation in `rust/src/coordinator/reconciliation.rs` only if the current wording needs to name the active-split condition.

## 7. Ordered work packages

### Work package A — Backend-accurate SQLite busy mapping (F01)

Intent: ensure SQLite lock contention stays `DatabaseError::Busy` on the real SQL path while PostgreSQL overload stays `BackendBusy`.

Required changes: backend-aware mapper in `rust/src/db/connection.rs`; bounded `SqliteFailure` construction; preserve existing call sites and error detail policy.

Acceptance evidence: a deterministic SQLite fixture that reaches `map_sql_error` through `sql_call`/checked transaction produces `DatabaseError::Busy` (not `BackendBusy`), existing endpoint/overload tests still pass, and no database error detail leaks.

### Work package B — Finalization drain quiescence before failure reporting (F02)

Intent: make a drain report a recorded finalization failure only after retained work reaches quiescence, preserving the R004 failed-generation-resident retirement contract.

Required changes: check quiescence before reporting `failed_jobs > 0` in `drain_with_timeout`; retain `last_failure` diagnostics and the per-generation failure record; keep retirement close and `force_close` behavior unchanged.

Acceptance evidence: focused supervisor tests prove (1) a recorded failure plus an active job does not return until the retained work settles, (2) an idle drain over a recorded failure still returns `WorkerFailure` with the bounded detail, and (3) the unchanged R004 lifecycle suite still keeps the failed old slot in `FailedClose` with its provider transport open.

### Work package C — Candidate-comparison sanitizer correctness (F03/F04)

Intent: sanitize qualification comparison evidence without deleting token metrics, leaking prose secrets, or losing colliding bounded keys.

Required changes: metric-aware key policy, prose secret redaction, deterministic collision-safe bounded keys.

Acceptance evidence: focused Python tests cover nested token/usage metrics surviving sanitization and benchmark figure preservation, prose secret redaction, and distinct long keys with a shared prefix both surviving with stable hashed names.

### Work package D — Qualification runner validation and failure accounting (F05/F06/F07/F10)

Intent: make report validation, PostgreSQL client timeout handling, reservation audit counts, and lease-wait enforcement accurate and observable.

Required changes: raw report validation and unique `cell_id` enforcement before sanitize/map construction; timeout conversion; single-count active reservations; required live-lease helper at all scenario call sites.

Acceptance evidence: focused tests cover a >128-cell raw report rejection, duplicate/malformed cell IDs, forced `_psql_exec` timeout conversion into a recorded failure rather than runner abort, exact violation count for an active terminal reservation, and a lease-wait timeout raising the typed provisioning failure at scenario call sites.

### Work package E — PostgreSQL guard completeness (F08/F09)

Intent: make static guards catch later paired migrations, mixed boolean aggregates, and every ignored URL-gated test.

Required changes: scan all PostgreSQL schema files, improve boolean-column and SUM expression analysis, add missing gating inventory entries and URL-absent pattern, add completeness self-tests.

Acceptance evidence: guard self-tests fail on the previously missed forms and pass on the current tree; `test_postgres_sql_portability.py` and `test_postgres_test_gating.py` pass.

### Work package F — Reconciliation active-split convergence (F11)

Intent: terminal requests with an active billing split are not treated as already converged.

Required changes: active-split `NOT EXISTS` predicate in `converged_terminal`; owner documentation update only if required.

Acceptance evidence: a SQLite fixture test seeds a terminal request with an active split and proves the reconciliation selection no longer treats it as converged while existing no-op money behavior stays intact.

### Work package G — Registration, closure, and verification

Intent: record the corrective milestone and prove the complete gate matrix.

Required changes: register this plan in `plans/registry.md` and the public-production roadmap; after implementation, create the M027 closure record, add its path to `CLOSURE_RECORDS`, update statuses, and run all focused and repository gates.

Acceptance evidence: registry/roadmap/plan/closure status consistency, closure citation guard, focused tests, full serial Rust suite, no-default check/clippy, Ruff/Pyright/tooling pytest/release docs, and `git diff --check` all pass; commit and push the completed cycle.

## 8. Failure, cancellation, restart, contention semantics

- SQLite busy remains the retryable local contention class; PostgreSQL serialization/busy remains backend overload only on direct publication/finalization paths. No mapping broadening into middleware reads.
- Finalization drain waits for active jobs and waiting registrations to reach quiescence before reporting a recorded failure; a failure recorded during the supervisor's lifetime makes the drain return `WorkerFailure`, and the timeout branch reports the unresolved aggregate count. Cancellation and timeout paths keep their existing wake/drain ownership; tests synchronize on the observable fault-injector boundary and bounded timeout polling, not fixed sleeps.
- Report validation rejects malformed raw reports before any transform and fails closed on duplicate cells; timeout conversion records a failing audit/cell without losing completed report data; lease-wait failure raises a provisioning failure rather than proceeding.
- Reconciliation remains a bounded selection change; active split cleanup/posting semantics and crash-restart money invariants are unchanged.
- Guards fail closed on new PostgreSQL migrations, mixed aggregate forms, or newly ignored URL-gated tests; they must not weaken existing portable patterns or require database access.

## 9. Compatibility and migration

No schema, migration, checksum, configuration, protocol, or public API change lands. SQLite `DatabaseError::Busy` remains the existing public error class; mapping correction restores documented behavior. Documentation/sanitizer changes preserve report field semantics for existing reports except that previously dropped metric keys are retained and secrets are redacted. Qualification report consumers see stricter validation for invalid/duplicate raw input and clearer timeout/lease failures. No legacy path removal or data migration is required.

## 10. Required tests

- Rust: focused `database_compatibility` regression through the real SQLite error mapping path; `supervisor_busy_tests` idle-drain failure and recorded-failure-with-active-job quiescence tests plus the per-generation retirement-close (`runtime_lifecycle_r004`) and `coordinator_finalization` suites; reconciliation SQLite fixture test (existing `coordinator_c010`/reconciliation target as appropriate). Keep all runs serial with `--test-threads=1` and synchronize on observable fixture boundaries, not sleeps.
- Python: `tests/tooling/test_qualification_public_candidate_comparison.py` for F03/F04; `tests/tooling/test_qualification_public_scale.py` for F05/F06/F07/F10; `tests/tooling/test_postgres_sql_portability.py` for F08; `tests/tooling/test_postgres_test_gating.py` for F09. Tests must exercise the real code paths and prove the previous false-negative/false-positive behavior.
- Guard/planning: `test_plan_status_consistency.py`, `test_milestone_identifiers.py`, `test_closure_record_citations.py`, and the full tooling suite.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Focused commands during implementation: `cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --lib supervisor_busy_tests -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test coordinator_c010 -- --test-threads=1`; `uv run pytest tests/tooling/test_qualification_public_candidate_comparison.py tests/tooling/test_qualification_public_scale.py tests/tooling/test_postgres_sql_portability.py tests/tooling/test_postgres_test_gating.py -q --tb=short`. PostgreSQL tests remain URL-gated through environment variables only; no DSN in argv/output.

## 12. Documentation updates

- Update `docs/deployment.md` only if the SQLite-busy/overload wording needs an explicit correction; keep it consistent with `docs/api-reference.md` and M026's no-capacity-SLA boundary.
- Record the corrective milestone in `plans/subsystems/public-production-roadmap.md` and `plans/registry.md`; create `plans/closure/public-production/027-status.md` after implementation and register it in `tests/tooling/test_closure_record_citations.py`.
- Keep architecture deep dives unchanged unless implementation evidence requires a precise correction; do not duplicate deep-dive detail into `AGENTS.md`.

## 13. Acceptance criteria

- All eleven findings F01–F11 are fixed and mapped to passing focused regressions; each fix is reachable on the real production/guard path rather than only through a constructed helper.
- SQLite busy is `DatabaseError::Busy` and remains non-overload; PostgreSQL `BackendBusy` mapping is unchanged and narrow.
- A recorded finalization failure surfaces from an idle drain and from retirement close (R004 failed-generation-resident preserved), while a drain with retained work waits for quiescence before reporting the failure.
- Qualification sanitization preserves token metrics, redacts prose secrets, and preserves colliding bounded keys; raw reports enforce bounds and unique IDs before sanitization.
- Qualification `psql` timeouts, active-reservation counts, and live-lease timeouts are recorded honestly; portability and gating guards cover the proven gaps.
- Reconciliation excludes terminal requests with active billing splits from converged selection without changing money movement.
- All focused and full verification gates pass; no schema/config/runtime/transport/provider/capacity-claim/historical-closure/qualification-SBC change lands; M027 closes with registered evidence and commit/push.

## 14. Stop conditions

Stop and report rather than improvise when: a fix requires a new schema migration, configuration leaf, public protocol change, or ADR decision; F01 cannot be fixed without broadening `BackendBusy` mapping beyond direct publication/finalization; F02's failure semantics conflict with an existing closure invariant; a sanitizer change would publish new secret classes or drop required metrics; a guard fix needs a CI workflow selector change beyond the existing gated targets; F11 requires changing settlement money semantics; or any change would alter runtime/transport ceilings or historical evidence/closure records.

## 15. Closure evidence required

The M027 closure record must enumerate F01–F11 with exact code/test evidence, state the backend-aware mapping and real-path test, the drain quiescence and R004 failure-report tests, sanitizer/report/runner behaviors, guard self-tests, and reconciliation fixture result. It must list every verification command and outcome, confirm no schema/migration/configuration/runtime/ceiling/provider/capacity-claim/historical-evidence/SBC change landed, and record the registry/roadmap/citation updates.

## 16. Handoff notes

Use the existing `tools.read`/`tools.edit` ownership and serial test discipline. Keep `scripts/qualification_public_candidate_comparison.py` and `scripts/qualification_public_scale.py` changes surgical; these are large non-shipping tools and must not gain new dependencies or nondeterminism. Do not introduce fixed sleeps or yield-count loops; use existing fixture synchronization. For PostgreSQL-gated tests, do not require a live URL for guard/self-test coverage; use disposable environment variables only when a focused live run is explicitly selected. Preserve the user's uncommitted work if any appears, keep historical closure records byte-identical, and commit/push only after every gate passes.
