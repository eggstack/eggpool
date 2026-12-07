# Public Deployment Milestone 029 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/029-interactive-public-statistics-without-script.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-29--an-interactive-public-statistics-page-without-script`

Repository baseline reviewed: `9c59ca5eb6c3c88e8eb2ca59d280c3ae8821da44` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1976f5b4` — the M029 interactive public statistics page: the metric control
  and its four panels, the metric-aware chart with its per-bucket tooltip and
  spoken description, the chart-aligned table, the per-model share bars, the
  cross-highlight between the chart and the table, the interaction rules in the
  public stylesheet, a new Rust integration target, a new tooling guard, and
  the documentation. The change set was created from `9c59ca5e` on branch
  `feat/routing-exposure-provider-family-correction` and it shares a worktree with the
  Routing Policy and Request Admission change sets, which are separate and
  untouched by this record. The untracked `artifacts/` tree and `mock.pid` are
  development artefacts and are not part of this change set.

## 1. Executive finding

The M029 statistics interaction is implemented and verified, and the
verification pass found and fixed one real defect in it before this record
was written.

The capability is what ADR-0028 decided: the public statistics page is
explorable, and the exploration runs no program. A visitor picks the metric
from a native radio group, and the stylesheet swaps the panel; every bucket
of the chart reveals its own figures on a pointer or on a keyboard focus; a
table aligned with the chart's own axis carries every published figure as
text; the week's leaderboard carries a share bar beside each published
percentage; and hovering a table column emphasises that series in the chart
while hovering a chart bucket emphasises that row in the table. Every one of
those is markup or a stylesheet rule. The content security policy is
unchanged at `default-src 'none'; style-src 'unsafe-inline'; img-src
'self'`; the live capture counted zero scripts and zero external resources;
and the interaction adds no query parameter, no server-side view state, no
stored setting, and no configuration leaf.

The two windows are what ADR-0024 decided and what M022 published: the week
is aggregated from `usage_rollups` over the trailing seven days and the day
is scanned from `requests` over the trailing twenty-four hours, each under
its own heading, and the page never sums across them. The four metrics the
control offers — requests, errors, input tokens, and output tokens — were
already published per model and per bucket by both projections, so the
milestone changed no SQL, no migration, no store, and no read.

The evidence pass found a defect the tests and the guards could not see. The
cross-highlight rule selected `.site-chart-seg`, a class no element carried:
each segment carried only its numbered class, `site-chart-seg-0` through
`site-chart-seg-4`, so the table-column and legend directions of the
cross-highlight matched nothing and the chart's series never dimmed. The
guards passed because they checked that the stylesheet *named* every class
the markup used, not that a selector *matched* an element. The defect was
found by driving a real browser: the pointer reached the table's column
header, the header reported itself hovered, and the segments did not change.
The fix gives each segment the shared class beside its numbered class and
gives the stylesheet a rule for it; the regression is now pinned twice, by
a Rust assertion on the served markup and by a tooling check that every
class the cross-highlight negates against is a class the markup can carry.

M029 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The statistics page carries a metric control with four options — requests, errors, input tokens, and output tokens — and it is a native radio group with a label per option. | `rust/tests/public_site_stats_interaction.rs::the_metric_control_is_a_native_radio_group_over_the_published_metrics`; `tests/tooling/test_public_stats_interaction.py::test_the_metric_control_is_a_native_radio_group_with_a_bound_label`; the live capture | pass | The served page carries four `input[type=radio]` elements under one name, one `id` and one bound `label` per option, inside a `role="group"` named by the control's title. |
| Exactly the checked option's view is on screen, and the view is switched by a stylesheet rule rather than by a program. | `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_shows_exactly_the_checked_panel`; the live capture | pass | The four panel-switch rules are `:has()` rules on the checked radio. Before the click the capture read `requests=block` and the other three `none`; after the click on the "Errors" label it read `errors=block` and `requests=none`. |
| Every bucket of the week chart and the day chart reveals its own figures on hover or keyboard focus. | `rust/tests/public_site_stats_interaction.rs::a_chart_bucket_carries_a_spoken_description_and_a_tooltip`; the live capture | pass | The capture reported one visible tooltip carrying the bucket's own figures (`12-04`, `14 errors`, and each model's share), and a keyboard focus on a bucket left it the active element with the tooltip at opacity 1. The day chart keeps its own tooltip and no tab stop. |
| The traffic panel carries a table whose rows are the chart's buckets and whose columns are the chart's series, and every value the tooltip can show is in that table as text. | `rust/tests/public_site_stats_interaction.rs::every_published_figure_is_also_text_in_the_aligned_table`; the live capture | pass | The served page carries four aligned tables, one per metric view, each with one row per bucket, one column per named series, the folded remainder where one exists, and the bucket total. |
| The week leaderboard carries a share bar per model. | `rust/tests/public_site_stats_interaction.rs::the_leaderboard_carries_a_share_bar_beside_its_percentage`; the live capture | pass | The capture counted five share bars beside the five published percentages. |
| Hovering a table column header emphasises that series in the chart, and hovering a chart bucket emphasises that row in the table. | the live capture; `tests/tooling/test_public_stats_interaction.py::test_the_cross_highlight_names_only_classes_the_markup_carries` | pass | Hovering the `qwen2.5-coder` column header measured `site-chart-seg-0` at opacity 0.3 and `site-chart-seg-3` at opacity 1; hovering a chart bucket measured the matching table row's background at `rgb(45, 47, 50)` against a transparent neighbour. The first direction was broken until the defect in section 1 was fixed. |
| No page under `/site` carries a script, an event handler, an external resource, or a query parameter, and the content security policy is unchanged. | `rust/tests/public_site_stats_interaction.rs::the_interaction_still_runs_no_program`; `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_carries_no_program_and_no_remote_asset`; `tests/tooling/test_public_site_surface.py`; the live capture | pass | The live capture counted `document.scripts.length == 0` and 0 external resources at 1440 and at 390, and the served response carried the unchanged policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. The statistics handler reads no parameter: the capture's own requests carried none, and the integration test fetches `?metric=errors&window=day` and proves the answer is unchanged. |
| The two windows, their labels, their sources, their bounds, the read budget, the cache, and the disclosure boundary are unchanged. | `tests/tooling/test_public_stats_windows.py`; `tests/tooling/test_public_stats_disclosure.py`; `rust/tests/public_site.rs`; the live capture | pass | No SQL, migration, store, cache, budget, or projection changed. The week still reads `usage_rollups` and the day still reads `requests`, and the day keeps the p50 and p99 that a sum cannot produce. |
| The statistics switch still defaults to off, and the page still publishes nothing while it is off. | `rust/tests/public_site.rs::the_stats_page_publishes_nothing_while_the_switch_is_off` | pass | Unchanged and still passing. |
| The document overflow is zero at a phone width, the control is one scrolling row, and every control meets the forty-four pixel target floor and the visible focus ring. | `tests/tooling/test_public_stats_interaction.py::test_the_control_meets_the_target_floor_and_shows_its_focus`, `::test_the_narrow_block_keeps_the_control_on_one_scrolling_row`; `tests/tooling/test_public_mobile_legibility.py`; the live capture | pass | The capture measured `innerWidth == clientWidth == scrollWidth == 1440` at desktop and `== 390` at phone width, and the control's own row reported 156 pixels of scroll at 390 — one scrolling row, not a wrap. |

## 3. Production implementation evidence

**The metric control (`rust/src/server/public_site.rs::render_metric_control`).**
A `TrafficMetric` enumeration over the four published metrics, with the
value accessor that reads the right column of a series point, the label the
control and the axis use, and the note an empty view carries. The control
itself is four radio inputs under one name inside a `role="group"` named by
the control's title, each with a bound label, the radio and its label
adjacent so the checked state binds to the label.

**The panels (`render_week_traffic`).**
One `.site-panel` per metric, each carrying that metric's chart and its
aligned table, or that metric's empty note. The panel switch is four
`:has()` rules in the stylesheet, scoped to the traffic section.

**The chart (`build_stats_chart`).**
Metric-aware: it sums the selected metric instead of only requests, groups
each bucket into a focusable, hoverable group with a hit area and its own
tooltip, and states each series' total in the legend. The bucket's
description is spoken and repeats the bucket's figures.

**The aligned table (`render_aligned_table`).**
Rows are the chart's buckets, columns are the chart's named series, then
the folded remainder where one exists, then the bucket total. Every figure
the tooltip can show is in this table as text.

**The share bar (`render_share_bar`).**
The published percentage beside a bar whose width is that percentage. The
bar is decoration and the percentage is the figure.

**The stylesheet (`rust/src/public_site.rs::SITE_CSS`).**
Rules for the control, the panels, the tooltip, the aligned table, the
share bar, and the cross-highlight, inside the precision design system.
Every rule binds to a palette role the theme already projects; no rule
carries a literal colour, and no rule adds a font, an asset, or a program.
The control keeps the surface's own target floor and focus ring, and the
narrow-width block keeps it on one scrolling row.

**No operator or protocol change.** The statistics page is served by the
same handler, on the same route, with the same status codes and headers.

## 4. Verification executed

### Commands run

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

cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
```

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` reported no
  diff.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --
  -D warnings` reported no diagnostic.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets
  --no-default-features -- -D warnings` reported no diagnostic.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets
  --no-default-features` reported no diagnostic.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --
  --test-threads=1` ran 111 test binaries and reported 1725 passed, 0 failed,
  and 2 ignored.
- `uv run ruff format --check scripts/ tests/tooling/` reported 93 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` reported no finding.
- `uv run pyright scripts/` reported 0 errors, 0 warnings, and 0
  informations.
