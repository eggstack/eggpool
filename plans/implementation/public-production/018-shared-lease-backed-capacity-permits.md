# Public Production Milestone 18 — Shared lease-backed capacity permits

Status: implemented

Repository baseline: `31b7111e6ad7cbbfb38ee4316b5f246f20177dca` (branch
`feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Supersedes: `plans/implementation/public-production/017-capacity-permit-production-wiring-corrective.md`, the blocked plan that predates the closed `routing-policy-capacity` M003 interface. No code or test from that plan is implemented.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-18--shared-lease-backed-capacity-permits`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  deployment-wide safety limits do not multiply across nodes; per-node
  physical limits stay labelled; no stale or local state decides a safety
  limit; capacity evidence remains explicit.
- `plans/000-long-term-specification.md#6-non-goals` — no second routing
  policy, no new coordination service, no runtime/transport ceiling change,
  and no unmeasured capacity claim.
- `plans/001-terminology-and-domain-model.md` — provider, provider-model,
  and account identity remain the keys the routing policy owns.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  — lease-backed capacity permits before upstream submission, node lease
  fencing, bounded overlap under partition, deployment-wide safety limits,
  and fail-closed lease loss.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — SQL and driver access stay in `db/` adapters behind typed operations;
  a schema change requires a paired migration and separate plan.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  — concurrency and capacity are measured facts; no unmeasured guarantee.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`
  — no runtime-flavour or transport-ceiling change from measured evidence.

Primary class: capability

## 1. Objective

Implement shared, lease-backed provider, provider-model, and account
concurrency permits over the existing PostgreSQL v88
`coordination_capacity_permits` and `coordination_leases` tables, consume
`routing-policy-capacity` M003's closed cap vocabulary read-only, and wire the
permits into the multi-mode production admission path beside the existing
shared hard-quota reservation. The single-mode and SQLite paths keep the
process-owned `CapacityRegistry` and execute no shared capacity SQL. This
milestone supersedes `public-production` M017 and proves two-node enforcement,
node-loss expiry, stale renew/release non-effect, renewal, bounded cleanup,
database-outage fail-closed, and unchanged single-mode behavior. It adds no
schema, migration, cap kind, key, limit, queue, refusal/body, configuration
leaf, route, runtime/ceiling, financial behavior, or coordination service.

## 2. Why this milestone is ready

- Hard dependency `routing-policy-capacity` M003 is implemented and closed
  through `plans/closure/routing-policy-capacity/003-status.md` at
  implementation `019af6377a86a9c3e35019e226db52510bb5c3b9`. The closed
  contract owns cap kinds `provider`, `provider_model`, and `account`, canonical
  key construction, integer limits, bounded queue depth, wait budget, and
  overflow/reselect. It explicitly keeps cross-process coordination and shared
  permits out of scope; M018 owns only the shared permit mechanism and does not
  redefine or edit the cap contract.
- The PostgreSQL coordination schema v88 already has
  `coordination_capacity_permits` with `cap_kind`, `cap_key`, `node_id`,
  `node_epoch`, `slots`, `created_at`, and `expires_at`, plus key and node
  expiry indexes. `coordination_leases` already stores the node lease's
  `fencing_epoch` and expiry. No schema change is expected.
- The shared capacity seam already exists at
  `rust/src/coordination/mod.rs:287-333` and `:736-787`, with typed SQL at
  `rust/src/db/domains/coordination.rs:656-715` and `:829-850`. It is behind
  scoped dead-code allowances with no production caller. The missing pieces
  are multi-key atomic acquisition, lease-joined active usage,
  epoch-fenced renew/release, bounded scalar cleanup, and a production caller.
- Multi mode already constructs `SharedCoordination` and passes it into the
  routing state. The router already awaits the shared hard-quota reservation
  inside selection (`rust/src/routing/router.rs:755-804`), already consumes
  `routing-policy-capacity` M003's process-owned capacity decisions (`:694-737`), and already re-enters
  selection from wait outcomes (`:600-628`). The two-node harness already runs
  two processes over one disposable PostgreSQL schema and covers shared quota,
  node kill, and database outage.
- Local PostgreSQL 17.12 is available through `EGGPOOL_TEST_POSTGRES_URL` for
  selected evidence. No hosted-CI or representative-hardware result is claimed.
- `public-production` M017 is superseded by M018 because the blocked M017
  contract predates the closed `routing-policy-capacity` M003 interface. M018 is the registered
  shared-capacity implementation plan; `public-production` M009 remains blocked
  on its own representative-hardware and PostgreSQL service condition.

## 3. Current implementation evidence

- `rust/src/routing_policy.rs:30-34` defines `CapacityPermitPolicy` with a
  `CapacityKey`, integer `max_concurrent`, `queue_depth`, and `wait_budget_ms`.
  `:189-226` resolves the applicable permits for a provider, provider-model,
  and account in canonical order, intersects every applicable key, and drops
  disabled or zero-limit rows. `rust/src/routing_policy.rs:23-26` re-exports
  `CapacityKey`, `CapacityKeyKind`, `CapacityPolicy`, and `CapacityPolicyRow`;
  `rust/src/db/routing_policy.rs` owns the kind strings `provider`,
  `provider_model`, and `account` and the canonical id form
  (`provider:{id}`, `provider_model:{provider}:{model}`, `account:{name}`).
- `rust/src/routing/capacity.rs:77-176` is `routing-policy-capacity` M003's process-owned
  `CapacityRegistry`. `:88-160` acquires every key all-or-nothing and returns
  `CapacityAcquire::Acquired`, `Queued`, or `Overflow` with the existing
  queue/wait/overflow vocabulary. `rust/src/runtime_lifecycle/process.rs`
  constructs one registry per process; `rust/src/routing/router.rs:694-737`
  consumes it in selection, `:600-628` resolves wait/reselect, and `:755-804`
  performs the existing shared hard-quota reservation.
- `rust/src/coordination/mod.rs:287-333` has the dead-code
  `try_acquire_capacity` and `release_capacity` seam. `:736-787` has
  `CapacityPermit` with only `permit_id`, `coordination`, and a released flag;
  its `Drop` uses `Handle::try_current()` and spawns a release. The permit
  carries no node epoch, cap kind/key, or expiry, and no production path calls
  the seam.
- `rust/src/db/domains/coordination.rs:350-374` prunes expired coordination
  rows without returning a scalar count. `:656-715` acquires one cap key at a
  time, computes used permits without joining the node lease (`:678-682`),
  releases by `permit_id` and `node_id` only (`:699-715`), and renews by
  `permit_id`, `node_id`, and `expires_at > now` only (`:829-850`).
  `:610-630` shows the lease-joined active-usage pattern already used by
  quota reservations. `:261-306` calls `ensure_node_lease_tx`, which bumps the
  epoch when the node lease expired and deletes prior-epoch capacity permits
  and raw-body reservations; `:308` begins `verify_node_lease_tx`.
- `rust/assets/db/postgres/088_coordination_tables.sql:14-23` and `:72-74`
  own the capacity-permit table and indexes; `:34-42` and `:78` own the node
  lease and expiry index. The table has no principal, credential, prompt, body,
  or raw request columns.
- `rust/src/coordination/postgres_tests.rs:145-198` covers exact limits,
  expiry in database time, and direct permit release. It has no multi-key
  atomicity, lease-joined active usage, stale epoch, renewal, bounded cleanup,
  or production-path test. `rust/tests/multi_instance.rs` covers shared hard
  quota at `:1664`, database outage at `:2270`, and node kill at `:2538`; no
  test exercises shared capacity permits.
- `docs/deployment.md:477-481` says the shared capacity-permit implementation
  is a latent port with no production caller and shipped caps are
  process-owned. `docs/deployment.md:498-529` describes the `routing-policy-capacity` M003 process-owned
  queue/overflow and metrics. `AGENTS.md:145` records the current
  process-owned cap convention. All become inaccurate once M018 is implemented
  in multi mode and must be updated in the same change set.

## 4. Invariants that must not regress

- `routing-policy-capacity` M003 owns the cap kinds, canonical key order,
  integer limits, queue depth, wait budget, and overflow/reselect. M018
  consumes exactly `provider`, `provider_model`, and `account`; it adds no cap
  kind (including no member-profile cap, because `routing-policy-capacity` M003 did not define one), no
  key construction, no default, no configuration leaf, no queue, no denial
  body, and no routing score. `routing-policy-capacity` M003's process-owned registry and tests remain.
- Selection stays deterministic and load-based. Shared capacity is a safety
  gate at the admitted submission boundary; it is not a new scoring cost, does
  not reselect after upstream submission, and does not bypass health,
  quarantine, quota, or existing exclusions.
- Single mode and SQLite use the existing in-memory `CapacityRegistry` and
  perform no shared capacity SQL. Multi mode requires the operator-public
  profile, PostgreSQL backend, and compiled `postgres` feature; a missing or
  unreadable coordination store or a lost node lease fails closed with the
  existing typed coordination error and never falls back to local capacity
  state.
- A shared permit is acquired only after selection and the local admission
  governed by `routing-policy-capacity` M003,
  and before upstream submission, in one short database transaction. No
  database transaction or row lock is held across provider, stream, or file
  I/O. A request waiting in `routing-policy-capacity` M003's queue holds no shared permit; a shared-cap
  refusal releases the local permit from `routing-policy-capacity` M003 before reselect and leaves no local
  capacity consumed.
- Every shared permit carries a permit id, cap kind/key, node id, node lease
  epoch/fence, slot count, and database-time expiry. Acquisition checks all
  required keys in canonical order in one transaction, joins active usage to
  the current unexpired node lease, and inserts all permits or none.
- Renewal verifies the same permit id, node id, node epoch, unexpired permit,
  and live node lease; it extends only that permit's expiry and creates no
  permit or node lease. Release verifies permit id, node id, and node epoch
  and deletes at most that permit; a stale node changes zero rows and cannot
  free another node's permit. Active usage excludes permits whose node lease is
  missing, expired, or at another epoch.
- Cleanup is bounded, uses database time, deletes only expired permits or
  permits whose node lease is missing, expired, or mismatched, returns a
  scalar secret-free count, and cannot scan unbounded history on the request
  path. Drop/release is best effort; if it cannot run, expiry and cleanup are
  the backstop, and no permit leaks indefinitely.
- No runtime flavour, transport ceiling, public route, request/response shape,
  financial or settlement behavior, schema, migration, checksum, configuration
  leaf, or coordination service changes. Strict Clippy stays `-D warnings`; all
  Rust tests are serial with `--test-threads=1` and synchronize on observable
  permit, lease, or barrier state, never fixed sleeps.

## 5. Scope

### In scope

- `rust/src/db/domains/coordination.rs`: multi-key atomic acquire,
  lease-joined active usage, epoch-fenced renew/release, bounded cleanup with
  a scalar count, and database-time expiry; SQL stays in the adapter.
- `rust/src/coordination/mod.rs`: remove the scoped dead-code allowances from
  the shared capacity seam; extend `CapacityPermit` with the node epoch, cap
  identity, expiry, and a typed shared-permit set/guard; use a captured runtime
  or bounded release path in drop; add renewal and lease-loss handling.
- Production routing, admission, and claim integration in the existing
  multi-mode path: consume `routing-policy-capacity` M003's `capacity_permits`, preserve its queue and
  overflow/reselect, acquire/release/renew shared permits around the upstream
  attempt, attach the guard to the claim/request, and keep single-mode/local
  behavior unchanged.
- Direct PostgreSQL tests, two-node production-path tests, single-mode
  regression, documentation, `AGENTS.md`, roadmap, registry, and the future
  closure record.

### Explicitly out of scope

- Defining or changing cap kinds, limits, queue depth, wait budget, overflow,
  refusal bodies, or routing selection (`routing-policy-capacity` M003).
- A member-profile concurrency cap or any second cap kind not in `routing-policy-capacity` M003's closed
  vocabulary.
- A shared or fleet-wide FIFO queue, a new wait path, or a new refusal/body.
  `routing-policy-capacity` M003's queue remains process-owned; a shared-cap full result follows its
  existing overflow/reselect outcome.
- Any schema, migration, index, trigger, column, manifest, checksum, or
  configuration-leaf change. If one becomes necessary, stop and register a
  separate paired-migration plan under ADR-0042.
- `public-production` M007 closure rewrite, M009 public-scale qualification,
  representative Linux hardware, runtime or transport ceilings, operator
  PostgreSQL HA/backup/PITR, financial or settlement changes, or cross-node
  stream takeover.
- M013–M016 correctives, security-hardening decisions, or historical closure
  rewrites.

## 6. Required production changes

**Typed shared permit persistence.** In `rust/src/db/domains/coordination.rs`:

- Add a typed operation that acquires one or more cap keys atomically in one
  short transaction: ensure the node lease, take advisory locks in canonical
  key order, delete expired or lease-lost rows for those keys in a bounded way,
  compute active usage by joining the current unexpired node lease, check each
  cap's limit from `routing-policy-capacity` M003 with `slots = 1`, and insert all permits or none. Return the
  permit ids, node epoch, cap kind/key, and database-time expiry. Never insert
  a partial set, and never duplicate `routing-policy-capacity` M003's cap
  definitions.
- Use `CapacityKey::canonical_id()` for `cap_key` and `routing-policy-capacity` M003's `provider`,
  `provider_model`, and `account` strings for `cap_kind`; never use
  `quota_reservation` for a capacity permit. Reject invalid, empty, duplicate,
  zero-slot, zero-limit, or non-finite-TTL input before writing.
- Make renewal verify the same permit id, node id, node epoch, permit expiry >
  now, and a live matching node lease; a zero-row update returns the existing
  lease-lost error. Make release verify permit id, node id, and node epoch; a
  zero-row delete is a no-op, not an error, and a stale node cannot delete
  another node's permit.
- Add bounded cleanup that deletes at most a fixed batch of permits whose
  expiry is due or whose node lease is missing, expired, or mismatched, returns
  a scalar count, and runs from the existing prune interval. Do not scan
  unbounded history on the request path; leave other coordination table
  cleanup unchanged unless a focused test requires the same bounded pattern.
- Keep all SQL and driver calls in `rust/src/db/`; domain and routing modules
  call typed operations. No transaction or row lock spans provider, stream, or
  file I/O.

**Fenced permit lifecycle.** In `rust/src/coordination/mod.rs`:

- Remove the scoped `#[allow(dead_code)]` from the shared capacity seam,
  `CapacityPermit`, and its impl only after the production caller exists.
  Extend `CapacityPermit` with the node epoch, cap kind/key, expiry, and a
  guard/set type for multiple permits. Acquire, renew, and release through the
  new typed operations; never reconstruct a permit from an id alone.
- Capture the runtime or a bounded release queue at construction so drop can
  schedule release without relying on `Handle::try_current()`. If scheduling is
  unavailable, do not panic; expiry and cleanup remain the backstop. Release is
  idempotent and stops renewal.
- Provide a typed shared-permit set/guard the router can attach to the
  claim/request lifetime. Release on success, error, timeout, cancellation, and
  disconnect is best effort; a failed release never restores the permit or
  silently admits another upstream attempt.
- Add a renewal path for an active permit set before expiry. Renewal uses the
  same node epoch and node lease and marks the guard lease-lost on failure; a
  lease-lost guard stops new upstream attempts and lets already-admitted
  streams drain under established behavior. Do not renew a permit after release
  or after the guard is dropped.

**Production admission path.** In the existing routing, claim, and coordinator
path:

- In multi mode, after the candidate is selected and the local admission
  governed by `routing-policy-capacity` M003 grants the local capacity lease (and the existing probe check), acquire the shared
  permit set for the candidate's `capacity_permits` before upstream submission.
  Use the existing `SharedCoordination` handle; single mode never calls this
  path.
- If a local acquire governed by `routing-policy-capacity` M003 returns
  `Queued`, wait through its existing wait path and hold no shared permit. If
  shared acquisition reports a cap full, drop/release the local lease and
  follow that closed contract's existing `capacity_exhausted` or
  `capacity_queue_full` exclusion and reselect; do not
  add a shared queue or a new refusal. If shared acquisition errors, release
  the local lease and return the existing coordination-unavailable/refusal path;
  do not submit upstream and do not fall back to local state.
- Keep shared hard-quota reservation behavior unchanged. A shared permit and a
  hard-quota reservation may both be held for an admitted candidate; if a later
  admission check fails, release the other before the next candidate or return.
  Attach the shared permit guard to the claim/request so it is released on
  every terminal path. A single request cannot acquire the same cap twice or
  release another request's permit.
- A node that loses its lease stops new admissions; already-admitted streams may
  drain while it reconnects, per ADR-0043. A failed renewal stops new upstream
  attempts; do not hold a database transaction or selection lock across the
  renewal or upstream boundary.
- Keep `routing-policy-capacity` M003's local `CapacityRegistry`, its queue/wait/overflow behavior,
  metrics, and status surface unchanged. Shared permit failures use the existing
  exclusion reason codes; add no public error body or metrics shape unless an
  existing projection already requires it. Do not double-count a shared permit
  in `routing-policy-capacity` M003's process metrics or change existing operator surfaces.

**Two-node PostgreSQL evidence.** Extend `rust/tests/multi_instance.rs` and the
direct fixture in `rust/src/coordination/postgres_tests.rs`:

- Configure one `routing-policy-capacity` M003 cap (for example an account or provider cap with
  `max_concurrent = 1`) through the existing operator routing-policy surface or
  existing typed test setup; both nodes must read the same v91 cap policy. Start
  both nodes on one disposable PostgreSQL schema with a loopback provider.
- Contention: two nodes submit through the real routing, admission, and
  submission path; exactly one acquires the shared permit and reaches the
  loopback upstream, while the other follows `routing-policy-capacity` M003's overflow, queue, or refusal
  path and does not submit upstream. Observe permit rows, node lease rows, and
  upstream arrival counts with observable barriers, not fixed sleeps.
- Node loss: kill the holder node (or let its node lease expire) while an
  upstream request is in flight; after bounded database-time lease and permit
  expiry, the other node is admitted and submits once. Verify the dead node's
  permit no longer counts. Direct PostgreSQL tests verify a stale epoch's late
  renew or release changes zero rows and cannot delete or extend the new
  epoch's permit.
- Renewal: hold a request across the permit TTL or renewal interval; observe
  the permit's `expires_at` advance while the node lease remains valid, and
  verify a failed node-lease renewal prevents any new upstream attempt. Do not
  use fixed sleeps; wait on the observed permit or lease row with a bounded
  timeout.
- Cancellation, error, and disconnect: cancel or fail an admitted request and
  verify no permit remains held; a queued request holds no shared permit.
  Database outage: stop PostgreSQL in multi mode and verify the request fails
  closed with no local permit fallback and no upstream submission; recover and
  verify admission resumes.
- Single mode: run the existing SQLite and no-PostgreSQL capacity tests plus a
  focused regression showing no shared permit SQL; `routing-policy-capacity` M003's process-owned
  behavior is unchanged.

## 7. Ordered work packages

### Work package A — Typed atomic shared permit operations

Intent: one transaction enforces the whole `routing-policy-capacity` M003 cap set with leasing, fencing,
and bounded cleanup.

Required changes: DB typed multi-key acquire with canonical advisory lock order,
lease-joined active usage, epoch-fenced renew/release, live node-lease check,
and bounded scalar cleanup; add direct PostgreSQL tests.

Acceptance evidence: exact limit, all-or-nothing multi-key acquisition, lease
join, node or permit expiry, stale epoch, renewal, database-time expiry, and
bounded cleanup all pass without partial inserts.

### Work package B — Coordination permit lifecycle

Intent: remove the dead seam and make each permit carry its fence and lifetime.

Required changes: extend `CapacityPermit`, capture the runtime or release
queue, add the permit set/guard, add renewal and lease-loss handling, and
remove the scoped dead-code allowances once the production caller exists.

Acceptance evidence: focused coordination and routing tests pass; strict Clippy
catches a reintroduced dead seam; drop/release does not panic or leak; single
mode is unchanged.

### Work package C — Production multi-mode wiring

Intent: admission acquires, renews, and releases shared permits around upstream
attempts while preserving `routing-policy-capacity` M003 queue and overflow behavior.

Required changes: integrate after selection and local capacity and before
submission; map a full shared cap to `routing-policy-capacity` M003 overflow/reselect; release the local
lease on shared refusal; attach the guard to the claim; handle renewal, lease
loss, and database outage; preserve quota ordering and release.

Acceptance evidence: production-path tests see one shared permit per admitted
request, none for queued or refused requests, release on every terminal path,
no database lock across I/O, no local fallback in multi mode, and no shared SQL
in single mode.

### Work package D — Two-node PostgreSQL evidence

Intent: prove fleet-wide safety and crash recovery through the production path.

Required changes: extend the multi-instance harness with contention,
kill/expiry, stale operations, renewal, database outage, and single-mode
regression; synchronize on observable permit, lease, and upstream barriers.

Acceptance evidence: selected local PostgreSQL 17.12 runs pass; exactly one
loopback submission at the limit; node kill recovery; stale renew/release zero
rows; no fixed sleeps; no hosted-CI claim.

### Work package E — Documentation, roadmap, registry, and closure

Intent: make docs and planning state match live shared permit enforcement while
keeping historical records immutable.

Required changes: update `docs/deployment.md`, affected architecture deep dives,
`AGENTS.md`, and the `[Unreleased]` changelog; record M018 readiness and M017
supersession in the roadmap and registry; write the future
`plans/closure/public-production/018-status.md`.

Acceptance evidence: docs describe multi-mode shared permits, single-mode
process-owned caps, bounded overlap, fail-closed behavior, and no schema or
ceiling change; the closure cites the baseline and evidence; M007's closure,
`routing-policy-capacity` M003's closure, and M013–M016 closure notes remain unchanged.

## 8. Failure, cancellation, restart, contention semantics

- If the shared permit store is unavailable, multi mode fails closed with the
  existing typed coordination error and submits no upstream request. It never
  falls back to local or stale capacity state. Single mode keeps its in-memory
  behavior and performs no shared SQL.
- A restart reacquires a node lease. When the prior lease expired,
  `ensure_node_lease_tx` advances the fencing epoch and deletes prior-epoch
  permits; renewal and release from the old epoch affect zero rows. A new
  epoch cannot inherit an old epoch's count.
- Acquire is all-or-nothing: if any required key reaches its limit, the
  transaction inserts no permit and the coordinator records `routing-policy-capacity` M003's existing
  capacity exclusion and reselects. A partial permit set is never visible.
- A request queued in `routing-policy-capacity` M003's process-owned wait path holds no shared permit.
  A shared-cap full result exits that admission without waiting in a shared
  queue and follows the existing overflow/reselect path. Cancellation or
  disconnect in the queue leaves no permit and no queue entry.
- If an admitted request fails, times out, cancels, or disconnects after
  upstream submission, the permit guard releases on that terminal path; release
  is best effort. If release cannot run, database-time expiry and bounded
  cleanup are the backstop. A late renewal after release returns lease lost and
  changes zero rows.
- A killed node's permits stop counting when its node lease expires, even if a
  permit row has not yet been cleaned up, because active usage joins the node
  lease. Cleanup later removes the stale rows within its batch bound. A stale
  node's late release or renewal changes zero rows and cannot free the new
  holder's permit.
- During a database partition, an admitted stream may drain while the node
  cannot renew. New admissions fail closed until the node renews and
  revalidates its lease; this matches ADR-0043's documented bounded overlap.
  No database transaction or row lock is held across provider, stream, or file
  I/O.
- Contention is serialized by the database transaction and canonical key lock
  order. Tests synchronize on permit rows, node-lease rows, loopback arrival
  gates, and bounded timeouts; no fixed millisecond sleeps or yield-count
  loops establish admission, expiry, renewal, or cleanup.

## 9. Compatibility and migration

No schema change is expected. M018 reuses the PostgreSQL-only v88
`coordination_capacity_permits` and `coordination_leases` tables and their
existing indexes; SQLite head v90 and PostgreSQL head v91 remain unchanged.
If implementation needs a new column, index, trigger, table, or manifest
change, stop and register a separate paired-migration plan under ADR-0042; do
not edit v88 or v91 and do not slip a migration into M018.

No configuration leaf, route, request/response shape, public status, runtime,
transport ceiling, or financial behavior changes. Multi mode uses the existing
operator-public, PostgreSQL, and `postgres`-feature gate; single mode and local
behavior stay process-owned and unchanged. The cap policy store remains the
single store owned by `routing-policy-capacity` M003; no data migration or
second cap store is introduced.

`public-production` M007's closure and `routing-policy-capacity` M003's closure remain historical records
and are not rewritten. The M017 plan is superseded and contributes no
implementation. `public-production` M009 remains blocked on its own
representative-hardware and PostgreSQL service condition.

## 10. Required tests

- Direct PostgreSQL tests in `rust/src/coordination/postgres_tests.rs`:
  extend the existing ignored fixture with exact-limit and all-or-nothing
  multi-key acquisition; active usage joined to the node lease; expired or
  missing lease exclusion; stale-epoch renew and release returning zero
  changes; renewal before TTL and failed renewal; database-time expiry;
  bounded cleanup returning a scalar count and leaving live rows; invalid cap
  kind, duplicate key, zero slot, zero limit, and non-finite TTL refusal; and no
  collision with `quota_reservation`.
- Production-path PostgreSQL tests in `rust/tests/multi_instance.rs`: two-node
  contention with one loopback submission at the limit; overflow or reselect
  without an extra upstream submission; node kill or lease expiry allowing
  exactly one later admission; stale-node late renew/release having no effect;
  renewal observed while a request is held; cancellation, error, and disconnect
  leaving no held permit; database outage failing closed with no local
  fallback; and a single-mode regression proving no shared permit SQL.
- Existing `routing-policy-capacity` M003 and routing tests stay passing: `rust/tests/routing_capacity.rs`,
  `rust/tests/routing_policy.rs`, `rust/tests/routing_policy_enforcement.rs`,
  and the `routing-policy-capacity` M003 fixture in `rust/src/coordination/postgres_tests.rs`. A missing
  or unreadable policy store still fails closed; disabled, zero, and absent
  caps keep their existing semantics.
- Tests use observable permit rows, node-lease rows, loopback arrival gates, and
  bounded timeouts. No fixed sleeps, yield-count loops, external provider, or
  credential enters evidence. All Rust tests run with `--test-threads=1`.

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
uv run python scripts/generate_postgres_schema.py --check
uv run python scripts/validate_release_docs.py
git diff --check
```

With a fresh disposable local PostgreSQL 17.12 database and
`EGGPOOL_TEST_POSTGRES_URL` set, run the selected ignored PostgreSQL targets
using M013's exact helper filters:

```bash
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --lib coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema -- --ignored --exact --test-threads=1 --skip postgres_coordination_child_checks
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
```

Add the new direct capacity assertions to the existing
`postgres_coordination_fixture_uses_a_disposable_schema` fixture or as new
helper calls it invokes, so the selected command covers them. Do not claim a
hosted-CI, representative-hardware, or external-provider result from a local
disposable database.

## 12. Documentation updates

- `docs/deployment.md` — remove the latent-port/no-caller statement at
  `:477-481` and update the "Concurrency caps and overflow" section at
  `:498-529` to describe multi-mode shared lease-backed permits, single-mode
  process-owned caps, canonical multi-key acquisition, node-lease fencing,
  renewal, expiry, bounded cleanup, bounded overlap, and fail-closed behavior.
  Keep the `routing-policy-capacity` M003 queue/overflow description and the no-runtime/ceiling claim.
- `architecture/deep-dive-routing.md`, `architecture/deep-dive-deployment.md`,
  and `architecture/deep-dive-database.md` — describe the production shared
  permit path, the v88 lease join, the typed database boundary, and the
  single/multi distinction wherever they currently imply all caps are
  process-owned or the shared seam is unused.
- `AGENTS.md` — replace the process-owned-only cap convention with the actual
  rule: single-mode caps remain process-owned in `rust/src/routing/capacity.rs`;
  multi-mode cap enforcement uses the lease-backed v88 coordination permits and
  consumes `routing-policy-capacity` M003's closed vocabulary; no new cap kind,
  queue, refusal, schema, or configuration leaf is introduced.
- `CHANGELOG.md` under `[Unreleased]` — one operator-visible entry for
  multi-mode shared concurrency caps. Do not alter released sections or the
  M001 bullet.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` —
  record M018's readiness, M017's supersession, and `routing-policy-capacity` M003's implemented closure
  status. At implementation and closure, update them again with the actual
  evidence. Do not rewrite the M013–M016 closure note, the M007 closure, or
  the `routing-policy-capacity` M003 closure record.
- Future `plans/closure/public-production/018-status.md` — record the `routing-policy-capacity` M003
  closure baseline and consumed cap contract, the production wiring, the shared
  permit SQL and lease join, the two-node and direct PostgreSQL evidence, the
  unchanged single-mode path, the docs and changelog diffs, and the explicit
  statement that no schema, migration, runtime, ceiling, public route/body,
  financial behavior, M007 closure, or M009 claim changed.

## 13. Acceptance criteria

- The shared permit store implements one-transaction, all-or-nothing acquisition
  for `routing-policy-capacity` M003's `provider`, `provider_model`, and `account` caps in canonical key
  order; active usage joins the current node lease; renew and release verify
  the node epoch; cleanup is bounded and returns a scalar count; expiry uses
  database time.
- The dead-code seam has a production caller in multi mode, its scoped
  `#[allow(dead_code)]` allowances are removed, and strict Clippy passes.
- An admitted request acquires, renews, and releases its shared permit set; a
  queued or refused request holds none; a full shared cap releases the local
  local lease from `routing-policy-capacity` M003 and follows the existing
  overflow/reselect; database outage
  fails closed; single mode and SQLite perform no shared capacity SQL; no
  database lock spans provider, stream, or file I/O.
- Two-node PostgreSQL production-path evidence proves exact-limit contention,
  one upstream submission, node kill or lease expiry, stale renew/release
  non-effect, renewal, bounded cleanup, database-outage fail-closed, and
  unchanged single mode with observable barriers and no fixed sleeps.
- No schema, migration, checksum, configuration leaf, route, body/status,
  runtime, transport ceiling, financial behavior, or coordination service
  changes. SQL and driver access stay in `rust/src/db/`; `routing-policy-capacity` M003's cap contract
  remains read-only; M007's closure is unchanged; M009 remains blocked; M017
  is superseded by M018.
- Focused, full serial, strict Clippy, no-default, tooling, schema-generation,
  release-doc, and selected local PostgreSQL tests pass; the future closure
  record states the evidence honestly and claims no hosted CI or representative
  hardware result.

## 14. Stop conditions

Stop and report rather than improvise when:

- `routing-policy-capacity` M003 is not closed, or the shared path would need
  a different cap kind, key construction, limit, queue, wait budget, overflow,
  or refusal contract;
- a member-profile cap or any second cap vocabulary becomes required;
- a shared FIFO queue, new wait path, new denial body, or new routing score is
  required;
- a schema, migration, column, index, trigger, manifest, checksum, or
  configuration leaf becomes necessary;
- a database transaction or row lock would span provider, stream, or file I/O;
- a public route, request/response shape, status, runtime, transport ceiling,
  financial behavior, or coordination service would change;
- the two-node test cannot synchronize on observable permit, lease, or barrier
  state without fixed sleeps, or cannot distinguish a stale node's effect;
- single-mode behavior or an `routing-policy-capacity` M003 or routing test
  would have to change; or
- the work expands into M009, M013–M016, security-hardening, financial or
  settlement scope, or a historical closure rewrite.

## 15. Closure evidence required

The later closure record must contain: the implementation commit or commits;
`routing-policy-capacity` M003's closure path and baseline plus the exact
consumed cap contract; the production path references showing shared permit
acquire, renewal, release, and the removed dead-code allowances; the
lease-joined active-usage query, epoch fence, database-time expiry, and bounded
cleanup count; selected PostgreSQL and two-node contention, kill or expiry,
stale-release/renewal, renewal, database-outage, cancellation, and single-mode
results with fixture synchronization; focused, full serial, strict Clippy,
no-default, tooling, schema-generation, release-doc, and `git diff --check`
results; docs, `AGENTS.md`, changelog, roadmap, and registry diffs; and an
explicit statement that no schema, migration, configuration, route, body,
runtime, ceiling, financial, M007 closure, or M009 claim changed. Any
unresolved high or critical finding prevents a `closed` disposition.

## 16. Handoff notes

- Start from baseline `31b7111e6ad7cbbfb38ee4316b5f246f20177dca`; schema head
  is v90 SQLite and v91 PostgreSQL. `routing-policy-capacity` M003 is closed at
  implementation `019af6377a86a9c3e35019e226db52510bb5c3b9`.
- M017 is superseded; do not implement it or revive its member-profile clause.
  M018 is the sole shared-capacity plan.
- Consume `routing-policy-capacity` M003's closed `provider`, `provider_model`, and `account` vocabulary
  read-only. Do not add a cap kind, default, queue, refusal, routing score, or
  member-profile cap.
- Reuse the v88 coordination tables and node lease. No migration is expected;
  if a schema change becomes necessary, stop and register a separate
  paired-migration plan under ADR-0042.
- Keep database transactions and locks short; never hold one across provider,
  stream, or file I/O. Keep the local `CapacityRegistry` owned by
  `routing-policy-capacity` M003 and its queue,
  overflow, and metrics unchanged; single mode and SQLite perform no shared
  capacity SQL.
- Run the selected PostgreSQL commands with a fresh disposable local database
  and `EGGPOOL_TEST_POSTGRES_URL`; all Rust tests use `--test-threads=1` and
  observable barriers, never fixed sleeps. No hosted-CI or representative
  hardware result is claimed.
- Remove the scoped dead-code allowances only when the production caller exists;
  strict Clippy must fail if the seam becomes unused again. Update
  `docs/deployment.md`, the architecture deep dives, `AGENTS.md`, and
  `[Unreleased]` in the same implementation change set as the live behavior.
