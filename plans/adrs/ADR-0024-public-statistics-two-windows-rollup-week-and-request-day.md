# ADR-0024: A rollup-backed week beside a request-backed day on the public statistics page

Status: accepted

Date: 2026-12-04

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#5-performance-posture`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (the disclosure boundary and the fixed window stay in force)
- `plans/adrs/ADR-0019-the-public-information-experience.md`
  (the statistics page, its code-owned documentation, and its content security
  policy)
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`
  (presentation only; unchanged)

## Context

The public statistics page reports a single fixed trailing 24-hour window read
from the `requests` table: totals, at most 25 per-model rows, and an hourly
series. That window was chosen when the page only had to prove the instance is
alive and disclose traffic honestly. On a small instance a day of traffic is a
handful of rows, and the page reads as empty; the reference surface the operator
named publishes weeks of traffic, a per-model share, and a cache-hit figure.

The store built for multi-day analytics already exists. `usage_rollups`
(migration 0032) is a pre-aggregated counter table keyed by bucket start, bucket
size, provider, model, account, protocol, streamed, and status, written on a
flush interval and retained for `metrics.rollup_retain_days` (default 90). The
console's timeseries and summary charts read it. The public page does not.

The two stores do not carry the same facts:

- `usage_rollups` carries additive counters — request and error counts, input,
  output, cache-read, cache-write, and reasoning tokens, cost, bytes, latency
  sum/min/max, and a first-byte sum with a count. It carries **no distribution**,
  so a median or a 99th percentile cannot be computed from it.
- `requests` carries per-request rows, so it can compute the p50 and p99
  time-to-first-token the page publishes today. Scanning it over seven days
  sorts seven times the rows the current window sorts, on every cache refresh.

A page that widens to a week must therefore choose which store answers which
question, or accept losing either the depth or the percentiles.

## Decision drivers

- The page must not lose a published fact to gain depth. p50/p99 TTFT is the
  quality signal a gateway's visitor actually uses.
- The page must not become a multi-day raw scan of `requests`; the aggregate
  store exists for exactly that cost profile.
- The page must stay honest about what it measures. Two windows must be labelled
  as two windows, never blended into one.
- The unauthenticated surface keeps its fixed window, its 60-second cache, and
  its per-peer read budget, and gains no caller-controlled parameter.
- No provider, account, cost, request id, or geography is published.

## Considered options

**Option A — widen the existing request-backed projection to seven days.**
Keeps every fact and needs no new source. Rejected: it turns the public page
into a seven-day scan of the raw table and re-derives, every minute, what the
rollup store already maintains. The console does not do that for its own
timeseries.

**Option B — read seven days from `usage_rollups` and drop the percentiles.**
Cheapest and simplest. Rejected: it removes a published quality fact to add
volume facts, which is a regression a visitor cannot see the reason for, and the
removal would have to be explained on a page whose job is to be trustworthy.

**Option C — publish two labelled windows: a rollup-backed week and a
request-backed day.** Chosen. Volume, tokens, cache share, per-model share, and
the daily series come from the aggregate store; the quality strip — success and
error counts, average latency, p50 and p99 TTFT — stays on the 24-hour
request-backed queries that already exist, at the cost they already have.

**Option D — let the visitor choose a period or a granularity.** Rejected: it
puts caller-controlled state on an unauthenticated page, breaks the fixed-window
invariant ADR-0017 established, and buys nothing the two fixed windows do not
already say. The page runs no script, so a toggle would also be a link that
changes the meaning of the page's own headings.

## Decision

1. The public statistics page publishes **two labelled windows**. The week is
   headed *Last 7 days* and the quality strip *Last 24 hours*. No figure is
   presented without the window it belongs to, and the page never sums across
   the two.
2. The **week is read from `usage_rollups`**, aggregated over every dimension
   the table keys on except the model: provider, account, protocol, and status
   are summed away. The projection selects bucket date, model, request count,
   error count, input, output, cache-read, and cache-write tokens, and the
   latency and first-byte sums. It never selects `provider_id`,
   `account_id`, or `cost_microdollars`.
3. The **day keeps the existing request-backed queries**: success and error
   counts, average latency, and p50/p99 TTFT. Its window and its SQL are
   unchanged; it moves under its own heading.
4. **Series granularity is one day**, because the week has seven of them, and
   the series is stacked by the same bounded top-model set the leaderboard
   publishes — at most 25 models. A daily bucket is derived from
   `bucket_start`; the rollup writer's bucket size is not assumed.
5. **Cache share is published as a defined ratio**, cache-read tokens divided by
   input tokens plus cache-read tokens over the week, beside the absolute
   cache-read and cache-write counts. It is not called a hit rate, because
   providers disagree about whether an input count already includes a cache
   read. No price is derived from it.
6. **Per-model share** is one model's request count divided by the week's total,
   and it accompanies the count in the same row rather than replacing it.
7. **Freshness is stated twice.** The page says when the projection was
   generated, and it says the week is built from aggregates that are flushed
   periodically, so a visitor never reads the week as real time. The flush
   interval is operator configuration and is not published as a number.
8. **No new state and no new parameter.** There is no stored stats setting, no
   configuration leaf, no migration, and no query parameter that changes either
   window. The 60-second single-flight cache and the per-peer read budget are
   unchanged, and the new read is one indexed rollup aggregate per refresh.

## Consequences

- The page answers two questions instead of one, and says which is which. A
  reader who wants volume reads the week; a reader who wants quality reads the
  day.
- Rollup lag becomes visible on a public page for the first time. The freshness
  line and the *periodically flushed* statement exist because of it.
- Percentiles remain a 24-hour fact. If a later milestone wants seven-day
  percentiles, it must either add distribution counters to the rollup writer or
  accept a bounded request scan; this record does not pretend otherwise.
- The public page now depends on the rollup flush task having run. An instance
  whose rollups are empty renders the week as empty and keeps the day, which is
  a truthful degradation rather than a broken page.

## Compatibility and migration

No migration, no configuration leaf, no stored state, and no new route. An
instance upgrading sees a new *Last 7 days* block and its existing 24-hour
figures under a new heading. The rollup table already exists and is already
populated by the flush task; an instance that set `metrics.write_mode` to a mode
without rollups renders an empty week and an unchanged day.

## Security and reliability implications

- The rollup projection is written against an allowlist of columns: no provider,
  account, cost, body, request identity, or geography.
- Aggregating across provider and account is what makes the week safe: a sum
  over every provider reveals less than any per-provider row.
- Both reads are bounded: the week is one indexed aggregate over at most
  `metrics.rollup_retain_days` of rows, capped by the window and by the 25-model
  series bound; the day is the existing query.
- The page remains script-free with the existing content security policy; the
  new chart is server-rendered inline SVG like the one it replaces.
- A failed rollup read omits the week and keeps the day, logging a secret-free
  warning; a failed day read degrades exactly as it does today.

## Verification

- Unit tests: daily bucketing from a rollup bucket start, provider and account
  summation, the cache-share ratio including a zero denominator, and per-model
  share rounding.
- Integration test: the served page carries both headings, a 7-day figure, a
  24-hour percentile, and no provider or account identifier.
- Guard test: the rollup SQL names no forbidden column; no query parameter
  changes either window; the day's SQL is byte-identical to the recorded query.
- Documentation: `docs/api-reference.md`, `docs/deployment.md`,
  `architecture/deep-dive-dashboard.md`, `CHANGELOG.md`, and `AGENTS.md`.

## Supersession

This record extends ADR-0017's statistics decision and ADR-0019's page
description with a second window and a second source. It supersedes neither, and
it changes no disclosure boundary: the same forbidden facts stay forbidden, and
the fixed-window rule becomes two fixed windows instead of one.
