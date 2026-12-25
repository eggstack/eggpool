# Public Production Milestone 22 — Crash reconciliation billing split release corrective

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-22--crash-reconciliation-billing-split-release-corrective`
- `plans/subsystems/public-production-roadmap.md#milestone-8--pending-request-convergence-at-high-concurrency`
- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`

Corrective references:

- `plans/implementation/public-production/004-port-money-budget-and-admission-persistence.md` and `plans/closure/public-production/004-status.md`
- `plans/implementation/public-production/008-pending-request-convergence-at-high-concurrency.md` and `plans/closure/public-production/008-status.md`
- `plans/implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md` and `plans/closure/public-production/015-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 4 keeps SQLite's local gate and behavior unchanged; invariant 14 keeps billing settlement evidence authoritative.
- `plans/000-long-term-specification.md#5-performance-posture` — this corrective makes no capacity claim.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — admission splits reserve plan/prepaid funds and settlement/release is the money-moving boundary.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — one shared persistence contract and one SQL implementation execute on both SQLite and PostgreSQL.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — reconciliation remains safe across nodes sharing one PostgreSQL database.

Primary class: invariant

## 1. Objective

Close the crash-recovery gap that leaves `billing_reservation_splits` rows in `state = 'active'` after startup reconciliation interrupts their requests, so durable crash state converges on both SQLite and PostgreSQL without moving money, changing schema, or replaying work.

## 2. Why this milestone is ready

`public-production` M004, M008, and M015 are closed through their original closure records, and the M020 reproduction condition is observed. Representative Linux hardware and real PostgreSQL are available through the operator-supplied host. This corrective resolves a defect exposed by the M009 representative matrix; no hard dependency is open. It does not reopen M004, M008, or M015: their closure records stay immutable and this new plan records the corrective finding and regression guards.

## 3. Current implementation evidence

The full matrix stopped at cell 8, `sqlite_single-paced_stream-c64-scenario-node_kill`, with `status_category: convergence_window_exceeded` after 30 seconds:

- `pending_requests: 0`, `active_reservations: 0`, `active_splits: 7`.
- The correctness audit reported `active_reservations: fail`, category `active_reservations_stranded`, `observed_count: 0`, `violation_count: 7`.
- The restarted node was healthy and ready; the supervisor reported zero abandoned or waiting registrations. The 7 split rows, not request or reservation state, kept convergence false.

Root cause: `rust/src/db/domains/coordinator_reconciliation.rs` `fix_bounded` releases `requests`, `reservations`, `request_attempts`, `user_budget_reservations`, and `instance_budget_reservations` for crashed state, but never releases active `billing_reservation_splits`. Normal finalization settles a billable split or releases a non-billable split through `billing_ledger` (`rust/src/db/domains/coordinator_finalization.rs` `settle_usage` / `release_split`), while startup reconciliation bypasses finalization and therefore leaves split rows active. `billing_ledger::active_holds` excludes expired rows from balance arithmetic, but the durable row remains `state = 'active'`, and the M009 active-split audit counts every active split row.

### Why the original verification missed this finding

M004 verified the typed reconciliation operations and their counts for requests, reservations, attempts, and budget holds; its fixtures did not seed billing reservation splits. M008 verified convergence of pending requests and active reservations, and its restart/crash tests did not assert split rows. M015 verified `release_split` and `settle_usage` through normal finalization, cancellation, and expiry paths, not through startup `CrashReconciler::fix_bounded`; its tests exercised the ledger methods directly or via finalization. The M019 functional-only smoke never killed an in-flight node with active admitted billing splits. Only the representative matrix node-kill cell exercised a hard process kill with active splits and then audited all active splits.

## 4. Invariants that must not regress

- Startup crash reconciliation remains bounded per table, conditional on current state, idempotent, and free of inserts, replay, scheduling, or hydration of process-local state.
- Reconciliation moves active splits on interrupted requests to `released` with `released_at` recorded and posts no ledger entry, mutates no balance cache, folds no usage, and grants no credit. Unknown usage stays unknown.
- Settled or released splits, completed requests, and live finalization outcomes keep their existing semantics; `settle_usage` and `release_split` are unchanged.
- One shared persistence contract and one SQL implementation serve SQLite and PostgreSQL; no transpiler, duplicated query, new compatibility function, schema migration, or config leaf is introduced.
- Diagnostics and reports remain bounded, scalar, and secret-free; no database URL, credential, token, prompt, body, raw endpoint, or provider payload is recorded.
- Historical closure records and accepted ADRs remain immutable. M021 remains limited to shared-SQL read-path portability.

