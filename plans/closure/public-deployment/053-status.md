# Public Deployment Milestone 053 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/053-the-reference-aligned-charts-and-sections.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-53--the-reference-aligned-charts-and-sections`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the dense traffic columns with their labels across the top, the chip legend, the model page's own daily area chart over its raw strip, the aligned table of the same figures, and the flat sections with their section heads, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 053 is closed. The reference guide at
`/Users/davidbowman/projects/references/eggpool` draws its traffic in two
graphical forms. A single series is an area: a smooth line over a gradient
fill, with a raw bar strip on a dashed baseline beneath it and the period's
labels along the bottom. A stacked series is dense columns with the period's
labels across the top and a chip legend beneath. Its pages are flat: each
section is separated by a hairline, and each section head is a title and one
sentence on one row over a dotted rule.

The comparison found three real gaps. The statistics page's traffic chart was
a loose column chart whose labels sat along the bottom, so the columns did
not fill the plot and the reader read the period's shape from a sparse set of
marks. The model page published three windows of figures and no chart at all,
so a model's own daily traffic existed only as numbers in a table. And the
four pages that carry figures were stacks of cards, where each section was a
box rather than a band separated from the next by a rule.

All three are fixed. The statistics chart draws dense columns with their
labels across the top on a tight vertical scale, with the legend read as a
row of chips; the model page publishes the model's own daily traffic as a
smooth area over a raw bar strip on a dashed baseline with the days along
the bottom, beside an aligned table of the same figures; and the statistics,
model, directory, and comparison pages separate their sections with a
hairline under a title and one sentence over a dotted rule.

