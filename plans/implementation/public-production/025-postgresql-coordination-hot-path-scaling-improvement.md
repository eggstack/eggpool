# Public Production Milestone 25 — PostgreSQL coordination hot-path scaling improvement

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-25--postgresql-coordination-hot-path-scaling-improvement`
- `plans/subsystems/public-production-roadmap.md#milestone-7--multi-instance-public-serving-over-postgresql`
- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`

Corrective and improvement references:

- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md` and `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md` and `plans/closure/public-production/007-status.md`
- `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md` and `plans/closure/public-production/018-status.md`
- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` and `plans/closure/public-production/023-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep storage topology, fail-closed public gates, and settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — this improvement removes avoidable hot-path work and writes; it makes no capacity guarantee and changes no transport ceiling.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — one shared persistence contract and SQL path across backends.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — shared coordination and leases remain fail-closed.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — runtime flavour and 1,024 transport ceilings stay unchanged; this plan improves database work inside that envelope.

Primary class: infrastructure

## 1. Objective

Reduce the PostgreSQL shared-coordination cost per public request by reusing prepared statements on each physical pool connection, deferring `eggpool_lastval()` until a caller reads the insert id, replacing per-request exclusive node-lease writes with a read-only active-lease verification under shared node advisory locks, and replacing per-request global expiry cleanup with active-row predicates plus the existing bounded background prune.

## 2. Why this milestone is ready

`public-production` M006, M007, M018, M023, and M009 are closed; M023 established sorted session advisory locks and the exact transaction guard that this plan extends. The M009 matrix and the per-request persistence map show measurable database work on the authenticated public path, and independent scaling review identified these changes as separable from the ADR-0039/ADR-0040 transport and runtime ceilings. Local PostgreSQL 17.12 is available for focused concurrency and lifecycle tests, and the representative Linux host is available if a focused repro is needed. M024's pool invariant fix is a hard prerequisite; this plan starts after M024 is implemented and closed. No schema or configuration dependency is open.

## 3. Current implementation evidence

- `rust/src/db/sql.rs` prepares every statement on every execution through `PgSession::prepare`, calling `tokio_postgres::Client::prepare` each time; there is no per-connection prepared-statement cache.
- Every PostgreSQL INSERT that changes a row runs an extra `SELECT eggpool_lastval()` round trip in `PgSession::execute_prepared`, even when the caller never asks for `last_insert_rowid()`.
- The coordination transaction path acquires session advisory locks before `BEGIN`, but every hot operation includes `node_lock_key(node_id)` exclusively. `ensure_node_lease_tx` additionally takes an in-transaction node lock and updates the node lease row (extending `expires_at` and `updated_at`) on each request. That serializes all coordination traffic for one node and writes the lease row on every hot operation.
- Hot operations run global or broad cleanup DELETEs on each request: fairness deletes all expired buckets, raw-body deletes all expired reservations, token-rate deletes all expired token-rate buckets, login/registration throttles clean broad throttle sets, capacity deletes per-key expired permits, and quota deletes expired quota permits. Active accounting already filters expiry in several paths but the DELETEs remain write amplification under concurrency.
- `consume_token_rate` runs inside a READ COMMITTED publication transaction with no session advisory locks and currently calls `ensure_node_lease_tx`, which attempts to write the node lease and take a node transaction lock in a path that must remain composable inside publication.
- Why this is scalable work inside existing boundaries: M009 measured PostgreSQL single- and multi-instance degradation with long pool waits and 500/503 outcomes at high concurrency; the transport ceilings and runtime flavour are explicitly ADR-gated and unchanged. Reducing round trips, per-request lease writes, global deletes, and node serialization directly lowers shared-coordination hold time without adding schema, configuration, routes, or capacity claims.

## 4. Invariants that must not regress

