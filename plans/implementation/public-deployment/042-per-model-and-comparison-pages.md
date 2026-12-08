# Public Deployment Milestone 042 — Per-model and comparison pages

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-42--per-model-and-comparison-pages`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md` (accepted; the discovery artefacts, the one declared origin, and the canonical rule this milestone's routes must live under)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 8 forbids a query parameter that changes a window or a bound — this milestone qualifies it for the comparison's model pair)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` (accepted; decision 2 refuses a view state in the URL on this surface)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 4 keeps the methodology block defining every published figure, and decision 7 keeps per-model and comparison pages out)
- A new ADR (the next global number) is a hard dependency. It must decide the route family the per-model pages occupy and its bound, how a comparison names the two models it compares without putting caller-controlled state on the surface, what the sitemap may list given that a model set is unbounded, and the canonical and social rule for a path outside the stored page vocabulary. Stop before implementation if the ADR is not accepted.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_5.png` is the methodology table and the model comparisons this milestone answers.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish a page per model and a page that compares two models, so a reader can
read about one model or read two against each other instead of reading the
leaderboard and doing the arithmetic.

The figures exist. The per-model rows are already published on the
statistics page, and the aggregate store keeps them for every model of the
window, not only the busiest twenty-five. What does not exist is a route:
the public path list is a fixed set of exact literals, and a per-model page
is a family of paths.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the route ADR named
above. The route family is bounded by a decision that has to be taken before
the mount exists, and the comparison's model pair is the caller-controlled
state ADR-0024 refused for a window.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/src/server/middleware.rs::is_public_site_path` — the public paths are exact literals on purpose: the eight stored pages, the seven documentation paths, the two discovery documents, the static asset prefixes, and the registration and invitation paths. A prefix rule would make every future `/site` route public by accident.
- `rust/src/public_site.rs` — `PAGE_SLUGS` is the stored page vocabulary (eight slugs) and the public stylesheet owns the surface's pixel design.
- `rust/src/public_site_docs.rs` — the code-owned documentation vocabulary (six topics) and `topic_path`, which the sitemap is generated from beside `PAGE_SLUGS`.
- `rust/src/server/public_site.rs` — `render_shell` matches the page path against the declared origin to place the canonical link and the social tags, so a path outside the stored vocabulary has no canonical today.
- `rust/src/db/repositories.rs` — the week and month projections bound their per-model rows at `PUBLIC_WEEK_SERIES_MODEL_LIMIT` (25); the aggregate store itself keeps a row for every model of the window.
- `rust/src/public_stats.rs` — the projection's per-model types, the cache, the read budget, and the forbidden-column guard.

## 4. Invariants that must not regress

- The public path list stays an exact-literal list, or the ADR replaces it deliberately; a prefix rule that makes a future route public by accident does not come back.
- The stored page vocabulary stays at eight slugs and the code-owned documentation vocabulary at six topics; a per-model page is not a stored page.
- The declared origin is the only source of an absolute public URL, and a canonical is never built from a reflected `Host` header.
- No account, credential, cost, byte count, error text, request identity, or member reaches a per-model page.
- The published model bound (25) and the granularity (one day per bucket) of the statistics page are unchanged; a per-model page is a separate surface, not a widening of the leaderboard.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- The read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- A route that names a model that is not in the window answers the same way for every model that is not, without distinguishing the reasons.
- No stored state, no configuration leaf, and no migration unless the ADR requires an index.

## 5. Scope

### In scope

- The per-model route family, its bound, and the model's own figures on the
  page it serves.
- The comparison surface, and the ADR's answer to how it names two models.
- The sitemap's treatment of a family of paths, given that a model set is
  unbounded.
- The canonical and social rule for a path outside the stored page
  vocabulary.
- The figure definitions for whatever each new page publishes.
- The documentation that states the route family and its bounds.

### Explicitly out of scope

- The stored page vocabulary, the code-owned documentation section, and the
  operator's Markdown page namespace, which are unchanged.
- The remaining deferred facts: unique users and weekly retention, market
  share by provider or by model author, cost per session, geography,
  benchmark scores, the thirty-day percentile, and the caller-chosen period.
- The statistics page's own figures, its windows, and its bounds.
- The robots document's own rules, which the ADR reviews if the new paths
  change what the root disallows.

## 6. Required production changes

**The route family.** A per-model page needs a path. The ADR decides its
shape and its bound: a fixed set of pages, a bounded set the instance
publishes, or a family under one prefix with a bounded path vocabulary. The
gate in `is_public_site_path` is exact literals by design, so a family
means a deliberate change to that predicate, and the ADR is where that
change is decided.

**The model vocabulary.** A path segment that names a model must be a
bounded, safe token, not an arbitrary string passed to a query. The
identifier is resolved against the models the instance knows, and a model
that is unknown answers the same way for every unknown model.

**The comparison.** Comparing two models means naming two. A pair in the
query string is caller-controlled state on an unauthenticated surface, which
ADR-0024 decision 8 and ADR-0028 decision 2 both refused. The ADR decides
the form: a comparison page per pair is unbounded, so the options are a
bounded set of published pairs, a server-side selection with a fixed
vocabulary, or a comparison the reader reaches from a fixed comparison
table whose rows are links the server rendered.

**The sitemap.** The sitemap is generated from `PAGE_SLUGS` and
`topic_path`, so it cannot drift from the mounted routes. A family of
per-model paths is unbounded, so the ADR decides what the sitemap lists: the
published models of the busiest window, a bounded set, or nothing — a
sitemap that listed every model would be a directory the instance does not
control.

**The canonical.** `render_shell` places the canonical link and the social
tags where the page path and the declared origin meet. A per-model path
needs its own rule, built from the declared origin and never from a reflected
header.

**The figures.** Each new page publishes figures the projection already
publishes, with the window's label and its own one-sentence definitions, so
the methodology rule M034 pinned applies to them too.

## 7. Ordered work packages

### Work package A — The route ADR (hard dependency)

Intent: settle the route family, its bound, the comparison's form, the
sitemap's rule, and the canonical.

Required changes: write and accept the ADR, qualifying ADR-0025, ADR-0024
decision 8, ADR-0028 decision 2, and ADR-0029 decisions 4 and 7; record the
rejected route shapes.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The route family and the gate

Intent: mount the family deliberately, in the profile-gated predicate.

Required changes: the path predicate change the ADR chose; the mount under
the operator-public profile only; the profile-blind list unchanged.

Acceptance evidence: an integration target proves a per-model path is served
under an operator-public profile and refused under a closed one.

### Work package C — The per-model page

Intent: publish one model's own figures over a published window.

Required changes: the handler; the model resolution; the window's label; the
figures the projection publishes for that model, including the cache and
latency counters the leaderboard shows.

Acceptance evidence: the served markup carries that model's figures with
their window and their definitions, and no other model's.

### Work package D — The comparison

Intent: publish two models against each other, in the form the ADR chose.

Required changes: the comparison surface; the fixed vocabulary or the
server-rendered links the ADR chose; the per-model figures for both.

Acceptance evidence: the served markup carries both models' figures and the
comparison's own totals, and the surface carries no caller-controlled state
the ADR did not admit.

### Work package E — The sitemap and the canonical

Intent: keep the discovery artefacts true of the routes that exist.

Required changes: the sitemap's treatment of the family; the canonical and
social rule for a per-model path, built from the declared origin.

Acceptance evidence: the sitemap lists exactly what the ADR admits and
nothing unbounded; the canonical on a per-model page uses the declared
origin.

### Work package F — The guards and the documentation

Intent: keep the vocabulary and the boundary visible.

Required changes: the tooling guard that the stored page vocabulary stays at
eight slugs and the documentation vocabulary at six topics; the
forbidden-column guard over the new queries; the API reference's route
family and bounds.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

Both pages are reads over the same stores the statistics page reads. A
failed read leaves the figures absent and the failed-read degradation
unchanged. An unknown model answers the same way for every unknown model,
so the response does not distinguish a model that does not exist from a
model that had no traffic.

The per-peer read budget and the single-flight cache apply to the new
routes, and the cache key must separate a per-model page from the
statistics page's projection. Nothing is written and nothing needs a
restart.

## 9. Compatibility and migration

An instance upgrading mounts the family under the operator-public profile
only; the stored page vocabulary, the documentation section, the operator's
Markdown pages, and the statistics page are unchanged. No migration is
required, because the per-model figures are already stored; if the ADR
requires an index for the model's own row, that is one additive migration
with a checksum entry.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the model identifier resolves to a known model; an unknown model
  answers uniformly; the path segment rejects a value that is not a safe
  token.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the
  per-model page carries that model's figures with their window and their
  definitions, and the comparison carries both models.
- Negative — an unknown model, a malformed path, and an unsafe identifier
  each answer the same way, and none of them reflects the identifier back.
- Guard — the page-vocabulary guard still fails a ninth stored slug; the
  forbidden-column guard still fails an account, a cost, or a request
  identity in a new query.
- Compatibility — the existing fixed-window targets pass unchanged, and the
  documentation-path targets pass unchanged.

All Rust targets run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1`.

