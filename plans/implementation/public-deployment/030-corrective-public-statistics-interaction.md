# Public deployment Milestone 030 — Corrective pass on the public statistics interaction

Status: implemented

Repository baseline: `0bd8493290e948382408c14b21d0729bcebb7ca9`

Corrective pass over:

- `plans/implementation/public-deployment/029-interactive-public-statistics-without-script.md`
- `plans/closure/public-deployment/029-status.md`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-30--corrective-pass-on-the-public-statistics-interaction`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` (unchanged; this pass closes two M029 exit conditions under its decisions 4 and 7 rather than amending the record)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (the two fixed windows stay as decided)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md` (the surface stays script-free)

Primary class: polish

## 1. Objective

Close the two defects a post-closure review of M029 found in the statistics
interaction, without changing a window, a projection, a route, or a policy.

1. The chart-to-table cross-highlight covers only buckets 0 through 6, while
   the week projection grouped by UTC date can produce eight daily buckets.
   The newest day's column therefore highlights no row.
2. The chart-aligned table's Total column is the sum of the published series,
   which covers the busiest twenty-five models, so above that bound it cannot
   reconcile with the week's own Requests, Errors, Input tokens, and Output
   tokens figures. The table presents a series total as though it were the
   window total.

## 2. Why this milestone is ready

M029 is closed through `plans/closure/public-deployment/029-status.md`, and
its hard dependencies (M015, M017, M022, M028) stay closed. This pass has no
dependency of its own: both defects are in the presentational layer M029
landed, in `rust/src/public_site.rs::SITE_CSS` and in the caption of
`render_aligned_table`.

No architecture decision is outstanding. ADR-0028 decision 7 bounds the
cross-highlight to emphasis and never content, and decision 4 makes the
aligned table the chart's accessible equivalent; M029's own exit conditions
state that hovering a chart bucket emphasises that row in the table and that
the table carries the bucket total. Completing the rule set and stating the
table's coverage close those exit conditions under the accepted record. No
ADR decision changes and none is amended.

The bucket bound is derivable rather than invented: the week window is fixed
at seven days (`rust/src/public_stats.rs::PUBLIC_WEEK_WINDOW_SECONDS`) and
`PUBLIC_WEEK_SERIES_SQL` groups `bucket_start` by UTC date over
`datetime('now', '-7 days')`, so a window that carries traffic at both ends
yields at most eight daily buckets. That is a property of the existing
projection, not a new fact about the store.

## 3. Current implementation evidence

**The rule set stops at index 6.** `rust/src/public_site.rs:370-376` maps
`.site-chart-col-0:hover` through `.site-chart-col-6:hover` to
`.site-aligned-row-0` through `.site-aligned-row-6`. The model direction of
the same rule set (`rust/src/public_site.rs:359-369`) is keyed on
`CHART_SEGMENTS = 5` and is complete.

**The markup is not capped.** `build_stats_chart` collects every distinct
bucket of the series and sorts it (`rust/src/server/public_site.rs:1886-1895`),
then emits one group per drawn bucket carrying its position in that full list
(`rust/src/server/public_site.rs:2015-2018`). `render_aligned_table` walks
the same list and emits `site-aligned-row-{index}` for every row
(`rust/src/server/public_site.rs:1769-1795`). Chart index and table row index
therefore agree; only the stylesheet is short.

**The week projection can produce eight buckets.** `PUBLIC_WEEK_SERIES_SQL`
selects `date(u.bucket_start)` over `bucket_start >= datetime('now', '-7 days')`
and `< datetime('now')` (`rust/src/db/repositories.rs:2391-2401`). A 168-hour
window touches the earliest partial date, the six whole dates between, and
today: eight distinct `date()` values. This was measured directly before the
plan was written — a recursive walk of the same 168 hourly offsets returns 8.

**The Total column is bounded by the series.** `render_aligned_table` computes
each row's "Other" cell as the bucket total minus the named series and its
Total cell from `bucket_total` over the same series
(`rust/src/server/public_site.rs:1782-1793`). The series' `top_models` CTE is
`LIMIT 25` (`rust/src/db/repositories.rs:2381-2390`), while
`PUBLIC_WEEK_TOTALS_SQL` sums every rollup in the window
(`rust/src/db/repositories.rs:2341-2356`).

### Why the M029 verification missed both

The M029 Rust target seeded one aggregate row
(`rust/tests/public_site_stats_interaction.rs:251-262`), so every metric panel
had exactly one bucket; its assertion counted four `tabindex="0"` groups, one
per panel (`rust/tests/public_site_stats_interaction.rs:427-431`), and never
reached a second bucket, let alone an eighth.

The M029 tooling guard compares class *names*: it proves that every class the
statistics markup uses is styled and that every class the cross-highlight
negates against is one the markup can carry
(`tests/tooling/test_public_stats_interaction.py:170-187`). It cannot see how
many indices a rule set must cover, so a rule list that stops one bucket short
passes it.

The live capture's instance spanned seven dates — the retained mock database
holds 35 aggregate rows over five models across seven distinct dates — so the
seven-row rule set matched its data exactly. The eighth rule was never
exercised by any test, guard, or capture.

The Total column was accepted as "the sum of the series" and never compared
with the window figures the same page publishes; the capture's instance had
five models, well below the twenty-five-model bound, so the two agreed.

## 4. Invariants that must not regress

- The surface stays unauthenticated, server-rendered, and script-free:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`, no script,
  no event handler, no third-party asset, no web font.