- PostgreSQL and SQLite behavior stays on the shared persistence contract; SQLite's single gate and local behavior are unchanged.
- Sorted, deduplicated session advisory locks are acquired before `BEGIN`, replayed safely within the bounded attempt limit, released in reverse order on every exit, and any partial-acquire/unlock failure discards the lease; zero residual advisory locks remain.
- `SERIALIZABLE` isolation for coordination commands and existing trace validation remain in force.
- Node lease ownership, fencing epoch, TTL, stale permit/reservation cleanup, and fail-closed behavior remain authoritative; a node without a live lease must not admit shared coordination work.
- Capacity permits, quotas, raw-body reservations, fairness buckets, token-rate buckets, and throttles keep exact limits, expiry semantics, and key isolation.
- Prepared statements never cross physical connections; a discarded, closed, or failed client never leaves its cache reusable.
- `prune_expired` remains the bounded background reclaimer; per-request expiry filters never count expired rows as active, and rows are eventually reclaimed.
- No schema, migration, checksum, configuration leaf, protocol, route, HTTP status, dependency, runtime flavour, transport ceiling, or financial behavior changes. `scripts/qualification_sbc.py` and historical closures remain unchanged.

## 5. Scope

### In scope

- Per-physical-connection bounded prepared-statement cache with slot lifecycle ownership and tests.
- Lazy `eggpool_lastval()` retrieval with fallible `last_insert_rowid` propagation.
- Session lock modes (shared/exclusive) and normalized lock-key sets in the transaction guard.
- Read-only active node-lease verification for hot coordination operations with renewal as the sole lease writer, including shared node pre-locks and removal of redundant in-transaction node locks.
- Expiry-filtered active reads and targeted reset/eviction in place of per-request broad DELETEs, retaining `prune_expired`.
- Focused PostgreSQL concurrency, expiry, lease-loss, cache-churn, and lock-inventory tests; documentation and closure updates.

### Explicitly out of scope

- Changing the 1,024 connection/in-flight ceilings, Tokio `current_thread` runtime, provider fan-in architecture, SQLite gate, or adding a shared capacity queue; those remain ADR-0039/ADR-0040 gated or owned elsewhere.
- New schema, migrations, indexes, columns, configuration leaves, or database-driver dependencies.
- Changing capacity policy vocabulary, routing selection, quota math, billing, settlement, or wire behavior.
- Adding an HTTP `BackendBusy` overload response or broad operator scaling guide; M026 owns those.
- Claiming a new throughput or zero-error capacity envelope; M009's retained facts remain the measured evidence.

## 6. Required production changes

- `rust/src/db/sql.rs` and `rust/src/db/postgres.rs`: attach a bounded per-slot statement cache (`Arc<PgStatementCache>`) to each `IdleClient`/lease. `PgSession` is reconstructed per transaction/session call, so it must clone the slot's `Arc` cache rather than own a fresh cache; consult the cache keyed by adapted SQL, prepare on miss, and execute the cached `Arc<tokio_postgres::Statement>`. Bound the cache (256 entries) with deterministic eviction; the cache belongs to one physical connection, is reused only while that connection returns to idle, and is dropped when the slot is discarded, closed, or fails. Keep trace recording behavior unchanged: every `Connection::prepare` call still records `StatementAction::Prepared`, including cache hits; add a slot-reuse trace validation test. Cache eviction is independent of the current distinct-statement count and is pinned by unit tests.
- `rust/src/db/sql.rs` and callers: replace the eager `SELECT eggpool_lastval()` in `execute_prepared` with a pending flag set after a successful insert; resolve the identity through the cached statement only when `Connection::last_insert_rowid()` is read, returning a `Result<i64>` (or equivalent fallible result). Specify PostgreSQL behavior exactly: SQLSTATE `55000` from `eggpool_lastval()` means no identity was generated in this session and returns the previous identity (0 on a fresh connection), matching today's non-identity-table behavior; transport, SQL, or other database errors propagate. Keep SQLite behavior unchanged. Census and update every Rust `last_insert_rowid()` caller (including publication, quota, capacity, raw-body, ping, billing-ledger, and test callers) to propagate the fallible result.
- `rust/src/db/connection.rs`: introduce a typed session lock key with shared/exclusive mode and a normalization helper that sorts by key and deduplicates with exclusive dominating shared. The guard records the normalized entries, acquires `pg_advisory_lock` or `pg_advisory_lock_shared` per entry before `BEGIN`, and unlocks the matching function in reverse order, discarding the lease on partial acquire or unlock failure. SQLite continues to ignore session lock sets. The pre-lock mode census is fixed: **all non-node session keys remain exclusive** (fairness, raw-body, quota account, every capacity key, registration/login throttle, leader, and any other existing key); **only the node key is shared** for hot operations, while `renew_node_lease` takes the node key exclusive. In-transaction advisory locks for the non-node keys are retained as reentrant defense; hot operations must not take an exclusive in-transaction node advisory lock. `consume_token_rate` is the one hot path with no session locks: it keeps its in-transaction token-rate key advisory lock inside the READ COMMITTED publication transaction and performs only a read-only lease check with no node session lock or node write. Leader operations are unchanged: their leader key stays exclusive and their in-transaction leader lock remains.
- `rust/src/db/domains/coordination.rs`: make `renew_node_lease` the sole writer of the node lease via `ensure_node_lease_tx` under an exclusive node lock and its existing in-transaction node lock. Add a read-only active-node-lease check that loads holder, fencing epoch, expiry, and database time in one query and returns `LeaseLost` when missing, expired, holder-mismatched, or epoch-mismatched as applicable. Hot operations (`admit_fairness`, `reserve_raw_body`, `grow_raw_body`, `try_reserve_quota`, `acquire_capacity_permits`, `check_registration_throttle`, `login_allowed`, `record_login_failure`, `personal_token_allowed`, `record_personal_token_failure`, and `consume_token_rate`) must use the shared node session lock where they have session locks and this read-only verification; they must not extend, recreate, or delete the node lease or its epoch. Missing or expired node lease fails closed with the existing lease-lost classification; renewal restores the lease on its next tick. The retained cadence constants are: renewal due every 10 s, node TTL 30 s, prune every 60 s, with the supervisor task tick driving the due checks.
- `rust/src/db/domains/coordination.rs`: replace per-request broad expiry DELETEs with active predicates: fairness bucket lookup/count/min/upsert ignores/resets expired rows, token-rate lookup/count/eviction updates active rows only, raw-body principal totals/existence/distinct-count/grow sum filter `expires_at > now`, quota active slots use the existing live-lease and expiry join, capacity accounting already uses the live lease/expiry filter and drops the per-key cleanup DELETE, and login/registration throttle reads/counts/evictions filter active rows and reset only the matching expired key. Make `prune_expired` genuinely bounded for every coordination table it drains (batch limits on buckets, throttles, raw-body reservations, flush events, node leases, and the existing capacity batch) so a tick cannot hold an unbounded delete; preserve the existing return value as the capacity-removed count and update tests to drain repeated bounded batches.
- Update the architecture deep dives and any docs that state per-request lease renewal or cleanup behavior; describe the renewal cadence, fail-closed window, cache ownership, and expiry-filter semantics.

