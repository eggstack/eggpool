# Public Production Milestone 8 — Pending-request convergence at high concurrency

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-8--pending-request-convergence-at-high-concurrency`
- `plans/subsystems/public-production-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 (SQLite topology preserved) and 14 (billable usage is settlement evidence).
- `plans/000-long-term-specification.md#5-performance-posture` — runtime and transport ceilings remain evidence-gated and unchanged.
- `plans/000-long-term-specification.md#6-non-goals` — no second coordinator/streaming implementation.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — records the unresolved pending-row evidence and requires attribution; no runtime or ceiling change.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` — capacity evidence gate; unchanged.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement record contract; unchanged.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite topology preserved.

Primary class: invariant

## 1. Objective

Find the root cause of the admitted requests that remain pending with active reservations at high client concurrency (the unresolved ADR-0040 finding) and repair request-lifecycle convergence so every admitted finite and streaming request reaches a terminal state, or is durably reconciled within a bounded time, across normal completion, client disconnect/cancellation, upstream failure/timeout, backpressure, finalization pressure, database busy/failure, and restart. Preserve settlement evidence and reservation/allowance correctness without changing budget semantics, runtime flavour, transport ceilings, or public protocol.

## 2. Why this milestone is ready

No accepted-decision or hard dependency blocks it. ADR-0040 identifies the observed failure and explicitly leaves it without a layer attribution; `coordinator-lifecycle` M002 closed a lossless in-process finalization supervisor while explicitly not attributing those historical pending rows. The coordinator, streaming bridge, finalization, reconciliation, reservation, and settlement owners exist and have tests/fixtures; the paced-stream qualification harness can reproduce high-concurrency traffic. The fix is an invariant repair inside existing owners. It may proceed before the PostgreSQL/porting milestones (with an interface rebase onto typed operations if those land first) and does not require PostgreSQL or multi-instance mode.

## 3. Current implementation evidence

- ADR-0040 records that at client concurrency 1,024 and 1,025, across all tested runtime/ceiling arms and the pristine baseline on a virtualized Linux guest, transcripts show 2,161 request rows with 7-35 left pending with an active reservation. Every client-visible response in those cells was HTTP `200`; the failure appears as pending request/reservation state, not a client status error. The measurement host was not the reference bare-metal host and the causal layer was not attributed.
- `plans/closure/deployment-capacity/009-status.md` and `artifacts/qualification/deployment-capacity-m009/` hold the evidence and the reproducible harness/configuration.
- `plans/closure/coordinator-lifecycle/002-status.md` records lossless waiting registration in the finalization supervisor and bounded counters, and explicitly leaves the historical pending rows' attribution unproven.
- Relevant owners include `rust/src/coordinator/publication.rs`, `endpoints.rs`, `finalization.rs`, `failure.rs`, `reconciliation.rs`, `rust/src/coordinator/streaming/` (`coordinator.rs`, `execution.rs`, `terminal.rs`, `timeout.rs`, `types.rs`, `diagnostics.rs`), `rust/src/request/`, `rust/src/user_budget.rs`, `rust/src/instance_budget.rs`, `rust/src/billing/settlement.rs`, and the finalization/reconciliation tasks in `rust/src/task_supervisor.rs` / lifecycle owners.
- `rust/src/coordinator/finalization.rs` and `rust/src/coordinator/reconciliation.rs` already contain durable finalization/reconciliation and reservation release paths, and `rust/src/user_budget.rs` owns holds/usage; `rust/src/billing/ledger.rs` owns settlement postings. Existing tests cover finite/streaming lifecycle, disconnect, cancellation, timeout, and finalization capacity, but no deterministic regression reproduces the high-concurrency pending-row state.
- The qualification harness and paced-stream fixture exist under `scripts/` and `artifacts/qualification/`; package D of `public-deployment` M008 is blocked on representative Linux hardware, but functional loopback reproduction on a Linux guest/authorized runner is available.

## 4. Invariants that must not regress

- Every admitted request eventually reaches one terminal state (completed, failed, timed-out, canceled/disconnected, or durably reconciled terminal) with no abandoned pending row or active reservation after the bounded convergence window.
- A terminal transition is atomic with its settlement and reservation/allowance disposition where the current architecture owns that transaction: no double-settle, double-release, lost settlement, lost debit/shortfall, negative balance, or stranded hold. A failed finalization must remain recoverable, not silently dropped.
- Client disconnect/cancel must stop upstream work as the current stream/execution owner defines, record the appropriate terminal outcome, and settle only incurred usage according to existing rules. Upstream timeout/backpressure uses existing cancellation semantics; no new public status/body is invented.
- Transport ceilings (1,024/1,024), `current_thread` runtime, SQLite single gate/WAL/NORMAL, streaming mpsc bridge, routing selection lock, and budget/rate semantics are unchanged. No buffering of arbitrary native streams is introduced.
- No raw prompts, bodies, credentials, cache keys, or provider secrets enter logs/diagnostics. Diagnostics are bounded counters/classifications and existing request ids.
- Tests synchronize on observable fixture boundaries (barriers, controlled upstream/stream channels, finalization state, database state, timeout channels) with bounded timeouts; no fixed millisecond sleeps or yield-count loops to guess state. SQLite tests run serial (`--test-threads=1`).
- No schema migration unless a separate accepted plan/justification; no multi-instance or PostgreSQL dependency.

## 5. Scope

### In scope

- Reproduction of the pending-row/reservation condition at client concurrency 1,024/1,025 (and boundary just beyond) using the existing paced-stream/loopback fixture and a deterministic fault-injection harness that can hold/complete/fail upstream, delay/close client reads, fill finalization capacity, and simulate database busy/failure/restart.
- End-to-end lifecycle tracing of an admitted request: admission/publication, reservation acquire, upstream submission, streaming/non-streaming completion, client disconnect/cancel, upstream error/timeout, terminal/finalization enqueue/commit, settlement posting, reservation release, reconciliation/window expiry, restart recovery. Record which transitions are missing/duplicated in the failing state.
- Root-cause fix in the owning module(s): coordinator execution/terminal/finalization/reconciliation, streaming bridge, request/state persistence operations, or budget/settlement call sequencing. Only the necessary owner changes; do not fork a parallel finalizer.
- Durable convergence guarantee with bounded reconciliation: every non-terminal pending row with an active reservation either completes or is reconciled idempotently within a defined bound after terminal event/lease expiry; counters/diagnostics expose pending/reconciliation state without secrets.
- Deterministic before/after regression tests at the failing boundary, plus targeted cancellation/disconnect/timeout/finalization-pressure/DB-failure/restart tests.
- Update documentation for the exact failure/convergence semantics if the current deep dive is incomplete.

### Explicitly out of scope

- Changing runtime flavour, transport ceilings, provider fan-in, SQLite gate, streaming bridge architecture, or HTTP timeout/retry policy.
- Changing budget/allowance rules, pricing, settlement contract, billing amounts, or payment boundary.
- Multi-instance coordination, PostgreSQL implementation, or shared task leadership (`public-production` M006/M007).
- Schema migration, new public/admin route, or new user-visible failure mode/status code.
- Re-running the full capacity qualification matrix or making a serving-envelope claim (`public-production` M009 owns scale evidence).
- Rewriting closed closure records or changing ADR-0040's negative runtime/ceiling decision; if evidence shows a ceiling change is justified, stop and propose a separate ADR.

## 6. Required production changes

- **Reproduce and instrument:** use the existing paced-stream fixture at high concurrency to reproduce pending rows with active reservations; capture request ids, timestamps, read/write counts, and state transitions via bounded secret-free diagnostics/counters. If the qualification harness cannot reproduce on the current host, build a deterministic stress/fault-injection test that drives the same concurrency/finalization pressure and record the discrepancy; do not guess a cause without evidence.
- **Attribute the cause:** trace every admitted request path through publication, execution, streaming terminal/usage observation, finalization supervisor, terminal persistence, settlement, and reservation release. Identify the exact missing/duplicated transition(s), including whether they occur on normal completion, disconnect/cancel, upstream error/timeout, finalization full/waiting, DB busy/locked, or reconciliation/restart. Document the causal evidence.
- **Fix convergence:** in the owning module(s), ensure every terminal event is either persisted atomically or durably queued for an owner that cannot lose it; ensure a request cannot be marked terminal without its settlement/reservation effect (or its durable obligation), and a pending row with an active reservation is always reachable by reconciliation. Remove any race where disconnect/cancel/backpressure or a full finalization supervisor can orphan a row or reservation. Prefer completing/atomicity over adding retries or timeouts; no blind sleeps.
- **Idempotency/state guards:** terminal/finalization/reconciliation/reservation release/settlement operations must use existing conditional state transitions/idempotency keys so a retry, simultaneous disconnect+failure, or reconciliation racing finalization produces exactly one terminal and one settlement disposition, releasing the hold once. Preserve settlement evidence for completed usage; a failed terminal write must leave enough durable state to retry while the client connection is already gone.
- **Bounded reconciliation:** verify the existing reconciliation/task lease triggers and bounds converge a stuck pending row once finalization is impossible/lost. If reconciliation's cadence or lease/window is too slow or misses this state, adjust its bounded behavior within existing config/schema (no new schema); if impossible without schema, stop and register a migration plan. Tests must observe convergence without fixed sleeps via observable expiry/state.
- **Diagnostics:** add bounded counters/log classifications if needed to detect pending-with-reservation counts, finalization failures/waits, reconciliation outcomes, and drops; no per-request content/secrets. Keep existing startup/runtime diagnostics truthful.
- **Tests:** write regression tests that fail on the baseline and pass after the fix, plus deterministic lifecycle fault-injection coverage at each transition; keep/adjust existing lifecycle tests without weakening them.
- **No scope creep:** do not change unrelated request behavior, provider transport, routing, wire codecs, public routes, or rate/budget policy. If a source fix reveals a second independent defect, record it and either address within this invariant scope if directly causing non-convergence or register a separate corrective plan.

## 7. Ordered work packages

### Work package A — Reproduce, capture, and instrument baseline

Intent: turn the ADR-0040 observation into a deterministic, inspectable failure.

Required changes:

- Run the existing paced-stream/loopback high-concurrency workload on the baseline at 1,024/1,025 client concurrency (or the closest authorized Linux runner/functional harness) and capture completed/pending-with-reservation rows, client outcomes, finalization/reconciliation counts, and bounded diagnostics.
- Add a deterministic fault-injection/loopback fixture that can reproduce the same pending/reservation condition with controlled channels/barriers and observable finalization pressure; prove it fails on the unmodified baseline (stuck pending row/active reservation).
- Confirm existing finalization/reconciliation/settlement paths and their locking/state-guard semantics by reading code/tests; record candidate causes to test, not assume.

Acceptance evidence: baseline reproduction/evidence with request state/reservation counts; a deterministic failing test or scenario records the pending state via observable boundaries with bounded wait; host/version/config recorded, no fixed sleeps.

### Work package B — Diagnose root cause and identify the owning transition

Intent: explain exactly why a request stays pending.

Required changes:

- Trace the reproduced request through publication, upstream execution/stream completion/usage, disconnect/cancel/timeout paths, finalization queue, terminal DB update, settlement, and reservation release.
- Attribute the missing/duplicated transition and conditions (normal vs abandon/cancel/backpressure/full supervisor/DB error), using targeted fault injection to prove causality (fixing/engineering the suspected transition changes the outcome).
- Record the root-cause finding in implementation/closure evidence; if multiple causes exist, list each with its own failing case.

Acceptance evidence: causal explanation backed by before/after experiment; targeted tests demonstrate each identified transition failure; no speculative attribution.

### Work package C — Implement convergence fix in owning modules

Intent: guarantee terminal/reservation convergence without changing semantics or ceilings.

Required changes:

- Modify the owning coordinator/stream/finalization/reconciliation/request-persistence code so every admitted request has a durable owner until terminal+settlement+release complete; close the gap where a terminal event/response completion/disconnect can leave the request pending or the reservation active.
- Enforce atomic/idempotent terminal+settlement+release sequencing (or durable obligation + reconciler) using existing v87 schema/operations; ensure cancel/disconnect and finalization races apply exactly once.
- Ensure reconciliation reaches any stranded pending row within its bounded window; verify lease/expiry handling and restart recovery. Add bounded counters/log events for this path; no secrets.
- Keep the streaming bridge/mpsc, current_thread runtime, transport ceilings, and budget semantics unchanged.

Acceptance evidence: deterministic failing tests now pass; cancellation/disconnect/timeout/finalization-pressure/DB-busy/restart cases converge to one terminal and one reservation release/settlement; no double-settle/debit or negative balance; counters bounded/secret-free.

### Work package D — Regression matrix, full verification, and docs

Intent: lock the invariant across lifecycle paths and document the real failure semantics.

Required changes:

- Add/maintain deterministic tests for finite and streaming completion, client disconnect before/after headers, cancellation during upstream wait/stream, upstream timeout/error, backpressure/slow client, finalization at capacity, database busy/failure at terminal write, restart/reconciliation race, and simultaneous cancel+finalize.
- Run the high-concurrency paced-stream reproduction again to confirm zero pending-with-active-reservation after the bounded window (or document exact remaining behavior if new evidence).
- Update `architecture/deep-dive-request-lifecycle.md` / `deep-dive-runtime.md` / `deep-dive-background.md` as applicable with terminal-convergence and reconciliation semantics; no new public docs claim beyond evidence.
- Run full default/no-default check, strict Clippy, full serial suite, tooling guards.

Acceptance evidence: regression matrix passes with observable-boundary synchronization/no fixed sleeps; high-concurrency reproduction shows convergence; docs updated; full verification green.

## 8. Failure, cancellation, restart, contention semantics

- **Normal completion:** terminal status, settlement/usage recording, and reservation release complete atomically or through a durable obligation that reconciliation finishes; a failure before commit leaves a recoverable pending state, not an orphaned row.
- **Client disconnect/cancellation:** the stream/execution owner observes cancellation, stops upstream work as today, records a terminal canceled/disconnected outcome, settles only incurred usage, and releases the hold once. The client already being gone cannot prevent durable finalization.
- **Upstream timeout/error/backpressure:** existing failure/timeout classification applies; terminal+settlement/release converge; backpressure cannot prevent the terminal owner from persisting once the response is abandoned.
- **Finalization pressure/full queue:** waiters remain losslessly owned (M002 behavior) and cannot deadlock with terminal persistence or reservation release; if a wait can outlive a client, reconciliation/durable queue drains it. No dropped terminal.
- **Cancellation racing finalization/reconciliation:** conditional state transition/idempotency lets exactly one owner win; the others observe terminal/no-op; no double settlement, double release, or resurrected pending row.
- **Database busy/failure at terminal write:** operation returns/records a retryable or durable pending state; reconciliation retries within bound after database recovery; no response completes with silently lost settlement evidence. Database unavailable does not erase hold ownership.
- **Restart:** committed terminal state stays; uncommitted/lost finalization is reconciled from durable pending rows/reservations; lease expiry allows a surviving/restarted owner to finish. No duplicate settlement/posting.
- **Contention:** no new lock ordering deadlock; no lock/transaction held across an upstream stream; high concurrency cannot starve reconciliation permanently. Bounded waiting and queue capacity counters remain truthful.

## 9. Compatibility and migration

- No schema migration, config leaf, public route, status code, budget policy, or settlement-contract change. Existing database files/schema v87 remain compatible.
- Fix is internal to request lifecycle/finalization/reconciliation/persistence. Existing rows pending under old behavior become reachable by the improved reconciliation path after upgrade (no data backfill required; confirm safe with existing expiry/lease semantics).
- Runtime/transport/provider behavior stays as shipped. If the fix changes internal retry/reconciliation cadence within existing bounds, document it and test.
- Rollback returns to prior code; DB schema is unchanged.

## 10. Required tests

- Deterministic baseline-failing regression test(s) reproducing the pending-row/active-reservation state at/around the high-concurrency boundary using observable channels/barriers/bounded timeouts (no fixed sleeps).
- Fault-injection tests across: finite/stream completion, disconnect before/after headers, cancel during upstream wait/stream, upstream error/timeout, slow client/backpressure, finalization supervisor at capacity, DB busy/locked/failure on terminal write, restart, cancel+finalize race, reconciliation+finalize race.
- Assertions: every admitted test request terminal; no pending row with active reservation after bound; exactly one terminal transition; exactly one settlement/posting/disposition; hold released once; no negative balance/allowance; settlement evidence preserved.
- High-concurrency reproduction using existing paced-stream harness (on an available Linux/loopback runner) at 1,024/1,025 with recorded evidence/config/commit; if representative hardware is unavailable, record functional evidence boundary honestly.
- Existing coordinator/stream/finalization/reconciliation/request/budget/billing suites remain green; full default/no-default checks, strict Clippy, serial suite, tooling guards.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
git diff --check
~~~

Run the existing paced-stream/qualification reproduction command from the recorded harness/config on an available Linux runner and record it rather than inventing a result. Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-runtime.md`, `architecture/deep-dive-background.md` (and `deep-dive-billing.md` if settlement sequencing description changes) — state the terminal-convergence invariant, owning paths, and reconciliation/restart semantics.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, closure/status on completion.
- No public HTML or operator behavior docs unless the fix exposes a new truthful diagnostic; no docs claim a new ceiling/envelope.

