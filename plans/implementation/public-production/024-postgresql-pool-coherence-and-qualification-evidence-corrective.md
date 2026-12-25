# Public Production Milestone 24 — PostgreSQL pool coherence and qualification-evidence corrective

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-24--postgresql-pool-coherence-and-qualification-evidence-corrective`
- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`
- `plans/subsystems/public-production-roadmap.md#milestone-20--finalization-supervisor-and-postgresql-pool-diagnostics-corrective`
- `plans/subsystems/public-production-roadmap.md#milestone-23--postgresql-shared-coordination-lock-ordering-and-concurrency-corrective`

Corrective references:

- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md` and `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md` and `plans/closure/public-production/007-status.md`
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md` and `plans/closure/public-production/009-status.md`
- `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md` and `plans/closure/public-production/018-status.md`
- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` and `plans/closure/public-production/020-status.md`
- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` and `plans/closure/public-production/023-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep storage topology, fail-closed public gates, and settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — this corrective makes no new capacity claim and does not change runtime flavour or transport ceilings.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — one shared persistence contract and bounded backend pool.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — shared coordination, leases, fencing, and fail-closed behavior across nodes.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — measured degradation is recorded without changing runtime flavours or transport ceilings.

Primary class: invariant

## 1. Objective

Close the actionable findings from the independent review of the staged public-production M009, M020, M021, M022, and M023 work without reopening their closure records: enforce the PostgreSQL pool capacity invariant and coherent pool diagnostics, complete the capacity-permit node pre-lock set, stop the qualification sanitizer from silently nulling per-node status and category counts, make runtime-diagnostics validation reject incoherent pool snapshots, append a truth-preserving evidence erratum, and correct the stale token-rate publication spec text with a concurrent PostgreSQL regression test.

## 2. Why this milestone is ready

`public-production` M006, M007, M018, M020, M023, and M009 are closed through their original closure records, and ADR-0042/ADR-0043 are accepted. The defects were observed directly in the staged code, the retained M009 matrix, and independent verifier audits; local PostgreSQL 17.12 and the representative Linux host are available for focused verification. No hard dependency is open. This corrective does not reopen M006, M007, M018, M020, or M023, does not edit their closure records, and does not change M021 or M022 scope. M025 and M026 are separate improvement plans registered after this review.

## 3. Current implementation evidence

- `rust/src/db/postgres.rs` releases the semaphore permit in `PostgresLease::drop` before pushing the slot into the idle list. A concurrent acquire can therefore take the released permit, observe the slot absent, connect a new client, and reach `capacity + 1` live connections before the old slot is returned. The final M009 matrix evidence contains 36 of 118 `runtime_after` snapshots with `idle + in_use > capacity = 16`, including idle 18 on a 16-connection pool.
- `PostgresPool::diagnostics` reads `permits.available_permits()` and then locks the idle list in a separate step, so even without the drop race a snapshot is not one coherent state observation.
- `rust/src/db/domains/coordination.rs::acquire_capacity_permits` supplies only capacity lock keys to `sql_coordination_transaction_by_name`, while the transaction calls `ensure_node_lease_tx`, which takes the node advisory lock and updates the node lease row. M023's closure states that every operation supplies its exact lock-key set.
- `scripts/qualification_public_candidate_comparison.py` defines `MAX_JSON_DEPTH = 6`. Per-node `metrics.status_counts` and `category_counts` values sit at depth 7 and were replaced with `null` in the retained final matrix (117 of 117 per-node `status_counts` values and all per-node `category_counts` values were null).
- `scripts/qualification_public_scale.py::_runtime_entries_valid` checks only that PostgreSQL pool keys are present. It accepts the incoherent `idle + in_use > capacity` snapshots and any wrong value type.
- The retained evidence README does not state that load-cell pass disposition requires only `fleet_completed >= 1`, that 10 of 24 load cells passed with errors, that the refusal classifier uses body substring markers, that `status_key = none` merges timeouts and transport errors (including a 39-request cluster at the 30 s client timeout), that fleet pool wait is a cross-node sum, that convergence timing excludes failover clock skew, or that `not_run` labels include some inapplicable cells.
- `rust/src/db/domains/coordinator_publication.rs` still describes token-rate admission as process-local in its operation spec metadata even though multi-mode `consume_token_rate` runs in the shared PostgreSQL coordination owner inside the publication transaction; there is no concurrent PostgreSQL test for that composition.
- Why verification missed these defects: the PostgreSQL pool had URL and counter tests but no invariant test under concurrent acquire/drop/discard/close; runtime diagnostics validation checked key presence rather than value coherence; the sanitizer test only proved that data beyond the depth bound is truncated; the capacity tests asserted admission outcomes but not the exact session-lock inventory; the M020/M023 closure records treated diagnostics presence and per-cell correctness audits as sufficient; and token-rate testing did not exercise concurrent publication transactions.

The M009 conclusions stand: all 51 cells were actually executed, correctness audits passed, and the raw degradation was recorded rather than fabricated. This milestone corrects evidence defects and code invariants; it does not rewrite those results and does not claim a zero-error capacity envelope.

## 4. Invariants that must not regress

- A PostgreSQL pool never holds more than `capacity` physical connections; at every observable state, `idle + in_use <= capacity`, `0 <= in_use <= capacity`, and `0 <= idle <= capacity`.
- The pool's bounded acquisition timeout, typed `DatabaseError::BackendBusy` refusal, closed-pool refusal, and discarded-lease behavior remain intact. A discarded or closed client never returns to the idle list.
- Shared coordination keeps sorted, deduplicated session advisory locks acquired before `BEGIN`, `SERIALIZABLE` isolation, bounded replay, reverse unlock, lease discard on partial-acquire or unlock failure, and zero residual advisory locks.
- Capacity permits still join the active node lease and epoch; allocation remains all-or-nothing in canonical key order.
- Qualification sanitizer depth is a bounded safety limit, not a silent data-dropping limit for documented per-node diagnostics. The runner still rejects unbounded or unexpected values and never publishes secrets.
- Historical closure records, accepted ADRs, migrations, and retained evidence JSON stay byte-identical. The only evidence change is an appended, clearly marked erratum section in the existing M009 README.
- `scripts/qualification_sbc.py` stays byte-identical. No schema, migration, checksum, configuration leaf, protocol, route, HTTP DTO/status, dependency, runtime flavour, transport ceiling, or financial behavior changes.

## 5. Scope

### In scope

- PostgreSQL pool state coherence and coherent diagnostics in `rust/src/db/postgres.rs`, with regression tests.
- Node lock key coverage for `acquire_capacity_permits` and a lock-set/contention regression test.
- Qualification sanitizer depth correction and per-node metrics retention tests.
- Runtime diagnostics value/coherence validation in `scripts/qualification_public_scale.py` and tooling tests.
- An appended evidence erratum in `artifacts/qualification/public-production-m009/README.md`.
- Correction of the stale token-rate publication metadata and a concurrent PostgreSQL publication/token-rate regression test.
- Focused verification, documentation updates where behavior or diagnostics are described, and the M024 closure record.

### Explicitly out of scope

- Re-running the full 51-cell representative Linux matrix, changing its JSON reports, or rewriting M009/M020/M023 closure records.
- Changing transport ceilings, Tokio runtime flavour, provider fan-in, SQLite's single gate, or adding a shared capacity queue.
- Changing the PostgreSQL pool capacity range, configuration leaves, acquire timeout, or query/coordination semantics beyond the defects named above.
- Redesigning shared-coordination hot paths, lock modes, prepared statements, or lease renewal; M025 owns those improvements.
- Mapping `BackendBusy` to an HTTP overload response or writing broad operator scaling guidance; M026 owns those changes.

## 6. Required production changes

- `rust/src/db/postgres.rs`: replace the separate idle mutex and permit-derived in-use count with one mutex-protected pool state containing the idle list, the checked-out count or reservation count, and the closed flag. Keep the semaphore for bounded waiting and FIFO fairness, but update the state under one lock before releasing or returning a permit. Reserve `in_use` before dialing a replacement connection, roll the reservation back on connect failure or close, and on lease drop update `in_use` and decide whether to return or discard the slot before releasing the permit. `diagnostics` must read capacity, in-use, and idle from one state snapshot. `close` must atomically mark closed and drain idle slots; later drops discard rather than return slots. Keep all error classifications and secret-free behavior unchanged.
- `rust/src/db/domains/coordination.rs`: include `node_lock_key(node_id)` in `acquire_capacity_permits`'s pre-lock key set so the session pre-lock inventory matches the transaction's node lease work. The existing transaction path sorts and deduplicates keys; do not add new lock keys or change capacity ordering.
- `scripts/qualification_public_candidate_comparison.py`: raise `MAX_JSON_DEPTH` from 6 to 8 so the documented per-node `status_counts` and `category_counts` leaf values survive sanitization while still imposing a hard bound on arbitrary JSON depth. Update the sanitizer boundary test to walk using the constant rather than a hard-coded six.
- `scripts/qualification_public_scale.py`: make `_runtime_entries_valid` validate PostgreSQL pool snapshot values and coherence, not just key presence: every pool key must be present, scalar integers must not be booleans, `capacity >= 1`, `0 <= in_use <= capacity`, `0 <= idle <= capacity`, `in_use + idle <= capacity`, and wait/acquire counters must be non-negative. An incoherent or malformed snapshot makes the existing runtime-diagnostics check fail; do not change the report schema or invent a new pass claim.
- `artifacts/qualification/public-production-m009/README.md`: append one clearly marked corrective erratum section that records the sanitizer depth defect, the recorded pool-snapshot incoherence, load-cell pass criteria and error counts, refusal-classifier caveat, `status_key = none` timeout/transport merging, aggregate fleet pool-wait semantics, convergence timing exclusion, `not_run` label imprecision, and the fact that the historical JSON and closure records remain immutable. State that M009's correctness conclusions stand and no full matrix rerun is claimed for M024.
- `rust/src/db/domains/coordinator_publication.rs`: replace the stale `process-local` token-rate metadata text with wording that matches multi-mode shared coordination and the existing publication composition. Add no behavior change in this edit.
- Add regression tests for the pool invariant, the capacity pre-lock key set, sanitizer per-node retention and boundary, runtime diagnostics validation, and concurrent token-rate admission inside READ COMMITTED publication-style transactions on PostgreSQL.

## 7. Ordered work packages

### Work package A — PostgreSQL pool state invariant

Intent: make pool capacity a single-lock invariant and make diagnostics one coherent snapshot.

Required changes: implement the `PoolState` design in `postgres.rs`; keep bounded waiting and error types; add unit coverage for state transitions and a PostgreSQL integration test that acquires, drops, discards, closes, and samples diagnostics under concurrent churn.

Acceptance evidence: no observable snapshot with `idle + in_use > capacity`; a controlled concurrent churn test fails on the pre-fix drop order and passes after the fix; no connection leak or permit leak; discarded clients are not reused.

### Work package B — Capacity pre-lock node coverage

Intent: make the M023 lock-set claim true for capacity acquisition.

Required changes: include the node key in `acquire_capacity_permits`'s session lock vector; add or extend a focused PostgreSQL test that observes the session lock inventory or validates that capacity admission coordinates with a held node lock and leaves zero advisory locks.

Acceptance evidence: capacity acquisition's lock keys match its transaction work; concurrent capacity tests still enforce exact limits, epoch fencing, and cleanup; lock inventory after completion is empty.

### Work package C — Qualification sanitizer and diagnostics validation

Intent: stop silently dropping documented per-node metrics and reject incoherent runtime pool snapshots.

Required changes: raise the sanitizer depth bound to 8 with constant-driven tests; add a regression using the runner's per-node metrics shape; validate pool scalar types and invariant arithmetic in `_runtime_entries_valid`; add valid, incoherent, missing-key, wrong-type, and boolean cases to tooling tests.

Acceptance evidence: per-node `status_counts` and `category_counts` values survive sanitization; data deeper than the bound is still truncated; incoherent pool snapshots fail runtime-diagnostics validation and matrix disposition while valid snapshots pass.

### Work package D — Truth-preserving evidence erratum

Intent: make the retained M009 evidence legible without rewriting history.

Required changes: recount every numeric erratum claim from `matrix-linux-2026-12-24-final.json` (and the retained README/matrix facts for non-JSON claims) using a named recount command whose exact output is recorded in the M024 closure; append the erratum section to the M009 README with those verified facts and caveats; confirm historical JSON and all closure records are unchanged.

Acceptance evidence: the closure records the recount command and its outputs for the 36/118 incoherent snapshots, 117/117 nulled per-node status counts, 10/24 load cells passing with errors, 39-request timeout cluster, and `fleet_completed >= 1` pass criterion; README contains every named caveat and explicitly retains M009 conclusions and no-rerun boundary; `git diff` proves historical JSON and closure records untouched.

### Work package E — Token-rate publication truth and concurrency regression

Intent: align metadata with multi-mode behavior and prove the composition under concurrency.

Required changes: correct the operation-spec text in `coordinator_publication.rs`; add a PostgreSQL test that exercises concurrent token-rate admission through READ COMMITTED publication-style transactions and verifies bounded allowance, no stale snapshot replay storm, and no storage error.

Acceptance evidence: focused PostgreSQL test passes on a disposable database; no production SQL semantics or interface changes; existing publication and token-rate tests pass.

### Work package F — Verification, closure, and registration

Intent: close the corrective with reproducible evidence.

Required changes: run focused tests, full serial workspace gates, no-default check/Clippy, tooling checks, release-doc validation, and `git diff --check`; verify `scripts/qualification_sbc.py` and historical closures are unchanged; write the M024 closure record, update the registry and roadmap statuses, and register the closure record in the closure citation test.

Acceptance evidence: all named gates pass or an exact failure is reported; closure record cites only sanitized paths and evidence; roadmap and registry mark M024 implemented/closed.

## 8. Failure, cancellation, restart, contention semantics

- Acquire checks the closed state before and after waiting for a permit. If closed while waiting or connecting, it rolls back the reservation and returns `DatabaseError::Closed` without returning a dead slot.
- A failed connection attempt decrements the reservation under the pool-state lock before releasing the permit. A panic in connection setup must not leave an unaccounted reservation; use a guard or equivalent rollback path.
- Dropping a lease never blocks a concurrent acquire on an old slot being pushed: the state update and slot decision happen while holding the state lock, and the permit is released only after that state is coherent.
- Discarded leases abort their connection task and drop the slot; closed pools drain idle slots and subsequent drops discard.
- The capacity pre-lock addition follows the existing sorted/deduplicated session-lock acquisition and reverse-unlock path; cancellation or unlock failure discards the lease as before.
- Sanitizer depth remains a bounded deterministic transform; runtime diagnostics validation is a pure function over report JSON with no network or database access.
- The token-rate concurrency test uses observable transaction boundaries and bounded timeouts, not fixed sleeps.

## 9. Compatibility and migration

No schema, migration, checksum, configuration, or HTTP surface changes. Existing operator diagnostics keep the same JSON field names; only values and snapshots become consistent. The sanitizer change preserves more previously-null diagnostic data, so existing reports remain valid and future reports carry additional per-node counts. Historical evidence JSON and closure records are not migrated or rewritten. Pool behavior preserves the existing 1–64 capacity range and 5 s acquire timeout; no new pool setting is introduced. All SQLite paths remain behaviorally identical.

## 10. Required tests

- Unit tests in `rust/src/db/postgres.rs` for pool state transitions, diagnostics coherence, discard/close, and connect-failure rollback; if the pool invariant needs real concurrency, a `#[cfg(feature = "postgres")]` ignored test driven by `EGGPOOL_TEST_POSTGRES_URL` on a disposable database.
- Focused PostgreSQL test proving concurrent acquire/drop/discard/close never yields `idle + in_use > capacity` and that no excess connections are opened.
- Capacity lock-set test plus the existing two-node concurrent admission coverage, verifying exact limits, lease/epoch behavior, and zero residual advisory locks.
- Tooling tests in `tests/tooling/test_qualification_public_scale.py` for per-node sanitizer retention, depth-bound truncation, and `_runtime_entries_valid` valid/incoherent/malformed cases.
- Focused PostgreSQL test for concurrent token-rate admission in READ COMMITTED publication-style transactions, plus existing publication/finalization tests.
- Full serial workspace suite, strict Clippy default and no-default, `cargo check --no-default-features`, Ruff, Pyright, tooling pytest, release-doc validation where docs change, and `git diff --check`.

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

