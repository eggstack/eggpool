# ADR-0019: The public information experience — code-owned documentation, a fixed-window statistics series, and a visual refresh

Status: accepted

Date: 2026-12-03

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged by this record)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (console-editable public site content and the public stats disclosure
  boundary; unchanged by this record, and this record does not widen the
  statistics window it fixed)
- `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md`
  (the public front door; unchanged by this record)

## Context

Three milestones built the public surface. M005 (ADR-0013) shipped it as a
branding surface: a `[public_site]` configuration section, an immutable
branding snapshot carried by the published generation, and two pages. M015
(ADR-0017) made the pages console-editable and added a public statistics
page. M016 (ADR-0018) made the instance root answer with the public site for
a visitor.

What exists now:

- Eight operator-editable pages — `home`, `stats`, `pricing`, `about`, `faq`,
  `terms`, `privacy`, `quickstart` — stored as bounded plain-text overrides.
- One public statistics page: a fixed trailing 24-hour window, aggregate
  totals, and at most 25 per-model rows, off by default, cached and
  rate-limited.
- A front door at the apex, and a signup flow on the public shell.

Three gaps remain, and each one is visible to a visitor.

**There is no documentation.** A visitor can read what the instance is and
what it costs, but not how to call it. The endpoint set, the credential form,
the client-setup path, the model-discovery rules, the limit semantics, and the
status-code meanings are documented in `docs/api-reference.md`, which is
operator documentation. A public instance that is meant to be *used* by
people who are not its operator needs a public "how do I call this" surface.

**The statistics page is two flat tables.** ADR-0017 decision 5 fixed the
projection and decision 6 fixed the window at 24 hours with a caller-
uncontrolled scan. Both decisions are sound and stay. But the rendering shows
a metric grid and a table. A reader learns "requests: 4,210" and not the
shape of the day. The page also carries no freshness signal, so a stale
figure is indistinguishable from a live one.

**The visual surface is a default page.** The stylesheet is one flat set of
rules; the landing page is a title, a paragraph, and two links in a bordered
card. The site reads as an unstyled document rather than a product surface.

Constraints that shape the answer:

- **The stored page vocabulary is fixed at eight slugs** (ADR-0017 decision
  2). Extending it requires a migration that rebuilds `public_site_pages`
  with a wider `CHECK`, and it would place technical reference material in the
  same table as marketing copy.
- **The statistics window is fixed** (ADR-0017 decision 6), and that record
  explicitly deferred "a caller-selected period and any historical chart".
- **The public surface is unauthenticated.** Every byte it serves is
  attacker-visible and crawler-visible.
- **The public surface is gated three times**: a profile-gated mount, the
  profile-aware predicate in `authenticate`, and the profile-blind
  unconditional-public list, which the public site stays out of. The front
  door is a fourth, separate gate (ADR-0018).
- **No new configuration leaf, no migration, and no stored state** is the
  pattern M005 to M015 established for this surface.

## Decision drivers

- A visitor must be able to learn how to call the instance without an
  operator.
- Documentation must not be able to drift from the runtime it documents.
- The statistics page must show the shape of the window and state its own
  freshness, without widening the window or letting a caller choose one.
- The public surface must stay server-rendered HTML: no script, no third-
  party asset, no browser-side request anywhere but this instance.
- A new public path must be exactly enumerable, never a prefix rule.
- `local` must not change.
- No configuration leaf, no migration, and no stored state.

## Considered options

### Option A — Extend the stored page vocabulary with documentation slugs

Add documentation slugs to `PAGE_SLUGS` and to the `public_site_pages`
`CHECK` constraint, and let an operator edit them from the console.

This is consistent with M015, and it costs an append-only migration that
rebuilds the table (the `0068` pattern), the migration checksum and runtime
manifest re-lock, the pinned migration count, the vocabulary guard, and the
console editor. It also puts reference documentation under operator control:
an operator can publish an endpoint that does not exist, which is worse than
publishing no page at all. It mixes technical reference material into the
same table as marketing copy, which M015 separated deliberately.

### Option B — Store documentation in its own table

A separate `public_site_docs` table with its own editor and its own audit
path.

This buys the same operator control as Option A with a second content store,
a second editor, and the same drift risk, and it costs more than Option A.

### Option C — Code-owned documentation pages

The documentation content is compiled into the binary, like the embedded
branding defaults. A topic has a fixed slug and a fixed path, and the content
ships with the runtime that it describes.