## 5. Scope

### In scope

- Classify pending and already-interrupted requests that still hold an active billing reservation split.
- Release up to the batch limit active splits belonging to `interrupted` requests in the same reconciliation transaction, selecting active split rows directly by `request_id` through the portable SQL shared by SQLite and PostgreSQL.
- Add the released-split count to `ReconciliationReport` and `StartupRecoveryReport`, and include it in `fixed_total()`, `truncated`, and `converged`.
- Add SQLite and PostgreSQL crash-reconciliation regression tests covering fresh crash splits, already-interrupted leftovers, bounded batches, idempotency, and no money movement.
- Update database/billing/request-lifecycle architecture notes, deployment notes, operation metadata, and planning records.
- Rebuild the representative-host release binary, rerun the M020 reproduction with the final binary, and rerun the full M009 matrix after this fix.

### Explicitly out of scope

- Any schema migration, table/column/index/check/trigger change, manifest/checksum change, or data conversion.
- Any configuration, route, HTTP status, protocol, dependency, runtime flavor, transport ceiling, admission default, billing pricing/settlement rule, budget rule, or coordination behavior change.
- Changing normal finalization, `settle_usage`, or `release_split` behavior, including expired-split settlement policy.
- Reopening or rewriting M004, M008, M015, or any other historical closure.
- Claiming M009 envelope or capacity results in this milestone's closure; M009 closure owns that evidence.

## 6. Required production changes

- `rust/src/db/domains/coordinator_reconciliation.rs`:
  - Add bounded classification counts for pending requests and interrupted requests holding an active billing reservation split.
  - Release bounded active splits whose request is `interrupted` inside the existing `fix_bounded` transaction, using the shared SQL row-lock clause and a deterministic `ORDER BY request_id LIMIT ?1` subquery; do not release splits for still-pending requests in the same pass.
  - Return the count from `fix_bounded` and update the operation-spec constraint text to name billing reservation splits.
- `rust/src/coordinator/reconciliation.rs`: add the split count and classification fields to the report types; include the split count in `fixed_total()`, `truncated`, and `converged`; update the reconciliation module documentation without changing policy.
- `rust/src/runtime_lifecycle/recovery.rs`: aggregate the split count into `StartupRecoveryReport`; keep the persisted `crash_recovery` event details JSON unchanged so existing audit/dashboard contracts remain stable.

No other production file should need modification. If a real test or matrix run exposes a related crash-reconvergence defect, stop and report rather than widening this plan silently.

## 7. Ordered work packages

### Work package A — Release active billing splits during crash reconciliation

Intent: converge the durable split state left by a killed process without moving money.

Required changes: the three production files above; preserve the existing transaction and batch bound; use the existing `datetime('now')` convention and portable SQL; leave the event JSON field set unchanged.

Acceptance evidence: a SQLite crash shape with active splits ends with zero active splits and released rows after bounded passes; the second pass is a no-op; PostgreSQL executes the same SQL under its row-lock clause; ledger postings and cached balances are unchanged by reconciliation.

### Work package B — Regression coverage for SQLite and PostgreSQL

Intent: make the crash-reconciliation gap impossible to reintroduce through unit-level ledger tests alone.

Required changes: extend `rust/tests/coordinator_c010.rs` with fresh-crash, already-interrupted-leftover, and bounded-batch split release cases; add a dedicated PostgreSQL concurrency case in `rust/tests/postgres_concurrency.rs` that publishes billed requests, crashes before finalization, reconciles, and asserts released splits, classification, no postings, and convergence; extend `rust/tests/runtime_lifecycle_r008.rs` to seed an active split and assert the startup aggregate reports its release without changing the operational-event JSON; register the new ignored PostgreSQL parent in `tests/tooling/test_postgres_test_gating.py`.