- The metric control carries no query parameter, no fragment, no server-side
  view state, and no stored setting (ADR-0024 decisions 4 and 8, refined by
  ADR-0028).
- The two windows, their labels, their sources, and their bounds are
  unchanged; the page never sums across them.
- The disclosure boundary is unchanged: no provider, account, cost, byte,
  error text, request identity, or geography reaches the page.
- Every class the statistics markup uses keeps its own stylesheet rule, and
  every class the cross-highlight negates against is one the markup carries.
- `<rect class="site-chart-seg-{n} site-chart-seg">` keeps the numbered class
  first: `rust/tests/public_site.rs` asserts the served markup contains
  `<rect class="site-chart-seg-`.
- The forty-four pixel target floor, the visible focus ring, the one-row
  scrolling control at phone width, and zero document overflow survive; the
  reduced-motion guard keeps `transition:none!important` over every new rule.
- No literal colour enters the stylesheet; the new rules bind to the palette
  roles the theme already projects.

## 5. Scope

### In scope

- The chart-to-table cross-highlight rule set in
  `rust/src/public_site.rs::SITE_CSS`, extended to the bucket bound the week
  window can produce.
- The chart-aligned table's statement of which models its rows cover, and the
  single named value that statement is generated from.
- Regression evidence in `rust/tests/public_site_stats_week.rs`,
  `rust/tests/public_site_stats_interaction.rs`, and
  `tests/tooling/test_public_stats_interaction.py`.
- `CHANGELOG.md` under Fixed, this plan's closure record, the roadmap row, and
  the registry.

### Explicitly out of scope

- Any change to `PUBLIC_WEEK_SERIES_SQL`, `PUBLIC_WEEK_TOTALS_SQL`,
  `PUBLIC_STATS_SERIES_SQL`, the projections, the read budget, the cache, or
  the stores. The bound is a property of the existing projection and is
  stated, not removed.
- Making the chart or the table cover models beyond the published series. That
  would enlarge what the page reveals and is a different decision.
- A `:has()` fallback for an engine that supports the stylesheet but not the
  selector. ADR-0028 already records the cross-highlight's dependence on a
  newer selector, every engine that ships today supports it, and the fallback
  is a separate three-rule addition that nobody has asked for. Revisit only if
  an operator reports an affected browser.
- The day window's hover-only bucket tooltips. ADR-0028 scopes the aligned
  table to the traffic panel and keeps the day as a summary.
- Reopening M029's closure disposition, or revising anything in its record
  other than its unresolved-findings section.

## 6. Required production changes

**Rule coverage (`rust/src/public_site.rs::SITE_CSS`).** Extend the
chart-bucket to table-row rule set from index 6 to the highest index the week
series can produce. Keep the rules scoped to `.site-panel`, keep them
enumerated (a pointer cannot be mapped to an index without enumerating it),
and keep the same declaration (`background:var(--site-surface-2)`). The model
direction and the legend direction do not change.