## 13. Acceptance criteria

- Root cause of the ADR-0040 pending-row/active-reservation observation is explained with experimental evidence; any additional contributing cause is listed.
- Every admitted finite/streaming request in deterministic tests and the reproduction converges to a terminal state with its reservation released and settlement disposition applied exactly once, including disconnect/cancel/timeout/backpressure/finalization pressure/DB failure/restart/races.
- Reconciliation bounds reach any stranded pending reservation; no pending row with an active reservation remains after the bounded convergence window; no double-settle/double-release/lost settlement/negative balance/shortfall error.
- No runtime/ceiling/streaming-bridge/routing/budget semantics/schema/config/public-route change; diagnostics secret-free and bounded.
- Baseline-failing regression tests pass after the fix; high-concurrency reproduction result recorded; full verification gates pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- the cause requires changing transport ceilings, runtime flavour, streaming bridge architecture, or routing lock (propose a separate ADR and evidence);
- convergence requires a schema migration, new durable table/column, or new config leaf (register a migration/corrective plan instead of sneaking it in);
- a fix would drop or double-record settlement/usage, change budget/pricing semantics, or release a reservation without terminal evidence;
- deterministic reproduction cannot be achieved and the high-concurrency observation cannot be attributed from available evidence (record uncertainty rather than guessing);
- a test requires fixed sleeps or weakening existing guards/closed closure records;
- new public protocol/status behavior or a secret-bearing diagnostic would be introduced.