Focused PostgreSQL tests require a disposable database whose connection URL is supplied only through an environment variable; never put the URL in argv, output, or evidence. Run the postgres-feature ignored targets with serial tests. Confirm `git diff --cached -- scripts/qualification_sbc.py` is empty and no historical closure/evidence JSON is modified.

## 12. Documentation updates

- Append the M009 evidence erratum described above.
- Update `architecture/deep-dive-database.md` pool diagnostics wording only if the coherent-snapshot guarantee needs stating; keep the pool range/timeout unchanged.
- Update the M024 closure record and roadmap/registry entries; do not rewrite historical closure records or ADRs.
- Add no new general operator scaling guidance here; M026 owns that documentation.

## 13. Acceptance criteria

- The PostgreSQL pool never exceeds its configured capacity under concurrent acquire/drop/discard/close, and every diagnostics snapshot satisfies the pool invariant.
- `acquire_capacity_permits` supplies the node lock key alongside its capacity keys, preserving exact admission, fencing, cleanup, and zero residual locks.
- Per-node status and category counts survive qualification sanitization, while deeper structure remains bounded; runtime diagnostics validation rejects malformed or incoherent pool snapshots.
- The retained M009 README truthfully records every named caveat and preserves the original conclusions and evidence files.
- Token-rate publication metadata is accurate and concurrent PostgreSQL publication/token-rate execution passes without spurious storage failure.
- All specified gates pass, historical closures and `scripts/qualification_sbc.py` remain unchanged, and M024 is closed with a registered closure record.

