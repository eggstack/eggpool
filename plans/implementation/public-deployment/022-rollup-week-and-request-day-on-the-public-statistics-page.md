# Public Deployment Milestone 022 — A rollup-backed week and a request-backed day on the public statistics page

Status: implemented

Repository baseline: `d2559775` (branch `feat/routing-exposure-provider-family-correction`, plus the uncommitted M021 change set)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-22--a-rollup-backed-week-and-a-request-backed-day-on-the-public-statistics-page`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#5-performance-posture`

Applicable ADRs:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md`
  (accepted; extends ADR-0017 and ADR-0019 with a second window and source)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
- `plans/adrs/ADR-0019-the-public-information-experience.md`

Primary class: capability

## 1. Objective

One bounded outcome: `/site/stats` publishes a **week** of traffic, tokens, cache
share, per-model share, and a daily series read from `usage_rollups`, beside the
existing **day** of success, error, latency, and p50/p99 time-to-first-token read
from `requests` — each labelled with its own window, with no caller-controlled
parameter and no new disclosure.

## 2. Why this milestone is ready

The aggregate store exists and is already written (migration 0032,
`rust/src/operations/metrics.rs`), the console already reads it, the public page
already has a cache, a read budget, a chart renderer, and a disclosure guard, and
ADR-0024 settles which store answers which question. No migration, no
configuration leaf, and no stored state are required.

## 3. Current implementation evidence

- `rust/src/public_stats.rs` — `PUBLIC_STATS_WINDOW_SECONDS` is 24 hours; the
  process cache is a 60-second single-flight; the read budget is 60 reads per
  minute per peer over at most 2,048 buckets; `PublicStats` carries totals, at
  most 25 model rows, and an hourly series.
- `rust/src/db/repositories.rs` — `PUBLIC_STATS_TOTALS_SQL`,
  `PUBLIC_STATS_MODELS_SQL`, and `PUBLIC_STATS_SERIES_SQL` all scan `requests`
  over `datetime('now','-24 hours')`; the totals and per-model queries compute
  p50/p99 TTFT with window functions over streamed rows.
- `rust/src/server/public_site.rs::site_stats` — renders totals, per-model rows,
  the freshness line, and the inline SVG chart titled *Traffic by hour*.
- `rust/src/operations/metrics.rs` — `METRICS_UPSERT_SQL` writes
  `usage_rollups` on `config.timeseries_bucket_s` buckets; the flush task runs
  on `metrics.flush_interval_s`.
- `rust/assets/db/migrations/0032_usage_rollups.sql` — the counter columns,
  including `cache_read_tokens`, `cache_write_tokens`, `latency_ms_sum`,
  `first_byte_ms_sum`, and `first_byte_ms_count`.
- `rust/src/config.rs` — `metrics.rollup_retain_days` defaults to 90 and
  `metrics.aggregate_only` defaults to true.

## 4. Invariants that must not regress

- The public route set, the three public gates, and the operator-public profile
  check are unchanged; `/site/stats` stays out of `is_unconditionally_public`.
- The projection never selects or renders `provider_id`, `account_id`,
  `cost_microdollars`, a request id, an error message, or an account name.
- Neither window is caller-controlled: no query parameter changes a window, a
  granularity, or a series bound.
- No published fact is removed. The 24-hour percentiles stay, byte-identical.
- The 60-second cache and the per-peer read budget are unchanged.
- The page stays script-free with the existing content security policy, and the
  chart stays server-rendered inline SVG.
- `local` mounts none of it.

## 5. Scope

### In scope

- A rollup-backed week projection: totals, cache share, per-model rows with
  share, and a daily series bounded by the same top-model set.
- A day block that keeps the existing queries and gains its own heading.
- The page rework, the chart over daily buckets, and the stylesheet rules.
- Unit, integration, and tooling guard tests, and documentation.

### Explicitly out of scope

- Seven-day percentiles, distribution counters in the rollup writer, or any
  migration.
- A caller-selectable period, granularity, or share toggle.
- Publishing cost, provider, account, or geography.
- Any change to the flush task, the rollup bucket size, or retention.

## 6. Required production changes

1. `rust/src/db/repositories.rs` — a new `PUBLIC_WEEK_*` query family over
   `usage_rollups`, aggregating every key dimension except the model, bucketing
   by `date(bucket_start)`, and selecting no forbidden column. The existing three
   `PUBLIC_STATS_*` constants stay unchanged.
2. `rust/src/public_stats.rs` — the week structs, their construction, the cache
   payload, and the ratio and share arithmetic with tested boundaries.
3. `rust/src/server/public_site.rs` — the two headings, the leaderboard with
   share, the cache-share block, the daily chart, and the two freshness
   statements.
4. `rust/src/public_site.rs` — the rules those blocks need, on the panel tier.

## 7. Ordered work packages

### Work package A — The week projection

Intent: read a week without touching a raw request row.

Required changes: the query family, the structs, per-day bucketing, per-model
aggregation and share, cache-share arithmetic, and the empty-rollup path.

Acceptance evidence: unit tests for bucketing, provider summation, a zero
denominator, and share rounding; a guard that no forbidden column is named.

### Work package B — The page

Intent: two labelled windows that cannot be misread as one.

Required changes: headings, the leaderboard, the cache block, the day strip, and
the freshness statements.

Acceptance evidence: an integration test asserting both headings, a 7-day
figure, a 24-hour percentile, and the absence of every forbidden string.

### Work package C — The chart

Intent: a daily series that stays legible with seven points.

Required changes: the series bounds, the daily labels, and the chart geometry
when a day has no traffic.

Acceptance evidence: a rendered chart with seven buckets; a guard that the
series is capped by the model bound.

### Work package D — Guards, docs, closure

Intent: make the two-window rule executable and recorded.

Required changes: tooling guards, the documentation set, and the closure record.

Acceptance evidence: the full matrix is green and a guard fails if a window
becomes caller-controlled.

## 8. Failure, cancellation, restart, contention semantics

Both reads run inside the existing single-flight cache, so one refresh serves
every concurrent visitor and a slow aggregate cannot stampede. A failed week read
omits the week and keeps the day; a failed day read degrades exactly as today. No
new task, lock, or writer is introduced, and a restart only empties the cache.

## 9. Compatibility and migration

No migration and no configuration leaf. The rollup table, its writer, and its
retention already exist. An instance whose rollups are empty renders an empty
week and an unchanged day; an instance that disabled rollups keeps working with
an empty week.

## 10. Required tests

- `rust/src/public_stats.rs` unit tests: daily bucketing, provider and account
  summation, cache share with a zero denominator, share rounding, and the empty
  week.
- `rust/tests/public_site.rs`: both headings, a week figure, a day percentile,
  and a forbidden-string sweep.
- `tests/tooling/test_public_stats_windows.py`: the rollup SQL names no
  forbidden column; no handler reads a window parameter; the day SQL is
  unchanged.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

`docs/api-reference.md` (both windows and their sources), `docs/deployment.md`
(what the page publishes and the rollup dependency), `architecture/overview.md`,
`architecture/deep-dive-dashboard.md` (the two-window rule), `CHANGELOG.md`, and
`AGENTS.md` where the disclosure and window conventions are stated.

## 13. Acceptance criteria

- `/site/stats` carries *Last 7 days* and *Last 24 hours*, each figure under its
  own window.
- The week's traffic, tokens, cache share, per-model share, and daily series come
  from `usage_rollups`; the day's success, error, latency, and p50/p99 TTFT come
  from the unchanged `requests` queries.
- No provider, account, cost, request id, error text, or geography appears.
- No query parameter changes a window, a granularity, or a bound.
- A day with no traffic renders a chart without a fabricated bucket.
- `local` is behaviourally identical, and the full matrix is green.

## 14. Stop conditions

Stop and record rather than proceed if: a published figure can only come from a
distribution the rollup store does not carry; the day's SQL would have to change
to keep its own facts; a migration or a configuration leaf would be needed; a
caller-controlled parameter becomes the only way to reach a week; or the rollup
flush task turns out not to run under a default configuration.

## 15. Closure evidence required

A closure record at `plans/closure/public-deployment/022-status.md` with the
requirement-to-evidence matrix, both projections and their SQL, the verification
results, the disclosure review, the documentation updates, and the registry and
roadmap disposition.

## 16. Handoff notes

The riskiest edit is the ratio: cache share has three plausible denominators and
only one is defined here. The second hazard is the chart, which must render seven
daily buckets without inventing a point for a day with no traffic. The third is
silent scope creep toward a period selector: the moment a query parameter decides
a window, ADR-0017's fixed-window rule is gone.