## 7. Ordered work packages

### Work package A — Prepared statement cache

Intent: remove repeated PostgreSQL parse/describe round trips while keeping statement ownership tied to one physical connection.

Required changes: bounded cache type and unit tests; wiring into `PostgresLease`/`IdleClient`/`PgSession`; verify no cache reuse across a discarded or replaced connection; ensure prepared trace actions stay accurate.

Acceptance evidence: repeated queries on one slot prepare once; eviction is bounded; connection churn/discard creates a fresh cache; no test observes a statement from another client.

### Work package B — Lazy lastval

Intent: remove the extra identity round trip unless a caller asks for it.

Required changes: pending flag in `PgSession`; fallible `last_insert_rowid` resolution using the cached content path; update domain callers to propagate errors; preserve insert semantics for tables with and without identity.

Acceptance evidence: inserts no longer issue an immediate extra `SELECT eggpool_lastval()`; reading the id after an insert returns the expected id; a table without identity preserves the prior value; query failure propagates rather than silently returning stale data.

### Work package C — Session lock modes and read-only node verification

Intent: stop serializing all hot coordination through an exclusive node lock and a per-request lease write while preserving fail-closed fencing.

Required changes: typed lock keys with shared/exclusive modes and normalization; exclusive node lock for renewal only; shared node pre-lock plus read-only active-lease check for hot operations; remove redundant in-transaction node locks; preserve token-rate in-transaction key lock.

Acceptance evidence: two concurrent hot operations on one node proceed concurrently while a renewal still excludes them; an expired or missing node lease fails closed with lease-lost; renewal extends/bumps epoch and stale permit/reservation cleanup still holds; cancellation and unlock failures discard the lease; zero residual advisory locks; concurrent admission tests preserve exact capacity/quota/fairness/raw-body limits.

### Work package D — Expiry-filtered coordination reads

Intent: remove per-request global cleanup writes without retaining expired rows as active.

Required changes: replace broad DELETEs with expiry-filtered reads and targeted reset/eviction; retain bounded `prune_expired`; update tests that assumed immediate row deletion.

