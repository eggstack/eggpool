# ADR-0017: Console-editable public site content and the public stats disclosure boundary

Status: accepted

Date: 2026-12-03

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

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged by this record)
- `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md`
  (spend order; unchanged by this record)

## Context

M005 closed the public site as a branding surface: a `[public_site]`
configuration section whose nine leaves are all restart-required, an immutable
branding snapshot carried by the published generation, and two pages
(`/site`, `/site/pricing`) that render from that snapshot without reading
SQLite or touching the filesystem. An operator who wants to change one sentence
edits TOML and restarts the process.

Three needs arrived together, and each one presses on a boundary M005 drew.

**Operators need to edit the public site from the console.** An instance that
serves the public internet is operated by someone who is not going to edit a
configuration file and restart a process to fix a typo. M006 already established
the pattern for exactly this shape of problem: a stored override in the instance
singleton that is read per request and wins over a restart-required configured
baseline (`registration_verification_required` on `policy_state`, added by
migration `0072_registration.sql`).

**A public instance needs public-facing stats.** The dashboard projections are
authenticated, and they are not shaped for anonymous readers. `DashboardSummary`
carries a provider count; `DashboardModelRow` carries `provider_id` beside
`model_id`; the latency-percentile query partitions by `provider_id` and then by
`(provider_id, model_id)`; the request rows carry account names, error text, and
proxy request ids. `dashboard_summary_basic` also scans the `requests` table for
the whole selected period and runs percentile subqueries over it, which is a
reasonable cost for an authenticated operator page and an unreasonable one for
an unauthenticated page that any crawler can request.

**A public instance needs pricing and informational pages, and its signup flow
looks like a different product.** The pricing page renders operator prose only,
because `CommercialPlanService::list()` returns every stored plan and no column
distinguishes a plan the operator intends to advertise from an internal one. The
registration pages render through `auth::session_document`, which loads the
admin dashboard stylesheet and theme, so a visitor moving from the public site
into signup sees two unrelated designs.

The roadmap's §3 non-goals name "A general-purpose CMS. Customization is a
bounded branding and content surface." This record has to extend what an
operator may edit without turning the public site into a CMS, and it has to say
what an anonymous reader may learn without turning a stats page into a
disclosure of the operator's supply chain and margins.

Operator direction settled the two questions this record could not answer from
repository evidence alone: anonymous visitors may see aggregate totals plus
per-model names and latency, and never provider or account names; and the
operator edits a fixed page set with bounded fields rather than authoring
arbitrary pages.

## Decision drivers

- An operator must be able to change public content from the console, with no
  restart and no configuration file edit.
- Anonymous disclosure must be explicit, bounded, and safe by default: nothing
  is published because a page exists.
- No new configuration leaf, so no new reload-policy row and no change to the
  nine restart-required `[public_site]` leaves M005 closed.
- The public site stays a bounded content surface, not a CMS.
- A cheap public read must stay cheap; an expensive aggregate must not run per
  anonymous request.
- The signup flow must look like the site it belongs to, without weakening any
  registration gate.
- Nothing about a `local`-profile instance may change.

## Considered options

### Option A — Keep TOML and restart, and add pages only

Add the new pages as more restart-required configuration. This preserves every
M005 property and adds no storage.

It does not satisfy the requirement that started this work: the operator still
cannot edit the site from the console. It also makes the page set grow by
configuration leaf, which multiplies reload-policy rows for content that is not
runtime behavior.

### Option B — Store content in the published generation and republish on save

Keep public pages free of any SQLite read by writing console edits into a
generation candidate and publishing it.

No HTTP-triggered generation rebuild exists. `rehash` and reload are
control-plane paths that classify a configuration transition before publication,
and an admin POST is not one of them. Building one would give an HTTP handler
authority to construct and publish a generation, which is a larger change to
generation ownership than this problem warrants.

### Option C — Store content in SQLite as an override read per request

Add two tables: an instance singleton carrying branding overrides and switches,
and a fixed-vocabulary page table. A stored value wins; an absent value inherits
the configured baseline and then the embedded default. This is the M006 pattern
applied to content.

It relaxes one property M005 recorded: a public page now performs a bounded
SQLite read. The read is one singleton row plus the page rows, and the operator
sees an edit immediately.

### Option D — Operator-authored pages with a safe markdown subset

Let the operator create, rename, and delete pages whose bodies are markdown.

