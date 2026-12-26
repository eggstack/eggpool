# Public Production Milestone 28 — Shared fairness, PostgreSQL contention, and lifecycle corrective (cycle 2)

Status: implemented

Repository baseline: `5d234a37` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-28--shared-fairness-postgresql-contention-and-lifecycle-corrective-cycle-2`
- `plans/subsystems/public-production-roadmap.md#milestone-27--persistence-qualification-and-guard-corrective-cycle-1`
- `plans/subsystems/public-production-roadmap.md#milestone-24--postgresql-pool-coherence-and-qualification-evidence-corrective`

Improvement references (corrective plan; original plans and closures):

- `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md` and `plans/closure/public-production/027-status.md`
- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md` and `plans/closure/public-production/026-status.md`
- `plans/implementation/public-production/025-postgresql-coordination-hot-path-scaling-improvement.md` and `plans/closure/public-production/025-status.md`
- `plans/implementation/public-production/023-postgresql-shared-coordination-lock-ordering-and-concurrency-corrective.md` and `plans/closure/public-production/023-status.md`
- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` and `plans/closure/public-production/020-status.md`
- `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md` and `plans/closure/public-production/018-status.md`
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

Correct the nine evidence-backed defects found in the second post-M027 bug-hunt cycle: make shared multi-mode fairness certification non-consuming and faithful to the local conservative refusal semantics, make concurrent duplicate publication on PostgreSQL return the idempotent result instead of HTTP 500, bound PostgreSQL advisory-lock waits so stalled holders cannot park pooled connections indefinitely while preserving existing wait observability and migration semantics, close the wrapped finalization busy-mapping gap in both endpoint error mappers, make the generation factory's wire-preference swap panic- and cancellation-safe, capture the Tokio runtime handle for leader/raw-body/quota guard releases, execute crash reconciliation's classification as one declared snapshot read, reject zero-capacity PostgreSQL pools at the database layer, and classify PostgreSQL lock-timeout/cancellation SQLSTATEs as the bounded busy class. Land regression coverage on the production and guard paths with no schema, migration, configuration leaf, protocol, route, runtime, transport-ceiling, provider, or capacity-claim change.

## 2. Why this milestone is ready

M009 and M018–M027 are implemented and closed, so the shared coordination, publication, finalization, generation-factory, and persistence surfaces are stable and bounded. Every finding retained in the cycle-2 audit was reproduced against the current tree; the PostgreSQL lock-timeout behavior was additionally verified on a disposable local PostgreSQL 17.12 instance. Each repair is locally repairable without an architecture decision or new dependency, and testable with focused Rust targets, pure classifier/decision helpers, deterministic fixtures, the existing live-PostgreSQL harness, and the existing serial/gate matrix. No schema migration, new configuration leaf, accepted-ADR change, or external service is required.

## 3. Current implementation evidence and unclosed findings

This corrective plan closes the following findings recorded in the cycle-2 audit. Each finding names its reproduction/evidence and why the earlier verification missed it:

- **F12 — Shared multi-mode fairness certification double-consumes tokens and pollutes the legacy principal bucket (high).** `rust/src/server/middleware.rs:884-897` and `:978-989` call the consuming `coordination.admit_fairness(global_policy, None)` to certify a possible global refusal, and `:1024-1026` calls `coordination.admit_fairness(fairness_policy, principal_id)` to admit. `rust/src/coordination/mod.rs:170-192` maps `None` to the shared `legacy` principal bucket, so both calls consume the global bucket and browser traffic decrements the legacy bucket. The local path (`rust/src/request/admission_fairness.rs:261-299`) already has a read-only `certify_global_refusal`; the shared path had no non-consuming certification operation. Earlier shared-admission tests checked refusal decisions and token accounting on the consuming path but never compared the shared certification with the local conservative semantics or inspected the `legacy` bucket after browser/unattributed traffic.
- **F13 — Concurrent duplicate publication on PostgreSQL returns HTTP 500 instead of idempotent `AlreadyPublished`/`DuplicateConflict` (high).** `rust/src/db/domains/coordinator_publication.rs:309-315` runs one named transaction at `max_attempts = 1` (`rust/src/db/connection.rs:1657-1675`); the absent-row probe at `:367-389` uses `SELECT ... FOR UPDATE`, which locks nothing when the row is absent. The loser of a concurrent insert receives SQLSTATE `23505` (`rust/src/db/sql.rs:1759-1763`), wrapped as `DatabaseError::Query { source: Constraint { conflict: true } }` by `rust/src/db/connection.rs:4024-4037`, surfaced as `PublicationError::Database` (`rust/src/coordinator/endpoints.rs:858-861`) and HTTP 500, instead of the idempotent outcome `rust/src/coordinator/publication.rs:503-519` produces from a re-read. Earlier tests covered sequential duplicate replay (`rust/tests/coordinator_publication.rs:860-885`) but not two concurrent publications of the same idempotency key.
- **F14 — Unbounded PostgreSQL advisory-lock waits can park pooled connections indefinitely and ignore cancellation (high).** `rust/src/db/connection.rs:3094-3123` acquires session advisory locks through blocking `pg_advisory_lock`/`pg_advisory_lock_shared` calls with no deadline, and `rust/src/db/sql.rs:1802-1822` parks with no bound; no `lock_timeout`/`statement_timeout` exists in the runtime. A stalled holder ties up waiter connections and blocking threads, and dropping the async future cannot interrupt the server-side wait, so a long stall can drain the bounded pool and stall publication/finalization. `docs/deployment.md:531-552` and `architecture/deep-dive-database.md:366-383` describe cancellation while waiting without bounding the wait. Earlier tests exercised contention with short critical sections and cancellation in the pre/post-lock phases, not an indefinitely stalled lock holder.
- **F15 — Endpoint mappers miss `FinalizationError::Database(DatabaseError::BackendBusy)` (low).** `rust/src/coordinator/endpoints.rs:815-816` and `:833-834` map only the dedicated `FinalizationError::BackendBusy` variant; a wrapped `FinalizationError::Database(#[from] DatabaseError)` carrying `DatabaseError::BackendBusy` (`rust/src/coordinator/finalization.rs:155`) falls through the wildcard to `EndpointError::Finalization` (HTTP 500, no `Retry-After`), although `rust/src/coordinator/finalization.rs:1878-1882` normalizes the wrapped form in the supervisor path. Earlier overload mapping tests constructed the dedicated variant, not the wrapped database error.
- **F16 — Generation factory wire-preference swap leaks candidate preferences on panic or cancellation (medium).** `rust/src/runtime_lifecycle/generation.rs:740-746` snapshots and installs process-wide configured wire preferences before construction; `:752-760` and `:793-803` restore them only on the two explicit error paths, and `:817-820` captures the rollback snapshot only at final success. A panic during construction or cancellation of the awaited build drops the candidate without restoring the previous preferences, leaving unpublished candidate preferences live for active traffic. Earlier tests exercised returned errors and normal builds, not panic unwind or future cancellation between install and `PreparedGeneration::new`.
- **F17 — Shared quota, raw-body, and leader guard drops rely on `Handle::try_current()` (low).** `rust/src/coordination/mod.rs:601-621`, `:686-699`, and `:726-747` call `Handle::try_current()` in drop/background release; on a thread with no ambient runtime the release flag is set but no database deletion/release runs, so a quota reservation stays counted until the live node lease expires (24 hours), a raw body until its 300-second TTL, and the leader lease until its TTL. The capacity permit guard at `:831` already captures the runtime at construction (M018). Earlier guard tests dropped guards on runtime threads.
- **F18 — `classify_bounded` declares `SnapshotRead` but executes autocommit reads (low).** `rust/src/db/domains/coordinator_reconciliation.rs:21-25` declares Read/`SnapshotRead`, but `:42-159` implements it with `database.sql_call`, so on PostgreSQL the ten COUNT queries run as separate implicit transactions instead of one consistent snapshot, bypassing the declared contract and its trace validation. Earlier reconciliation fixture tests asserted classification results, not the transaction/snapshot shape declared by the operation spec.
- **F19 — Zero-capacity PostgreSQL pool accepted at the database layer (low).** `rust/src/db/postgres.rs:301` creates `Semaphore::new(capacity)` from the provided value; only `rust/src/config.rs:3129-3132` enforces `1..=64` in `Config::validate`. A `DatabaseConfig { pool_max_connections: 0, .. }` opened directly via `Database::open`/`PostgresPool::open` yields a zero-permit semaphore whose first acquire waits for the pool timeout and returns `BackendBusy` instead of a configuration error. Earlier database-layer tests used valid capacities because config-level tests covered the bound.
- **F20 — SQLSTATE `55P03`/`57014` classify as generic backend query failures (low).** `rust/src/db/sql.rs:1750-1780` handles `23505`, `23502/23503/23514/23P01`, `40001/40P01`, `25006`, and connection-failure codes, and otherwise falls through to `Error::Backend`. Lock timeouts (`55P03`) and statement/query cancellations (`57014`) therefore become `DatabaseError::Query` and HTTP 500 rather than the bounded busy class. Earlier error-classification tests covered serialization/deadlock and constraint codes but not lock-timeout/cancellation codes.

