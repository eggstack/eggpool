# Public Deployment Milestone 049 — The model directory and the pages it lists

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-49--the-model-directory-and-the-pages-it-lists`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decisions 5, 8 and 9 are the contract this milestone implements)
- `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md`
  (**decision 1 and the leaderboard bound of decision 4 are qualified**;
  decisions 2, 5 and 6 remain in force)
- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (the sitemap set and the one-origin rule)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`
  (decision 4: every published figure states its window and its definition)

Primary class: capability

## 1. Objective

Make the published offering browsable: a directory at the fixed path
`/site/models` lists every published model in the operator's order with a
compact fact line, and every published model has a page that states its facts
and its own figures, including a model that has carried no traffic yet.

The milestone retires the trailing-week leaderboard as the page family's
eligibility rule. It does not add the comparison form (M050) and does not add
a supply (M051).

## 2. Why this milestone is ready

M047 and M048 are its hard dependencies: the published set exists and the fact
sheet exists. ADR-0036 is accepted and qualifies ADR-0033's bound. The route
family, the shell, the sitemap, the read budget, and the cache already exist
and are already bounded; this milestone changes what populates them, not how
they are gated.

## 3. Current implementation evidence

- `rust/src/server/middleware.rs::is_public_site_path` lists the mounted public
  paths as exact literals and admits the bounded
  `is_public_model_page_path` rule: the `/site/models/` prefix followed by
  exactly one segment, with `compare` reserved.
- `rust/src/server/public_site.rs::site_model` resolves a model id against
  `published_week_models`, which takes the trailing-week leaderboard, bounds it
  with `PUBLIC_WEEK_SERIES_MODEL_LIMIT`, and filters it by
  `current_catalog_model_ids`. A model with no week traffic answers 404.
- `rust/src/server/public_site.rs::model_page_path` percent-encodes the model id
  once as one path segment.
- `rust/src/server/public_site.rs::render_model_page` renders three window
  cards and a methodology block, and takes a `PublicWeekModel`, so a model
  without week traffic has no render path today.
- `rust/src/server/public_site.rs::sitemap_paths` derives the sitemap from the
  stored-page vocabulary, the documentation topics, `/site/models/compare`, and
  the bounded published model set.
- `rust/src/server/public_site.rs::render_shell` and `navigation_markup`
  render the shared shell, the navigation, the canonical and social tags from
  the declared origin.
- `rust/src/server/public_site.rs::public_stats_read_admitted` applies the
  existing peer read budget; `crate::public_stats::cached` is the existing
  period cache, whose entry identity already carries the author map.
- The statistics page's own sections are the pattern for the fact and figure
  blocks: `render_period_models`, `render_period_leaderboard`, and
  `render_model_methodology`.

## 4. Invariants that must not regress

- The directory and the pages derive from the published set and from nothing
  else: not from traffic, not from the catalog, not from discovery.
- Every published model has a page, and no unpublished model has one; an
  unpublished identifier answers with the uniform unknown-model response and
  is not reflected.
- A page for a model with no traffic states the empty window; it never
  publishes a zero as a measurement and never omits the model.
- The bounded segment rule, the profile gate, the read budget, the cache, the
  script-free content security policy, and the one declared origin are
  unchanged.
- The directory's reads are fixed in number and do not grow with the published
  set's size.
- No account, provider, credential, cost-to-serve, member, request identity, or
  error text is published.
- The statistics page, its periods, its figures, and its cache are unchanged.
- `/v1/models` and discovery are unchanged.

## 5. Scope

### In scope

- The exact-literal `/site/models` public path and its handler.
- The directory renderer: the operator's order, a compact fact line per model,
  the published-set statement, and the empty state.
- A per-model render path that takes the published model and the fact sheet,
  and that covers a model with no traffic in one or more windows.
- The navigation entry and the sitemap entry, both derived from the published
  set.
- The canonical and social tags for the directory and the pages.
- The read-budget accounting and the query-count test.

### Explicitly out of scope

- The comparison pair selector (M050); the base `/site/models/compare` path
  stays mounted and keeps its current server-selected pair until M050.
