# Public Production Milestone 022 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/022-crash-reconciliation-billing-split-release-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-22--crash-reconciliation-billing-split-release-corrective`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — crash-reconciliation classification and bounded release of active billing reservation splits, additive report/startup counts, Rust and PostgreSQL regression tests, gating registration, documentation, planning updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 022 is closed. The representative M009 matrix exposed a real crash-recovery defect at the `node_kill` scenario: startup crash reconciliation terminalized pending requests and released reservations and budget holds, but left `billing_reservation_splits` rows in `state = 'active'` for requests it had just interrupted, so the active-split convergence audit reported a violation and the bounded convergence window expired with `active_splits: 7`. `coordinator_reconciliation::fix_bounded` now releases up to the existing batch limit active billing splits belonging directly to `interrupted` requests in the same transaction, using portable SQL shared by SQLite and PostgreSQL, and never posts a ledger entry, mutates a cached balance, folds usage, or grants credit. Classification reports both pending-with-active-split and interrupted-with-active-split counts, bounded; `ReconciliationReport` and `StartupRecoveryReport` add `billing_splits_released`; the persisted `crash_recovery` operational-event JSON keeps its existing keys. The SQLite fresh-crash/leftover/bounded-batch tests, startup recovery test, and PostgreSQL concurrency split-release case pass; the full representative matrix's SQLite, PostgreSQL-single, and PostgreSQL-multi `node_kill` cells now pass with zero stranded active splits. No schema, migration, configuration leaf, protocol, route, public status, dependency, runtime flavour, or transport ceiling changed. Historical M004/M008/M015 closure records remain immutable; M021 remains limited to shared-SQL read-path portability.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Classification distinguishes pending-with-active-split and interrupted-with-active-split requests, bounded by the batch limit | `rust/src/db/domains/coordinator_reconciliation.rs`, `rust/src/coordinator/reconciliation.rs`, `rust/tests/coordinator_c010.rs` | pass | Two `EXISTS` subqueries bounded by `LIMIT ?1` count active splits on pending and interrupted requests; the classification fields are exposed on `ReconciliationClassification` and verified by the crash-reconciliation tests. |
| Bounded release moves active splits on interrupted requests to `released` with `released_at`, posts no ledger entry, mutates no balance, and is idempotent | `rust/src/db/domains/coordinator_reconciliation.rs`, `rust/tests/coordinator_c010.rs` | pass | `fix_bounded` adds a sixth conditional bounded update selecting active split rows directly by `request_id` through interrupted requests, avoiding starvation by requests without splits; tests assert released state/timestamp, null `settled_at`, unchanged postings and balance cache, `fixed_total` includes released splits, and a second pass converges with no further change. |
| A leftover active split on an already-interrupted request is released on the next pass without moving money | `rust/src/db/domains/coordinator_reconciliation.rs`, `rust/tests/coordinator_c010.rs` | pass | `crash_reconciliation_releases_a_leftover_split_on_an_interrupted_request` seeds an already-interrupted request with an active split, classifies it, and asserts the next pass releases it and converges. |
| Bounded batch behavior releases splits for pending requests only after their request is interrupted, one batch at a time | `rust/tests/coordinator_c010.rs` | pass | `crash_reconciliation_bounds_split_release_to_the_batch_limit` seeds two pending requests with active splits, runs with batch limit 1, observes one release per pass with `truncated`, and observes convergence on the third pass. |
| SQLite and PostgreSQL execute the same reconciliation SQL with row-lock behavior and converge without ledger changes | `rust/tests/postgres_concurrency.rs`, `tests/tooling/test_postgres_test_gating.py`, `rust/src/coordinator/reconciliation.rs` | pass | New ignored `postgres_concurrency_crash_split_release` parent/case creates publication-created active splits, runs reconciliation, asserts classification counts, released rows with `released_at` and null `settled_at`, no postings/balance movement, `assert_reconciled`, and a second converged pass; registered in the PostgreSQL gating test and CI invocation; local PostgreSQL concurrency run and representative-host PostgreSQL matrix cells pass. |
| Startup recovery aggregates `billing_splits_released` across bounded passes without changing the operational-event JSON shape | `rust/src/runtime_lifecycle/recovery.rs`, `rust/tests/runtime_lifecycle_r008.rs` | pass | The startup report adds the additive count and aggregation; the runtime-lifecycle test seeds an active split among pending requests, asserts `report.billing_splits_released == 1`, zero active splits, unchanged event details JSON, and a second pass with `fixed_total == 0`. |
| Representative-host matrix node-kill cells no longer report stranded active splits | `artifacts/qualification/public-production-m009/`, `plans/closure/public-production/009-status.md` | pass | SQLite-single, PostgreSQL-single, and PostgreSQL-multi `node_kill` cells executed and passed on the final binary; the M009 evidence and closure record the exact host/run results. |
| No schema, migration, configuration, protocol, route, runtime, ceiling, financial, or M021 read-path boundary change | `git diff` against `d61f67aed6958c85000dbabf0c2b41be1279fa72` | pass | Changes are shared reconciliation SQL, reconciliation/report structs, recovery aggregation, tests, docs, and planning records; schema head remains v90/v91, `settle_usage`/`release_split` are unchanged, and M021 scope stays read-path portability only. |
| Focused, full Rust, tooling, documentation, and diff gates pass | Section 4 below | pass | Format, strict Clippy, no-default check/Clippy, focused SQLite/PostgreSQL tests, full serial workspace/tooling suites, release-doc validation, and diff checks were executed; Section 4 records exact commands and counts. |
| Documentation, plan, closure, roadmap, registry, and guard agree | `architecture/deep-dive-database.md`, `architecture/deep-dive-billing.md`, `architecture/deep-dive-request-lifecycle.md`, `docs/deployment.md`, `plans/registry.md`, `plans/subsystems/public-production-roadmap.md`, `tests/tooling/test_closure_record_citations.py` | pass | Architecture and deployment docs state the split release and no-money-movement boundary; the plan declares `implemented`; the roadmap adds the M022 body/row; registry records closure; this record is registered in the citation guard. |