## 4. Invariants that must not regress

- PostgreSQL `DatabaseError::BackendBusy` remains the only overload signal mapped to HTTP 503/`Retry-After: 5`/`service_busy`; mapping stays limited to direct publication/finalization paths, and SQLite busy remains `DatabaseError::Busy` with no retry hint.
- Shared admission fairness keeps exact refusal semantics, fairness headers, and token accounting for every principal class; certification never consumes tokens or creates or mutates bucket rows, and the local and shared conservative global-refusal decisions agree.
- Publication idempotency and conflict semantics stay exact: one request/attempt/reservation/routing-decision row per published request, replay identity matches the winning row, and `AlreadyPublished`/`DuplicateConflict` remain the declared outcomes; fault-injection behavior is unchanged.
- PostgreSQL session advisory locks keep their sorted, deduplicated, pre-`BEGIN` acquisition order, in-transaction reentrant defense, reverse-order unlock, lease discard on partial-acquire/unlock failure, and existing wait-observability and cancellation semantics; migrations keep their advisory lock and checksum semantics with unbounded waiting for the fixed migration lock.
- Generation publication keeps complete immutable candidates, atomic preference swap, and `PreparedGeneration` abort/transfer/accept/drop rollback behavior; an unpublished or cancelled candidate never leaves its wire preferences live.
- Guard drops release their shared state regardless of the dropping thread's runtime context; capacity-permit renewal fencing stays the M018 contract.
- SQLite stays one connection/gate/worker with WAL/NORMAL; reconciliation snapshot semantics and crash-reconciliation money invariants stay unchanged; no schema, migration, checksum, configuration leaf, route, method, wire codec, runtime flavour, transport ceiling, provider architecture, capacity claim, or historical closure/evidence JSON changes; `scripts/qualification_sbc.py` stays unchanged.
- Strict Clippy `-D warnings`, default and no-default check/clippy parity, serial Rust tests, Ruff, Pyright, tooling pytest, release-doc validation, and `git diff --check` remain green.

## 5. Scope

### In scope

- Non-consuming shared fairness certification: operation catalog entry, snapshot-read domain query with a pure decision helper, `SharedCoordination` method, and both middleware certification call sites for F12.
- Bounded unique-conflict retry for the publication transaction with a typed conflict predicate for F13.
- Session-level PostgreSQL `lock_timeout` at connection creation, unbounded waiting restored for the migration advisory lock, SQLSTATE busy classification for `55P03`/`57014`, and documentation updates for F14/F20.
- Wrapped `FinalizationError::Database(BackendBusy)` arms in both endpoint error mappers for F15.
- RAII wire-preference guard in the generation factory for F16.
- Captured runtime handles for leader, raw-body, and quota guard releases for F17.
- Snapshot-read execution for crash-reconciliation classification for F18.
- Zero-capacity PostgreSQL pool rejection at the database layer for F19.
- Regression tests on production paths and planning registration, closure record, and citation registration for this corrective milestone.

### Explicitly out of scope

- Broadening `BackendBusy` mapping beyond direct publication/finalization paths, or changing overload status/body/header contracts.
- New schema, migrations, checksums, configuration leaves, routes, protocol changes, runtime/transport ceilings, shared capacity queues, provider changes, or capacity qualification reruns.
- Switching advisory-lock acquisition to `pg_try_advisory_lock` polling or changing lock keys/order.
- Reworking `scripts/qualification_sbc.py`, historical closure records, retained evidence JSON, or accepted ADRs.

## 6. Required production changes

