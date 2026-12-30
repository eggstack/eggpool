# Public Production Milestone 32 — Shared admission coordination lock scope

Status: implemented

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-32--shared-admission-coordination-lock-scope`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity or latency guarantee is created without representative evidence.
- `plans/001-terminology-and-domain-model.md` — keep admission fairness, raw-body budget, principal, and shared coordination vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — typed repository operations, one schema authority, and portable shared SQL.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — fenced shared coordination over PostgreSQL; strict money/auth state never uses lease caching.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime, transport-ceiling, or capacity-claim change.

Primary class: infrastructure

## 1. Objective

In multi-instance PostgreSQL coordination only, replace the single global advisory locks that serialize shared admission fairness and raw-body budget operations with a bounded key/row-scoped lock discipline. Independent admission principals and independent raw-body reservations must not serialize behind one global lock, while the exact per-principal and global token buckets, retry-after decisions, tracked-principal state-capacity refusal, raw-body per-principal ceilings, grow/release/TTL semantics, live node-lease fencing, fail-closed errors, and idempotence remain unchanged. No schema, migration, configuration leaf, cap vocabulary, queue, refusal, runtime flavour, transport ceiling, or admission default changes.

## 2. Why this milestone is ready

The shared coordination owner, PostgreSQL persistence backend, node-lease fencing, advisory-lock ordering, and shared capacity permits are already implemented and closed through `public-production` M006, M007, M018, M020, M023, M025, and M028. The PostgreSQL-only v88 coordination schema already contains the fairness, raw-body, and lease tables and expiry indexes; no migration is expected. `consume_token_rate` already demonstrates the key-scoped advisory-lock pattern to follow.

This milestone has no hard dependency beyond those closed milestones and the accepted ADRs. Its interface dependency on M036 is limited to one shared internal keyed-lock/namespace-gate helper; both milestones use separate hash namespaces and can proceed in either order once that helper contract is fixed. Existing loopback and disposable-PostgreSQL tests provide the synchronization boundaries needed to prove independent-key progress, exact limits, lease loss, and residual-lock cleanup without fixed sleeps.

## 3. Current implementation evidence

- `rust/src/db/domains/coordination.rs` defines `FAIRNESS_LOCK_KEY = "eggpool:fairness"` and `RAW_BODY_LOCK_KEY = "eggpool:raw-body"`. `admit_fairness` pre-locks `FAIRNESS_LOCK_KEY` exclusively before the serializable transaction and `admit_fairness_tx` takes the same advisory lock again inside it. Every fairness admission and principal-state-capacity check therefore shares one exclusive advisory lock, including operations for unrelated principals and unrelated principal buckets.
- `coordination.rs` implements `reserve_raw_body` and `grow_raw_body` under the exclusive `RAW_BODY_LOCK_KEY`; both verify the live node lease, enforce the per-principal byte ceiling using `coordination_raw_body_reservations`, and apply database-time TTLs. `release_raw_body` deletes by reservation and node id. The global lock serializes reservations for unrelated principals even though their rows and ceilings are independent; the per-tenant tracked-principal key count is guarded only while the same lock is held.
- `coordination.rs::consume_token_rate` already hashes the principal key and locks `eggpool:token-rate:{key}`, proving a narrow key-scoped advisory-lock pattern inside a caller-composed transaction. `coordination.rs::certify_fairness_global_refusal` is a non-consuming snapshot read and must remain one.
- `rust/assets/db/postgres/088_coordination_tables.sql` owns `coordination_buckets`, `coordination_raw_body_reservations`, and `coordination_leases`, including `idx_coordination_raw_body_principal` and index support for expiry-filtered bucket reads. No baseline table or index addition is required for this lock-scope change.
- `rust/src/coordination/mod.rs`, `rust/src/db/domains/coordination.rs`, `rust/tests/postgres_concurrency.rs`, and `rust/tests/multi_instance.rs` already cover shared fairness, raw-body limits, node-lease fencing, lock ordering, and disposable-PostgreSQL concurrency. Historical `public-production` M009 evidence records residual shared-coordination degradation at high contention, but no current-HEAD contention measurement exists; M038 owns fresh evidence.
- The exact deployment-wide global fairness token bucket is itself a shared serialization point when a global limit is configured. This milestone narrows lock scope and removes unrelated lock coupling; it does not claim that an exact global limit can avoid serializing its own token consumption.

## 4. Invariants that must not regress

- Single mode and SQLite keep their process-local fairness and raw-body implementations and execute no shared coordination SQL. PostgreSQL remains explicit and never falls back.
- Shared fairness preserves exact global and per-principal token-bucket capacities, refill math, decision scope strings, retry-after calculation, and the `principal_state_capacity` refusal with its earliest-expiry retry-after. A refused admission consumes no token in either bucket; an allowed admission consumes both atomically.
- Shared raw-body accounting preserves per-principal byte ceilings, grow offsets, refusal variants, reservation TTLs, node/epoch matching, release-by-reservation-and-node behavior, and bounded expiry pruning.
- Every shared fairness and raw-body operation verifies the live node lease and fails closed on lease loss, database loss, cancellation, or lock timeout. No local fallback, new queue, new refusal, or cached admission decision is introduced.
- Session advisory locks remain sorted and deduplicated before `BEGIN`, with in-transaction reentrant defense and reverse unlock on every exit. Any lock-key derivation hashes principal identifiers and does not reveal raw account or client addresses in PostgreSQL lock state.
- The closed `routing-policy-capacity` M003 cap vocabulary, `providers/client_pool.rs`, `routing.inflight_penalty`, public admission defaults, raw-body defaults, runtime flavour, and transport ceilings are untouched.
- No schema, migration, checksum, configuration leaf, wire protocol, route, status code, header, or disclosure changes.

## 5. Scope

### In scope

- Replace the single fairness lock with sorted, deduplicated key-scoped locks for the global bucket and the requesting principal bucket, retaining one serializable coordination operation for the admission decision.
- Replace the single raw-body lock with key/row-scoped locks per principal plus a narrow capacity gate only where creating a new tracked principal requires an exact global tracked-key count check; preserve bounded eviction/cleanup and release behavior.
- Add one internal shared helper for hashed keyed advisory locks and optional narrow namespace gates, usable by this plan and the M036 authentication throttle work without exposing it in a public protocol.
- Add focused PostgreSQL and loopback tests for independent-key progress, exact limits, concurrent state-capacity insertion, lease loss, cancellation, and residual-lock cleanup.
- Update architecture and operator documentation for the scoped lock discipline.

### Explicitly out of scope

- No schema change, new table, index addition, trigger, migration, or checksum change.
- No new configuration leaf, cap kind, queue, admission refusal, retry policy, or public limit default.
- No change to `consume_token_rate` semantics, shared capacity permits, health/quota visibility, raw-body total process budget, or API status fields.
- No change to PostgreSQL isolation level, transaction commit order, database-time source, node-lease TTL/renewal, or leader semantics.
- No capacity claim or representative-hardware measurement; M038 owns that evidence.
- No authentication throttle migration; M036 owns login, registration, and personal-token throttle keys.

## 6. Required production changes

- **Shared keyed-lock helper:** in `rust/src/db/domains/coordination.rs` (or a private child module owned by it), define the canonical derivation for scoped advisory lock keys from an explicit namespace and hashed subject key, plus a sorted/deduplicated lock-set builder and a narrow namespace-gate primitive for guarded new-key state counts. Reuse the existing `crate::coordination::hash_key` approach used by `consume_token_rate`. Do not expose principal keys in lock names. Keep the existing session lock ordering API and reverse unlock behavior.
- **Fairness path:** `admit_fairness` and `admit_fairness_tx` must acquire only the keys the operation needs: the shared node key, the global fairness key when a global limit is configured, and the hashed principal fairness key when a principal limit and principal key are present. `admit_fairness_tx` may repeat in-transaction acquisition only reentrantly. If the principal bucket does not yet exist and tracked-principal capacity must be checked atomically, acquire the narrow fairness-namespace gate, recheck the live bucket count and expiry using database time, then insert or return the existing `principal_state_capacity` decision; never hold the gate for existing-principal consumption. Preserve the exact principal-then-global refusal order, both refill calculations, remaining-token reporting, and scope strings. Do not add a lock for global state when no global limit is configured.
- **Raw-body path:** `reserve_raw_body` and `grow_raw_body` acquire the shared node key and a hashed per-principal raw-body key, not `RAW_BODY_LOCK_KEY`. For a new active principal, guard the tracked-principal count check and insert with a narrow raw-body namespace gate and recheck under that gate. `grow_raw_body` locks the reservation's principal key after reading the reservation's principal, rechecks the active node lease, expiry, and other reservations, and preserves `LeaseLost`, `Principal`, `Applied`, and overflow behavior. `release_raw_body` stays an idempotent delete by reservation id and node id; cleanup remains bounded by the existing prune path. Verify the row/principal relationship so a reservation cannot grow under another principal's key.
- **Lifecycle and error mapping:** retain the existing serializable/bounded transaction entry points, lease verification, and fail-closed error mapping. Cancellation or timeout during lock acquisition must release any acquired session locks and leave no partial bucket reservation or raw-body row. Existing lock-wait busy classification remains unchanged.
- **Tests and guards:** add deterministic PostgreSQL concurrency cases using observable database locks or fixture barriers (for example, hold one hashed principal or raw-body key on an auxiliary connection and prove an unrelated key completes while the same key waits under a bounded timeout). Add exact-limit checks for global-only, principal-only, both, tracked-principal capacity, raw-body ceiling/grow/release/TTL, lease loss, cancellation, and no residual advisory locks. Add a guard/test that pinpoints the removed global lock constants and confirms no shared path returns to a single fairness/raw-body lock.
- **Documentation:** update `architecture/deep-dive-database.md`, `architecture/deep-dive-deployment.md`, and `docs/deployment.md` to state the scoped lock discipline, the residual exact-global-bucket serialization point, and the unchanged failure/fencing boundaries.

## 7. Ordered work packages

### Work package A — Canonical keyed-lock and namespace-gate helper

Intent: one reviewed coordination primitive owns hashed key derivation, sorted/deduplicated session locks, and narrow namespace gates so M032 and M036 cannot diverge.

Required changes: implement private helpers in the coordination domain; retain existing lock-order/unlock mechanics; document that hash inputs include the namespace so fairness, raw-body, and throttle keys cannot collide.

Acceptance evidence: unit tests prove deterministic hashing, namespace separation, sorted/deduplicated key lists, conflicting lock-order rejection or canonicalization, and unchanged lock names for `consume_token_rate`.

### Work package B — Scoped shared fairness admission

Intent: unrelated principals do not serialize behind one fairness advisory lock while exact token accounting and state-capacity refusal remain intact.

Required changes: rewrite `admit_fairness`/`admit_fairness_tx` acquisition and state-capacity check as described above; preserve global/principal token math, retry-after, scopes, non-consuming refusal certification, and node-lease verification.

Acceptance evidence: deterministic PostgreSQL tests show two different principal keys can proceed independently where the configured limits allow, the same principal still serializes exactly, the global bucket remains exact and serialized when configured, tracked-principal capacity cannot be exceeded under concurrent new-principal races, and lease loss or cancellation leaves no consumed token or residual lock. Existing fairness and multi-instance tests stay green.

### Work package C — Scoped raw-body reservations

Intent: raw-body reserve and grow operations for different principals do not block each other, while per-principal ceilings and tracked-key capacity stay exact.

Required changes: use per-principal hashed keys plus the narrow capacity gate for new keys; preserve lease/epoch checks, TTL extension, overflow checks, refusals, bounded cleanup, and release idempotence.

Acceptance evidence: concurrent reservations for independent principals overlap without holding a shared lock beyond their own key/gate; same-principal concurrent reserve/grow never exceed the ceiling; concurrent first-time principals never exceed `max_tracked`; expired rows are ignored and pruned; lease loss, wrong node/epoch, cancellation, and database loss fail closed with no partial rows or stuck locks.

### Work package D — Guards, regression, and docs

Intent: prevent reintroduction of global admission locks and make the new lock semantics reviewable.

Required changes: add focused guard assertions, extend PostgreSQL/loopback coverage, and update the three documentation files. Record honest residual contention notes without presenting a capacity claim.

Acceptance evidence: focused and full default/no-default Rust gates, tooling checks, and documentation validation pass; no schema/config/runtime/default diff exists.

## 8. Failure, cancellation, restart, contention semantics

- A transaction that fails or is cancelled during or after lock acquisition releases all session advisory locks and rolls back all bucket or raw-body writes; no token is consumed and no reservation row survives a failed reserve/grow.
- Contention on one principal key, raw-body key, or the narrow namespace gate delays only operations that need that key or gate. The exact global bucket, when configured, remains a shared serialization point by contract; its wait is bounded by existing database lock/wait behavior and fails closed as today.
- Lease loss before or during the operation returns the existing fail-closed error and writes nothing. A node restart or crash never leaves held session locks because locks are session/transaction scoped; stale raw-body rows remain governed by database-time TTL and bounded pruning.
- Concurrent first-time principal or raw-body-key creation serializes on the narrow namespace gate, rechecks live count under database time, and cannot exceed capacity. Existing-key operations do not take that gate.
- Lock ordering is canonical and sorted; no path may acquire a second lock after a conflicting order or perform network I/O while holding a transaction. Tests synchronize on database locks, fixture barriers, and bounded timeouts rather than fixed sleeps.

## 9. Compatibility and migration

No schema or stored-data migration. The PostgreSQL v88 coordination tables and indexes already hold all state. Single mode, SQLite deployments, configuration parsing, public limits, and wire/HTTP surfaces are byte-compatible and unchanged. Rollback is a code revert; rows created under the old and new lock scopes use the same schema and accounting formulas.

Shared SQL must remain portable to both backends and pass the existing SQL portability guard; the new lock helper is PostgreSQL-coordination-only and must not introduce a second SQL dialect path in domain code.

## 10. Required tests

- Unit tests in `rust/src/db/domains/coordination.rs` for hash/key derivation, namespace separation, sorted/deduplicated locks, and token-rate lock name compatibility.
- PostgreSQL concurrency tests in `rust/tests/postgres_concurrency.rs` (ignored unless `EGGPOOL_TEST_POSTGRES_URL` supplies a disposable PostgreSQL database) for independent-key progress, same-key serialization, exact fairness buckets/refusals/retry-after, tracked-principal capacity races, raw-body ceilings/grow/release/TTL/capacity, lease loss, cancellation, lock timeout fail-closed behavior, and empty `pg_locks` after completion.
- Existing `rust/tests/multi_instance.rs` scenarios remain green, including shared-limit enforcement and lease fencing.
- `rust/tests/billing_payments.rs`, `rust/tests/on_prem_identity.rs`, and other guards that touch coordination/contract code stay green; no test uses fixed millisecond sleeps to infer lock or transaction state.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

The PostgreSQL targets require `EGGPOOL_TEST_POSTGRES_URL` to be supplied by the test environment and must never embed a credential in a command, file, or output. Use the CI skip form for the worker helper where applicable. Run Rust tests serially with `--test-threads=1`.

## 12. Documentation updates

- `architecture/deep-dive-database.md` — shared coordination lock scope, hashed key namespaces, namespace gates, lock ordering, and failure semantics.
- `architecture/deep-dive-deployment.md` — multi-instance coordination behavior and residual global-bucket contention note.
- `docs/deployment.md` — operator-facing explanation of shared admission/raw-body coordination, fail-closed lease behavior, and unchanged limits.
- Any guard inventory or ignored-test count records required by existing tooling; do not modify accepted ADRs, historical closures, or M009 evidence.

## 13. Acceptance criteria

- A multi-instance PostgreSQL admission for one principal does not hold the old global fairness lock, and raw-body reserve/grow/release for one principal does not hold the old global raw-body lock; independent keys make observable progress under deterministic barriers.
- Exact per-principal and global token buckets, refill calculations, decision scopes, retry-after values, and `principal_state_capacity` refusal remain unchanged under concurrent callers; no refused admission consumes tokens.
- Exact raw-body per-principal ceilings, grow offsets, TTLs, release matching, tracked-key capacity, and bounded cleanup remain unchanged under concurrent callers.
- Lease loss, database failure, cancellation, and lock timeout fail closed with no partial accounting, no local fallback, and no residual advisory locks.
- No schema, migration, checksum, configuration leaf, cap/queue/refusal, runtime/ceiling, provider, protocol, or capacity-claim change lands.
- Focused and full verification commands pass on the baseline plus changes, with PostgreSQL results truthfully labelled disposable/local unless representative-hardware evidence exists.

## 14. Stop conditions

Stop and report rather than improvise if: exact token accounting or state-capacity refusal cannot be preserved without a schema/table change; a needed lock cannot be sorted without deadlock or requires changing transaction isolation; exact global-limit semantics would be weakened; a new cap, queue, refusal, admission default, or config leaf appears necessary; the shared helper would need a public protocol or expose raw principal identifiers; PostgreSQL lock behavior cannot be verified against a real disposable PostgreSQL service; or the change expands into M033–M038 ownership.

## 15. Closure evidence required

The later closure record must include implementation commits; path-level evidence for each work package; exact focused PostgreSQL and multi-instance commands/results with disposable service classification; proof of independent-key progress, exact limits, lease/cancellation fail-closed behavior, and empty residual locks; confirmation of no schema/config/runtime/ceiling/cap/default changes; full default/no-default Rust, Clippy, tooling, release-doc, and `git diff --check` results; and any residual contention or environment limitations stated without a capacity guarantee. No closure record is created by this plan.

## 16. Handoff notes

- Do not reintroduce `FAIRNESS_LOCK_KEY` or `RAW_BODY_LOCK_KEY` as a catch-all lock, and do not merge the per-principal lock into the node lease lock.
- Use hashed key material and explicit namespaces; principal ids, raw client addresses, and credentials must not appear in lock keys or logs.
- The global bucket is a deliberate serialization point; optimize only unrelated-state coupling, never exact global accounting.
- M036 will reuse the keyed-lock/namespace-gate helper for authentication throttles. Keep the helper private, deterministic, and free of throttle-specific policy.
- Existing coordination tests and shared-SQL portability guards are regression gates. Run Rust tests serially; supply `EGGPOOL_TEST_POSTGRES_URL` only from the environment.
