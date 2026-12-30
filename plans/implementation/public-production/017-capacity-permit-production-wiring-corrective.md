# Public Production Milestone 17 — Capacity-permit production wiring corrective

Status: superseded by `plans/implementation/public-production/018-shared-lease-backed-capacity-permits.md`

The body below is the historical blocked contract and is not an execution handoff. `public-production` M018 replaces it with the shared lease-backed capacity permit path under ADR-0043.

Repository baseline: `6c6913b8` (branch
`feat/auto-20261217-281a7a49`), schema head v88 at writing. Rechecked at
baseline `019af6377a86a9c3e35019e226db52510bb5c3b9` against
`plans/closure/routing-policy-capacity/003-status.md`: schema head v90
SQLite and v91 PostgreSQL, and the hard dependency is satisfied. The
milestone remains blocked because the stop condition in section 14 applies
to the closed M003 interface (section 2). This milestone claims no migration
and no schema change unless a separate paired-migration decision is
registered before implementation.

Corrective pass over:

- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md`
- `plans/closure/public-production/007-status.md`
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md`

Upstream dependency:

- `plans/implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md`

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-17--capacity-permit-production-wiring-corrective`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  deployment-wide safety limits do not multiply across nodes; per-node
  physical limits stay labelled; no stale or local state decides a safety
  limit; capacity evidence remains explicit.
- `plans/000-long-term-specification.md#6-non-goals` — no second routing
  policy, no new coordination service, no runtime/transport ceiling change,
  and no unmeasured capacity claim.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  — lease-backed capacity permits before upstream submission, bounded lease
  overlap, deployment-wide safety limits, and fail-closed lease loss.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md`
  — concurrency/capacity is measured and evidence-gated; no unmeasured
  guarantee.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`
  — no runtime-flavour or transport-ceiling change from measured evidence.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — permit SQL/driver access stays in `db/`, typed operations own the
  database boundary, and a schema change requires a paired migration.

Primary class: infrastructure

## 1. Objective

Wire the existing PostgreSQL-backed capacity permits into the production
routing/admission path for the provider, provider-model, and account caps
(and any member-profile cap explicitly defined by
`routing-policy-capacity` M003), remove the dead-code seam, make permit
renewal/release fenced and bounded, and prove contention and node kill on a
two-node PostgreSQL fixture.

M007 introduced coordination permit storage and a two-node harness, but the
production path does not acquire or release a permit. M017 must consume
M003's cap definitions and overflow/admission vocabulary; it must not invent
a second cap kind, key, limit, queue, or refusal policy. M017 does not own
M003, routing selection, runtime/transport ceilings, financial state,
M009 public-scale qualification, or operator PostgreSQL HA/backup.

This plan is blocked until `routing-policy-capacity` M003 is closed.

## 2. Why this milestone is blocked

Hard dependency: `routing-policy-capacity` M003 is satisfied. M003 is
implemented at `019af6377a86a9c3e35019e226db52510bb5c3b9` and closed
through `plans/closure/routing-policy-capacity/003-status.md` (schema head
v90 SQLite and v91 PostgreSQL).

M017 is nevertheless not ready: its own stop condition applies because the
closed M003 interface is not the interface this plan consumes.

- **M003 is process-owned, not shared.** The closed M003 contract is an
  in-memory `CapacityRegistry` on `ProcessRuntime`
  (`rust/src/runtime_lifecycle/process.rs:39`), shared across generation
  handles and acquired synchronously inside the existing selection lock;
  queued waits return to the coordinator loops and resolve outside the lock.
  It fixes cap kinds `provider`, `provider_model`, and `account`, key
  construction, integer limits, bounded queue depth, wait budget, and
  overflow/reselect results (M003 closure section 2). M003 explicitly keeps
  cross-process and multi-node coordination out of scope. Its closure and
  code contain no shared PostgreSQL permit, no node-lease epoch/fence, no
  shared queue state, no database-time permit expiry, and no bounded shared
  cleanup. The v88 `coordination_capacity_permits` and
  `coordination_leases` seam remains behind `#[allow(dead_code)]` with no
  production caller (`rust/src/coordination/mod.rs:293`, `:740`); its
  comments now state that the shared seam is for a separate
  deployment-wide pass.
