# Public Deployment Milestone 053 — The reference-aligned charts and sections

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-53--the-reference-aligned-charts-and-sections`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0022-public-surface-default-palette-and-type-system.md`
  (accepted; the type system is split by role, so a headline is not a label
  and monospace belongs to labels and metrics)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (accepted; the public surface owns its pixel design system)
- `plans/adrs/ADR-0028-interactive-public-statistics-without-script.md`
  (accepted; the statistics page carries no client program)
- `plans/adrs/ADR-0029-per-model-statistics-figures.md`
  (accepted; decision 4 requires a definition per published figure)
- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decision 9 fixes the bounded, script-free, single-read surface)
- None other is required: the milestone adds no route, no query, and no
  disclosure dimension.

Primary class: polish

## 1. Objective

Draw the public statistics page and the model pages in the reference guide's
graphical language, and make the model's own daily traffic visible as a
chart.

The reference guide at `/Users/davidbowman/projects/references/eggpool`
draws its traffic two ways. A single series is an area: a smooth line over a
gradient fill, with a raw bar strip on a dashed baseline beneath it and the
period's labels along the bottom. A stacked series is dense columns with the
period's labels across the top and a chip legend beneath. Its pages are flat:
each section is separated by a hairline, and each section head is a title and
one sentence on one row over a dotted rule.

This milestone gives the statistics page the second chart form and the model
page the first, states the model's own daily traffic as a chart beside the
table of the same figures, and turns the statistics and model pages from a
stack of cards into flat sections.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0022 and ADR-0026 decide the type system and
the pixel design system the pages are drawn from, ADR-0028 decides that the
statistics page carries no client program, ADR-0029 requires a definition for
every published figure, and ADR-0036 decides what a model page may publish.
M047 to M052 are closed, so the pages this milestone redraw exist and carry
their figures.

The milestone is a presentation pass over closed scope plus one figure the
statistics page already publishes for the whole instance, restated for one
model. It takes no hard dependency and gates nothing.

## 3. Current implementation evidence

- The reference guide's model page opens with a chart: a headline figure, a
  gradient-filled area over a daily series, a bar strip on a dashed baseline,
  and the days along the bottom (`modelstats_1.png`, `modelstats_2.png`).
  The reference's model-data page opens with dense stacked columns, the
  period's labels across the top, and a chip legend beneath (`ref_1.png`).
- The public statistics page draws one chart, a stacked column chart with a
  grid, the buckets along the bottom, and a list legend
  (`rust/src/server/public_site.rs`, `build_stats_chart`).
- The model page publishes three window cards of figures and no chart at all
  (`rust/src/server/public_site.rs`, `render_model_page`).
- The monthly projection already carries the model's own daily series, read
  from the aggregate store and bounded by the same busiest models the
  per-model rows publish (`rust/src/public_stats.rs`,
  `PublicMonthDay`; `rust/src/db/repositories.rs`,
  `PUBLIC_MONTH_SERIES_SQL`).
- The statistics page already publishes that same daily series for the whole
  instance, with the chart-aligned table that carries every bucket's figures
  as text (`rust/src/server/public_site.rs`, `render_period_traffic`,
  `render_aligned_table`).
- The pages are a stack of cards: every section renders as
  `<section class="site-card">` (`rust/src/server/public_site.rs`).

## 4. Invariants that must not regress

- The published figure is the published fact: a chart draws the figures the
  page already publishes and invents none.
- Every published figure is also text: the chart never becomes the only copy
  of a number.
- The surface carries no client program: a chart is server-rendered inline
  SVG, and an interaction is a native control or a stylesheet rule.
- The public surface's pixel design system is code-owned: the new marks use
  the projected palette's roles and add no colour of their own.
- Monospace means a label, a metric, or navigation: a headline is not a
  label, so the new section heads keep the UI sans stack.
- The raised tier stays scarce: a flat section is not a raised element.
- A published heading keeps its text, so the closed milestones' pinned
  strings still match.
- Publication is not admission: nothing here changes the offering, the
  catalogue, admission, authorization, routing, discovery, or
  `/v1/models`.
- No secret, raw body, prompt, or cache key reaches the page, the log, or a
  diagnostic.

## 5. Scope

### In scope

- The public statistics page's traffic chart: dense columns, the period's
  labels across the top, and a chip legend. No total line is drawn over the
  stack: the stack's own top is the period's total, and a line would need a
  caveat the chart cannot give.
- The model page's own daily traffic: an area chart with a gradient fill over
  a daily bar strip, the days along the bottom, the aligned table of the same
  figures, and the methodology row that defines it.
- The statistics page and the model, directory, and comparison pages: flat
  sections separated by a hairline, and a section head of a title and one
  sentence on one row over a dotted rule.
- The guards that hold the new treatment in place.

### Explicitly out of scope

- A new period, window, route, query parameter, or figure.
- A new palette role, font stack, or raised element.
- A client program, an animation outside `prefers-reduced-motion`, or a
  third-party asset.
- The reference's per-model unique users, retention, cost, session, and
  geography figures, which ADR-0036 decision 10 defers.