This lifts the roadmap's CMS non-goal, widens the stored-content surface that a
public renderer must escape, and asks for a markdown parser the runtime does not
otherwise need. It buys flexibility the operator direction did not ask for.

### Option E — Publish stats by filtering an existing dashboard projection

Reuse `dashboard_summary_basic` and the dashboard model and latency rows, and
drop the sensitive columns at render time.

Dropping a column at render time is not a boundary: the query still selects it,
the row type still carries it, and a later renderer change can print it. The
cost problem also remains, because the summary aggregates the whole period on
every request.

### Option F — A separate public stats projection, cached, rate-limited, off by default

Add one purpose-built repository query over a fixed window that selects only
public-safe aggregates, cache its result in a process-local slot with a short
TTL and a single-flight refresh, put a per-IP read budget in front of it, and
publish nothing until an operator turns it on.

### Option G — Price from every stored plan

Render `CommercialPlanService::list()` on the public pricing page.

Every stored plan becomes public, including plans an operator created for
internal accounting or a single customer.

### Option H — An explicit per-plan public listing flag that defaults to hidden

Add one additive column to `commercial_plans` that defaults to not listed, and
render only listed plans.

## Decision

### 1. Public site content is a stored override, and configuration stays the baseline

Two new tables hold console-editable content: a singleton `public_site_state`
and a fixed-vocabulary `public_site_pages`. A stored value wins over the
configured `[public_site]` leaf; an absent value inherits the configuration and
then the embedded default, exactly as the M006 registration override inherits
its configured baseline. No configuration leaf is added, so no reload-policy row
is added and the nine restart-required leaves M005 closed are unchanged.

### 2. The page set is fixed and every field is bounded

The vocabulary is `home`, `stats`, `pricing`, `about`, `faq`, `terms`,
`privacy`, and `quickstart`. Each page carries a title, a subtitle, a body, and
an enabled flag, with the bounds enforced in SQL and again in Rust. A body is
plain text: the renderer escapes it and splits it into paragraphs on blank
lines. No markup, no markdown, and no raw HTML are stored or rendered, so the
public renderer has no content-driven HTML to get wrong. An operator cannot add
or remove a page.

### 3. Branding overrides carry the same grammars the configuration already enforces

`public_site_state` may override the brand name, tagline, landing intro,
pricing copy, primary and accent colors, and the terms and privacy URLs, each
with the bound and grammar `validate_public_site` already applies to the
configuration leaf. It also carries a short currency label and the public stats
switch.

### 4. A public page reads the store; the generation snapshot stays the baseline

A public page renders the published generation's branding snapshot overlaid
with the stored override. This deliberately relaxes the M005 property that a
public page performs no SQLite read. The relaxation is bounded: content is one
singleton row plus the page rows, it is read live so an operator edit appears
without a restart, and the expensive stats projection is not read per request.

### 5. Public stats are a separate projection, not a filtered dashboard view

A new repository query computes public stats over a fixed 24-hour window. It
selects aggregate totals — requests, successful requests, errors, input and
output tokens, average latency, median and 99th-percentile time to first token,
tokens per second, and a distinct model count — plus per-model rows carrying the
model id, request count, error count, average latency, and median and
99th-percentile time to first token, limited to the busiest models.

The projection does not select a provider id, an account name, a cost, a byte
count, an error message, or any request identity, and it groups by model id
alone. Grouping by model alone is what makes a per-model latency figure safe:
the existing percentile query partitions by provider first, which would expose
how many providers serve a model and how each one performs.

### 6. Public stats are off by default, cached, and rate-limited

The stats switch defaults to off, so an instance that upgrades publishes
nothing until an operator turns it on. A published stats page reads a
process-local single-slot cache with a short TTL and a single-flight refresh, so
concurrent readers cause one query rather than one each. A per-IP read budget
denies at capacity with `429` rather than evicting a live bucket, and the window
is not caller-controlled, so no request can widen the scan.

### 7. A plan is publicly listed only when the operator says so

`commercial_plans` gains one additive column that defaults to not listed. The
public pricing page renders only listed plans, showing the name, description,
price, and interval. Price stays display metadata and is never an amount owed.
The currency label is an operator-supplied string, so the renderer never invents
a currency symbol for a price the operator did not name one for.

### 8. Signup adopts the public shell, and every registration gate is unchanged

The registration pages render through the public site shell and branding. The
sessionless double-submit token, the per-peer throttle and its deny-at-capacity
behavior, the indistinguishable resend and recovery responses, the digest-only
single-use tokens, and the reserved audit actor are all unchanged. `/login` and
the other session documents keep `session_document`, because an admin stylesheet
on a public signup page is a design defect and not a security property.

