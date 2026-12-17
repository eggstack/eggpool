# ADR-0023: Console plan authoring and the public price publication boundary

Status: accepted

Date: 2026-12-04

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (decisions 1–6 and 8 remain in force; decision 7's listing flag and price
  stay, and this record widens what a listed plan publishes)
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  (the settlement boundary; a published rate is a list price, never a charge)
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged)

## Context

ADR-0017 decision 7 gave `commercial_plans` a public listing flag and made the
pricing page render a listed plan's name, description, price, and interval. That
was the right boundary for a page whose job was to say what an operator charges
in principle. It is not enough for a page whose job is to sell.

Two facts stay private today. **The offer** — what a plan includes — lives in
`commercial_plan_limits` as per-window caps, and `PublicPlan` deliberately drops
it, on the reasoning that limits describe the operator's internal entitlement
model rather than an offer. **The metered rate** lives in
`billing_tariff_revisions` as per-provider, per-model token prices, reachable
only from the authenticated billing page. Neither appears on a public page, so a
visitor sees a plan price with no statement of what it buys and no statement of
what metered usage costs.

A second gap is authoring. `CommercialPlanService::create` and `update` are
complete, audited, and admin-fenced, but their only caller is the CLI
(`rust/src/runtime.rs`). The console renders plans read-only and can only list,
unlist, or assign them. An operator running a public instance still edits prices
over SSH.

Publishing the offer and the rate widens anonymous disclosure, and adding a
console write path widens the administrative surface. Both are decisions that
outlive one milestone, so they are recorded here rather than inside a plan.

## Decision drivers

- An operator must be able to create and price a plan without shell access.
- A published plan must state what a buyer gets, not only what it costs.
- The metered rate the operator actually charges must be visible beside the
  plans, because that is the price most requests pay.
- Provider and account identity stay unpublished, as ADR-0017 decision 5
  requires.
- No new configuration leaf, no second store, and no migration: the existing
  tables already carry every field.
- The public page stays a bounded read: a small indexed query per request, no
  aggregate scan, no caller-controlled window.

## Considered options

### Option A — Keep authoring in the CLI and publish nothing further

Preserves the current disclosure boundary exactly and adds no administrative
surface. It does not satisfy the requirement that started this work: an operator
still cannot change a price from the console, and a visitor still cannot learn
what a plan includes.

### Option B — Publish every plan column

Render the profile reference, the enforcement mode, and every cap. Maximum
transparency. It also publishes the entitlement model (which profile a plan
grants), the admission semantics (`hard` versus `estimated`), and a second money
number with no label distinguishing it from the price. That is disclosure the
operator did not ask for and cannot switch off per field.

### Option C — Console authoring through the existing service, plus reviewed offer and rate projections

Add the console forms on `/admin/plans`, backed by the same
`CommercialPlanService` the CLI uses, so validation, audit, and the browser
session fence stay single-sourced. Publish a reviewed subset of a listed plan's
limits and a provider-free projection of the active tariff revision.

This keeps one authoring authority, one audit vocabulary, and one enforcement
path. It adds two public reads that are small and indexed, and it requires the
operator to see, in the editor, exactly what will be published.

### Option D — Generate a static price page at build time

No per-request read at all. The page is stale the moment a price changes, and
the price would exist in two places. It also cannot reflect the listing flag
without a rebuild.

## Decision

### 1. The console is the primary plan-authoring surface

`/admin/plans` gains a create form and a per-plan edit form. Both call
`CommercialPlanService::create` and `update` with
`with_browser_admin_session`, so the browser session fence, the administrator
check, the `plan.create`/`plan.update` audit rows, and the limit validation
remain exactly what the CLI path already enforces. The CLI stays as a scriptable
equivalent; it is no longer the only path.

The limit grammar is the existing `parse_limit_spec` grammar — one
comma-separated `key=value` line per limit — so the browser and the CLI cannot
drift into two dialects. The editor pre-fills each plan's stored limits in that
same grammar.