- `uv run pytest tests/tooling/ -q --tb=short` reported 404 passed and 1
  skipped.
- `uv run python scripts/validate_release_docs.py` checked seven release
  documents and reported `status: pass`.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_interaction -- --test-threads=1` reported 9 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site --
  --test-threads=1` reported 63 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_content --
  --test-threads=1` reported 17 passed.

### Live evidence

The instance was a local mock with 180 request rows and 35 aggregate rows
over five models, served on `http://127.0.0.1:18443/site/stats`. It was
driven with headless Chrome over the DevTools Protocol, because the in-app
browser cannot give a phone-width viewport.

- At 1440 by 900: `document.scripts.length` was 0, the external resource
  count was 0, and `innerWidth`, `clientWidth`, and `scrollWidth` were all
  1440, so the document overflow is zero. The page carried four radio
  options, four panels with exactly the checked one displayed, four aligned
  tables, five share bars, and 24 focusable buckets. The control's own row
  did not overflow.
- At 390 by 844: the same counts held, and `innerWidth`, `clientWidth`, and
  `scrollWidth` were all 390, so the document overflow is zero at phone
  width. The control's row reported 156 pixels of scroll, which is the one
  scrolling row the narrow-width rule asks for.
- Clicking the "Errors" label the way a visitor would moved the checked
  radio to `site-stats-metric-errors` and moved the displayed panel from
  the requests panel to the errors panel, with no request parameter and no
  script on the page.