- **This plan assumes a different contract.** Sections 2-6 require
  consuming a shared PostgreSQL permit with a permit id, node id, lease
  epoch/fence, database-time expiry, fenced renew/release, active usage
  joined to the node lease, bounded expiry cleanup, and two-node
  production-path contention/kill tests. Wiring the closed M003 registry to
  those requirements would need a new shared-capacity mechanism, a new
  queue/refusal/lease behavior, a new multi-key atomic PostgreSQL operation
  with fenced SQL, and a schema change (or a second coordination service)
  beyond the closed M003 interface and beyond this plan's allowed scope.
  That is this plan's stop condition: "the closed M003 interface differs
  from this plan's consumed cap kinds/keys/limits/overflow contract";
  "wiring requires a new cap, queue, refusal, routing selection, or policy
  behavior"; and "a schema change, new coordination service, or database
  lock across provider I/O would be required".
- **The earlier evidence is stale.** The plan's baseline and the
  `docs/deployment.md` no-production-caller statement described the tree at
  `6c6913b8`; M003's closure now records the process-owned capacity layer
  and migration v90/v91, and the shared permit seam is still unused.

Operational verification also needs a disposable PostgreSQL service with
`EGGPOOL_TEST_POSTGRES_URL` (or a scoped `EGGPOOL_TEST_POSTGRES_URL_*`)
for any selected PostgreSQL run. That is a verification prerequisite after
a valid plan exists, not the blocking decision; local disposable PostgreSQL
is sufficient for the required evidence and no hosted-CI or
representative-hardware claim is made.

Required next decision before implementation:

- revise this plan to consume only the closed M003 interface (process-owned,
  single-process caps) and restate the milestone's claimed outcome without
  a deployment-wide or shared-permit guarantee; or
- register a separate ADR-0042 paired-migration design and plan for shared
  lease-backed permits with two-node capacity, which a later plan could
  consume as a new closed interface.

Until one of those decisions is accepted, M017 remains `Status: blocked`
and no code or test from sections 5-11 is implemented. M009 remains blocked
on its own representative-hardware and PostgreSQL service condition and is
not unblocked by this recheck.

### Why earlier verification missed it

- `plans/closure/public-production/007-status.md` and the registry M007 row
  say PostgreSQL-backed coordination ports share capacity permits and that
  the two-node harness covers caps. In code,
  `rust/src/coordination/mod.rs:285-333` marks
  `try_acquire_capacity`, `release_capacity`, and `CapacityPermit` with
  `#[allow(dead_code)]`, and no production routing/admission path calls
  them. The harness exercises the coordination functions directly, so it
  can pass while the production path has no permit acquisition.
- `rust/src/coordination/mod.rs:734-772` lets a permit's `Drop`/release use
  the current runtime and has no explicit epoch/fence check on renew/release;
  the two-node tests at `rust/src/coordination/postgres_tests.rs:137-198`
  cover exact-limit/release/expiry behavior directly, not a stale node
  releasing/renewing after a lease change or a production request holding a
  permit across provider I/O.
- `rust/src/db/domains/coordination.rs:430-551` computes a used-permit sum
  without joining the node lease, while the adjacent `active_quota_slots`
  query joins the node lease. A dead node's unexpired/long permit can keep
  occupying the cap until cleanup, and no production-path test observes
  that join or a bounded cleanup.
- `docs/deployment.md:462-466` states that no production
  provider/account/model cap caller exists. That sentence was accurate and
  contradicted the broader M007 closure/harness wording; no test compared
  the documented production caller state with the harness claim.
- `plans/implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md:46-77`
  keeps cross-process/multi-node coordination out of scope, and M003 never
  closed; no unblock audit promoted M017 because its hard dependency was
  still open.

## 3. Current implementation evidence

At `6c6913b8`:

- `rust/src/coordination/mod.rs:285-333` defines the coordination capacity
  acquire/release functions and `CapacityPermit` behind
  `#[allow(dead_code)]`; it is the implementation seam, not a production
  caller.
- `rust/src/coordination/mod.rs:734-772` contains the permit lifecycle and
  release/drop behavior. Release/renew has no explicit node epoch/fence
  check, and `Drop` uses the current runtime rather than a captured
  supervisor/runtime or a bounded expiry guarantee.
