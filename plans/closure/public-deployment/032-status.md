# Public Deployment Milestone 032 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/032-a-fixed-preceding-period-and-the-change-against-it.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-32--a-fixed-preceding-period-and-the-change-against-it`

Repository baseline reviewed: `545de6c12d38c0552411a561568e17097ab9421c` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `496f6488` — the M032 change against the preceding period: the preceding-period query and its mapping, the published model's preceding-period token count and its change, the change figure on the leaderboard card and in the per-model rows, the definition of the change in the methodology block, the unit tests, the Rust integration target's change assertions, the `CHANGELOG.md` entry, the API reference, the deployment guide, this closure record, the roadmap row, and the registry rows. The change set was created from `545de6c1` on branch `feat/routing-exposure-provider-family-correction` and it shares a worktree with the Routing Policy and Request Admission change sets, which are separate and untouched by this record. The untracked `artifacts/` tree and `mock.pid` are development artefacts and are not part of this change set.

## 1. Executive finding

A reader can now tell whether a model is growing or shrinking.

The comparison is one further bounded indexed read of the aggregate store
the published week already comes from, over the seven days that end where
the published week begins. The window is written into the query: it is not
a parameter, so no request can move it, and no visitor chooses it. The
read is joined to the same twenty-five-model set the published rows carry,
so a model is compared against its own figure in the same bounded set
rather than against a model the published rows omit. The query groups by
model alone, so the comparison introduces no provider, account, or member
dimension.

The change is the difference of two token counts over the earlier count,
rounded to one decimal place, and it is absent when the earlier period
holds nothing to compare against. A model that was not serving traffic a
week ago has no change to report, and the page says so with an em dash
rather than a percentage of zero - a percentage of zero would tell a reader
that a new model was flat.

The figure reaches the reader twice: on the leaderboard card, where the
sign carries the direction, and in the per-model rows, beside the model's
tokens. The methodology block states where the comparison comes from, that
it is the same seven-day window one period earlier, that the aggregates are
flushed periodically so the newest period is the less complete of the two,
and that a model with no earlier traffic has no change to report.

Nothing else moved. The two published windows, their labels, their
sources, the metric control, the read budget's limits, the cache, and the
disclosure boundary are exactly as M031 left them, and no third window is
published. No migration, no configuration leaf, no stored state, no route,
and no query parameter.

The live capture is the decisive evidence, because it is the only one that
could have failed silently. On the served page the busiest model carried
+25.0%, the second +33.3%, and the third an em dash - the model whose
preceding period holds no traffic at all - with the card's own tokens
beside it and the same figures in the rows below.

M032 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Each published model carries the change in its token volume against the seven-day window one period earlier. | `rust/tests/public_site_stats_leaderboard.rs::the_leaderboard_publishes_the_change_against_the_preceding_week`; the live capture | pass | The target asserts the markup carries "+25.0%" and "+33.3%" for the two models that have an earlier period; the capture read the same two figures on the cards and in the rows. |
| A model with no traffic in the preceding period carries no change rather than a percentage of zero. | `rust/tests/public_site_stats_leaderboard.rs::the_leaderboard_publishes_the_change_against_the_preceding_week`; `rust/src/public_stats.rs` unit tests; the live capture | pass | The target asserts the em dash for the third model; the unit test pins `change_pct(100, 0)` and `change_pct(0, 0)` to `None`; the capture read an em dash on the third card. |
| The comparison period is fixed, parameter-free, and bounded by the same model set the rows carry. | `rust/src/public_stats.rs::the_preceding_period_is_a_fixed_window_beside_the_published_one`; the live capture | pass | The unit test reads the query out of the source and requires the fourteen-day and seven-day bounds, requires that the query carries no "?" parameter, and requires its `LIMIT 25` to equal the named constant the published rows' bound comes from. |
| The sign carries the direction. | `rust/src/server/public_site.rs::render_change`; the live capture | pass | A positive change renders with a leading plus and a negative change with its own sign; the capture read "+25.0%" and "+33.3%". |
| The comparison stays inside the disclosure boundary. | `rust/src/db/repositories.rs`; the live capture | pass | The query selects two token sums and groups by model alone; the capture searched the rendered document for the fixture's provider, account, key, and column names and found none. |
| The surface stays script-free and the content security policy is unchanged. | the live capture; `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_carries_no_program_and_no_remote_asset` | pass | The capture counted `document.scripts.length == 0` and read the unchanged policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. |
| The two published windows, their labels, their sources, the metric control, the read budget's limits, the cache, and the disclosure boundary are otherwise unchanged. | `tests/tooling/test_public_stats_windows.py`; `tests/tooling/test_public_stats_disclosure.py`; the live capture | pass | No third window is published; the capture found the four-option metric control and the day's own figures unchanged. |
| The document overflow is zero at every width. | the live capture at 320, 360, 390, 768, and 1440 CSS pixels | pass | Overflow was zero at all five widths. |
| The existing public-site and statistics suites keep passing unchanged. | `cargo test --manifest-path rust/Cargo.toml --test public_site --test public_site_stats_interaction --test public_site_stats_week -- --test-threads=1`; the full workspace suite | pass | 63, 9, and 2 tests passed respectively, and the full serial workspace suite passed. |
| No migration, configuration leaf, stored state, route, query parameter, or published window changed. | the change set itself | pass | The production change set is three Rust files: one query, one mapping, one renderer helper. |