### 2. A listed plan publishes its offer, not its policy

A publicly listed plan publishes, per limit: the window, the optional model
scope, the request cap, the token cap, the concurrency cap, and the spend cap.
The spend cap is published with an explicit label that it is a cap and not a
charge, because it is the fact a buyer compares and the fact most easily
mistaken for a price.

It does not publish `policy_profile_id` (which profile a plan grants is the
operator's entitlement model), `enforcement` (admission semantics), the plan
version, or the creating and updating actors.

### 3. The active tariff revision publishes per-model rates, never provider identity

The pricing page reads the highest revision in `billing_tariff_revisions` and
projects it per model. `provider_id` and `account_id` never enter the public
struct, the SQL projection, or the rendered page.

A model served by several providers at different rates publishes the highest
component rate and is marked as an upper bound. Routing is load-based, so a
visitor cannot choose the cheaper provider; quoting the highest rate is the
honest bound rather than a marketing number. A model whose active rows are all
free publishes as free.

Rates are microdollars per million tokens, which is the unit settlement already
uses (`MICRODOLLARS_PER_MILLION` in `rust/src/billing/settlement.rs`), formatted
as currency per million tokens.

### 4. The page states the relationship between the two prices

The plan price is quoted per its interval and remains display metadata. The
rate table is the metered list price. The page carries the existing note that a
listed price is not an invoice, and the rate table's caption says the same for
rates. No figure on the page is a stored cost, a settlement amount, or a margin.

### 5. The call to action follows the deployment's intake

When self-service registration is enabled the pricing page offers
`/site/register`; otherwise it offers `/login`. It never links to an
authenticated checkout from an anonymous page, and it never renders a plan as
purchasable when no payment path is configured.

### 6. No migration, no configuration leaf, no new store

`commercial_plans`, `commercial_plan_limits`, and
`billing_tariff_revisions` already carry every published field. The only new
routes are administrative POSTs; the only new public read is one indexed query
over the active tariff revision.

## Consequences

### Positive

- An operator prices and describes a plan from the console, and the public page
  reflects it on the next request.
- A visitor can compare plans by what they include and see the metered rate on
  the same page.
- Authoring, audit, validation, and enforcement stay single-sourced.

### Negative

- Listing a plan now publishes its caps. An operator who wants a plan priced but
  opaque can leave it unlisted.
- Two money figures on one page (price and spend cap) need careful labelling;
  the renderer labels both and names each window.
- The public pricing page performs one more small read than before.

### Neutral or deferred

- Per-provider price comparison stays unpublished by decision, not by omission.
- A public plan-detail route, a checkout link, and tax or invoice display are
  out of scope.

## Compatibility and migration

No migration. No configuration key. Existing listed plans gain the offer block
and existing rates become visible as soon as the page renders; an operator who
does not want that unlists the plan or clears the tariff. The CLI grammar and
the console grammar are the same function.

## Security and reliability implications

The public projection selects no provider id, account id, cost, request id, or
error text, and the guard test asserts those column names never appear in the
pricing SQL. The administrative forms require an administrator session, a valid
CSRF token, and a live browser session fence, and they write the same audit rows
the CLI writes. The rate read is bounded by the active revision and the number
of priced models; it is not a scan over `requests`.

## Verification

- A guard asserts the public rate projection and the public offer projection
  contain no `provider_id`, `account_id`, `cost_microdollars`,
  `policy_profile_id`, or `enforcement`.
- An integration test creates a plan with limits through the console route,
  asserts the audit row, asserts the plan appears on `/site/pricing` with its
  caps, and asserts the rate table carries the active revision's prices.
- A test asserts a model with two providers at different rates publishes the
  higher rate and the upper-bound marker.
- A test asserts an unlisted plan is absent from the public page and a listed
  plan's profile reference is absent from the HTML.

## Supersession

None. ADR-0017 decision 7's listing flag and plan price remain in force; this
record widens the published columns for a listed plan and adds console
authoring.