- `rust/src/coordination/postgres_tests.rs:137-198` has two-node direct
  permit tests for exact limit, release, and expiry; it does not drive the
  production routing/admission path or kill a permit-holding node during an
  upstream request.
- `rust/src/db/domains/coordination.rs:430-551` owns the permit SQL. The
  used sum lacks the node-lease join used by `active_quota_slots`; acquire,
  release, renewal, expiry cleanup, and node-lease verification need one
  fenced contract.
- `docs/deployment.md:462-466` says there is no production
  provider/account/model cap caller. `plans/registry.md:435` lists
  `routing-policy-capacity` M003 as `ready`; no
  `plans/closure/routing-policy-capacity/003-status.md` exists.
- `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md:227-255`
  requires lease-backed permits before upstream submission, release on
  completion/cancellation/expiry, and documented overlap; M017 must
  implement that accepted direction, not a new capacity policy.
- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md`
  and its closure describe the PostgreSQL permit plumbing and two-node
  harness. They are historical evidence; the production-wiring gap is
  corrected in M017's future closure, not by rewriting M007.

## 4. Invariants that must not regress

- M003 owns the cap vocabulary and admission/overflow behavior. M017
  consumes exactly its cap kinds (provider, provider-model, account, and any
  explicit member-profile cap), key construction, integer limit, overflow
  queue/admission result, and policy source. It adds no new cap kind,
  default, config leaf, queue, denial body, or routing score.
- Routing selection stays deterministic and load-based. Capacity is a
  deployment-wide safety gate at the admission/submission boundary, not a
  new scoring cost or a reselection opportunity after upstream submission.
- Single mode keeps its in-memory permit implementation and zero shared
  database work. Multi mode uses PostgreSQL shared permits; a database or
  lease failure fails closed and never falls back to local/in-memory permits
  or stale capacity state.
- A permit is acquired only for an admitted upstream attempt, after routing
  selection and before upstream submission. A request waiting in M003's
  overflow queue holds no permit until admitted; cancellation/dequeue
  releases nothing. Acquire/release/renew transactions never span provider,
  stream, or file I/O.
- Every permit carries a node identity, node lease epoch/fence, permit id,
  cap kind/key, and database-time expiry. Renewal extends only the same
  node/epoch/permit while unexpired; release verifies the same node/epoch
  and permit atomically. A stale node cannot release or renew another
  node's permit or make a stale permit count disappear.
- Active permit usage joins the node lease and excludes expired/lease-lost
  permits, so a killed node's permits stop occupying the cap after bounded
  expiry and cleanup. Cleanup is bounded and cannot scan unbounded history.
- Every admitted request releases its permit on success, error, timeout,
  cancellation, disconnect, and upstream completion. A drop guard is best
  effort; if release fails, database-time expiry bounds the hold and cleanup
  removes it. No permit leaks indefinitely and no cap count is silently
  node-local.
- No runtime flavour, transport ceiling, public route, request/response
  shape, schema, migration, or financial settlement changes. Strict Clippy
  remains `-D warnings`; all Rust tests run with `--test-threads=1` and
  synchronize on permit/lease/barrier state, never fixed sleeps.

## 5. Scope

### In scope

- `rust/src/coordination/mod.rs`: remove the dead-code seam, add fenced
  permit acquire/renew/release lifecycle and a drop/cleanup path.
- `rust/src/db/domains/coordination.rs`: permit SQL, node-lease join for
  active usage, fence-verified renewal/release, bounded expiry cleanup, and
  database-time expiry.
- Existing production routing/admission/upstream-submission owners: acquire
  M003's permit(s) at the admitted submission point, follow its
  overflow/queue result, and release/renew through a request guard.
- M003's cap interface consumed read-only after its closure; no edits to M003
  plans/closure.
- Two-node PostgreSQL production-path tests for contention, exact limit,
  queue/admission, node kill/lease expiry, renewal, stale release, bounded
  cleanup, cancellation/error release, DB outage fail-closed, and single-
  mode regression; documentation and future closure.

### Explicitly out of scope

- Defining or changing provider/provider-model/account/member-profile caps,
  limits, overflow queues, refusal bodies, or routing selection. Those stay
  with `routing-policy-capacity` M003.
- Adding a new coordination service, Redis/Valkey, or a schema table/column/
  index. If a schema change becomes necessary, stop and register a separate
  paired-migration plan under ADR-0042; do not slip it into this plan.
- M009 public-scale qualification, representative Linux hardware, runtime/
  transport ceilings, M007's historical closure, or operator PostgreSQL HA/
  backup/PITR.
- M013's PostgreSQL validation/startup/test-gating/UTC/contract work,
  M014's leader/finalization/personal-upstream work, M015's financial
  atomicity/replay/hold-expiry work, or M016's boundary/closure/changelog
  work.
- Cross-node streaming takeover, provider protocol changes, cost-based
  routing, or public disclosure changes.

## 6. Required production changes

**Consume the closed M003 contract (unblocking gate).** Before code, read
`plans/closure/routing-policy-capacity/003-status.md` and M003's final cap
contract. Record the exact cap kinds, key fields, integer limits, overflow/
queue/admission result, and policy source M017 consumes. Do not guess or
copy the pre-closure plan's provisional values. If the closed interface
cannot be consumed without a new cap definition or routing change, stop and
revise this plan; do not fork the vocabulary.

**Fenced permit lifecycle.** In `coordination/mod.rs` and
`db/domains/coordination.rs`:

- Remove the `#[allow(dead_code)]` seam and make the functions production-
  reachable through the typed persistence path. A permit carries its permit
  id, cap kind/key, node id, node lease epoch/fence, and database-time
  expiry.
