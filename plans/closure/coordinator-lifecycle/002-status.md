# Coordinator Lifecycle Milestone 002 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/coordinator-lifecycle/002-finalization-capacity-and-never-lost-completion.md`

Source subsystem roadmap:

- `plans/subsystems/coordinator-lifecycle-roadmap.md#milestone-002--finalization-capacity-and-never-lost-completion`

Repository baseline reviewed: `71fff4a3` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `71fff4a3`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

Terminal finalization completion is never dropped because the in-process
finalization supervisor has reached job capacity. `FinalizationSupervisor::register`
is now an async lossless wait: a registration that finds the job map full
waits on a slot-release notification while a waiting guard owns its command
and claim, and enters the map only when capacity is genuinely free. The map
and admission decision still sit behind one short jobs lock with no await
held. Duplicate and incompatible outcomes are unchanged, pending requests and
active reservations are never deleted by capacity or cleanup, and no public
status code, response header, refusal vocabulary, or retry owner changed.

The `deployment-capacity` M009 pending rows remain **unattributed**: the
paced-stream comparison with `capacity_waits` and `waiting_registrations`
captured was not run. The deterministic above-capacity burst test proves the
old refuse path was reachable and the new wait path converges every request
with zero pending rows and zero active reservations, but reachability is not
proof that those historical rows were caused by the 256-job cap.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Never drop a delivered or cancelled completion because the supervisor is full | `rust/src/coordinator/finalization.rs:1820`, `rust/src/coordinator/finalization.rs:1842` | pass | `register` waits on `slot_released` with a pinned notification set up before the admission attempt; a lost wakeup cannot strand a waiter. |
| Waiting registration owns its command/claim until admitted or cancelled | `rust/src/coordinator/finalization.rs:1538`, `rust/src/coordinator/finalization.rs:1544`, `rust/src/coordinator/finalization.rs:1591` | pass | `WaitingRegistration` holds the command and claim; its `Drop` records abandonment and releases state safely. |
| One jobs lock owns duplicate, capacity, and insertion | `rust/src/coordinator/finalization.rs:1893` | pass | `admit` performs duplicate compatibility check, capacity check, and insert in one critical section. |
| Slot release wakes waiters | `rust/src/coordinator/finalization.rs:2004`, `rust/src/coordinator/finalization.rs:2017` | pass | `remove_job` calls `notify_waiters` after removing a finished job. |
| Bounded, secret-free capacity diagnostics | `rust/src/coordinator/finalization.rs:1456`, `rust/src/coordinator/finalization.rs:1460`, `rust/src/coordinator/finalization.rs:1463` | pass | Snapshot exposes `waiting_registrations`, `capacity_waits`, `abandoned_registrations`, `refused_registrations`, and `failed_jobs`; the warning is once per wave and carries no secret or per-request identifier. |
| Drain waits for waiting registrations | `rust/src/coordinator/finalization.rs:1968` | pass | `drain_with_timeout` treats pending waiters as active work and does not claim quiescence while any remain. |
| Above-capacity burst finalizes every request with zero durable leftovers | `rust/tests/coordinator_finalization.rs:1242` | pass | `above_capacity_burst_completes_without_leaking_job_entries` asserts every request converges, zero pending requests, zero active reservations, and no leaked job entries. |
| Capacity handoff and cancellation recover safely | `rust/tests/coordinator_finalization.rs:966`, `rust/tests/coordinator_finalization.rs:1070`, `rust/tests/coordinator_finalization.rs:1160` | pass | Waiting completion finalizes on handoff, a cancelled waiter releases its claim while the durable attempt remains, and drain reports waiting instead of lying about quiescence. |
| Streaming body ends before waiting for a slot; lease stays held until finalization returns | `rust/src/server/inference.rs:470`, `rust/src/server/inference.rs:472` | pass | Call sites drop the downstream sender/body before awaiting finalization; finite and compact paths keep their existing status behavior. |
| Attribution of `deployment-capacity` M009 pending rows | `rust/src/coordinator/finalization.rs:34`, Section 10 | partial | The deterministic test shows the old refusal path was reachable and capacity waits are now counted; the paced-stream comparison with counters was not run, so no cause is claimed for `deployment-capacity` M009's historical rows. |
| Remaining risk stated honestly | Section 10 | pass | The `current_thread` runtime and single SQLite gate remain unchanged and the risk statement is recorded below. |
| Full verification matrix and docs | Section 4; Section 9 | pass | Matrix green; architecture and stream-stability docs updated. |

