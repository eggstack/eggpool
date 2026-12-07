# ADR-0030: The public statistics page publishes three windows behind one control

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
  (**decisions 1, 4 and 8 are qualified by this record** - decisions 2, 3, 5, 6
  and 7 stay in force)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (the surface stays script-free)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (**decisions 2, 3 and 7 are qualified by this record** - decisions 1, 4, 5, 6
  and 8 stay in force)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`
  (**decision 6 is qualified by this record** - the deferral of the trailing
  thirty days ends here, and decisions 1 to 5 and 7 stay in force)

## Context

The public statistics page publishes a rollup-backed week and a request-backed
day under their own headings, and ADR-0029 added each model's own figures, a
ranked leaderboard, a methodology block, and a change against a fixed
preceding week. ADR-0029 decision 6 kept the page at two windows and deferred
the trailing thirty days to a later milestone under that record.

The deferral was a decision about the window, and the window is now the one
fact the page is missing. The aggregate store keeps a model's counters over a
month exactly as it keeps them over a week: the same buckets, the same
dimensions summed away, the same model bound. A thirty-day window is the
published week read over a longer fixed span.

Two things the earlier records settled make that window more than a longer
query. The first is the shape of the page. ADR-0028 decided that a reader
explores the figures with native controls and a stylesheet, and that the
reference guide's own client-side application is not a model the surface can
take. The reference guide publishes one dataset at a time and switches it
with a daily-or-weekly control; EggPool publishes two windows side by side, and
a third window beside them would make the page three times as long and would
leave the reader reading all of it.

The guide's captured screenshots live at
`/Users/davidbowman/projects/references/eggui` for later agents' visual
inspection. The guide is a guide for facts and layout, never for an
interaction model: its own window control is a client-side program.

The second is the meaning of a control. ADR-0028 decision 2 says the metric
control changes which published projection of the same window is on screen,
and it does not choose a period, a window, a granularity, a series bound, or a
model set. ADR-0028 decision 3 keeps the two fixed windows in force, and
ADR-0024 decision 1 publishes two labelled windows with no figure presented
without the window it belongs to. A control that chooses between three fixed
windows is a different thing from a control that chooses a period, and the
difference is the difference between three published windows and a
caller-controlled window.

## Decision drivers

- The trailing thirty days is the last of the recommended facts the store
  already holds, and the reference guide publishes a window of that length.
- A control that chooses among fixed windows is not the caller-controlled
  period ADR-0024 refused: the windows stay fixed, parameter-free, and
  labelled, and no request can move them.
- The surface stays script-free, so the control is native markup and a
  stylesheet rule, exactly as the metric control is.
- The read budget, the sixty-second single-flight cache, and the
  per-peer accounting are unchanged, and the additional reads are bounded
  and indexed.
- The disclosure boundary is unchanged: no provider, account, member, cost,
  byte count, error text, or geography reaches the page.

## Considered options

### Option A - Three fixed windows behind one native control

Publish the trailing thirty days as a third fixed window and let a native
radio group choose which of the three windows is on screen.

Benefits: the window the reference guide publishes and the store already
holds becomes reachable; the page stays one page rather than three; the
control is the same mechanism the metric control already uses, so the
surface still runs nothing; and the reader reaches the other two windows
with one control rather than with a scroll.

Costs: the page shows one window's figures at a time, so a reader who wants
the month and the week together reads them one after the other; and the
response carries all three windows, so the response is larger than the one
the page serves today.

### Option B - Publish all three windows at once

Keep the page flat and add the thirty-day window beside the other two.

Benefits: every figure is on screen at once and no figure is ever hidden;
the page needs no control, and no control contract has to be decided.

Costs: the page grows to three times its present length with three
leaderboards' worth of tables, three charts, and three aligned tables; the
reference guide's own answer to the same question is a control rather than a
long page; and the page's readability, which the phone-width milestones
measured and fixed, is put at risk by the weight of it.

### Option C - Let the visitor choose the period

Publish a period the visitor picks, with a date range or a length.

Rejected: this is ADR-0024's Option D. It puts caller-controlled state on an
unauthenticated page, it changes the meaning of the page's own headings, and
the figures it selects are not figures the instance has verified are
comparable.

## Decision

Option A is selected.

1. **A third fixed window.** The public statistics page publishes the
   trailing thirty days beside the trailing seven days and the trailing
   twenty-four hours. The month is read from the aggregate store over a
   fixed, parameter-free span, grouped by model alone, and bounded by the
   same busiest-model set the other windows' rows carry. The window is the
   one ADR-0029 decision 6 deferred; that deferral ends with this record.

2. **Three labelled windows, never blended.** The day is the request-backed
   trailing twenty-four hours and keeps its percentiles; the week and the
   month are the rollup-backed trailing seven and thirty days. No figure is
   presented without the window it belongs to, the page never sums across the
   three, and each window keeps its own source statement.

3. **One control over the windows.** The page carries one native radio group
   over the three windows. It changes **which published window is on
   screen**. It does not choose a period, a date range, a granularity, a
   series bound, or a model set; it carries no query parameter, no
   fragment, no server-side view state, no stored setting, and no
   configuration leaf. Exactly the checked window's panel is on screen, and a
   browser that ignores the stylesheet shows all three panels, which is the
   degradation ADR-0028 already accepts for the metric control.

4. **The metric control keeps its own scope.** The four-metric control stays
   inside the week panel, where ADR-0028 put it, and the day keeps its own
   hourly chart and its percentiles. The month panel publishes its totals,
   its own requests chart with the aligned table beside it, and its
   per-model rows; it gains no second metric control and no change against
   a preceding period.

5. **Granularity is unchanged.** The rollup-backed windows' series stays one
   day per bucket and the day's own series stays one hour, so a month
   carries at most thirty-one daily buckets and the cross-highlight's bound
   for that window is derived from the window's own constant.

6. **No new state and no new parameter.** There is no stored statistics
   setting, no configuration leaf, no migration, no new route, and no query
   parameter that changes a window. The sixty-second single-flight cache,
   the per-peer read budget, and the failed-read degradation are unchanged.

7. **The disclosure boundary is unchanged.** Every new query groups by
   model alone and selects no provider, account, member, cost, byte count,
   error text, or geography. The cache read share keeps its definition and
   is never called a hit rate.

## Consequences

### Positive

- The page publishes the last of the recommended facts the store already
  holds, over a month of traffic.
- A reader moves between a day, a week, and a month with one control, and
  the control is native markup the browser already operates.
- The page stays one page, and the reference guide's own answer to the same
  question is honoured without a program.

### Negative

- One window's figures are on screen at a time, so the reader compares
  windows by switching rather than by reading them side by side.
- A refresh reads the aggregate store three times more than it did, so the
  projection costs more per cache miss.
- The response carries all three windows, so the response is larger than the
  one the page serves today.

### Neutral or deferred

- The trailing thirty-day window is no longer deferred.
- Unique users, weekly retention, market share by provider or by model
  author, cost per session, a geographic breakdown, benchmark scores, and
  per-model or comparison pages stay deferred, each with the condition it
  needs recorded in the public-deployment roadmap.
- A percentile over the month stays out: the aggregate store keeps a sum and
  a count rather than a distribution.

## Compatibility and migration

No migration, no configuration leaf, no stored state, no route, and no query
parameter. An instance upgrading sees a third labelled window beside the two
it already publishes, with its own figures and its own source statement, and
a control that chooses between the three. The two published windows keep
their figures, their labels, and their sources; an instance whose rollups
are empty renders an empty week and an empty month and keeps the day.

The published Rust types gain the month's value; the crate is not published
as a library API and the only consumer is this repository.

## Security and reliability implications

- The month is read from the same aggregate store as the week, over a
  bounded, indexed span, grouped by model alone. It selects no provider,
  account, cost, or request identity.
- The control carries no parameter, so no request can move the window a
  visitor sees, and there is nothing to validate, nothing to reject, and
  nothing an attacker could vary to widen a read.
- A failed read of the month leaves the day and the week untouched, so a
  broken month degrades one window rather than the page.
- The surface stays script-free with the same content security policy, and
  the control adds no browser-side request: every figure in every window is
  already in the response the server sent.

## Verification

- A Rust integration target proves the served page carries the window
  control with its three options, that the week is the window on screen by
  default, that the month's own figures are published with their window's
  label, and that no operator-identifying fact reaches the page.
- A tooling guard proves the control is a native radio group whose options
  carry ids the stylesheet binds, that exactly the checked panel is on
  screen, that the cross-highlight's bound for the month is derived from
  the month window constant rather than written down, and that every class
  the statistics markup uses is styled.
- The full serial workspace suite, the strict Clippy matrix with and without
  default features, and the tooling suite pass.

## Supersession

This record supersedes none. It qualifies ADR-0029 decision 6 by taking the
window that record deferred, qualifies ADR-0024 decisions 1, 4 and 8 by
admitting a third labelled window, keeping one-day granularity, and keeping
the absence of state and parameters, and qualifies ADR-0028 decisions 2, 3
and 7 by admitting a control that chooses a published window and by stating
that the window control shows one window at a time. ADR-0017's disclosure
boundary, ADR-0019's content security policy, ADR-0026's script-free
surface, and every other decision of those records remain in force.