## 14. Stop conditions

Stop and report rather than improvise when: the pool fix would require changing the pool capacity range, timeout, configuration surface, or async driver ownership; the capacity pre-lock fix would require a new lock key or a change to canonical capacity ordering; sanitizer depth changes would publish secrets or require altering report schema; evidence erratum facts cannot be verified from retained artifacts; token-rate composition reveals a serialization/locking defect requiring redesign beyond the stated M024 scope; or any proposed fix changes runtime flavour, transport ceilings, schema, migration, or HTTP behavior.

## 15. Closure evidence required

The M024 closure record must state the exact pool invariant fix and test evidence, the node pre-lock key-set evidence, sanitizer/validation tooling evidence, the M009 README erratum path and unchanged historical files, the token-rate concurrency test result, all verification command outcomes with actual pass/fail/not-run status, and confirmation that `scripts/qualification_sbc.py` and historical closure records are unchanged. It must use secret-free evidence references and follow the closure template without citing forbidden `artifacts/.../file.ext` paths.

## 16. Handoff notes

Use a disposable local PostgreSQL database and environment-only URL for ignored tests. Keep every test serial (`--test-threads=1`). Do not modify `scripts/qualification_sbc.py`, historical closure records, accepted ADRs, migrations, or retained evidence JSON. The retained M020 reproduction and final matrix facts are historical; M024 records an erratum and code/tooling correction without claiming a full matrix rerun. Stop if a code change starts to require M025/M026 scope.