Acceptance evidence: SQLite focused tests pass; the new ignored PostgreSQL test passes locally against PostgreSQL 17 and on the representative host PostgreSQL 16; existing SQLite and PostgreSQL suites remain green; no fixed sleeps or yield loops are added.

### Work package C — Verification and representative-host evidence

Intent: prove the fix on the real matrix path and refresh evidence whose binary hash changes.

Required changes: run focused and full Rust/tooling/documentation gates; rebuild the deadpool release binary; rerun the M020 paced-stream reproduction with the final binary; rerun the full M009 matrix against real PostgreSQL; retain sanitized reports and record exact commands/results.

Acceptance evidence: the node-kill cells no longer report stranded active splits; the reproduced M020 report's binary hash matches the final release binary; every matrix cell is executed and its disposition recorded truthfully; any later failure stops the run and is reported rather than hidden.

### Work package D — Documentation, planning records, and closure

Intent: record the corrective pass without reopening historical closures.

Required changes: update `architecture/deep-dive-database.md`, `architecture/deep-dive-billing.md`, `architecture/deep-dive-request-lifecycle.md`, `docs/deployment.md`, the public-production roadmap, `plans/registry.md`, and `tests/tooling/test_closure_record_citations.py`; write `plans/closure/public-production/022-status.md`; integrate M020/M021/M022 closure records and M009 evidence truthfully.

Acceptance evidence: documentation/tooling/status/closure consistency tests pass; M022 closure records findings, tests, commands, results, invariants, and dispositions; historical closure records remain unchanged.

## 8. Failure, cancellation, restart, contention semantics

Reconciliation runs before request admission on startup and is bounded per table and per transaction. Every update rechecks its nonterminal state predicate, so repeated or concurrent passes fix each row at most once; racing passes serialize on row locks and a loser fixes zero rows. A pending request beyond the batch limit remains pending with its split active until a later pass interrupts and releases it; an already-interrupted request with an active split is released on the next pass. Splits are never released for a still-pending request within the same pass. Releasing a split posts nothing and does not alter balances or usage; settled/released rows are untouched. PostgreSQL and SQLite use the same conditional SQL and the shared row-lock clause; failure of the transaction rolls back every update in that pass and leaves the prior durable state for the next startup attempt. No retry loop, scheduler cadence, or fixed sleep is added.

## 9. Compatibility and migration

- No schema or migration change; SQLite head stays v90 and PostgreSQL head stays v91. Existing `billing_reservation_splits` rows are repaired at startup rather than migrated.
- `ReconciliationReport`, `ReconciliationClassification`, and `StartupRecoveryReport` gain additive scalar fields; existing fields and serialized meanings are unchanged. The persisted `crash_recovery` operational event JSON keeps its existing three keys so existing dashboard/audit consumers are unchanged.
- `CrashReconciler` policy for requests, reservations, attempts, and budget holds is unchanged; only billing split convergence is added.
- Existing clients and operators see no protocol, route, configuration, or response compatibility change; the runtime diagnostics snapshot remains additive.

## 10. Required tests

- `rust/tests/coordinator_c010.rs`:
  - SQLite fresh-crash test with multiple active billing splits, bounded batch limit, classification counts, released state/timestamp, unchanged ledger postings and balance cache, idempotent convergence, and zero active splits.
  - SQLite already-interrupted-leftover test where a request is terminal `interrupted` and only its active split remains, proving the next pass releases it without money movement.
  - SQLite assertion that splits on still-pending requests beyond the batch bound are released only when their request is interrupted in a later pass.
- `rust/tests/postgres_concurrency.rs`:
  - New ignored `postgres_concurrency_crash_split_release` parent/case exercising publication-created active splits, crash reconciliation release, classification, released split rows, no ledger postings, `assert_reconciled`, and a second converged pass; registered in `tests/tooling/test_postgres_test_gating.py`.