## 3. Production implementation evidence

**The query (`rust/src/db/repositories.rs`).**
`PUBLIC_WEEK_PREVIOUS_MODELS_SQL` selects the published models' input and
output tokens over `datetime('now', '-14 days')` to
`datetime('now', '-7 days')`, joined to the same `LIMIT 25` set the
published week uses. It accepts no parameter, and it groups by model
alone. The comment above it states the two properties that matter: it is
bounded by the same busiest-model set the published rows carry, so a model
is compared against its own figure in the same bounded set, and the window
is fixed, so no request can move it.

**The mapping (`rust/src/db/repositories.rs`, `rust/src/public_stats.rs`).**
The earlier period's token counts are collected into a lookup keyed by
model, and each published model takes its earlier token total and the
change against its own. The change is computed by `change_pct`, which
returns `None` when the earlier count is not positive and otherwise rounds
the difference to one decimal place.

**The renderer (`rust/src/server/public_site.rs`).** `render_change`
renders the figure with its sign, and an em dash where there is none. It
is rendered on the leaderboard card and in the per-model rows, and the
methodology block defines it.

**The regression evidence.** Two unit tests in `rust/src/public_stats.rs`
pin the change at every denominator and the preceding period's window,
parameter-free shape, and model bound. The new Rust integration target
asserts the change figures and the em dash in the served markup, and the
tooling guard that proves the methodology defines every published figure
covers the change's definition.

### Deviations from the plan's letter

None. The plan's sections 6 and 7 describe the query, the change figure,
and the renderer as they landed, and no acceptance criterion or invariant
moved.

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

cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week -- --test-threads=1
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
  --test-threads=1` ran 113 test binaries and reported 1734 passed, 0 failed,
  and 2 ignored.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_leaderboard -- --test-threads=1` reported 5 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site --
  --test-threads=1` reported 63 passed.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_interaction -- --test-threads=1` reported 9 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week
  -- --test-threads=1` reported 2 passed.
- `cargo test --manifest-path rust/Cargo.toml --lib -- public_stats
  --test-threads=1` reported 10 passed, of which the two this milestone added
  are `the_change_against_a_preceding_period_is_defined_at_every_denominator`
  and `the_preceding_period_is_a_fixed_window_beside_the_published_one`.
- `uv run ruff format --check scripts/ tests/tooling/` reported 93 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` reported that all checks
  passed.
- `uv run pyright scripts/` reported 0 errors, 0 warnings, and 0
  informations.
- `uv run pytest tests/tooling/ -q --tb=short` reported 410 passed and 1
  skipped.
- `uv run python scripts/validate_release_docs.py` reported `status: pass`
  over seven checked documents.

The live capture, against a rebuilt instance seeded with a three-model week
and the period before it, read the change on the leaderboard's three cards and
in the three rows beneath them: +25.0% for the model whose week carried 1,500
tokens against 1,200 in the preceding window, +33.3% for the model whose week
carried 600 tokens against 450, and an em dash for the model whose preceding
window holds no traffic at all. The page's note stated the period it compares
against, the methodology block carried the figure's definition, the content
security policy was unchanged, the document carried zero scripts and zero
external assets, and the document overflow was zero at 320, 360, 390, 768 and
1440 CSS pixels.

No defect was found by the evidence pass for this milestone. The two defects
the pass found — the per-model table's squeezed columns and the leaderboard's
monospace figures — belong to M031, which fixed them and records them in
`plans/closure/public-deployment/031-status.md`.

