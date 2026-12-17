# Coordinator Lifecycle Milestone 2 — Finalization capacity and never-lost completion

Status: implemented

Repository baseline: `4571f26b` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/coordinator-lifecycle-roadmap.md#milestone-002--finalization-capacity-and-never-lost-completion`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — a committed response is accounted for once and terminal convergence is durable.
- `plans/000-long-term-specification.md#5-performance-posture` — structural runtime changes stay evidence-gated, and a streamed response is never buffered.
- `plans/001-terminology-and-domain-model.md` — terminal outcomes and finalization vocabulary.

Applicable ADRs:

- None required. The milestone changes internal terminal-job admission, completion durability, and bounded diagnostics. It adds no public status code, response header, retry or failover rule, or provider transport capability. If review finds a client-visible contract change is required, stop and re-evaluate the ADR threshold.

Primary class: invariant

## 1. Objective

A terminal completion the coordinator has accepted is never dropped because the
in-process finalization supervisor is full. Every completed finite or streaming
request reaches durable finalization on the live instance, or the instance states
that it could not and leaves durable state reconcilable; no completion is reduced
to a warning that leaves the request pending and its reservation active until
restart.

## 2. Why this milestone is ready

No hard dependency. The supervisor, the finite completion path, and the streaming
completion path exist and already share one registration point
(`rust/src/coordinator/finalization.rs`). The failure mode is visible in
code and reachable with a small capacity fixture. No ADR, migration, or
configuration leaf is required.

## 3. Current implementation evidence

- The finalization supervisor capacity is a hard-coded constant:
  `DEFAULT_SUPERVISOR_CAPACITY = 256`
  (`rust/src/coordinator/finalization.rs:24`, installed by
  `FinalizationSupervisor::with_capacity` at `:1594-1595`).
- `FinalizationSupervisor::register` rejects a new job when
  `jobs.len() >= capacity` with `FinalizationError::Capacity`
  (`rust/src/coordinator/finalization.rs:1667-1678`);
  `FinalizationError::is_permanent` classifies that as non-retryable
  (`:160-175`).
- A streaming completion registers through the supervisor in
  `rust/src/coordinator/streaming/execution.rs:618-626`:
  `parts.supervisor.register(command)?` then `handle.wait().await`.
  A registration error returns to the body task and drops
  `PendingStreamFinalizationParts`; there is no queue, retry, or fallback.
- The streaming body task in `rust/src/server/inference.rs:389-465` treats a
  `complete(...)` error as a warning and breaks:
  `"delivered-stream finalization was lost"` (`:444-450`), with
  parallel branches for the cancelled stream (`:410-430`) and the error
  envelope (`:370-380`). The durable request stays `pending` and its
  active reservation survives until startup reconciliation.
- The finite path returns `503` with `"Finalization failed"` when
  `complete(...)` fails (`rust/src/server/inference.rs:318-345`); it
  shares the same supervisor capacity gate.
- `deployment-capacity` M009 recorded that at client concurrency 1024 and
  1025 the paced-stream comparison left between 1 and 104 of 1,025 requests pending
  with active reservations, reproduced 3/3 times at 1024 on pristine baseline
  `203ec895` while 256 passed. The retained `deployment-capacity` M009 reports contain no server
  logs, so the link between that convergence failure and the 256-job cap is a
  leading hypothesis, not a proven cause. This milestone attributes it rather than
  assuming it.

## 4. Invariants that must not regress

- One attempt produces at most one provider submission and at most one client
  response, committed at most once.
- A response the client already received is never truncated or rewritten by
  finalization work; no streamed body is buffered to achieve this.
- Terminal finalization stays idempotent per request/attempt key; duplicate and
  incompatible registrations keep their current outcomes.
- Pending requests and active reservations are never deleted by a capacity or
  cleanup path; startup reconciliation stays the convergence authority.
- No credential, prompt, raw body, header value, provider/account identity, or
  database path enters new diagnostics.
- No new public status code, response header, refusal vocabulary, retry owner, or
  failover owner.
- The `current_thread` runtime, single SQLite gate, and streaming mpsc
  bridge are unchanged.

## 5. Scope

