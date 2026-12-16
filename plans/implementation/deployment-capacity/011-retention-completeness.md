# Deployment Capacity Milestone 011 — Retention completeness for model-info observations and browser sessions

Status: implemented

Repository baseline: `71fff4a3` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-11--retention-completeness-for-model-info-observations-and-browser-sessions`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — durable bounded operational state and truthful operator reporting.
- `plans/000-long-term-specification.md#5-performance-posture` — the single SQLite gate and single connection worker stay unchanged; no structural storage change is authorized here.
- `plans/001-terminology-and-domain-model.md` — retention, observation, and session vocabulary.

Applicable ADRs:

- None required. The milestone changes which rows the existing retention tick retires and corrects a unit mismatch; it adds no public response, status code, configuration leaf, security rule, or disclosure change. An additive index-only migration is permitted without a new decision record; any table or column change is out of scope and stops the milestone.

Primary class: infrastructure

## 1. Objective

The retention tick retires `model_info_observations` rows after the interval the operator configured, and retires browser-session rows that can no longer authenticate, both under the existing bounded row-target, batch, and time-budget contract. No leaf is added, no usable session or retained request history is deleted, and the reported retirement figures count the newly retired rows truthfully.

## 2. Why this milestone is ready

No hard dependency is open. `deployment-capacity` M003 is closed and established the target-driven tick, the bounded deletion loop, and the report the tick returns. The tables, their keys, the session validity predicate, and the observation timestamp all exist at baseline. The defect is visible in code and reproducible with a small seeded database; no ADR, measurement, or schema redesign is required.

Stable interfaces and owners:

- Retention policy and tick: `rust/src/db/connection.rs` (`RetentionCleanupPolicy`, `cleanup_retention`, `delete_old`, `delete_old_ordered`, `delete_expired`).
- Retention callback wiring: `rust/src/task_supervisor.rs` (`retention_cleanup`).
- Observation TTL configuration: `rust/src/config.rs` (`[model_info].known_ttl_s`, `store_raw_observations`).
- Browser-session validity and schema: `rust/src/web_session.rs` and `rust/assets/db/migrations/0056_web_sessions.sql`.

## 3. Current implementation evidence

- The observation retention window is configured in seconds and consumed as days. `rust/src/task_supervisor.rs:685` writes `model_info_observation_days: config.model_info.known_ttl_s`; `known_ttl_s` is a `u64` second count whose default is `86_400` (`rust/src/config.rs:2331`, `:2350`). The deletion path formats the field as `format!("-{} days", retain_days.max(1))` (`rust/src/db/connection.rs:2221`). With defaults the tick therefore retires observations older than 86,400 days (roughly 236 years), so observation rows are effectively never retired while `store_raw_observations` is true (default true, `rust/src/config.rs:2358`).
- `cleanup_retention` (`rust/src/db/connection.rs:1455-1602`) retires reservations, requests under `REQUEST_RETIREMENT_PREDICATE`, account events, provider pings, operational events, routing decisions, usage rollups, price snapshots, model-info observations, email tokens, and unconsumed pending registrations. It contains no branch that deletes from `web_sessions`.
- `web_sessions` is defined by `rust/assets/db/migrations/0056_web_sessions.sql`: `id`, `user_id` (FK to `users` with cascade), `selector` (unique), `digest`, `csrf_digest`, `created_at`, `last_used_at`, `expires_at`, `revoked_at`, with indexes `web_sessions_user_active(user_id, revoked_at, expires_at)` and the partial `web_sessions_expiry(expires_at) WHERE revoked_at IS NULL`. No table references `web_sessions`.
- `web_session::authenticate` (`rust/src/web_session.rs:160-205`) accepts a session only when `revoked_at IS NULL`, `expires_at > CURRENT_TIMESTAMP`, `last_used_at > datetime('now', '-12 hours')`, and the user is active; revoke sets `revoked_at` (`rust/src/web_session.rs:210-230`). A row that fails any of those predicates can never authenticate again, yet no code path deletes it, so revoked, expired, and abandoned rows accumulate for the life of the instance.
- `model_info_observations` (`rust/assets/db/migrations/0036_model_info.sql:24-38`) has an integer primary key and `observed_at`, with indexes only on `(model_id, source)` and `(source, source_model_id)`. The retention statement orders by `id` under a `LIMIT` while filtering on `observed_at`; a tick that finds no eligible rows can scan the whole table. Query-plan evidence is required before deciding whether an additive index is needed.
- The existing `RetentionCleanupReport` already reports `rows_changed`, batches, and bound exhaustion. The no-delete guarantees for pending requests, active reservations, and consumed registration rows are pinned by existing tests and must remain intact.