- **F12, operation catalog and coordination persistence:** add a non-consuming `CertifyFairness` coordination operation (name `coordination.certify_fairness`, `OperationKind::Read`, `ConcurrencyRequirement::SnapshotRead`) to the operation enum, `ALL`, and the catalog/spec so trace validation and contract tests see it. Implement shared global-refusal certification in the coordination domain using `database.sql_snapshot_by_name`: verify the live node lease read-only, read the policy/bucket state without writing, and decide through a pure helper that mirrors the local conservative semantics (no refusal when global capacity is absent/zero or per-principal capacity is `Some(0)`; no refusal when the global bucket row is absent, when refilled global tokens are `>= 1`, when any live principal bucket has raw tokens `< 1`, or when live principals reach `max_tracked_principals` without a stale bucket; otherwise global `Limited` with retry-after and scope `global`). Expose it on `SharedCoordination` and replace both middleware certification calls (`admit_fairness(global_policy, None)`) with it; keep the later consuming admission unchanged.
- **F13, publication transaction retry:** add `DatabaseError::is_unique_conflict(&self)` matching `DatabaseError::Query { source, .. } if source.is_conflict()`. In `coordinator_publication::publish`, run the named transaction in a bounded loop of at most two attempts, rebuilding the owned closure with cloned owned inputs each attempt and retrying only a unique-conflict `DatabaseError`. Preserve injector behavior (`fail_sql` returns `InvalidQuery`, which does not retry) and all idempotency/conflict outcomes; no schema or constraint change.
- **F14/F20, bounded PostgreSQL lock waits and busy classification:** set session-level `lock_timeout = '5000ms'` once at connection creation in `PostgresPool::connect_one`, executed inside the acquire timeout and mapped through the existing connect-error mapper. Do not switch to try-lock polling. In `MigrationRunner::run_postgres`, temporarily set `lock_timeout = 0` before acquiring the fixed migration advisory lock and restore `'5000ms'` after releasing it, discarding the lease on failure and restoring best-effort on panic. Refactor PostgreSQL SQLSTATE classification into a pure helper over operation, SQLSTATE code, and optional constraint name, classifying `55P03` and `57014` as `sql::Error::Busy`; existing `map_sql_error` maps PostgreSQL busy/serialization to `DatabaseError::BackendBusy`, while coordination-domain errors stay fail-closed. Preserve existing waiting-query and cancellation tests.
- **F15, endpoint error mappers:** add the `FinalizationError::Database(DatabaseError::BackendBusy { .. })` arm in both `map_finite_error` and `map_stream_error`, mapping to `EndpointError::BackendBusy`; keep generic database/unavailable/retry-exhausted mapping unchanged.
- **F16, generation factory preference guard:** replace the manual wire-preference snapshot/restore with an RAII guard that snapshots and installs preferences, restores them on drop unless disarmed, and hands the rollback tuple to `PreparedGeneration::new` on success. Remove the manual restoration on the two error paths; preserve `PreparedGeneration` abort/transfer/accept/drop rollback behavior exactly.
- **F17, guard runtime capture:** capture `Option<tokio::runtime::Handle>` at construction for `LeaderLeaseInner`, `SharedRawBodyReservation`, and `SharedQuotaReservation`, and use the captured handle for drop/background release, matching the capacity permit guard. Do not change release flags, TTLs, SQL, or renewal semantics.
- **F18, reconciliation snapshot read:** switch `classify_bounded` from `database.sql_call` to `database.sql_snapshot_by_name("coordinator_reconciliation.classify_bounded", move |connection| { ... })`; all statements stay read-only `query_row` SELECTs that satisfy SnapshotRead trace validation.
- **F19, pool capacity validation:** reject `pool_max_connections == 0` in `PostgresPool::open` with `DatabaseError::Configuration` before environment/URL lookup.

## 7. Ordered work packages

### Work package A — Non-consuming shared fairness certification (F12)

Intent: shared certification matches local conservative refusal semantics without consuming tokens or touching the legacy bucket.

Required changes: `CertifyFairness` operation entry and catalog/spec branch in the coordination domain; snapshot-read query with pure decision helper; `SharedCoordination` method; replace both middleware certification calls.

Acceptance evidence: pure helper unit tests cover every conservative condition (global absent/zero, per-principal `Some(0)`, missing global bucket, refilled global `>= 1`, any live principal `< 1`, principal saturation without stale bucket, and the limited-global case); a live-PostgreSQL sub-check in `postgres_coordination_child_checks` proves certification writes no rows, creates no legacy bucket, leaves bucket tokens unchanged, and returns global `Limited` only under the conservative conditions; contract/catalog tests include the new operation.

### Work package B — Concurrent duplicate publication idempotency (F13)

Intent: concurrent duplicate publication resolves to the idempotent result instead of HTTP 500.

