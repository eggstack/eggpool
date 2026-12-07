# Public Deployment Milestone 031 — Each model's own figures, a leaderboard, and a methodology

Status: implemented

Repository baseline: `545de6c12d38c0552411a561568e17097ab9421c`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-31--each-models-own-figures-a-leaderboard-and-a-methodology`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decisions 1, 2, 3 and 4 are this milestone's work)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (decision 2 already allows the week projection to carry the cache counters and the latency sum; decision 1's published figure set is qualified by ADR-0029)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md` (the surface stays script-free and every new rule binds to a projected palette role)

Primary class: polish

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` - the captured screenshots of
  `https://opencode.ai/data` this milestone's facts and layout were read
  from. `ref_1.png` is the model-data header with the top-models chart and
  the leaderboard grid this milestone's card grid answers; `ref_2.png` the
  new-models, unique-users and weekly-retention sections; `ref_3.png` the
  retention tail with session cost, token cost and cache ratio; `ref_4.png`
  the cache-ratio tail with market share, the geographic breakdown and the
  benchmarks; `ref_5.png` the methodology table this milestone's methodology
  block answers, and the model comparisons.
- `https://opencode.ai/data` - the live page the captures were taken from.
  It is a client-side application; the reference is a guide for facts and
  layout, never for an interaction model.

## 1. Objective

Publish, for every model of the published week, the figures a reader asks
of a model-data page and the store already holds: the model's tokens and
their share of the week, its cache-read and cache-write counters, its cache
read share, and its mean upstream latency. Present them as a ranked
leaderboard above the complete rows, and state each published figure's
definition in a code-owned methodology block on the same page.

No window changes, no caller-controlled period, no new store, no new state,
no new migration, no new configuration leaf, and no program.

## 2. Why this milestone is ready

The counters this milestone publishes are already stored and already
allowed. The rollup writer records a model's cache-read tokens,
cache-write tokens and summed upstream latency beside its request and token
counters, and ADR-0024 decision 2 already specifies that the week
projection selects "bucket date, model, request count, error count, input,
output, cache-read, and cache-write tokens, and the latency and
first-byte sums". The per-model query simply did not select them, so
publishing them per model is inside the existing allowlist and needs no new
projection, no new dimension and no new store.

One decision was outstanding and is now settled: ADR-0029 is accepted, and
it qualifies ADR-0024's published figure set, fixes the definition of a
model's tokens, keeps the cache read share's definition and its name, and
authorises a leaderboard and a methodology block. The per-model share
figures, the cache read share and the mean latency need no decision of
their own.

The hard dependencies (M015, M017, M022, M028) are closed, and M029 and
M030 are closed, so the metric control, the chart-aligned table and the
cross-highlight this milestone's figures sit beside are all in place.

## 3. Current implementation evidence

**The per-model query did not select the cache counters or the latency
sum.** `PUBLIC_WEEK_MODELS_SQL` selected `model_id`, the request count,
the error count, the input tokens and the output tokens, and grouped by
model alone (`rust/src/db/repositories.rs:2365-2378` at baseline). The
cache counters and the latency sum were selected by the window's totals
query only, so a model's own cache share and mean latency were not in the
projection at all.

**The model rows carried five figures.** `render_week_models` published
the model, its requests, its share of the week, its errors, its input
tokens and its output tokens (`rust/src/server/public_site.rs:1841` at
baseline). There was no token total, no token share, no cache counter, no
cache read share and no latency figure for a model.

**The page had no leaderboard and no methodology block.** The statistics
page rendered the week summary, the freshness line, the week's metric
grid, the traffic panel with its metric control, the per-model rows, the
day's metrics, the day's chart and the day's model rows
(`render_stats`, `rust/src/server/public_site.rs:1606` at baseline). No
section ranked the models, and no section stated how any figure is
collected.