The operator cannot correct a sentence without a release. That is acceptable
because the content is technical reference material: the endpoints, the
credential form, the status codes, and the command names are all facts about
the runtime, and the runtime is what ships them. The operator's own copy
stays where M015 put it — the stored overrides for the eight existing pages
and the branding.

### Option D — Serve the existing operator documentation

Render `docs/api-reference.md` on the public site.

The document is written for operators, it contains internal paths and
deployment detail, and rendering it would need a Markdown parser the runtime
does not otherwise have, plus a new escaping surface. It would also put a
console-grade document into a product surface.

### Option E — Let a visitor choose the statistics period

Add a period parameter and widen the scan when asked.

This contradicts ADR-0017 decision 6 and turns an anonymous endpoint into a
way to ask the database for an arbitrary span of history. The window stays
fixed.

### Option F — Chart a historical series beyond the window

Rejected for the same reason as Option E. A historical chart is exactly what
ADR-0017 deferred, and it widens the disclosure.

### Option G — Chart the same fixed window in hourly buckets

Keep the window at exactly 24 hours and aggregate it into hourly buckets, so
the page shows the shape of the day without widening the scan and without
letting a caller choose anything.

This costs one more aggregate over rows the page already scans. The page is
cached and rate-limited, so the aggregate runs at most once per minute per
process.

### Option H — Render the chart as an inline SVG

The server draws the chart and emits SVG markup.

This costs a small drawing routine in the renderer and buys a chart with no
script, no chart library, and no third-party asset.

### Option I — Render the chart with a client-side JavaScript library

Rejected. It makes an anonymous page execute script, adds a vendored or
third-party bundle, and weakens the "HTML the server renders" property on the
surface most exposed to crawlers.

### Option J — Restyle the public surface without changing its contract

Refresh the stylesheet, the landing page, and the table presentation.

This costs nothing beyond review. It is the same surface with a different
skin: no route, no field, no state, and no behaviour.

### Option K — Enforce the no-script property in the response instead of by convention

Give public HTML responses their own content security policy, with
`default-src 'none'` and an explicit inline-style allowance, so a browser
refuses to run a script on the public surface even if one were introduced by
mistake.

This is a hardening of the surface the milestone already treats as
server-rendered. The console keeps its own policy, because the console loads
its own stylesheet and script.

## Decision

### 1. The public site gains a code-owned documentation section

`/site/docs` is an index and `/site/docs/<slug>` is one topic, over a fixed
vocabulary of six slugs: `quickstart`, `api`, `clients`, `models`, `limits`,
and `troubleshooting`. The content is compiled into the binary in
`rust/src/public_site_docs.rs`. It is not stored, not operator-editable, and
not a configuration leaf.

### 2. The documentation content has a fixed vocabulary and a bounded shape

Each topic carries a slug, a title, a one-sentence summary, and a list of
sections. A section carries a heading and a list of blocks, and a block is a
paragraph, a list, a code block, or a fact table. The vocabulary is fixed at
compile time, exactly as the stored page vocabulary is fixed at runtime.

### 3. Documentation text is plain text, and code is verbatim

The renderer escapes text and never parses Markdown. A code block renders
inside a `pre` element and is the only place where a character sequence is
reproduced exactly.

### 4. The documentation is disclosure-safe by construction

It describes the public contract — endpoints, the credential form, status
codes, command names, routing and limit semantics — and never names a
provider, an account, an operator identity, or a credential. It uses the
placeholder host `https://gateway.example.com` and the placeholder model id
`<model-id>`. A published price is presented as published pricing, never as
an amount owed.

### 5. The statistics window stays fixed, and the page shows its shape

A new hourly series aggregates the same fixed 24-hour window. The page
renders the series as a server-generated inline SVG: a stacked column chart
of the busiest models plus an "other" bucket, with the hour axis labelled. No
request can widen the window, and no visitor can select a period.

### 6. The statistics page states its own freshness

The page reports the length of the window and when the figures were
generated, so a stale figure is distinguishable from a live one.

### 7. The chart is markup, and public HTML forbids script by default

No page under `/site` executes script, loads a third-party asset, or makes a
browser-side request anywhere but this instance. Public HTML responses carry
their own content security policy — `default-src 'none'` with an explicit
inline-style allowance and a self image source — so a browser refuses to run
a script on this surface even if one were introduced by mistake. The console
keeps its own policy.

### 8. Every new public path is an exact literal

The seven documentation paths are listed exactly in `is_public_site_path`,
which stays behind the operator-public profile check and before the
access-state read. None is added to `is_unconditionally_public`, which is
profile-blind. A request for an unknown topic slug is therefore not public,
so it is refused by the same gate as any other unauthenticated path rather
than answered.