Acceptance evidence: expired rows never count toward limits or principal capacity; active limits remain exact; reusing an expired key resets it correctly; `prune_expired` still bounds capacity cleanup; bounded row growth is verified by tests and explained in docs.

### Work package E — Focused PostgreSQL lifecycle and concurrency tests

Intent: prove the cache, lease, lock-mode, and expiry behavior on real PostgreSQL with observable synchronization.

Required changes: disposable-database ignored tests covering cache reuse/discard, lazy lastval, shared-vs-exclusive node locks, lease expiry mid-request, two-node renewal/epoch stale cleanup, expiry filters and prune cleanup, and existing concurrent admission with zero residual locks; no fixed sleeps for correctness.

Acceptance evidence: all focused PostgreSQL tests pass serially with environment-only URL; pre-fix behaviors fail where practical; full gates pass.

### Work package F — Documentation, closure, registration

Intent: document the behavior change and close the improvement honestly.

Required changes: update `architecture/deep-dive-database.md`, `architecture/deep-dive-runtime.md`, and relevant operator docs; write the M025 closure record; update roadmap/registry and closure citation registration.

Acceptance evidence: docs explain renewal-only lease writes and fail-closed window, cache lifetime, and expiry-filter semantics; closure records command outcomes without claiming a new capacity envelope.

## 8. Failure, cancellation, restart, contention semantics

- A prepared statement belongs to one physical connection. If the connection task closes, the client reports closed, or the lease is discarded, the slot and its cache are dropped; the next acquire creates a fresh client and cache.
- Lazy identity lookup is attempted only after a successful insert and only when a caller reads the id; a failure is returned as a database error, not hidden. No identity column leaves the previous session identity intact.
- Hot operations holding a shared node session lock may run concurrently. Renewal takes an exclusive node session lock, waits for current shared holders, extends or bumps the node lease, deletes stale permits/reservations on an epoch bump, and then releases. A hot operation arriving while renewal waits queues behind it under PostgreSQL lock ordering and then verifies the live lease.
- If renewal has not run within the node TTL (30 s), hot operations fail closed with the lease-lost classification instead of extending the lease themselves. The startup path and task supervisor still perform initial renewal and periodic renewal (10 s due cadence); no request resurrects an expired lease. A restart after lease expiry bumps the epoch on renewal and fences prior permits/reservations.
- Explicit token-rate exception: `consume_token_rate` runs inside the READ COMMITTED publication transaction with no node session lock, so its read-only lease check is a point-in-time fail-closed gate; a lease expiry or epoch bump racing after that read and before publication commit can still allow that one soft token-rate bucket charge to commit. Token-rate buckets are not epoch-keyed and are a short-window rate limiter, not monetary or capacity state; publication's own durable checks still determine whether the request may be published. Every subsequent shared operation verifies the live lease again. The focused test asserts an already-expired or missing lease refuses token-rate admission and that the exception is documented rather than silently assumed away.
- Session lock normalization keeps deterministic acquisition order and reverse release. Partial acquisition, cancellation, or unlock failure discards the pooled lease and never returns it with held locks.
- Expired coordination rows are ignored immediately by active predicates and reclaimed asynchronously by the existing bounded prune; they never consume active capacity or quota.
- Concurrency tests synchronize on database state, lock visibility, or explicit barriers under bounded timeouts; no fixed millisecond sleeps or yield-count loops decide correctness.

## 9. Compatibility and migration

No schema or migration changes. Existing tables, columns, keys, TTLs, lease kinds, capacity quota rows, and API/DTO surfaces stay unchanged. Prepared statements and lazy identity are internal transport changes; SQLite keeps its exact behavior. The observable behavior change is intentional and documented: a node whose lease has expired fails coordination closed until renewal restores it, rather than having arbitrary hot requests extend the lease. PostgreSQL prepared-statement caches are process-local and discarded with their connection; no configuration leaf controls the cache size. Existing evidence reports and closure records remain immutable; M025's closure records its own focused test evidence.

## 10. Required tests

