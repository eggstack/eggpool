# Public Deployment Milestone 003 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/003-plans-as-durable-policy-bundles.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch
  `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.
  It shares a worktree with the Routing Policy M005 and Request Admission M010
  change sets, which are separate and untouched by this record.

## 1. Executive finding

An operator can now define a plan once and assign it to many users. A plan
bundles model authorization with per-window limits, and assignment
materializes ordinary budget rules plus a policy-profile assignment in one
transaction. Admission keeps exactly one evaluator: the plan-sourced rows are
ordinary `user_budget_rules` rows that carry a `source`, so a plan can only
*tighten* an operator's own rule and never loosen it. Clearing a plan removes
only the rows the plan created and restores the profile the plan overwrote.
Every mutation is audited, re-assignment is versioned, and a plan's price and
interval are display metadata that never becomes an invoice.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A plan is defined once and assigned to many users | `rust/tests/on_prem_plans.rs::materialization_writes_exactly_the_plan_windows` | pass | One plan, many users, one materialization path |
| Assignment is atomic and audited | `rust/tests/on_prem_plans.rs::an_injected_failure_rolls_the_materialization_back` | pass | A trigger injected mid-materialization leaves zero plan rules, zero assignments, and zero assignment audit rows |
| Re-assignment is versioned and adds history | `rust/tests/on_prem_plans.rs::reassignment_bumps_the_version_and_appends_audit`, `a_stale_expected_version_fails_closed` | pass | The version bumps, the audit row is appended, the rule rows are not duplicated, and a stale version fails closed |
| Clearing restores the previous profile | `rust/tests/on_prem_plans.rs::unassign_removes_only_plan_rows_and_restores_the_displaced_profile` | pass | The displaced profile is recorded and restored |
| A user with no plan behaves exactly as before | `rust/tests/on_prem_plans.rs::a_user_without_a_plan_is_unchanged` | pass | No rule rows, no assignment, no audit row |
| A plan can only tighten | `rust/tests/on_prem_plans.rs::plan_and_adhoc_caps_intersect_and_the_tighter_one_denies` | pass | Ad-hoc 5 / plan 2 denies; ad-hoc 2 / plan 5 denies; ad-hoc 5 / plan 5 admits |
| The instance ceiling still intersects | `rust/tests/on_prem_plans.rs::an_instance_ceiling_still_intersects_a_plan_cap` | pass | A plan cap of 10 does not defeat an instance ceiling of 1 |
| An ad-hoc rule is never destroyed by a plan operation | `rust/tests/on_prem_plans.rs::an_adhoc_rule_survives_a_plan_assignment_and_is_never_destroyed` | pass | The ad-hoc mutation is scoped to `source = 'adhoc'` |
| An assigned plan cannot be deleted | `rust/tests/on_prem_plans.rs::deleting_an_assigned_plan_is_refused` | pass | The refusal is typed; an unassigned plan is deleted |
| The operator can see which source a cap came from | `rust/tests/on_prem_plans.rs::the_projection_reports_the_rule_source` | pass | The rule and allowance projections carry the source |
| No charge, invoice, or settlement record is produced | `rust/src/commercial_plan.rs`; the plan tables carry no settlement column; `tests/tooling/test_plan_bundle_vocabulary.py` | pass | The price and the interval are display metadata only |
| There is no second evaluator | `tests/tooling/test_plan_bundle_vocabulary.py::test_the_admission_evaluator_reads_every_source`, `test_only_the_plan_module_inserts_plan_sourced_rules` | pass | The admission reader does not filter by source and knows nothing about plans |
| The operator can manage plans | `eggpool users plan create|update|list|show|assign|unassign|remove`; the dashboard Plans page at `/admin/plans` | pass | Both surfaces use the same service |
| The storage contract holds | `rust/assets/db/migrations/0071_commercial_plans.sql`; `rust/tests/database_compatibility.rs`; `rust/tests/build_manifest.rs` | pass | The chain head is v71; the v70 rule shape, including the enforcement column and the revision triggers, is preserved |

## 3. Production implementation evidence

- `rust/assets/db/migrations/0071_commercial_plans.sql`: the three plan
  tables and the `user_budget_rules` rebuild that adds `source` and
  `plan_id` and widens the unique scope index to include `source`. The
  rebuild reproduces the v70 shape exactly, so an existing installation
  upgrades in place and every pre-existing row reads as an ad-hoc rule.
- `rust/src/commercial_plan.rs`: the single authority for plan reads,
  validation, and materialization. It is the only module that writes a
  plan-sourced rule.
- `rust/src/user_budget.rs`: `BudgetRuleSource`, the source label in the
  rule and allowance projections, and the ad-hoc mutations scoped to
  `source = 'adhoc'`.
- `rust/src/cli.rs` and `rust/src/runtime.rs`: the `users plan` family.
- `rust/src/server/dashboard/admin.rs`, `render/admin.rs`, `render/layout.rs`,
  and `rust/src/server/mod.rs`: the Plans page and its assignment controls.
- `rust/assets/db/migrations/checksums.json` and
  `rust/assets/runtime-manifest.json`: re-locked for v71.

## 4. Verification executed

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test on_prem_plans -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets --test on_prem_global_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Results on macOS arm64, all local (no CI run):

- `on_prem_plans`: 14 passed. `on_prem_budgets`: 40 passed.
  `on_prem_global_budgets`: 18 passed. `database_compatibility`: 13 passed.
  `build_manifest`: 4 passed.
- The full serial workspace suite reports 101 `test result: ok` lines and 1387
  passed tests with zero failures, and the tooling suite reports 297 passed and
  1 skipped.

## 5. Defects found during verification and fixed

- The widened unique scope index broke the ad-hoc upsert, whose conflict
  target named the old three-column key. The conflict target now names the
  four-column key explicitly and the ad-hoc removal is scoped to
  `source = 'adhoc'`.
- The hot-statement census proves that the admission reader still selects
  every applicable rule, with no source filter, so the intersection model
  holds without a second evaluator.

## 6. Plan corrections and deviations

- **Plan location.** The plan said the dashboard assignment controls live on
  the users page. They live on the Plans administration page instead, which
  lists every plan with its windows and limits and the current assignments.
  This is a file-level choice; the invariant (post/redirect/get, the existing
  CSRF field, the browser-admin fence) is unchanged.
- **Limit grammar.** The plan did not fix a command-line grammar for a plan
  limit. The implementation uses a comma-separated `key=value` list
  (`window=day,max_requests=100`) and parses it in
  `crate::commercial_plan::parse_limit_spec`, which the CLI and any future
  surface share.
- **Schema head.** The plan assumed v70 as the baseline. M005 ships no
  migration, so the head after this milestone is v71, which is this
  milestone's own migration.

## 7. Documentation and operator evidence

- `docs/model-limits.md`: the plans section, including that a plan can only
  tighten and that the price is display metadata.
- `docs/cli-reference.md`: the `users plan` family.
- `architecture/deep-dive-on-prem-user-access.md`: the new tables, the
  single materialization writer, and the no-second-engine rule.
- `architecture/overview.md`, `AGENTS.md`, and
  `plans/subsystems/persistence-roadmap.md`: the schema census moves to v71.
- `CHANGELOG.md`: one `Added` entry.
- `tests/tooling/test_plan_bundle_vocabulary.py`: five guards for the window
  vocabulary, the single writer, the single evaluator, the materialization
  authority, and the migration shape.
