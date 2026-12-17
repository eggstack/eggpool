# ADR-0033: The public model and comparison pages

Status: accepted

Date: 2026-12-09

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decision 8 is qualified by this record** - decisions 1-7 stay in force)
- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (the sitemap and the one declared origin are extended without changing its decision)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (**decision 2 is qualified by this record** - decisions 1 and 3-8 stay in force)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`
  (**decisions 4 and 7 are qualified by this record** - decisions 1-3, 5 and 6 stay in force)

## Context

The public site is an unauthenticated surface under an operator-public deployment
profile. The router mounts its handlers only for that profile, and the request
gate checks the profile before it treats a public-site path as unauthenticated.

`rust/src/server/middleware.rs::is_public_site_path` lists the current public
pages, the seven documentation paths, the two discovery documents, and the
registration and invitation paths as exact literals. It also admits the two
static asset prefixes and the one bounded operator Markdown-page rule. That
rule allows the `/site/pages/` prefix followed by exactly one valid slug
segment. `is_unconditionally_public` is profile-blind and does not include the
public site.

`rust/src/server/public_site.rs` owns the public handlers and renders their
pages. Its sitemap is derived from the enabled stored-page vocabulary, the
code-owned documentation paths, and the operator pages this instance enables.
It does not enumerate arbitrary paths. The statistics projection publishes a
leaderboard over the trailing week, whose busiest-model bound is
`PUBLIC_WEEK_SERIES_MODEL_LIMIT` in `rust/src/public_stats.rs`; the value is
twenty-five.

The shared page shell receives a page path and the declared origin when it
builds canonical and social tags. `ServerState::public_origin` projects
`[registration].base_url`; a missing origin omits those URL tags, and a
request `Host` header is not an origin source. Public HTML uses its own content
security policy, whose `default-src 'none'` rule forbids scripts; the page
itself is server-rendered and runs no program.

M042, `plans/implementation/public-deployment/042-per-model-and-comparison-pages.md`,
is blocked on an accepted route decision. It asks for a bounded model-page
family, a comparison without caller-controlled state, a sitemap bound, and a
canonical rule for routes outside the stored-page vocabulary. The figures are
already published by the statistics page, so this record decides how those
figures acquire stable pages without widening the statistics page.

This record is accepted as the hard dependency for M042 because the maintainer
directed implementation of the registered milestones M035-M043. It qualifies
existing public-statistics and discovery decisions rather than replacing them.

## Decision drivers

- A model page must come from the models the instance already publishes, not
  from an unbounded catalog or a path chosen by an operator.
- The route gate must remain deliberate. A general `/site/` prefix would make
  future paths public by accident.
- The comparison must name its models without putting a selectable pair on an
  unauthenticated surface.
- The sitemap must describe routes that are actually mounted and must not
  become an unbounded model directory.
- Canonical and social URLs must continue to use the one origin the operator
  declared, never a request header.
- The new pages must publish the existing statistics facts without widening
  the disclosure boundary or changing the script-free surface.

## Considered options

### Option A - Bounded model family and fixed comparison path

Put per-model pages under `/site/models/`, admit only models in the published
leaderboard for the trailing week, and serve the comparison at the fixed path
`/site/models/compare`. The server chooses the two busiest models from that
same leaderboard.

Benefits: the family has a concrete upper bound of twenty-five pages, every
model page has a corresponding published row, and the comparison has one
stable URL without a caller-selected pair. The sitemap can derive model URLs
from the same published set.

Costs: a model outside the trailing-week leaderboard has no per-model page,
even if the aggregate store has facts for it. The comparison is the pair the
server selects, not any pair a reader might prefer.

Failure mode: an unavailable or empty trailing-week leaderboard supplies no
model pages to list. It does not make the route family broader or expose an
unknown model through a different response.

### Option B - Caller-selected comparison pair

Put the two model identifiers in query parameters and render the requested pair
on one comparison page.

Rejected: the pair would be caller-controlled view state on an unauthenticated
surface. That is the state ADR-0024 decision 8 and ADR-0028 decision 2 refuse.
It would also make the sitemap unable to enumerate the comparison pages without
listing every possible pair.

### Option C - Unbounded page for every model

Create a page for every model identifier known to the instance, regardless of
whether the model appears in a published window.

Rejected: the route family and sitemap would be unbounded by the published
leaderboard. The sitemap would become a directory of models the public
statistics surface does not publish, and the route would expose a larger
identifier set than the published figures require.

## Decision

Option A is selected.

1. **One bounded route family.** Per-model pages live under the single prefix
   `/site/models/`. A model page exists only when that model appears in the
   published leaderboard of the trailing week, so the family cannot exceed
   the leaderboard limit of twenty-five models. No operator-chosen path is
   mounted.

   `rust/src/server/middleware.rs::is_public_site_path` gains one bounded
   rule in the same shape as the operator Markdown-page rule: the
   `/site/models/` prefix followed by exactly one further segment with no
   slash in it. The fixed comparison route is `/site/models/compare`. The
   profile-blind `is_unconditionally_public` list is unchanged, and the
   family is mounted only under an operator-public deployment profile.

2. **A safe model token.** The model segment carries the model identifier,
   percent-encoded once. The handler resolves that identifier against the
   models the instance knows and serves for the published leaderboard. A
   segment that is not a known model answers with the same response as every
   other unknown model. The response does not reflect the supplied segment.

3. **A server-rendered comparison.** The fixed path
   `/site/models/compare` compares the two busiest models of the trailing
   week, selected by the server from the same published leaderboard. The pair
   is never taken from the query string, from a caller-selected path, or from
   a fragment. Each model’s own figures are shown side by side with the window
   label and the one-sentence definition belonging to every figure, exactly
   as ADR-0029 decision 4 requires.

4. **A bounded sitemap set.** The sitemap remains generated from the mounted
   page vocabulary as ADR-0025 requires. The model family contributes only
   the published-model set of the trailing week, bounded by twenty-five. The
   sitemap never lists an unbounded set of models or a model page for a model
   the instance does not publish.

5. **One canonical from the declared origin.** A per-model page’s canonical
   link and social tags are built from the declared origin,
   `[registration].base_url` projected onto server state, and that page’s own
   path. They are never built from a reflected `Host` header. The same rule
   applies to the fixed comparison page, and the shared shell omits URL tags
   when no origin is declared.

6. **The disclosure boundary is unchanged.** A per-model page publishes the
   same figures the statistics page publishes for that model, and nothing
   else. No account, credential, cost, byte count, error text, request
   identity, or member reaches a per-model or comparison page.

## Consequences

### Positive

- A reader can open a stable page for a model the instance already publishes
  without searching an unbounded model vocabulary.
- The comparison answers a fixed, useful question using the two busiest
  published models while keeping the pair out of caller-controlled state.
- The sitemap stays a projection of mounted pages and a bounded model set.
- Every page’s canonical and social URLs remain attributable to the declared
  origin and the page’s own path.
- The new pages reuse already-published figures and preserve their window
  labels, definitions, and disclosure limits.

### Negative

- Models outside the trailing-week leaderboard do not receive a per-model
  page, even though other stores may retain their historical aggregate rows.
- A reader cannot select an arbitrary pair for comparison. The pair changes
  only when the server’s trailing-week leaderboard changes.
- The model family requires a deliberate route predicate and a handler-level
  model lookup; a prefix-only public exception would violate this decision.

### Neutral or deferred

- The statistics page’s published windows, one-day rollup granularity, and
  twenty-five-model leaderboard bound are unchanged.
- The stored-page vocabulary and code-owned documentation vocabulary are
  unchanged. A per-model page is not a stored page.
- Arbitrary model pairs, models outside the published leaderboard, and other
  deferred model facts remain out of scope.
- The fixed comparison route is one page; the route does not create a page for
  every possible pair.

## Compatibility and migration

An instance upgrading mounts the model routes only under an operator-public
deployment profile. A closed profile mounts none of them. Existing public pages,
documentation paths, stored Markdown pages, the statistics page, and the
profile-blind public-path list remain unchanged.

The route family adds no stored page, configuration leaf, or caller-controlled
setting. It reads the already-published leaderboard and figures, so the route
decision requires no database migration. The existing sitemap source remains
its mounted page vocabulary plus the model set this decision admits.

## Security and reliability implications

- The model family is bounded by the same trailing-week leaderboard the
  public statistics page publishes. The path predicate does not make arbitrary
  `/site/` paths public, and the profile-blind list gains no entry.
- Model identifiers are encoded once and resolved against known models. An
  unknown identifier receives the uniform unknown-model response and is not
  reflected into the page.
- The comparison pair is fixed by server selection. A query parameter, a
  caller-selected model path, or a fragment cannot expand the pair or change
  the published window.
- The pages publish only the existing per-model public statistics facts. The
  projection continues to omit account, credential, cost, byte-count, error
  text, request-identity, and member facts.
- The surface remains server-rendered and script-free under its existing
  public content security policy. No browser-side request or third-party
  asset is needed to select or compare the published models.
- The existing public read budget, cache, and failed-read behavior remain the
  applicable reliability boundary; this route decision does not widen them.

## Verification

- Unit tests prove the model path rule accepts exactly one segment after
  `/site/models/`, rejects a missing or additional segment, and resolves only
  an identifier known to the published leaderboard.
- Integration tests prove a per-model route and the fixed comparison route
  are served under an operator-public profile and are not mounted under a
  closed profile. The profile-blind public-path list remains unchanged.
- Negative tests prove every unknown model receives the same response and
  that the identifier is not reflected. The comparison pair comes from the
  two busiest models of the trailing-week leaderboard and does not vary with
  a query parameter or fragment.
- Sitemap tests prove the model URLs come only from the published trailing-week
  leaderboard and never exceed twenty-five. Canonical and social tests prove
  they use the declared origin and page path, omit URL tags when it is absent,
  and do not vary with a request `Host` header.
- Page tests prove each published figure retains its own window label and
  one-sentence definition, and the new markup carries no forbidden fact. The
  public response retains its script-forbidding content security policy.
- The full serial workspace suite, strict Clippy checks with and without
  default features, and the tooling suite pass for the implementation.

## Supersession

This record supersedes none and rewrites none of the related records. It
qualifies **ADR-0024 decision 8** by applying the no-parameter and no-state
rule to the model pair while keeping the published windows and bounds fixed.
It qualifies **ADR-0028 decision 2** by stating that the comparison is a
server-selected fixed page, not caller-controlled URL view state.

It qualifies **ADR-0029 decision 4** by requiring the methodology definition
for every figure on the new pages, and decision 7 by ending the deferral only
for this bounded model family and its fixed comparison page. The other facts
deferred by ADR-0029 remain deferred.

It extends ADR-0025’s sitemap and declared-origin rules to the bounded model
family and its fixed comparison path without changing that record’s decision.
ADR-0025’s rule that an absolute public URL comes only from the declared
origin remains in force, as do every other decision and the disclosure,
profile-gate, script-free, and content-security boundaries of the related
records.
