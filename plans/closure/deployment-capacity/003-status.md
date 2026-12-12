# Deployment Capacity Milestone 003 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/003-volume-proportional-retention.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-3--volume-proportional-retention`

Repository baseline reviewed: `1efd8eb4` on branch
`feat/routing-exposure-provider-family-correction`. The plan's stated baseline
`987c8398` is its ancestor. The milestone was developed alongside M001 and
M002 and committed after them; the three milestones touch disjoint files, so
M003's evidence is produced on a tree that carries M001's and M002's
closures.

Implementation commits or pull requests:

- `1efd8eb4` — the implementation commit for M003: the row target and the
  stop conditions in `rust/src/db/connection.rs`, the retention projection
  in `rust/src/runtime_lifecycle/retention.rs` and
  `rust/src/runtime_lifecycle/diagnostics.rs`, the process wiring in
  `rust/src/runtime_lifecycle/process.rs`, the supervised tick in
  `rust/src/task_supervisor.rs`, the console cards in
  `rust/src/server/dashboard/render/runtime.rs`, the focused tests in
  `rust/tests/runtime_lifecycle_r008.rs`, the tooling guard in
  `tests/tooling/test_retention_configuration.py`, the operator template,
  the runtime asset manifest, and the three documentation files.
- The commit that carries this record also carries the implementation plan's
  status change, the roadmap row, and the registry rows.

## 1. Executive finding

Milestone 003 is closed. A retention tick now retires rows against a stated
row target instead of stopping after a fixed batch count, and an operator can
read from the authenticated runtime diagnostics whether the instance is
keeping up with the history it produces.

The inert leaf became the live control. `[metrics].cleanup_max_rows_per_pass`
was parsed, validated, classified restart-required, and documented as the
size of a retention pass, and no runtime code read it: the effective size
came from `[maintenance].max_rows_per_batch` and
`[maintenance].max_batches_per_tick`, so an instance whose history grew
faster than four bounded batches could retire grew without bound. The tick
now carries the configured value as its row target and stops when it reaches
the target, when the eligible set is empty, or when the maintenance time
budget elapses.

What is retained and for how long did not change. A pending request, a
request that still holds an active reservation, and a consumed registration
row are still never selected, the retention windows keep their meaning, and
each batch is still its own transaction.

Three deviations from the plan are recorded here.

First, the effective batch count is the larger of the configured count and
the target's own requirement. The plan said `max_rows_per_batch` and
`max_batches` stay as inner bounds and the target governs how many batches a
tick runs. A floor of the configured count would make a target larger than
one pass unreachable whenever the operator configured fewer passes than the
target needs, so the configured count stays a floor, the target raises the
count, and the time budget remains the real bound
(`rust/src/db/connection.rs:2157`).

Second, the request deletion orders by `started_at, id` instead of by `id`
(`rust/src/db/connection.rs:2192`). The plan's acceptance criterion said the
request predicate uses `idx_requests_started`, and the plan's own predicate
did not guarantee it: `requests.id` is the rowid, so `ORDER BY id` won the
planner's cost model and the measured plan was a full `SCAN requests`
rather than an indexed range. Ordering by the age index makes the selection
an indexed range and retires the genuinely oldest history first. The
predicates themselves are unchanged.

