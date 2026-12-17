# Public Deployment Milestone 021 — Console plan authoring and a pricing page built from real prices

Status: implemented

Repository baseline: `d2559775` (clean tree, branch `feat/routing-exposure-provider-family-correction`)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-21--console-plan-authoring-and-a-pricing-page-built-from-real-prices`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0023-console-plan-authoring-and-public-price-publication.md`
  (accepted; widens ADR-0017 decision 7 for a listed plan)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (decisions 1–6 and 8 in force)
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`

Primary class: capability

## 1. Objective

One bounded outcome: an operator authors and prices a plan in the console, lists
it, and the public pricing page renders that plan's offer beside the metered
rates the active tariff revision actually charges — with no provider identity and
no plan internals published.

## 2. Why this milestone is ready

M003 (durable commercial plans) and M015 (console-editable public site) are
closed, so both stores and both administrative patterns exist. ADR-0023 is
accepted. No migration is required: `commercial_plans` and
`commercial_plan_limits` carry every offer field, and
`billing_tariff_revisions` carries every rate field. The only new surface is two
administrative POST routes and one public read.

## 3. Current implementation evidence

- `rust/src/commercial_plan.rs` — `CommercialPlanService::create` and
  `update` are complete, admin-fenced, audited (`plan.create`,
  `plan.update`), and reachable only from `rust/src/runtime.rs`.
  `parse_limit_spec` defines the limit grammar shared with the CLI.
- `rust/src/server/dashboard/admin.rs` — `plans_page` reads plans, details,
  assignments, and listing flags; `render_plans_admin` renders read-only
  details plus the listing toggle and assignment forms.
- `rust/src/server/dashboard/site.rs` — `set_plan_public_listing` is the
  existing administrative write pattern (CSRF, admin fence, audit).
- `rust/src/public_site_content.rs` — `PublicPlan` deliberately drops limits
  and profile; `listed_plans` reads the listed rows.
- `rust/src/server/public_site.rs` — `site_pricing` renders page copy, a
  four-column plan table, and a note; it never reads the tariff.
- `rust/src/billing/tariff.rs` — `list` returns the highest revision and its
  rows; `set_path` writes a new revision. `MICRODOLLARS_PER_MILLION` in
  `rust/src/billing/settlement.rs` fixes the price unit.
- `rust/src/server/mod.rs` — `/admin/plans` (GET) and
  `/admin/plans/listing` (POST) are the only plan routes.

## 4. Invariants that must not regress

- The public route set, the three public gates, and the operator-public profile
  check are unchanged; the public surface stays out of
  `is_unconditionally_public`.
- A public projection never selects or renders `provider_id`, `account_id`,
  `cost_microdollars`, a request id, an error message, or an account name.
- A listed plan publishes no `policy_profile_id`, no `enforcement`, and no
  actor identity.
- Plan authoring keeps one authority: the service, its validation, its audit
  actions, and its browser session fence.
- The public page performs no aggregate scan and exposes no caller-controlled
  window.
- Every stored price stays display metadata; nothing charges anybody.
- `local` behaviour is unchanged.

## 5. Scope

### In scope

- A create form and a per-plan edit form on `/admin/plans`, both posting
  through the existing service with the browser session fence.
- A reviewed offer projection on `PublicPlan` (window, model scope, request,
  token, concurrency, and spend caps) and its SQL read.
- A provider-free rate projection over the active tariff revision, with an
  upper-bound marker when a model's providers disagree.
- A pricing page rebuilt as plan cards, an offer block, a rate table, and a
  call to action that follows the registration setting.
- The stylesheet additions those blocks need.
- Unit, integration, migration-free guard tests, and documentation.

### Explicitly out of scope

- A public plan-detail route, a checkout link, tax or invoice display.
- Per-provider rate comparison or provider names.
- Any change to the settlement boundary, the tariff revision semantics, or the
  ledger.
- A general content editor; the page set stays at eight slugs.

## 6. Required production changes

1. `rust/src/public_site_content.rs` — `PublicPlanLimit`, `PublicRate`,
   the widened `PublicPlan`, a grouped limits read, and the active-revision
   rate projection. The money fields are `i64` microdollars; the projection
   omits provider, account, cost, profile, and enforcement.
2. `rust/src/server/dashboard/site.rs` — `create_plan` and `update_plan`
   handlers: CSRF, admin fence, limit-line parsing through `parse_limit_spec`,
   service call with `with_browser_admin_session`, redirect to
   `/admin/plans`, typed refusal on invalid input.
3. `rust/src/server/mod.rs` — the two POST routes.
4. `rust/src/server/dashboard/render/admin.rs` — the create form, the edit
   form, the canonical limit serialization, and a statement of exactly what a
   listed plan publishes.
5. `rust/src/server/public_site.rs` — `render_plan_cards`,
   `render_rate_table`, and the rebuilt `site_pricing`.
6. `rust/src/public_site.rs` — the plan-card and rate-table rules.

## 7. Ordered work packages

### Work package A — Projections

Intent: make the offer and the rates readable without widening disclosure.

Required changes: `PublicPlanLimit`, `PublicRate`, the widened
`PublicPlan`, a single grouped limits query, and the active-revision rate
query with per-model aggregation and the upper-bound marker.

Acceptance evidence: unit tests for grouping, maximum-component selection, the
free path, and the empty revision; a guard that the SQL names none of the
forbidden columns.

### Work package B — Console authoring

Intent: price and describe a plan without shell access.

Required changes: create and edit handlers, routes, forms, limit serialization,
and a visible statement of the publication boundary.

Acceptance evidence: an integration test creates a plan with a limit, sees the
audit row, edits the price, and sees the public page change; a refusal test for
an invalid limit line leaves the stored plan unchanged.

### Work package C — Public pricing page

Intent: a visitor compares plans by what they include and sees what metered
usage costs.

Required changes: card grid, offer block per plan, rate table, CTA, and the
price/rate captions.

Acceptance evidence: the rendered HTML carries the plan name, price, interval,
caps, and model scope; carries the active revision's rates; carries no provider
id, no profile id, and no `enforcement`; and links to registration only when
registration is enabled.

### Work package D — Guards, docs, closure

Intent: make the boundary executable and recorded.

Required changes: tooling guards, documentation updates, the closure record,
and the registry and roadmap disposition.

Acceptance evidence: the full matrix is green and the guard fails if a
forbidden column returns.

## 8. Failure, cancellation, restart, contention semantics

The create and update handlers run one transaction each through the service, so
a partial plan cannot be stored. A duplicate plan id fails closed on the primary
key and is reported as an invalid plan. An invalid limit line refuses before any
write. The public reads are independent and tolerate a missing tariff revision
by omitting the table, exactly as a failed plan read already omits the plan
block. No new task, lock, or cache is introduced; a restart changes nothing.

## 9. Compatibility and migration

No migration. Existing listed plans gain an offer block; a plan with no limits
renders its price and no offer list. Existing tariff rows become visible when
the page renders; an empty revision renders no table. The CLI grammar is
unchanged and remains the same function the console calls.

## 10. Required tests

- `rust/src/public_site_content.rs` unit tests: limit grouping, maximum
  component selection, the free flag, and the empty revision.
- `rust/tests/public_site.rs`: the pricing page renders cards, caps, rates, and
  the CTA; it renders no provider id and no profile id.
- `rust/tests/on_prem_admin_ui.rs`: create and edit through the console routes,
  audit rows, refusal on a bad limit line, and the public page reflecting an
  edit.
- `tests/tooling/test_public_pricing.py`: the SQL and the renderer carry no
  forbidden column; the create and edit routes exist; no configuration leaf is
  added.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

`docs/api-reference.md` (the public pricing projection),
`docs/deployment.md` (authoring a plan in the console),
`architecture/overview.md` and `architecture/deep-dive-dashboard.md` (the
plan editor and the public rate projection), `CHANGELOG.md`, and `AGENTS.md`
where the public-surface conventions are stated.

## 13. Acceptance criteria

- An administrator creates a plan with a price, an interval, and at least one
  limit from `/admin/plans`, with no shell access.
- The plan is absent from `/site/pricing` until it is listed, and appears with
  its name, price, interval, and caps once listed.
- The page shows the active revision's per-model input, output, cache-read, and
  cache-write rates per million tokens.
- A model served by two providers at different rates publishes the higher rate
  and the upper-bound marker.
- No page or projection carries a provider id, an account id, a cost, a profile
  id, or an enforcement mode.
- The call to action is registration when registration is enabled and sign-in
  otherwise.
- The full matrix is green.

## 14. Stop conditions

Stop and record rather than proceed if: publishing the offer would require
publishing a profile or an enforcement mode; the rate projection cannot omit
provider identity without losing the price; a migration would be needed; or the
console path would bypass the service's validation, audit, or session fence.

## 15. Closure evidence required

A closure record at `plans/closure/public-deployment/021-status.md` with the
requirement-to-evidence matrix, the projection and route evidence, the
verification commands and their results, the disclosure review, the
documentation updates, and the registry and roadmap disposition.

## 16. Handoff notes

The riskiest edit is the public projection: a convenience field added to
`PublicPlan` or `PublicRate` can leak provider or profile facts that the SQL
guard will catch but a reviewer may not. Keep the structs narrower than the
tables. The second hazard is the limit textarea: the browser must submit the
same grammar the CLI accepts, and the editor must round-trip a stored plan
without inventing a default cap.
