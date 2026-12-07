# Public deployment Milestone 029 — An interactive public statistics page without script

Status: implemented

Repository baseline: `9c59ca5eb6c3c88e8eb2ca59d280c3ae8821da44`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-29--an-interactive-public-statistics-page-without-script`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md`

Primary class: polish

## 1. Objective

One bounded outcome: the public statistics page becomes explorable instead of
merely readable, without giving up the script-free, server-rendered,
nothing-loaded surface the subsystem has always had.

The visitor gains a metric control over the published traffic, a tooltip on
every bucket of the charts, a table aligned with the chart's own axis, a
share bar per model, and a cross-highlight between the chart and the table.
Every one of those is markup or a stylesheet rule.

## 2. Why this milestone is ready

Hard dependencies M015, M017, M022, and M028 are closed, so the stored public
content and its console editor, the code-owned documentation section, the
two-window statistics projection, and the precision design system all exist
and are proven.

ADR-0028 is accepted, so the interaction model is settled: no program, no
parameter, no new fact, and the two fixed windows stay exactly as ADR-0024
decided them. No decision is outstanding.

## 3. Current implementation evidence

- `rust/src/server/public_site.rs` - the statistics renderer:
  `site_stats`, `render_stats`, `render_week_summary`,
  `render_week_metrics`, `render_week_chart`, `render_week_models`,
  `render_stats_freshness`, `render_stats_chart`, `build_stats_chart`,
  `render_chart_legend`, `render_stats_metrics`, and
  `render_stats_models`. `build_stats_chart` is metric-blind: it sums
  `requests` and nothing else, and it draws no tooltip, no hit area, and no
  per-bucket grouping.
- `rust/src/public_stats.rs` - the projection. `PublicStats.series` carries
  `PublicSeriesPoint` with `requests`, `errors`, `input_tokens`, and
  `output_tokens` per hour per model. `PublicStats.week.series` carries
  `PublicWeekDay` with the same four per day per model. Both already publish
  every metric the interaction needs.
- `rust/src/public_site.rs::SITE_CSS` - the precision stylesheet. It carries
  the chart rules (`.site-chart`, `.site-chart-seg-N`, `.site-chart-other`,
  `.site-chart-grid`, `.site-chart-axis`, `.site-legend`,
  `.site-swatch-N`) and no rule for a tooltip, a panel, a control, or a
  share bar.
- `rust/src/theme.rs` - `public_palette_css`, which emits the palette roles
  the new rules bind to.
- `rust/src/db/repositories.rs` - `PUBLIC_STATS_SERIES_SQL`,
  `PUBLIC_WEEK_SERIES_SQL`, `PUBLIC_WEEK_MODELS_SQL`, and
  `PUBLIC_WEEK_TOTALS_SQL`. The two series queries already select the four
  metric columns; this milestone changes no SQL.
- `rust/tests/public_site.rs` - the statistics assertions:
  `the_stats_page_publishes_the_summary_the_freshness_line_and_the_chart`,
  `a_request_outside_the_day_window_populates_the_week_and_leaves_day_totals_zero`,
  and `the_stats_page_publishes_the_model_and_no_operator_identifying_fact`.
- `tests/tooling/test_public_stats_windows.py`,
  `tests/tooling/test_public_stats_disclosure.py`,
  `tests/tooling/test_public_site_surface.py`,
  `tests/tooling/test_public_site_design_language.py`, and
  `tests/tooling/test_public_mobile_legibility.py` - the guards that encode
  the two windows, the disclosure boundary, the script vector, the design
  system, and the phone-width floor.

## 4. Invariants that must not regress

- The three public gates stay: the router mounts the public routes only under
  an operator-public deployment profile, `is_public_site_path` returns early
  before the access-state read, and the public namespace never enters the
  profile-blind `is_unconditionally_public` list.