- Any new fact or supply (M048, M051).
- A period parameter on the directory; the statistics page owns periods.
- Pagination: the published set is bounded by the offering constant.
- A directory that renders when statistics are disabled; the existing
  `stats_enabled` gate stays in force, and a figures-free directory is
  deferred.
- Per-model unique users, retention, geography, cost, and session facts.

## 6. Required production changes

**The route.** `/site/models` joins `is_public_site_path` as an exact
literal. It is not a prefix rule, and `is_unconditionally_public` gains
nothing.

**The directory handler.** It reads the site content, applies the same
`stats_enabled` gate and the same peer read budget as the model pages, reads
the published set from M047's projection, reads the compact fact list from
M048's list form, and renders one row per model in the operator's order. A row
carries the model's identifier, display name, author (or "author unknown"),
context and output limits (or unknown), its price (or "not priced"), and a
link to its page. The directory states the rule in one sentence: it lists the
models the operator publishes, and a published model is one the instance can
serve.

**The per-model handler.** It resolves the identifier against the published
set, not against the leaderboard. It renders the fact sheet, the three window
cards, and the methodology. Where the model has no week or month row, the card
states that the model carried no traffic in that window; where the day rows do
not include it, the day card says so. The page keeps its canonical, its
description, and its bounded segment.

**The render paths.** The existing `render_model_page` takes a
`PublicWeekModel`; the new path takes the model id and the projections, so a
published model with no traffic renders. The existing three-window renderers
are reused where a row exists; the absence case is a stated note, not a zero.

**Navigation and sitemap.** The navigation gains one entry for the directory
when the directory is mounted, in the existing one-row navigation. The sitemap
emits `/site/models` and one URL per published model, bounded by the offering
constant, and keeps `/site/models/compare` only when the published set holds
at least two models. Both derive from the same published set, so the sitemap
cannot advertise a page the instance would not serve.

**Read accounting.** The directory performs one site-content read, one
published-set read, one fact-list read, one rate read, and one cached period
read. A test pins the count independent of the published-set size; a page
performs the same plus at most one benchmark read for itself.

**Failure semantics.** An unreadable offering, fact list, or statistics
projection renders the existing unavailable note rather than an empty
directory that reads as "nothing is offered". An empty published set renders
the directory with its empty state; an unpublished identifier renders the
uniform unknown-model response.

## 7. Ordered work packages

### Work package A — The directory route and renderer

Intent: a reader can see what the operator publishes.

Required changes: the exact literal, the handler, the renderer, the empty
state, the ordering, the fact line.

Acceptance evidence: route-mount tests under an operator-public profile and a
closed profile; a populated directory in the operator's order; an empty
directory with its note; a directory rendered without a benchmark or detail
row; a canonical built from the declared origin.

### Work package B — The per-model page for every published model

Intent: a published model with no traffic has a page that tells the truth.

Required changes: the resolution against the published set; the new render
path; the absent-window notes; the fact strip.

Acceptance evidence: a page for a model with day, week, and month rows; a page
for a model with none; a page for a model with only a day row; a 404 for an
unpublished identifier; a test that an identifier is not reflected.

### Work package C — Navigation and sitemap

Intent: the directory is discoverable, and the sitemap describes only mounted
pages.

Required changes: the navigation entry, `sitemap_paths`, the comparison
condition, the bound.

Acceptance evidence: sitemap tests for the empty, one-model, two-model, and
full-bound cases; a navigation test; a test that an unpublished model is absent
from the sitemap.

### Work package D — Read accounting and the query bound

Intent: a larger published set does not multiply the page's reads.

Required changes: the read order, the single cached period read, the bounded
fact list.

Acceptance evidence: a query-count test at the bound and at one model; a
read-budget test that the directory answers 429 at the same threshold as the
statistics page.

### Work package E — Documentation and guards

Intent: the page family and its rule are stated where an operator and an agent
look.

Required changes: the deployment-guide section, the changelog entry, the
agent-file bullet, and a guard that the directory's eligibility helper reads
the offering projection rather than the leaderboard or the catalog.

Acceptance evidence: the guard fails against a deliberately substituted
leaderboard or catalog call; the documents describe the directory, the page,
and the empty states.

