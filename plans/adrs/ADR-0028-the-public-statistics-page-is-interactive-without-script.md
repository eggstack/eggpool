# ADR-0028: The public statistics page is interactive without script

Status: accepted

Date: 2026-12-06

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
  (the disclosure boundary and the fixed window; unchanged by this record)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (the public information experience and the content security policy; unchanged
  by this record)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decisions 4 and 8 are refined by this record** - decisions 1, 2, 3, 5, 6
  and 7 stay in force)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (**decision 7 is refined by this record** - the surface stays script-free and
  gains interactivity from CSS and native HTML)

## Context

The public statistics page publishes two labelled windows: a rollup-backed
week and a request-backed day. It renders them as two metric grids, two
stacked column charts, and two per-model tables. Every figure is readable,
and none of them is explorable. A visitor who wants to know which model
carried Tuesday's traffic has to read a row of numbers and do the arithmetic
by eye, and a visitor who wants the token volumes rather than the request
counts has to take the request counts instead.

Operator direction on 2026-12-06 named `https://opencode.ai/data` as the
guide. That reference surface is a data page rather than a report: one
stacked chart of the leading models over time, a control that changes what
the chart measures, a dense table aligned with the chart's own axis, a
per-model share, and a leaderboard. Its interaction comes from a client-side
application.

The public surface cannot do that. It is unauthenticated and server-rendered,
its content security policy is `default-src 'none'; style-src 'unsafe-inline';
img-src 'self'`, and ADR-0026 decision 7 keeps it that way. A script cannot
run on it, a chart library cannot load on it, and a third-party asset cannot
be fetched by it. The interaction therefore has to be built from what a
browser does with markup and a stylesheet and no program at all.

That is not a degraded version of the reference. A radio group is a native
control, a tooltip is a CSS state, a table is markup, and a bar is a width.
Every one of them works on a phone, on a keyboard, and under a reader who
never moves a pointer.

The data the interaction needs is already published. The week series carries
each model's requests, errors, input tokens, and output tokens per day, and
the day series carries the same four per hour. The page already draws them;
it simply draws only one of the four.

## Decision drivers

- The page must become explorable without a program, because the surface may
  not carry one.
- The two fixed windows, their granularity, their bounds, and their labels
  stay exactly as ADR-0024 decided them. A control that changes what a
  figure means is a different thing from a control that changes what was
  measured.
- The disclosure boundary stays closed. Interaction must not become a second
  route to a fact the projection does not publish.
- The interaction must be reachable by keyboard, must work at a phone width,
  and must not depend on a pointer.
- Every published figure must remain available as text, because a chart that
  only a mouse can read is not a public surface.
- No new read, no new query, no new store, and no new route.

## Considered options

### Option A - A client-side chart library and a script

The reference surface's own mechanism: fetch the figures as JSON, draw the
chart in the browser, and drive the toggles from script.

This is the one option that would buy the reference's interaction exactly,
and it is the one option the surface cannot take. It breaks the content
security policy, and it replaces a server-rendered surface with a
client-rendered one whose empty state is a blank panel. It also adds a
third-party asset or a hand-written runtime to a surface whose whole point is
that it loads nothing.

### Option B - A view state in the URL

The usual way to make a server-rendered page explorable: the visitor chooses
a metric, and the choice becomes a query parameter.

This makes caller-controlled state on an unauthenticated page, which ADR-0024
decision 8 forbids for a window and this record forbids for a metric too.
It also changes the meaning of the page's own headings, which was the
concrete reason ADR-0024 recorded when it rejected a visitor-chosen period.

### Option C - Native controls and CSS states

The interaction is carried by markup the browser already understands: a
radio group for the metric, a `:hover` and `:focus-visible` state for the
chart tooltip, a table for the aligned figures, a width for the share bar,
and a `:has()` selector for the cross-highlight.

This is the option this record selects. It needs no program, so it cannot
break the content security policy, and it degrades honestly: a browser that
ignores the stylesheet shows every view of the figures rather than none of
them.

### Option D - Leave the page as it is

The figures are already published and the page is already honest. Rejected:
the direction asked for an explorable statistics page, and an explorer that
cannot be operated is not an explorer.

## Decision

### 1. The statistics page is interactive, and the interaction is script-free

The public statistics page gains a metric control, per-bucket chart
tooltips, a chart-aligned data table, per-model share bars, and a
cross-highlight between the chart and the table. Every one of them is
markup or a stylesheet rule. No page under `/site` executes script, loads a
script, or makes a browser-side request anywhere but this instance.

### 2. The metric control is a native radio group over four published metrics

The control offers **requests**, **errors**, **input tokens**, and **output
tokens**. All four are already published per model and per bucket by the two
existing projections, so selecting one of them publishes nothing new. The
control is a radio group with a real `name`, a real `id` per option, and a
label bound to it, so it is announced, operable by keyboard, and operable by
touch.

The control changes **which published projection of the same window is on
screen**. It does not choose a period, a window, a granularity, a series
bound, or a model set. It carries no parameter of any kind: no query, no
fragment, no server-side view state, no stored setting, and no configuration
leaf.

### 3. The two fixed windows and everything ADR-0024 decided stay in force