- `rust/tests/runtime_lifecycle_r008.rs`: startup multi-pass aggregate includes `billing_splits_released`, converges with zero active splits, and leaves the operational-event details JSON unchanged.
- Existing focused tests: `coordinator_c010`, `coordinator_finalization`, `database_compatibility`, `on_prem_budgets`, `on_prem_global_budgets`, `persistence_contract`, `runtime_lifecycle_r008`, and the ignored PostgreSQL suites.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_c010 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=... cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Representative-host matrix and reproduction commands are recorded in the closure with environment variable names only; no URL, credential, or host secret is written into the plan, closure, or evidence.

## 12. Documentation updates

- `architecture/deep-dive-database.md`: extend the startup-reconciliation covered budget states to active billing splits on interrupted requests, and note the bounded release rule.
- `architecture/deep-dive-billing.md`: state that startup crash reconciliation releases active splits for interrupted requests without posting, and that normal finalization settlement/release behavior stays unchanged.
- `architecture/deep-dive-request-lifecycle.md`: note the split release in the crash-recovery/restart narrative if the reconciliation description lists repaired durable state.
- `docs/deployment.md`: note that startup reconciliation releases interrupted requests' active billing splits and that diagnostics report the count, without claiming a capacity envelope.
- `plans/registry.md` and `plans/subsystems/public-production-roadmap.md`: register and close M022; keep M021's boundary and M009's evidence owned by their own records.
- `tests/tooling/test_closure_record_citations.py`: register `022-status.md` (and the other new closure records) in `CLOSURE_RECORDS`.
- `plans/closure/public-production/022-status.md`: record the finding, fix, tests, commands, representative-host evidence, and disposition.

## 13. Acceptance criteria

- Crash reconciliation releases every active billing reservation split belonging to an interrupted request, bounded per pass, on SQLite and PostgreSQL, with no ledger posting or balance mutation.
- Classification distinguishes pending-with-active-split and interrupted-with-active-split; reports include the released count and convergence reflects it.
- The SQLite and PostgreSQL regression tests fail on the baseline defect and pass after the fix, including already-interrupted leftovers and batch-limited passes.
- No schema, migration, configuration, route, protocol, runtime, dependency, billing-policy, or public-disclosure change lands.
- Full Rust, no-default, tooling, ruff, pyright, release-doc, and diff checks pass; the representative matrix no longer fails on active billing splits.
- M022 closure and planning records are consistent with historical M004/M008/M015 closures; M021 remains untouched in scope.

## 14. Stop conditions

Stop and report rather than improvise when:

- A fix would require a schema, migration, new compatibility function, PostgreSQL extension, driver dependency, configuration, protocol, or runtime change.
- Entangled semantics appear between crash reconciliation and expired-split settlement or live finalization, requiring a billing-policy decision beyond releasing active splits on interrupted requests.
- A PostgreSQL statement cannot run under the shared row-lock clause without a backend-specific rewrite or SQL transpiler.
- Representative-hardware evidence cannot be obtained or sanitized safely, or the matrix exposes a new unrelated defect that requires its own corrective plan.
- A historical closure/ADR/migration would have to be modified to make the records consistent.

## 15. Closure evidence required

The M022 closure record must contain the observed matrix failure counters and category, the root cause and why M004/M008/M015 verification missed it, all changed files and report/classification fields, the exact SQL/portable locking shape, SQLite and PostgreSQL test results, full gate results, representative-host binary hash and rerun reproduction/matrix status, invariant/security/migration/failure reviews, unresolved findings with severity, and registry/roadmap dispositions. It must not claim M009 envelope results from M022 itself.

## 16. Handoff notes

- Rust tests are serial (`--test-threads=1`); strict Clippy (`-D warnings`) and no-default check/clippy must stay green.
- `tests/tooling/test_postgres_test_gating.py` requires every ignored PostgreSQL parent test to carry the standard ignore reason and every CI helper skip to stay exact; add the new case name to its `POSTGRES_GATE_TESTS` tuple.
- The deadpool host is `sugarwookie@192.168.182.143`; source Cargo from `$HOME/.cargo/bin` and run `ulimit -n 65535` for high-concurrency runs.
- Preserve existing uncommitted M019/M020/M021 changes and existing evidence; do not overwrite user work or historical closure records.
- Clean temporary probe files and debug artifacts before delivery; retain only sanitized evidence.
