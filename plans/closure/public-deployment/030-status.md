# Public Deployment Milestone 030 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/030-corrective-public-statistics-interaction.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-30--corrective-pass-on-the-public-statistics-interaction`

Repository baseline reviewed: `0bd8493290e948382408c14b21d0729bcebb7ca9` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- Uncommitted change set at baseline `0bd84932` — the chart-to-table
  cross-highlight rule set extended to the derived bucket bound, the published
  series' model bound named once and stated in the aligned table's caption, a
  new eight-bucket Rust integration target, a new tooling coverage guard, the
  `CHANGELOG.md` entry under Fixed, this closure record, the roadmap row, and
  the registry rows. The change set shares a worktree with the Routing Policy
  and Request Admission change sets, which are separate and untouched by this
  record. The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are not part of this change set.

## 1. Executive finding

Both defects the post-closure review of M029 found are closed, and the
evidence pass measured each one before and after the change on the same
eight-bucket week.

The first defect was a rule set that stopped one bucket short of what the
projection can produce. The week projection groups `bucket_start` by UTC date
over a 168-hour window, so a window that begins late in a date and ends early
in another touches eight distinct dates; the markup emitted one chart column
and one table row per distinct bucket, and the stylesheet mapped only the
first seven. The rule set now covers every index the window can produce, and
the bound is derived rather than written down: the tooling guard computes it
from `PUBLIC_WEEK_WINDOW_SECONDS`, so a change to the window moves the
bound with it instead of leaving a second hardcoded copy behind.

The second defect was a table that presented a series total as though it were
the window total. The aligned table's Total column sums the published
series, whose model set is bounded by the series query's own `LIMIT`, while
the week's Requests, Errors, Input tokens, and Output tokens figures sum
every rollup in the window. The caption now states which models the rows and
the Total column cover, and the number in that sentence is one named constant
that a unit test pins against the query's own limit, so the sentence a
reader sees and the bound the query carries cannot drift apart.

Nothing else moved. No SQL, no migration, no configuration leaf, no route, no
query parameter, no stored state, no new read, no projection change, and no
window change. The two windows, their labels, their sources, the read budget,
the cache, and the disclosure boundary are exactly as M029 left them, and the
surface is still script-free under the unchanged content security policy.

The live capture is the decisive evidence, because it is the only one of the
three that could have failed silently. On the baseline rule set, serving the
same eight-bucket week, the stylesheet carried no `site-chart-col-7:hover`
rule at all and hovering the newest column left every table row transparent
while the middle column still highlighted its own row: the defect, exactly
as M029's review described it. On the corrected rule set, the same hover
measured `rgb(45, 47, 50)` on the newest row against a transparent
neighbour, and the middle column still highlighted only its own row.

