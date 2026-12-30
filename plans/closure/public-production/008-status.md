# Public Production Milestone 008 — Closure Status

Status: conditionally closed

Source implementation plan:

- `plans/implementation/public-production/008-pending-request-convergence-at-high-concurrency.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-8--pending-request-convergence-at-high-concurrency`

Repository baseline reviewed: `9bce434b` (implementation committed as `5956b74d`)

Implementation commits or pull requests:

- `5956b74d` — re-drive a cancelled waiting finalization completion to convergence, keep the re-drive visible to snapshot and drain across the handoff, and add the baseline-failing regression test plus the lifecycle/runtime documentation update.

## 1. Executive finding

The pending-request/active-reservation state is now explained by a concrete
ownership gap in `FinalizationSupervisor`. A terminal completion accepted by
the supervisor owns its durable obligation. When the 256-job map is full, a
second completion waits for a job slot while `WaitingRegistration` holds its
command and `SelectionClaim`. On the baseline, if the waiting caller stopped
waiting (request future cancellation, stream/body task cancellation, disconnect,
or shutdown), `WaitingRegistration::drop` released the process-local claim
and dropped the command without terminalizing the request or releasing the
durable reservation. The durable `requests` row stayed `pending` and the
`reservations` row stayed `active` until the next process startup ran the
reconciler. At client concurrency 1,024/1,025 the supervisor capacity of 256
is exceeded, so the baseline has a reachable path with exactly the recorded
shape (HTTP 200 responses, 7-35 pending rows with active reservations).

The fix keeps ownership: a cancelled registration re-drives the same command
through the supervisor on the live runtime, and a `RedriveGuard` keeps the
re-drive counted in `waiting_registrations` from the drop until it is again
waiting, admitted, or refused. The request now reaches one terminal state and
its reservation releases once through the existing conditional finalizer. A
baseline run of the new regression test timed out waiting for re-entry; with
the fix the request reaches `completed`, the account active count returns to
zero, and the claim's release reports `AlreadyTransitioned`.

The historical `deployment-capacity` M009 rows are consistent with this path,
but the paced-stream 1,024/1,025 reproduction was not executed on this host:
the qualification runner requires Linux/procfs and an ordinary-server or SBC
environment, while this session runs on macOS arm64. Accordingly this record
is **conditionally closed**: the production convergence fix and deterministic
regression matrix are complete, and the named external Linux reproduction and
exact historical attribution remain the condition.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Reproduce the pending-row/active-reservation state deterministically | `rust/tests/coordinator_finalization.rs` `cancelled_waiting_registration_is_redriven_to_convergence`; baseline run timed out waiting for re-entry | pass | Observable supervisor barriers and counters with 5s bounded timeouts, no fixed sleeps; baseline failure observed before the fix. |
| Attribute the owning transition | `rust/src/coordinator/finalization.rs` `WaitingRegistration::drop` baseline path vs `RedriveGuard` + `register_inner` after fix | pass | The accepted command's durable obligation was dropped after capacity-wait cancellation; the fix re-drives it instead. |
| Every accepted terminal completion reaches one terminal state and one reservation release | `coordinator_finalization`, `coordinator_c008`, `coordinator_c010`, full serial suite | pass | New regression asserts `completed`, active count 0, and `ClaimTransition::AlreadyTransitioned`; existing finite/stream cancellation, timeout, backpressure, finalization-handoff, and restart suites pass. |
| Cancellation before/after headers, during upstream wait/stream, upstream error/timeout, backpressure | `rust/tests/coordinator_c008.rs` (34 tests), `coordinator_c010.rs` (20 tests) | pass | Existing streaming lifecycle suite covers all listed paths and remains green. |
| Finalization at capacity and above-capacity bursts | `rust/tests/coordinator_finalization.rs` capacity handoff, above-capacity burst, drain-visibility, redrive tests | pass | Waiting and re-driven completions stay visible to `drain_with_timeout`; no job leakage. |
| Database busy/failure at terminal write remains recoverable | `rust/tests/coordinator_c010.rs` `finalizer_faults_leave_valid_durable_state_for_reconciliation`; full suite | pass | Bounded finalizer retries then durable row + active reservation remain; startup `CrashReconciler::reconcile_once` converges them without replay or double-charge. Live DB failure beyond the retry window waits for restart (see Section 10). |
| Cancel + finalize and reconciliation races stay idempotent | `coordinator_c010` concurrent/reconciliation idempotency tests; `coordinator_c011` duplicate/conflict/capacity tests in full suite | pass | Existing conditional updates and duplicate job ownership prevent double terminal, double release, or double settlement. |
| No runtime/ceiling/streaming-bridge/routing/budget/schema/config/public-protocol change | `git show --stat 5956b74d`; docs; full gates | pass | Only `coordinator/finalization.rs`, its regression test, and two architecture docs changed; no migration, config leaf, route, or public status change. |
| Bounded, secret-free diagnostics | `SupervisorSnapshot` counters incl. `waiting_registrations` covering re-drive handoff; structured warning scalar-only | pass | No request id, provider/account name, body, credential, path, or raw error text added. |
| High-concurrency paced-stream reproduction at 1,024/1,025 | qualification harness not run on macOS host | not run | Condition of conditional closure; deterministic regression substitutes for functional proof only. |
| Documentation updates and closure/registry/roadmap | `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-runtime.md`, this record, roadmap and registry | pass | See Sections 9, 11, 12. |