- The stored prose pages, the landing page's bands, and the console.

## 6. Required production changes

- `rust/src/public_site.rs`: the stylesheet gains the flat-section rule,
  the section-head row, the chart's area and line marks, the gradient stops,
  and the chip legend. No palette role is added; the marks reuse
  `--chart-1` and the text colour.
- `rust/src/server/public_site.rs`: a section-head helper; the statistics
  and model pages' sections render through it; the statistics and model page
  bodies are wrapped in the flat-section container; the traffic chart draws
  the dense columns, the top labels, and the chip legend; a
  new builder draws the model's daily area chart, its bar strip, and its
  aligned table; the model methodology gains the daily series' definition.
- `rust/tests/public_site_models.rs`: the focused evidence for the new
  marks and the new section.
- `tests/tooling/test_public_site_reference_layout.py`: the guard for the
  new treatment.

## 7. Ordered work packages

### Work package A — The chart marks

Intent: give the stylesheet the reference's two chart forms.

Required changes: the grid becomes a dotted rule; the area gradient's stops
are palette roles; the total line and the area fill are named marks; the
legend becomes a chip row.

Acceptance evidence: the stylesheet carries the marks, the design-language
guard passes unchanged, and the served page shows the marks.

### Work package B — The statistics chart

Intent: draw the traffic chart the way the reference draws a stacked series.

Required changes: the columns are dense; the buckets' labels sit across the
top of the plot; the vertical scale is the tightest round ceiling that lets
the columns fill the plot; the legend is a chip row that keeps the
cross-highlight.

Acceptance evidence: the focused statistics tests pass and the served markup
carries the new marks.

### Work package C — The model page's daily chart

Intent: show the model's own daily traffic as the reference shows a single
series.

Required changes: the month's daily series for the model is drawn as an area
over a bar strip, with the days along the bottom, an aligned table of the
same figures beneath it, and a methodology row that defines it.

Acceptance evidence: the focused model-page tests pass, the empty state is
stated when the model holds no published row, and the served markup carries
the chart and the table.

### Work package D — The flat sections and the section head

Intent: turn the card stack into the reference's flat page.

Required changes: the section head is a title and one sentence on one row
over a dotted rule; the statistics and model pages' sections are separated by
a hairline instead of nested in a card.

Acceptance evidence: the served markup carries the flat container and the
head row, the closed milestones' pinned headings still match, and the landing
page and the stored pages are unchanged.

### Work package E — The guards

Intent: hold the treatment in place.

Required changes: the reference-layout guard checks the flat container, the
head row, the area marks, and the aligned table.

Acceptance evidence: the tooling suite passes.

## 8. Failure, cancellation, restart, contention semantics

The milestone adds no store, no cache, no lock, and no background work. The
chart reads the projection the page already reads, in the same request, so a
failing read fails the page exactly as it did before. A model with no
published row renders the stated empty state rather than an empty chart.

## 9. Compatibility and migration

No schema change, no configuration change, and no protocol change. The
markup of the statistics and model pages changes, so a consumer that asserted
on the old card wrapper would see the new wrapper; the published headings,
the published figures, and the published URLs do not change.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test public_site --test public_site_models --test public_site_stats_window --test public_site_stats_period --test public_site_stats_leaderboard -- --test-threads=1`
- `uv run pytest tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_design_language.py -q`
- The full serial workspace suite and the full tooling suite.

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
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Plus the narrowest focused target(s) for the change. Do not claim commands
not actually run in the closure record.

## 12. Documentation updates

- `AGENTS.md`: the public surface's chart and section treatment.
- `CHANGELOG.md`: the milestone's entry.
- `architecture/overview.md`: the public-deployment row.
- `plans/subsystems/public-deployment-roadmap.md`: the milestone and its
  status row.
- `plans/registry.md`: the implementation, the closure, and the subsystem
  range.

## 13. Acceptance criteria

- The statistics page's traffic chart draws dense columns, the buckets'
  labels across the top, and a chip legend.
- The model page publishes the model's own daily traffic as an area chart
  with a bar strip, the days along the bottom, and an aligned table of the
  same figures, and states the empty state when it holds none.
- The statistics page and the model pages separate their sections with a
  hairline and head each section with a title and one sentence over a dotted
  rule.
- Every published figure remains available as text.
- The surface still carries no client program and no third-party asset.
- The design-language guard passes unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: an unresolved architecture
decision changes ownership; a hard dependency is absent; a migration would
be unsafe; repository evidence contradicts a canonical invariant; external
evidence is unavailable; or the scope expands into another subsystem.

## 15. Closure evidence required

The exact command list and its results, the served markup of the statistics
page and of one model page, the live captures at a desktop width and at a
phone width, the guard's new checks, and the finding list with its
severities.

## 16. Handoff notes

The Rust suite is serial: `--test-threads=1`. Never run the tooling suite
beside a cargo build. The live instance for the captures is seeded from
`artifacts/m047-verify` and serves on port 11892; its environment must be
exported in the same shell that starts it. The reference images are read at
most two or three per call because of the media budget. The untracked
`artifacts/**` tree and `mock.pid` are never staged.