- The public content security policy is unchanged:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`. No public
  page carries a script, an event handler, a font download, or a third-party
  asset.
- The two published windows are unchanged: the week is the rollup-backed
  trailing seven days, the day is the request-backed trailing twenty-four
  hours, both keep their labels, and the page never sums across them.
- The disclosure boundary is unchanged: no provider, account, cost, byte,
  error text, request identity, or geography reaches the page.
- The statistics handler reads no query parameter, and the interaction adds
  none.
- The read budget, the sixty-second single-flight cache, and the failed-read
  degradation are unchanged.
- The statistics switch still defaults to off, and the page still publishes
  nothing while it is off.
- The chart is still server-rendered inline SVG with the same series palette
  and the same twelve-pixel axis floor.
- The forty-four pixel target floor, the visible focus ring, the skip link,
  and the one-row scrolling navigation survive at a phone width, and the
  document overflow stays zero.
- No configuration leaf is added, no stored state is added, and no route
  changes.

## 5. Scope

### In scope

- The statistics renderer: a metric control, metric-aware charts, per-bucket
  tooltips, a chart-aligned table, per-model share bars, and a
  cross-highlight.
- The public stylesheet: the rules for the control, the panels, the tooltip,
  the aligned table, the share bar, and the cross-highlight, inside the
  precision design system and inside the reduced-motion guard.
- A new Rust integration target and a new tooling guard.
- The documentation for the new interaction.

### Explicitly out of scope

- Any script, any third-party asset, and any web font.
- A visitor-chosen period, window, granularity, or series bound.
- A client-rendered chart, a JSON payload, and a browser-side fetch.
- A cost, a geography, a session, or a provider projection.
- A metric control on the request-backed day window.
- Any change to the projection, the SQL, the cache, the read budget, the
  store, the migration set, the route set, or the configuration.

## 6. Required production changes

**Renderers (`rust/src/server/public_site.rs`).**

- A `TrafficMetric` enumeration over the four published metrics, with the
  value accessor that reads the right column of a series point, the label
  the control and the axis use, and the unit the axis states.
- `build_stats_chart` becomes metric-aware: it sums the selected metric,
  groups each bucket into a focusable, hoverable group with a hit area, and
  renders the bucket's own tooltip.
- A new aligned-table renderer: rows are the chart's buckets, columns are the
  chart's named series, then the folded remainder and the bucket total.
- A new share-bar renderer for the week leaderboard: the published share
  percentage beside a bar whose width is that percentage.
- A new metric-control renderer: the radio group, its labels, and the
  panels it switches.
- `render_stats` is reordered so the week reads as summary, metrics,
  traffic, and models, and the day reads as metrics, traffic, and models.

**Stylesheet (`rust/src/public_site.rs::SITE_CSS`).**

- Rules for the segmented control, the panels, the chart tooltip, the aligned
  table, the share bar, and the cross-highlight.
- The control keeps the surface's own target floor, focus ring, and radius
  scale, and the narrow-width block keeps it on one scrolling row.
- No new colour: every rule binds to the palette roles the theme already
  projects.
- No animation outside the reduced-motion guard.

**Operators and protocol.** No change. The statistics page is served by the
same handler, on the same route, with the same status codes and headers.

## 7. Ordered work packages

### Work package A — The metric vocabulary and the metric-aware chart

Intent: make the chart able to measure any of the four published metrics.

Required changes: the `TrafficMetric` enumeration and its accessors; the
metric-aware `build_stats_chart`; the per-bucket group with its hit area
and its tooltip; the legend that states each series' own total.

Acceptance evidence: the chart renders one group per bucket, the segments
sum the selected metric, and the tooltip carries the bucket label, the
bucket total, and each series' own value.

### Work package B — The metric control and its panels

Intent: let the visitor change the metric without a program.

Required changes: the radio group with a name, an id per option, and a
bound label; the panels the control switches; the stylesheet rules that
switch a panel on the checked state.

Acceptance evidence: the served page carries the four options, the four
panels, and the stylesheet rules that show exactly the checked panel.

### Work package C — The aligned table and the share bars

Intent: give every published figure a readable, textual form.

Required changes: the aligned table renderer; the share-bar renderer; the
stylesheet rules for both.

Acceptance evidence: the aligned table has one row per bucket and one
column per series plus the remainder and the total, and the leaderboard
carries a share bar per model.

### Work package D — The cross-highlight

Intent: connect the chart and the table so a reader can find the bucket or
the model they are looking at.

Required changes: the per-bucket and per-series class hooks in the markup and
the relational rules in the stylesheet.

Acceptance evidence: hovering a table column header emphasises that series in
the chart, and hovering a chart bucket emphasises that row in the table.

### Work package E — The tests, the guards, and the documentation

Intent: prove the interaction and record it.

Required changes: a new Rust integration target that asserts the served
page's interaction and its unchanged boundary; a new tooling guard that
asserts the interaction is script-free and that every class the statistics
markup uses exists in the stylesheet; the documentation for the new
interaction.

Acceptance evidence: the focused Rust target and the tooling guard pass, and
the documentation names the interaction and its boundary.

## 8. Failure, cancellation, restart, contention semantics

There is no new failure mode. The interaction is a rendering of the existing
projection, so the only runtime behaviour is unchanged: the read budget
admits or refuses, the cache serves or refreshes, and a failed read renders
the unavailable note exactly as before. A page with an empty window renders
the empty state in every metric view. Restart and generation publication are
untouched.

## 9. Compatibility and migration

No migration, no configuration change, no stored state, no route change, no
protocol change, and no query parameter. The two windows, their labels, and
every figure they publish are unchanged. A browser that ignores the
stylesheet shows every metric view, which is the honest degradation.

## 10. Required tests

- A new Rust integration target `rust/tests/public_site_stats_interaction.rs`:
  the served page carries the metric control with its four options, the four
  metric views, the aligned table with one row per bucket, the share bars,
  and the chart tooltip markup; the page carries no script, no event handler,
  and no external resource; and the page still publishes no provider,
  account, cost, or request identity.
- The existing `rust/tests/public_site.rs` statistics assertions must keep
  passing unchanged, including the inline-SVG chart assertion.
- A new tooling guard `tests/tooling/test_public_stats_interaction.py`:
  the interaction is script-free, the control's options are published
  metrics, the handler reads no parameter, the interaction classes exist in
  the stylesheet, and the cross-highlight changes emphasis rather than
  content.
- The existing `tests/tooling/test_public_stats_windows.py`,
  `test_public_stats_disclosure.py`, `test_public_site_surface.py`,
  `test_public_site_design_language.py`, and
  `test_public_mobile_legibility.py` must keep passing unchanged.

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
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
```