Required changes: `DatabaseError::is_unique_conflict`; bounded two-attempt publication retry rebuilding owned inputs; preserve injector behavior.

Acceptance evidence: unit test for `is_unique_conflict` (conflict true/false, non-query errors); a live-PostgreSQL concurrent duplicate-publication test in the `postgres_concurrency` case set using two `PublicationService` instances, fresh claims, the same `proxy_request_id` and attempt number, and one `PublicationFaultInjector::block_once_at(PublicationStage::RequestInsert, barrier, entered)` on the winner with `Barrier::new(2)`. Publication transactions serialize on the singleton `policy_state` row lock before `RequestInsert`; the winner is parked there, the loser is started and observed waiting on `policy_state` via `pg_stat_activity` after passing its absent-row probe, and only then is the winner released, asserting one `Published` plus one `AlreadyPublished`, matching identity, one each of request/attempt/reservation/routing-decision rows, and no error; sequential replay tests remain green.

### Work package C — Bounded PostgreSQL lock waits and busy classification (F14/F20)

Intent: stalled advisory-lock holders fail closed within a bounded wait, release pool slots, leave no residual locks, and classify lock timeout/cancellation as bounded busy while migrations keep unbounded waiting for the migration lock.

Required changes: session `lock_timeout = '5000ms'` at connection creation; migration runner temporary `lock_timeout = 0` with restore/discard/panic-best-effort handling; pure SQLSTATE classifier helper mapping `55P03`/`57014` to `sql::Error::Busy`; documentation update for the bounded wait.

Acceptance evidence: pure helper unit tests for `55P03`, `57014`, `40001`/`40P01`, `23505`, and an unclassified code without a driver error; live-PostgreSQL sub-check holding an advisory lock in an admin connection asserting a coordination operation fails closed within a bounded Tokio timeout (15 s), returns its pool slot, leaves no residual advisory locks, and succeeds after release; existing waiting-query and cancellation tests remain green; migration tests pass with the temporary unbounded setting.

### Work package D — Endpoint wrapped finalization busy mapping (F15)

Intent: a wrapped finalization database busy error maps to the same overload response as the dedicated variant.

Required changes: add the wrapped `Database(BackendBusy)` arm to `map_finite_error` and `map_stream_error`.

Acceptance evidence: endpoint mapping tests pass `FinalizationError::Database(busy_database("finalization"))` through both finite and stream mappers and assert 503, `Retry-After: 5`, and the stable `service_busy` body; generic finalization database errors stay 500.

### Work package E — Generation factory wire-preference RAII guard (F16)

Intent: a panicked or cancelled candidate build never leaves unpublished wire preferences live.

Required changes: RAII `WirePreferenceGuard` snapshot/install/restore/disarm; hand rollback tuple to `PreparedGeneration::new`; remove manual error-path restores.

Acceptance evidence: unit tests prove explicit drop restores preferences, panic unwind restores preferences, and success transfers ownership to `PreparedGeneration` with existing abort/transfer/accept/drop rollback behavior intact; existing reload and R004 suites remain green.

### Work package F — Guard runtime-handle capture (F17)

Intent: leader, raw-body, and quota guards release shared state even when dropped off the runtime thread.

Required changes: capture `Option<tokio::runtime::Handle>` at construction and use it in drop/background release, matching the capacity guard.

Acceptance evidence: live-PostgreSQL sub-check inside `postgres_coordination_child_checks` creates the guards inside the runtime, moves them to a `std::thread`, drops them there, and bounded-polls the database rows until deletion/leader release; existing guard-drop tests remain green.

### Work package G — Reconciliation snapshot execution and pool capacity validation (F18/F19)

Intent: reconciliation classification runs as one declared snapshot read, and a zero-capacity pool fails as configuration at the database layer.

Required changes: `classify_bounded` via `sql_snapshot_by_name`; zero-capacity rejection in `PostgresPool::open` before env/URL lookup.

Acceptance evidence: SQLite regression asserts `database.stats().transactions` and `calls` each increment by one for `classify_bounded`; a unit test with `pool_max_connections: 0` and no live database or environment variable asserts the typed `DatabaseError::Configuration`; existing reconciliation fixture tests remain green.

### Work package H — Registration, closure, and verification

Intent: record the corrective milestone and prove the complete gate matrix.

Required changes: register this plan in `plans/registry.md` and the public-production roadmap; after implementation, create the M028 closure record, add its path to `CLOSURE_RECORDS`, update plan/roadmap/registry statuses, and run all focused and repository gates.

