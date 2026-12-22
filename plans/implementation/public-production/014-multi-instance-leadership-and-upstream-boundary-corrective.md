# Public Production Milestone 14 — Multi-instance leadership, upstream boundary, and convergence corrective

Status: implemented

Repository baseline: `6c6913b8` (branch
`feat/auto-20261217-281a7a49`), schema head v88. This milestone claims no
migration and no schema change.

Corrective pass over:

- `plans/implementation/public-production/007-multi-instance-public-serving-over-postgresql.md`
- `plans/closure/public-production/007-status.md`
- `plans/implementation/public-production/008-pending-request-convergence-at-high-concurrency.md`
- `plans/closure/public-production/008-status.md`

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-14--multi-instance-leadership-upstream-boundary-and-convergence-corrective`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` —
  one shared routing/coordinator core, strict transactional money, database-
  time fencing for shared leadership, and no stale or node-local safety
  decision.
- `plans/000-long-term-specification.md#6-non-goals` — no cross-node stream
  takeover, no transparent config/secret distribution, and no new coordination
  service.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md`
  — leader leases with fencing, strict vs leased state, database-time lease
  expiry, fail-closed lease loss, and deployment-wide task leadership.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md`
  — durable repository commands are atomic and the shared PostgreSQL schema
  owns coordination state.
- Accepted: `plans/adrs/ADR-0010-personal-upstream-account-custody.md` — the
  grant controls member self-service only; an active administrator may register
  or remove a personal upstream while that member's self-service grant is
  denied.

Primary class: invariants

## 1. Objective

Close three residual multi-instance gaps left by M007 and M008:

1. Active documentation and roadmap wording says personal-upstream mutation is
   refused in multi mode, which is broader than the code and ADR-0010. The
   refusal is member self-service only; operator/admin and CLI provisioning
   with `require_self_service: false` remains available.
2. A deployment-wide task callback receives no leader epoch/fence. The
   supervisor verifies the leader lease before and after the callback, but a
   durable effect inside the callback can commit after the lease was lost or
   reassigned. Fencing must be carried into the callback and checked atomically
   with each durable effect; post-callback verification is not a correctness
   boundary.
3. The finalization handoff and convergence evidence have gaps. A dropped
   caller registration falls back to the current runtime context, can lose the
   retained command when that context is unavailable, sums two independently
   changing pending counters, and `FinalizationSupervisor::reconcile_once` only
   yields and returns a snapshot. The supervisor must own the runtime and
   retained command, one pending counter must cover transitions, and
   reconciliation must either perform observable convergence or report
   unsettled work honestly. Startup `CrashReconciler` remains the durable
   reconciliation authority.

M014 corrects only these boundaries and their regression evidence. It does not
change provider transport, routing selection, financial settlement, replay
keys, hold expiry, schema, or capacity permits.

## 2. Why this milestone is ready

M007 is closed and M008 is conditionally closed through their historical
records; ADR-0043 and ADR-0010 are accepted. There is no hard dependency on
M009, representative Linux hardware, or a new ADR. M008's Linux 1,024/1,025
paced-stream reproduction remains its named condition and is not claimed by
this milestone. The deterministic handoff, fencing, and convergence tests can
run on the repository's disposable PostgreSQL/local fixtures without claiming
that Linux reproduction.

### Why earlier verification missed it

- `plans/closure/public-production/007-status.md:38,55,105,118` correctly names
  member self-service in one row, but other rows and the active roadmap at
  `plans/subsystems/public-production-roadmap.md:53,298,570,779,897` and
  `architecture/deep-dive-on-prem-user-access.md:548` generalize the refusal
  to personal-upstream mutation. The existing `on_prem_identity.rs:445-514`
  tests prove member refusal and operator add availability, but do not exercise
  the admin HTTP remove path or CLI add/remove with
  `require_self_service: false` in multi mode and do not assert the pre-write
  DB/file boundary for every handler.
