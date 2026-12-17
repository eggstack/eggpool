# Public Deployment Milestone 002 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/002-downstream-limit-windows-session-week-month.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch
  `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.
  It shares a worktree with the Routing Policy M005 and Request Admission M010
  change sets, which are separate and untouched by this record.

## 1. Executive finding

A budget rule can now be expressed on a five-hour session or a weekly period
without inventing a rolling average. Migration v70 widens the durable window
vocabulary to `day`, `five_hour`, `week`, and `month` on both the per-user and
the instance budget tables, adds two period tables, and records the period each
reservation was admitted under. A five-hour period opens at the first admitted
request and the next admission after it ends opens a new one; a weekly period
keeps a stable phase advanced in whole weeks, so its reset never drifts with the
clock. Periods are created only by an admitted request, a retry reuses its
request's periods, and a missing anchor fails closed rather than re-claiming.

Verification found and fixed one defect that would otherwise have shipped: the
statement computing the next weekly boundary built an invalid SQLite modifier,
so the first admission after a weekly period ended failed instead of advancing
the period (see §5).

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One window vocabulary | `rust/src/user_budget.rs::BudgetWindow`; `tests/tooling/test_budget_window_vocabulary.py::test_the_enum_owns_the_window_set` | pass | `ALL` is the only list; `parse` delegates to it |
| Only anchored windows carry a length | same guard, `test_only_the_anchored_windows_carry_a_length` | pass | `18_000` and `604_800`; calendar windows return `None` |
| Every persisted windowed table accepts all four | same guard, `test_the_migration_constrains_every_windowed_table` | pass | Six rebuilt tables; the two period tables accept only the anchored pair |
| The CLI and both admin forms offer every window | same guard, `test_every_cli_window_list_offers_all_four` and `test_both_admin_forms_offer_all_four` | pass | Four `value_parser` lists, two dashboard forms |
| A five-hour session opens on admission and is reused | `rust/tests/on_prem_budgets.rs::anchored_five_hour_rule_starts_one_session_and_reuses_it` | pass | Two admissions share one start; the stored period matches; no weekly row is created |
| A denied request never opens a period | `rust/tests/on_prem_budgets.rs::denied_anchored_admission_never_starts_a_session` | pass | No request, no reservation, no period row |
| An expired session is replaced at the next admission | `rust/tests/on_prem_budgets.rs::expired_five_hour_period_restarts_at_the_next_admission` | pass | The aged period is strictly superseded and persisted |
| The weekly reset keeps its phase | `rust/tests/on_prem_budgets.rs::weekly_period_advances_on_the_stored_phase` | pass | Eight days in, the next start is exactly fourteen days after the stored one |
| An unused anchored rule fabricates no date | `rust/tests/on_prem_budgets.rs::unused_anchored_rule_reports_no_period_start` | pass | `(not started)`; a calendar rule still reports its date |
| The instance session is instance-wide | `rust/tests/on_prem_global_budgets.rs::anchored_global_session_is_one_instance_period_across_members` | pass | Two members share one period; no weekly row |
| Retry reuses the admitted periods and fails closed | `rust/src/user_budget.rs::check_retry`; `rules_exceeded` | pass | Missing anchor returns `Exceeded`; existing retry tests still pass |
| Period SQL is inside the statement census | `rust/src/db/hot_statements.rs`; `hot_statement_census_fits_the_cache` | pass | 54 entries, 54 capacity, verified as an exact set against every call site |
| A request inside the period keeps it and one at its end rolls | `rust/tests/on_prem_budgets.rs::five_hour_period_holds_until_its_end_and_rolls_at_it` | pass | Strictly-inside reuse and past-end roll, with one period row |
| A long idle gap still lands on the stored phase | `rust/tests/on_prem_budgets.rs::weekly_period_skips_a_long_idle_gap` | pass | Twenty-two days idle skips to `start + 28 days`, not `+ 7` |
| Concurrent admission opens exactly one session | `rust/tests/on_prem_budgets.rs::concurrent_admissions_open_one_session` | pass | Two concurrent admissions agree on the start and create one row |
| A settled request stays in its admitted period | `rust/tests/on_prem_budgets.rs::a_settled_request_stays_in_the_period_it_was_admitted_in` | pass | The usage bucket keeps its anchor and the next period starts empty |
| A retry without a stored anchor fails closed | `rust/tests/on_prem_budgets.rs::retry_without_a_stored_anchor_fails_closed` | pass | `BudgetExceeded`, and the stored period is unchanged |
| Existing admission, settlement, and hold semantics unchanged | `on_prem_budgets` (40), `on_prem_global_budgets` (18), `on_prem_admin_ui` (15), `on_prem_headless_admin` (2) | pass | No pre-existing budget test changed behaviour |

## 3. Production implementation evidence

- `rust/assets/db/migrations/0070_anchored_budget_windows.sql` (new): rebuilds
  `user_budget_rules`, `user_budget_usage`, `user_budget_rule_audit`,
  `instance_budget_rules`, `instance_budget_usage`, and
  `instance_budget_rule_audit` with the widened CHECK, reproducing the live
  shape including the `0061` enforcement columns and
  `idx_user_budget_rules_enforcement`; creates revision triggers after the
  copy so a bulk copy cannot bump `policy_state`; adds
  `user_budget_periods(user_id, window, period_start, period_end)` and
  `instance_budget_periods(window, period_start, period_end)`; adds nullable
  `five_hour_start` and `week_start` to both reservation tables.
- `rust/src/user_budget.rs`: `BudgetWindow` owns the vocabulary;
  `claimed_start` reads a prospective start without writing; `persist_period`
  writes it inside the admission transaction behind a monotonic
  `WHERE excluded.period_start > …` guard; `next_week_boundary` derives the
  next phase-aligned start in SQLite; admission, retry, settlement, the
  held-window projection, and `current_allowance` all follow the stored anchor.
- `rust/src/instance_budget.rs`: the same claim/persist/projection split for
  the instance scope, with its own period table.
- `rust/src/cli.rs`, `rust/src/server/dashboard/admin.rs`,
  `rust/src/server/dashboard/render/admin.rs`: every operator surface accepts
  the four windows.
- `rust/src/db/hot_statements.rs`: the census grows from 49 to 54 statements
  and the cache capacity with it.

## 4. Verification executed

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_global_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Results on macOS arm64, all local (no CI run):

- `on_prem_budgets`: 40 passed. `on_prem_global_budgets`: 18 passed.
  `on_prem_admin_ui`: 15 passed. `on_prem_headless_admin`: 2 passed.
  `database_compatibility`: 13 passed. `build_manifest`: 4 passed.
- The full serial workspace suite reports 98 `test result: ok` lines and zero
  failures; the no-default-features `check` and `clippy` gates pass.
- Tooling: ruff format and check pass, and the tooling suite reports 283 passed
  with 1 skipped. `validate_release_docs.py` reports `pass`.

## 5. Reviews

- **Migration review.** v70 is append-only; v1–v69 are untouched and the
  checksum ledger gains one entry. `build.rs` and
  `db::migrations::tests::canonical_inventory_is_complete_and_immutable` pin the
  chain at 70, and `database_compatibility` extends its chain-head and
  upgrade-span coverage to include v70. The rebuild copies every live column,
  including the `0061` enforcement additions, so no enforcement mode is lost.
  Revision triggers are created after the copy: a trigger attached before it
  would bump `policy_state` once per copied row.
- **Invariant review.** No public capability and no admission-path relaxation.
  A day- or month-only workload writes exactly the two usage rows it wrote
  before, because an anchored usage bucket is written only when the reservation
  recorded an anchor. `models.expose_mode`, the public `FiniteRequest` /
  `CompactAdmittedRequest` shapes, and `/v1/models` are unchanged.
- **Security review.** Periods carry timestamps only; no credential, prompt, or
  raw body reaches the new tables, and diagnostics stay secret-free.
- **Failure review.** Four failure modes are exercised: a denied admission
  opens no period, an expired period is replaced rather than reused, a missing
  anchor on retry fails closed, and the persisted start is monotonic so a
  backwards clock cannot move a period back. The weekly-boundary defect below
  was a hard error, not a silent miscount, which is why the projection could not
  over-admit while it was present.
- **Concurrency review.** Period claim and hold remain one transaction behind
  the existing SQLite gate. A concurrent second claimant cannot move the stored
  start backwards because the upsert is guarded by
  `WHERE excluded.period_start > …`.

### Defect found during verification and fixed

`next_week_boundary` assembled its SQLite modifier as
`'+' || ((CAST(…) + 1) * ?3 || ' seconds')`. In SQLite `||` binds tighter than
`*`, so the `' seconds'` unit was folded into the multiplication and the
modifier became a bare number such as `1209600`, which `datetime()` rejects.
The statement returned NULL, so the first admission after a weekly period ended
failed with `InvalidColumnType` instead of advancing the period. The offset is
now parenthesized, the statement is a named constant, and
`weekly_period_advances_on_the_stored_phase` covers the reset.

## 6. Documentation and operator evidence

- `docs/model-limits.md`: a "Budget windows" section states the four windows,
  the two anchor rules, the created-only-by-admission rule, the retry and
  straddle behaviour, the `(not started)` placeholder, and the period key.
- `architecture/deep-dive-on-prem-user-access.md`: the durable-table row for
  v70, the anchoring ownership paragraph, and a new invariant.
- `architecture/overview.md` and `AGENTS.md`: the schema census moves to v70.
- `plans/subsystems/persistence-roadmap.md`: the schema census moves to v70.
- `CHANGELOG.md`: one entry under "Added" and the weekly-reset defect under
  "Fixed".

## 7. Plan correction

Plan §6 originally required the durable period table to be "keyed like the rule
scope so a model-scoped and a global rule do not share a period". That is
unimplementable against this schema and contradicts the plan's own stable
per-user reset: usage rows are keyed `(user_id, model_id, window,
window_start)`, and a global rule aggregates across models by filtering on
`window_start`, so per-rule-scope periods would tag the same logical window
with several starts and the global cap would under-count. With the operator's
explicit direction, §6 now specifies one period per `(user, window)` and one
per `(window)` at instance scope, and records why.

## 8. Unresolved findings

None at any severity. M003's hard dependency on this milestone is satisfied;
M003 has no implementation plan registered yet, which is a planning gap rather
than a finding against this milestone.

## 9. Disposition

**closed.**

## 10. Registry updates

- `plans/registry.md`: the public-deployment roadmap moves to `active`, both
  ready rows are removed, this closure is registered under "Recently closed",
  and a closure audit records that M003 is unblocked but not promoted because it
  has no implementation plan.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 2 is `closed`
  with this record linked, and milestone 3 is recorded as unblocked.
- `plans/implementation/public-deployment/002-...`: status `implemented`, with
  §6 corrected as described above.