## 5. Invariant review

- **The comparison is a fixed period.** The query accepts no parameter, its
  window is written into it, and the page states the period it compares
  against. The unit test pins the window and the absence of a parameter.
- **The two published windows, their labels, their sources, and their bounds
  are unchanged, and the comparison is a figure of the published week rather
  than a third published window.** The week still reads `usage_rollups`,
  the day still reads `requests` and keeps its p50 and p99, and no window
  is added.
- **The disclosure boundary is unchanged.** The comparison query groups by
  model alone and selects two token sums; the capture found no
  operator-identifying term in the rendered document.
- **A model with no traffic in the preceding period shows no change, never a
  percentage of zero.** The unit test pins the absent figure, and the
  capture read the em dash.
- **The metric control stays one native radio group over the same four
  published metrics.** The capture found four radio options; the change is
  a per-model row, not a fifth chart metric.
- **The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged.** The comparison adds one bounded indexed read of
  the same store, charged against the same budget.
- **The surface stays unauthenticated, server-rendered, and script-free.**
  The capture counted zero scripts and read the unchanged content security
  policy.
- **No migration, configuration leaf, stored state, route, or query parameter
  is added.** The change set adds none.

## 6. Failure and recovery review

The comparison is a read of the same aggregate store as the published
window, in the same read path, bounded by the same window and the same
model bound. A failed read of the earlier period renders the page without
a change rather than without the page: the published window's figures
remain, and the change is absent for every model. No partial comparison is
published, because the change is computed per model from one lookup.

Nothing is written, so duplicate delivery, cancellation races, stale
generations, and restart reconciliation do not apply. Contention is bounded
by the read budget and the single-flight cache, both unchanged.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no route, and no
query parameter. The published Rust struct `PublicWeekModel` gains two
fields; the crate is not published as a library API and the only consumer
is this repository, so the change is additive in practice.

An instance whose rollups are empty renders the same empty week it renders
today, and an instance whose models have no earlier traffic renders the
same figures it rendered before this milestone, with no change figure beside
them.

## 8. Security review

Auth enforcement is unchanged: the public surface keeps its existing gates,
and nothing here adds a path. The comparison stays inside the disclosure
boundary, and it accepts no parameter, so no request can widen it or move
the period it compares against.

No secret, prompt, raw body, or cache key enters the projection, the
renderer, or the page, and the diagnostics stay secret-free.

The DoS bound is unchanged apart from the one further bounded indexed read
the comparison costs per refresh, which is charged against the same
per-peer read budget.

## 9. Documentation and operations

- `CHANGELOG.md` under Added: the change against the preceding week.
- `docs/api-reference.md`: the public statistics section states the
  comparison, its fixed period, and that it is a figure of the published
  week rather than a third window.
- `docs/deployment.md`: the public surface section states that each model
  carries the change in its token volume.
- `architecture/overview.md`: the public deployment surface row names the
  statistics renderer's parts.
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`:
  the accepted record this milestone implements, its decision 5.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 32's body and
  its status row, and the deferred-work note the body carries.
- `plans/registry.md`: the dependency-ready table, the recently-closed
  table, the subsystem row, and the registration paragraph.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The trailing thirty-day window is not published, and no visitor-chosen period or granularity exists. | The page publishes two windows; the comparison is a figure of the published week. | M033 is registered for the trailing thirty-day window, and the roadmap's milestone 32 body records the granularity control as deferred work needing a decision of its own. |
| low | The change compares two trailing windows whose newest minutes lag, because the aggregates are flushed periodically. | The figure is a direction rather than an exact number. | None required. The page states the flush cadence in the methodology block and in its freshness line. |

Neither finding is a defect in this milestone: both are the deferrals
ADR-0029 decision 6 records.

## 11. Roadmap disposition

Milestone 32 is closed and the next dependency may proceed. M033, the
trailing thirty-day window, is registered and unimplemented, and the
deferred facts of the reference guide are recorded in the roadmap's
milestone 32 body with the condition each needs.

## 12. Registry updates

The registry's dependency-ready table gains a row for M032 with the status
`implemented`, its recently-closed table gains a row naming the closure,
the public-deployment subsystem row counts M032 among the closed
milestones and names ADR-0029, and the registration paragraph records the
milestone's registration and its closure. All of it is applied in the same
commit as this record.