- Resting the pointer on a bucket of the errors chart revealed exactly one
  tooltip, and it carried that bucket's own figures: `12-04`, `14 errors`,
  `llama-3.3-70b 6`, `gpt-4o 4`, `claude-sonnet-4 3`, `qwen2.5-coder 1`.
- Giving a bucket the keyboard focus made it the active element and brought
  its tooltip to opacity 1.
- Resting the pointer on the table's `qwen2.5-coder` column header measured
  the other series' segments at opacity 0.3 and the `qwen2.5-coder` segment
  at opacity 1.
- Resting the pointer on a chart bucket measured the matching table row's
  background at `rgb(45, 47, 50)` against a transparent neighbour row.

## 5. Invariant review

- **The three public gates stay.** The router still mounts the public
  routes only under an operator-public profile, `is_public_site_path` still
  returns early before the access-state read, and the public namespace
  still never enters the profile-blind `is_unconditionally_public` list.
  The milestone added no route.
- **The content security policy is unchanged.** No public page carries a
  script, an event handler, a font download, or a third-party asset, and the
  live capture counted zero of each.
- **The two published windows are unchanged.** The week remains the
  rollup-backed trailing seven days, the day remains the request-backed
  trailing twenty-four hours, both keep their labels, and the page never
  sums across them.
- **The disclosure boundary is unchanged.** The interaction selects no
  column the projection does not already select, and it publishes no
  provider, account, cost, byte, error text, request identity, or
  geography.
- **The statistics handler reads no query parameter.** The interaction adds
  none, and the integration test proves a parameter-carrying request gets
  the same answer.
- **The read budget, the sixty-second cache, and the failed-read
  degradation are unchanged.**
- **The statistics switch still defaults to off.**
- **The chart is still server-rendered inline SVG** with the same series
  palette and the same twelve-pixel axis floor.
- **The forty-four pixel target floor, the visible focus ring, the skip
  link, and the one-row scrolling navigation survive at a phone width,** and
  the document overflow is zero at 1440 and at 390.
- **No configuration leaf is added, no stored state is added, and no route
  changes.**
- **The interaction classes all resolve.** Every class the statistics
  markup uses has a stylesheet rule, and — the invariant this milestone
  failed at first — every class the cross-highlight selects and negates
  against is a class the markup actually carries. The second half of that
  invariant is now pinned by a tooling check and by a Rust assertion.

## 6. Failure and recovery review

There is no new failure mode in the runtime. The interaction is a rendering
of the existing projection, so the only runtime behaviour is unchanged: the
read budget admits or refuses, the cache serves or refreshes, and a failed
read renders the unavailable note exactly as before. A page with an empty
window renders the empty state in every metric view. Restart and generation
publication are untouched.