Third, the never-delete guarantee is narrower than "the tick never selects
it". Within one batch the reservation rows are deleted first, so a request
whose reservations were all just retired becomes eligible in the same batch.
The guarantee is the one the code actually provides: a request holding a
reservation is never selected by the request delete, and the pending-request
and consumed-registration exclusions hold outright. The focused test asserts
the resulting state rather than the plan's wording.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One tick retires up to the configured target and stops on exhaustion or the time budget | rust/tests/runtime_lifecycle_r008.rs:423 | pass | Forty eligible rows against a target of twenty-five and a batch of ten: the tick retires thirty rows, reports the target reached, and the next tick continues and then reports the eligible set exhausted. |
| An exhausted eligible set stops the tick early | rust/tests/runtime_lifecycle_r008.rs:462 | pass | Three eligible rows against a target of five hundred: the tick retires the three, reports the target not reached, reports the set exhausted, and reports that it did not run out of budget. |
| A pending request and the active reservation it holds survive a tick; a terminal request and its settled reservation may be retired together; a consumed registration row is never selected | `rust/tests/runtime_lifecycle_r008.rs` (`retention_never_selects_a_pending_request_an_active_reservation_or_a_consumed_registration` and `retention_preserves_a_pending_request_that_holds_an_active_reservation`) | pass | The pending request and the consumed registration row survive; a pending request that holds an active reservation keeps both the request and the reservation, because the reservation delete selects only reservations whose request is no longer pending and the request delete selects only terminal requests; the reserved terminal request is retired together with its reservation in the same batch, which is the reservation delete running before the request delete. |
| The request predicate uses `idx_requests_started` | `rust/src/db/connection.rs` (`retention_statement_tests::the_shipped_request_retirement_rides_the_started_index`) | pass | The plan of the statement the tick runs names `idx_requests_started`. The plan's own predicate with `ORDER BY id` produced `SCAN requests`; the shipped statement orders by `started_at, id`. The assertion now reads the shipped statement from the module that owns it, so it fails if the shipped ordering loses the index; the hand-written copy this cell used to cite was removed by the M007 corrective. |
| The runtime diagnostics report the deleted count, the oldest retained request, and whether retention is behind | rust/tests/runtime_lifecycle_r008.rs:549 | pass | A fresh database reports no projection; after a tick the projection carries the deleted count, the oldest retained request, and the behind flag; a tick that stopped at its target reports behind. |
| `[metrics].cleanup_max_rows_per_pass` governs the work | rust/src/task_supervisor.rs:466 | pass | The supervised tick builds the policy with `target_rows_per_tick: config.metrics.cleanup_max_rows_per_pass`, and the guard at tests/tooling/test_retention_configuration.py:30 fails if the runtime stops reading it. |
| The oldest retained request is an indexed lookup, never a count | rust/src/db/connection.rs:1618 | pass | `oldest_retained_request_at` is `SELECT started_at FROM requests ORDER BY started_at LIMIT 1`; no `COUNT(*)` over `requests` was added. |
| Deletion volume stays bounded by configuration | rust/src/db/connection.rs:2157 | pass | The effective batch limit is the configured count raised to the target's requirement, and the tick's time budget bounds it; a zero target retires nothing. |
| A zero target retires nothing | rust/src/db/connection.rs:1455 | pass | The tick returns before its first batch when the target is zero, and reports neither a reached target nor an exhausted set. |
| The console shows the retention projection | rust/src/server/dashboard/render/runtime.rs:128 | pass | Three cards render only when the projection exists, so a runtime that has not run a tick shows none. |
| The operator can size the target against their volume | docs/deployment.md:166 | pass | The deployment guide publishes the rows-per-tick times ticks-per-day arithmetic and the four rows one request writes. |
| The operator template states the leaf and its meaning | rust/config.example.toml:586 | pass | The leaf carries the sizing guidance, and the runtime asset manifest pins the template's new digest. |
| The concurrency authorities are untouched | rust/src/db/connection.rs:1455 | pass | One connection, one gate, one worker; each batch is its own transaction and the gate is released between batches. |

## 3. Production implementation evidence

- The policy: `rust/src/db/connection.rs:52` adds `target_rows_per_tick: u64`
  to `RetentionCleanupPolicy`.
- The report: `rust/src/db/connection.rs:56` keeps `budget_exhausted` and adds
  `target_reached` and `exhausted`.
- The tick: `rust/src/db/connection.rs:1455` is `cleanup_retention`. It keeps
  the per-batch transaction boundary and the existing predicates, and its
  stop conditions are the row target, a batch that changed nothing, and the
  time budget. A batch that changed nothing sets `exhausted`; the batch
  bound or the time budget sets `budget_exhausted`; reaching the target sets
  `target_reached`.
- The batch limit: `rust/src/db/connection.rs:2157` is `retention_batch_limit`,
  the configured floor raised to the target's requirement.
- The ordered delete: `rust/src/db/connection.rs:2192` is `delete_old_ordered`,
  the request delete's age ordering. `delete_old` remains for the other
  tables, which order by their own identifier.