## 3. Production implementation evidence

- `rust/src/coordinator/finalization.rs:1820`: `register` is async and waits
  when the job map is full instead of returning a capacity refusal. Before
  attempting admission it registers a pinned `Notify` future
  (`rust/src/coordinator/finalization.rs:1842`), then loops through
  `admit` and the notification so a release between check and await cannot be
  missed.
- `rust/src/coordinator/finalization.rs:1538`: `WaitingRegistration` owns
  the command and claim while parked; its `Drop` implementation records
  abandonment and releases the gauge. `admit` at
  `rust/src/coordinator/finalization.rs:1893` remains the single jobs-lock
  owner of duplicate/compatibility, capacity, and insertion.
- `remove_job` at `rust/src/coordinator/finalization.rs:2004` notifies
  waiters after removal (`:2017`). `drain_with_timeout` at
  `rust/src/coordinator/finalization.rs:1968` counts waiting registrations
  as unfinished work and reports aggregate pending work on timeout.
- `SupervisorSnapshot` (`rust/src/coordinator/finalization.rs:1456`) adds
  `waiting_registrations` (`:1460`), `capacity_waits` (`:1463`),
  `abandoned_registrations`, `refused_registrations`, and `failed_jobs`.
  `FinalizationError::class` at `rust/src/coordinator/finalization.rs:197`
  gives bounded error classification for logs; the legacy `Capacity` variant
  remains for compatibility but is no longer produced by the terminal
  registration path.
- Call-site changes: `rust/src/server/inference.rs:470` ends the downstream
  body before awaiting finalization while keeping the generation lease held
  until finalization returns; the "finalization was lost" wording was removed
  from live paths. Finite and compact paths in `rust/src/coordinator/finite.rs`,
  `rust/src/coordinator/streaming/execution.rs`, and
  `rust/src/coordinator/streaming/coordinator.rs` keep their existing
  response and error semantics.
- Tests were added in `rust/tests/coordinator_finalization.rs` and call-site
  expectations were updated in `rust/tests/coordinator_c010.rs`,
  `rust/tests/coordinator_c011.rs`, and
  `rust/tests/runtime_lifecycle_r004.rs`.

## 4. Verification executed

### Commands run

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

### Results

All required checks passed on the final working tree:

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` — exit 0.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` — exit 0.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` — exit 0; 128 test-binary result lines, 2,080 passed, 0 failed, 2 ignored (the pre-existing `dashboard_ttft_qualification` manual 10k/100k run and the Ollama-dependent `embeddings_api` test).
- `uv run ruff format --check scripts/ tests/tooling/` — exit 0; 118 files already formatted.
- `uv run ruff check scripts/ tests/tooling/` — exit 0; all checks passed.
- `uv run pyright scripts/` — exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — exit 0; 586 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py` — exit 0; `status: pass`, `docs_checked: 7`, version 0.8.3.
- `git diff --check` — exit 0; no whitespace errors.

## 5. Invariant review

- One attempt produces at most one provider submission and one client
  response: `admit` keeps duplicate compatibility and job identity; the
  existing attempt/publication tests pass.
- A response already received is never truncated or rewritten by finalization;
  no streaming body is buffered, and the streaming path drops its downstream
  sender before awaiting the slot (`rust/src/server/inference.rs:470`).