- `rust/src/task_supervisor.rs:430-455,1710-1818,1825-1890` acquires a leader
  lease and checks it before and after `run_owned_callback`, but the callback
  has no epoch/fence parameter. The durable effect can be written after the
  post-check window begins; a stale leader then reports a lease failure after
  its effect already landed. No test loses the lease during an in-flight
  callback and inspects the durable effect.
- `rust/src/coordinator/finalization.rs:1040-1197` and
  `rust/src/coordinator/finite.rs:2725-2798` plus
  `coordinator/streaming/execution.rs:690-789` fall back to
  `Handle::try_current()` in `Drop`. A registration moved to a thread with no
  current runtime releases its claim and leaves only the durable attempt for
  startup reconciliation, even while the live supervisor is still running.
  `FinalizationSupervisor::snapshot` sums `waiting` and `redriving` at
  `finalization.rs:1495-1535` from separate atomics, and `reconcile_once` at
  `:1554-1594` only yields before returning a snapshot. Tests covered a
  cancelled waiter on a live runtime, not the unavailable-context drop, the
  transition counter, or actual reconciliation.
- `rust/src/coordinator/reconciliation.rs:325-378` and
  `rust/src/runtime_lifecycle/process.rs:314` establish startup
  `CrashReconciler` as the durable convergence path, but no test connects a
  lost live handoff to restart reconciliation and proves the observable
  request/attempt state, pending count, and terminal result.

## 3. Current implementation evidence

At `6c6913b8`:

- `rust/src/personal_upstream.rs:380-430` calls
  `refuse_member_mutation_in_multi(write.cluster_mode, write.require_self_service)`
  before validation and DB/file writes; `refuse_member_mutation_in_multi` at
  `:426-430` refuses only when the mode is multi and `require_self_service`
  is true. `rust/src/server/dashboard/admin.rs:1950-2025` uses
  `require_self_service: false` for admin removal and true for member routes;
  `rust/src/runtime.rs:1100-1180` uses false for CLI add/remove. The broad
  documentation sentence is therefore false, while operator provisioning is
  intentionally available and must stay available.
- `rust/src/task_supervisor.rs:430-455` defines the tick context as only
  process/generation state; `:1710-1818` acquires a leader lease and invokes
  `run_owned_callback`; `:1825-1890` verifies before and after the callback,
  with no epoch in the callback context. `LeaderLease` already owns the fence
  epoch from the coordination lease.
- `rust/src/coordinator/finalization.rs:1040-1197` documents that only an
  unavailable runtime releases the claim and leaves the durable attempt for
  startup recovery, but the live supervisor is not given a chance to retain
  and re-drive the command. `finite.rs:2725-2798` and
  `streaming/execution.rs:690-789` repeat the same fallback in their `Drop`
  implementations. `finalization.rs:1495-1535` computes
  `waiting_registrations` from two atomics, and `reconcile_once` at
  `:1591-1594` calls `yield_now` before snapshotting.
- `rust/src/coordinator/reconciliation.rs:325-378` shows `CrashReconciler`
  performing bounded durable classification and repair;
  `runtime_lifecycle/process.rs:314` invokes startup reconciliation before
  candidate construction or request acceptance. Those durable mechanics are
  the owner M014 must connect to the live handoff evidence, not replace.
- Active wording in `plans/subsystems/public-production-roadmap.md:53,298,570,779,897`
  and `architecture/deep-dive-on-prem-user-access.md:541-552` overstates the
  personal-upstream refusal. `plans/closure/public-production/007-status.md` is
  a historical closure record and is not rewritten.

## 4. Invariants that must not regress

- In multi mode, only member self-service personal-upstream mutation is
  refused. Operator/admin and CLI provisioning and removal with
  `require_self_service: false` remain available and usable across nodes.
  Refusal leaves no partial grant, binding, config file, or `.env` write and
  returns a typed secret-free error. Single mode keeps its current behavior.
- Personal-upstream secrets remain operator-process files; no secret is copied
  into the database, logs, diagnostics, or a plan/closure record. Operator
  provisioning is not disabled or hidden to make the wording simpler.