## 12. Documentation updates

- `AGENTS.md` - the public surface's statistics interaction, in the
  conventions section that already carries the two fixed windows.
- `architecture/overview.md` - the module map and the public surface's
  presentational ownership.
- `docs/api-reference.md` - the statistics page's published views.
- `docs/deployment.md` - what an operator's visitors can explore.
- `CHANGELOG.md` - the milestone.

## 13. Acceptance criteria

- The statistics page carries a metric control with four options - requests,
  errors, input tokens, and output tokens - and it is a native radio group
  with a label per option.
- Exactly the checked option's view is on screen, and the view is switched by
  a stylesheet rule rather than by a program.
- Every bucket of the week chart and the day chart reveals its own figures on
  hover or keyboard focus.
- The traffic panel carries a table whose rows are the chart's buckets and
  whose columns are the chart's series, and every value the tooltip can show
  is in that table as text.
- The week leaderboard carries a share bar per model.
- No page under `/site` carries a script, an event handler, an external
  resource, or a query parameter, and the content security policy is
  unchanged.
- The two windows, their labels, their sources, their bounds, the read
  budget, the cache, and the disclosure boundary are unchanged.
- The statistics switch still defaults to off, and the page still publishes
  nothing while it is off.
- The document overflow is zero at a phone width, the control is one
  scrolling row, and every control meets the forty-four pixel target floor
  and the visible focus ring.

## 14. Stop conditions

Stop and report rather than improvise when: the interaction cannot be built
without a script or a third-party asset; a metric control would need a
query parameter or would change a window, a granularity, or a bound; the
aligned table would need a figure the projection does not publish; the
read budget, the cache, or the projection would have to change; or the
documented style floor would break.

## 15. Closure evidence required

- The exact verification commands and their results.
- The served page's markup for the control, the panels, the tooltip, the
  aligned table, and the share bars.
- The proof that the page carries no script, no event handler, and no
  external resource, and that the statistics handler reads no parameter.
- The proof that the two windows, their labels, and their figures are
  unchanged.
- A live capture at a desktop width and at a phone width, with the document
  overflow measured and the scripts counted.
- The statement that no migration, configuration leaf, stored state, route,
  or query parameter was added.

## 16. Handoff notes

- Rust suites run serial. Do not run the tooling suite beside a cargo build:
  the installer test is long and shares the machine.
- Stop the local mock instance before the Rust suite: an instance listening on
  the host makes the on-prem console tests fail.
- The public surface is server-rendered. If an implementation needs a
  program, it is the wrong implementation.
- The capture harness drives headless Chrome over the DevTools Protocol,
  because the in-app browser cannot give a phone-width viewport.
