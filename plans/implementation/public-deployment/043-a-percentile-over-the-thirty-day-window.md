# Public Deployment Milestone 043 — A percentile over the thirty-day window

Status: implemented

Repository baseline: `585a089f`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-43--a-percentile-over-the-thirty-day-window`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 fixes what the week projection selects, and decision 3 keeps the day on the request-backed queries because the aggregate store carries sums rather than a distribution — this milestone qualifies decision 2)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 6 deferred the thirty-day window, and its decision 7 keeps a percentile out)
- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md` (accepted; decision 1 publishes the month from the aggregate store and decision 2 keeps the windows labelled and never blended — this milestone qualifies decision 1)
- `plans/adrs/ADR-0034-a-latency-distribution-for-the-thirty-day-window.md` (accepted; it decides which measure the percentile is over, which quantiles are published, the distribution the aggregate store must carry (its buckets, their bounds, and how they are merged), whether the published percentile is an exact figure or an estimate and how the page says so, and whether the day window's exact percentiles and the month's estimated percentiles may share one presentation)
- `plans/adrs/ADR-0035-the-provider-share-window-and-the-open-ended-quantile.md` (accepted; it qualifies ADR-0034 decision 4 - a quantile read from the histogram's open-ended band is published as a lower bound marked as one, because the resolution that bounds a bounded band's figure does not bound the open band's)

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. This milestone's figure is the percentile the request-backed day already publishes, carried over the rollup-backed month; the reference guide is a guide for facts and layout, never for an interaction model.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish the time-to-first-token percentiles over the thirty-day window
beside the window's other figures, so a reader can compare a month's quality
with the day's exact percentiles.

The month is read from the aggregate store, and the aggregate store keeps a
sum and a count. A percentile is not a sum and a count; it is a position in
a distribution. That is the whole of this milestone: the store must carry
enough of the distribution to place a quantile.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the distribution
ADR named above. ADR-0024 decision 3 kept the day on the request-backed
queries for exactly this reason, and ADR-0030 decision 1 publishes the month
from the aggregate store, which cannot place a quantile. The ADR decides the
distribution the store will carry, and a migration follows from it.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/assets/db/migrations/0032_usage_rollups.sql` — the aggregate store keeps `latency_ms_sum`, `latency_ms_min`, `latency_ms_max`, `first_byte_ms_sum` and `first_byte_ms_count`. A sum, a count, a minimum and a maximum carry no distribution, so no quantile can be placed in them.
- `rust/src/db/repositories.rs` — the day window's totals and models SQL compute the p50 and p99 time to first token with `ROW_NUMBER() OVER (ORDER BY first_byte_ms)` over the trailing twenty-four hours of the request log; that is a scan of the raw table, which is what ADR-0024 decision 3 accepted for one day and refused for a week.
- `rust/src/public_stats.rs` — `PUBLIC_MONTH_WINDOW_SECONDS` (30 days) and `PUBLIC_WEEK_WINDOW_SECONDS` (7 days) are compile-time constants, and the month projection reads the aggregate store over a fixed, parameter-free span.
- `rust/src/server/public_site.rs` — the statistics renderer, which shows the day's percentiles in the quality strip and the month's totals, chart, and per-model rows.
- `rust/src/public_site.rs` and `rust/src/server/middleware.rs::is_public_site_path` — the script-free surface and the exact-literal public path list.

## 4. Invariants that must not regress

- The day window keeps its exact percentiles, computed from the request log
  over the same twenty-four hours; this milestone adds a figure and does
  not replace one.
- A published percentile states the window it belongs to and the measure it
  is over, and the month and the day are never blended.
- An estimated percentile is labelled as an estimate, with the resolution
  that bounds its error, and is never presented as an exact figure.
- No account, credential, cost, byte count, error text, request identity, or
  member reaches the page.
- The published model bound (25), the granularity (one day per bucket), the
  read budget, the cache, and the sixty-second cache lifetime are unchanged
  unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with
  its content security policy unchanged.
- The aggregate store's existing buckets keep their meaning: the histogram
  buckets are additive and the sum, count, minimum, and maximum columns keep
  their current values.
- No migration beyond the one the ADR's distribution needs, and no existing
  migration is edited.

## 5. Scope

### In scope

- The distribution the aggregate store carries, its buckets, and their
  bounds.
- The percentile figure for the thirty-day window, in the quantiles and the
  measure the ADR admits.
- The statement that the published figure is an estimate and the resolution
  that bounds it.
- The flush path that maintains the distribution.
- The figure's label, its one-sentence definition, and the copy that states
  its resolution.
- The documentation that states the measure, the quantiles, and the
  resolution.

### Explicitly out of scope

- The day window's exact percentiles, which are unchanged.
- The week window's percentiles, unless the ADR admits them; the week is
  rollup-backed too, so the same distribution serves it.
- The remaining deferred facts: unique users and weekly retention, market
  share by provider or by model author, cost per session, geography,
  benchmark scores, per-model pages, and the caller-chosen period.
- The published models, their windows, and their other figures.

## 6. Required production changes

**The distribution.** The aggregate store gains the histogram the ADR
specifies: a bounded set of latency buckets, each with a counter, per
bucket of the existing key. The buckets are fixed and code-owned, so the
merge is exact within a bucket and the error at a quantile is bounded by the
bucket's width. The migration is one additive statement with a checksum
entry, and the existing rows start their histograms empty.

**The flush.** The flush path writes the histogram counters beside the
existing sum, count, minimum, and maximum, in the same transaction, so a
bucket's figures are written together. The flush's schedule, its idempotence
per bucket, and its boundedness are unchanged.

**The quantile.** The month's percentile is read from the histogram: the
cumulative counters are walked to the bucket that holds the quantile, and
the figure is that bucket's bound. It is an estimate with a stated
resolution, and the page says so.

**The presentation.** The day publishes an exact percentile and the month
publishs an estimated one. ADR-0030 decision 2 keeps the windows labelled
and never blended, so the two are shown under their own windows and the
page states which is exact and which is estimated.

**The read.** The month's percentile costs a read over the histogram
counters, which are part of the aggregate row the month projection already
reads. It is not a scan of the request log over thirty days, which ADR-0024
decision 3 refused for a week.

**The guards.** The forbidden-column guard is unchanged, because the
histogram carries no new identifying column. A new guard pins the
resolution statement, so the figure cannot later be published without one.

## 7. Ordered work packages

### Work package A — The distribution ADR (hard dependency)

Intent: settle the measure, the quantiles, the buckets, and the claim the
published figure makes.

Required changes: write and accept the ADR, qualifying ADR-0024 decision 2
and decision 3, ADR-0029 decision 7, and ADR-0030 decisions 1 and 2; record
the rejected representations, including the exact thirty-day scan of the
request log.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The store and the migration

Intent: carry the distribution in the aggregate store.

Required changes: one additive migration with a checksum entry; the
histogram columns beside the existing counters; the existing rows' empty
histograms.

Acceptance evidence: the migration applies cleanly on an instance with
existing rollups, and the existing sum, count, minimum, and maximum columns
are unchanged.

### Work package C — The flush

Intent: write the histogram counters in the same transaction as the other
counters.

Required changes: the histogram write in the rollup flush; the same
transaction; the same schedule and idempotence per bucket; a re-flushed
bucket counted once.

Acceptance evidence: a fixture proves the histogram matches the request
log's distribution over the same span, and that a re-flush does not double
it.

### Work package D — The projection and the figure

Intent: publish the month's percentile with its resolution.

Required changes: the quantile read over the histogram; the figure in the
month's panel under its own window; the label; the one-sentence definition
in `render_stats_methodology`; the copy that states the estimate and its
resolution.

Acceptance evidence: an integration target proves the month's percentile is
published with its window, its resolution, and its estimate statement, and
that the day's exact percentile is unchanged.

### Work package E — The guards and the documentation

Intent: keep the resolution and the boundary visible.

Required changes: a guard that a published percentile carries its resolution
statement; the forbidden-column guard unchanged; the API reference's measure,
quantiles, and resolution.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The histogram is written by the existing flush, in the same transaction as
the other counters, so a bucket's figures are written together and a
restart re-flushes a bucket rather than double-counting it. A crash between
the flush and the write leaves the bucket unwritten, which the existing
flush recovery already handles; the histogram is no more fragile than the
sum beside it.

The quantile is a read over rows the month projection already reads. A
failed read leaves the figure absent and the failed-read degradation
unchanged. A window whose histogram is empty — an instance that upgraded,
whose older buckets carry no distribution — publishes no percentile and says
so, rather than publishing a zero that reads as an instant first token.

## 9. Compatibility and migration

An instance upgrading keeps the day window's exact percentiles and every
other published figure. The one additive migration gives the aggregate
store its histogram columns; no existing migration is edited. An instance
whose buckets predate the migration publishes no percentile until the flush
has written the histogram, and the page says so.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the quantile walk over the histogram; the resolution bound; the
  empty histogram; the exact figure the day still publishes.
- Integration — `rust/tests/public_site_stats_week.rs` and
  `rust/tests/public_site_stats_window.rs` prove the month's percentile is
  published with its resolution and that the day's percentile is unchanged.
- Negative — a fixture with an empty histogram publishes no percentile and
  names the reason.
- Guard — the resolution guard fails a published percentile without its
  resolution statement.
- Compatibility — the existing fixed-window targets pass unchanged, and the
  rollup flush target passes unchanged.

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

Plus the narrowest focused targets for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week -- --test-threads=1` and
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1`.

## 12. Documentation updates

- `docs/api-reference.md` — the statistics section states the measure, the
  quantiles, and the resolution of the month's percentile.
- `CHANGELOG.md` under Changed — the statistics page publishes a percentile
  over the thirty-day window, if the ADR admits one.
- The public-deployment roadmap's milestone 43 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The thirty-day window publishes a percentile over the ADR's measure, in
  the ADR's quantiles, labelled with its window and its definition.
- The published figure states that it is an estimate and states the
  resolution that bounds it.
- The day window's exact percentiles are unchanged, and the day and the
  month are never blended.
- A window whose histogram is empty publishes no percentile and names the
  reason.
- The aggregate store's existing counters are unchanged, and the flush
  writes the histogram in the same transaction as the rest of the bucket.
- The disclosure boundary, the read budget, the cache, and the script-free
  surface are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
percentile can only be produced by scanning the request log over thirty
days; the distribution's buckets cannot be fixed and code-owned, so the
figure's error is unbounded; the histogram's write would sit outside the
flush's transaction; or the work would replace the day's exact percentile
rather than add a figure.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The migration's checksum entry and the proof that the existing counters
  are unchanged.
- The served markup evidence for the month's percentile and for the empty
  state, captured live against a rebuilt instance.
- The evidence that the day's percentile is unchanged.

## 16. Handoff notes

- The ADR is the gate, and the representation is the decision. A histogram
  with fixed buckets gives a bounded error and a stated resolution; an
  exact thirty-day scan of the request log is the cost ADR-0024 refused for
  a week.
- Add a figure; do not replace one. The day's exact percentiles are the
  quality signal the page exists for.
- An empty histogram is a state, not a zero. Say that the window has no
  distribution yet.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