- Terminal finalization stays idempotent per request/attempt key; duplicate
  and incompatible registrations keep their existing outcomes in
  `rust/src/coordinator/finalization.rs:1893` and the existing
  `coordinator_finalization` cases.
- Pending requests and active reservations are never deleted by capacity or
  cleanup; startup reconciliation remains the convergence authority.
- New diagnostics carry no credential, prompt, raw body, header value,
  provider/account identity, or database path; counters are scalar and the
  warning is bounded.
- No new public status code, response header, refusal vocabulary, retry
  owner, or failover owner changed.
- The `current_thread` runtime, single SQLite gate, and streaming mpsc bridge
  are unchanged.

## 6. Failure and recovery review

- Duplicate delivery/idempotency: duplicate registration for the same job key
  is detected inside the one jobs lock; incompatible commands keep their
  existing behavior.
- Cancellation races: a parked waiter dropped before admission releases its
  claim without deleting the durable attempt
  (`rust/tests/coordinator_finalization.rs:1070`); the notification is
  registered before admission so a release in the same turn cannot be missed.
- Restart: waiting registrations are in-memory; startup reconciliation stays
  the durable convergence authority, and no new durable state was added.
- Partial persistence failure: finalization still uses the existing
  idempotent finalizer; a failed finalizer job is counted and logged rather
  than silently lost.
- Stale generation/lease: the streaming body task keeps its generation lease
  until finalization returns (`rust/src/server/inference.rs:472`).
- Contention/resource release: the jobs mutex is held only for the
  synchronous admission or removal critical section, never across an await;
  the semaphore/queue shape was not changed.

## 7. Migration and compatibility review

No schema migration, configuration leaf, reload classification, wire change,
response header, or status code changed. `FinalizationError::Capacity`
remains in the enum for existing callers/tests, but terminal registration no
longer emits it. The supervisor's public snapshot gains bounded scalar
counters; no downstream contract relies on their absence.

## 8. Security review

No authentication or authorization path changed. New diagnostics are scalar
counts and fixed warning text; they carry no secret, raw body, header value,
provider/account identity, or database path. The waiting state is bounded by
the existing queue/backpressure path and holds only the command/claim needed
for finalization; no unbounded buffer or new thread was introduced.

## 9. Documentation and operations

- `architecture/deep-dive-request-lifecycle.md:159` documents lossless
  completion registration at job capacity, the waiting guard, bounded
  `SupervisorSnapshot` diagnostics, and the unchanged drain/reconciliation
  boundary.
- `docs/opencode-stream-stability.md:22` explains the new
  `finalization_supervisor` saturation counters and the "waits for a slot
  instead of being refused" operator interpretation.
- `plans/registry.md` and `plans/subsystems/coordinator-lifecycle-roadmap.md`
  record closure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Attribution of the historical `deployment-capacity` M009 pending rows remains unproven. | The hypothesis that the 256-job supervisor cap caused those rows is reachable and now counted, but the paced-stream comparison capturing `capacity_waits`/`waiting_registrations` was not run; no cause is claimed. | If the `deployment-capacity` M009 evidence is revisited, rerun the paced comparison with the supervisor counters captured; that is separate from this closed lossless-completion fix. |
| low | Remaining risk: finalization still executes through the single SQLite gate on the `current_thread` runtime. | A saturated or slow store delays completion; it no longer loses or refuses completion due to job capacity, but latency can still be observed as pending work until the store catches up. | Accepted architecture boundary; keep the supervisor counters visible and monitor convergence. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. Lossless completion
at capacity is implemented and covered by deterministic above-capacity,
cancellation, handoff, and drain tests. The attribution investigation is
recorded as unproven rather than claimed.

## 12. Registry updates

`plans/registry.md` Coordinator lifecycle rows and the
`plans/subsystems/coordinator-lifecycle-roadmap.md` milestone table mark M002
closed and point at this record. No closed milestone disposition or accepted
ADR was changed.