## 8. Failure, cancellation, restart, contention semantics

- A read takes the cached period projection once; a concurrent visitor shares
  it under the existing single-flight rule.
- A reload that changes the offering or the author map reaches the directory on
  the next request: the offering is durable and read per request, and the
  period cache already carries the author map in its identity.
- A statistics read failure degrades to the existing unavailable note; it does
  not empty the directory.
- A model withdrawn between the directory render and a page request answers
  the uniform unknown-model response rather than a partially rendered page.
- The directory never writes and never triggers a catalog refresh.

## 9. Compatibility and migration

No migration: M047's table is the only new store. The published set is empty on
an upgraded instance until the operator declares it, so `/site/models` renders
its empty state and `/site/models/<id>` answers 404 for every model until then.
The changelog and the deployment guide state it. `/site/models/compare`
remains mounted and keeps its server-selected pair until M050; when the
published set holds fewer than two models it answers 404 as it does today for an
insufficient leaderboard.

## 10. Required tests

- `rust/tests/public_site_models.rs` (or the existing model-page target):
  the directory, the ordering, the empty state, the page for a model without
  traffic, the 404 for an unpublished id, the canonical, the navigation, and
  the sitemap bounds.
- `rust/tests/public_offering.rs`: the published set consumed by the route.
- `rust/tests/public_model_facts.rs`: the directory's compact line and its
  query bound.
- `rust/tests/public_site_benchmarks.rs`: the statistics page's benchmark panel
  is unchanged.
- `rust/src/server/middleware.rs` unit tests: the exact literal and the
  unchanged bounded segment rule.
- A tooling test under `tests/tooling/` for the eligibility guard.

Serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- `docs/deployment.md`: the public-site section states the directory, the page
  family, the publication rule, the empty states, and the upgrade step.
- `docs/api-reference.md`: the public route list gains `/site/models`.
- `CHANGELOG.md`: one entry for the directory and the page family.
- `AGENTS.md`: the public-site bullet states the directory is derived from the
  offering projection and that a published model without traffic still has a
  page.
- `plans/registry.md` and the roadmap's status table: the registration.

## 13. Acceptance criteria

- `/site/models` lists every published model in the operator's order, with its
  compact facts and a link, and states the publication rule.
- Every published model has a page, including a model with no traffic in any
  window; an unpublished identifier answers with the uniform unknown-model
  response.
- The sitemap lists the directory and exactly the published model pages, bounded
  by the offering constant, and the comparison only when at least two models
  are published.
- The navigation reaches the directory without a second entry point.
- The directory's read count is fixed and does not grow with the published set.
- The profile gate, the bounded segment rule, the read budget, the cache, the
  script-free policy, and the one declared origin are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when:

- the page family cannot be bounded without a second eligibility authority;
- a model without traffic cannot render without publishing a zero as a
  measurement;
- the directory's read count grows with the published set;
- the route would need a prefix rule or an entry in
  `is_unconditionally_public`;
- the sitemap would have to enumerate a set the instance does not serve;
- the milestone is asked to hide the directory when statistics are disabled by
  changing the gate rather than by deferring a figures-free directory.

## 15. Closure evidence required

- The directory's populated, empty, and unavailable states, captured from a
  served instance.
- A page for a model with traffic and a page for a model without it, captured
  from the same instance.
- The 404 and non-reflection evidence for an unpublished identifier.
- The sitemap at the empty, one-model, two-model, and full-bound cases.
- The read-count and read-budget evidence.
- The guard failing against a deliberately substituted leaderboard or catalog
  call.
- The full serial suite, both Clippy shapes, the no-default-features check,
  and the tooling suite.

## 16. Handoff notes

- The page family's authority is the offering projection, and the sitemap and
  the navigation must read the same projection. Do not add a third list.
- The directory is one page; the bound is the offering constant, so pagination
  is unnecessary and out of scope.
- An absent week row is not a zero: the reader must be able to tell "this model
  carried no traffic in this window" from "this model served zero tokens".
- Keep the comparison path mounted; M050 changes its control, not this
  milestone.