- A deployment-wide task has one leader lease with a monotonic epoch/fence.
  The epoch is part of the callback execution context for global tasks; every
  durable task effect verifies the same task kind, holder, epoch, and unexpired
  lease atomically in the transaction that commits the effect. A stale
  callback cannot commit an effect after lease loss/reassignment.
- Node-local flush work carries node/event identity and does not take a leader
  fence. No database transaction, row lock, or pooled connection is held
  across provider, stream, or file I/O. Post-callback lease verification may
  remain diagnostic but is never the correctness claim.
- A finalization registration is owned by exactly one holder until admitted,
  refused, or durably left for startup reconciliation. A live supervisor
  captures its runtime handle, retains the command in supervisor-owned state,
  and can re-drive it even when the caller has no current runtime context.
  A command is not dropped or described as lost while the live supervisor can
  still run it.
- `waiting_registrations` is one consistent pending count across waiting,
  handoff, and admission transitions. A snapshot/drain never observes a
  retained registration as zero or double-counted because two transition
  counters were read separately. Admission, refusal, duplicate, and drain
  transitions remain exactly-once for the logical registration.
- `FinalizationSupervisor::reconcile_once` either performs real bounded
  reconciliation of retained live work or returns an honest unsettled result;
  it never yields and reports an empty snapshot as successful convergence.
  `CrashReconciler` remains the durable startup reconciliation authority.
- M008's conditional closure remains conditional on the Linux 1,024/1,025
  reproduction; deterministic tests do not claim that condition. M009 stays
  blocked. No runtime flavour, transport ceiling, schema, migration,
  configuration leaf, public route, or settlement behavior changes.
- Rust tests run serially with `--test-threads=1`; tests synchronize on
  observable lease rows, barriers, channel state, or durable fixture state,
  never fixed sleeps or yield-count loops.

## 5. Scope

### In scope

- Active roadmap and architecture wording corrections for member self-service
  refusal, including `plans/subsystems/public-production-roadmap.md` and
  `architecture/deep-dive-on-prem-user-access.md`; the future closure record
  records the correction without rewriting M007's closure.
- Regression tests for member pre-write refusal and operator/admin/CLI
  provisioning/removal in multi mode, using existing synthetic fixtures and
  temporary config files; no secret enters the repository.
- Leader epoch/fence in `TaskTickContext`/global task callback execution,
  atomic fenced durable-effect helpers, and PostgreSQL two-node lease-loss
  tests in `task_supervisor.rs` and the coordination/database owners.
- Supervisor-owned runtime handle and retained command queue for
  `WaitingRegistration`, `PendingFinalization`, and `PendingStreamFinalization`
  drop paths; one consistent pending-registration counter and honest
  `reconcile_once` behavior.
- Deterministic observable convergence tests linking live handoff, drain,
  admission/refusal, and startup `CrashReconciler`; documentation and future
  closure evidence.

### Explicitly out of scope

- Disabling or restricting operator/admin/CLI personal-upstream provisioning,
  changing secret custody, or changing ADR-0010.
- Rewriting `plans/closure/public-production/007-status.md`,
  `plans/closure/public-production/008-status.md`, or any accepted ADR; the
  corrective and its evidence live in the new M014 closure.
- The M008 Linux 1,024/1,025 reproduction, M009 representative-hardware
  qualification, and any capacity/runtime/ceiling change.
- Financial settlement/replay/hold expiry and paired migration work owned by
  M015; boundary-guard/documentation/changelog work owned by M016; capacity
  permit wiring owned by blocked M017.
- Cross-node streaming takeover, provider transport, routing selection, or a
  new coordination service.

## 6. Required production changes

**Member self-service refusal scope and tests.** Keep
`refuse_member_mutation_in_multi` as the member self-service guard, but do
not generalize it to operator provisioning. Correct active roadmap and
architecture wording to state that member self-service add/remove is refused
in multi mode before any DB or file write, while operator/admin and CLI
provisioning/removal with `require_self_service: false` remains available and
is the supported way to provision a personal upstream across nodes. Add
regression coverage for:

- member HTTP add/remove refusal in multi mode through the real router/handler
  or the same pre-write path, with no grant, binding, config file, or `.env`
  mutation and a typed outline-free/error redacted response;
- admin HTTP add/remove in multi mode with `require_self_service: false`
  succeeding and the binding visible/readable on the node;
- CLI add/remove in multi mode with `require_self_service: false`
  succeeding through the existing CLI path;
- single-mode member behavior and every existing operator-provisioned account
  remaining usable.

Do not add a new refusal path or hide operator provisioning behind a feature
flag. Record the wording correction in M014's future closure, not in the
historical M007 closure.

**Leader epoch/fence in global task callbacks.** Extend the task execution
context so a global task callback receives the acquired leader authority
(task kind, holder node identity, epoch/fence) and node-local callbacks retain
node/event identity. Pass the acquired epoch from the leader lease into the
callback; do not make the callback re-discover it from a mutable global.

Every durable effect performed by a global task must verify that exact task
kind, holder, epoch, and unexpired lease inside the same database transaction
as the effect, using the database clock. If the lease is missing, expired, or
held by another epoch, the transaction commits no effect and returns a typed
lease-lost outcome. A single-effect command may use a conditional update or
unique/fenced row as the atomic check; a multi-statement effect uses one
transaction with the lease check and effect writes. Do not hold a transaction,
row lock, or connection across provider, stream, or file I/O; perform I/O
before or after the fenced transaction and re-check the fence for the effect.

Use the existing coordination leader lease/epoch storage; no new schema or
lease service is introduced. Post-callback verification may stay as a
diagnostic, but the callback's durable effect path must not rely on it. Keep
idempotent effect keys and single-mode no-shared-lease behavior unchanged.

Add a two-node PostgreSQL test that pauses node A in a global task callback
after it acquires the lease, lets the lease expire and node B acquire the
next epoch, then resumes A. A's fenced durable effect must fail with no row
change; B's effect must commit once; no duplicate/idempotent effect remains.
Synchronize on observed lease rows/barriers, not sleeps.

**Supervisor-owned finalization handoff and one pending count.** Make the
finalization supervisor own the runtime handle and a retained command queue:

- At supervisor creation or first registration while a runtime context exists,
  capture the `tokio::runtime::Handle` in the supervisor state. Do not call
  `Handle::try_current()` from a `Drop` as the only way to schedule a retained
  command.
- `WaitingRegistration`, `PendingFinalization`, and
  `PendingStreamFinalization` must transfer an unadmitted command to that
  supervisor-owned queue (or an equivalent supervisor-owned retained state)
  and wake a supervisor task through the captured handle. The live supervisor
  must be able to re-drive even when the dropping thread has no current
  runtime context. Use one shared handoff helper for the finite and stream
  paths so they cannot diverge.
- A command leaves supervisor ownership only on admission, explicit refusal,
  or when the supervisor's runtime is actually gone/closed. In the last case,
  release the process-local claim and leave the durable attempt for startup
  `CrashReconciler`; state that outcome honestly and do not call it a clean
  or converged completion.
- Replace the independently summed `waiting` and `redriving` snapshot values
  with one logically consistent pending-registration state/count that covers
  waiting, handoff, and re-drive transitions. It must not drop to zero while
  a retained command exists or count one command twice. The drain loop and
  timeout report use that same count; detail metrics may remain for diagnosis
  but cannot be the convergence predicate.
- `FinalizationSupervisor::reconcile_once` must perform real bounded work on
  retained live registrations/commands (attempt admission/re-drive and report
  what remains), or return a result that explicitly states unsettled work.
  Remove the `yield_now`-then-snapshot pretence. It must not report zero
  pending while a retained command can still be admitted. Startup durable
  reconciliation remains `CrashReconciler::reconcile_once` in
  `rust/src/coordinator/reconciliation.rs`.

Add deterministic tests:

- a supervisor with capacity 1 admitted job blocked behind an observable
  fixture; register a second command on a runtime; move its guard to a plain
  thread with no current runtime and drop it; the supervisor's captured handle
  must re-drive it after the slot is released, and the durable request/attempt
  must reach the expected terminal state;