## 4. Invariants that must not regress

- One SQLite connection, one gate, one worker thread, and one transaction per retention batch; the tick never holds the gate beyond one bounded batch.
- A pending request, an active reservation, and a consumed pending-registration row are never selected for deletion.
- A `web_sessions` row that would pass `web_session::authenticate` at the moment of deletion is never deleted. Deletion is limited to rows that already fail its validity predicate.
- The session idle window has one owner. The literal `-12 hours` used by authentication and the retention predicate must derive from one shared constant; they must not drift into two copies.
- Retention work is bounded per tick by the configured row target, batch size, and time budget; no new unbounded table scan is introduced on a tick that finds nothing to delete.
- No new configuration leaf. The observation TTL comes from the existing `[model_info].known_ttl_s`; session expiry, revocation, and the idle window are already code-owned values.
- Diagnostics and errors remain secret-free: no selector, token digest, cookie value, or observation payload is logged or reported.

## 5. Scope

### In scope

- A unit-explicit retention window so `model_info_observations` retires at the configured seconds TTL instead of the mistaken days value.
- Adding `web_sessions` retirement for revoked, expired, and idle-beyond-the-validity-window rows, bounded like every other table in the tick.
- One shared constant for the session idle window used by both authentication and retention.
- Query-plan verification, and one additive index-only migration if the plan for either deletion is an unbounded scan.
- Focused tests, the existing retention configuration guard, and operator documentation of what retention now retires.

### Explicitly out of scope

- Any change to session lifetimes, sliding-window behavior, cookie attributes, CSRF handling, or login throttle.
- Any change to `STALE_AFTER` or other process-local limiter windows.
- Any archival or export path, per-table retention configuration, or changes to `[maintenance]`/`[metrics]` leaves.
- Any second SQLite connection or read-only connection (closed by ADR-0038 and ADR-0013 decision 7).
- Any change to the existing no-delete guarantees or to consumed pending-registration retention.

## 6. Required production changes

**Retention window representation.** Make the observation window unit-explicit in `RetentionCleanupPolicy`. Either carry seconds for every table and format one modifier per table, or carry a typed window value that cannot accept seconds in a days field. Preserve the current day-based behavior of the other tables exactly; convert at one boundary rather than reinterpreting their fields. Pass `config.model_info.known_ttl_s` as seconds, keep a floor of one second (mirroring the existing day floor), and delete observations older than that interval. If `Config::validate` already rejects a zero value, rely on that validation; do not invent a new fallback.

**Browser-session retirement.** Add `web_sessions` deletion to the same per-batch transaction in `cleanup_retention` under the same `row_limit`. Delete rows that can no longer authenticate:

- `revoked_at IS NOT NULL` (already invalid for authentication);
- `expires_at <= CURRENT_TIMESTAMP`;
- `last_used_at <= datetime('now', '<negative idle window>')`.

Select the eligible set with a bounded, indexed query where possible and order by the index's column, as the other tables do. Share the idle window with `rust/src/web_session.rs::authenticate` through one constant and generate both SQL predicates from it; update the constant's other occurrences in `validates_current_session` if that predicate also carries the window so one owner remains. Do not delete rows whose predicates all still hold. Because the single gate serializes authentication and retention, an interleaving either refreshes `last_used_at` before the tick reads it (row retained) or deletes an already-invalid row (authentication would have returned none anyway).