## 15. Closure evidence required

- ADR-0040 pending-row finding root-cause analysis and attribution with before/after reproduction evidence (commit, config, host, concurrency, row/reservation counts).
- Baseline-failing regression test evidence and post-fix passing results; fault-injection matrix across all lifecycle paths and races with observable-boundary synchronization.
- Evidence of single terminal/settlement/release, reconciliation bound, and no stranded pending reservation after window; settlement correctness/evidence preserved.
- Exact commands run and results (local vs CI/host truthfully); confirmation no schema/config/runtime/ceiling/public-protocol change.
- Documentation updates and final plan status, roadmap row, registry row, closure record.

## 16. Handoff notes

Do not begin by changing timeouts, reconciliation intervals, or concurrency limits to hide the symptom. First reproduce and attribute; the pending row is durable evidence and the client seeing `200` means the completion path likely lost or delayed a terminal/finalization obligation—prove which transition. Keep one owner for terminal/finalization/settlement; use existing conditional state guards/idempotency keys and v87 schema. Do not change the paced-stream or budget semantics to make the test pass. Synchronize tests on observable channels/DB/fixture state with bounded timeouts; never use fixed sleeps. If the persistence port plans (`public-production` M003/M004/M005) land first, implement on the typed operations rather than readding raw SQL. The PostgreSQL/multi-instance plans depend on this correctness fix, but this plan itself stays single-node and backend-agnostic.
