# Public Production Milestone 23 — PostgreSQL shared-coordination lock ordering and concurrency corrective

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-23--postgresql-shared-coordination-lock-ordering-and-concurrency-corrective`
- `plans/subsystems/public-production-roadmap.md#milestone-7--multi-instance-public-serving-over-postgresql`
- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`

Corrective references:

- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md` and `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md` and `plans/closure/public-production/007-status.md`
- `plans/implementation/public-production/013-postgresql-fail-closed-and-contract-execution-corrective.md` and `plans/closure/public-production/013-status.md`
- `plans/implementation/public-production/014-multi-instance-leadership-and-upstream-boundary-corrective.md` and `plans/closure/public-production/014-status.md`
- `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md` and `plans/closure/public-production/018-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep storage topology, fail-closed public gates, and settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — this corrective makes no capacity claim.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — one shared persistence contract and one SQL implementation execute on both SQLite and PostgreSQL.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — shared coordination, leases, fencing, and fail-closed behavior across nodes.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — envelope evidence is recorded without changing runtime flavours or transport ceilings.

Primary class: invariant

## 1. Objective

Correct the PostgreSQL shared-coordination transaction path so concurrent multi-instance requests do not exhaust serializable replay attempts and turn ordinary admission/fairness/raw-body/quota/capacity/leader traffic into `503` or internal storage failures, while preserving the existing serializable transaction safety, advisory-lock serialization, lease/fencing semantics, and fail-closed behavior.

## 2. Why this milestone is ready

`public-production` M006, M007, M013, M014, and M018 are closed through their original closure records, and ADR-0042/ADR-0043 are accepted. Representative Linux hardware and real PostgreSQL are available through the operator-supplied host. This corrective resolves a defect exposed by the representative M009 matrix; no hard dependency is open. It does not reopen M006, M007, M013, M014, or M018: their closure records stay immutable and this new plan records the corrective finding and regression guards. `public-production` M021 remains limited to shared-SQL read-path portability and M022 remains limited to crash-reconciliation split release.

## 3. Current implementation evidence

The first complete 51-cell matrix on the representative Linux host and PostgreSQL 16.16 recorded all correctness audits passing, but its raw load cells exposed a high-severity multi-instance availability defect:

- Every `postgres_multi` load cell returned mostly `503` responses: `postgres_multi-finite-c64-per_node` observed `200: 13` and `503: 115`; `postgres_multi-finite-c256-per_node` observed `200: 32` and `503: 480`; `postgres_multi-paced_stream-c64-per_node` observed `200: 13` and `503: 115`. The refusals were not the expected admission `429` or capacity refusals (`refusal_count: 0`), and the postgres_single high-concurrency cells also showed `500` database-pool failures after `5002 ms` wait.
- A diagnostic run of `postgres_multi-finite-c64-per_node` captured every non-200 response body as `Authentication service unavailable.`, the middleware response for a `personal_token_allowed` coordination error (`rust/src/server/middleware.rs`). Node logs recorded `shared coordination storage is unavailable` (`rust/src/db/domains/coordination.rs` mapping `CoordinationStoreError::Database`).
- A focused concurrent PostgreSQL test was added under `rust/src/coordination/postgres_tests.rs`: 64 callers across two `SharedCoordination` nodes with independent 16-connection pools call `personal_token_allowed(None)` behind a barrier. On baseline it failed `32/64` with `shared coordination storage is unavailable`; the same test passes after the fix.
- PostgreSQL snapshot semantics were confirmed experimentally: in `SERIALIZABLE`, a session that waits on `pg_advisory_xact_lock` inside the transaction has already fixed its snapshot at the first query and therefore reads stale committed data after the wait; pre-acquiring the same advisory lock in autocommit before `BEGIN` and `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE` observes the lock holder's committed value.

Root cause: `rust/src/db/connection.rs` starts every `sql_coordination_transaction_by_name` transaction with `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE`, then `rust/src/db/domains/coordination.rs` calls `SELECT clock_timestamp()` as the first query before taking `pg_advisory_xact_lock`. Under concurrent requests, waiters fix their serializable snapshots before the lock wait, then conflict with the prior holder's node-lease and coordination-table updates and exhaust the bounded eight replay attempts, returning `CoordinationError::Database`. The authentication throttle runs on every multi-instance request, so ordinary c64/c256 traffic fails before reaching admission or provider work.

### Why the original verification missed this finding

M007 verified coordination operations with two-node functional flows and mostly sequential or low-contention calls; M013 added fail-closed checks and typed errors; M014 added leadership and convergence tests; M018 exercised capacity-permit contention and bounded serialization replay with low-concurrency two-node checks. None issued a high-concurrency burst against the same serialized coordination path on real PostgreSQL, and the functional-only M019 smoke started nodes and checked health without load. Only the representative M009 matrix, which drives 64–1,024 concurrent clients through real authentication, fairness, raw-body, quota, and capacity paths on two PostgreSQL-backed nodes, exposed the snapshot-before-lock wait and replay exhaustion.

## 4. Invariants that must not regress

- Coordination transactions remain `AtomicCommand`/`SerializedTransaction` with PostgreSQL `SERIALIZABLE` isolation and the existing trace validation; no blanket move to weaker isolation.
- Shared advisory locks use the existing key vocabulary and protect the same node, fairness, raw-body, quota, capacity, leader, registration, login, personal-token, and token-rate state.
- Lock acquisition is globally ordered; concurrent callers cannot deadlock across overlapping keys.
- Lease/fencing semantics, database-time expiry, permit/quota accounting, throttle behavior, fail-closed errors, and single-mode/SQLite process-local behavior are unchanged.
- Session-level locks are always released after commit, rollback, operation error, cancellation, or panic; an unlock failure discards the pooled connection rather than returning a lock-bearing connection to the pool.
- No schema, migration, checksum, configuration leaf, protocol/DTO, route, status, body, dependency, ceiling, financial, or new coordination service change is introduced.
- Diagnostics and evidence remain secret-free; tests synchronize on observable state with bounded timeouts and no fixed sleeps for correctness.
- Historical closure records and accepted ADRs remain immutable; M021 and M022 scopes stay unchanged.

## 5. Scope

### In scope

- Acquire the coordination operation's advisory lock keys at PostgreSQL session level before `BEGIN`, making the serializable snapshot current after the lock wait, and retain the existing in-transaction lock calls as reentrant defense.
- Centralize the coordination lock-key construction in `rust/src/db/domains/coordination.rs` and pass each operation's exact lock set into `Database::sql_coordination_transaction_by_name` (`rust/src/db/connection.rs`); sort and deduplicate keys before acquisition.
- Add a transaction-guard lock lifecycle that unlocks in reverse order on every exit path, releases on guard drop/panic, handles cancellation while waiting, and discards the PostgreSQL lease on any unlock or partial-acquire cleanup error.
- Add a deterministic concurrent PostgreSQL regression test covering authentication throttling, fairness buckets, raw-body reservations, shared capacity permits, hard-quota reservations, leader acquisition, error cleanup, advisory-lock inventory, and cancellation behind a held session lock.
- Update architecture/operator guidance and planning records for the session-lock-before-snapshot rule.
- Rebuild the representative-host release binary with this fix, rerun the M020 paced-stream reproduction, and rerun the full M009 matrix before closing the finding.

### Explicitly out of scope

- Changing transaction isolation for coordination operations, removing advisory locks, adding retry backoff as the primary fix, or redesigning shared bucket/lease allocation.
- Any schema migration, table/column/index/check/trigger change, manifest/checksum change, new compatibility function, or configuration leaf.
- Changing production runtime flavour, provider transport ceilings, pool sizes/defaults, admission ceilings, public routes, status/body contracts, disclosure boundaries, or financial settlement semantics.
- Weakening M009 load-cell correctness audits or hiding non-200 outcomes; M009 evidence must record raw error and binding-limit facts truthfully.
- Reworking M021 SQL portability or M022 crash reconciliation scope.

## 6. Required production changes

- `rust/src/db/domains/coordination.rs`: central helpers for node, quota, capacity, leader, fairness, raw-body, registration-throttle, and login/personal-token-throttle lock keys; every `sql_coordination_transaction_by_name` call supplies its pre-acquired lock keys, including node-lock coverage for operations that read or update the node lease.
- `rust/src/db/connection.rs`: `sql_coordination_transaction_by_name` accepts the lock-key list, sorts/deduplicates it, and passes it to the checked transaction runner. On PostgreSQL, acquire session advisory locks (`pg_advisory_lock(hashtextextended(...))`) before `BEGIN` and keep them across bounded transaction replay attempts; keep the existing serializable setup and trace validation. The transaction guard tracks acquired keys and releases them with `pg_advisory_unlock` after commit/rollback or on drop; partial-acquire or unlock failure discards the pooled connection. Cancellation before, during, and after lock acquisition must return without commit and release or discard cleanly.
- Keep the existing in-transaction `pg_advisory_xact_lock` calls as reentrant defense and to preserve composable `consume_token_rate` inside the READ COMMITTED publication transaction.
- No change to `rust/src/db/postgres.rs` pool semantics, schema, config, routes, or financial code.

## 7. Ordered work packages

### Work package A — Reproduce and bound the concurrency defect

Intent: prove the exact failing operation on real PostgreSQL and keep a baseline-failing regression test.

Required changes: add an ignored disposable-schema PostgreSQL coordination concurrency test under `rust/src/coordination/postgres_tests.rs` with 64 callers across two nodes and independent pools; cover authentication, fairness, raw-body, capacity, quota, leader, error cleanup, lock inventory, and cancellation behind a held session lock.

Acceptance evidence: baseline concurrent authentication phase fails with `shared coordination storage is unavailable`; after the fix all phases pass, no leader row is left by a cancelled caller, and `pg_locks` shows zero residual advisory locks.

### Work package B — Pre-snapshot session advisory locking and cleanup

Intent: remove stale-snapshot lock waits while preserving serializable coordination safety.

Required changes: centralize lock keys in `rust/src/db/domains/coordination.rs`; pass lock sets through `sql_coordination_transaction_by_name` in `rust/src/db/connection.rs`; acquire sorted session advisory locks before `BEGIN`; release/discard via the transaction guard on all exits and failures; retain the existing isolation and in-transaction lock calls.

Acceptance evidence: focused PostgreSQL concurrency test passes; existing SQLite coordination/contract tests and PostgreSQL concurrency/coordination tests pass; no-default build and strict Clippy pass.

### Work package C — Documentation and planning records

Intent: record the lock-ordering invariant and corrective boundary.

Required changes: update `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-runtime.md` if the request/coordination description needs the pre-snapshot rule, `AGENTS.md` convention, roadmap milestone 23 and dependency/status text, registry row, and M023 closure record after verification.

Acceptance evidence: documentation and planning consistency tests pass.

### Work package D — Representative-host requalification

Intent: replace the defective matrix evidence with evidence from the corrected release binary and close the finding.

Required changes: rebuild the Linux release binary from the corrected tree; rerun the M020 paced-stream reproduction; rerun all 51 M009 matrix cells against real PostgreSQL on the representative host; copy sanitized reports into the evidence directories; update evidence README, closures, roadmap, registry, and docs truthfully, including any remaining binding-limit or degradation observations.

Acceptance evidence: final binary hash recorded; both M020 reproduction cells and all 51 matrix cells run; correctness audits pass; any residual errors/limits are reported truthfully in the evidence index and closure records; M009 does not claim a clean envelope where raw observations show degradation.

## 8. Failure, cancellation, restart, contention semantics

- **Lock contention:** all coordination callers acquire one sorted lock set before `BEGIN`; waiters hold no serializable snapshot while waiting and cannot deadlock on overlapping keys because acquisition order is identical for every set.
- **Serialization retry:** if a non-lock concurrent write still yields SQLSTATE 40001, the transaction rolls back and replays with a fresh snapshot while the same session lock set remains held.
- **Cancellation:** dropping the async future sets the cancellation flag; a blocking lock acquisition that later succeeds observes the flag before beginning a transaction, and the guard releases the session lock before returning the lease. A connection whose unlock or partial-acquire cleanup fails is discarded so a pooled caller never inherits held locks.
- **Panic/error:** the transaction guard rolls back an open transaction and releases session locks on drop; unlock failure discards the lease.
- **Database outage/restart:** lock acquisition or unlock errors map to the existing closed/backend failure paths and fail closed; no cache or SQLite fallback is introduced.
- **Leader/fencing:** leader acquire/renew keep the same lock key, epoch, and expiry semantics; a cancelled lock waiter creates no leader row.
- **Multi-instance load:** shared keys remain shared across nodes; per-node and deployment-wide serialization boundaries are unchanged except for eliminating retry-storm amplification.

## 9. Compatibility and migration

No schema, migration, checksum, manifest, configuration, protocol, route, or stored data change. PostgreSQL coordination rows keep their existing shape and lock-key vocabulary (session and transaction advisory locks use the same key namespace and behave reentrantly for one backend). SQLite and single mode remain process-local and unchanged. The connection transaction trace still sees `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE` and the existing statement witnesses. Existing databases and deployments need no migration or configuration change.

## 10. Required tests

- Focused PostgreSQL concurrency regression: `cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_concurrent_admission_remains_available -- --ignored --exact --test-threads=1` with `EGGPOOL_TEST_POSTGRES_URL` set to a disposable PostgreSQL database; covers 64 callers across two nodes for authentication, fairness, raw-body, capacity, quota, leader election, error cleanup, advisory-lock inventory, and cancellation behind a held session lock.
- Existing PostgreSQL coordination fixture: `postgres_coordination_fixture_uses_a_disposable_schema` (same env) for capacity, visibility, leader, flush-event, quota, and existing two-node checks.
- Existing PostgreSQL concurrency target: `cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker` with `EGGPOOL_TEST_POSTGRES_URL` set.
- SQLite/coordinator regression surface: full serial workspace suite, including existing `rust/tests/coordinator_c010.rs`, `rust/tests/runtime_lifecycle_r008.rs`, and contract/operation-catalog tests.
- Strict Clippy, no-default `check`/`clippy`, formatting, tooling suite, release-doc validation, and `git diff --check`.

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

## 12. Documentation updates

- `architecture/deep-dive-database.md` — document the PostgreSQL session advisory lock-before-`BEGIN` rule, lock ordering, cancellation/unlock discard semantics, and preserved serializable isolation.
- `architecture/deep-dive-request-lifecycle.md` or `architecture/deep-dive-runtime.md` — keep the shared coordination request-path description truthful where authentication/fairness/raw-body/quota calls are described.
- `AGENTS.md` — add the concise convention that serialized shared-coordination transactions acquire session advisory locks before `BEGIN` so PostgreSQL takes the snapshot after lock waits.
- `docs/deployment.md` — ensure multi-instance operational guidance and qualification notes reflect the corrected coordination behavior and any measured binding limits from the rerun.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, `plans/implementation/public-production/023-...md`, and `plans/closure/public-production/023-status.md` — register and close this corrective with exact verification evidence.

## 13. Acceptance criteria

- On real PostgreSQL, 64 concurrent callers across two nodes complete authentication, fairness, raw-body, capacity, quota, and leader coordination without storage errors, with exact capacity/quota/leader outcomes and no residual advisory locks.
- The focused concurrency test fails on the baseline implementation and passes with the corrected release tree.
- Existing coordination, contract, concurrency, SQLite, and tooling suites pass; strict Clippy, no-default check/clippy, release-doc validation, and `git diff --check` pass.
- The corrected release binary is built on the representative Linux host, the M020 paced-stream reproduction and all 51 M009 matrix cells run on it, and reports remain sanitized and truthful.
- No schema, migration, configuration, route, ceiling, dependency, financial, or unrelated production behavior changes.
- Historical closure records remain immutable; M023 closure records every finding and residual limit without an unresolved high or critical finding.

## 14. Stop conditions

Stop and report rather than improvise when: an unresolved architecture ownership decision is needed; a hard dependency is absent; a schema or migration change appears required; serializable safety cannot be preserved without weakening another invariant; representative hardware or real PostgreSQL evidence remains unavailable; a new high-severity finding outside this scope appears; or scope would expand into M021/M022/M009 production changes.

## 15. Closure evidence required

- Exact baseline and post-fix focused test results, including the baseline failure count and passing post-fix phase coverage.
- Exact local commands and results for formatting, strict Clippy, no-default check/clippy, full serial workspace suite, local PostgreSQL coordination/concurrency/read-compatibility tests, tooling suite, release-doc validation, and `git diff --check`.
- Representative-host release binary hash and size, M020 reproduction report digest/fields, 51-cell matrix disposition and raw error/degradation facts for every load cell, and correctness-audit outcomes.
- Documentation/planning consistency results and a list of preserved immutable records.
- Severity-tagged residual findings, if any, with explicit disposition; no unresolved high or critical finding in a closed record.

## 16. Handoff notes

- Tests must run serially (`--test-threads=1`); PostgreSQL tests require `EGGPOOL_TEST_POSTGRES_URL` pointing at a disposable database and create/drop their own schemas. Never place the URL in git, plan text, logs, or evidence.
- The focused concurrency test uses a raw admin connection only to hold/release one advisory lock for cancellation; it drops its schema and closes pools.
- Do not weaken serializable isolation, remove lock keys, add schema/config leaves, or edit M006/M007/M013/M014/M018 closure records.
- The M009 matrix remains pure qualification: any further production defect exposed after this fix needs a new corrective plan, not an edit inside M009.
