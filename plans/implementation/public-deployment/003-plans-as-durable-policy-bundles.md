# Public Deployment Milestone 003 — Plans as Durable Commercial Policy Bundles

Status: implemented

Repository baseline: `3ac4f8b8` plus the uncommitted M001/M002 change set in
this worktree (schema head v70; see
`plans/closure/public-deployment/001-status.md` and `002-status.md`).

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-3--plans-as-durable-commercial-policy-bundles`
- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (decisions 4 and 5: EggPool is software, not a service; a charge derives
  only from a settlement record). This plan stores plan pricing **metadata**
  and charges nothing, so it needs no further ADR. Any work that turns that
  metadata into a charge is M007's and needs M007's ADR.

Primary class: capability

## 1. Objective

A named plan bundles model authorization with per-window limits and can be
assigned to a user. Assignment materializes ordinary budget rules and a
policy-profile assignment through one durable transaction, records an audited
version, and leaves enforcement on the existing path.

## 2. Why this milestone is ready

M002 is closed (`plans/closure/public-deployment/002-status.md`), so all four
windows exist and a plan can express `day`, `five_hour`, `week`, and `month`.
The interface it materializes into is stable and already public to the
runtime: `UserBudgetService::set_rule` and `ModelPolicyService::assign_profile`
own their tables and audit behavior today. No open architecture decision
blocks this milestone.

## 3. Current implementation evidence

- `rust/src/user_budget.rs`: `UserBudgetService::set_rule` upserts
  `user_budget_rules` keyed by the unique index
  `idx_user_budget_rules_scope(user_id, ifnull(model_id, ''), window)`;
  `check_initial` / `check_retry` / `rules_exceeded` evaluate every matching
  rule and deny when any rule is exceeded, so limits intersect.
- `rust/assets/db/migrations/0059_user_budgets.sql`, `0061_user_budget_enforcement.sql`,
  `0070_anchored_budget_windows.sql`: the rules table carries `enforcement` and
  the reservation tables carry `five_hour_start` / `week_start`.
- `rust/src/model_policy.rs`: `policy_profiles(version)`,
  `profile_model_rules`, and `assign_profile` upserting
  `user_profile_assignments` (primary key `user_id`, so exactly one profile per
  user). `rust/src/identity.rs` also writes that table when a member is created.
- `rust/assets/db/migrations/0060_user_admin_audit.sql`: a generic
  `user_admin_audit(actor_id, action, target_kind, target_id, created_at)`.
- `rust/src/cli.rs`: `UsersCommand::{Policy, Budget, GlobalBudget, Defaults}`
  subcommand families; `rust/src/server/dashboard/admin.rs` exposes
  `set_user_budget` and `assign_user_profile` with the existing CSRF and
  browser-admin fence.
- Known gap: no plan concept exists. Nothing named `plan` is stored, so an
  operator hand-builds one rule per user and window.

## 4. Invariants that must not regress

- One enforcement path. Admission reads `user_budget_rules` only; no second
  evaluator, no plan-specific check inside the coordinator.
- `local` behavior is unchanged, and an installation that never creates a plan
  stores and evaluates exactly the rows it does today.
- An ad-hoc rule is never destroyed by a plan operation. Assigning a plan adds
  rows; clearing it removes only the rows the plan created.
- Audit rows are append-only. Re-assignment adds history; it never edits it.
- A plan's price and interval are display metadata. Nothing in admission,
  settlement, or diagnostics treats them as money owed (ADR-0013 decision 5).
- Instance ceilings keep intersecting every per-user rule unchanged.
- No credential, prompt, raw body, or cache key enters a plan row, an audit
  row, or a diagnostic.

## 5. Scope

### In scope

- Durable plan storage: definition, per-window limits, per-model authorization
  reference, plan-to-user assignment, and audit.
- A single materialization authority that writes plan-sourced budget rules and
  the referenced policy-profile assignment in one transaction.
- CLI and dashboard surfaces to create, edit, assign, and unassign plans.
- Documentation and a vocabulary guard.

### Explicitly out of scope

- Charging, invoices, proration, taxes, seats, trials, or any money movement.
- Public display of plans on a public page (M005 owns the surface; M003 owns
  the data).
- Self-service plan selection by a member (M006 territory).
- Registration, attestation, and scale work.

## 6. Required production changes

**Storage (migration v71, append-only).** Add:

- `commercial_plans(id, name, description, policy_profile_id, price_microdollars,
  interval, version, created_by, updated_by, created_at, updated_at)` with
  `price_microdollars >= 0`, `interval IN ('none','day','week','month')`, and a
  reference to `policy_profiles(id)` that is nullable (a plan may grant no
  profile change).
- `commercial_plan_limits(plan_id, model_id, window, max_requests, max_tokens,
  max_microdollars, max_concurrent)` keyed by `(plan_id, ifnull(model_id, ''),
  window)`, with `window` constrained to the v70 vocabulary.
- `user_plan_assignments(user_id PRIMARY KEY, plan_id, version, assigned_by,
  displaced_profile_id, created_at, updated_at)`.
- `user_budget_rules` gains `source TEXT NOT NULL DEFAULT 'adhoc' CHECK
  (source IN ('adhoc','plan'))` and `plan_id TEXT`. The rebuild must reproduce
  the live shape including `enforcement` and the v70 anchored columns, and the
  unique index widens to `(user_id, ifnull(model_id,''), window, source)` so one
  ad-hoc and one plan row may coexist for the same window.

Name the tables `commercial_plans` rather than `plans`: `plans/` is this
repository's planning vocabulary, and a bare `plans` table makes every SQL call
site ambiguous to read.

**One authority.** A new `rock-solid` module (suggest
`rust/src/commercial_plan.rs`) owns plan reads, validation, and
materialization. Nothing else may write `source = 'plan'` rows. Materialization
is one transaction: validate the plan and the actor, bump
`user_plan_assignments.version` by compare-and-swap, delete that user's
existing `source = 'plan'` rows, insert the plan's rows, upsert the policy
assignment, and append the audit row.

**Enforcement stays put.** `check_initial`, `check_retry`, `rules_exceeded`,
`current_allowance`, and the admin usage projections are not modified beyond
what the widened unique index requires. A plan therefore intersects with an
ad-hoc rule exactly as an instance ceiling already intersects with a user rule:
the tighter cap wins. That direction is deliberate — a plan can only tighten an
operator's own rule, never loosen it, so a stale ad-hoc rule can never cause
over-service.

**Displaced profile.** `user_profile_assignments` holds one profile per user, so
a plan that references a profile must overwrite the operator's ad-hoc
assignment. Record the displaced profile id on the assignment row and restore it
when the plan is cleared, so clearing a plan does not silently deny a user their
previous model access.

## 7. Ordered work packages

### Work package A — Storage

Intent: v71 carries every durable fact the milestone needs, and nothing is
changed in place.

Required changes: the migration above, its `checksums.json` entry, the
`rust/assets/runtime-manifest.json` re-lock, and the chain-head updates in
`rust/src/db/migrations.rs`, `rust/tests/build_manifest.rs`, and
`rust/tests/database_compatibility.rs`. Update the schema census in `AGENTS.md`,
`architecture/overview.md`, and `plans/subsystems/persistence-roadmap.md`.

Acceptance evidence: `cargo test --test build_manifest` and
`cargo test --test database_compatibility` pass with v71 in the chain and in the
upgrade span; the `user_budget_rules` rebuild preserves `enforcement` and both
anchor columns for pre-existing rows.

### Work package B — Plan service and materialization

Intent: one writer, one transaction, audited versioning.

Required changes: plan CRUD with validation (non-negative limits, at most one
row per `(model, window)`, a window from `BudgetWindow`, a referenced profile
that exists), `assign`, `unassign`, and `materialize`. Every mutation appends a
`user_admin_audit` row with `action` in `plan.create`, `plan.update`,
`plan.assign`, `plan.unassign`, `target_kind = 'plan'`.

Acceptance evidence: assigning a two-window plan writes exactly those rule rows
plus the profile assignment; a failure injected mid-transaction leaves no rule
row, no assignment, and no audit row; re-assigning the same plan twice does not
duplicate rows.

### Work package C — Enforcement and projection parity

Intent: prove the milestone added no second engine.

Required changes: none to the evaluation functions. Extend
`current_allowance` and the admin usage rows to report which source each rule
came from, so an operator can tell a plan cap from an ad-hoc cap.

Acceptance evidence: a test admits under an ad-hoc cap alone, under a plan cap
alone, and under both, and shows the tighter cap decides; the instance ceiling
still intersects; `/api/user-budget` remains a stable shape apart from the added
source label.

### Work package D — CLI

Intent: the operator can manage plans without the dashboard.

Required changes: `eggpool users plan {create,update,list,show,assign,unassign}`
mirroring the existing `users budget` argument style (`--actor`, explicit
`--window`, `--model-id`), with non-zero exit codes and actionable messages.

Acceptance evidence: binary-spawn tests via `env!("CARGO_BIN_EXE_eggpool")`
cover create, assign, assign to an unknown plan, and unassign; output contains
no secret.

### Work package E — Dashboard

Intent: an administrator can see and assign plans in the browser.

Required changes: a plans page listing each plan with its windows and limits,
and assignment controls on the users page, using the existing CSRF field and
browser-admin fence. Post/redirect/get, no inline mutation.

Acceptance evidence: the admin UI test target exercises assign and unassign
through the form path; a member is refused; a cross-site POST is rejected by the
existing origin check.

### Work package F — Documentation and guards

Intent: the vocabulary stays single-sourced and the operator has instructions.

Required changes: `docs/model-limits.md` (plans section), the CLI reference,
`CHANGELOG.md`, and a guard that the four windows reachable from a plan are
exactly `BudgetWindow::ALL` and that only the plan module writes
`source = 'plan'`.

Acceptance evidence: the guard fails when a fifth window is added to a plan
surface or when a second module inserts a plan-sourced rule.

## 8. Failure, cancellation, restart, contention semantics

- Partial failure: materialization is one transaction; a failure at any step
  rolls back rules, assignment, and audit together.
- Duplicate delivery: assignment is idempotent through the unique index and the
  version compare-and-swap; a retried assign with a stale version fails closed
  with a conflict rather than silently overwriting a newer assignment.
- Restart: plan rows, rules, assignments, and audit are durable. Startup
  reconciliation is untouched and converges exactly as it does today.
- Cancellation: no request-path change, so a cancelled request releases its
  slot through the existing rule.
- Stale generations: a plan change publishes a new `policy_state` revision
  through the existing rule triggers, so an in-flight request keeps the snapshot
  it admitted under.
- Deleting a plan that is still assigned must be refused, not cascaded.

## 9. Compatibility and migration

Backward compatible by construction: no plan exists until an operator creates
one, so every existing installation keeps ad-hoc rules only. A configuration
file needs no new key. `user_budget_rules` gains columns with defaults, so an
old database upgrades in place and an old row reads as `source = 'adhoc'`.
There is no automatic downgrade: rolling back means restoring the pre-v71
database, which is the existing migration contract.

## 10. Required tests

New target `rust/tests/on_prem_plans.rs` (serial, `--test-threads=1`):

- materialization writes exactly the plan's windows and no others;
- a failure injected mid-materialization leaves zero plan rows, zero
  assignments, and zero audit rows;
- re-assignment bumps the version, appends an audit row, and does not duplicate
  rule rows;
- unassign removes only `source = 'plan'` rows and restores the displaced
  profile;
- a user with no plan is byte-identical in behavior to the baseline;
- plan and ad-hoc caps intersect and the tighter one denies;
- an instance ceiling still intersects a plan cap;
- a plan using `five_hour` and `week` uses the v70 anchors and records them on
  the reservation;
- a disabled user keeps plan rows, matching existing budget behavior;
- deleting an assigned plan is refused.

Migration/compat: `rust/tests/database_compatibility.rs` (chain head v71,
upgrade span), `rust/tests/build_manifest.rs` (count and manifest).

CLI and dashboard: binary-spawn tests plus the admin UI target.

Guard: `tests/tooling/test_plan_bundle_vocabulary.py`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test on_prem_plans -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets --test on_prem_global_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/model-limits.md`: what a plan is, its windows, and that price metadata
  is not an invoice.