The presentation failure that did occur is the one the evidence pass
caught. A selector that names a class no element carries matches nothing,
so the table-column and legend directions of the cross-highlight were
silently inert while every guard still passed: the guards checked that the
stylesheet named the markup's classes, not that a selector matched an
element. The lesson is recorded here because it is a general risk of a
markup-and-stylesheet interaction, and because the milestone's own guards
are where the next such defect must be caught: the new tooling check now
proves that every class the cross-highlight negates against is a class the
markup can carry, and the new Rust assertion proves the shared class is on
the served segment.

The recovery was narrow: the segment markup gained the shared class beside
its numbered class, the stylesheet gained one rule for it, and the legend's
folded remainder gained the matching direction. No figure, no label, no
window, and no bound changed.

## 7. Migration and compatibility review

No migration, no configuration change, no stored state, no route change, no
protocol change, and no query parameter. The two windows, their labels, and
every figure they publish are unchanged. An instance upgrading sees the
same figures in an explorable presentation. A browser that ignores the
stylesheet shows every metric view, which is the honest degradation.

`--no-default-features` parity is intact: the feature set does not touch
the public surface, and the no-default check and lint both pass.

## 8. Security review

The public surface stays unauthenticated and server-rendered under
`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`, and the
milestone adds no script, no event handler, no third-party asset, and no
font download. The three gates, the front door, the one declared origin,
and the operator-asset rules are untouched.

The interaction adds no input. The control carries no parameter, so there
is nothing to validate, nothing to reject, and nothing an attacker could
vary to widen a read; the read budget, the cache, and the projection are
unchanged, so the cost of a page view is unchanged. Every figure in every
view is already in the response the server sent, so the interaction adds
no browser-side request.

The markup the operator's own stored content renders into is unchanged and
still escaped at render; the milestone changed no stored content and no
page vocabulary.

## 9. Documentation and operations

- `AGENTS.md` — the conventions section now carries the statistics
  interaction: it is script-free, the metric control is a native radio
  group, it carries no parameter and no server-side state, every figure is
  also text in an aligned table, the tooltip is a convenience and the table
  is the truth, the cross-highlight changes emphasis and never content, and
  it stays script-free with no new colour.
- `architecture/overview.md` — the public-deployment module map names the
  script-free statistics interaction rules in `rust/src/public_site.rs` and
  the interactive statistics renderer in `rust/src/server/public_site.rs`.
- `docs/api-reference.md` — the statistics section states that the week is
  explorable and what the visitor can explore.
- `docs/deployment.md` — the public-site section states what an operator's
  visitors can explore.
- `CHANGELOG.md` — the milestone is named under `[Unreleased]`.
- A new Rust integration target `rust/tests/public_site_stats_interaction.rs`
  and a new tooling guard `tests/tooling/test_public_stats_interaction.py`
  keep the interaction honest.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The chart-to-table cross-highlight's rule set stops at bucket index 6, while a 168-hour week grouped by UTC date yields up to eight daily buckets. | The newest day's column, `site-chart-col-7`, highlights no table row, and `site-aligned-row-7` cannot be reached from the chart. | Closed by `plans/implementation/public-deployment/030-corrective-public-statistics-interaction.md`, work package A. |
| low | The chart-aligned table's Total column sums the published series, which covers the busiest twenty-five models, while the week's figures sum every rollup. | Above twenty-five models the table's totals do not reconcile with the Requests, Errors, Input tokens, and Output tokens figures on the same page. | Closed by the same corrective plan, work package B. |

The defect the evidence pass found — the cross-highlight's inert selector —
was fixed and re-verified before this record was written, and it is described
in section 6 rather than listed here because it is not outstanding.

The two findings above were recorded after this record was written. A
post-closure review at baseline `0bd84932` measured both against the same
code: the rule set covers indices 0 to 6 while the week projection can emit
eight daily buckets, and the Total column sums a series bounded at
twenty-five models. This record's disposition is unchanged — the milestone
closed on the evidence in section 4 — and the corrective milestone named in
the action column is where they are closed.

## 11. Roadmap disposition

Milestone closed; the next dependency may proceed. The public-deployment
roadmap's milestone table gains a row 29 reading `closed`, and milestone 29's
body keeps its class and gains no status line.

## 12. Registry updates

`plans/registry.md` — the M029 row moves from the active implementation-plan
table into the plan index with the status `implemented`; the subsystem's
recently-closed table gains an M029 row naming this record; the subsystem
status line names M029 as closed; and the M029 activation paragraph gains
its closure sentence. The same commit carries the plan's status flip to
`implemented` and the roadmap row to `closed`.