M030 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The chart-to-table cross-highlight covers every bucket index the week projection can emit. | `tests/tooling/test_public_stats_interaction.py::test_the_cross_highlight_covers_every_bucket_the_week_can_produce`; `rust/tests/public_site_stats_week.rs::the_cross_highlight_covers_the_newest_day_of_an_eight_day_week`; the live capture | pass | The guard derives the bound from `PUBLIC_WEEK_WINDOW_SECONDS` (`ceil(hours/24)+1` = 8) and requires the rule set to map column *n* to row *n* for exactly indices 0-7. The Rust target serves a week with eight distinct UTC dates and finds `site-chart-col site-chart-col-7`, `site-aligned-row-7`, and the rule that maps them. |
| The newest day's column highlights its row, and a neighbouring row stays unhighlighted. | the live capture | pass | Hovering the newest column (12-07) measured `.site-aligned-row-7` at `rgb(45, 47, 50)` and rows 0-6 at `rgba(0, 0, 0, 0)`. Hovering the middle column (12-03) measured `.site-aligned-row-3` at `rgb(45, 47, 50)` and row 7 transparent. Moving the pointer away returned the row to `rgba(0, 0, 0, 0)`. |
| The rule set is pinned to a derivable bound, not to a literal. | `tests/tooling/test_public_stats_interaction.py::test_the_cross_highlight_covers_every_bucket_the_week_can_produce` | pass | The guard reads the window constant out of the source, derives the bucket count from it, and compares it with the indices the stylesheet enumerates. It failed against the baseline rule set with `the cross-highlight must cover the bucket indices [0, 1, 2, 3, 4, 5, 6, 7], not [0, 1, 2, 3, 4, 5, 6]`. |
| The aligned table states which models its rows and Total column cover. | `rust/tests/public_site_stats_week.rs::the_aligned_table_states_the_coverage_its_figures_carry`; `rust/tests/public_site_stats_interaction.rs`; the live capture | pass | Every metric panel's caption reads `{metric} by {bucket} and model. Figures cover the 25 busiest models of the window; Total is their sum, not the window total.` The published sentences the rest of the surface asserts keep their words. |
| The stated coverage is pinned to the bound the series query carries. | `rust/src/public_stats.rs` unit tests; `tests/tooling/test_public_stats_interaction.py::test_the_caption_states_the_model_bound_the_series_query_carries` | pass | One named constant, `PUBLIC_WEEK_SERIES_MODEL_LIMIT = 25`, is the source of the caption. The Rust test reads the `LIMIT` out of the query text and compares it with the constant, for both the series query and the per-model query. The tooling guard compares the constant with the series query's `LIMIT` and checks that the caption is built from the constant rather than from a literal. |
| The published series, its bound, the two windows, their labels, their sources, the read budget, the cache, and the disclosure boundary are unchanged. | `rust/src/db/repositories.rs` (unchanged); `tests/tooling/test_public_stats_windows.py`; `tests/tooling/test_public_stats_disclosure.py`; the live capture | pass | No SQL, migration, store, cache, budget, or projection changed. The week still reads `usage_rollups` and the day still reads `requests`, and the day keeps its p50 and p99. |
| The surface stays script-free, server-rendered, and unchanged in its content security policy. | the live capture; `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_carries_no_program_and_no_remote_asset`; `tests/tooling/test_public_site_surface.py` | pass | The capture counted `document.scripts.length == 0`, the served response carried the unchanged policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`, and the document overflow was zero (innerWidth = clientWidth = scrollWidth = 1440). |
| The metric control carries no query parameter, no fragment, no server-side view state, and no stored setting. | `rust/tests/public_site_stats_interaction.rs` (unchanged in this respect); the live capture | pass | Unchanged. The interaction added no input, and the statistics handler still reads no parameter. |
| The existing public-site and statistics suites keep passing unchanged. | `cargo test --test public_site --test public_site_stats_interaction --test public_site_stats_week -- --test-threads=1`; the full workspace suite | pass | 63, 9, and 2 tests passed respectively. The full suite ran 112 binaries and reported 1727 passed, 0 failed, and 2 ignored. |
| No migration, configuration leaf, stored state, route, query parameter, projection, or window changed. | the change set itself | pass | The production change set is three files: one added stylesheet selector, one named constant, and one caption sentence. |

## 3. Production implementation evidence

**The rule set (`rust/src/public_site.rs::SITE_CSS`).** One selector was
added to the existing enumerated list: `.site-panel:has(.site-chart-col-7:hover)
.site-aligned-row-7`. The scope is the same `.site-panel`, the declaration
is the same `background:var(--site-surface-2)`, and the rule set keeps the
same shape it had for indices 0 through 6. No rule changed colour, font, or
motion, and the reduced-motion guard still covers every rule in the block.
The model direction and the legend direction are untouched.

**The named bound (`rust/src/public_stats.rs`).** One constant,
`pub(crate) const PUBLIC_WEEK_SERIES_MODEL_LIMIT: usize = 25`, sits beside
the window constant that owns the projection's shape. Its doc comment states
what it bounds and why the page says so. The two unit-test assertions that
previously read the literal `LIMIT 25` out of the query text now compare the
query's own limit with the constant, through a helper that reads the limit
out of the SQL rather than repeating it.

**The caption (`rust/src/server/public_site.rs`).** `render_aligned_table`
builds its caption from the metric label, the bucket noun, and the named
constant. The published sentence is `{metric} by {bucket} and model. Figures
cover the {N} busiest models of the window; Total is their sum, not the window
total.` The legend's "Other models" entry is unchanged, because the caption
is where the page says what the series covers.

**The regression evidence.** A new Rust integration target
`rust/tests/public_site_stats_week.rs` seeds a week whose projection yields
eight daily buckets and asserts the served markup carries all eight columns
and all eight rows, that no ninth row exists, that the stylesheet maps the
newest column to the newest row, and that the caption states its coverage.
The M029 target `rust/tests/public_site_stats_interaction.rs` keeps its own
evidence and gains the caption assertion for the coverage sentence. The
tooling guard `tests/tooling/test_public_stats_interaction.py` gains the two
checks that the review found missing: the rule set's index coverage, derived
from the window constant, and the caption's model bound against the series
query's `LIMIT`.

### Deviations from the plan's letter

Each of the three deviations changes where a fact lives or how the evidence is
produced, not what the milestone does. No acceptance criterion and no
invariant moved, and the plan's own sentences are amended to match the
implementation, as the plan's rules allow.

**The named constant's home.** The plan's section 6 asks for the constant
"beside `CHART_SEGMENTS`", which is in `rust/src/server/public_site.rs`.
The constant is declared in `rust/src/public_stats.rs` instead, beside
`PUBLIC_WEEK_WINDOW_SECONDS`. The reason is that `server::public_site` is
a private module, so a constant declared there cannot be read by the unit
test the plan requires in `rust/src/public_stats.rs`; a
`pub(crate) use` re-export in `rust/src/server/mod.rs` was tried and
failed strict Clippy with `unused_imports` in the non-test library build.
The constant now lives in the module that owns the projection and its window
constant, and the test the plan asked for runs where the plan asked for it.
The plan's section 6 sentence naming the constant's home is amended to
name this module, and the plan's section 5 sentence listing the regression
evidence is amended to name this target as well. The amendments are
recorded here, as the plan's own rules allow an implementation plan to
evolve as the code changes, and they change no acceptance criterion and no
invariant.

**The capture's seeding recipe.** The plan's section 16 originally
told the next operator to seed the eighth date at `datetime('now', '-7 days',
'+1 hour')`. The evidence pass found that recipe to be wrong, and the plan's
section 16 is amended to correct it. The week window is `bucket_start >=
datetime('now', '-7 days')`, so the window's start moves with the clock: a
rollup placed at an offset from `now` is inside the window only while the
clock has advanced by less than that offset, and it leaves the window
afterwards. The capture in this record hit exactly that: the eighth date
fell out of the window between the first capture and the final one, and the
served page carried seven buckets rather than eight until the rollup was
re-anchored. The amendment anchors the oldest rollup to the end of the date
seven days ago (`datetime(date('now', '-7 days'), '23:59:59')`), which stays
inside the window for the whole day, and that is the recipe the Rust fixture
already used. The amendment changes no acceptance criterion and no
invariant; it changes the recipe that produces the evidence.

**The eight-bucket test's target.** The plan's section 10 places the
eight-bucket test in `rust/tests/public_site_stats_interaction.rs`. It
lives in a new target, `rust/tests/public_site_stats_week.rs`, instead, and
the plan's section 10 is amended to name it.
The reason is that `public_stats::cached()` is a single process-global
cache slot with a sixty-second time to live that is not keyed by database:
inside one test binary every served page shows the first projection that
binary read, so the M029 target's shared fixture poisons any test in that
binary that needs different data. A separate target is a separate process and
is therefore deterministic. The M029 target keeps its own evidence, including
the caption assertion it had to update, and the two targets together cover
everything section 10 asked for.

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

cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- public_stats --test-threads=1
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
  --test-threads=1` ran 112 test binaries and reported 1727 passed, 0 failed,
  and 2 ignored.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week --
  --test-threads=1` reported 2 passed.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_interaction -- --test-threads=1` reported 9 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site --
  --test-threads=1` reported 63 passed.
- `cargo test --manifest-path rust/Cargo.toml --lib -- public_stats --
  --test-threads=1` reported 8 passed.
- `uv run ruff format --check scripts/ tests/tooling/` reported 93 files
  already formatted. The first run of this command flagged the new guard file
  as needing reformatting; it was then formatted with the project's own
  formatter and re-checked, and the result above is the final tree's.
- `uv run ruff check scripts/ tests/tooling/` reported no finding.
- `uv run pyright scripts/` reported 0 errors, 0 warnings, and 0
  informations.
- `uv run python scripts/validate_release_docs.py` checked seven release
  documents and reported `status: pass`.
- `uv run pytest tests/tooling/ -q --tb=short` reported 406 passed and 1
  skipped. The two new checks are in that count:
  `test_the_cross_highlight_covers_every_bucket_the_week_can_produce` and
  `test_the_caption_states_the_model_bound_the_series_query_carries`.
- The one skipped check is the installer qualification's own skip, not a
  milestone check. The installer harness is the suite's slowest test and
  carries a 180-second timeout; it passes on an idle machine and can time
  out when the machine is busy with an unrelated build. It was measured
  directly: `scripts/qualify_quick_installer.py` reported `status` `pass`
  with 78 cases, and the test itself passed in 95 seconds once the load
  dropped. Nothing in this milestone touches the installer.

### Baseline proof

The tooling guard and the live behaviour were each measured against the
baseline rule set, so the new checks are shown to fail where the defect was
and to pass where it is closed.

- **Tooling.** With the index-7 selector removed from `SITE_CSS`, the new
  guard failed with `AssertionError: the cross-highlight must cover the
  bucket indices [0, 1, 2, 3, 4, 5, 6, 7], not [0, 1, 2, 3, 4, 5, 6]`. The
  selector was restored and the file re-verified.
- **Live.** The same instance, serving the same eight-bucket week, was
  rebuilt from the baseline rule set. The served stylesheet then carried no
  `site-chart-col-7:hover` rule at all, the markup still carried
  `site-chart-col site-chart-col-7` and `site-aligned-row-7`, and
  hovering the newest column left every table row transparent while the
  middle column still measured `rgb(45, 47, 50)` on its own row. The
  selector was restored, the binary rebuilt, and the same measurement returned
  `rgb(45, 47, 50)` on row 7.

### Live evidence

The instance was a local mock on `http://127.0.0.1:18443` under the
`public-invited` profile, with aggregate rows seeded across eight distinct
UTC dates (2026-11-30 through 2026-12-07) so the week projection produced
eight daily buckets. It was driven with headless Chrome.