**Query plans and migration.** Run `EXPLAIN QUERY PLAN` against the shipped deletion statements at the baseline schema. If either statement scans a whole table when no eligible rows exist, add one append-only migration containing only `CREATE INDEX` statements (no table, column, trigger, or backfill changes). Candidate indexes: `model_info_observations(observed_at)` and a `web_sessions` index covering `last_used_at` (and/or revoked rows) as the measured plan requires. If an index is added, update every schema census that asserts the highest version (including `plans/subsystems/persistence-roadmap.md`, which a tooling guard checks). Do not edit a shipped migration.

**Report and operator surface.** Keep the existing report fields. Ensure the total `rows_changed` includes the session and observation rows, that a zero-eligible tick still reports exhaustion as before, and that the runtime page's existing retention projection remains truthful. Update the documentation that enumerates what retention retires (deployment/configuration prose where the tables are listed) to name model-info observations at `[model_info].known_ttl_s` and unusable browser sessions.

## 7. Ordered work packages

### Work package A — Make the observation window unit-safe

Intent: stop passing a seconds value into a days modifier, with one representation that cannot repeat the error.

Required changes:

- Change `RetentionCleanupPolicy` and `delete_old`/`delete_old_ordered` so the observation deletion receives the configured seconds; preserve other tables' day semantics.
- Update `rust/src/task_supervisor.rs:685` to pass the configured value in the chosen unit.
- Add a focused test that seeds one observation older than the configured TTL and one inside it at the default `known_ttl_s` value (86,400 seconds), runs one tick, and asserts the older row is deleted while the newer row and a still-valid observation survive. This test fails against the baseline days behavior.

Acceptance evidence: the test fails before the change with the default TTL and passes after it; no other table's retention test changes result.

### Work package B — Retire browser sessions that cannot authenticate

Intent: bound session storage by the predicate that already decides usability.

Required changes:

- Add the shared session-idle constant and generate the authentication validity predicate and the retention predicate from it.
- Add bounded `web_sessions` deletion to `cleanup_retention`, selecting only invalid rows and honoring the same row limit and loop bounds.
- Add tests: a fresh valid session survives; a revoked session is deleted; an expired session is deleted; a session idle past the window is deleted; a session at the edge of the window that still authenticates is retained (synchronize with controlled timestamps or a fixed clock seam rather than sleeps).
- Confirm the existing never-delete tests for pending requests, active reservations, and consumed registrations still pass unchanged.

Acceptance evidence: each session test exercises `cleanup_retention` and, for the retained cases, `web_session::authenticate` against the same row to prove the predicates agree.

### Work package C — Query-plan evidence and optional additive index migration

Intent: keep the tick bounded when nothing is eligible.

Required changes:

- Run `EXPLAIN QUERY PLAN` on the shipped statements. If an index is needed, add one append-only index-only migration and update every schema-version census; otherwise record the plans in the closure evidence and add no migration.
- Add a regression test that runs the statement with an empty eligible set and records/asserts the plan uses an index (or that the bounded scan is proved through the chosen order), following the existing retention index-guard pattern.

Acceptance evidence: the closure record carries the observed query plans and states whether a migration was added.

### Work package D — Documentation and guard maintenance

Intent: make the completed retention surface visible and keep the existing knob live.

Required changes:

- Update the operator docs that name retired tables; leave `config.example.toml` and `config_reload_policy.rs` unchanged where the existing leaves already cover this.
- Ensure `tests/tooling/test_retention_configuration.py` still passes; extend it only if a stable new invariant can be checked without encoding line numbers (for example that session cleanup is invoked from the retention tick or that the observation window is wired from `known_ttl_s`).
- Add no new config leaf or reload classification.

Acceptance evidence: docs diff limited to the affected retention descriptions; tooling guard passes.

## 8. Failure, cancellation, restart, contention semantics

A retention tick failure rolls back its current batch and leaves earlier committed batches retired; the next tick resumes from the remaining eligible set. The tick runs on the scheduler, not on a request, so cancellation drops at most the in-flight batch transaction, which SQLite rolls back. Restart changes nothing: retention is stateless against stored timestamps. Concurrent authentication and retention serialize on the single gate; a session that authenticates between batches is refreshed before the next batch reads it and survives. A batch that reaches the target or the time budget stops without error; a tick that finds no eligible rows reports exhaustion. No partial deletion inside a batch is visible.