## 3. Production implementation evidence

- `rust/src/db/domains/coordinator_reconciliation.rs`: updates the operation-spec constraint text to name billing reservation splits; adds bounded classification queries for pending/interrupted requests with active splits; extends `fix_bounded` to return the sixth count and execute `UPDATE billing_reservation_splits SET state = 'released', released_at = datetime('now') WHERE state = 'active' AND request_id IN (SELECT s.request_id FROM billing_reservation_splits s WHERE s.state = 'active' AND s.request_id IN (SELECT r.id FROM requests r WHERE r.status = 'interrupted') ORDER BY s.request_id LIMIT ?1{lock})`. The subquery selects active split rows directly so requests without splits cannot consume the batch bound; the existing row-lock clause and single transaction remain.
- `rust/src/coordinator/reconciliation.rs`: adds the two classification fields and `ReconciliationReport::billing_splits_released`, includes the count in `fixed_total()`, `truncated`, and `converged`, and updates module documentation; reconciliation remains bounded per table and per transaction.
- `rust/src/runtime_lifecycle/recovery.rs`: adds `StartupRecoveryReport::billing_splits_released`, initializes and aggregates it across bounded startup passes, and leaves the persisted `crash_recovery` event details JSON field set unchanged.
- `rust/tests/coordinator_c010.rs`: adds three SQLite tests for fresh crash splits and no money movement, bounded batch release, and an already-interrupted leftover split.
- `rust/tests/runtime_lifecycle_r008.rs`: seeds one active split among 501 pending requests and asserts startup aggregation, release, unchanged event JSON, and idempotent second pass.
- `rust/tests/postgres_concurrency.rs`: adds `ConcurrencyCase::CrashSplitRelease`, its dispatch/name, parent `postgres_concurrency_crash_split_release`, and `crash_split_release` scenario asserting publication-created splits, classification, release state, no postings/balance movement, reconciliation convergence, and repeat convergence; `tests/tooling/test_postgres_test_gating.py` registers the parent.
- Documentation and planning updates: `architecture/deep-dive-database.md`, `architecture/deep-dive-billing.md`, `architecture/deep-dive-request-lifecycle.md`, `docs/deployment.md`, the M022 plan, roadmap, registry, and citation guard record the corrective. `settle_usage` and `release_split` are unchanged; no posting or balance movement was added to reconciliation.

