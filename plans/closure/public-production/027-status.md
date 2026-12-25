# Public Production Milestone 027 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-27--persistence-qualification-and-guard-corrective-cycle-1`

Repository baseline reviewed: `856d6b48` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `856d6b48` — the cycle-1 corrective repairs F01–F11 with focused Rust and Python regressions, updates the M027 plan, roadmap, registry, and closure citation registration, and adds this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 027 is closed. The first post-M026 bug-hunt cycle found eleven concrete defects across persistence error mapping, finalization drain reporting, qualification sanitization and report validation, PostgreSQL qualification and guard tooling, and crash-reconciliation convergence. All eleven are corrected with path-level regressions: SQLite busy contention now maps to `DatabaseError::Busy` instead of PostgreSQL overload `BackendBusy`; the finalization drain waits for retained work to reach quiescence before reporting a recorded failure while preserving the R004 failed-generation-resident retirement contract; candidate-comparison sanitization retains numeric token metrics, redacts prose and token-like secrets, and gives colliding bounded keys deterministic unique names; report validation enforces raw bounds and unique non-empty string cell IDs before sanitization and map construction; `psql` timeouts and `OSError` failures become typed provisioning failures, active-reservation audit violations count each reservation once, and live-lease waits are required at every scenario call site; the PostgreSQL portability guard scans every PostgreSQL schema file and mixed boolean aggregates while the gating guard inventories every ignored URL-gated test; and reconciliation excludes terminal requests with active billing splits from the converged selection. During implementation the full gate exposed that the initial F02 change (comparing failures only against a drain-start count) contradicted the R004 contract `failed_finalization_keeps_old_transport_open_and_isolated`, which deliberately keeps a failed old generation resident in `FailedClose` with its transport open; the correction preserves R004 and scopes F02 to waiting for retained jobs and waiting registrations to reach quiescence before reporting the recorded failure. All focused and full repository gates pass. No schema, migration, checksum, configuration leaf, dependency, route, method, wire codec, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, historical closure, retained M009 evidence JSON, or `scripts/qualification_sbc.py` changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| F01 — SQLite busy contention maps to `DatabaseError::Busy`; PostgreSQL serialization stays `BackendBusy` | `rust/src/db/connection.rs:3997`, `rust/src/db/connection.rs:4009`, `rust/src/db/connection.rs:4024`, `rust/tests/database_compatibility.rs:575` | pass | `map_sql_error` takes the active backend; SQLite `sql::Error::Busy` reconstructs a bounded `SqliteFailure(DatabaseBusy/SQLITE_BUSY, Some(detail))` in `DatabaseError::Busy`, while PostgreSQL `Serialization` and remaining busy classifications stay `DatabaseError::BackendBusy`. The regression drives the real `sql_call` path against a second SQLite connection and asserts Busy rather than BackendBusy with no detail leak. |
| F02 — Finalization drain waits for quiescence before reporting a recorded failure while preserving the R004 retirement contract | `rust/src/coordinator/finalization.rs:1704`, `rust/src/coordinator/finalization.rs:1711`, `rust/src/coordinator/finalization.rs:1718`, `rust/src/coordinator/finalization.rs:2008`, `rust/src/coordinator/finalization.rs:2042`, `rust/src/coordinator/finalization.rs:2112`, `rust/tests/runtime_lifecycle_r004.rs:181`, `rust/tests/runtime_lifecycle_r004.rs:224` | pass | `drain_with_timeout` returns only at quiescence (`active_jobs == 0 && waiting_registrations == 0`), reports `WorkerFailure` with the retained bounded detail when `failed_jobs > 0`, and keeps the aggregate timeout branch. The per-generation failure record is unchanged, so R004 still lands the failed old slot in `FailedClose` with its transport open; the new supervisor regressions prove a recorded failure with an active job blocks the drain until the job settles, an idle recorded failure surfaces on drain, and an in-drain failure still surfaces. |
| F03/F04 — Qualification sanitization retains token metrics, redacts prose/token-like secrets, and never collides bounded keys | `scripts/qualification_public_candidate_comparison.py:48`, `scripts/qualification_public_candidate_comparison.py:87`, `scripts/qualification_public_candidate_comparison.py:100`, `scripts/qualification_public_candidate_comparison.py:176`, `scripts/qualification_public_candidate_comparison.py:361`, `scripts/qualification_public_candidate_comparison.py:375`, `scripts/qualification_public_candidate_comparison.py:384`, `scripts/qualification_public_candidate_comparison.py:395`, `scripts/qualification_public_candidate_comparison.py:413`, `tests/tooling/test_qualification_public_candidate_comparison.py:351`, `tests/tooling/test_qualification_public_candidate_comparison.py:399`, `tests/tooling/test_qualification_public_candidate_comparison.py:441`, `tests/tooling/test_qualification_public_candidate_comparison.py:449` | pass | A metric-aware key classifier preserves numeric token metrics (including nested usage fields) while still dropping credential, body, and prompt-content keys; prose secret assignments and token-like prefixes are redacted without touching ordinary metric prose; bounded keys carry a deterministic SHA-256 suffix and a collision fallback so distinct long keys survive. Unit tests cover each class and the benchmark-figure path. |
| F05 — Raw report validation enforces bounds and unique non-empty string cell IDs before transforms and map construction | `scripts/qualification_public_scale.py:896`, `scripts/qualification_public_scale.py:935`, `scripts/qualification_public_scale.py:4833`, `scripts/qualification_public_scale.py:4936`, `tests/tooling/test_qualification_public_scale.py:1582`, `tests/tooling/test_qualification_public_scale.py:1603`, `tests/tooling/test_qualification_public_scale.py:1619`, `tests/tooling/test_qualification_public_scale.py:1632` | pass | `validate_report` enforces the 128-item raw matrix bound, non-empty string unique `cell_id` values with distinct invalid/duplicate errors; `_sanitize_report` validates the raw report before sanitization and the sanitized report after; matrix execution validates before building `by_id` and `final_by_id`. Focused tests cover oversized raw matrices, duplicate and malformed IDs, and the indexing path. |
| F06 — `psql` client timeout and launch failure become typed provisioning failures | `scripts/qualification_public_scale.py:2174`, `scripts/qualification_public_scale.py:2202`, `scripts/qualification_public_scale.py:2204`, `tests/tooling/test_qualification_public_scale.py:1668` | pass | `_psql_exec` converts `subprocess.TimeoutExpired` to `ProvisioningError("postgresql_client_timeout")` and `OSError` to `ProvisioningError("postgresql_client_unavailable")`, so a hung client follows the existing recorded audit/cell failure path instead of escaping the runner. The regression uses a non-routable loopback endpoint and asserts the typed failure and recorded audit. |
| F07 — Active-reservation audit counts each violation once | `scripts/qualification_public_scale.py:3495`, `scripts/qualification_public_scale.py:3505`, `tests/tooling/test_qualification_public_scale.py:1316` | pass | The redundant `terminal_active` term is removed and `violations = active_rows + active_splits`, so an active reservation on a terminal request is counted once; the injected `active_reservation` fixture asserts exact `violation_count == 1` alongside the failure set. |
| F10 — Live node-lease waits fail closed at all four scenario call sites | `scripts/qualification_public_scale.py:3311`, `scripts/qualification_public_scale.py:3315`, `scripts/qualification_public_scale.py:3859`, `scripts/qualification_public_scale.py:3974`, `scripts/qualification_public_scale.py:4019`, `scripts/qualification_public_scale.py:4492`, `tests/tooling/test_qualification_public_scale.py:1698` | pass | `_require_live_node_leases` raises `ProvisioningError("live_node_leases_unavailable")` when the bounded wait returns false, and all four previously discarding scenario call sites use it; the focused test forces a lease-wait timeout and asserts the typed failure. |
| F08 — PostgreSQL portability guard scans every PostgreSQL schema file and mixed boolean aggregates | `tests/tooling/test_postgres_sql_portability.py:44`, `tests/tooling/test_postgres_sql_portability.py:129`, `tests/tooling/test_postgres_sql_portability.py:214`, `tests/tooling/test_postgres_sql_portability.py:226`, `tests/tooling/test_postgres_sql_portability.py:238`, `tests/tooling/test_postgres_sql_portability.py:255` | pass | The guard derives boolean columns from `CREATE TABLE` and additive `ALTER TABLE ... ADD COLUMN ... BOOLEAN` across all `rust/assets/db/postgres/*.sql` files, recognizes qualified boolean references, strips `CASE` blocks while inspecting mixed expressions, and preserves portable conditional aggregates. Self-tests fail on the previously missed forms and pass on the accepted forms. |
| F09 — PostgreSQL gating guard inventories every ignored URL-gated test and URL-absent return pattern | `tests/tooling/test_postgres_test_gating.py:22`, `tests/tooling/test_postgres_test_gating.py:40`, `tests/tooling/test_postgres_test_gating.py:54`, `tests/tooling/test_postgres_test_gating.py:124`, `tests/tooling/test_postgres_test_gating.py:151`, `tests/tooling/test_postgres_test_gating.py:169`, `tests/tooling/test_postgres_test_gating.py:275`, `tests/tooling/test_postgres_test_gating.py:373`, `tests/tooling/test_postgres_test_gating.py:387` | pass | The inventory adds the nine previously unlisted ignored tests from the PostgreSQL concurrency and multi-instance targets, recognizes the `env::var(...).is_err()` silent-return pattern, asserts ignored URL-gated function and migration-macro completeness, and adds self-tests for the new rejection/acceptance cases. |
| F11 — Terminal requests with an active billing split are not treated as converged | `rust/src/db/domains/coordinator_reconciliation.rs:91`, `rust/src/db/domains/coordinator_reconciliation.rs:98`, `rust/src/coordinator/reconciliation.rs:281`, `rust/tests/coordinator_c010.rs:753` | pass | `converged_terminal` adds a `NOT EXISTS` predicate for active `billing_reservation_splits` rows, excluding such requests from the already-converged count while preserving open-attempt and active-reservation exclusions and the no-op money path. The SQLite fixture asserts `converged_terminal_requests == 1`, the active split remains active, and no money moves. |
| No out-of-scope runtime, transport, schema, configuration, dependency, route, provider, capacity-claim, historical, or SBC change | Section 4 commands and diff checks against `856d6b48` | pass | Changes are confined to the named Rust persistence/coordinator modules and tests, the two qualification scripts and their tooling tests, the two PostgreSQL guard files, and the planning records; schema heads remain v90/v91; no configuration leaf, route, dependency, runtime flavour, ceiling, provider architecture, or capacity claim changed; historical closures, retained M009 evidence JSON, and `scripts/qualification_sbc.py` are untouched. |
| Verification gates pass | Section 4 below | pass | Format check, strict Clippy default and no-default, no-default check, full serial Rust workspace suite, focused finalization/lifecycle tests, Ruff, Pyright, full tooling suite, release-document validation, and diff checks are recorded with exact outcomes in Section 4. |
| Plan, closure, roadmap, registry, and citation guard agree | `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md`, `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, `tests/tooling/test_closure_record_citations.py:46` | pass | The plan declares `implemented`; the roadmap and registry record public-production M027 closed with this closure link and the corrected F02 wording; this record is registered in the closure citation guard. |

## 3. Production implementation evidence

- `rust/src/db/connection.rs`: `map_sql_error` is backend-aware; SQLite `sql::Error::Busy` builds a bounded `SqliteError::SqliteFailure(DatabaseBusy, SQLITE_BUSY)` detail into `DatabaseError::Busy`, while `Serialization` and the remaining busy path stay `DatabaseError::BackendBusy`; all call sites pass the connection backend.
- `rust/tests/database_compatibility.rs`: `sql_call_reports_sqlite_busy_as_busy_not_backend_busy` drives the real `sql_call` path with a competing write lock and asserts `DatabaseError::Busy` rather than `BackendBusy`.
- `rust/src/coordinator/finalization.rs`: `drain_with_timeout` evaluates quiescence first and reports `WorkerFailure` with the retained bounded detail only when `failed_jobs > 0`, keeping the aggregate timeout branch; the per-generation failure record stays the R004 retirement contract. Adds `recorded_failure_surfaces_from_an_idle_drain` and `recorded_failure_waits_for_retained_work_to_reach_quiescence` (observable fault-injector pause, no sleeps) and keeps `failure_during_active_drain_surfaces_worker_failure`.
- `scripts/qualification_public_candidate_comparison.py`: adds metric-aware token classification, expanded prose and token-like secret redaction, UTF-8-safe bounded text, and deterministic collision-safe bounded JSON keys; sanitization keeps numeric token metrics and nested usage fields.
- `scripts/qualification_public_scale.py`: validates the raw report and unique cell IDs before sanitization and before matrix ID maps; converts `psql` timeouts and launch errors to typed provisioning failures; removes the double-counted terminal-active reservation term; enforces live-lease waits through `_require_live_node_leases` at all four scenario call sites.
- `tests/tooling/test_qualification_public_candidate_comparison.py` and `tests/tooling/test_qualification_public_scale.py`: add focused regressions for the sanitizer, report validation, timeout conversion, audit count, and lease-wait timeout behavior.
- `tests/tooling/test_postgres_sql_portability.py`: scans every PostgreSQL schema file, derives boolean columns from creation and additive migration forms, recognizes qualified references, inspects mixed `CASE` and boolean `SUM` expressions, and keeps portable conditional aggregates accepted; self-tests cover the rejected and accepted forms.
- `tests/tooling/test_postgres_test_gating.py`: inventories the nine previously missing ignored URL-gated tests, adds the `env::var(...).is_err()` silent-return pattern, asserts completeness for ignored URL-gated functions and migration macros, and adds rejection/acceptance self-tests.
- `rust/src/db/domains/coordinator_reconciliation.rs` and `rust/src/coordinator/reconciliation.rs`: the `converged_terminal` predicate excludes terminal requests with an active billing split, with the owner doc naming the converged no-op selection; `rust/tests/coordinator_c010.rs` adds the SQLite fixture regression.

Not implemented by this milestone: changing the R004 failed-generation-resident retirement posture, broadening `BackendBusy` mapping into middleware/publication-read paths, adding schema/migrations/configuration leaves/routes/dependencies, rerunning a qualification matrix, or modifying historical closures, retained evidence JSON, or `scripts/qualification_sbc.py`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --lib supervisor_busy_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r004 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Focused finalization and lifecycle tests: pass — `supervisor_busy_tests` 5 passed; `runtime_lifecycle_r004` 4 passed; `coordinator_finalization` 19 passed.
- Initial full-suite run during implementation failed `runtime_lifecycle_r004::failed_finalization_keeps_old_transport_open_and_isolated` because the first F02 drain-start comparison broke the R004 failed-generation-resident contract; the corrected quiescence-before-report drain preserves R004 and the focused and full suites pass.
- Full serial Rust workspace suite: pass — 2,259 passed, 0 failed, and 63 ignored across 138 test binaries.
- `uv run ruff format --check scripts/ tests/tooling/`: pass — 126 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: pass — All checks passed.
- `uv run pyright scripts/`: pass — 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: pass — 726 passed and 1 skipped in 148.81s.
- `uv run python scripts/validate_release_docs.py`: pass — 7 docs checked, version 0.8.3, targets linux-aarch64, linux-x86_64, and macos-arm64.
- `git diff --check`: pass.
- Historical preservation: `git diff` shows no change to historical closure records, retained M009 evidence JSON, or `scripts/qualification_sbc.py`.

## 5. Invariant review

- **Backend accuracy:** SQLite busy contention stays the local `DatabaseError::Busy` class with no overload retry hint; only PostgreSQL serialization/busy remains `DatabaseError::BackendBusy`, and overload mapping stays limited to direct publication/finalization paths.
- **Retirement contract preserved:** a generation with a recorded finalization failure still fails live retirement close and stays resident in `FailedClose` with its provider transport open until process exit (R004); the drain now waits for retained jobs and waiting registrations to reach quiescence before reporting the recorded failure, and no failure is lost when it occurs during the drain.
- **Qualification evidence integrity:** reports never publish credentials, raw secrets, or dropped token/prompt metrics; sanitization is deterministic, bounded, and collision-safe; raw validation rejects out-of-bounds or duplicate identity before any transform or map building.
- **Truthful failure accounting:** `psql` timeouts and launch failures become typed provisioning failures, each active-reservation violation counts once, and every scenario live-lease wait fails closed when the bound expires.
- **Guards fail closed:** the portability guard covers every PostgreSQL schema file, qualified boolean references, and mixed aggregates; the gating guard inventories every ignored URL-gated test and rejects silent URL-absent returns.
- **Reconciliation semantics:** only the converged-terminal selection changes; active-split cleanup and posting semantics and money movement are unchanged.
- **Scope and immutability:** no schema, migration, checksum, configuration, route, protocol, dependency, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, historical closure, retained evidence JSON, or `scripts/qualification_sbc.py` change.

## 6. Failure and recovery review

- **SQLite contention:** a contended write still surfaces `DatabaseError::Busy` with bounded detail; existing SQLite transaction retry behavior is unchanged, and the change restores the documented non-overload class.
- **Finalization close and shutdown:** a drain over a recorded failure waits for retained work to finish (bounded by the close timeout) before reporting `WorkerFailure`; retirement close keeps the failed slot resident and process shutdown's forced close remains the only path that releases its transports.
- **Qualification runner:** a `psql` timeout or launch failure now records a typed provisioning failure and keeps the audit/report path; malformed raw reports fail closed before publication; a missing live lease raises instead of being ignored.
- **Guard behavior:** new PostgreSQL migrations or newly ignored URL-gated tests fail the guards rather than silently escaping coverage; accepted portable aggregates still pass.
- **Reconciliation:** a terminal request with an active split is selected for convergence instead of being skipped; concurrent reconciliation and restart behavior remain idempotent and bounded.

## 7. Migration and compatibility review

No schema, migration, baseline, checksum, manifest, configuration leaf, dependency, route, method, or public API changed; SQLite head v90 and PostgreSQL head v91 remain. SQLite callers that previously received `BackendBusy` on local lock contention now receive the documented `Busy` class with the same bounded detail; PostgreSQL overload classification is unchanged. Qualification report validation is stricter for invalid or duplicate raw input, previously dropped token metrics are retained, and secrets are redacted; existing valid reports remain compatible. Reconciliation changes only which terminal requests enter the convergent selection. Rollback removes the additive mapper argument, drain ordering, sanitizer/validator/runner changes, guard extensions, predicate, tests, and planning updates with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, CSRF, audit-session, public-route, or disclosure behavior changed.
- Sanitizer changes reduce secret exposure by redacting prose secret assignments and token-like values while retaining numeric metrics; bounded keys carry deterministic hashes rather than truncation collisions; text truncation is UTF-8 safe.
- Qualification reports keep secrets out of published artifacts; PostgreSQL URLs remain environment-only and no DSN or credential appears in argv, output, reports, or docs.
- Reconciliation and persistence error mapping keep bounded, secret-free detail; no new SQL or schema surface is introduced.
- Guards are development-time only and require no database access; where PostgreSQL is exercised, credentials stay environment-supplied and disposable.

## 9. Documentation and operations

- `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md` declares `implemented` and records the corrected F02 quiescence-before-failure-report semantics and R004 preservation.
- `plans/subsystems/public-production-roadmap.md` marks public-production M027 closed, adds the M027 milestone body and closure note with the corrected F02 wording, and updates the status table row.
- `plans/registry.md` records public-production M027 implemented/closed with this closure link and updated wording, and keeps the Public production summary row at M001–M027 closed except M008's recorded condition.
- `tests/tooling/test_closure_record_citations.py` registers this record in `CLOSURE_RECORDS`.
- No operator-facing documentation change was required: the SQLite-busy and overload wording already states the non-overload SQLite class; the R004 retirement posture and fail-closed qualification behavior remain as documented.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The per-generation finalization failure record remains the R004 retirement contract: a generation that recorded any finalization failure still fails live retirement close and keeps its provider transport open until process restart. | Operators must treat a failed old generation as resident; repeated generations with failed finalizations can consume retiring-slot capacity until a restart clears it. | Restart to clear the failed-generation backlog; changing the retirement posture itself requires a separate plan or ADR with its own evidence. |
| low | The PostgreSQL URL-gated tests, including the nine inventory additions, still require `EGGPOOL_TEST_POSTGRES_URL`; without it the local full suite skips them and only the inventory guard and self-tests verify gating completeness. | The gating guard and test inventory are verified, while live PostgreSQL execution of the gated targets remains environment-dependent outside this corrective. | Run the gated PostgreSQL suite where a disposable PostgreSQL service is available; treat any mismatch as a new finding with its own evidence. |
| low | Qualification sanitizer and runner fixes are covered by deterministic Python unit tests; no new qualification matrix or retained report regeneration was performed. | Retained qualification evidence is unchanged; fresh live qualification output was not produced by this cycle. | Treat retained reports as historical evidence and run a qualification cycle when fresh measured evidence is required. |

No critical or high finding is open. The medium finding records the preserved R004 retirement posture, not an unresolved correctness defect, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M027 is implemented and closed: SQLite lock contention stays a local busy class rather than an overload signal, the finalization drain waits for retained work to reach quiescence before reporting a recorded failure while the R004 failed-generation-resident close contract is preserved, qualification sanitization retains token metrics without leaking secrets or colliding keys, raw validation enforces bounds and unique cell IDs before publication, `psql` timeouts and launch failures, reservation audit counts, and live-lease waits are recorded honestly, the PostgreSQL portability and gating guards cover the proven gaps, and reconciliation excludes terminal requests with active billing splits from converged selection. Focused and full repository gates pass. No schema, migration, configuration, dependency, route, runtime, transport-ceiling, provider, capacity-claim, historical-closure/evidence, or `scripts/qualification_sbc.py` change landed; the roadmap remains closed.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` marks public-production M027 closed with this closure link, the M027 body, and the closure note carrying the corrected F02 semantics.
- `plans/registry.md` records public-production M027 as implemented with this closure link and the corrected F02 wording, and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