## 9. Compatibility and migration

Behavioral change: observation rows now actually expire at the configured TTL; operators of long-running instances should expect the first ticks to retire accumulated older observations once rather than never. This is a correction to the documented intent of `known_ttl_s`, not a new policy. Session deletion removes only rows that already fail authentication; a revoked or expired session cookie continues to fail authentication as before, and no audit or foreign key depends on the row. If an index-only migration is required it is append-only, touches no data, and is safe on an existing database. There is no config compatibility change and no protocol change. `local` and `inherit` postures behave the same as `public` for retention because retention is not posture-dependent.

## 10. Required tests

- Unit/integration in `rust/src/db/connection.rs` and `rust/src/task_supervisor.rs`: observation TTL from seconds retires a 2-day-old row at default TTL and keeps a fresh one; the buggy days conversion would fail.
- Session cases listed in work package B, using the authentication predicate as the oracle.
- Existing retention tests proving pending requests, reservations, consumed registrations, target bound, and report fields are unchanged.
- Migration/plan test: query-plan assertion or documented plan capture; if a migration is added, the existing migration census and schema guard tests pass.
- Serial execution: all Rust test commands run with `--test-threads=1`; no fixed sleeps are used to synchronize the race-sensitive cases (use the existing clock seam or explicit fixtures).

Focused targets (choose the matching existing binaries; do not invent target names):

```bash
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets retention -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets web_session -- --test-threads=1
```

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- Operator documentation that enumerates retained tables: add model-info observations at `known_ttl_s` and unusable browser sessions.
- If an index migration is added: update the persistence roadmap's schema census and any other guarded schema-version statement.
- Roadmap `deployment-capacity` M011 body links this plan; closure record will update the status table. Do not edit closed plans or ADRs.

## 13. Acceptance criteria

- With default configuration, a `model_info_observations` row older than 86,400 seconds is retired by a tick and a row newer than 86,400 seconds is retained.
- A `web_sessions` row that still satisfies `web_session::authenticate` is never deleted by retention; a revoked, expired, or 12-hour-idle row is retired by a tick.
- Both retirements obey the configured row target, batch size, and time budget; a zero-eligible tick does not report rows changed and does not introduce an unbounded scan (query plan attached to closure evidence).
- Existing never-delete guarantees and all retention tests still pass; no new configuration leaf or reload key exists.
- The full Rust matrix (both feature profiles) and the tooling suite pass; the closure record states what was not verified.

## 14. Stop conditions

Stop and report rather than improvise if: the query plan requires a table or column change rather than an index; a migration would have to edit a shipped file or break the migration census; session deletion would require touching a table other than `web_sessions` or changing authentication semantics; the observation TTL cannot be represented without a new configuration leaf; or a canonical invariant about finalization, reservations, or disclosure appears to conflict. Do not widen into session policy or storage topology.

## 15. Closure evidence required

- Diff summary naming the unit-safe window, the session deletion branch, the shared idle constant, and any index migration.
- Test evidence: the new observation TTL test (failing on baseline if reproducible), the four session cases, the never-delete regressions, and the full serial Rust suite result with the real exit status.
- Query plans for both deletion statements; the closure states whether a migration was added and which schema-census documents were updated.
- Tooling suite result and documentation diff list.
- Explicit list of commands not run and anything left unverified.

## 16. Handoff notes

- Run Rust tests serially; this repository's SQLite single-gate tests assume `--test-threads=1`.
- Never stage or touch the dirty submodule `artifacts/eggpool-eggfetch-030`.
- The session idle predicate appears in more than one query in `web_session.rs` (authenticate and the session fence check); share the constant rather than editing only one copy.
- The retention tick's batch loop reports `rows_changed` across all tables; adding two tables changes the loop's convergence only through those counts, so verify the target/exhaustion tests still match.
- Keep the retirement statements parameterized; never build SQL from configuration strings or timestamps.
