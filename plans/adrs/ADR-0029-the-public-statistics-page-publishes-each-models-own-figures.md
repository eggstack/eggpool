# ADR-0029: The public statistics page publishes each model's own figures

Status: accepted

Date: 2026-12-07

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (the disclosure boundary; unchanged by this record)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decisions 1, 5, 6 and 8 are qualified by this record** - decisions 2, 3,
  4 and 7 stay in force)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (the surface stays script-free)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (**decision 4 is refined by this record** - the metric control still chooses
  between the same four published metrics, and the new figures are per-model
  rows rather than a fifth chart metric)

## Context

The public statistics page publishes a rollup-backed week and a request-backed
day, split by model. A model's row carries its request count, its share of the
week's requests, its error count, and its two token counts. The page says what
it shows and when it was made, but a reader cannot tell how much traffic a model
carried in tokens rather than in calls, cannot tell how much of a model's input
came from a provider cache, cannot tell how long that model took on average,
and cannot tell whether the model is growing or shrinking.

The reference guide for this surface, `https://opencode.ai/data`, publishes
exactly those facts: a ranked leaderboard with each model's token volume, each
model's cache share, a change against the preceding period, and a methodology
table that states how every figure is collected. That reference is a client-side
application, and ADR-0028 already settled the interaction model without it: the
public surface stays script-free, and its figures come from markup and a
stylesheet.

The facts the reference publishes that EggPool can serve are already stored. The
aggregate store keeps a model's cache-read and cache-write tokens and its summed
upstream latency beside its request and token counters, and ADR-0024 decision 2
already allows the week projection to select them. The projection simply does not
select them per model yet, and the page publishes none of them.

Two questions cannot be answered by the projection alone. The first is a second
period: a change against the preceding week needs a period beside the published
one, while ADR-0024 decision 1 publishes two labelled windows and decision 8
forbids a new parameter and a new state. The second is the set of facts that
must stay out. The reference also publishes unique users, weekly retention,
market share by model author, cost per session, a geographic breakdown, and
benchmark scores, and none of them may be published by an EggPool instance
without a decision that is not this record's to make.

## Decision drivers

- The page must answer the questions a reader asks of a model-data page: which
  model carried the traffic, how much of it was tokens, how much of it came
  from a cache, and whether the model is growing.
- Every published figure must stay inside the disclosure boundary ADR-0017 set
  and ADR-0024 decision 2 restated: no provider, no account, no member, no
  cost, no byte count, no error text, and no geography.
- The surface stays unauthenticated, server-rendered, and script-free.
- A published figure must be derivable from a store the instance already keeps;
  a figure that needs a new store belongs to a milestone that says so and
  stops.
- A second period must be a fixed period, never one a caller chooses, and it
  must cost one bounded indexed read.

## Considered options

### Option A - Publish the model's own figures, and a fixed preceding period

Extend the per-model week rows with the counters the projection is already
allowed to select, publish a ranked leaderboard and a methodology block beside
them, and compare each model against the same seven-day window one period
earlier.

Benefits: every figure comes from a store the instance already keeps; a model's
own cache share and mean latency are the two facts an operator most often
lacks; a change against the preceding period is what makes a leaderboard
readable; no new store, no new state, and no caller-controlled parameter.

Costs: the page publishes more than it did; a refresh costs one more indexed
read of the aggregate store; the comparison needs a stated period, because the
aggregates are flushed periodically and a trailing week and the week before it
are not equally complete.

### Option B - Publish only what the current projection already selects

Keep the week as it is and add no figure.

Benefits: nothing changes, and the previous milestone's closure stands.

Costs: the reference guide's central facts stay unreachable, and the operator
direction that named it stays unanswered.

### Option C - Publish the reference's whole fact set

Add unique users, weekly retention, market share by model author, cost per
session, a geographic breakdown, and benchmark scores.

Benefits: the page would carry every section the reference carries.

Costs: each figure needs a store the instance does not keep, or a boundary this
record may not move. Unique users and retention need a member dimension the
aggregate store does not carry, and a small instance re-identifies a member at
a small denominator. Market share by provider is the disclosure the rollup
projection sums away on purpose, and market share by author needs a mapping the
repository does not hold. Cost per session needs a session the request log does
not record. A geographic breakdown needs a client address the request log does
not keep. Benchmark scores need a third-party catalogue. Publishing any of them
would move the disclosure boundary without a decision of its own.

## Decision

Option A is selected, with the additions and exclusions below.

