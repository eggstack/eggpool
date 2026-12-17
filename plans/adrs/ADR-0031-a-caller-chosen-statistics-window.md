# ADR-0031: A caller-chosen statistics window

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

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (**decision 6 is qualified by this record** - decisions 1-5 and 7-10 stay in
  force)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (**decisions 1, 4 and 8 are qualified by this record** - decisions 2, 3, 5,
  6 and 7 stay in force)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`
  (**decision 3 is qualified by this record** - decisions 1, 2 and 4-8 stay in
  force)
- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md`
  (**decisions 2 and 3 are qualified by this record** - decisions 1 and 4-7
  stay in force)

## Context

The public statistics page currently publishes a request-backed trailing
24-hour window and rollup-backed trailing seven-day and thirty-day windows.
Each has its own figures and source, and the page's native window radio group
defaults to the week.

The request-backed day is the only current projection that carries per-request
first-byte latency and computes the exact p50 and p99 time-to-first-token. The
aggregate store carries additive counters in five-minute buckets and has no
distribution from which to compute those percentiles.

The public query constants in `rust/src/db/repositories.rs` bind the 24-hour,
seven-day, and thirty-day cutoffs as inline SQLite clock literals. The day
reads `requests`; the week and month read `usage_rollups`.

`rust/src/public_stats.rs` owns a process-local single-flight cache with a
sixty-second lifetime and one unkeyed entry. Its read budget admits sixty
reads per peer IP address in a sixty-second window.

`rust/src/server/public_site.rs` renders the three-window radio group and the
four-metric radio group as native controls. Public HTML is server-rendered and
receives its own content security policy through
`rust/src/server/dashboard/response.rs`; the policy defaults to no sources and
names no script source.

M035 proposes that a visitor choose a period. Its plan names a new ADR as a
hard dependency because the choice changes query selection, caching, and the
interpretation of a public read. The maintainer directed implementation of the
registered milestones M035-M043, so this record is accepted before
implementation begins.

## Decision drivers

- A visitor may choose among useful periods without naming an arbitrary date
  range or causing a scan no store can answer from an index.
- Every accepted token must have one fixed interpretation and one store chosen
  by span, not by the caller.
- Existing 24-hour, seven-day, and thirty-day figures must remain exactly as
  published today.
- Cache identity and per-peer admission must keep each public read bounded
  without changing the existing budget or freshness lifetime.
- The period control must work with browser-native controls and no script on
  the unauthenticated public surface.
- The disclosure boundary, model bound, and exactness of the published
  percentiles must remain explicit.

## Considered options

### Option A - A closed vocabulary of trailing periods

Allow only the eight code-owned tokens `1h`, `6h`, `12h`, `24h`, `2d`, `7d`,
`14d`, and `30d`. Parse the token before any query and select the store and
granularity from its span.

Benefits: every choice has a known bound, store, and granularity; the existing
three periods remain available without changing their figures; and the set
cannot name an arbitrary scan.

Costs: a visitor cannot name an intermediate length, a calendar month, or a
period anchored to an arbitrary date. A later vocabulary change requires a
code change and tests.

Selected. The bounded choices are more useful than the current fixed set and
remain answerable by the existing stores.

### Option B - A free-form period or date range

Accept an arbitrary length, start date, or pair of dates from the query
string.

Rejected. This puts caller-controlled state on an unauthenticated page and can
name a span no index can serve. It can also make a raw request-log scan grow
with the caller's choice, which the page must never do.

### Option C - Allow period selection only for an authenticated operator

Keep public periods fixed and expose arbitrary period selection only behind
operator authentication.

Rejected. The figures the public page publishes are public, and an
operator-only period would publish the same figures behind a weaker guarantee
rather than solve the bounded-read problem.

## Decision

Option A is selected.

1. **A closed, code-owned period vocabulary.** The page accepts only the fixed
   set `1h`, `6h`, `12h`, `24h`, `2d`, `7d`, `14d`, and `30d`, held in code.
   No token outside the set is ever accepted, so a request cannot widen a scan
   or name a span the stores cannot answer. The three periods published today,
   `24h`, `7d`, and `30d`, stay in the set and keep their current figures
   exactly.

2. **A total parser in front of every query.** The grammar is a decimal count
   of one to three digits followed by lowercase `h` or `d`. A missing `period`
   parameter selects the unchanged default; a present but empty, malformed,
   unknown, or out-of-range token is refused with a typed `PublicPeriodError`
   (`Empty`, `Malformed`, `Unknown`, or `OutOfRange`) and is never coerced to
   a default. A refused period publishes no figure.

A grammar-valid token with a zero count or a span greater than thirty days is
out of range. A grammar-valid, in-range token absent from the fixed vocabulary
is unknown. A value that does not match the grammar is malformed. An empty
supplied value is empty.

3. **One store per period, chosen by the span.** A period of at most
   twenty-four hours is answered from `requests`, the store the trailing day
   already reads and the only store that carries per-request first-byte
   latency. A period longer than twenty-four hours is answered from
   `usage_rollups`, which carries the same counters in five-minute buckets and
   can therefore answer every admitted span as a whole number of buckets. The
   store is chosen by the span alone and is never caller-chosen.

4. **The granularity follows the span.** A period of at most twenty-four hours
   publishes an hourly series; a longer period publishes a daily series. The
   model bound remains the busiest twenty-five models of the period. The
   disclosure boundary is unchanged: no provider, account, member, cost, byte
   count, error text, or geography reaches the page because of a period.