- Acquire verifies/creates the node lease and atomically checks the M003
  limit for every required cap. The used count joins active permits to the
  current node lease (or equivalent fence state) and excludes expired or
  lease-lost permits. A stale node's permit cannot occupy a cap forever.
- Acquire returns explicit success with permit id or M003's explicit
  overflow/refusal/queue result. Do not invent a second refusal or queue.
  If several caps are required, acquire them in M003's deterministic order
  and atomically in one short transaction; never leave a partial permit set.
- Renew uses the node lease epoch/fence and database time; it succeeds only
  for the same node/epoch/permit while unexpired. If renewal loses the
  lease, the production request stops starting/continuing upstream work
  where cancellation is supported, does not acquire another upstream
  attempt, and lets expiry/release clean up. Do not hold a database
  transaction or connection across provider I/O.
- Release verifies the permit id, node id, and lease epoch/fence atomically
  and changes only that permit. A stale node's release changes zero rows and
  cannot free another node's permit. Expiry cleanup is bounded, deletes only
  expired permits whose lease is gone/expired, and reports a scalar secret-
  free count.
- A drop guard or supervisor-owned cleanup path releases on every terminal
  request outcome. If no runtime is available to schedule release, do not
  claim success: the database-time expiry and bounded cleanup are the
  backstop. Avoid an unbounded `Handle::try_current()` panic or leak; use a
  captured runtime/queue where available.

**Production acquisition/release wiring.** In the existing routing/
coordinator/upstream-submission path:

- Select the provider/account through the existing deterministic routing
  logic, then obtain the required M003 permit(s) at the admission point
  before submitting the upstream request. Do not acquire before selection,
  because cap keys include the selected provider/provider-model/account, and
  do not hold a permit while a request is only queued under M003 overflow.
- If M003 returns overflow/queue, follow that existing decision without a
  permit. If it returns admitted, acquire the permit set and proceed. If a
  required cap becomes full at acquisition, follow M003's existing
  overflow/refusal result; do not re-run routing or invent a new error.
- Attach the permit to the request/attempt guard that owns release on
  completion, error, timeout, cancellation, and disconnect. Keep the permit
  id for diagnostics without logging secrets, prompts, or bodies. Ensure a
  single request cannot acquire the same cap twice or release another
  request's permit.
- Keep the single-mode path on the existing in-memory permits; only multi
  mode calls the shared PostgreSQL permit path. There is no SQLite fallback
  for shared capacity state and no node-local multiplication claim.

**Two-node PostgreSQL evidence.** Extend the production-path multi-instance
harness (not only direct coordination tests):

- With M003's limit fixed (for example a limit of one for the selected
  scope), two nodes submit through the real routing/admission/submission
  path. One acquires and reaches the loopback upstream; the other follows
  M003's overflow/queue/refusal result and does not submit upstream.
