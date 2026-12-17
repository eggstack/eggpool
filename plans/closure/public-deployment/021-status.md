# Public Deployment Milestone 021 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/021-console-plan-authoring-and-public-pricing.md`

Source decision record:

- `plans/adrs/ADR-0023-console-plan-authoring-and-public-price-publication.md`
  (accepted; extends ADR-0017 decision 7 for a listed plan without superseding
  that record)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-21--console-plan-authoring-and-a-pricing-page-built-from-real-prices`

Repository baseline reviewed: `d2559775` on branch
`feat/routing-exposure-provider-family-correction`, plus the uncommitted M021
change set on the working tree.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above. No
  commit was requested for this milestone.

## 1. Executive finding

An operator can now price a plan and publish it without a shell, and the public
pricing page states the offer and the metered rates the instance actually
charges. Both halves of that sentence were previously missing: plans were
authorable only through `eggpool users plan create|update`, and
`/site/pricing` rendered a plan's name, description, price, and interval while
never reading `billing_tariff_revisions` at all — so an instance could publish
a price list and a tariff that disagreed, with no page comparing them.

**Authoring moved; authority did not.** `/admin/plans` gains a create form and
a per-plan edit form. Both handlers pass the CSRF check and the administrator
fence and then call `CommercialPlanService` under
`with_browser_admin_session`; neither writes a table. Validation, the
`plan.create`/`plan.update` audit rows, and the version bump therefore stay
single-sourced with the CLI, and the console's limit textarea accepts exactly
the `parse_limit_spec` grammar the CLI accepts — a browser and a terminal
cannot drift, and an edit round-trips a stored plan through that same grammar
instead of inventing a default cap.

**The page publishes an offer, not a policy.** `listed_plans` reads the listed
plans with one `LEFT JOIN commercial_plan_limits` and groups in Rust; it
selects no `policy_profile_id` and no `enforcement`. A plan card carries the
price, the interval, the description, and one line per limit naming the request,
token, concurrency, and spend caps with their window and model scope. The spend
cap is worded *"a N usage cap"* because it is the figure a buyer compares, and
it is never phrased as a charge. The action follows the instance's intake:
registration when `[registration].enabled` is set, sign-in otherwise.

**Rates are published without a provider.** `public_rates` reads the highest
`billing_tariff_revisions` revision and aggregates per `model_id` alone. It
never selects `provider_id`, because routing is load-based and a visitor cannot
choose a cheaper provider — a name with no choice behind it would mislead. When
providers disagree on a component within that revision, the published value is
the highest and the row carries an upper-bound marker, so the number on the page
is never lower than what any serving provider would charge.

**No migration, no configuration leaf, no second store.** Every published field
already existed in `commercial_plans`, `commercial_plan_limits`, and
`billing_tariff_revisions`. The schema stays at v80, the stored page vocabulary
stays at eight slugs, the documentation vocabulary at six code-owned topics, and
the public route set and its three gates are untouched.

The closure found and fixed three defects that the implementation's own focused
tests had passed over: seven strict-Clippy findings, a formatting pass, and a
type-system guard that caught two new rules naming the monospace stack outside
the allowlist. All three are section 2's *defects found during closure*.

## 2. Requirement-to-evidence matrix

| Exit condition | Evidence |
|---|---|
| An administrator creates a plan with a price, an interval, and a limit from `/admin/plans`, with no shell access | `rust/tests/on_prem_admin_ui.rs::an_administrator_authors_and_updates_a_plan_from_the_console` posts to `/admin/plans/create`, asserts `303`, reads the stored plan, and asserts the `plan.create` audit row |
| A plan is absent from `/site/pricing` until listed | `rust/tests/public_site.rs::a_listed_plan_appears_publicly_and_an_unlisted_one_does_not` |
| A listed plan publishes its price, interval, caps, and model scope | `rust/tests/public_site.rs::the_pricing_page_publishes_the_plan_offer_and_the_active_rates` asserts `100 requests`, `5,000,000 tokens`, `4 concurrent requests`, `a 60 usage cap`, and `per day` |
| The page shows the active revision's four per-model rates | the same test asserts `Metered rates` and the model row; `public_rates` is the only source |
| Two provider rates for one model publish the higher value and the upper-bound marker | the same test inserts two provider rows at revision 1 — output prices 12 and 20 — and asserts `upper bound` and `>20<`, then asserts neither provider id appears |
| No page or projection carries a provider id, a profile id, or an enforcement mode | the same test's forbidden-substring sweep; `tests/tooling/test_public_pricing.py::test_the_public_offer_projection_carries_no_policy_fact`, `::test_the_public_rate_projection_is_provider_free`, `::test_the_public_rate_struct_carries_no_provider_field` |
| The call to action follows the registration setting | `render_plan_cards` selects `/site/register` or `/login` from `state.server.registration().is_some()`; `tests/tooling/test_public_pricing.py::test_the_pricing_page_publishes_cards_and_rates` |
| Authoring cannot bypass the service | `tests/tooling/test_public_pricing.py::test_plan_authoring_stays_on_the_audited_service` asserts `with_browser_admin_session`, `.create(`/`.update(`, the CSRF and admin checks, and the shared `parse_limit_spec` |
| A spend cap is labelled a cap, not a price | `tests/tooling/test_public_pricing.py::test_a_spend_cap_is_labelled_as_a_cap_not_a_price` |
| An invalid submission leaves stored state unchanged | `rust/tests/on_prem_admin_ui.rs` asserts a zero cap returns `400` and the stored price is unchanged |
| A `local` instance is behaviourally identical | no route, gate, profile, or configuration change; the workspace checks and lints with and without the default feature set, and the suite passes with it, which is what CI runs |

### Defects found during closure and fixed before publication

1. **Seven strict-Clippy findings in the new code.** `plan_fields` took eight
   arguments, five `html_escape(&...)` calls carried needless borrows, and one
   `% 3 == 0` reimplemented `is_multiple_of`. Fixed by grouping the form fields
   into `PlanFormFields`, dropping the borrows, and using the standard method.
   `cargo clippy --workspace --all-targets -- -D warnings` and its
   `--no-default-features` twin are both clean.
2. **The type-system guard caught two new rules.** The plan-card price and the
   upper-bound marker named `var(--site-mono)`. A published price is a metric
   and an upper-bound marker is a label — the two roles the guard's own comment
   allows — so `MONO_SELECTORS` now names `.site-plan-price` and
   `.site-rate-bound`. This is a deliberate allowlist extension for the roles
   the rule already admitted, not a bypass: the guard still fails a headline in
   monospace.
3. **Formatting drifted in the new test code**, which `cargo fmt --all` through
   `cargo fmt --all -- --check` now covers.

## 3. Production implementation evidence

| File | What it now owns |
|---|---|
| `rust/src/public_site_content.rs` | `PublicPlan` (line 171) widened with `limits`, `PublicPlanLimit` (192), `PublicRate` (214), the grouped `listed_plans` read, the provider-free `public_rates` read with `MAX(revision)` and the upper-bound rule, and the private `PublicRateRow` (916) helper |
| `rust/src/server/dashboard/site.rs` | `PlanAuthoringForm`, `plan_definition`, `create_plan`, `update_plan`: CSRF, admin fence, bounded fields, non-negative price, `parse_interval`, `parse_limit_spec` per line, the service under `with_browser_admin_session`, and a redirect to `/admin/plans` |
| `rust/src/server/mod.rs` | `POST /admin/plans/create` and `POST /admin/plans/update` (lines 1609–1610) |
| `rust/src/server/dashboard/render/admin.rs` | `PlanFormFields`, `plan_fields`, `limit_spec` (the canonical CLI beside each stored limit), `interval_select`, the per-plan `<details>` editor, the create panel, and the statement of what a listed plan publishes |
| `rust/src/server/public_site.rs` | `site_pricing` now loads both projections, renders `render_plan_cards` and `render_rate_table`, and states that a price is not an invoice and a rate is a list price |
| `rust/src/public_site.rs` | `SITE_CSS` rules for `.site-plans`, `.site-plan`, `.site-plan-price`, `.site-plan-amount` (tabular numerals), `.site-plan-currency`, `.site-plan-interval`, `.site-plan-copy`, `.site-plan-limits`, `.site-rates`, and `.site-rate-bound`; panel tier only, so the raised-element budget is unchanged |

No migration, no configuration leaf, no second store, no new public route, and
no change to `is_unconditionally_public`, the eight stored page slugs, or the six
code-owned documentation topics.

## 4. Verification commands and results

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, no diff |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo check --workspace --all-targets --no-default-features` | exit 0 |
| `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 107 test binaries, 1612 passed, 0 failed |
| `uv run ruff format --check scripts/ tests/tooling/` | 88 files already formatted |
| `uv run ruff check scripts/ tests/tooling/` | all checks passed |
| `uv run pyright scripts/` | 0 errors, 0 warnings |
| `uv run pytest tests/tooling/ -q` | 355 passed, 1 skipped |
| `uv run python scripts/validate_release_docs.py` | pass, 7 documents checked |

The targets this milestone changed carry their own evidence inside that run:
`tests/public_site.rs` 45 passed, `tests/public_site_content.rs` 17 passed, and
`tests/on_prem_admin_ui.rs` 22 passed, each with 0 failed.

Every line above was run on the final tree — after the closure record and the
plan-card guard were written — and the two strict-Clippy invocations, the
no-default check, and the whole Python matrix were re-run at that same tree
rather than carried over from an earlier pass.

Nothing here claims a browser session. The pricing page is evidenced by the
rendered response body the integration test asserts, which is the artefact a
visitor receives, not by a rendered page in the in-app Browser.

Two defects were found by these commands rather than by reading the diff: the
seven strict-Clippy findings in section 2, and the type-system guard rejecting
two new monospace selectors. Both were fixed and the matrix re-run, which is
why these numbers come from the final runs and not from the first.

## 5. Invariant review

- The public surface is mounted only under an operator-public deployment
  profile, through `server/middleware.rs::authenticate`, and neither new route
  enters `is_unconditionally_public`: both are `/admin` POSTs behind the
  existing fence.
- Neither projection selects `provider_id`, `account_id`,
  `cost_microdollars`, a request id, an error message, or an account name.
- A listed plan publishes no `policy_profile_id`, no `enforcement`, and no
  actor identity.
- Plan authoring keeps one authority: the service, its validation, its audit
  actions, and its browser session fence.
- The public page performs no aggregate scan and exposes no caller-controlled
  window; both reads run per request and nothing is cached, so the 60-second
  statistics cache and the per-peer read budget are untouched.
- Every stored price is display metadata; nothing charges anybody. Settlement
  still reads the tariff revision, not the plan's price.
- `local` behaviour is unchanged.

## 6. Failure and recovery review

- An invalid limit line, a negative price, or a zero cap refuses before any
  write and renders the service's typed message on `/admin/plans`; the stored
  plan is unchanged.
- A duplicate plan id fails closed on the primary key and is reported as an
  invalid plan.
- A failed plan read renders "The public plan list is unavailable." rather than
  an error, exactly as before; a failed rate read omits the table and logs a
  secret-free warning.
- An empty tariff revision omits the rate table; a plan with no limits renders
  its price and no offer list.
- No new task, lock, cache, or background writer was introduced, so a restart
  changes nothing.

## 7. Migration and compatibility review

No migration was added and none was needed: `commercial_plans`,
`commercial_plan_limits`, and `billing_tariff_revisions` already carried every
published field, and `created_at` on the tariff table still has no default, so
test inserts supply `CURRENT_TIMESTAMP`.

Two behaviour changes reach an existing install, and both are additive:

1. **A listed plan gains an offer list.** A plan with limits now renders one line
   per limit; a plan without limits renders exactly what it rendered before.
2. **`/site/pricing` gains a rate table.** An instance whose tariff carries rows
   now publishes its per-model list prices — the operator's own numbers, on the
   operator's own page. An instance with no tariff still renders no table.

The CLI grammar, the tariff revision semantics, the settlement boundary, and the
ledger are unchanged, and `local` mounts none of it.

## 8. Security review

- No new unauthenticated route, no new request field on a public page, no new
  stored secret, and no new outbound call.
- Both new routes are POST-only, CSRF-checked, administrator-fenced, and
  audited; the handler bodies are bounded and reject a negative price and a
  non-positive cap.
- Operator-supplied plan text reaches the page only through `html_escape`;
  model identifiers are escaped the same way.
- The public content security policy, `x-frame-options: DENY`, and the
  script-free, third-party-asset-free rule are unchanged. The new blocks are CSS
  and static markup.
- The disclosure boundary holds: no provider, account, cost, body, or request
  identity reaches the page, and the rate row carries a model and four prices.

## 9. Documentation and operations

- `docs/api-reference.md` documents the offer and rate projections on the
  `/site/pricing` row and in a new *Public pricing* section, including the
  upper-bound rule and the absence of a price configuration leaf.
- `docs/deployment.md` documents console authoring, what a listed plan
  publishes, and how the rate table is projected.
- `architecture/overview.md` names the projections in the public deployment row
  and adds the two admin POST routes to the route inventory.
- `architecture/deep-dive-dashboard.md` gains *Plan authoring in the console*:
  the service fence, the shared limit grammar, and the two projections.
- `AGENTS.md` states the publication boundary as a convention: an offer and
  rates, never a policy; no `provider_id`; no price configuration leaf; no
  caching of either projection.
- `CHANGELOG.md` carries the milestone under Unreleased.
- Guards: `tests/tooling/test_public_pricing.py` (six checks) and the extended
  `tests/tooling/test_public_site_design_language.py` allowlist.

## 10. Unresolved findings

- **A price without a currency label is a bare number.** When
  `[public_site].currency_label` is empty, the card renders the amount and no
  unit, because the existing rule forbids inventing a currency symbol. That rule
  is right, and the consequence is that a market-facing page needs the operator
  to set the label. Recorded rather than papered over with a default.
- **A plan price and the metered rates are independent numbers.** The page says
  a listed price is not an invoice and a rate is a list price, but it does not
  claim that holding a plan waives metered settlement, because nothing in the
  runtime does that. A buyer could still read a plan price as inclusive; the
  settlement boundary is unchanged by this milestone and the copy stays truthful
  rather than promising an inclusion the runtime does not implement.
- **Rates are not compared per provider.** The highest component with an
  upper-bound marker is the whole of the published rate story. Per-provider
  comparison stays deferred, because a visitor cannot act on it under load-based
  routing.
- **No plan-detail route and no checkout.** A card's action hands a visitor to
  registration or sign-in; nothing sells a plan, so "market facing" now means a
  page that states real prices, not a storefront.
- **One read-boundary edge is guarded although no writer can reach it.**
  `plan_limit_phrase` returns an empty string for a limit with no caps. Both
  `CommercialPlanService` validation and `parse_limit_spec` refuse a cap-less
  limit, so no supported writer can store one; the card nonetheless skips an
  unphraseable row rather than emitting an empty bullet, because a hand-edited
  row is out of contract but not impossible. The read never invents a cap.
- **The pricing page was verified from rendered HTML, not a browser session.**
  The integration test asserts the served body, which is the artefact a visitor
  receives; this pass did not open the page in the in-app Browser.

## 11. Roadmap disposition

M021 is closed. The public-deployment roadmap stays `closing`. Nothing was
promoted: M008 keeps its operational hardware dependency, M010 keeps its
operator-billing-service evidence dependency, and the already-ready M011 and
M013 are unaffected. No plan outside this subsystem declares M021 as a
dependency, so no other milestone changed status.

## 12. Registry updates

- `plans/registry.md` adds the M021 milestone row, extends the public-deployment
  subsystem summary with the M021 outcome, and records the dated closure audit
  paragraph below the M020 one. It also repairs the M019 and M020 rows, whose
  outcome columns had been transposed.
- `plans/subsystems/public-deployment-roadmap.md` gains the Milestone 21 status
  row, `closed`.
- `plans/implementation/public-deployment/021-console-plan-authoring-and-public-pricing.md`
  moves from `ready` to `implemented`.