## 3. Production implementation evidence

- `rust/src/coordinator/finalization.rs`:
  - `WaitingRegistration` owns its command until admission and now holds an
    optional `RedriveGuard`.
  - On `Drop`, a cancelled waiting registration records one
    `abandoned_registrations` count and spawns the supervisor's private
    `register_inner(command, Some(redrive))` so the same command re-enters
    admission or waits for a slot on the live instance. If no Tokio runtime
    context exists, it releases the selection claim once and leaves the durable
    attempt for startup reconciliation, logging that boundary.
  - `RedriveGuard` owns an `Arc<SupervisorInner>` and decrements the new
    `redriving` counter on drop. `begin_waiting` increments the waiting
    gauge before dropping the guard so the command is never invisible; `take`
    and `refuse` drop the guard as the job is admitted or the refusal is
    recorded.
  - `SupervisorSnapshot::waiting_registrations` reports
    `waiting + redriving`, so `drain_with_timeout` never reports quiescence
    across the cancellation-to-redrive handoff.
  - A re-driven registration that finds an existing job for its key reuses the
    existing job handle; the owner releases the shared claim exactly once.
- `rust/tests/coordinator_finalization.rs`:
  - `cancelled_waiting_registration_is_redriven_to_convergence` replaces the
    old test that expected abandonment; it proves the baseline-failing
    ownership gap, the re-drive wait count and `capacity_waits` increment,
    continued visibility to drain, terminal convergence, active-count release,
    and one-time claim release.
- Existing finite and streaming completion paths (`coordinator/finite.rs`
  `PendingFinalization`, `coordinator/streaming/execution.rs`
  `PendingStreamFinalization`) both complete through
  `FinalizationSupervisor::register`, so they inherit the re-drive guarantee;
  the streaming body path still ends the client body before awaiting the
  finalization slot (`server/inference.rs`).

## 4. Verification executed

### Commands run

```bash
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization --test coordinator_c008 --test coordinator_c010 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization cancelled_waiting_registration_is_redriven_to_convergence -- --test-threads=1 --nocapture
cargo fmt --manifest-path rust/Cargo.toml --all
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
git diff --check
```

### Results

- Baseline regression before the fix: `cargo test ... cancelled_waiting_registration_is_redriven_to_convergence` failed at the re-entry wait (`Elapsed(()) `); the old implementation was shown to abandon the accepted completion.
- After the fix: the same focused test passed (1 passed).
- `coordinator_finalization`: 15 passed, 0 failed.
- `coordinator_c008`: 34 passed, 0 failed.
- `coordinator_c010`: 20 passed, 0 failed.
- `cargo fmt ... --all`: exit 0.
- strict default Clippy: exit 0.
- no-default `cargo check` and strict Clippy: exit 0.
- full workspace serial suite: exit 0; all targets passed, with the two pre-existing ignored tests (the manual `dashboard_ttft_qualification` run and the Ollama-dependent `embeddings_api`).
- `ruff format --check`: exit 0 (118 files formatted); `ruff check`: exit 0.
- `pyright scripts/`: exit 0 (0 errors).
- `validate_release_docs.py`: exit 0 (`status: pass`, `docs_checked: 7`, version 0.8.3).
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: exit 0; 593 passed, 1 skipped (including the planning status/identifier/closure-record guards).
- `git diff --check`: exit 0.

## 5. Invariant review

- Every admitted finite or streaming request reaches one terminal state with
  one settlement and reservation disposition: cancellation re-drives into the
  same supervisor and finalizer; the new regression and existing suites pass.
- No double settle, double release, lost settlement, negative balance, or
  stranded hold: the fix preserves the existing conditional finalizer
  transaction and `SelectionClaim` idempotency; one command owns the write and
  the claim reports `AlreadyTransitioned` on duplicate release.
- Transport ceilings (1,024/1,024), `current_thread` runtime, SQLite single
  gate/WAL/NORMAL, streaming mpsc bridge, routing selection lock, and budget
  and rate semantics are unchanged.
- No raw prompts, bodies, credentials, cache keys, or provider secrets enter
  logs or diagnostics; new counters are scalar and the warning is fixed text.
- Tests synchronize on observable barriers, counters, and database state with
  bounded timeouts; no fixed sleeps or yield-count guesses were added.