- Unit tests for bounded prepared-statement cache insertion, reuse, eviction bound, per-slot isolation, and discard/close dropping the cache.
- PostgreSQL lifecycle test for prepare reuse and cache churn across discarded connections; lazy lastval test for identity insert, non-identity table preservation, and error propagation.
- Session lock-mode tests: shared/shared concurrency, shared blocked by exclusive renewal, exclusive blocked by shared holder, sorted normalization with exclusive dominance, reverse unlock, and zero residual locks in `pg_locks`.
- Node lease tests: read-only hot verification fails for missing/expired/wrong-holder/wrong-epoch lease; renewal creates/extends/bumps epoch; epoch bump deletes stale capacity/raw-body rows; concurrent two-node admission preserves limits; lease expiry mid-request fails closed; token-rate admission refuses an already-expired lease and its point-in-time exception is documented; cancellation releases locks and discards lease where needed; shared node locks let two hot operations run concurrently while exclusive renewal excludes them.
- Expiry tests: fairness, token-rate, raw-body, quota, capacity, login and registration throttles ignore expired rows without any prune, reset reused keys, preserve limits, and are reclaimed by repeated bounded `prune_expired` ticks; update the capacity lease test that expected immediate per-request deletion and verify each prune batch bound.
- Focused PostgreSQL test run via `EGGPOOL_TEST_POSTGRES_URL` on a disposable database, plus full serial workspace suite, strict default/no-default Clippy and check, Ruff, Pyright, tooling pytest, release-doc validation, and `git diff --check`.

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

Run the focused PostgreSQL ignored targets serially with a disposable database URL supplied only through an environment variable; never print or store the URL. Confirm `scripts/qualification_sbc.py` and historical closure records remain unchanged.

## 12. Documentation updates

- Update `architecture/deep-dive-database.md` for the per-slot prepared cache, lazy identity lookup, session lock modes, renewal-only node lease writes, fail-closed expiry window, and expiry-filtered active reads plus bounded prune.
- Update `architecture/deep-dive-runtime.md` if it states per-request lease renewal or diagnostics/coordination timing.
- Update `AGENTS.md` concise conventions if a durable repository invariant is added: prepared cache ownership, node lease renewal ownership, session lock modes, and no per-request global expiry deletes.
- Update operator docs where they describe shared-coordination behavior; M026 owns the broader scaling and overload guidance.
- Write the M025 closure record and update registry/roadmap status.

## 13. Acceptance criteria

- Prepared statements are reused per healthy physical connection, bounded, and never survive discard/close or cross connections.
- Identity lookup is lazy, fallible, and preserves insert semantics on tables with and without identity.
- Hot coordination operations take shared node locks and verify a live lease read-only; renewal is the sole writer; expired/missing leases fail closed; lock ordering, replay, unlock, and zero-residual-lock guarantees hold.
- Expired fairness, token-rate, raw-body, quota, capacity, and throttle rows never count as active, are reset/reclaimed correctly, and no per-request broad expiry DELETE remains on the hot path; bounded prune still reclaims them.
- Focused PostgreSQL lifecycle/concurrency tests and all repository gates pass; no schema, config, runtime, transport, or capacity claim change lands; historical closures and `scripts/qualification_sbc.py` remain unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: M024 is not implemented/closed; prepared-statement reuse would require a driver change or unbounded cache; lazy identity cannot preserve typed error propagation without changing a public interface beyond internal callers; shared node locks cannot be proven deadlock-free with the existing sorted acquisition rule; renewal cannot guarantee the lease stays live within TTL under the existing supervisor cadence; expiry filtering changes quota/capacity semantics or requires new schema/index; or any change would alter runtime flavour, transport ceilings, configuration, schema, or HTTP behavior.

## 15. Closure evidence required

The M025 closure record must state the prepared-cache and lazy-identity implementation and test evidence, the session lock-mode and node-lease verification evidence, the expiry-filter and prune evidence, the focused PostgreSQL command outcomes with disposable-DB environment isolation, all full-gate outcomes, documentation updates, and confirmation that no schema/config/runtime/ceiling/historical-closure/qualification-runner change landed. It must not claim a new capacity envelope or a matrix rerun that was not performed.

## 16. Handoff notes

M024 is a hard prerequisite; start from its pool-state invariant. Use local disposable PostgreSQL with environment-only URLs and serial tests. Test shared/exclusive locks and lease expiry with observable database state and bounded timeouts, never fixed sleeps. Preserve the existing sorted-key pre-lock discipline and lease discard rules. Do not widen into transport/runtime/provider fan-in changes or M026 HTTP overload mapping; those are separately scoped.