- the same path for finite and streaming `Pending*Finalization` drops;
- a runtime shutdown with an unadmitted command: the durable attempt remains,
  a fresh `CrashReconciler`/restart converges it, and no command is reported
  as lost while live or silently dropped after restart;
- snapshot/drain observations across the waiting-to-handoff-to-admission
  transition never show zero pending while work is retained, and never count
  the same command twice; use barriers, not sleeps;
- `reconcile_once` test with retained work proves it does not return a zero
  snapshot before admission/refusal, and a no-work test proves it returns a
  truthful empty result without claiming a fake reconciliation.

Every new regression must fail on baseline `6c6913b8` and pass after the fix
(or, where the baseline test cannot compile because the epoch/handoff API is
absent, an equivalent baseline reproduction must be recorded). Do not rewrite
M008's historical closure; put the new evidence in the M014 closure.

## 7. Ordered work packages

### Work package A — Correct the self-service refusal wording and add boundary tests

Intent: the multi-mode refusal statement matches ADR-0010 and the code, and
operator provisioning remains demonstrably available.

Required changes: active roadmap/architecture wording, member pre-write
refusal tests, admin HTTP/CLI `require_self_service: false` tests, and no
secret fixture.

Acceptance evidence: member refusal leaves DB/file state unchanged; admin and
CLI provisioning/removal succeed in multi mode; single mode unchanged;
historical M007 closure untouched; future closure records the diff.

### Work package B — Pass and enforce leader epoch on global task effects

Intent: a lease lost during a callback cannot allow a stale durable effect.

Required changes: callback context carries leader authority; durable effect
helpers verify task kind/holder/epoch/expiry atomically with the effect;
coordinator/task-supervisor fixtures use the epoch; no DB transaction spans
I/O.

Acceptance evidence: a two-node PostgreSQL lease-loss-during-callback test
shows node A commits no effect and node B commits once; a deliberately
missing/incorrect epoch check fails; existing leader failover and node-local
flush behavior remains.

### Work package C — Supervisor-owned finalization handoff and truthful reconciliation

Intent: a live supervisor never loses an unadmitted command merely because
the dropping caller has no runtime, and pending counts/reconciliation are
observable and honest.

Required changes: captured runtime handle and supervisor queue in
`finalization.rs`; shared handoff helper used by finite/stream drops; one
pending state/count; `reconcile_once` real bounded work or explicit unsettled
result; tests for no-current-runtime drop, capacity wait, runtime shutdown,
startup reconciliation, and counter transitions.

Acceptance evidence: both finite and stream commands re-drive on the live
supervisor; drain waits for retained work; a dropped command cannot leave a
claim leaked or a zero pending count; restart reconciliation converges the
durable attempt; tests use observable barriers and bounded timeouts.

### Work package D — Convergence and documentation evidence

Intent: the new convergence claim is supported by deterministic tests and the
roadmap says only what is proven.

Required changes: focused/regression test wiring, roadmap/architecture wording
around convergence, future closure record, and no M008/M009 promotion.

Acceptance evidence: focused tests pass; baseline-failing evidence is
recorded; full serial/tooling gates pass; M008's condition and M009's blocked
state remain explicit.

## 8. Failure, cancellation, restart, contention semantics

- Member self-service refusal is evaluated before validation, DB, or file
  writes; a refusal leaves no partial grant/binding and returns a typed
  secret-free error. Operator/admin/CLI provisioning is not refused. A failed
  operator write keeps its existing rollback/error behavior.
- A leader callback with a missing/expired/superseded epoch commits no
  durable effect and returns lease lost. Lease acquisition/expiry is decided
  by database time; there is no local clock fallback. Node crash releases or
  expires the lease and a new epoch fences every later old-node effect.
- No transaction or row lock is held while provider/stream/file I/O runs; a
  later fenced effect re-checks the epoch and fails closed. Cancellation after
  I/O but before commit rolls back; cancellation after commit retains the
  idempotent effect and no duplicate is written.