- No schema migration, new configuration leaf, public route, or public status
  code was introduced; no new scheduler task or reconciliation cadence was added.

## 6. Failure and recovery review

- **Normal completion:** the finalizer commits terminal status, settlement, and
  reservation release in the existing transaction; duplicate commands converge
  idempotently.
- **Client disconnect/cancellation:** a waiting registration cancelled before
  admission re-drives its command; the streaming and finite owners still record
  the appropriate interrupted/cancelled outcome and settle observed usage once.
  Cancellation after admission is harmless because the spawned job owns the
  command.
- **Upstream timeout/error/backpressure:** existing classification and cleanup
  paths are unchanged; the streaming body is dropped before awaiting the slot,
  so backpressure cannot hold the client stream open.
- **Finalization capacity/full queue:** waiters and re-driven commands both
  count in `waiting_registrations`; a burst above capacity drains
  losslessly, and drain does not claim quiescence across the handoff.
- **Cancellation racing finalization/reconciliation:** job admission and
  duplicate detection stay under the single jobs lock; the durable finalizer
  uses conditional transitions, so exactly one owner wins and others observe
  terminal/no-op.
- **Database busy/failure at terminal write:** the bounded retry loop runs
  three attempts; a persistent failure leaves the durable pending row and
  active reservation, records the bounded failure counter, and startup
  `CrashReconciler` converges them (500 rows per table per pass, up to 1024
  startup passes) without replay or double-charge. No live periodic
  reconciliation exists (recorded in Section 10).
- **Restart:** committed terminal state stays; startup reconciliation remains
  the durable convergence authority and no supervisor state is resurrected.
- **Contention:** the jobs lock stays synchronous and never spans an await;
  no new lock ordering or unbounded buffer was introduced.

## 7. Migration and compatibility review

No schema migration, configuration leaf, reload classification, wire change,
response header, or public status code changed. Schema v87 and migrations
v1-v87 are untouched. The supervisor's public snapshot keeps its existing
fields and semantics, with `waiting_registrations` now including the
cancellation-to-redrive handoff; no durable state or backfill is required.
Rollback is the reverse code change and the database file is untouched.

## 8. Security review

No authentication, authorization, or audit behavior changed. The new counters
and warning carry no request identifier, provider or account name, body,
credential, database path, or raw error text. The re-drive path holds only the
same accepted command/claim already held by the waiting registration; no new
network, input, or persistence surface was added.

## 9. Documentation and operations

- `architecture/deep-dive-request-lifecycle.md` now states the re-drive
  guarantee, the handoff visibility in `waiting_registrations`, the single
  terminal/settlement` invariant, and the bounded retry/startup reconciliation
  boundary.
- `architecture/deep-dive-runtime.md` states that a cancelled finalization
  waiter is re-driven within the live process and that no new scheduler task or
  reconciliation cadence was added.
- No operator-facing document, public page, or configuration template changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The paced-stream qualification reproduction at client concurrency 1,024/1,025 was not run because the harness requires a Linux ordinary-server/SBC host and this session is macOS arm64. | The deterministic baseline-failing regression proves the ownership gap is reachable at supervisor capacity and the fix converges it, and the historical rows match the path's shape, but exact attribution of the ADR-0040 rows remains an inference rather than a reproduced host measurement. | On an available Linux runner, run the recorded paced-stream grid at 1,024/1,025 with `capacity_waits` and `abandoned_registrations` captured and record zero pending active reservations after the bounded window. |
| low | A live finalization write that still fails after the three bounded retries leaves the durable pending row and active reservation for startup reconciliation; there is no periodic live reconciler and no blind infinite retry was added. | A database outage longer than the retry window delays convergence until restart; no row or settlement is silently lost, and no double-charge path exists. | If live convergence through a prolonged database outage is required, register a separate plan for bounded live reconciliation or retry ownership; this record does not add a scheduler task or schema. |

No critical or high finding is open.

## 11. Roadmap disposition

Milestone 008 is conditionally closed: the production convergence fix and the
deterministic lifecycle regression matrix are complete and verified, and the
only remaining condition is the named Linux paced-stream reproduction and
exact historical attribution recorded in Section 10. It does not block
`public-production` M002. `public-production` M009 remains blocked on
`public-production` M007 and the representative Linux/PostgreSQL operational
evidence.

## 12. Registry updates

Applied in the same commit as this record:
`plans/registry.md` records `public-production` M008 as implemented and
conditionally closed with this record's path, moves its detailed row out of the
ready disposition, and adds the M008 row to the recently-closed table;
`plans/implementation/public-production/008-pending-request-convergence-at-high-concurrency.md`
moves its status from `ready` to `implemented`;
`plans/subsystems/public-production-roadmap.md` moves the M008 row to
`conditionally closed` with this record's path and records the remaining
condition.