- Kill or lose the holder node's lease while an upstream request is in
  flight; after the database-time expiry/lease-loss window, the other node
  is admitted. The killed node's permit no longer counts, its late
  release/renew changes nothing, and the second node's upstream submission
  happens once.
- Hold a request across the permit TTL so renewal is required; prove the
  permit remains valid only through successful renewal, and a failed
  renewal prevents a new upstream attempt. Cancel a queued/admitted request
  and prove no permit remains held. Stop the database and prove the
  multi-mode path refuses/fails closed with no local permit fallback.
- Synchronize on observed permit rows, node-lease rows, queue bars, and
  loopback upstream gates with bounded timeouts; never use fixed sleeps.
  Keep the upstream synthetic and local; no external provider credential
  enters evidence.

## 7. Ordered work packages

### Work package A — Unblock against M003 closure (planning/review)

Intent: M017 consumes one closed cap contract instead of duplicating it.

Required changes: confirm
`plans/closure/routing-policy-capacity/003-status.md` exists, read the
closed cap kinds/keys/limits/overflow interface, record the closure
baseline, and recheck this plan's unblock condition. Performed at closure
baseline `019af6377a86a9c3e35019e226db52510bb5c3b9`: the closure exists
and records a process-owned in-memory cap contract with no shared
PostgreSQL permit, node-lease epoch/fence, shared queue, or shared
expiry/cleanup. The closed interface differs from this plan's consumed
contract, so section 14's stop condition applies; no code, registry
promotion, or implementation work starts.

Acceptance evidence: the M003 closure record and baseline are named; the
cap interface is recorded; the mismatch stops the plan (section 2).

### Work package B — Fenced permit lifecycle and active-usage query

Intent: permits stop at expiry/lease loss, stale nodes cannot renew/release,
and active usage does not count dead-node permits forever.

Required changes: remove `#[allow(dead_code)]`, add permit id/node/epoch/
TTL state, node-lease join and bounded cleanup, fence-checked renew/release,
and captured-runtime/drop cleanup or TTL backstop.

Acceptance evidence: direct PostgreSQL tests show stale renew/release zero
changes, expired/dead-node permits are excluded, cleanup is bounded, and a
live permit counts exactly once; strict Clippy catches the dead-code seam
if it returns.

### Work package C — Production acquire/release/renew wiring

Intent: a real admitted upstream attempt acquires and releases M003's
permits, and a queued/denied request holds none.

Required changes: integrate at the admission point before upstream
submission, follow M003's overflow result, attach request guard, renew for
long requests, and preserve single-mode behavior.

Acceptance evidence: production-path tests see one permit per admitted
request, none for queue/refusal, release on success/error/cancel/disconnect,
renewal before TTL, fail-closed DB/lease loss, and no database transaction
across provider I/O.

### Work package D — Two-node contention/kill and regression evidence

Intent: demonstrate the production path enforces one deployment-wide limit
and releases on node loss.

Required changes: production-path two-node fixture with contention, exact
limit, queue/overflow, kill/expiry, renewal, stale release, bounded cleanup,
DB outage, and single-mode regression; observable-barrier synchronization.

Acceptance evidence: focused tests pass against a disposable PostgreSQL
database; baseline/dead-code build fails the intended witness; no fixed
sleeps; no external provider or hosted-CI claim.

### Work package E — Documentation, registry, and closure (planning)

Intent: the operator docs and closure state the now-live enforcement and
the real evidence.

Required changes: `docs/deployment.md` cap semantics/no-caller sentence,
affected architecture paragraphs, `[Unreleased]` changelog entry if
operator-visible, roadmap/registry status, and future
`plans/closure/public-production/017-status.md`.

Acceptance evidence: docs match the implementation and M003 closure; plan/
roadmap/registry agree; closure cites M003 baseline, production wiring,
two-node evidence, and unchanged M007/M009 state; no schema or runtime
change is claimed.

## 8. Failure, cancellation, restart, contention semantics

- M003 not closed: M017 cannot start production changes and is reported
  blocked; no provisional cap code lands. M003 remains the only owner of
  cap limits/overflow.
- Acquire fails closed on PostgreSQL/coordination outage or lost node lease;
  multi mode never falls back to in-memory permits or stale counts. Single
  mode keeps its in-memory behavior. A restart reacquires a fresh node
  lease/permit; stale permits expire by database time.