- A dropped registration with a live supervisor is transferred to retained
  supervisor work and re-driven; it is not lost and does not release its
  claim early. Drain waits on the one pending count. If the supervisor's
  runtime is gone, the durable attempt remains and startup `CrashReconciler`
  converges it; no live retry is promised after runtime shutdown.
- Contention for finalization capacity uses observable admission/queue state
  and bounded timeouts. `reconcile_once` never reports an empty/zero snapshot
  as convergence before retained work is admitted/refused; startup
  reconciliation keeps its bounded re-guarded updates and idempotence.
- No fixed sleeps or yield-count loops establish a result; tests synchronize
  on fixture/lease/barrier boundaries.

## 9. Compatibility and migration

No schema change, migration, migration checksum, configuration leaf, public
route, request/response shape, status code, or settlement behavior changes.
The leader epoch already exists in the coordination lease rows; M014 adds it
to callback execution and fenced effect verification without adding a table,
column, index, or coordination service.

Single mode keeps its in-memory leader/task/finalization behavior and its
node-local config/file mutation. Multi mode keeps operator provisioning
available and continues refusing only member self-service mutation. Node-local
flush work remains node/event identified. M008's conditional closure and
M009's blocked state are unchanged. Active roadmap/architecture wording is
corrected; historical closure records are immutable.

## 10. Required tests

- `rust/tests/on_prem_identity.rs`: member add/remove in multi mode refuses
  before DB/file writes; admin and CLI provisioning/removal with
  `require_self_service: false` succeeds; no secret appears in output/state.
- `rust/src/server/dashboard/admin.rs` route tests (or the existing admin test
  target): the real admin handler path for add/remove uses
  `require_self_service: false` and leaves a usable binding; member route
  uses the self-service refusal.
- `rust/src/task_supervisor.rs`/`coordinator` tests: global callback receives
  the leader epoch; stale epoch effect is refused atomically; node-local
  effect does not require a leader fence; post-callback diagnostic alone does
  not make a stale effect land.
- `rust/tests/multi_instance.rs` or the two-node PostgreSQL fixture with
  `EGGPOOL_TEST_POSTGRES_URL`: pause node A in a callback, expire and let
  node B acquire, resume A, assert A's durable effect is absent and B's is
  present exactly once; use observable lease/barrier state.
- `rust/src/coordinator/finalization.rs` unit tests: captured-handle re-drive
  when dropping outside a runtime; finite and stream drop paths share the
  helper; capacity-wait snapshots never zero while retained; drain reports
  the whole retained set; `reconcile_once` does real retained-work
  reconciliation or reports unsettled work.
- `rust/tests/coordinator_finalization.rs` and startup reconciliation tests:
  a dropped/unadmitted attempt survives runtime shutdown and a fresh
  `CrashReconciler` converges the durable request/attempt; a baseline
  reproduction fails; no command is described as lost after restart.
- Existing `rust/tests/coordinator_c013.rs`, `plane`/SSE/stream finalization
  regression tests, and the full serial workspace suite remain passing; no
  test uses fixed sleeps.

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

With `EGGPOOL_TEST_POSTGRES_URL` set to a disposable PostgreSQL database,
run the PostgreSQL-gated `multi_instance` and coordination tests with
`--ignored --test-threads=1` and the helper filter required by M013. A local
disposable database does not establish hosted-CI or representative-Linux
hardware evidence.

## 12. Documentation updates

- `plans/subsystems/public-production-roadmap.md` — correct the active
  personal-upstream refusal wording at the current-state, target-architecture,
  cross-cutting, and completion-definition lines to say member self-service
  only; keep operator provisioning explicit. Add the M014 milestone/status
  when registered.
- `architecture/deep-dive-on-prem-user-access.md` — correct the overbroad
  mobile/self-service refusal sentence and state operator/admin/CLI
  provisioning remains available with `require_self_service: false`.
- `rust/src/task_supervisor.rs` and `coordinator/finalization.rs` module docs
  — describe epoch-fenced effects and supervisor-owned retained handoff; no
  claim of post-callback safety or fake yield reconciliation.