Acceptance evidence: registry/roadmap/plan/closure status consistency, closure citation guard, PostgreSQL test gating guard, pure/focused tests, full serial Rust suite, no-default check/clippy, Ruff/Pyright/tooling pytest/release docs, and `git diff --check` all pass; commit and push the completed cycle.

## 8. Failure, cancellation, restart, contention semantics

- Shared fairness certification is read-only in one snapshot read and verifies the live node lease; a missing/expired lease stays fail-closed, and certification never creates or mutates bucket rows. The later consuming admission remains authoritative and unchanged.
- Concurrent duplicate publication: the first committer wins; the loser retries once after the unique conflict, re-reads the winning row, and returns `AlreadyPublished` (or `DuplicateConflict` when identity differs). Non-conflict errors and injected faults do not retry; no partial rows survive a rolled-back attempt.
- PostgreSQL lock waits: a holder stalled beyond five seconds causes `55P03`/`57014` classification as `sql::Error::Busy`, mapped to `DatabaseError::BackendBusy`; the connection's blocking closure returns, the pool slot is released, and the transaction commits nothing. The session returns to the pool with no residual advisory locks. After the holder releases, later operations succeed. Migration advisory-lock acquisition remains unbounded while its session runs, restoring the bounded setting afterwards; a migration failure discards the lease rather than returning a session with stale settings.
- Generation factory: returned errors, panic unwind, and cancelled build futures all restore the previous wire preferences unless ownership has transferred to `PreparedGeneration`; `PreparedGeneration` rollback on abort/drop stays unchanged.
- Guard drops off the runtime thread schedule the background release through the captured handle; if the captured runtime is gone the existing fallback remains bounded by lease/TTL expiry, and no new release path changes fencing.
- Reconciliation classification reads one consistent snapshot on both backends; existing crash-reconciliation money and no-op semantics are unchanged.

## 9. Compatibility and migration

No schema, migration, checksum, configuration leaf, protocol, route, or public API change lands. SQLite head v90 and PostgreSQL head v91 remain. The new coordination operation is additive to the operation catalog; `BackendBusy` mapping gains one wrapped-finalization arm on existing endpoint paths and stays within the documented publication/finalization boundary; PostgreSQL session connections carry a bounded `lock_timeout` (migrations temporarily unbounded), which changes wait failure from indefinite blocking to a typed busy error after five seconds; `sql::Error::Busy` classification for `55P03`/`57014` maps to the existing `DatabaseError::BackendBusy` class. `DatabaseError::is_unique_conflict` and pool zero-capacity rejection are additive. Rollback removes the additive operation, retry loop, session setting, classifier codes, mapper arms, guard, runtime capture, snapshot switch, validation, tests, and planning records with no persistent-data consequence.

## 10. Required tests

- Rust focused: coordination operation catalog/contract tests for `CertifyFairness`; pure helper tests for fairness certification, `is_unique_conflict`, and SQLSTATE classification; endpoint mapping tests for wrapped finalization busy on finite and stream paths (existing overload test target); generation factory guard drop/panic/ownership-transfer tests; SQLite reconciliation stats regression and existing reconciliation fixture target; pool zero-capacity unit test in the PostgreSQL adapter module tests.
- Rust live PostgreSQL (URL-gated through environment variables only): sub-checks in `postgres_coordination_child_checks` for fairness certification non-consumption/legacy-bucket behavior, guard drop off the runtime thread, and bounded advisory-lock wait with slot return/residual-lock check/recovery; a concurrent duplicate-publication test in the existing `postgres_concurrency` case set that parks the winner at `RequestInsert` and releases it only after the loser is observably waiting on `policy_state` after its absent-row probe (with the gating inventory entry for the new ignored test); keep existing waiting-query, cancellation, migration, and concurrency tests passing.
- Guard/planning: `test_plan_status_consistency.py`, `test_milestone_identifiers.py`, `test_closure_record_citations.py`, `test_postgres_test_gating.py`, `test_postgres_sql_portability.py`, and the full tooling suite.
- All Rust tests run serial with `--test-threads=1`; tests synchronize on observable fixture boundaries or bounded polling, not fixed sleeps or yield-count loops.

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