- If acquire returns M003 overflow/queue, no permit is held until admitted.
  A cancellation or timeout while queued releases nothing and submits no
  upstream request. A denial returns M003's existing public/internal result,
  not a new status/body.
- An admitted request holds its permit across the upstream attempt; renewal
  succeeds only with the same node/epoch/permit while unexpired. Lease loss
  stops further upstream work/attempts and leaves no valid permit claim;
  the request fails or cancels under existing behavior. Release on success,
  error, timeout, cancellation, or disconnect is best effort; expiry and
  bounded cleanup are the backstop.
- A killed node's permits stop counting after lease expiry/cleanup; a
  stale node's late renew/release changes zero rows and cannot free the new
  holder's permit. Cleanup is bounded by a row/time target and never blocks
  the request path with an unbounded scan.
- Contention uses database row locks/unique constraints and observable
  permit/lease/barrier state with bounded timeouts. No fixed sleeps or
  yield-count loops establish admission, expiry, or cleanup.
- No database transaction/row lock is held across provider, stream, or file
  I/O; no runtime/transport ceiling or financial state changes.

## 9. Compatibility and migration

No schema change, migration, manifest version, checksum, configuration leaf,
route, request/response shape, or status change is expected. The existing
PostgreSQL coordination schema already has the permit and node-lease storage;
M017 reuses it. If the closed M003 interface or fencing/cleanup evidence
requires a new column, index, table, or trigger, stop and register a
separate paired ADR-0042 migration plan; do not edit v88 or slip a migration
into M017.

M003 owns cap values, overflow, and any policy/config source; M017 changes
only whether the production path uses the existing shared permit mechanism.
Single-mode/local behavior is unchanged. M007's historical closure remains
as written; M017's future closure records the production-wiring correction.
M009's public-scale qualification remains blocked and is not promoted by
M017.

## 10. Required tests