- Future `plans/closure/public-production/014-status.md` — record the wording
  correction, pre-write/provisioning tests, two-node fencing result,
  handoff/convergence tests, and startup reconciliation evidence. Do not
  rewrite M007 or M008 closure records; do not edit their historical claims.
- `CHANGELOG.md` only if an operator-visible multi-instance behavior changes
  (member refusal wording itself is documentation; operator provisioning is
  unchanged). Do not modify released sections.

## 13. Acceptance criteria

- Active roadmap/architecture wording says member self-service refusal only;
  operator/admin/CLI provisioning/removal with `require_self_service: false`
  works in multi mode; member refusal leaves no DB/file state; historical
  M007/M008 closures are untouched.
- Every global task callback receives the acquired leader epoch; every durable
  effect verifies the exact task kind/holder/epoch and unexpired lease
  atomically with the effect; a lease lost mid-callback cannot commit; no DB
  lock/transaction spans provider/stream/file I/O.
- The live supervisor owns the runtime handle and retained command; finite and
  stream drop paths re-drive without a current caller runtime; only a dead
  supervisor leaves the durable attempt for startup reconciliation; one
  pending-registration count stays consistent across transitions; drain waits
  for the whole retained set.
- `FinalizationSupervisor::reconcile_once` performs observable reconciliation
  or reports unsettled work truthfully; it never yields and reports zero;
  `CrashReconciler` remains the durable startup authority and its test proves
  recovery after a live handoff loss.
- Focused tests, two-node PostgreSQL fencing tests, serial workspace tests,
  strict Clippy, no-default check/clippy, tooling, and plan guards pass;
  no fixed sleeps; M008 stays conditional and M009 blocked.

## 14. Stop conditions

Stop and report rather than improvise when: correcting the wording would
require disabling operator provisioning or changing ADR-0010; leader fencing
cannot be verified atomically with an effect without a schema change, a new
coordination service, or holding a transaction across I/O; a callback's
provider I/O would have to run inside a transaction to make fencing work;
finalization cannot retain/transfer a command without duplicating its claim
or changing public terminal behavior; `reconcile_once` cannot be made
observable without claiming unsupported Linux hardware evidence; or the work
expands into M008/M009 qualification, M015 financial semantics, M016
boundary/docs, or M017 capacity wiring.

## 15. Closure evidence required

The closure record must contain: the active wording diff and the unchanged
operator provisioning tests; member pre-write refusal evidence and admin/CLI
provisioning evidence; leader-epoch callback/fenced durable-effect results
and the two-node lease-loss-during-callback test with exact fixture
synchronization; finite/stream handoff and capacity-wait tests; one pending
counter/drain results; `reconcile_once` and startup `CrashReconciler`
convergence results; baseline-failing regression evidence; focused, serial,
tooling, no-default, and strict Clippy command results with environment
scope; roadmap/registry diffs; and the statement that M007/M008 closures were
not rewritten and M009 remains blocked.

## 16. Handoff notes

- Do not rewrite M007 or M008 closure records; the new M014 closure carries
  the corrected evidence and wording.
- Keep `refuse_member_mutation_in_multi` scoped to member self-service and
  `require_self_service: true`; never remove operator/admin/CLI provisioning
  to make the docs true.
- Use the existing leader epoch in the coordination lease. Do not hold a DB
  transaction or row lock over provider, streaming, or file I/O.
- Use one supervisor-captured runtime handle and one retained handoff helper
  for both finite and streaming finalization drops; one pending count owns
  waiting/handoff/admission transitions.
- `CrashReconciler` remains the durable startup reconciliation authority;
  `FinalizationSupervisor::reconcile_once` must not pretend to be it.
- PostgreSQL tests require `EGGPOOL_TEST_POSTGRES_URL` and run under M013's
  explicit `--ignored` helper-filtered contract; all Rust tests run with
  `--test-threads=1`; no fixed sleeps or secrets.
- M014 status, roadmap section 12, and registry move together; M008 remains
  conditionally closed and M009 remains blocked.