Not implemented by this milestone: schema/index changes, new settlement or expiry policy beyond releasing active splits on interrupted requests during startup reconciliation, any capacity/runtime/ceiling change, or the full serving-envelope qualification analysis (owned by `public-production` M009).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_c010 crash_reconciliation_ -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 startup_recovery_converges_multiple_bounded_passes_without_provider_work -- --test-threads=1
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-local-postgresql-url> cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --all -- --check`, strict Clippy, no-default check/Clippy: pass.
- Focused SQLite `coordinator_c010` crash-reconciliation tests: 3 passed; focused `runtime_lifecycle_r008` startup multi-pass test: 1 passed.
- Local PostgreSQL 17.12 `postgres_concurrency` ignored parent run: 12 passed, 0 failed, 1 filtered helper, 3.63 s including `crash_split_release`; representative-host matrix node-kill cells passed on SQLite single, PostgreSQL single, and PostgreSQL multi on the final binary with zero active splits (raw node-kill status counts are retained in the M009 evidence index). Full serial Rust workspace suite: 139 test binaries `ok`, aggregate 2,234 passed, 0 failed, 61 ignored; full tooling suite: 686 passed, 1 skipped; `uv run python scripts/validate_release_docs.py`: pass; `git diff --check`: pass.

## 5. Invariant review

- **No money movement in reconciliation:** the new update changes only split lifecycle state and `released_at`; no ledger posting, balance mutation, usage fold, credit grant, or settlement evidence rewrite occurs. Settled/released splits are untouched by the `state = 'active'` predicate.
- **Bounded, conditional, idempotent:** every update rechecks its predicate and uses the existing batch bound; repeated or concurrent passes fix each row at most once; a second pass converges with zero changes.
- **Interrupted-only release:** requests still pending in a pass are not released in that pass; a pending request beyond the batch limit remains pending until a later pass interrupts it, and an already-interrupted request's leftover split is released next.
- **Shared SQL and row locks:** one SQL statement with the existing `{lock}` clause serves SQLite and PostgreSQL; no duplicated query, compatibility function, schema object, or transpiler is added.
- **Diagnostics and events:** report and startup counts are additive scalar fields; persisted `crash_recovery` event JSON keeps its existing keys; no secret or raw content is added.
- **Scope boundary:** no schema/migration/config/protocol/route/runtime/ceiling change; historical closures untouched; M021 remains read-path portability only.

## 6. Failure and recovery review

- **Crash/interruption:** the node-kill scenario now leaves zero active splits after the bounded startup pass; startup convergence is bounded by the existing window and per-table limits.
- **Batch starvation:** selecting active split rows directly by `request_id` bounds release by active splits and prevents a request without a split from starving later split rows.
- **Concurrent reconciliation:** row locks serialize racing passes; the conditional predicate makes the loser fix zero rows; transaction rollback leaves prior durable state for a later attempt.
- **Partial failure:** any failure in the reconciliation transaction rolls back all six updates in that pass; no retry loop, scheduler cadence, or fixed sleep was added.
- **Leftover state from earlier processes:** an already-interrupted request with an active split is released on the next pass; tests cover that shape directly on SQLite and the PostgreSQL case exercises publication-created active splits.
- **Settlement boundary:** normal finalization still calls `settle_usage` or `release_split`; this corrective does not alter normal finalization behavior.

## 7. Migration and compatibility review

No schema or migration change; SQLite head v90 and PostgreSQL head v91 remain. Existing active split rows are repaired by startup reconciliation rather than migrated. `ReconciliationClassification`, `ReconciliationReport`, and `StartupRecoveryReport` gain additive scalar fields; existing field meanings and serialized fields are unchanged, and the operational event JSON stays compatible. No route, protocol, configuration, or response compatibility change exists; rollback removes the additive fields and release update with no persisted data loss.

## 8. Security review

- No authentication, authorization, route, CSRF, audit, or disclosure change; reconciliation still runs before request admission in its existing scope.
- Classification and report values are bounded scalar counts; no user content, provider account, request id, body, prompt, credential, or endpoint is exposed.
- The SQL is parameterized with the batch bound and uses the existing row-lock helper; no caller input is interpolated into SQL.
- No new logging, diagnostics endpoint, or secret-handling path was added.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` lists active billing splits among startup-reconciled states and describes the bounded no-money-movement release.
- `architecture/deep-dive-billing.md` states that startup reconciliation releases active splits for interrupted requests without posting or moving balances while normal settlement/release stays unchanged.
- `architecture/deep-dive-request-lifecycle.md` includes billing split release in the crash-recovery/restart narrative.
- `docs/deployment.md` describes the crash-recovery split release, no posting/balance movement, leftover release, and startup-recovery count without making a capacity claim.
- `plans/implementation/public-production/022-crash-reconciliation-billing-split-release-corrective.md` is `implemented`; roadmap adds the M022 body/status row; registry records closure; citation guard registers this record.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | This corrective releases active splits only for requests that startup reconciliation interrupts; it does not redesign settlement/expiry policy or address active splits held by a long-running request that never reaches startup reconciliation. | The crash-recovery gap is closed; separate expiry/settlement behavior remains as previously implemented by `public-production` M015. | If evidence later shows a stranded split outside crash recovery, register a separate bounded corrective with that evidence; do not expand this closed scope. |
| low | The matrix node-kill scenario verifies zero active splits after convergence, while full serving-envelope analysis and multi-instance performance are recorded separately under `public-production` M009. | This record makes no capacity or throughput claim. | Use the M009 closure and evidence for envelope limits; keep runtime/ceiling changes under a separate accepted ADR. |

No critical, high, or medium finding is open, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. Startup crash reconciliation now releases active billing splits on interrupted requests without moving money on both backends, and the representative matrix `node_kill` cells pass. The historical `public-production` M004/M008/M015 closure records stay unchanged, and `public-production` M009 remains the separate serving-envelope record.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/022-crash-reconciliation-billing-split-release-corrective.md` is registered with status `implemented`.
- `plans/subsystems/public-production-roadmap.md` adds the M022 body, dependency/risk/completion updates, and the M022 closed status row.
- `plans/registry.md` Public production active row and implemented-plan table record M022 implemented and closed through `plans/closure/public-production/022-status.md`.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