**The cache read share existed only for the window.** `cache_read_share_pct`
(`rust/src/public_stats.rs:246`) is defined as cache reads over input
plus cache reads, and the page published it for the week as a whole. The
function is a pure ratio over two integers, so the same definition applies
to a model without any change to it.

**The precision design system already projects the roles this
milestone's rules need.** The public stylesheet binds every rule to a
projected palette role (`rust/src/public_site.rs::SITE_CSS`), and
ADR-0026 keeps the surface script-free with no third-party asset and no
web font.

### Why the earlier milestones did not reach these figures

The M022 milestone built the week from the rollup store and published the
window's own figures; the per-model rows it left were the five the query
selected. The M029 milestone made the page explorable over the metrics the
projection already published, and its metric control stays over those same
four metrics. Nothing in either milestone widened the projection's
allowlist, and the guards that exist — the window guard, the disclosure
guard and the interaction guard — read the projection's SQL rather than
the published figure set, so no guard failed while these figures stayed
unpublished.

## 4. Invariants that must not regress

- The surface stays unauthenticated, server-rendered, and script-free:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`, no
  script, no event handler, no third-party asset, no web font.
- The metric control stays one native radio group over the same four
  published metrics, carrying no query parameter, no fragment, no
  server-side view state, and no stored setting (ADR-0028 decision 4,
  refined by ADR-0029 decision 4).
- The two windows, their labels, their sources, and their bounds are
  unchanged; the page never sums across them and never blends them.
- The disclosure boundary is unchanged: no provider, no account, no
  member, no cost, no byte count, no error text, and no geography reaches
  the page. The per-model query still groups by model alone.
- The cache read share keeps its definition — cache reads over input plus
  cache reads — and is never called a hit rate.
- A model's tokens are its input plus its output tokens; the cache
  counters stay beside that figure rather than inside it.
- Every class the statistics markup uses keeps its own stylesheet rule,
  and no literal colour enters the stylesheet.
- The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 5. Scope

### In scope

- The per-model week query's selection of the cache counters and the
  latency sum, and the mapping of those counters into the published row.
- The published model's own figures: tokens, token share, cache-read and
  cache-write counters, cache read share, and mean latency.
- A ranked leaderboard of the published models, above the complete rows.
- A code-owned methodology block that defines every figure the page
  publishes.
- The per-model table's extended column set.
- The stylesheet rules for the leaderboard and the methodology block,
  bound to the projected palette roles.
- Regression evidence in a new Rust integration target and the existing
  tooling guard, plus this plan, the closure record, the roadmap rows, the
  registry rows, and the `CHANGELOG.md` entry.

### Explicitly out of scope

- Any change to the two windows, their bounds, their labels, or their
  sources.
- A change against a preceding period. ADR-0029 decision 5 owns that
  figure, and it lands in the next milestone, M032.
- A third fixed window. ADR-0029 decision 6 defers it to a later
  milestone, and M033 registers that work.
- A visitor-chosen period, a granularity control, or any other
  caller-controlled state.
- Any figure the reference guide publishes that this store does not hold:
  unique users, weekly retention, market share by provider or by model
  author, cost per session, a geographic breakdown, benchmark scores, and
  per-model or comparison pages. ADR-0029 decision 7 keeps them out, and
  the roadmap records each as deferred work with the condition it needs.
- A change to the metric control, the chart, the aligned table, the
  cross-highlight, or the day window's figures.
- A provider, account, cost, member, or geography figure in any form.

## 6. Required production changes

**Storage and migrations.** None. The rollup store already carries
`cache_read_tokens`, `cache_write_tokens`, and `latency_ms_sum`; the
migration set is untouched.

**Projection and DTOs.** The per-model week query selects the three
counters it already stored, still grouped by model alone and still
bounded by the same twenty-five-model limit. The published row gains the
model's tokens (input plus output), its share of the window's tokens, its
cache counters, its cache read share, its mean upstream latency per
request, and — in the next milestone — the change against a preceding
period. The mean latency is the summed upstream latency divided by the
model's request count; it is a mean and not a percentile, because a
percentile cannot be computed from a sum.

**Renderer.** The statistics renderer gains a leaderboard section above the
traffic panel and a methodology section below the day's rows. The
leaderboard is a card grid: rank, model, tokens, the change against the
preceding period (the next milestone's figure, rendered as an em dash
until it lands), a share bar, and a facts line carrying the model's
requests, errors, cache read share and mean latency. Every figure on a
card is text; the bar is decoration over the published percentage, never
a second source of it. The per-model table gains the token, token-share,
cache-counter, cache-read-share and latency columns.

**Stylesheet.** The new rules bind to the roles the palette already
projects: no literal colour, no new role, no new font, no motion outside
the reduced-motion guard. The leaderboard uses a grid that reflows to one
column at a narrow width, and its model name wraps rather than overflow.
The per-model rows carry more columns than the surface can hold at every
width, so the table takes its own class and scrolls inside the existing
table wrapper, exactly as the chart-aligned table does: its cells do not
wrap, so a model identifier never breaks in the middle of a word and a
header never breaks in the middle of a word. The leaderboard's figures carry
the type roles the design system already assigns: the token count and the
change are metrics and the rank is an index label, so they name the
monospace stack the metrics name, and the design-language guard's named list
carries them for that reason.

**Operator surface.** None. The figures are code-owned and the operator
configures nothing about them.

**Security and auth.** The public surface's existing gates are unchanged.
The published figures stay inside the disclosure boundary: the leaderboard
repeats figures the model rows already publish, so it introduces no new
fact, and the per-model query still groups by model alone.

**Documentation and guards.** A new Rust integration target proves the
served markup; the tooling guard proves the projection carries the figures
the page publishes, that the methodology defines each published figure,
and that the surface never calls the cache read share a hit rate.

## 7. Ordered work packages

### Work package A — The model's own figures

Intent: carry the counters the store already keeps into the published row.

Required changes: extend the per-model week query with the cache counters
and the latency sum; extend the published model with the tokens, the token
share, the cache read share and the mean latency; keep the query grouped by
model alone and keep the model bound unchanged.

Acceptance evidence: a Rust test proves each model's cache counters, cache
read share and mean latency appear in the served markup, and a unit test
proves the cache read share keeps its definition at a zero denominator.

### Work package B — The leaderboard and the extended rows

Intent: let a reader see the shape of the traffic before the complete
rows, and give the complete rows the same figures in full.

Required changes: render a ranked leaderboard of the published models
above the traffic panel, each card carrying the rank, the model, its
tokens, the change figure, the share bar and its facts line; extend the
per-model table with the token, token-share, change, cache-counter,
cache-read-share and latency columns; give that table its own class so it
scrolls inside the existing wrapper instead of squeezing its columns; add
the stylesheet rules for both.

Acceptance evidence: a Rust test proves the leaderboard ranks the models
by their traffic and that the table carries the new headings; the tooling
guard proves every class the markup uses is styled.

### Work package C — The methodology block

Intent: state every published figure's definition on the page, in the
page's own words.

Required changes: render a code-owned methodology section that defines the
windows, the update cadence, requests, errors, tokens, the cache read
share, the token share, the average latency, the change against the
preceding week, and the model coverage. The block states definitions and
publishes no figure of its own.

Acceptance evidence: a Rust test proves the page carries a methodology
section that defines each published figure, and the tooling guard proves
the definitions cover the figures the markup publishes.

## 8. Failure, cancellation, restart, contention semantics

The projection is read-only. A failed read of the aggregate store renders
the page's existing unavailable note, exactly as it did before this
milestone; no partial leaderboard and no partial methodology block is
rendered, because both are rendered from the same projection value.

A refresh costs no additional read over the baseline: the counters come
from the same per-model query the rows already used, so the read budget,
the single-flight cache and the sixty-second cache lifetime are unchanged.
The next milestone's preceding-period query is the one that adds a read,
and it is bounded by the same window and the same model bound.

Restart and cancellation need no handling: nothing is written, no state is
held, and the page is rendered from a value the projection already owns.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no route, and no
query parameter. The published Rust struct `PublicWeekModel` gains
fields; the crate is not published as a library API and the only consumer
is this repository, so the change is additive in practice.

An instance whose rollups are empty renders the same empty week it
renders today, because the leaderboard and the methodology block are
rendered from the same values the rows already carry, and the leaderboard
is omitted when no model is published.

A reader's view of an existing instance changes in one way only: the
per-model table gains columns and the page gains two sections. The
figures are the same ones the window already published, seen per model.

## 10. Required tests

- `rust/tests/public_site_stats_leaderboard.rs` (new target): the
  leaderboard ranks the models by their traffic; each model publishes its
  own cache and latency figures; the page states how its figures are
  collected; the published figures carry no operator-identifying fact.
  The target needs its own process because the public statistics
  projection is cached per process for sixty seconds and is not keyed by
  database.
- `rust/src/public_stats.rs` unit tests: the cache read share and the
  token share keep their definitions at a zero denominator; the week SQL
  carries the counters the page publishes and still omits the forbidden
  columns.
- `tests/tooling/test_public_stats_interaction.py`: the projection
  carries the figures the models publish; the methodology states every
  published figure; the public surface never calls a cache share a hit
  rate.
- The existing public-site and statistics suites unchanged:
  `public_site`, `public_site_stats_interaction`, and
  `public_site_stats_week`.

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

Plus the focused target:

```bash
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
```

## 12. Documentation updates

- `CHANGELOG.md` under Added, describing the published figures, the
  leaderboard and the methodology block.
- The public-deployment roadmap's milestone 31 body and its status row.
- The registry's dependency-ready table, its recently-closed table, its
  subsystem row, and a paragraph recording the milestone's registration.
- The closure record under `plans/closure/public-deployment/`.

## 13. Acceptance criteria

- The page publishes, per model, its tokens, its share of the window's
  tokens, its cache-read and cache-write counters, its cache read share,
  and its mean upstream latency.
- The leaderboard ranks the published models by their traffic and every
  figure on a card is text.
- The page carries a methodology section that defines every figure the
  page publishes.
- The cache read share keeps its definition and is never called a hit
  rate.
- No provider, account, member, cost, byte count, error text, or
  geography reaches the page.
- The surface stays script-free and the content security policy is
  unchanged.
- The metric control, the two windows, the read budget, the cache, and
  the disclosure boundary are unchanged.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 14. Stop conditions

Stop and report rather than improvise when: the per-model query would have
to select a provider, account, or member dimension; the cache read share
would have to change its definition; a figure would need a store the
instance does not keep; the surface would need a program or a
caller-controlled state; a migration would be needed; or repo evidence
contradicts a canonical invariant.

## 15. Closure evidence required

- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the leaderboard, the extended rows, and
  the methodology block, captured live against a rebuilt instance.
- The evidence that the disclosure boundary is unchanged.
- The evidence that the surface stays script-free and the content
  security policy is unchanged.
- Any deviation from this plan's letter, with the reason.

## 16. Handoff notes

- The change against a preceding period is ADR-0029 decision 5 and lands
  in the next milestone, M032. The leaderboard renders its figure as an
  em dash until that milestone lands, and the table's change column takes
  the same value.
- The trailing thirty-day window is ADR-0029 decision 6 and is deferred to
  M033, which is registered and unimplemented.
- The public statistics projection is cached per process for sixty
  seconds and is not keyed by database, so a test that needs a different
  fixture needs its own test binary.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
- Reference captures for the deferred figures live at
  `/Users/davidbowman/projects/references/eggui`; see the header of this
  plan for which capture carries which section.