### In scope

- Lossless behavior at the supervisor boundary when job capacity is reached:
  waiting/backpressure or an equivalent bounded, lossless handoff for a terminal
  completion.
- Attribution and bounded observability for capacity pressure and lost completions.
- The finite, streaming, cancellation, error-envelope, and retained-finalization
  call sites.
- Tests that drive more simultaneous completions than the supervisor capacity.

### Explicitly out of scope

- Changing the client-facing status set, bodies, headers, or retry/failover rules.
- Bounding the per-attempt publication `tokio::spawn` path
  (`rust/src/coordinator/publication.rs:441-456`). A bounded publication
  queue needs an admission refusal vocabulary owned by another subsystem and is
  deferred.
- Changing the SQLite gate, runtime flavor, or provider transport.
- Reopening or re-measuring `deployment-capacity` M008/M006 or claiming a
  public serving envelope from a loopback or virtualised run.
- Declaring the `deployment-capacity` M009 convergence cause proven without server-side evidence.

## 6. Required production changes

- Keep job capacity owned by the supervisor. A terminal completion must not be
  discarded because the job map is at capacity. The supervisor owns the wait or
  lossless handoff so every terminal completion is eventually registered exactly
  once with compatibility and idempotency checks intact.
- A waiting registration owns the command and does not drop the completed request's
  finalization inputs. It must observe runtime shutdown and caller cancellation so
  shutdown cannot hang; a completion that cannot register before shutdown remains
  for startup reconciliation and the outcome is stated, not logged as lost.
- A caller that observes a registration or worker error must not silently discard
  it. Finite responses keep their explicit failure surface; streaming paths recover
  through the supervisor contract or surface a non-dropping outcome that keeps the
  durable state reconcilable and observable.
- Record bounded, secret-free diagnostics for supervisor occupancy, capacity
  refusals, and any terminal completion that could not finish on the live instance
  (for example scalar counters on the existing runtime status surface and one
  rate-limited structured event with bounded fields). Never include request
  identifiers, provider or account names, bodies, or raw error strings.
- A test must show that a burst of more concurrent completions than the capacity
  completes and converges with zero pending requests and zero active reservations
  on a live instance.

## 7. Ordered work packages

### Work package A — Reproduce and attribute the completion burst

Intent: establish whether concurrent stream completions beyond the supervisor
capacity reach `FinalizationError::Capacity` and leave pending rows at
baseline.

Required changes:

- Add a focused fixture in `rust/tests/coordinator_finalization.rs` and/or a
  unit test in `rust/src/coordinator/finalization.rs` that holds more than
  the configured capacity of terminal jobs, proves the capacity path is reachable,
  and proves the resulting durable state. Synchronize on an observable barrier or
  fixture boundary, never on fixed sleeps.
- Add the bounded diagnostics above before changing behavior so a c1024-class run
  can attribute its pending rows from the server side.
- Run the existing paced-stream comparison fixture where available, or state
  truthfully that the attribution run was not performed on representative hardware.

Acceptance evidence: a deterministic test that fails on the baseline capacity path
(pending row and reservation with the job map at capacity) and passes once the path
is lossless; the recorded attribution result, or an explicit not-attributed
statement naming the next concrete evidence step.

### Work package B — Lossless terminal registration

Intent: no terminal completion is dropped at capacity.

Required changes:

- Change `FinalizationSupervisor::register`, its completion entry point,
  and the finite and streaming call sites so capacity produces waiting/backpressure
  or a bounded lossless handoff instead of a dropped completion. Preserve
  duplicate-key, incompatible-command, permanent-error, and retry semantics.
- Ensure a cancellation or shutdown while waiting releases cleanly; the durable row
  then remains for startup reconciliation and is never partially deleted.
- Remove or reshape the log-and-drop branches in `rust/src/server/inference.rs`
  so a live instance cannot keep serving while describing a completion as lost.

Acceptance evidence: finite, delivered-stream, cancelled-stream, and error-envelope
tests covering capacity reached, concurrent completions, duplicate registration, and
shutdown while waiting.

### Work package C — Capacity basis, observability, and guards

