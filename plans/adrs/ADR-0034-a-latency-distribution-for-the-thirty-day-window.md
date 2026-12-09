# ADR-0034: A latency distribution for the thirty-day window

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
  (**decision 2 is qualified by this record** - decisions 1 and 3-8 stay in
  force)
- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md`
  (**decision 1 is qualified by this record** - decisions 2-7 stay in force)

## Context

The public statistics page publishes a request-backed trailing day and
rollup-backed week and month. The day carries exact p50 and p99 time-to-first-
token figures, while the month currently publishes aggregate counts and
per-model figures without a percentile.

The month was admitted from the aggregate store by ADR-0030 decision 1. The
store cannot place a percentile from its existing sums and counts, so the
thirty-day figure needs a distribution that can be combined as the rows are
combined.

Migration `rust/assets/db/migrations/0032_usage_rollups.sql` creates the
`usage_rollups` table. Its key is `(bucket_start, bucket_size_s, provider_id,
model_id, account_id, protocol, streamed, status)`. It carries additive
counters, including `first_byte_ms_sum` and `first_byte_ms_count`, but no
latency distribution.

The existing flush in `rust/src/operations/metrics.rs` writes those counters
with an `ON CONFLICT` upsert that adds them to the matching row. A flush
batch uses one transaction, and the standard metric event bucket is 300
seconds. The histogram can therefore be maintained alongside existing
counters without changing the row key or separating its write from the rest
of the bucket.

The request-backed day percentile is computed in
`rust/src/db/repositories.rs` by ranking non-null `first_byte_ms` values
with `ROW_NUMBER() OVER (ORDER BY first_byte_ms)` over the trailing
24 hours of `requests`. The month totals already read `usage_rollups` over
a literal trailing 30-day span with no request parameter.

The public statistics methodology is code-owned in
`rust/src/server/public_site.rs::render_stats_methodology`. It defines the
published figures in one sentence at most per figure. The page is server-
rendered and script-free, and its HTML uses the public CSP in
`rust/src/server/dashboard/response.rs`, separate from the console policy.

Milestone M043 is blocked on this distribution decision. Its plan requires a
measure, quantiles, bucket representation, merge rule, estimate semantics,
and a presentation that does not blend the exact day with the estimated
month. The maintainers directed implementation of the registered milestones
M035-M043, so this record is accepted as the hard dependency M043 requires.

## Decision drivers

- The measure must match the time-to-first-token measure the day already
  publishes, rather than introduce a second meaning for latency.
- The month and day must publish the same pair of quantiles for comparison.
- The aggregate representation must merge by addition while preserving the
  existing key and flush transaction.
- The month must remain a bounded aggregate read, not a thirty-day request
  log scan.
- The page must state that a histogram percentile is an estimate and make
  its resolution visible.
- The windows must keep distinct headings and source statements, and the
  public disclosure boundary and script-free surface must remain unchanged.

## Considered options

### Option A - A fixed histogram in the aggregate store

Add a fixed, code-owned first-token latency histogram to each aggregate row.
Read the month quantiles from those counters and publish each selected
bucket's upper bound as an estimate with a stated resolution. This preserves
the aggregate-store read and allows each counter to merge additively with its
matching bucket.

The costs are an additive migration, extra counters and a wider flush write.
Existing aggregate rows cannot reconstruct a distribution they never stored.

### Option B - An exact thirty-day request-log percentile

Scan and rank the request log across the trailing thirty days to calculate
exact p50 and p99 values. This would preserve exact order statistics and
would not add histogram columns.

Reject this option. The request log is not indexed for that span, and the
scan has the same cost ADR-0024 decision drivers refused for a week, over a
longer interval and on an unauthenticated page.

### Option C - Store every first-token observation

Keep individual first-token observations so any later quantile can be
calculated exactly. This avoids bucket approximation and permits new
quantiles without another distribution format.

Reject this option. The number of observations per aggregate window is
unbounded, and the aggregate store's contract is to keep counters rather
than request-level observations.

## Decision

Option A is selected.

1. **The measure is time to first token.** The percentile is over
   `first_byte_ms`, the same measure the request-backed day window already
   publishes as p50 and p99.

2. **Two quantiles are published.** The thirty-day window publishes p50 and
   p99, the same pair the day window publishes, so the windows are comparable
   on the same measure.

3. **The aggregate store carries a fixed, code-owned histogram.** The bucket
   set is 0, 25, 50, 100, 250, 500, 1000, 2000, 5000 and 10000 milliseconds,
   giving eleven buckets, with the last bucket open-ended. The low-end
   boundaries are closer together so a fast response is not lost in a wide
   bucket. The boundaries are fixed in code rather than configuration, so
   matching counters merge exactly within a bucket. The histogram counters
   are stored as a set of counter columns on each aggregate row. The existing
   key, counters and flush path stay unchanged, and the flush writes the
   histogram counters in the same transaction as the rest of the bucket.

4. **The published month figure is an estimate with a stated resolution.**
   The month percentile is read by walking cumulative histogram counters to
   the bucket that holds the quantile. The published figure is that bucket's
   upper bound, so the true value is at or below the figure and within one
   bucket width. The page says the figure is an estimate and states the
   histogram's widest bucket as its resolution. The request-backed day's
   exact p50 and p99 do not change.

5. **The two windows are never blended.** The exact day percentile and the
   estimated month percentile appear under their own window headings, each
   with its own source statement. The page states which percentile is exact
   and which is estimated.

6. **The month percentile is read from the aggregate store.** It is a read
   over the histogram counters of rows the month projection already reads.
   It is never a scan of the request log over thirty days, which ADR-0024's
   decision drivers refused for the week.

7. **An empty histogram publishes no percentile.** A window whose histogram
   contains no observations publishes neither p50 nor p99. The page names the
   absence of histogram observations as the reason, rather than publishing
   zero as if it were an observed latency.

## Consequences

### Positive

- The month gains the same time-to-first-token p50 and p99 measures as the
  day, without changing the day figures.
- A reader can compare the month with the day while seeing which value is
  exact and which is estimated.
- The month percentile is derived from the aggregate rows already read for
  the month, rather than from a new raw-request scan.
- Additive counters let the existing aggregate key and transaction boundary
  carry the distribution.

### Negative

- The estimate is bounded by the selected bucket, not an exact order
  statistic, and the page must keep its estimate and resolution statement
  beside the figure.
- The migration and flush writer gain histogram columns and counter updates.
- Rows created before the migration do not contain historical observations
  that can be recovered as a distribution.
- Fixed buckets trade arbitrary quantile precision for bounded storage and a
  resolution the page can state.

### Neutral or deferred

- The request-backed day's exact percentiles and its 24-hour query remain
  unchanged.
- The week does not gain a percentile in this decision; M043 adds the
  percentile to the thirty-day window only.
- The existing model bound, one-day rollup series granularity, read budget,
  cache and cache lifetime remain unchanged.
- No caller-selected period, configuration leaf, stored setting or new
  public state is introduced.

## Compatibility and migration

One additive migration adds the fixed histogram counter columns to
`usage_rollups`. Existing rows begin with empty histogram counters, and no
existing migration is edited.

The existing key remains `(bucket_start, bucket_size_s, provider_id,
model_id, account_id, protocol, streamed, status)`. Existing sums, counts,
minimums, maximums and other counters keep their current meaning.

The flush adds the histogram counters to the existing conflict upsert and
writes them in the same transaction as the other counters. It does not change
the flush schedule, bucket size or existing counter update rules.

An instance whose window has no histogram observations publishes no month
percentile and states why. The day window and its exact percentile query are
unchanged during upgrade.

No configuration leaf, route, query parameter or stored statistics setting
is added. The public Rust types are internal to this repository and are not
a published library API.

## Security and reliability implications

- The histogram adds no identifying dimension to the existing aggregate
  key, and its counters are read from the same rollup rows as the month.
- The month quantile query stays on the aggregate store and within the same
  fixed, parameter-free thirty-day span as the month projection.
- The histogram does not retain prompts, request identities, credentials or
  individual observations.
- The flush transaction keeps the existing counters and histogram counters
  for a batch atomic with one another.
- A failed month read can omit the month figure without changing the exact
  request-backed day; an empty histogram is reported as absent, not zero.
- The public page remains server-rendered and script-free under its separate
  content security policy, with no browser request to calculate a percentile.

## Verification

- A migration test proves the new columns are additive, existing counters
  retain their values, and existing rows start with empty histogram counts.
- Unit tests prove observations enter the fixed buckets, cumulative counters
  locate p50 and p99, the reported upper bound and resolution follow the
  selected bucket, and an empty histogram yields no percentile.
- A flush test proves histogram counters use the existing aggregate key,
  merge additively on conflict, and are written in the same transaction as
  other counters in one flush batch.
- A repository test proves the month percentile reads the histogram rows
  within the fixed thirty-day aggregate span and does not scan `requests`.
- A served-page test proves the day remains exact, the month is labelled as
  estimated with its resolution, each figure has its own window and source,
  and the empty histogram names its reason.
- A tooling guard proves the methodology defines the new figure in one
  sentence, no request parameter changes either window, the public page
  remains script-free, and the disclosure boundary is unchanged.
- The full serial workspace suite, strict Clippy matrix with and without
  default features, and the tooling suite pass for the implementation.

## Supersession

This record supersedes none and rewrites neither related record. It qualifies
ADR-0024 decision 2 by adding a distribution to the aggregate store while
leaving the existing rollup projection and its other decisions in force. It
qualifies ADR-0030 decision 1 by allowing the thirty-day aggregate window to
publish its percentile from that distribution. ADR-0030 decision 2 remains in
force: the day, week and month keep their own labels and sources and are never
blended.