Both windows keep their labels, their lengths, their sources, their bounds,
and their separation. The week remains the rollup-backed trailing seven days
and the day remains the request-backed trailing twenty-four hours; the page
never sums across the two; the per-peer read budget, the sixty-second cache,
and the failed-read degradation are unchanged; and the freshness line still
says that the week is built from aggregates that are flushed periodically.

### 4. Every published figure is also available as text, aligned with the chart

The traffic panel carries a table whose rows are the chart's buckets and
whose columns are the chart's series, with the folded remainder and the
bucket total beside them. The table is the chart's accessible equivalent: a
visitor who cannot use the chart reads the same figures from the table, and a
visitor who cannot see colour reads the same figures from the table. The
chart remains a server-rendered inline SVG.

### 5. The tooltip is a visual convenience and the table is the truth

The chart's tooltip is revealed by a pointer or a keyboard focus and repeats
the bucket's own figures. It is a convenience, not the only copy: the
aligned table carries every value the tooltip can show, in text, for every
metric.

### 6. The disclosure boundary is unchanged

The interaction is a rendering of the existing projection. It selects no
column the projection does not already select, and it publishes no provider,
account, cost, byte, error text, request identity, or geography. The
interaction adds no row, no aggregate, and no dimension to the store.

### 7. The interaction meets the surface's own interaction rules

Every control has a visible focus ring, a forty-four pixel target, and a
text label. The metric control is one row that scrolls rather than wraps at a
phone width. The cross-highlight changes emphasis and never content, and no
rule hides a figure from a reader who did not ask for it. The motion stays
inside the reduced-motion guard.

### 8. Nothing else moves

No migration, no configuration leaf, no stored state, no new route, no new
query, no new read, and no change to the read budget, the cache, or the
projection. The change is bounded by the public stylesheet and the public
renderers.

## Consequences

### Positive

- A visitor can interrogate the published traffic instead of reading it.
- The four published metrics become visible on the chart rather than only on
  the tables.
- The figures a chart shows are also readable as text, so the page works for
  a reader with a keyboard, a reader without a pointer, and a reader without
  colour vision.
- The page keeps its strongest property: it loads nothing and runs nothing.

### Negative

- The page carries four rendered views of the week instead of one, so the
  statistics response is larger.
- The CSS-only control hides the unselected views from a reader who does not
  operate it, so the aligned table and the chart must agree about which
  metric is on screen at every width.
- The cross-highlight depends on a selector feature that is newer than the
  stylesheet's other techniques.

### Neutral or deferred

- A visitor-facing theme toggle, a web font, a script, and a third-party
  asset stay refused.
- A visitor-chosen period, a visitor-chosen granularity, a historical chart,
  and a cost or geography projection stay deferred.
- The request-backed day keeps its percentiles and its own hourly chart; it
  does not gain the metric control, because the day is the quality window and
  the week is the volume one.

## Compatibility and migration

No migration, no configuration change, no stored state, no route change, no
protocol change, and no query parameter. An instance upgrading sees the same
two windows, the same figures, and the same labels, with an explorable
presentation of them. A browser that ignores the stylesheet shows every view
of the figures, which is the honest degradation.

## Security and reliability implications

The content security policy is unchanged and still refuses every source by
default. The surface still runs no script, loads no font, and references no
third-party asset, and the interaction adds no browser-side request: every
figure in every view is already in the response the server sent.

No new input reaches the surface. The metric control carries no parameter, so
there is nothing to validate, nothing to reject, and nothing an attacker
could vary to widen a read. The read budget, the cache, and the projection
are untouched, so the cost of a page view is unchanged.

The interaction is built from a radio group and a stylesheet, so the failure
modes are presentation failures: a browser that does not support the
cross-highlight still reads the chart and the table, and a browser that does
not support the radio-to-panel selection shows every panel.

## Verification

- A tooling guard proves the statistics markup carries no script, no event
  handler, and no external resource, and that the interaction is carried by
  a radio group and by stylesheet rules rather than by a program.
- A tooling guard proves the metric control's four options are metrics the
  existing projection already publishes, and that no query parameter reaches
  the statistics handler.
- A tooling guard proves the chart, the aligned table, the tooltip, the share
  bar, and the cross-highlight carry their stylesheet rules, and that every
  class the statistics markup uses exists in the stylesheet.
- An integration test proves the served page carries the metric control, the
  four metric views, the aligned table with one row per bucket, the share
  bars, and the tooltip markup, and that it publishes no provider, account,
  cost, or request identity.
- The full matrix runs clean, and the live fixture is inspected at a desktop
  width and at a phone width under the default palette.

## Supersession

This record supersedes nothing. It refines **ADR-0024 decision 4** by
stating that the week's series granularity stays one day while the page
gains a metric control over the same published series, and it refines
**ADR-0024 decision 8** by stating that a control which changes which
published metric is on screen is not a caller-controlled window, a
caller-controlled granularity, or a caller-controlled bound. It refines
**ADR-0026 decision 7** by stating that the surface stays script-free and
still becomes interactive, because the interaction is markup and a
stylesheet.

ADR-0017's disclosure boundary, ADR-0019's content security policy, and
every other decision of those three records remain in force.