Intent: make the capacity and its pressure observable and justified.

Required changes:

- State the capacity's basis beside the constant; if the value changes, justify it
  from the burst test and the 1,024 in-flight ceiling rather than intuition. A
  configuration leaf is not required; if one appears necessary, stop and report
  because it expands the config surface.
- Expose the bounded diagnostics and assert them in tests.
- Prove the job map is cleaned after completion so repeated waves above capacity do
  not leak entries.

Acceptance evidence: tests showing repeated waves above capacity sustain completion
without leaking job entries; diagnostics move as expected; documentation updated.

## 8. Failure, cancellation, restart, contention semantics

- Contention: when jobs fill the supervisor, a completion waits instead of failing.
  Completion latency can grow while finalization transactions serialize on the one
  SQLite gate. The response body is already finished; waiting holds only the body
  task's completion work, never an open stream.
- Cancellation: a client disconnect completes the stream as `Cancelled`;
  that completion uses the same lossless path and must not strand the reservation.
- Shutdown: the process does not wait forever for new finalization; requests not
  finalized before shutdown stay `pending` and reserved, converged by
  startup reconciliation exactly as today.
- Restart: no new durable table or recovery rule.
- Duplicate delivery: idempotency per `(request id, attempt)` and the
  compatibility check are unchanged; a duplicate registration observes the existing
  job or handle.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, or public API/HTTP change.
`FinalizationError::Capacity` may remain a typed error for other callers,
but no terminal completion path may end by ignoring it. Existing durable statuses,
reconciliation predicates, and response shapes are unchanged.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test coordinator_boundaries -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 -- --test-threads=1`
- Focused unit tests in `rust/src/coordinator/finalization.rs` for the capacity
  boundary, a burst above capacity, incompatible commands, and cancellation or
  shutdown while waiting, synchronized on a fixture boundary.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `plans/subsystems/coordinator-lifecycle-roadmap.md` — the milestone body
  and status table at closure, including the attribution result.
- `architecture/deep-dive-request-lifecycle.md` (or the coordinator
  architecture section that owns finalization) — state the lossless completion
  boundary and its bounded diagnostics.
- `docs/deployment.md` — only if an operator-visible statement about
  finalization saturation is added; keep secrets and per-request identifiers out.

## 13. Acceptance criteria

- A burst of more simultaneous terminal completions than the supervisor capacity
  finalizes every request on the live instance: zero `pending` requests and
  zero active reservations remain afterward, absent an independently injected crash.
- No live-instance path logs and discards a delivered or cancelled stream's
  completion because the supervisor is full.
- Capacity pressure is observable through bounded, secret-free diagnostics.
- Finite response semantics, duplicate/idempotency behavior, and startup
  reconciliation are unchanged.
- Default and `--no-default-features` checks, strict Clippy, and the serial
  workspace suite are green.
- The closure record states the attribution result and anything not verified.

## 14. Stop conditions

Stop and report rather than improvise when:

- the fix requires a new public status, body, header, or retry/failover rule;
- lossless completion would buffer a streamed response or hold the SQLite gate
  longer than the finalization transaction already does;
- attribution points to another owner (for example the SQLite gate, publication, or
  transport) — record the evidence and hand it to that owner;
- a configuration leaf or migration appears necessary;
- representative-hardware evidence is unavailable and a claim would depend on it.

## 15. Closure evidence required

- The attribution result: what caused the `deployment-capacity` M009 pending rows, or that it remains
  unattributed and why.
- The above-capacity completion-burst test output and durable-state assertion.
- Focused coordinator targets and the full serial workspace suite results.
- The updated architecture and deployment documentation references.
- An honest remaining-risk statement about the `current_thread` reactor and
  the single SQLite gate.

## 16. Handoff notes

The `FinalizationSupervisor` jobs map sits behind a std mutex and workers are
spawned per job; never hold the jobs mutex across awaits. The streaming body task
owns a generation lease; waiting for a slot must not extend the response stream or
release the lease before finalization completes. Rust tests run serially
(`--test-threads=1`). Never stage the dirty submodule. Preserve the
pending/active-reservation never-delete rules and keep closure claims to what was
actually verified.