1. **Each model's own figures.** The per-model week rows publish the model's
   requests and their share of the week, its tokens and their share of the
   week, its error count, its input and output token counts, its cache-read and
   cache-write token counts, its cache read share, and its mean upstream
   latency per request. The counters come from the aggregate store through the
   same per-model query, which selects the cache counters and the latency sum
   ADR-0024 decision 2 already allowed. No new column enters the store and no
   new dimension enters the projection.
2. **A model's tokens are its input plus its output tokens.** The cache
   counters are published beside that figure rather than inside it, because
   providers disagree about whether an input count already contains the reads
   they served from a cache.
3. **The cache read share keeps its definition and its name.** The same ratio,
   cache reads over input plus cache reads, is published per model as well as
   over the week, and it is never called a hit rate.
4. **A ranked leaderboard and a methodology block.** The page publishes a
   leaderboard that ranks the models of the published window, and a methodology
   block that states each published figure's definition. Both are code-owned,
   both are script-free, and neither publishes a figure of its own.
5. **A change against the preceding period.** The leaderboard publishes, for
   each model, the change in its tokens against the same seven-day window one
   period earlier, read from the same aggregate store. The comparison is a
   fixed period, never one a caller chooses, and the page states the period it
   compares against. The aggregates are flushed periodically, so the newest
   period is the least complete of the two, and the page keeps the existing
   statement that the newest minutes can lag.
6. **The page keeps two windows for now.** A third fixed window, the trailing
   thirty days, is deferred to a later milestone under this record. ADR-0024's
   two windows and their labels stay in force until that milestone takes it, and
   no figure is presented without the window it belongs to.
7. **The reference's other facts stay out.** Unique users, weekly retention,
   market share by provider or by model author, cost per session, a geographic
   breakdown, benchmark scores, and per-model or comparison pages are not
   published by this record. Each needs a store the instance does not keep, a
   boundary this record may not move, or an external supply, and each is
   recorded as deferred work in the public-deployment roadmap.

## Consequences

### Positive

- The page answers which model carried the traffic, in tokens as well as in
  calls, and how much of a model's input came from a cache.
- A reader can tell whether a model is growing or shrinking without reading
  two windows side by side.
- Every published figure's definition is on the page, in the page's own words.
- Nothing new is stored, and no visitor can change a window or a period.

### Negative

- The page publishes more figures, so the disclosure boundary has to be read
  figure by figure rather than by category.
- A refresh costs one more indexed read of the aggregate store, so the read
  budget is spent faster.
- The change against the preceding period compares two trailing windows whose
  newest minutes lag, so it is a direction rather than an exact figure.

### Neutral or deferred

- The trailing thirty-day window is deferred to a later milestone under this
  record.
- Unique users, weekly retention, market share by provider or author, cost per
  session, a geographic breakdown, benchmark scores, and per-model or comparison
  pages are deferred with the condition each would need.

## Compatibility and migration

No migration, no configuration leaf, no stored state, and no new route. An
instance upgrading sees a richer statistics page: the same two windows, the
same aggregates, and the same read budget, with more figures per model. The
projection selects two columns it was already allowed to select, so an instance
whose rollups are empty renders the same empty week it renders today.

## Security and reliability implications

- The published figures stay inside the disclosure boundary: no provider,
  account, member, cost, byte count, error text, or geography reaches the page.
  The per-model query still groups by model alone.
- The leaderboard repeats figures the model rows already publish, so it
  introduces no new fact.
- The comparison is a fixed period read from the same aggregate store, bounded
  by the same window and the same model bound, and it adds no caller-controlled
  state.
- A refresh reads the aggregate store once more than it did before this
  record, because the comparison is one further bounded indexed read over
  the same store; the per-peer read budget, the single-flight cache, and
  the sixty-second cache lifetime are unchanged.
- The surface stays script-free with the existing content security policy, and
  the leaderboard and the methodology block are markup and a stylesheet.

## Verification

- A Rust integration target proves the served markup carries each model's own
  token, cache, and latency figures, ranks the models, states the methodology,
  and carries no operator-identifying fact.
- A tooling guard proves the statistics markup's classes stay styled, that the
  per-model query carries the counters the page publishes and still omits the
  forbidden columns, that the methodology defines each published figure, and
  that the public surface never calls the cache read share a hit rate.
- A unit test pins the per-model query's bound against the named constant the
  caption states.
- A unit test proves the change is defined at every denominator, and that
  the preceding period is a fixed window beside the published one which
  accepts no parameter and covers the same models.
- The full serial workspace suite, the strict Clippy matrix with and without
  default features, and the tooling suite pass.

## Supersession

None.