### 9. The visual surface is refreshed in place

The public stylesheet becomes token-driven: a defined spacing and type scale,
a page and surface palette for light and dark, a hero block on the landing
page, a card grid, a documentation sidebar, refreshed metric and table
presentation with tabular numerals, and a footer. The change is
presentational: it adds no route, no field, no state, and no behaviour.

### 10. No configuration leaf, no migration, and no stored state

The deployment profile remains the only switch, and the operator's own copy
stays where M015 put it: the stored overrides for the eight existing pages
and the branding.

## Recorded assumptions

- A public instance is meant to be *called* by people who are not its
  operator, so a public "how do I use this" surface is part of the product
  and not an operator convenience.
- Technical reference material is more useful when it cannot be edited into
  something wrong than when it is editable. An operator who needs to correct
  a sentence can still change the brand name, the tagline, the intro, the
  pricing copy, the FAQ, and the quickstart page.
- The hourly series is an additional aggregate over rows the page already
  scans, so it costs one more query per cache refresh and no row access
  outside the window.
- The busiest models in the chart are a presentational selection, not a
  disclosure decision: every published row still comes from the same
  disclosure-safe projection.

## Consequences

### Positive

- A visitor can learn the endpoint set, the credential form, the client-setup
  path, the routing rules, the limit semantics, and the status codes without
  an operator.
- The statistics page shows the shape of the day, names the window, and
  states when it was generated.
- The public site reads as a product surface rather than a default page.
- The public surface cannot execute script, by policy and by response
  header.
- No new storage, no new configuration, and no new migration: the change is
  bounded by code and documentation.
- The documentation ships with the runtime, so it cannot describe a runtime
  that does not exist.

### Negative

- The operator cannot correct the documentation without a release. This is a
  deliberate trade: the content is a statement about the runtime.
- The public surface gains seven routes, each of which must appear in the
  profile-gated predicate, the route-topology documentation, and the
  registration-surface guard's non-registration set.
- The renderer owns a documentation renderer and a small SVG drawing routine.
- The statistics projection runs one more aggregate per cache refresh.

### Neutral or deferred

- A caller-selected statistics period and a historical chart stay deferred,
  as ADR-0017 deferred them.
- The stored page vocabulary stays at eight slugs.
- Operator-editable documentation pages stay out of scope.
- The visual refresh does not restyle the console; the console keeps its own
  theme system.

## Compatibility and migration

No migration, no configuration change, no stored state, and no protocol
change. The new public routes are additive. `local` mounts none of it: the
routes live in the operator-public branch and the predicate is profile-aware,
so a closed instance answers them exactly as before.

`/v1/models`, the inference endpoints, and the console are unchanged. The
public pages keep their existing paths, their existing content sources, and
their existing status codes.

## Security and reliability implications

The documentation surface is unauthenticated under an operator-public profile
and is gated by the same three gates as the rest of the public site: the
profile-gated mount, the profile-aware predicate before the access-state
read, and the profile-blind list's continued exclusion. It discloses only the
public contract.

The series aggregate keeps the fixed window, so an anonymous reader cannot
widen the scan; the page keeps its cache and its per-IP read budget, and the
budget still answers `429`. The chart is markup, and the public response
policy forbids script by default, so the anonymous surface has no execution
context to abuse.

The documentation content is compiled in, so there is no stored body to
escape at render time beyond the ordinary escaping the renderer applies to
every text it prints. A code block is reproduced verbatim inside a `pre`
element and is escaped, so it cannot close the element or the document.

## Verification

- Every documentation topic renders unauthenticated under an operator-public
  profile, and every documentation path is absent under a closed profile.
- The documentation index lists exactly the six topics, and every topic path
  resolves to a rendered page.
- The statistics page renders the summary, the freshness line, the chart, and
  the per-model table, and the chart carries one column per hour in the
  window.
- The series aggregate uses the same fixed 24-hour window as the totals and
  per-model projections, and selects no provider, account, cost, byte,
  error-text, or request-identity column.
- A caller cannot change the window: the statistics path takes no period
  parameter and the SQL constants accept none.
- No page under `/site` contains a script element or an external resource
  reference, and the public response policy forbids script by default.
- The stored page vocabulary remains exactly eight slugs, and the console
  editor is unchanged.
- `local` is unchanged.

## Supersession

None. This record extends ADR-0017 and ADR-0018 and changes no decision in
either.
