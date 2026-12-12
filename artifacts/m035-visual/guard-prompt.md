You are revising the repository's **tooling guards** for the public-deployment milestones M035-M043 in the EggPool repository.

## Repository

- Path: `/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f`
- Branch: `feat/routing-exposure-provider-family-correction` (do NOT change branches)
- Read `AGENTS.md` first — it is authoritative.

## Context

Four decision records were accepted and the implementation landed:

- `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md` — the caller-chosen period.
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` — the disclosure family.
- `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md` — the bounded public model route family.
- `plans/adrs/ADR-0034-a-latency-distribution-for-the-thirty-day-window.md` — the latency distribution.

The implementation lives in `rust/src/public_stats.rs`, `rust/src/db/repositories.rs`,
`rust/src/operations/metrics.rs`, `rust/src/server/public_site.rs`, `rust/src/server/middleware.rs`,
`rust/src/server/mod.rs`, `rust/src/public_latency.rs`, `rust/src/public_geo.rs`,
`rust/src/config.rs`, `rust/src/config_reload_policy.rs`, `rust/src/server/inference.rs`,
`rust/src/server/auth.rs`, `rust/src/coordinator/publication.rs`, `rust/src/db/hot_statements.rs`,
and the migrations `rust/assets/db/migrations/0083_*.sql` and `0084_*.sql`.

Your job is the **tooling layer only**: `tests/tooling/`.

## Rules

- **Revise the affected guards; never delete one to make the suite green.** A guard that
  encoded a superseded invariant is rewritten to encode the invariant that replaced it, and
  the replacement is named in the guard's docstring so the change is visible.
- Do not weaken a guard into a tautology. Each guard must fail when its invariant is broken.
- Do not touch any Rust source. Do not touch `plans/`, `docs/`, `architecture/`, `AGENTS.md`, or `scripts/`.
- Do not run any mutating git command. No `git add`, `git commit`, `git checkout`, `git stash`, `git reset`.
- The tooling suite is `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`. It currently
  passes; after your work it must still pass, with the affected guards revised.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`
  and `uv run pyright scripts/` must pass.
- The quick-installer case has a 180 s subprocess timeout and is timing-sensitive: **never run
  pytest beside a cargo build**.

## What to do

1. Run the tooling suite and identify every guard that fails against the new implementation.
2. Revise each failing guard against the accepted decision records.
3. Add new guards that encode the invariants the new work introduces.

## The invariants the guards must encode

### ADR-0031 — the caller-chosen period

- The period vocabulary is **closed and code-owned**: exactly `1h 6h 12h 24h 2d 7d 14d 30d`
  in `rust/src/public_stats.rs`; no token outside the set is ever accepted.
- The page carries a **native select inside a plain GET form** that submits
  `?period=<token>`; there is no client program, no fragment, and no stored setting.
- The period is the **only** caller-controlled input on the page: no other query parameter
  changes the window, the granularity, or the series bound.
- A missing `period` parameter selects the default (7d). A present but empty, malformed,
  unknown, or out-of-range token is **refused** and publishes no figure; it is never coerced
  to the default.
- The store is chosen by the span alone: a period of at most twenty-four hours is answered
  from `requests`, a longer one from `usage_rollups`; the store is never caller-chosen.
- The granularity follows the span: hourly for a period of at most twenty-four hours, daily
  for a longer one.
- The cache is keyed by the period: one entry per period token, so a refresh for one period
  never answers another.
- The read budget is unchanged (sixty admissions per peer IP address per sixty seconds).
- No configuration leaf selects a window: the windows are code-owned constants.

### ADR-0032 — the disclosure family

- `provider_id` is selected by **exactly one** public query, the provider-share query, and
  by no other.
- `user_id` is selected by **exactly two** public queries, the distinct-member count and the
  retention cohort, and by no other.
- `client_country` is selected by **exactly one** public query, the geography query, and by no
  other; no raw address column reaches a public query.
- The distinct-member count excludes NULL user identities (shared-key traffic) and the page
  states that exclusion.
- Fewer than five distinct members is withheld, not shown as zero or as a smaller number.
- A cohort smaller than five members is withheld.
- A provider below one percent of the window's requests is aggregated into one *Other
  providers* row; exactly one percent may be named.
- A model without an operator mapping contributes to exactly one *Unmapped models* row, and no
  public query infers an author from a model id, a provider, or catalogue metadata.
- A country with fewer than five requests in the window is aggregated into one *Other countries*
  row.
- The operator mapping is the **only** authority for an author: the leaf
  `[public_stats].model_authors` exists, is applied in the projection, and is never written
  into the model catalogue or another store.
- **No cost figure and no session definition** reach the page: no cost column, no currency, no
  unit, no rounding rule, and the words "per session" appear nowhere in the public surface.
- A benchmark score names its source and the age of its observation; a model whose operator hid
  its benchmark sources publishes no score; a benchmark never appears inside a traffic figure.

### ADR-0033 — the bounded public model route family

- Exactly one bounded rule names the model family in `rust/src/server/middleware.rs::
  is_public_site_path`: the `/site/models/` prefix followed by exactly one further segment
  with no slash in it, plus the fixed `/site/models/compare` literal.
- The profile-blind `is_unconditionally_public` list is **unchanged**: no model path is in it.
- The stored page vocabulary `PAGE_SLUGS` stays at exactly eight slugs; a per-model page is
  not a stored page.
- The sitemap's model URLs come only from the published trailing-week leaderboard and never
  exceed twenty-five.
- The comparison pair comes from the two busiest published models and is not caller-selected.

### ADR-0034 — the latency distribution

- The histogram bucket set is fixed in code: eleven buckets with the last one open-ended, in
  `rust/src/public_latency.rs`; the boundaries are not configurable.
- The aggregate writer stores the eleven counters, and the flush writes them **in the same
  transaction** as the rest of the bucket.
- The published month percentile is the bucket's **upper bound** and the page states the
  histogram's widest bucket as the resolution; the page says the figure is an estimate.
- The request-backed day's p50 and p99 stay **exact**, and the exact and the estimated figures
  are never shown under one heading.
- The month percentile is never computed by scanning the request log.
- An empty histogram publishes neither p50 nor p99 and names the absence as the reason.

### The write path and the data boundary

- The country is captured at the write path only, under the throttle's trusted-proxy rule, and
  only the country code is stored.
- The raw client address never reaches a stored column that a public query reads.

## Deliverable

Report:

1. Every guard you revised: the file, the test name, what it asserted before, and what it
   asserts now, with the decision record that justifies the change.
2. Every guard you added: the file, the test name, and the invariant it encodes.
3. The exact commands you ran and their results, including the full tooling suite counts and
   the ruff and pyright results.
4. Any invariant you believe is not yet covered by a guard, and why.