- M003 interface tests: the consumed cap kinds/keys/limits/overflow result
  match the closed M003 record; a production path cannot construct an
  undeclared cap key or default. (If M003 already has these tests, reuse
  them and assert M017's wiring consumes the same interface.)
- `rust/src/coordination/postgres_tests.rs` direct permit tests: exact
  limit, acquire/release, expiry, stale node renew/release zero changes,
  active usage joins node lease, bounded cleanup, database-time TTL; no
  fixed sleeps.
- Production-path PostgreSQL tests: a real admitted request acquires then
  releases the permit; queued/refused requests hold none; cancellation,
  timeout, upstream error, and disconnect release; long request renewal
  keeps the permit valid; failed renewal stops new upstream work; DB outage
  fails closed; single mode takes no shared DB path.
- Two-node `multi_instance` production test: two nodes contend through
  routing/admission/submission; one loopback upstream submission at the
  limit; kill holder/lease expiry admits the other; killed node's late
  release/renew has no effect; bounded cleanup and repeat request work.
- Existing M003/routing tests, `cluster_mode`, SQLite/local suites, and the
  full serial workspace suite remain passing; strict Clippy fails if the
  dead-code allow returns; no new cap refusal body or route shape appears.
- Persistence-boundary/planning guards pass; PostgreSQL tests run with
  `EGGPOOL_TEST_POSTGRES_URL` using M013's explicit `--ignored` helper-
  filtered contract. No fixed sleep, external provider, secret, or hosted-CI
  claim is used.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
```

With a disposable PostgreSQL service and `EGGPOOL_TEST_POSTGRES_URL` set,
run the M003/M017-required ignored PostgreSQL targets with
`--ignored --test-threads=1` and M013's exact helper filter, including
`multi_instance`, `cluster_mode`, and `coordination::postgres_tests`. Do not
claim hosted CI or representative hardware from a local run.

## 12. Documentation updates

- `docs/deployment.md` — remove the no-production-caller statement and
  describe M003 cap enforcement through shared permits, node lease/fencing,
  expiry/overlap, renewal, bounded cleanup, and operator upstream sizing.
- `architecture/deep-dive-deployment.md` and/or
  `architecture/deep-dive-database.md` — the production routing/admission
  permit path, node-lease join, and single/multi distinction where those
  documents currently describe capacity permits; do not claim a routing or
  ceiling change.
- `CHANGELOG.md` under `[Unreleased]` — one operator-visible entry for
  production multi-mode cap enforcement if applicable; do not alter released
  sections or M001's bullet.
- `plans/subsystems/public-production-roadmap.md` and `plans/registry.md` —
  M017 remains blocked until M003 closes, then moves with its closure
  evidence; future `plans/closure/public-production/017-status.md`.
- Do not rewrite M007's closure or any M003 record; cite the M003 closure
  baseline in the M017 record.

## 13. Acceptance criteria

- M003 is implemented and closed through its own record before M017 leaves
  `blocked`; the consumed cap kinds/keys/limits/overflow interface is
  recorded and no second cap vocabulary or decision is created.
- The dead-code seam is removed; a production admitted upstream attempt
  acquires, renews, and releases the M003 permit(s); queued/denied requests
  hold none; all terminal request paths release; no transaction spans I/O.
- Permits are fenced by node lease epoch and expiry; stale renew/release
  changes zero rows; active usage joins the node lease and excludes expired/
  lease-lost permits; cleanup is bounded; DB outage fails closed with no
  local fallback.
- A two-node PostgreSQL production-path test demonstrates exact limit,
  contention, kill/lease expiry, late stale-node non-effect, renewal, and
  bounded cleanup; single mode remains unchanged; no fixed sleeps or
  external provider.
- Focused, full serial, strict Clippy, no-default, tooling, and selected
  PostgreSQL tests pass; no schema/migration/route/config/runtime/ceiling/
  financial change; M007 closure untouched and M009 remains blocked.

## 14. Stop conditions

Stop and report rather than improvise when: `routing-policy-capacity` M003 is
not closed; the closed M003 interface differs from this plan's consumed
cap kinds/keys/limits/overflow contract; wiring requires a
new cap, queue, refusal, routing selection, or policy behavior; a schema
change, new coordination service, or database lock across provider I/O
would be required; a two-node PostgreSQL test cannot be run without fixed
sleeps or cannot distinguish a stale node's effect; single-mode behavior or
an M003/routing test would have to change; or the work expands into
M009/M013/M014/M015/M016.

## 15. Closure evidence required

The closure record must contain: the `routing-policy-capacity` M003 closure
path/baseline and the exact consumed cap interface; production path
references showing acquire/release/renew wiring and removed
`#[allow(dead_code)]`; SQL/active-usage join and bounded-cleanup evidence;
two-node PostgreSQL contention/kill/lease-expiry/stale-release/renewal
results with fixture synchronization and environment scope; single-mode and
DB-outage/cancellation regressions; focused/full serial/tooling/strict
Clippy/no-default results; docs/roadmap/registry diffs; and a statement
that no schema, migration, runtime/ceiling, M007 closure, or M009 claim
changed.

## 16. Handoff notes

- Do not start implementation while `routing-policy-capacity` M003 is
  `ready` or before its closure exists. Its closure now exists at
  `plans/closure/routing-policy-capacity/003-status.md` (implementation
  `019af6377a86a9c3e35019e226db52510bb5c3b9`); the closed process-owned
  interface differs from the shared PostgreSQL permit contract this plan
  consumes, so the stop condition applies. Revise the plan or register a
  separate shared-capacity decision rather than guessing or implementing
  sections 5-11.
- Consume M003's cap vocabulary/limits/overflow result; do not create a
  second cap plan or copy provisional pre-closure values.
- Reuse `coordination_capacity_permits` and the node lease; add no schema
  unless a separate paired-migration plan is registered under ADR-0042.
- Carry permit id, node id, lease epoch, cap kind/key, and database-time
  expiry; verify renew/release atomically; never hold a DB transaction/lock
  across provider, stream, or file I/O.
- Release on every terminal request path through a guard; expiry and
  bounded cleanup are the failure backstop; multi mode never falls back to
  local permits.
- PostgreSQL tests require `EGGPOOL_TEST_POSTGRES_URL` and run under M013's
  explicit `--ignored` helper filter; all Rust tests run with
  `--test-threads=1`; no fixed sleeps or secrets.
- M007's closure is historical and is not rewritten; M009 stays blocked.
  M017 status, roadmap section 12, and registry move together only after
  M003 closure and required verification.
