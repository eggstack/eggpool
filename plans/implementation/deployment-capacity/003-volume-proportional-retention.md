# Deployment Capacity Milestone 3 — Volume-Proportional Retention

Status: implemented

Repository baseline: `5d78693a` (branch `feat/routing-exposure-provider-family-correction`),
schema head v86. This milestone claims no migration: `idx_requests_started`
already exists.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-3--volume-proportional-retention`
- `plans/subsystems/deployment-capacity-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`

Applicable ADRs:

- None required. No storage topology, WAL/journal policy, or schema changes.
  The retention windows and the never-delete rules are unchanged; only the
  pacing inside a tick moves.

Primary class: infrastructure

## 1. Objective

Make one retention tick delete up to a stated row target instead of stopping
after four fixed batches, and report honestly when the configured cadence
cannot keep up with the volume the instance produces.

At the end of this milestone an operator can read, from the authenticated
runtime diagnostics, how many rows the last tick retired and how old the
oldest retained request is, and the retention settings they control
(`[metrics].cleanup_interval_s` and `[metrics].cleanup_max_rows_per_pass`)
actually govern the work.

## 2. Why this milestone is ready

No dependency. The cleanup primitive, its supervised task, the retention
windows, and the indexes it needs all exist; the change is bounded to one
method and one callback.

## 3. Current implementation evidence

- `rust/src/db/connection.rs::Database::cleanup_retention` loops while
  `batches_completed < policy.max_batches` and the tick budget has not
  elapsed; each iteration is its own transaction and deletes up to
  `policy.max_rows_per_batch` rows from each of several tables.
- `RetentionCleanupPolicy` carries the retention windows plus
  `max_rows_per_batch`, `max_batches`, and `max_tick_duration`.
- `rust/src/task_supervisor.rs` builds that policy from
  `config.dashboard.retain_request_stats_days`, `config.metrics.*`, and
  `config.maintenance.max_rows_per_batch` / `.max_batches_per_tick`
  (defaults 500 and 4), with `max_tick_duration` from
  `maintenance.max_tick_duration_ms` (default 500 ms). The `retention_cleanup`
  task interval comes from `config.metrics.cleanup_interval_s` (default
  86,400 s).
- `[metrics].cleanup_max_rows_per_pass` (default 5,000) is parsed, validated,
  and restart-required (`rust/src/config_reload_policy.rs`), and **no runtime
  code reads it**. The operator-facing knob for the size of a retention pass
  therefore does nothing today; the effective size comes from the maintenance
  budget instead.
- `rust/src/db/connection.rs::delete_old` deletes by `LIMIT` over an ordered
  subquery, and the caller predicates already exclude pending requests,
  active reservations, and the consumed registration row.
- `rust/assets/db/migrations/0002_indexes.sql` creates
  `idx_requests_started ON requests(started_at)`; the request predicate is
  `status != 'pending' AND started_at < datetime('now', ?1) AND id NOT IN
  (SELECT request_id FROM reservations)`.

## 4. Invariants that must not regress

- Retention never selects a `pending` request, an active reservation, or a
  consumed `pending_registrations` row.
- The retention windows (`retain_request_stats_days`, `retain_event_days`,
  `ping_retain_days`, `operational_event_retain_days`,
  `routing_decision_retain_days`, `rollup_retain_days`) keep their meaning.
- Each batch remains its own transaction; the write lock is never held across
  a yield to another batch.
- The single connection, gate, and worker are unchanged; no second
  connection and no WAL/journal change.
- A tick never exceeds its time budget, and a failed tick reports an error
  without corrupting the schedule.
- Deletion volume is bounded by configuration, never unbounded.

## 5. Scope

### In scope

- A row target per tick, sourced from the existing
  `[metrics].cleanup_max_rows_per_pass`.
- A deletion-driven loop that stops on target, exhaustion, or the time budget.
- A bounded retention diagnostic.
- Template guidance for cadence and target.

### Explicitly out of scope

- Archival, export, or vacuum policy changes.
- A schema or index change.
- An adaptive scheduler that breaks the supervisor's fixed-delay contract.
- Per-table retention windows (they already exist and stay).
- Any change to what is retained.

## 6. Required production changes

**Policy.** `RetentionCleanupPolicy` gains `target_rows_per_tick: u64`,
populated from `config.metrics.cleanup_max_rows_per_pass`. `max_rows_per_batch`
and `max_batches` stay as inner bounds so one batch stays small; the target
governs how many batches a tick runs while the time budget allows.

**Cleanup.** `cleanup_retention` keeps the per-batch transaction boundary and
the existing predicates, and changes its stop conditions to: rows changed
reached the target, a batch changed nothing, or the time budget elapsed. The
report keeps `budget_exhausted` and adds the totals it needs for the
diagnostic.

**Diagnostic.** A bounded `RetentionStatus` projection carrying
`rows_deleted_last_tick`, `oldest_retained_request_at` (read through
`idx_requests_started` with `ORDER BY started_at LIMIT 1`, never a full
count), and `behind: bool` (true when the last tick reached the target or the
budget without exhausting the eligible set). It is exposed through the
existing authenticated runtime diagnostics projection and rendered by the
console's runtime page if a renderer already exists; otherwise it stays a
projection with no new page.

**Task.** The callback stores the last `RetentionCleanupReport` and the oldest
retained timestamp in process state behind a bounded lock, drops the
generation lease before the next sleep, and does nothing else. The fixed-delay
interval is unchanged.

**Configuration truthfulness.** `[metrics].cleanup_max_rows_per_pass` becomes
the live target. If review prefers to remove the leaf instead, the same
milestone removes it, its reload row, and its documentation, and keeps the
maintenance budget as the only control; either direction is acceptable but
the leaf must stop being inert.

## 7. Ordered work packages

### Work package A — Target-driven cleanup

Intent: one tick retires up to the configured target.

Required changes: the policy field, the stop conditions, the report totals.

Acceptance evidence: a database test inserts a population larger than the
target, runs one tick with a generous time budget, and asserts
`rows_changed >= target` and that a second tick continues where the first
stopped. A second case exhausts the eligible set and asserts the tick stops
early.

### Work package B — Never-delete rules

Intent: the change must not weaken the exclusion predicates.

Required evidence: a test with a pending request, an active reservation, and a
consumed registration row older than every window asserts all three survive;
an `EXPLAIN QUERY PLAN` assertion shows the request predicate uses
`idx_requests_started`.

### Work package C — Bounded diagnostic

Intent: an operator can tell whether retention is keeping up.

Required changes: `RetentionStatus`, its read, and its projection.

Acceptance evidence: the projection reports zero rows and no `behind` flag on
a fresh database; after a bounded population it reports the deleted count and
the oldest retained timestamp; the read is asserted to be a single indexed
`LIMIT 1` lookup, not a count.

### Work package D — Configuration truthfulness and guidance

Intent: the knob an operator sets is the knob that acts.

Required changes: wire `cleanup_max_rows_per_pass`; update
`rust/config.example.toml` with a stated deletion-rate arithmetic example
(rows per tick x ticks per day vs rows written per request); update
`docs/deployment.md`.

Acceptance evidence: a tooling guard fails if the leaf is declared but unread
again; the example parses; the release-doc validator passes.

## 8. Failure, cancellation, restart, contention semantics

A tick that fails mid-way leaves earlier batches committed; the next tick
continues from the same predicates, so progress is monotonic. Generation
shutdown between batches leaves the lease to the supervisor, which joins the
tick before closing the generation. The tick holds the gate only inside a
batch; between batches another request gets the connection. Reaching the time
budget is not an error and is reported as `budget_exhausted`. A restart loses
only the in-process `RetentionStatus`; the next tick recomputes it.

## 9. Compatibility and migration

No schema change, no migration, no new configuration leaf. The one behavior
change is deliberate and universal: deletion inside a tick is now bounded by
a target rather than by a fixed batch count, so a database that previously
grew faster than it shrank starts shrinking. What is retained and for how long
is unchanged. `[database].worker_threads` is not touched here; it belongs to
M005.

## 10. Required tests

- `rust/src/db/connection.rs` unit tests: target reached, eligible set
  exhausted, time budget hit, pending/reservation/registration survival,
  `EXPLAIN QUERY PLAN` index use.
- `rust/tests/operations_o002.rs` or the nearest database-backed target for a
  router/CLI-visible projection of `RetentionStatus`.
- `tests/tooling/` guard: `cleanup_max_rows_per_pass` is either read by
  runtime code or absent from the configuration surface.

Serial execution (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test operations_o002 -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `architecture/deep-dive-database.md`: the retention section states the
  deletion target, the stop conditions, and the never-delete rules.
- `architecture/deep-dive-background.md`: the `retention_cleanup` row states
  what a tick now guarantees.
- `docs/deployment.md`: the arithmetic an operator uses to size cadence and
  target against their request volume.
- `rust/config.example.toml`: the target leaf and its cadence.

## 13. Acceptance criteria

- One tick retires up to the configured target and stops on exhaustion or the
  time budget.
- No pending request, active reservation, or consumed registration row is
  ever selected.
- The request predicate uses `idx_requests_started`.
- `[metrics].cleanup_max_rows_per_pass` either governs the work or no longer
  exists.
- The runtime diagnostics report the deleted count, the oldest retained
  request, and whether retention is behind.

## 14. Stop conditions

Stop and report when: keeping up would require an unbounded tick, a second
connection, or a background thread outside the supervisor; the diagnostic
cannot be produced cheaply; a required index is missing (that would need a
migration and a separate plan); or the change would alter what is retained.

## 15. Closure evidence required

The closure record must contain: implementation commits; the convergence and
never-delete tests; the query-plan assertion; the diagnostic output on a
bounded population; the truthfulness guard; commands run with results; and the
stated deletion-rate arithmetic the documentation now publishes.

## 16. Handoff notes

- Keep each batch a separate transaction; do not wrap the whole tick.
- Never compute `COUNT(*)` over `requests` for the diagnostic.
- The time budget is shared with other maintenance; do not raise the global
  default to make retention fit.
- Rust tests are serial.
