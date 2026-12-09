# ADR-0035: The provider-share window and the open-ended quantile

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

- `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md`
  (the closed period vocabulary this record reads with; no decision of that
  record is qualified)
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md`
  (**decision 3 is qualified by this record** - decisions 1, 2 and 4 to 7 stay
  in force)
- `plans/adrs/ADR-0034-a-latency-distribution-for-the-thirty-day-window.md`
  (**decision 4 is qualified by this record** - decisions 1 to 3 and 5 to 7 stay
  in force)

## Context

ADR-0031 replaced the statistics page's three fixed windows with a closed,
code-owned period vocabulary: `1h`, `6h`, `12h`, and `24h` are answered
from the request log, and `2d`, `7d`, `14d`, and `30d` are answered
from the aggregate store. ADR-0032 then decided the six deferred disclosure
facts against the window vocabulary that existed when it was written.

ADR-0032 decision 3 reads: "A provider may be named only in a share of the
week and month windows' requests, computed from the aggregate store those
windows already read and grouped by `provider_id`." The week and the month
were then the two aggregate-backed windows. The implemented provider share
follows the selected aggregate-backed period, so it is also published for the
two-day and the fourteen-day periods. The measure, the derivation, and the
disclosure rule are unchanged: the share is a percentage of the period's
requests, a provider below one percent joins one *Other providers* row,
exactly one percent may be named, and `provider_id` is selected in that
query alone. Only the list of windows differs from the record's wording, and
the difference follows from the period vocabulary ADR-0031 established.

ADR-0034 decision 3 makes the last latency bucket open-ended, and its
decision 4 reads: "The published figure is that bucket's upper bound, so the
true value is at or below the figure and within one bucket width." An
open-ended bucket has no upper bound. Its largest finite boundary is its
lower edge, so a quantile whose rank falls in that band has a floor and not a
ceiling, and the histogram's resolution does not bound its error. The
implementation published that figure beside the resolution as though the bound
held, and the documentation repeated the claim.

Both are the same shape of problem: an accepted record's wording was written
against one window list or one bucket set, and the implementation met a case
the wording did not reach. An accepted ADR is historical, so neither record is
rewritten; this record qualifies the two decisions and states what the
published surface may claim.

## Decision drivers

- A published figure must never carry a bound its source cannot support.
- The disclosure rule that governs a figure must hold identically for every
  period that figure is published for.
- An accepted decision record is qualified, never rewritten.
- The qualification is recorded once, in one place, and read by the closure
  records that depend on it.

## Considered options

### Option A - Narrow the provider share and keep the open-tail figure

Publish the provider share only for `7d` and `30d`, and leave the
open-tail quantile published as it is.

Benefits: the implementation then matches both records' wording without a new
record.

Costs: the provider share disappears from the two-day and the fourteen-day
views for no disclosure reason, so the figure's presence follows the old
window list rather than any property of the figure; and the open-tail figure
keeps a claim its data cannot support, which is a published-figure defect
rather than a wording difference.

Rejected.

### Option B - Narrow the provider share and withhold an open-tail quantile

Publish the provider share only for `7d` and `30d`, and publish no
quantile whose rank falls in the open-ended band.

Benefits: every published figure keeps an upper bound, and no page states a
bound it does not have.

Costs: it discards a true fact - the quantile is at least the band's lower
edge - and it adds a second reason for a figure to be absent, which the
record that admitted the histogram did not decide.

Rejected.

### Option C - Follow the period, and publish an open-tail figure as a lower bound

Publish the provider share for every aggregate-backed period, and publish a
quantile read from the open-ended band as a lower bound marked as one.

Benefits: the provider share's disclosure rule applies identically wherever
the figure appears; every published figure states the kind of bound it has;
and the histogram's fixed bucket set, the estimate's derivation, and the
day's exact percentiles are untouched.

Costs: the same figure name carries two kinds of value, so the page must say
which one is on screen; and the qualification of two accepted decisions has to
be recorded and read.

Selected.

## Decision

Option C is selected.

1. **The provider share follows the selected aggregate-backed period.**
   ADR-0032 decision 3's window list is read as the aggregate-backed windows
   of ADR-0031's period vocabulary: `2d`, `7d`, `14d`, and `30d`. The
   share's measure, its derivation from the aggregate store the period
   already reads, its grouping by `provider_id`, and its disclosure rule - a
   provider below one percent joins one *Other providers* row, exactly one
   percent may be named, no model-level provider breakdown and no
   account-level fact are published, and `provider_id` is permitted in that
   query alone - are unchanged and apply identically to every period the
   figure is published for. A request-backed period publishes no provider
   share, because the request log is not the source the record named.

2. **A quantile read from the open-ended band is published as a lower bound.**
   ADR-0034 decision 4's bound holds for a quantile read from a bounded band:
   the figure is that band's upper bound and the histogram's resolution
   bounds its error. When the quantile's rank falls in the open-ended band,
   the histogram has no upper bound, so the figure is the band's lower edge -
   the last finite boundary - and the page marks it as a lower bound. The
   resolution continues to describe the histogram's widest finite band, and
   the page says that it does not bound a figure read from the open band.

3. **The page states which kind of figure it publishes.** The estimated panel
   labels a lower-bound figure as one, and the note beside the figure names
   the band that has no upper bound.

## Consequences

### Positive

- Every published figure states the kind of bound it carries.
- The provider share's disclosure rule is uniform across the periods that
  publish it.
- The histogram's bucket set, the estimate's derivation, the flush, and the
  request-backed day's exact percentiles are untouched.

### Negative

- The same figure name can carry a bounded estimate or a lower bound, so the
  page has to say which one is on screen.
- A month whose traffic has more than one percent of its observations beyond
  the last finite boundary publishes a p99 marked as a lower bound, which
  reads differently from a bounded estimate.
- Two accepted decisions are qualified, and the qualification has to be read
  by the closure records that depend on it.

### Neutral or deferred

- The provider share's one-percent rule, the *Other providers* row, and the
  single-query `provider_id` exception are unchanged.
- The histogram's eleven code-owned buckets and the open-ended last bucket
  are unchanged; the distribution is not redrawn to make the bound hold.
- No new configuration leaf, stored state, route, or query parameter is
  added, and the public surface stays server-rendered and script-free.

## Compatibility and migration

No migration and no schema change. The provider share keeps its query and its
disclosure rule; only the set of periods that publish it is read as the
aggregate-backed periods of the current period vocabulary. The latency
histogram keeps its columns and its flush; the published figure gains a
direction rather than a new value, and the page's estimate, its resolution,
and its empty state are otherwise unchanged. Existing links to
`/site/stats?period=30d` publish the same figures, with a lower-bound
figure now marked as one.

## Security and reliability implications

No authentication or authorization change, and no new read: the provider share
still reads the aggregate rows the period already reads, and the quantile
still reads the histogram counters on those rows. The lower-bound label
publishes less than a bounded estimate would, not more. No secret, prompt,
request identity, or individual observation is involved, and the disclosure
boundary, the read budget, the cache, and the script-free public surface are
unchanged.

## Verification

- A provider-share test proves the share is published for every
  aggregate-backed period and for no request-backed period, with the
  one-percent rule and the *Other providers* row unchanged.
- A projection test proves a quantile whose rank falls in the open-ended
  band is marked as a lower bound and one read from a bounded band is not.
- A served-page test proves the lower-bound figure is labelled as one, that
  the note names the band with no upper bound, and that the resolution says
  it does not bound that figure.
- A documentation guard proves no published text claims an unbounded figure
  is bounded.
- The full serial workspace suite, the strict Clippy matrix with and without
  default features, and the tooling suite pass for the implementation.

## Supersession

This record supersedes none and rewrites neither related record. It qualifies
ADR-0032 decision 3 by reading its window list as the aggregate-backed
periods of ADR-0031's period vocabulary, leaving its measure, its derivation,
and its disclosure rule in force. It qualifies ADR-0034 decision 4 by
publishing a quantile read from the open-ended band as a lower bound marked
as one, leaving its bucket set, its derivation, and its empty-state rule in
force. Every other decision of those records remains in force.