- The served page carried `site-chart-col site-chart-col-0` through
  `-7` and `site-aligned-row-0` through `-7`, and no ninth row.
- The caption read `Requests by day and model. Figures cover the 25 busiest
  models of the window; Total is their sum, not the window total.`, and the
  other three metric panels carried the same sentence with their own metric.
- `document.scripts.length` was 0, and `innerWidth`, `clientWidth`, and
  `scrollWidth` were all 1440, so the document overflow is zero.
- Hovering the newest column measured `.site-aligned-row-7` at `rgb(45,
  47, 50)` against `rgba(0, 0, 0, 0)` on rows 0 through 6, and the
  bucket's tooltip carried its own figures: `12-07`, `674 requests`, and
  each of the five models' shares.
- Hovering the middle column measured `.site-aligned-row-3` at `rgb(45,
  47, 50)` and left row 7 transparent. Both hovers were measured across all
  eight rows at once: exactly one row carried the highlight in each case,
  and it was the row at the hovered column's index.
- Moving the pointer off the chart returned the highlighted row to `rgba(0,
  0, 0, 0)`.

The captures are kept in the untracked `artifacts/m030-visual/` tree:
`stats-eight-buckets.png` (the page with eight buckets and no pointer),
`stats-hover-newest-column.png` (the pointer on the newest column, with its
tooltip), `stats-hover-newest-row.png` (the same hover, cropped to the
aligned table so the highlighted newest row stands on its own), and
`stats-hover-middle-column.png` (the pointer on the middle column). They are
development artefacts and are not part of this change set; the measurements
they carry are the ones quoted above.