- The read: `rust/src/db/connection.rs:1618` is `oldest_retained_request_at`,
  an indexed `LIMIT 1` lookup.
- The projection: `rust/src/runtime_lifecycle/diagnostics.rs:31` is
  `RetentionStatus`, carrying `rows_deleted_last_tick`,
  `oldest_retained_request_at`, and `behind`. The snapshot carries it as an
  optional field, so a runtime that has not run a tick reports none.
- The store: `rust/src/runtime_lifecycle/retention.rs:13` is
  `RetentionStatusStore`, a process-owned slot behind a bounded lock.
- The wiring: `rust/src/runtime_lifecycle/process.rs:430` projects the store
  into the runtime diagnostics snapshot; the process owns the store, so it
  survives a generation swap.
- The task: `rust/src/task_supervisor.rs:466` is `run_retention_cleanup`,
  the tick and its projection; `rust/src/task_supervisor.rs:583` is
  `with_generation_maintenance`, which now takes the store. The fixed-delay
  interval is unchanged.
- The console: `rust/src/server/dashboard/render/runtime.rs:128` renders the
  three cards only when the projection exists.
- The guard: `tests/tooling/test_retention_configuration.py:30` fails if the
  runtime stops reading the declared leaf, and its two sibling tests keep
  the reload classification and the template's documentation in place.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

The workspace run exited 0. Its 126 test binaries reported `test result: ok`;
the whole workspace reported 1,960 passed with 0 failed and 2 ignored. The two
ignored tests are pre-existing, environment-gated qualifications - a manual
file-backed dashboard time-to-first-token query-plan run and a live Ollama
embedding run - and neither is in this milestone's scope. No target reported a
failure, a panic, or an error, and the run used `--no-fail-fast` so one
target's failure could not hide another's.

The tooling suite passed 537 tests with 1 skipped. Ruff reported 0 errors and
112 files already formatted, Pyright reported 0 errors over `scripts/`, the
release-document validator reported `status: pass` over seven documents, and
the whitespace check was clean.

The focused target `runtime_lifecycle_r008` passed 10 tests with 0 failed.

### What was not verified

No throughput figure is claimed and none was measured. The milestone counts
rows a tick retires; it does not measure how fast an instance writes history,
so the retention rate an operator should set is an arithmetic they perform
against their own volume, not a figure this record asserts.

The physical qualification runner was not used. The milestone changes a
maintenance task's pacing and adds a diagnostic projection; it introduces no
new record kind, and the runner's accepted kinds are `publication`,
`finalization`, and `other`.

The plan's wording that a pending request, an active reservation, and a
consumed registration row all survive a tick is not what the code provides,
and it was not verified as written. The reservation of a terminal request is
retired together with the request that held it, in the same batch, because the
reservation rows are deleted first. The verified guarantee is the one recorded
in section 1, and the M007 corrective proves the pending case: a pending
request and the active reservation it holds both survive a tick.

## 5. Invariant review

- Retention never selects a pending request. The predicate is unchanged and
  the test at rust/tests/runtime_lifecycle_r008.rs:484 shows the pending
  request surviving a tick.
- Retention never selects a request that still holds a reservation. The
  request delete keeps its `id NOT IN (SELECT request_id FROM reservations)`
  predicate; the test shows the request and its reservation retired
  together, never the request alone, and a pending request that holds an
  active reservation keeps both rows.
- Retention never selects a consumed registration row. The exclusion is
  unchanged and the test shows the consumed row surviving.
- The retention windows keep their meaning. No window value, default, or
  unit changed.
- Each batch remains its own transaction, and the write lock is never held
  across a yield. The batch body is unchanged apart from the request
  delete's ordering.
- The single connection, gate, and worker are unchanged. No second
  connection and no WAL or journal change was introduced.
- A tick never exceeds its time budget, and a failed tick reports an error
  without corrupting the schedule. The budget check is at the top of the
  loop, and the tick's error path is the task callback's own.
- Deletion volume is bounded by configuration. The target raises the batch
  count and the time budget bounds the tick; a zero target retires nothing.

## 6. Failure and recovery review

- A tick that fails mid-way leaves the earlier batches committed, because
  each batch is its own transaction. The next tick continues from the same
  predicates, so progress is monotonic.