### 9. New public paths are exact literals in the profile-gated predicate

Every new `/site` path is added as an exact literal to `is_public_site_path`,
which stays behind the operator-public profile check and before the access-state
read. None is added to `is_unconditionally_public`, which is profile-blind.

### 10. Console writes are fenced, audited, and redirect

Every console write to the content store or to the plan listing flag passes the
session CSRF check and the administrator fence, writes a `user_admin_audit` row
naming the actor and the target, and answers with a redirect.

## Recorded assumptions

- An operator running a public instance accepts that a published stats page
  reveals request volume, token volume, latency, and which models are in use.
  That is the disclosure the operator chose; the switch exists so it is a
  decision rather than a default.
- A model id is public information on an inference router, because a caller has
  to name a model to use one. A provider id and an account name are not.
- The instance singleton pattern in `policy_state` is not reused for public site
  state, because bumping the policy revision for a copy edit would invalidate
  policy snapshots that admission reads.

## Consequences

### Positive

- An operator edits every public page, the branding, the stats switch, and the
  plan listing from the console, with no restart and no configuration file.
- An upgrade publishes no new anonymous data: stats are off and no plan is
  listed until an operator acts.
- The public stats boundary is a query that cannot return a provider, account,
  cost, or error string, rather than a renderer that promises not to print one.
- A cheap content read is live, so an edit is visible immediately, while the
  expensive aggregate is cached and rate-limited.
- The signup flow matches the site it belongs to.
- No configuration leaf, no reload-policy row, and no change to M005's closed
  nine leaves.

### Negative

- A public page now performs a bounded SQLite read, relaxing a property M005
  recorded.
- The public surface gains seven routes, each of which must appear in the
  profile-gated predicate, the route-topology documentation, and the
  registration-surface guard's non-registration set.
- Stored content is a second source of truth beside configuration, so an
  operator who edits both needs to know the stored value wins.
- A fixed page set cannot express an operator's unusual content need; that is
  the CMS non-goal held deliberately.

### Neutral or deferred

- Free-form pages, markdown, images beyond the two existing asset slots, and
  per-page custom routes stay out of scope.
- Public stats stay a single fixed window; a caller-selected period and any
  historical chart are deferred.
- Operator-uploaded logo and favicon changes still require the asset directory
  and a restart.
- No CLI command for public site content; the console is the editing surface.

## Compatibility and migration

One additive migration creates `public_site_state`, seeds its singleton row,
creates `public_site_pages` with one row per fixed slug, and adds the
default-hidden listing column to `commercial_plans`. No existing row changes
meaning, no table is rebuilt, and no configuration key is added or removed.

A `local`-profile instance mounts no public route and reads no public site row,
so it is unchanged. An operator-public instance keeps its existing branding
until a stored override is written, because an absent override inherits the
configuration.

## Security and reliability implications

The public site remains unauthenticated only under an operator-public profile,
and the early return stays before the access-state read. Public stats disclose
nothing until the switch is on, and the projection excludes provider, account,
cost, byte, error-text, and request-identity columns by construction. The read
budget denies at capacity rather than evicting, so a flood cannot displace a
live bucket. The cache refresh is single-flight, so a burst of readers cannot
turn one aggregate into many. Stored content is escaped at render and carries no
markup, so a console writer cannot inject script into a public page. Every
console write is CSRF-checked, administrator-fenced, and audited.

## Verification

- A closed profile serves no new path and reads no public site row.
- An operator-public profile serves every new page unauthenticated, with the
  stored override applied and the configured baseline inherited when no override
  exists.
- Every stored field is refused above its bound and for a malformed color or
  URL, in the Rust layer and in SQL.
- Stored markup is escaped in every rendered page.
- The public stats projection returns no provider, account, cost, byte,
  error-text, or request-identity value, and its SQL selects none.
- The stats switch off renders no statistics and runs no stats query.
- A stats cache miss runs one query for concurrent readers, and the read budget
  answers `429` at capacity.
- An unlisted plan never appears publicly, and a listed plan appears with its
  name, description, price, and interval only.
- A console write without a valid session token, or from a non-administrator, is
  refused and writes no row; a valid write is audited and redirects.
- A registration page renders the public shell and still refuses a missing or
  mismatched form token, still throttles at capacity, and still answers
  identically for a known and an unknown address.

## Supersession

None.