**The table's coverage statement (`rust/src/server/public_site.rs`).** The
aligned table's caption currently reads "{metric} by {bucket} and model".
Add the coverage the rows actually have, so a reader cannot take the Total
column for the window total. The number must be named once — one
`pub(crate)` constant in `rust/src/public_stats.rs`, the module that owns the
projection and its window constant — and the caption built from it, rather
than a second literal that can drift from the SQL. A unit test beside the
existing SQL assertions in `rust/src/public_stats.rs` pins the constant
against the `LIMIT` the series query carries.

The chart legend's "Other models" entry takes the same coverage: the entry is
the remainder of the published series, not the remainder of the window, and
the caption is where the page says so. No tooltip, axis label, or figure
changes.

**Nothing else moves.** No SQL, no migration, no configuration leaf, no route,
no query parameter, no stored state, no new read, and no change to the
content security policy.

## 7. Ordered work packages

### Work package A — Cover every bucket the week can produce

Intent: the chart-to-table cross-highlight works on the newest day, which is
the column a visitor reaches first.

Required changes: extend the enumerated rules in `SITE_CSS` through the
bucket bound; keep the existing scope, the existing declaration, and the
existing reduced-motion behaviour.

Acceptance evidence: an eight-bucket served page carries
`site-chart-col-7` and `site-aligned-row-7`, and a stylesheet rule maps the
former's hover to the latter; a hover on the newest column changes that row's
background and leaves its neighbour transparent (live capture).

### Work package B — State what the rows cover

Intent: a visitor reading the Total column knows it is the published series'
total, not the window's.

Required changes: one named constant for the series model bound; the aligned
table's caption built from it; a unit test pinning it against the series
query's `LIMIT`.

Acceptance evidence: the served page carries the coverage sentence in every
metric panel; the constant equals the query bound; no other figure or label
changes.

### Work package C — Regression evidence and governance

Intent: neither defect can return silently, and the record chain stays
truthful.

Required changes: the eight-bucket Rust test, the tooling coverage check, the
`CHANGELOG.md` entry under Fixed, the closure record for this milestone, the
roadmap row, and the registry rows.

Acceptance evidence: the new checks fail against the baseline rule set and
pass against the corrected one; the full verification matrix is quoted in the
closure record.

## 8. Failure, cancellation, restart, contention semantics

There is no new runtime behaviour. The change is a stylesheet rule set and a
rendered sentence, evaluated per response from the same 60-second cached
projection, so no state is written, no lease is taken, and no restart or
generation boundary is crossed.

A failed projection keeps rendering the unavailable note exactly as it does
today. An empty window keeps rendering the empty state in every metric view.
A series whose buckets all carry zero for the selected metric keeps rendering
that metric's empty note; the chart skips those buckets while the table keeps
their rows, and both keep using the bucket's position in the full list, so the
index alignment this milestone repairs is preserved.

## 9. Compatibility and migration

No migration, no configuration change, no stored state, no route change, no
protocol change, and no query parameter. An instance upgrading sees the same
figures and the same labels; the newest day gains the highlight it should
always have had, and the table gains one sentence stating its coverage.

The published sentences that `rust/tests/public_site.rs` asserts —
`By model, last 7 days`, `Traffic by day`, `Requests by day and model` — keep
their words unless a caption deliberately changes, in which case the existing
assertion is updated in the same commit and the closure record says so.

`--no-default-features` parity is unaffected: the change touches no feature
gate.

## 10. Required tests

- `rust/tests/public_site_stats_week.rs` — a new integration target seeding a
  week whose projection yields eight daily buckets, asserting eight
  `site-aligned-row-` rows, eight served `site-chart-col-` columns, the
  rule that maps the newest column to the newest row, and the coverage
  sentence in the caption. It is its own target because the statistics
  projection is cached per process, so a second test in the same binary that
  needs different data would read the first one's projection.