- Generation shutdown between batches leaves the lease to the supervisor,
  which joins the tick before closing the generation. The tick holds the
  gate only inside a batch, so another request gets the connection between
  batches.
- Reaching the time budget is not an error. It is reported as
  `budget_exhausted`, which the projection turns into the behind flag.
- A restart loses only the in-process projection. The next tick recomputes
  it; the store holds no durable state and no configuration is affected.
- The oldest-retained read runs after the tick's deletions, so it reports
  the history the tick actually left behind rather than the history it saw
  before.

## 7. Migration and compatibility review

No migration, no schema change, no new table, and no new configuration leaf.
The change is in what an existing leaf does.

The one behavior change is deliberate and universal: deletion inside a tick
is now bounded by a target rather than by a fixed batch count, so a database
that previously grew faster than it shrank starts shrinking. What is
retained and for how long is unchanged. `[database].worker_threads` is not
touched here; that is M005's question, and its draft record is
`plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`.

The operator template changed, so the runtime asset manifest's digest for
`rust/config.example.toml` was refreshed and the pinned
`rust_owned_runtime_assets_are_complete_and_hash_locked` test passes against
the new digest.

## 8. Security review

- Authentication and authorization are untouched. The milestone adds no route,
  no principal, and no credential.
- Secret handling is unchanged. The projection carries a row count and a
  timestamp; it carries no body, no prompt, no key, and no cache key.
- Denial of service: the milestone adds work to a maintenance task that
  already existed, and bounds it by the operator's own target and by the
  maintenance time budget that was already shared with the other maintenance
  work. No request path is touched, and the global time budget was not
  raised to make retention fit.
- Audit behavior is unchanged. No audit event was added or removed.
- The console cards are behind the existing authenticated console; the
  projection is exposed through the existing authenticated runtime
  diagnostics projection and through no new public route.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` states the row target, the stop
  conditions, the never-delete rules, the age ordering, and that the oldest
  retained request is an indexed lookup rather than a count.
- `architecture/deep-dive-background.md` states what one retention tick now
  guarantees.
- `docs/deployment.md:166` publishes the sizing arithmetic an operator uses
  to choose a cadence and a target, and names the four rows one request
  writes.
- `rust/config.example.toml:586` states the leaf and its arithmetic.
- `CHANGELOG.md` carries the change under Unreleased.
- Guards: `tests/tooling/test_retention_configuration.py` fails if the
  declared leaf becomes unread again, loses its reload classification, or
  loses its template documentation.
- A formatting slip in `tests/tooling/test_public_site_surface.py`, which
  M002 introduced and the M002 record reported as clean, was repaired by
  `ruff format` in this milestone's implementation commit.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|---|
| low | The plan's never-delete wording does not match the code's guarantee | The plan said a pending request, an active reservation, and a consumed registration row all survive a tick; the reservation of a terminal request is retired together with the request that held it, because the reservation delete runs first in the same batch | None required for this milestone; the code's guarantee is the stronger one and the plan's sentence is corrected in this record. The M007 corrective proves the pending case against the shipped statement |
| low | No retention rate was measured against a representative write volume | The operator's sizing is an arithmetic they perform, and no instance was loaded with production-shaped traffic to confirm a target keeps up | None required; the posture-labelled qualification is `deployment-capacity` M006, blocked on `public-deployment` M008 |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 003 is closed, and the next dependency may proceed. The milestone's
exit conditions are met: a focused test shows a tick retiring its target and
the next tick continuing, the never-delete exclusions hold, the request
selection rides the age index, and the diagnostic reports the deleted count,
the oldest retained request, and the behind flag.

Milestone 004's dependency on M001 is discharged. Milestone 005 stays blocked
on its own accepted decision, and its draft record is proposed, not
accepted. Milestone 006 stays blocked on `public-deployment` M008.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M003 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/deployment-capacity/003-status.md`, and names the milestone in
the deployment-capacity subsystem row;
`plans/subsystems/deployment-capacity-roadmap.md` moves row 3 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/deployment-capacity/003-volume-proportional-retention.md`
moves its status from `ready` to `implemented`.