5. **The cache is keyed by the period.** The process-local cache keeps one
   entry per period token, so a refresh for one period never answers another.
   The sixty-second lifetime, single-flight refresh, and failed-read
   degradation are unchanged. Each period is fetched independently.

6. **The read budget is unchanged.** The limit remains sixty admissions per
   peer IP address per sixty seconds, and the window is unchanged. One request
   for one period still causes a bounded, fixed number of indexed reads.

7. **The control is native and carries the period.** The page replaces the
   three-window radio group with a native select inside a plain GET form that
   submits `?period=<token>`. There is no script, fragment, stored setting, or
   configuration leaf. When a period is supplied, the page names it and states
   that the visitor chose it. With no `period` parameter, the page shows the
   same default window it shows today, `7d`.

The control is a form rather than a link because both place the period in the
query string, while the form works with the browser's own select and submit
controls and requires no script.

8. **The percentiles stay where they are exact.** Only the twenty-four-hour
   period publishes the exact p50 and p99 computed from the request log. A
   rollup-backed period publishes no percentile until an aggregate
   distribution exists. This record creates no distribution.

## Consequences

### Positive

- A visitor can select a bounded trailing period while every token maps to a
  known store, query span, and series granularity.
- The current 24-hour, seven-day, and thirty-day figures remain available with
  the same values and disclosure boundary.
- The period is visible in the request URL and on the page, so a selected
  period can be bookmarked without stored state.
- The GET form stays operable with native browser controls and the public
  surface's script-free content security policy.

### Negative

- The page shows one selected period at a time; comparing periods requires
  choosing each period in a separate request.
- Each supported period can have its own cache entry and refresh. The cache
  has a fixed upper bound of eight entries, and the unchanged per-peer budget
  still limits requests.
- The shorter request-backed periods do not gain new percentile figures. The
  exact p50 and p99 remain exclusive to `24h`.
- A visitor cannot ask for a calendar month, a quarter before a release, or
  another arbitrary start date. The vocabulary names trailing periods, not
  calendar ranges.

### Neutral or deferred

- The rollup writer and its five-minute buckets do not change. No aggregate
  distribution is introduced for percentiles.
- No stored period preference, configuration leaf, migration, or new
  statistics route is added.
- The existing failed-read degradation remains in force; a refused period is
  handled before the read and publishes no figure.

## Compatibility and migration

A request without `period` continues to show the current default, `7d`.
Existing links to `/site/stats` therefore keep their current default view.

The three existing periods remain selectable and keep their existing figures
exactly. The parameter adds choices without changing the meaning of the fixed
24-hour, seven-day, or thirty-day spans.

The route remains `/site/stats`. Periods are not stored, and no database
migration or configuration change is required.

## Security and reliability implications

- The page remains unauthenticated, so period selection is constrained by a
  code-owned allowlist and a total parser before any query starts.
- SQL receives a parsed period as a bound value. The token is not interpolated
  into SQL, and an invalid token never falls through to a broad default query.
- Spans up to and including twenty-four hours use the request log; longer
  spans use five-minute rollup buckets. No period falls back to an arbitrary
  request-log scan.
- The busiest-twenty-five-model bound and the existing model-only disclosure
  projection remain in force for every period.
- The cache separates tokens and single-flights refreshes per period. The
  unchanged sixty-admission, sixty-second per-IP budget bounds repeated public
  requests.
- The public renderer continues to use native controls and no client script.
  Its separate CSP keeps `default-src 'none'`, allows only the inline
  stylesheet and same-origin images, and has no script source.
- Read failures and restarts retain the existing behavior. A refused period is
  not a failed read and produces no partial publication.

## Verification

- Unit tests accept each of the eight vocabulary tokens and pin empty,
  malformed, unknown, and out-of-range refusals. They prove invalid values do
  not select a default.
- Query tests prove that each span selects its required store and binds a
  bounded window, that the existing `24h`, `7d`, and `30d` figures remain
  unchanged, and that no refused period reaches a query.
- Projection tests prove hourly series at or below twenty-four hours, daily
  series above twenty-four hours, the busiest-twenty-five-model bound, the
  unchanged disclosure boundary, and percentiles only for `24h`.
- Cache tests prove different tokens do not share an entry, same-token
  refreshes are single-flight, and the sixty-second lifetime and failed-read
  degradation remain unchanged.
- Read-budget tests prove sixty admissions per peer IP address per sixty
  seconds and denial at capacity without changing the window.
- A served-page test proves the GET form and native select carry the chosen
  token, the no-parameter default is `7d`, the page labels the selected
  period, and a refused period publishes no figure.
- A guard proves the period control and statistics page remain script-free and
  retain the public CSP. The query-parameter guard is revised to allow only
  the validated `period` parameter.

## Supersession

This record supersedes none. It qualifies ADR-0024 decisions 1, 4 and 8 by
allowing only a closed set of caller-chosen trailing periods while preserving
the labelled projections, span-selected stores, and percentile boundary. It
qualifies ADR-0030 decisions 2 and 3 by replacing the fixed-window control
with a native GET period form while retaining the no-script interaction. It
qualifies ADR-0028 decision 3 by admitting the period parameter while keeping
the metric interaction and disclosure rules in force. It qualifies ADR-0017
decision 6 by allowing only bounded periods and refusing arbitrary scans.
Every other decision in those records remains in force, and none of those
records is rewritten.