- `docs/cli-reference.md`: the `users plan` family.
- `architecture/deep-dive-on-prem-user-access.md`: the new tables, the single
  materialization writer, and the no-second-engine rule.
- `architecture/overview.md`, `AGENTS.md`, `plans/subsystems/persistence-roadmap.md`:
  schema census to v71.
- `CHANGELOG.md`: one entry under Added.

## 13. Acceptance criteria

- An operator creates a plan once and assigns it to many users.
- Assignment is atomic and audited; re-assignment is versioned and adds
  history.
- A user with no plan behaves exactly as before.
- Effective limits for a user with a plan are computed by the existing
  evaluator, with no plan-specific branch in admission.
- Clearing a plan restores the user's previous profile and ad-hoc rules.
- No charge, invoice, or settlement record is produced from a plan.

## 14. Stop conditions

Stop and report rather than improvise when:

- the operator needs a plan to *loosen* an existing ad-hoc rule (the
  intersection model cannot express that and needs an accepted decision);
- a plan needs to grant access that `policy_profiles` cannot already express;
- the work starts to touch settlement or pricing semantics (that is M007);
- the `user_budget_rules` rebuild cannot preserve the v70 shape without
  hand-editing the live schema;
- a reviewer requires a second enforcement path.

## 15. Closure evidence required

- Requirement-to-evidence matrix covering every section 13 statement.
- The v71 migration with its checksums and manifest re-lock, plus
  `database_compatibility` and `build_manifest` results.
- Proof that no second evaluator exists, citing the evaluator call sites.
- An injected-failure rollback result and a concurrent-assignment result.
- Commands actually run, labelled local; `not measured` where a claim was not
  measured.
- Docs and guard evidence.

## 16. Handoff notes

- Build on the M001/M002 change set; the schema head is v70, not v69.
- Rust tests run serial; the repository requires `--test-threads=1`.
- `plans/` is append-only: use a new migration, never edit v1–v70.
- Do not revive or overload `dashboard.themes_dir` or `dashboard.public` here.
- Keep the plan's price metadata out of every diagnostic that could be mistaken
  for an amount owed.