The refinement is presentation only. No published figure, window, section,
route, query parameter, stored value, migration, palette role, font, or
program changed, the published heading strings were not rewritten, and the
reference guide's per-model unique users, retention, cost, session, and
geography facts stay deferred under ADR-0036 decision 10.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The statistics chart draws dense columns | rust/src/server/public_site.rs:4199 | pass | Each bucket is a column at 86% of its band, so the plot fills instead of leaving gaps. |
| The bucket labels sit across the top of the plot | rust/src/server/public_site.rs:4277 | pass | The labels are drawn above the columns, and the layout rule spreads them from the newest bucket backwards so no two crowd. |
| The vertical scale is tight enough for the columns to fill the plot | rust/src/server/public_site.rs:4547 | pass | The scale picks the tightest round ceiling across five, four, and three intervals, and the division is rounded to a readable step. |
| The legend reads as a row of chips | rust/src/public_site.rs:350 | pass | The legend is a flex row of bordered chips, and the total chip keeps its dashed edge. |
| The chart's grid and axis are rules rather than boxes | rust/src/public_site.rs:332 | pass | The grid is dotted, the axis is dashed, and both take the projected rule colours. |
| The model page publishes the model's own daily traffic | rust/src/server/public_site.rs:2574 | pass | The series is the monthly projection the page already reads, so the chart covers exactly the model rows the windows publish. |
| The daily series is drawn as an area over a raw strip | rust/src/server/public_site.rs:2670 | pass | A smooth line over a gradient fill, the raw daily bars beneath it on a dashed baseline, and the last point marked. |
| The days sit along the bottom | rust/src/server/public_site.rs:2794 | pass | The same layout rule as the statistics page, with the left margin widened so a long token count is not clipped. |
| Every figure in the chart is also text | rust/src/server/public_site.rs:2816 | pass | An aligned table carries the same days and the same figures. |
| A model with no published daily row states the empty state | rust/tests/public_site_models.rs:640 | pass | The page says the instance publishes no daily traffic for the model rather than drawing an empty chart. |
| The four pages separate their sections with a hairline | rust/src/server/public_site.rs:2022 | pass | The flat container wraps the sections, and the stylesheet flattens the cards inside it. |
| A section head is a title and one sentence over a dotted rule | rust/src/server/public_site.rs:2003 | pass | The head is one flex row; the title's own text never changes with the layout. |
| The published headings keep their text | rust/tests/public_site_stats_leaderboard.rs:292 | pass | The pinned strings still match; the section head changed the markup around them, not the words. |
| The marks stay inside the projected palette roles | rust/src/public_site.rs:337 | pass | The area and its line take the first chart colour and the raw strip takes the muted ink; no colour of its own was added. |
| The surface still runs no program | rust/src/server/public_site.rs:2670 | pass | The chart is server-rendered inline SVG, and the gradient is a stylesheet rule on the projected role. |
| The guards hold the treatment in place | tests/tooling/test_public_site_reference_layout.py:201 | pass | Four checks cover the flat container, the head row, the area over a raw strip, and the chip legend. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/src/server/public_site.rs` owns the change. `section_head` at
rust/src/server/public_site.rs:2003 builds a section head: the title and, for
a section with no note of its own, one sentence about it, on one row over a
dotted rule. `flat_sections` at rust/src/server/public_site.rs:2022 wraps a
page's sections in the flat container, and the statistics, model, directory,
and comparison bodies render through it, while the landing page and the
stored prose pages keep their cards.

`build_stats_chart` at rust/src/server/public_site.rs:4199 draws the
statistics page's chart: dense columns, the buckets' labels across the top
of the plot, and the chip legend. `chart_scale` at
rust/src/server/public_site.rs:4547 and `nice_step` at
rust/src/server/public_site.rs:4565 replace the old round ceiling with the
tightest one that lets the columns fill the plot. `labelled_indices` at
rust/src/server/public_site.rs:2794 lays the labels out from the newest
bucket backwards, so no two labels crowd one another, and the same helper
serves the model chart.

`render_model_daily_traffic` at rust/src/server/public_site.rs:2574 is the
model page's new section. `model_days` at
rust/src/server/public_site.rs:2628 collects the model's own rows from the
monthly series, `build_model_day_chart` at
rust/src/server/public_site.rs:2670 draws them as a smooth area over a raw
bar strip on a dashed baseline with the days along the bottom, `smooth_line`
at rust/src/server/public_site.rs:2840 draws the smoothed path, and
`render_model_day_table` at rust/src/server/public_site.rs:2816 carries the
same figures as text. The model methodology gained a row that defines the
daily series, as ADR-0029 decision 4 requires of every published figure.

`rust/src/public_site.rs` owns the pixel side. The flat container and the
section head are at rust/src/public_site.rs:133 and
rust/src/public_site.rs:137, the dotted grid and the dashed axis are at
rust/src/public_site.rs:332, the series, the gradient stops, and the raw
strip are at rust/src/public_site.rs:337, rust/src/public_site.rs:340, and
rust/src/public_site.rs:342, and the chip legend is at
rust/src/public_site.rs:350.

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
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

Executed in this session: formatting, default and no-default strict Clippy,
the no-default-features check, Ruff format and check, Pyright, the
release-document validator, and the whitespace check all passed. The serial
Rust workspace suite reported 1841 passed and 0 failed across 121 test
binaries, with 2 ignored. The tooling suite reported 489 passed and 1
skipped.

Each gate reported once before it passed, and each report was repaired
rather than waived. Strict Clippy reported two findings in the new chart
code, a needless borrow at each of the two new call sites. The serial suite
reported one failure, a pinned assertion in the statistics-interaction
target that still expected the heading to sit directly inside its section;
the assertion now reads the section head's own markup, and the heading text
it protects is unchanged. The tooling suite reported two: the new guard file
was not formatted, and a guard that reads the aligned table's caption
assumed it was the first caption in the surface, which the model page's own
captioned daily table displaced; the guard now finds that caption by the
model coverage it states.

A review of the chart's own edge cases then found a fourth defect: a model
the window holds for one day only is a single point, and the smoothing
helper returned an empty path for it, so the drawing carried an empty path
data attribute. The helper now returns a move to the one point, the day is
marked by its dot and its bar, and a focused test holds that no path in the
chart may carry empty path data.

The focused Rust targets `public_site_models`, `public_site`,
`public_site_model_pages`, `public_site_stats_window`,
`public_site_stats_period`, `public_site_stats_leaderboard`, and
`public_site_stats_week` all passed.

The pages were also compared against the reference guide on a running
instance seeded with synthetic traffic: the statistics page, the model page,
the directory, and the comparison were captured at 1280 pixels and at 390
pixels, and each capture was read. The captures are development evidence
and are not part of the tracked change set.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| The published figure is the published fact; a chart invents none | rust/src/server/public_site.rs:2628 |
| Every published figure is also text | rust/src/server/public_site.rs:2816 |
| The surface carries no client program | rust/src/server/public_site.rs:2670 |
| The marks use the projected palette's roles and add no colour | rust/src/public_site.rs:337 |
| Monospace means a label or a metric; a headline is not a label | rust/src/public_site.rs:137 |
| The raised tier stays scarce; a flat section is not raised | rust/src/public_site.rs:133 |
| A published heading keeps its text | rust/tests/public_site_stats_leaderboard.rs:406 |
| Publication is not admission; the published set is unchanged | rust/src/server/public_site.rs:2574 |
| No secret, prompt, raw body, or cache key reaches the page | rust/src/server/public_site.rs:2003 |

## 6. Failure and recovery review

The milestone renders; it adds no writer, no state, no background work, and
no lock. The chart reads the projection the page already reads, in the same
request, so a failing read fails the page exactly as it did before. A model
with no published daily row renders the stated empty state rather than an
empty chart, and a model whose days carry no tokens draws no chart rather
than a flat line.

A restart changes nothing: the stylesheet is a code constant and the markup
is a pure function of the figures already published. There is no partial
persistence to reconcile and no idempotency question, because nothing is
written.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no protocol, and no
route change. The markup of the statistics, model, directory, and comparison
pages changes, so a consumer that asserted on the old card wrapper or on a
heading sitting directly inside its section would see the new wrapper; the
published headings, the published figures, the published windows, and the
published URLs do not change. One pinned assertion was updated to the
section head's own markup, and the heading text it protects is unchanged.

## 8. Security review

The milestone publishes no new data and reads nothing new: the model page
already loaded the monthly projection the chart draws, and the statistics
page already loaded its period. The read budget, the cache, and the cache
identity are unchanged, so no extra read is charged to a visitor.

No credential, prompt, request body, cache key, or provider-private row is
stored, and the diagnostics stay secret-free. The model's daily series is
the same disclosure-safe projection the page already publishes, bounded by
the same busiest-model set the per-model rows publish, so a model outside
that set contributes no row and no mark.

## 9. Documentation and operations

`CHANGELOG.md` records the reference-aligned charts and sections.
`AGENTS.md` records that the public charts are drawn in the reference
guide's two forms and that the pages that carry them are flat.
`architecture/overview.md` names the new renderers in the public-deployment
row. `plans/registry.md` and the roadmap carry the registration and the
status row.

The guard `tests/tooling/test_public_site_reference_layout.py` reads the
stylesheet and the surface and fails against a card stack instead of flat
sections, a section head that is not a title and a sentence over a dotted
rule, a single series that is not an area over a raw strip, and a legend
that is not a row of chips. The citation guard now covers this record as
well, so its evidence is held to the same rules as the records it follows.

No operator action is required: the pages need no configuration, and the
change is visible on the next request.

## 10. Unresolved findings

Nothing remains outstanding for M053.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The reference guide's model page repeats its headline facts as a strip of large values under the title and again in the detail, and its tiles carry watermark numerals behind each value. | A reader reads one row per fact rather than one glance and one lookup, and loses the guide's decorative numeral layer. | None. The fact sheet is the disclosure surface, the watermark numerals are decoration rather than a published figure, and a second rendering of the same values is a consistency risk for no published fact. |
| low | The reference guide's stacked chart draws a line over the stack for the period's total; this chart does not. | A reader takes the stack's top as the total. | None. The stack's own top is the period's total, the aligned table carries the total column, and a line's scope would need a caveat the chart cannot give. |
| low | The reference guide's per-model unique users, retention, cost, session, and geography figures are absent here. | The model page publishes less than the guide's page. | None. ADR-0036 decision 10 defers them, and the roadmap records the condition each one needs. |
| low | The model's daily chart draws only the days the published series holds, so a day the model did not serve is absent rather than drawn as a zero. | The chart's series is not a continuous month. | None. A day with no traffic is not a published figure, and the methodology states that the series is the published daily rows. |

## 11. Roadmap disposition

Milestone 053 closes. The statistics page and the model pages read in the
reference guide's graphical language, and the change touched presentation
alone. Roadmap row 53 reads `closed`, and the implementation plan's status
is `implemented`. The reference guide's content model stays out of scope:
no fact, window, route, query, or program was added, and no closed
milestone's scope was reopened.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M053; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 53's row in
  the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/053-the-reference-aligned-charts-and-sections.md`:
  the plan, whose status is `implemented`.