## 12. Documentation updates

- `docs/api-reference.md` — the public route family, its bounds, and the
  comparison's form.
- `CHANGELOG.md` under Changed — the public site serves per-model and
  comparison pages, if the ADR admits them.
- The public-deployment roadmap's milestone 42 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- A per-model page publishes that model's own figures over a published
  window, labelled with the window and defined in one sentence each.
- A comparison publishes two models against each other, and the surface
  carries no caller-controlled state the ADR did not admit.
- The path list is exact-literal or deliberately bounded by the ADR, and a
  closed instance mounts none of it.
- The sitemap lists exactly what the ADR admits, and a canonical is built
  from the declared origin.
- The stored page vocabulary stays at eight slugs and the documentation
  vocabulary at six topics.
- No account, credential, cost, byte count, error text, request identity, or
  member reaches a new page.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
route family can only be mounted by making a prefix rule public by
accident; the comparison can only be expressed as an unbounded pair in the
query string; the sitemap can only be kept true by listing an unbounded set;
or the work would widen the statistics page's model bound rather than add a
separate surface.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for a per-model page and for a comparison,
  captured live against a rebuilt instance.
- The evidence that a closed instance mounts neither, and that the stored
  page vocabulary is unchanged.

## 16. Handoff notes

- The ADR is the gate. Two decisions carry the weight: the route family's
  bound, and the comparison's form. A pair in the query string is the thing
  ADR-0024 refused for a window.
- Do not widen the leaderboard's model bound to serve this. A per-model page
  is a separate surface over figures the store already keeps for every
  model.
- The path list is exact literals on purpose. If the ADR admits a family,
  the change to that predicate is the ADR's, not a convenience.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