- `tests/tooling/test_public_stats_interaction.py` — a new check that the
  cross-highlight's chart-rule indices cover every index the markup can emit
  for the fixed week window (derived from
  `PUBLIC_WEEK_WINDOW_SECONDS`, not a literal 8), and that the caption's
  model bound equals the `LIMIT` in `PUBLIC_WEEK_SERIES_SQL`.
- `rust/src/public_stats.rs` unit tests — the existing `LIMIT 25` assertion
  extended to the named constant, so the rendered sentence and the query
  cannot drift apart.
- `rust/tests/public_site.rs`, `tests/tooling/test_public_site_surface.py`,
  `test_public_site_design_language.py`, `test_public_site_appearance.py`,
  `test_public_stats_windows.py`, and `test_public_stats_disclosure.py` must
  keep passing unchanged.

All Rust suites run serial (`--test-threads=1`).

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

Plus the narrowest focused targets:

```bash
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
```

## 12. Documentation updates

- `CHANGELOG.md` — one entry under `[Unreleased]` → `Fixed`, naming the two
  repaired behaviours without a file list.
- `plans/closure/public-deployment/030-status.md` — the closure record.
- `plans/subsystems/public-deployment-roadmap.md` — the row 30 status once
  the work closes.
- `plans/registry.md` — the plan status, the plan index, and the milestone
  evidence.
- No `AGENTS.md`, `architecture/`, or `docs/` change is expected: every
  invariant those documents state stays true. If the caption's published
  sentence changes a documented example, `docs/api-reference.md` gains the
  same clause and the closure record names it.

## 13. Acceptance criteria

- On a week whose series carries eight daily buckets, hovering or focusing the
  eighth (newest) column changes its table row's emphasis, and every index the
  markup can emit has a matching rule.
- The aligned table states which models its rows and Total column cover, in
  words a reader can act on, and the statement's number is pinned to the
  series query.
- The chart, the legend, and the table keep agreeing about which metric is on
  screen and which model is which.
- No script, no parameter, no stored state, no new read, no CSP change, no
  window change, and no projection change.
- The full verification matrix passes, including the existing public-site and
  statistics suites unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: covering the eighth bucket would
need a projection, route, or read change; the coverage statement would need a
figure the projection does not publish; closing the Total-column gap would
need the series to reveal models beyond its published bound; the rule set
cannot be pinned to a derivable bound without a second hardcoded copy; or the
work expands into the `:has()` fallback or the day window.

## 15. Closure evidence required

- The exact verification commands and their results.
- The served markup for an eight-bucket week: the eight
  `site-aligned-row-` rows, `site-chart-col-7`, and the caption.
- A live capture at desktop width hovering the newest column and reading the
  matching row's background against a neighbour, plus the same reading for a
  column in the middle of the set.
- The tooling check's output, and the proof that it fails against the baseline
  rule set.
- The statement that no migration, configuration leaf, stored state, route,
  query parameter, projection, or window changed.

## 16. Handoff notes

- Rust suites run serial. Do not run the tooling suite beside a cargo build:
  the installer test is long and shares the machine.
- Stop the local mock instance before the Rust suite.
- The retained mock data spans seven dates, which is exactly why the defect
  survived the M029 capture. Seed an eighth date before capturing, or the
  capture will pass for the wrong reason. Anchor the oldest seeded rollup to
  the END of the date seven days ago — `datetime(date('now', '-7 days'),
  '23:59:59')` — and not to an offset from `now`, and add one rollup inside
  today. The window is `bucket_start >= datetime('now', '-7 days')`, so the
  window's own start moves with the clock: a rollup placed at `now - 7 days +
  1 hour` is inside the window only while the clock has advanced by less than
  that hour, and it falls out of the window afterwards, leaving the capture
  with seven buckets and the defect unmeasured. A rollup at the end of the
  date seven days ago stays inside the window for the whole day. The Rust
  fixture already anchors it this way; the mock capture must match it.
- The segment class order (`site-chart-seg-{n} site-chart-seg`) is pinned by an
  existing assertion; do not reorder it while touching nearby markup.
- The bucket bound is derived, not literal: if a future window change moves
  `PUBLIC_WEEK_WINDOW_SECONDS`, the guard must follow it and the rule set must
  be extended in the same change.