Focused commands during implementation: `cargo test --manifest-path rust/Cargo.toml --lib <test_name_filter> -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test coordinator_c010 -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r004 -- --test-threads=1`; `cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --test-threads=1`; `uv run pytest tests/tooling/test_plan_status_consistency.py tests/tooling/test_milestone_identifiers.py tests/tooling/test_closure_record_citations.py tests/tooling/test_postgres_test_gating.py tests/tooling/test_postgres_sql_portability.py -q --tb=short`. PostgreSQL live tests use disposable environment variables only; no DSN in argv or output. Where a disposable local PostgreSQL instance is used for focused verification, record the outcome in the closure record as environment-dependent evidence.

## 12. Documentation updates

- Update `docs/deployment.md` and `architecture/deep-dive-database.md` to state the bounded five-second PostgreSQL lock wait, the migration advisory-lock exception, the busy classification of lock timeout/cancellation, and the cancellation/pool-slot bound, consistent with the existing coordination and overload wording without claiming a capacity SLA.
- Record the corrective milestone in `plans/subsystems/public-production-roadmap.md` and `plans/registry.md`; create `plans/closure/public-production/028-status.md` after implementation and register it in `tests/tooling/test_closure_record_citations.py`.
- Keep other architecture deep dives unchanged unless implementation evidence requires a precise correction; do not duplicate deep-dive detail into `AGENTS.md`.

## 13. Acceptance criteria

- All nine findings F12–F20 are fixed and mapped to passing focused regressions; each fix is reachable on the real production or guard path rather than only through a constructed helper.
- Shared fairness certification is non-consuming, snapshot-read, lease-fenced, and agrees with the local conservative global-refusal conditions; browser/unattributed traffic never touches the legacy bucket at certification.
- Concurrent duplicate publication returns one `Published` and one idempotent outcome with matching identity and one row per artifact, with no HTTP 500.
- PostgreSQL advisory-lock waits are bounded at five seconds for runtime sessions, migrations keep an unbounded migration-lock wait and restore the bounded setting, `55P03`/`57014` classify as busy, and a stalled holder fails closed, returns its pool slot, leaves no residual locks, and recovers after release.
- Both endpoint mappers route wrapped finalization database busy errors to the overload response.
- A panicked or cancelled generation candidate leaves no unpublished wire preferences live; guard drops off the runtime thread release shared state.
- Reconciliation classification executes one snapshot read; a zero-capacity pool is rejected as configuration at the database layer.
- All focused and full verification gates pass; no schema/config/runtime/transport/provider/capacity-claim/historical-closure/qualification-SBC change lands; M028 closes with registered evidence and commit/push.

## 14. Stop conditions

Stop and report rather than improvise when: a fix requires a new schema migration, configuration leaf, public protocol change, or ADR decision; the new coordination operation cannot fit the existing operation-kind/concurrency contract without weakening trace validation; the bounded `lock_timeout` breaks existing wait-observability or migration tests in a way that requires changing lock semantics or keys; the publication retry needs a retry of non-conflict errors or changes fault-injection semantics; the fairness decision cannot mirror the local conservative semantics without changing admission outcomes; a guard change needs a new release path beyond the captured-runtime pattern; or any change would alter runtime/transport ceilings or historical evidence/closure records.

## 15. Closure evidence required

The M028 closure record must enumerate F12–F20 with exact code/test evidence, state the non-consuming certification semantics and legacy-bucket regression, the concurrent duplicate-publication result, the bounded lock-wait and busy-classification evidence including migration behavior and focused live-PostgreSQL outcomes, the wrapped endpoint mapping test, the RAII guard tests, the off-runtime guard release evidence, the snapshot-read statistics regression, and the zero-capacity configuration test. It must list every verification command and outcome, confirm no schema/migration/configuration/runtime/ceiling/provider/capacity-claim/historical-evidence/SBC change landed, and record the registry/roadmap/citation updates.

## 16. Handoff notes

Use the existing `tools.read`/`tools.edit` ownership and serial test discipline. Keep the publication retry loop bounded and owned; do not introduce shared mutable state between attempts. Do not use `pg_try_advisory_lock` polling because existing tests observe non-granted advisory lock waits in `pg_locks`/`pg_stat_activity`. Do not introduce fixed sleeps or yield-count loops; synchronize on observable fixture boundaries or bounded polling. Live PostgreSQL tests remain URL-gated through environment variables only and never put a DSN in argv, output, reports, or docs. Preserve the user's uncommitted work if any appears, keep historical closure records byte-identical, and commit/push only after every gate passes.
