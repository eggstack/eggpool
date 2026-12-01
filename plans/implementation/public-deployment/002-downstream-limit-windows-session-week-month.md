# Public Deployment Milestone 002 — Downstream Limit Windows: Session, Week, Month

Status: implemented

Repository baseline: `feat/routing-exposure-provider-family-correction` at
`3ac4f8b8` plus the uncommitted M005/M010 change set and the accepted ADR-0013
specification amendment.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-2--downstream-limit-windows-five-hour-session-week-month`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 12: budget enforcement is separate from provider quota scoring)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
  ("User budget reservation")
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (authorises the periods; does not fix the anchor rule — this plan fixes it)

Primary class: capability

## 1. Objective

Extend durable downstream budget rules from `day | month` to
`day | five_hour | week | month`, where the five-hour period is
session-anchored and the weekly period resets at a stable per-user instant.

After this milestone an operator can express subscription-shaped periods on a
per-user (or instance-global) basis without any plan or billing object.

## 2. Why this milestone is ready

No dependencies. The roadmap declares M002 with no hard dependency, and the
interface dependency on the existing budget admission/settlement contract is
stable: holds, retries, settlement, and instance intersection are already
qualified by the on-prem user-access closures.

## 3. Current implementation evidence

- `rust/src/user_budget.rs` defines `BudgetWindow { Day, Month }` with
  `as_str` and a serde `snake_case` projection, `UserBudgetRule` with
  `max_requests`/`max_tokens`/`max_microdollars`/`max_concurrent` and
  `BudgetEnforcement`, plus durable holds and one-settlement semantics.
- `rust/src/instance_budget.rs` intersects instance-global ceilings using the
  same window vocabulary and a SQL window-case projection that already comments
  that "the concurrency count spans windows".
- `rust/assets/db/migrations/0059_user_budgets.sql` creates
  `user_budget_rules`, `user_budget_reservations`, `user_budget_attempt_usage`,
  `user_budget_usage`, and `user_budget_rule_audit`. Three of those carry
  `CHECK (window IN ('day','month'))`: `user_budget_rules`,
  `user_budget_usage`, and `user_budget_rule_audit` — the audit copy matters,
  because a `five_hour` audit row would otherwise violate the old vocabulary.
  Reservations instead carry fixed `day_start`/`month_start` anchors with
  indexes keyed on them.
- `rust/assets/db/migrations/0062_instance_budgets.sql` repeats the same
  `CHECK (window IN ('day','month'))` in three places (rules, usage,
  reservations).
- SQLite cannot alter a CHECK constraint, so the vocabulary changes by table
  rebuild. `rust/assets/db/migrations/0068_security_events_legacy_key_rejection.sql`
  is the in-repo precedent: create a `*_vNN` table with the expanded
  vocabulary, copy, drop, rename.
- `rust/build.rs` panics when a SQL file is absent from
  `rust/assets/db/migrations/checksums.json` or when the inventories differ in
  size, so a new migration requires a hand-added sha256 entry.
- `rust/src/quota/state.rs` already implements a five-hour/weekly/monthly
  vocabulary for **provider-account** capacity (`QuotaWindowName`,
  `PersistedWindowSnapshot`, `18_000`s rolling fallback). It is routing
  scoring state, not downstream entitlement. This milestone reuses the
  vocabulary for readability and MUST NOT read or write quota state
  (invariant 12).

## 4. Invariants that must not regress

- One settlement per logical request: a retry extends the existing hold and
  consumes no additional request or concurrency slot.
- Concurrency spans windows.
- Instance ceilings keep intersecting every applicable user rule atomically;
  two users cannot both take the final global slot.
- Hard/estimated semantics and the operator-tariff trust boundary are unchanged.
- A request occupies the period it was admitted in, even after a reset.
- No second SQLite writer, no second gate, no new background loop.
- `/api/user-budget` keeps its shape; new window values are additive.
- Provider quota state is never consulted for a downstream decision.

## 5. Scope

### In scope

- `BudgetWindow` gains `FiveHour` and `Week`; `Day` and `Month` keep their
  exact current semantics.
- Migration v70 rebuilding the six `window`-constrained tables, adding
  reservation anchors for the new periods, and adding the indexes the
  projection needs.
- Durable period anchoring for the five-hour session window and the weekly
  window.
- Admission, retry, settlement, and projection support for the new windows, for
  both user and instance scope.
- Operator surfaces: `eggpool users budget set|remove`,
  `eggpool users global-budget set|remove`, and the admin dashboard forms.

### Explicitly out of scope

- Plans, pricing, billing, and profiles (M003, M007).
- Any change to `rust/src/quota/*` or to provider-account capacity.
- Any change to day/month semantics, including their UTC calendar boundaries.
- Rolling-window semantics. The five-hour period is anchored, not rolling; a
  rolling window answers "remaining" differently and would silently change
  admission outcomes at the boundary.
- A live-reload path for window rules. These live in SQLite already, so no
  config classification changes.

## 6. Required production changes

**Vocabulary.** Add `FiveHour` and `Week` to `BudgetWindow` with
`as_str` returning `five_hour` and `week`, and a parse that accepts exactly
those strings. Keep one mapping; do not repeat the literals in SQL builders,
admin rendering, and tests.

**Anchor semantics — pin these, they are the milestone's real design.**

- `day` and `month`: unchanged. UTC calendar boundaries, existing anchor
  columns, existing indexes.
- `five_hour`: the period begins at the first admitted request in a new period
  and ends in full five hours later (`18_000` seconds). A request admitted at or
  after the end starts a new period. This matches the documented provider
  convention the operator is modelling and is *not* a rolling window.
- `week`: the reset instant is a stable per-user weekday and time, derived once
  and stored durably so later edits to the user row cannot move it. A period is
  `[anchor + k·7d, anchor + (k+1)·7d)` in UTC.
- Anchors are computed from a single clock read per admission, and the
  reservation records the anchor it was admitted under.

**Storage.** Migration v70:
- Rebuild all six window-constrained tables with the expanded CHECK
  vocabulary: `user_budget_rules`, `user_budget_usage`,
  `user_budget_rule_audit`, `instance_budget_rules`,
  `instance_budget_usage`, and `instance_budget_rule_audit`. The two audit
  tables are easy to miss and would reject a new-window row exactly like the
  rules tables. Preserve every column, constraint, index, and foreign key.
- Add nullable `five_hour_start` and `week_start` to
  `user_budget_reservations` and the instance equivalent. Nullable is correct:
  rows admitted before v70 legitimately have no anchor for periods that did not
  exist, and the projection must treat NULL as "not applicable", never as
  "epoch".
- Add a durable period table (user-scope and instance-scope) holding
  `(user_id, window, period_start, period_end)` and `(window, period_start,
  period_end)` respectively, created lazily on first admission and advanced
  atomically when the clock passes the period end.

  The key is one period per `(user, window)` and one per `(window)` at
  instance scope, deliberately **not** per rule scope. Usage rows are keyed
  `(user_id, model_id, window, window_start)` and a global rule aggregates
  across models by filtering on `window_start`: a model-scoped and a global
  rule must therefore share one period, or the same logical window would be
  split across several `window_start` values and the global cap would
  under-count. Per-scope periods would also contradict the stable per-user
  reset this plan requires in §5.
- Add the indexes the new projection needs; do not add indexes that no query
  filters on.
- Add the sha256 entry to `checksums.json`.

**Admission and settlement.** Extend the existing hold path rather than adding
one: compute applicable anchors, evaluate all matching rules in the same
transaction, claim or advance the period, write the hold, and settle exactly
once. The retry path reuses the original reservation's anchors.
The no-rule case must remain free of any period work.

**Projection.** Extend the SQL window-case projection (user and instance) with
the new anchors. Keep the existing behavior where a request straddling a reset
still occupies its slot and concurrency spans windows.

**Operator surface.** Accept the two new window values in the CLI and admin
forms; render the human period ("5 hours", "week") and the current period start
so an operator can tell an anchored window from a calendar one. Do not invent a
second vocabulary for display.

## 7. Ordered work packages

### Work package A — Vocabulary

Intent: two new windows, one mapping.

Required changes: enum variants, `as_str`, parse, serde projection, and every
exhaustive `match` the compiler reports.

Acceptance evidence: a parse round-trip test over the whole vocabulary; a
compile-time failure if a new variant is added without handling it (rely on
exhaustive matching, not a wildcard arm).

### Work package B — Migration v70

Intent: durable vocabulary expanded without rewriting history.

Required changes: six table rebuilds following the `0068` pattern, new anchor
columns, period table, indexes, checksum entry.

Acceptance evidence: a fresh database migrates; an existing database with
day/month rules and settled usage migrates and preserves both; a re-run is a
no-op; an interrupted rebuild recovers; `build_manifest` and the migration
checksum validation pass.

### Work package C — Period anchoring

Intent: one authority computes each period's start.

Required changes: anchor computation for all four windows; durable period
claim/advance inside the admission transaction; weekly anchor derivation and
storage.

Acceptance evidence: boundary tests at `period_end - 1s` and `period_end`;
a new period starts exactly once under concurrent admission; the weekly anchor
does not move when the user row is updated.

### Work package D — Admission, retry, settlement, projection

Intent: the new windows enforce on the existing path.

Required changes: hold evaluation; retry reuse; settlement fold into the period
the hold recorded; instance intersection; the window-case projections.

Acceptance evidence: a request admitted under period N still counts in period N
after the reset; retries do not consume a second slot; instance ceilings still
bind; hard mode still rejects before dispatch.

### Work package E — Operator surface

Intent: an operator can set and read the new windows.

Required changes: CLI arguments and validation; admin form fields; usage
rendering with the period start.

Acceptance evidence: set/remove round-trip for each window via CLI and
dashboard; an invalid window value is rejected with the accepted vocabulary;
the member budget view shows the anchored period start.

### Work package F — Documentation and guards

Intent: the semantics are discoverable and protected.

Required changes: `docs/model-limits.md` window section with the anchor rules;
`docs/cli-reference.md`; `CHANGELOG.md`; a guard asserting the window
vocabulary has exactly one owner and that the SQL CHECK lists match the enum.

Acceptance evidence: the guard fails if a SQL CHECK and the enum disagree;
release-doc validation passes.

## 8. Failure, cancellation, restart, contention semantics

- Cancellation: releases the concurrency slot; the request count and measured
  usage for the period stand, matching current behavior.
- Restart: periods and reservations are durable; startup reconciliation
  converges to zero pending requests and active reservations, and a stale
  period is simply advanced on next admission.
- Contention: period claim and hold are one transaction behind the existing
  single gate; there is no cross-process race because there is one writer.
- Clock: anchors come from one read per admission; a backwards clock jump must
  not move a period backwards. Refuse a recomputed start earlier than the stored
  one and keep the stored value.
- Migration interruption: rebuilds run inside the migration transaction; a
  partially applied v70 must not leave a `*_v70` table without renaming.

## 9. Compatibility and migration

Existing day/month rules, usage rows, and reservations keep their meaning; no
row is rewritten to a new window. `/api/user-budget` adds window values only
where a rule uses them. No config key changes. No provider, wire, or routing
change. There is no legacy path to remove; the CHECK vocabulary only widens.

## 10. Required tests

- Unit: parse/as_str round-trip for all four windows; rejection of unknown
  strings; rejection of a rolling-window-shaped value.
- Property/unit: anchor arithmetic across period boundaries, including a
  request exactly at the boundary, a long-idle gap (multiple periods skipped),
  and a backwards clock adjustment.
- Unit: weekly anchor stability across a user-row update.
- Migration: fresh migrate, existing-data migrate with day/month rows, re-run
  idempotence, interrupted-rebuild recovery (`rust/tests/` persistence target).
- Integration: admission and settlement under each new window, user and
  instance scope; retry does not double-count; hard mode rejects before
  dispatch; straddling request keeps its period.
- Contention: concurrent admissions at a boundary produce exactly one new
  period, synchronized on an observable fixture boundary rather than a sleep.
- Negative/security: operator surface rejects an out-of-vocabulary window;
  member view exposes only the member's own rules.
- Regression: the existing budget, global-budget, and attribution targets
  unchanged.

Run serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_global_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Confirm the exact focused target names against `rust/tests/` at implementation
time; do not cite a target that does not exist.

## 12. Documentation updates

- `docs/model-limits.md` — the four windows, the anchor rule for each, and an
  explicit "anchored, not rolling" statement.
- `docs/cli-reference.md` — the accepted `--window` values.
- `docs/deployment.md` — a short note where budgets are introduced.
- `architecture/deep-dive-*request-lifecycle*` — where period claim sits in
  admission.
- `CHANGELOG.md` — one Unreleased entry.

## 13. Acceptance criteria

- `eggpool users budget set --window five_hour|week|day|month` works and rejects
  anything else.
- A five-hour rule's period starts at the first admitted request and resets in
  full five hours.
- A weekly rule resets at a stable per-user instant that does not move.
- A request admitted under period N is counted in period N after the reset.
- Concurrency still spans windows; instance ceilings still intersect.
- Day and month behavior is byte-identical to baseline.
- Migration preserves every existing rule, usage row, and reservation.

## 14. Stop conditions

Stop and report rather than improvise when:

- a table rebuild would require dropping a foreign key or a trigger whose
  behavior is currently load-bearing, and SQLite cannot preserve it in place;
- the period claim cannot be made atomic inside the existing admission
  transaction without a second writer or an out-of-band lock;
- the weekly anchor cannot be stored without changing a public user shape;
- the anchor rule needs a product decision not settled here (for example, an
  operator-configurable weekly reset);
- the change would require touching `rust/src/quota/*` or any provider-side
  capacity;
- a guard or census test counts migration files or tables and rejects the
  addition without a corresponding guarded update.

## 15. Closure evidence required

- Requirement → evidence matrix over the acceptance criteria.
- The migration on a fresh database and on a database populated with day/month
  rules, usage, and reservations, with before/after row counts.
- Boundary evidence for each anchored window, including the exactly-at-boundary
  case and the concurrent-admission case.
- The exact commands run, including the serial suite and `build_manifest`.
- An explicit statement that day/month semantics are unchanged, naming the
  supporting tests.
- Confirmation that quota/provider-account code was not modified.

## 16. Handoff notes

- The M005/M010 change set may still be uncommitted. Keep this diff separable.
- `checksums.json` is hand-maintained and `build.rs` panics on a missing or
  extra entry, so add the new file and its sha256 together.
- `0068` is the rebuild template; copy its ordering exactly (create, copy, drop,
  rename) and re-create every index after the rename.
- Rust tests run serially. Clippy is strict with no allowlist.
- Resist the temptation to model the five-hour window as rolling because
  `QuotaWindow` already does: that is provider scoring state and a different
  question.