## 5. Invariant review

- **The surface stays unauthenticated, server-rendered, and script-free.** The
  capture counted zero scripts; the content security policy is unchanged at
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`.
- **The metric control carries no query parameter, no fragment, no server-side
  view state, and no stored setting.** Unchanged.
- **The two windows, their labels, their sources, and their bounds are
  unchanged, and the page never sums across them.** Unchanged.
- **The disclosure boundary is unchanged.** No provider, account, cost, byte,
  error text, request identity, or geography reaches the page; the change
  states a bound on models that the page already published.
- **Every class the statistics markup uses keeps its own stylesheet rule, and
  every class the cross-highlight negates against is one the markup
  carries.** Unchanged and still passing.
- **`<rect class="site-chart-seg-{n} site-chart-seg">` keeps the numbered
  class first.** Unchanged; no markup was touched.
- **The forty-four pixel target floor, the visible focus ring, the one-row
  scrolling control at phone width, and zero document overflow survive; the
  reduced-motion guard keeps `transition:none!important` over every new
  rule.** The new selector shares the existing rule block and its existing
  declaration, so the guard already covers it.
- **No literal colour enters the stylesheet.** The new selector binds to the
  palette role the theme already projects.
- **The published series is not widened.** The bound is stated, not removed;
  no model beyond the published bound is revealed.

## 6. Failure and recovery review

There is no new runtime behaviour. The change is one stylesheet selector and
one rendered sentence, evaluated per response from the same sixty-second
cached projection, so no state is written, no lease is taken, and no restart
or generation boundary is crossed.

A failed projection keeps rendering the unavailable note exactly as it does
today. An empty window keeps rendering the empty state in every metric view.
A series whose buckets all carry zero for the selected metric keeps rendering
that metric's empty note; the chart skips those buckets while the table keeps
their rows, and both keep using the bucket's position in the full list, so
the index alignment this milestone repairs is preserved.

The failure that did occur is the one the evidence pass caught. A rule set
that stops one bucket short of what the projection can emit is silent by
nature: the markup emits the eighth column and the eighth row, every class
the markup uses is styled, and every guard that compares class names passes.
The same shape of defect closed M029, where a selector named a class no
element carried. The lesson is recorded here because it is the general risk of
a markup-and-stylesheet interaction, and because the milestone's own guards
are where the next such defect must be caught: the new tooling check proves
the rule set covers every index the projection can emit, derived from the
window constant, and the new Rust target serves the eight-bucket week and
asserts the rule exists.

The recovery was narrow: one selector, one named constant, one sentence, one
new test target, and one new guard. No figure, no label, no window, and no
bound changed.

## 7. Migration and compatibility review

No migration, no configuration change, no stored state, no route change, no
protocol change, and no query parameter. The two windows, their labels, and
every figure they publish are unchanged. An instance upgrading sees the same
figures in a more explorable presentation: the newest day gains the highlight
it should always have had, and the table gains one sentence stating its
coverage.

The published sentences that `rust/tests/public_site.rs` asserts keep their
words. The caption deliberately changed, so the assertion in
`rust/tests/public_site_stats_interaction.rs` was updated in the same
change set, and this record names it here.

`--no-default-features` parity is intact: the change touches no feature
gate, and the no-default check and lint both pass.

## 8. Security review

The public surface stays unauthenticated and server-rendered under
`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`, and the
milestone adds no script, no event handler, no third-party asset, and no font
download. The three gates, the front door, the one declared origin, and the
operator-asset rules are untouched.

The interaction adds no input. The metric control carries no parameter, so
there is nothing to validate, nothing to reject, and nothing an attacker
could vary to widen a read; the read budget, the cache, and the projection
are unchanged, so the cost of a page view is unchanged. Every figure in every
view is already in the response the server sent, so the interaction adds no
browser-side request.

The caption states a bound the page already implies. It names a count of
models and no provider, no account, no cost, and no request identity, so the
disclosure boundary is unchanged; the count is a published property of the
series, not a new fact about the store. The records here are secret-free: the
mock instance's credential is a local dummy and no credential appears in the
committed change set.

## 9. Documentation and operations

- `CHANGELOG.md` — one entry under `[Unreleased]` → `Fixed`, naming the
  two repaired behaviours without a file list.
- `plans/implementation/public-deployment/030-corrective-public-statistics-interaction.md` —
  the plan's status is `implemented`.
- `plans/closure/public-deployment/030-status.md` — this record.
- `plans/subsystems/public-deployment-roadmap.md` — the row 30 status is
  `closed`, and milestone 30's body keeps its class and gains no status
  line.
- `plans/registry.md` — the plan status, the plan index, and the milestone
  evidence.
- A new Rust integration target `rust/tests/public_site_stats_week.rs` and
  the two new checks in
  `tests/tooling/test_public_stats_interaction.py` keep the repair honest.
- No `AGENTS.md`, `architecture/`, or `docs/` change was needed: every
  invariant those documents state stays true, and no documented example
  carries the caption's old wording.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The week projection's window is a literal `-7 days` in its SQL, while the bound the guard derives comes from `PUBLIC_WEEK_WINDOW_SECONDS`. The two must move together. | A change to the SQL alone would widen the window without widening the rule set, and the guard would not see it; a change to the constant alone would make the guard fail loudly. | Any future change to the week window must move the SQL literal, the constant, and the enumerated rule set in the same change. The guard fails on the constant-only change, which is the intended signal. |
| low | The cross-highlight still depends on the `:has()` selector, with no fallback for an engine that supports the stylesheet but not the selector. | A browser without `:has()` shows no cross-highlight, and the panel switch does not follow the checked option. | None. ADR-0028 records the dependence, the plan places the fallback out of scope, and the repair does not change it. Revisit only if an operator reports an affected browser. |
| low | A capture seeded at an offset from `now` measures a shorter week than the one a reader sees, because the window's start moves with the clock. | The eighth date falls out of the window between the seeding and the capture, and the served page carries seven buckets: the defect the capture exists to measure is then not measured at all. | None outstanding. The plan's section 16 now anchors the oldest seeded rollup to the end of the date seven days ago, and the Rust fixture already did so. Any future capture must use the amended recipe. |

Both M029 findings recorded in `plans/closure/public-deployment/029-status.md`
are closed by this milestone and no longer stand.

## 11. Roadmap disposition

Milestone closed; the next dependency may proceed. The public-deployment
roadmap's milestone table gains a row 30 reading `closed`, and milestone
30's body keeps its class and gains no status line.

M029's closure disposition is unchanged and M029's record is not reopened;
the two findings it listed are closed here.

## 12. Registry updates

`plans/registry.md` — the milestone table gains the M030 row with the status
`implemented` and this record as its evidence, matching every other closed
public-deployment milestone; the recently-closed table gains the M030 row with
the disposition `closed` and this record as its evidence; the "most recently
closed" summary counts M030 among the closed milestones; the subsystem's
milestone summary counts M030 among the closed milestones; the subsystem's
activation paragraph gains its closure sentence; and the M030 activation
paragraph gains the sentence recording the closure. The same change set
carries the plan's status flip to `implemented` and the roadmap row to
`closed`.
