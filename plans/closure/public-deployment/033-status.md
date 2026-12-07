# Public Deployment Milestone 033 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/033-the-trailing-thirty-day-window.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-33--the-trailing-thirty-day-window`

Repository baseline reviewed: `6dcbbb86` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- The M033 implementation change set: ADR-0030, the third window's constant, its three aggregate-store queries and their mapping, the window control and the three panels, the stylesheet's window rules and the month's derived cross-highlight, the new Rust integration target, the tooling guards, the documentation, this closure record, the roadmap rows, and the registry rows. The change set was created from `6dcbbb86` on branch `feat/routing-exposure-provider-family-correction`; the implementing commit is named in the follow-up commit that records it, as the M031 and M032 records were. The untracked `artifacts/` tree and `mock.pid` are development artefacts and are not part of this change set.

## 1. Executive finding

A reader can now choose between three fixed windows without a program.

The trailing thirty days is a third labelled window, read from the same
aggregate store as the published week, over a fixed span written into the
query rather than carried by a parameter, grouped by model alone, and
bounded by the same busiest-model set the other windows' rows carry. It is
the window ADR-0029 decision 6 deferred, and ADR-0030 takes it.

The control that chooses between the three windows is one native radio
group named `site-stats-window`, with one option per window and a bound
label each. The stylesheet shows exactly the checked panel, and the week is
the view on screen by default, so the page stays one page instead of
becoming three. The control is the same mechanism the metric control
already used: it is markup and a stylesheet, so the surface still runs
nothing, still loads nothing, and still carries no third-party asset.

The three windows keep their own shapes. The week keeps its metric control
over the four metrics it already published and its change against the
preceding week. The day keeps its hourly chart and its p50 and p99. The
month publishes its own totals, its own daily requests chart with the
aligned table beside it, and its own per-model rows, and it publishes no
change column, because the change belongs to the published week. No figure
is presented without the window it belongs to, and the page never sums
across the three.

Nothing else moved. The read budget's limits, the sixty-second single-
flight cache, the metric control's four metrics, the disclosure boundary,
the content security policy, the stored statistics setting, and the route
set are exactly as M032 left them. No migration, no configuration leaf, no
stored state, no route, and no query parameter.

The live capture is the decisive evidence, because it is the only one that
could have failed silently. On the served page the window control offered
exactly three options with the week checked, only the week's panel was on
screen before the choice, only the month's panel was on screen after the
month was chosen, and the same held at phone width. The month published its
own figures - 1,850 requests across 3 models with 67 errors over the
trailing thirty days - against the week's 1,000 requests and 37 errors, and
its five daily buckets appeared both as chart columns and as table rows.

M033 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The page publishes a third labelled window, the trailing thirty days, with its own figures and its own source statement. | `rust/tests/public_site_stats_window.rs`; the live capture | pass | The target asserts the month's own heading, summary, and traffic chart; the capture read "Over the trailing 30 days this instance served 1,850 requests across 3 models, with 67 errors." beside the week's "1,000 requests ... 37 errors". |
| The three windows are chosen with one native radio group that carries no parameter and no state. | `rust/tests/public_site_stats_window.rs::the_control_offers_the_three_windows_and_checks_the_week`; `tests/tooling/test_public_stats_interaction.py::test_the_window_control_is_a_native_radio_group_over_three_windows`; the live capture | pass | The capture read one group named `site-stats-window` with three options - day, week, month - each with a bound label, the week checked, an empty query string, and no fragment. |
| Exactly the checked panel is on screen. | `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_shows_exactly_the_checked_window`; the live capture | pass | The capture measured the computed display of all three panels before and after each choice at 1440 and 390 CSS pixels: exactly one was on screen every time. |
| The week keeps the metric control over its four published metrics, and the day keeps its own chart and its percentiles. | `rust/tests/public_site_stats_interaction.rs`; the live capture | pass | The capture counted three window radios and four metric radios; the metric control remains inside the week panel. |
| The month's chart and its aligned table agree, and every published figure is also text. | `rust/tests/public_site_stats_window.rs::the_months_chart_and_table_agree_and_carry_the_figures_as_text`; the live capture | pass | The capture found five chart columns and five table rows for the same buckets, each column carrying a spoken label with its figures. |
| The cross-highlight covers every bucket the month can produce, with the bound derived from the window constant. | `rust/tests/public_site_stats_window.rs::the_cross_highlight_covers_every_bucket_the_month_can_produce`; `tests/tooling/test_public_stats_interaction.py::test_the_cross_highlight_covers_every_bucket_the_month_can_produce`; the live capture | pass | The bound is thirty-one buckets, derived from the month constant rather than written down; the capture measured the newest column's hover on the month's own fifth row and not on its neighbour. |
| Every new query groups by model alone, and the disclosure boundary is unchanged. | `rust/src/public_stats.rs` unit tests; the live capture | pass | The unit test reads the three queries out of the source and requires the absence of every forbidden column; the capture searched the rendered document for the fixture's provider, account, key, and column names and found none. |
| The surface stays script-free and the content security policy is unchanged. | the live capture; `tests/tooling/test_public_stats_interaction.py` | pass | The capture counted `document.scripts.length == 0` and read the unchanged policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. |
| The read budget, the cache, and the metric control's four metrics are unchanged. | the change set itself; the live capture | pass | No budget limit, cache lifetime, or metric changed; the capture found three window radios and four metric radios. |
| No migration, configuration leaf, stored state, route, or query parameter is added. | the change set itself; the live capture | pass | The production change set is three Rust files plus one new test binary; the capture read an empty query string. |
| The document overflow is zero at every width. | the live capture at 320, 360, 390, 768, and 1440 CSS pixels | pass | Overflow was zero at all five widths. |
| The existing public-site and statistics suites keep passing unchanged. | the full serial workspace suite; the tooling suite | pass | The workspace suite and the tooling suite are reported in section 4. |

## 3. Production implementation evidence

**The window constant (`rust/src/public_stats.rs`).**
`PUBLIC_MONTH_WINDOW_SECONDS` is 30 * 24 * 60 * 60, beside
`PUBLIC_WEEK_WINDOW_SECONDS` and the day's own constant, and the published
types are parallel to the week's: `PublicMonth`, `PublicMonthTotals`,
`PublicMonthModel`, and `PublicMonthDay`. The month is a third field on
the published projection.

**The queries (`rust/src/db/repositories.rs`).**
`PUBLIC_MONTH_TOTALS_SQL`, `PUBLIC_MONTH_MODELS_SQL`, and
`PUBLIC_MONTH_SERIES_SQL` each read `usage_rollups` over
`datetime('now', '-30 days')`. They accept no parameter, and they group by
model alone. The per-model query is bounded by the same `LIMIT 25` the
published rows carry. A unit test reads the three statements out of the
source and requires the thirty-day bound, the absence of a parameter, the
absence of every forbidden column, and the model bound.

**The mapping (`rust/src/db/repositories.rs`, `rust/src/public_stats.rs`).**
The three statements are mapped into the published month's totals, its
per-model rows, and its daily series, and the projection carries the
month beside the week and the day.

**The renderer (`rust/src/server/public_site.rs`).**
`render_stats` now renders the freshness line, the window control, and
three panels: `render_week_window`, `render_day_window`, and
`render_month_window`. The control is `render_window_control`: one radio
group with three options and the week checked. The month has its own
summary, its own metrics, its own traffic chart with the aligned table
beside it (`render_month_traffic`, `month_series`), and its own per-model
rows (`render_month_models`) with no change column.

**The stylesheet (`rust/src/public_site.rs`).**
The window control and its options carry their own rules, the panels are
hidden by default, and three `:has(...:checked)` rules show exactly the
checked one. The month's cross-highlight rules are scoped to
`.site-window-panel-month` and enumerate buckets zero through thirty - the
bound the month can produce - without touching the week's own rule set.

**The regression evidence.**
The new Rust integration target `rust/tests/public_site_stats_window.rs`
serves the page over a three-model month and asserts the control, the
month's own figures, the chart and table agreement, the cross-highlight's
bound, and the absence of any operator-identifying fact. The tooling
guards cover the control's shape, the stylesheet's exactly-one-panel rule,
and the derived bound.

### Deviations from the plan's letter

1. **The month's cost is three bounded reads, not one.** The plan's section
   8 estimated that a refresh costs "one more bounded indexed read" per
   window. The implementation reads the month three times - its totals, its
   per-model rows, and its daily series - because a window with a chart
   needs its own series the way the week does. The per-peer budget counts
   page views rather than statements, so the budget's accounting is
   unchanged, but the plan's cost estimate was low and the true cost is
   recorded here.
2. **The plan named two queries for the month and three were written.** The
   third is the daily series the month's chart and aligned table read.
3. **The control's shape was adjudicated in ADR-0030, not in the plan.** The
   plan's section 5 left the shape open ("if a control is the right shape").
   ADR-0030 chose Option A: one native radio group over the three windows,
   exactly the checked panel on screen. The plan's acceptance criteria are
   met as written.
4. **The metric control stays inside the week panel.** The plan kept the
   metric control over the four published metrics; ADR-0030 decision 4
   places it in the week panel, where ADR-0028 put it, and gives the month
   a request-count chart instead of a second metric control.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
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
  --test-threads=1` ran 114 test binaries and reported 1,741 passed, 0 failed,
  and 2 ignored.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_window -- --test-threads=1` reported 5 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week
  -- --test-threads=1` reported 2 passed.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_interaction -- --test-threads=1` reported 9 passed.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_leaderboard -- --test-threads=1` reported 5 passed.
- `uv run ruff format --check scripts/ tests/tooling/` reported 93 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` reported that all checks
  passed.
- `uv run pyright scripts/` reported 0 errors, 0 warnings, and 0
  informations.
- `uv run pytest tests/tooling/ -q --tb=short` reported 413 passed and 1
  skipped.
- `uv run python scripts/validate_release_docs.py` reported `status: pass`.

The live capture, against a rebuilt instance seeded with a five-bucket
month and a two-bucket week over three models, read the window control as
one group of three options - "Last 24 hours", "Last 7 days", "Last 30
days" - with the week checked, and the only panel on screen was the
checked one before and after every choice, at 1440 and at 390 CSS pixels.
The month published 1,850 requests across 3 models with 67 errors, 4,060
input tokens, 2,030 output tokens, 390 cache reads, a cache read share of
8.8%, and 11.44 tokens per second; its five daily buckets (11-14 through
12-05) appeared as five chart columns and as five table rows with the same
figures as text; its per-model rows read 1,250 / 4,500 / 67.6% for the
busiest model, 450 / 1,350 / 24.3% for the second, and 150 / 240 / 8.1%
for the third, with no change column. Hovering the month's newest column
emphasised its own fifth row and not its neighbour. The page's own content
security policy was unchanged, the document carried zero scripts and no
external asset other than its own same-origin canonical link, the rendered
document contained none of the fixture's provider, account, key, or column
names, and the document overflow was zero at 320, 360, 390, 768 and 1440
CSS pixels.

## 5. Invariant review

- **The surface stays unauthenticated, server-rendered, and script-free.**
  The capture counted zero scripts and read the unchanged content security
  policy.
- **No window, granularity, bound, or period is caller-controlled.** The
  control carries no query parameter, no fragment, no server-side view
  state, and no stored setting; the capture read an empty query string, and
  the three queries carry no parameter at all.
- **The three windows keep their own windows, labels, sources, and figures,
  and the page never blends them.** The month and the week are read from
  the aggregate store over their own spans, the day keeps its percentiles,
  and the capture read each window's own summary sentence.
- **The disclosure boundary is unchanged.** Every new query groups by model
  alone and selects no provider, account, member, cost, byte count, error
  text, or geography; the capture found no operator-identifying term in the
  rendered document.
- **The cache read share keeps its definition and is never called a hit
  rate.** The month publishes the share as 8.8% over its own counters.
- **The metric control stays one native radio group over the same four
  published metrics.** The capture counted four metric radios beside the
  three window radios.
- **The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged.** The additional reads are bounded and indexed
  and are charged against the same per-peer budget, which counts page views
  rather than statements.
- **Every class the statistics markup uses keeps its own stylesheet rule,
  and no literal colour enters the stylesheet.** The window control, its
  options, and the panels each carry their own rules, bound to the roles
  the palette already projects.
- **No migration, configuration leaf, stored state, route, or query
  parameter is added.** The change set adds none.

## 6. Failure and recovery review

The month is three reads of the same aggregate store as the published week,
in the same read path, over a fixed span and the same model bound. A failed
read of the month leaves the day and the week untouched, so a broken month
degrades one window rather than the page: the projection carries the
failure and the renderer renders the panel's empty state.

Nothing is written, so duplicate delivery, idempotency, cancellation races,
stale generations and leases, restart reconciliation, and partial
persistence do not apply. Contention is bounded by the read budget and the
single-flight cache, both unchanged.

A browser that ignores the stylesheet shows all three panels rather than
one. That is the same degradation ADR-0028 already accepts for the metric
control, and every figure in every window is still in the response.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no route, and no
query parameter. An instance upgrading sees a third labelled window beside
the two it already publishes, with its own figures and its own source
statement, and a control that chooses between the three; the two published
windows keep their figures, their labels, and their sources. An instance
whose rollups are empty renders an empty week and an empty month and keeps
the day.

The published Rust types gain the month's value and the projection gains
the month's field; the crate is not published as a library API and the only
consumer is this repository, so the change is additive in practice.

## 8. Security review

Auth enforcement is unchanged: the public surface keeps its existing gates
and nothing here adds a path. The month's queries group by model alone and
select no operator-identifying dimension, so the disclosure boundary is
unchanged. The control carries no parameter, so there is nothing to
validate, nothing to reject, and nothing an attacker could vary to widen a
read or move a window's span.

No secret, prompt, raw body, or cache key enters the projection, the
renderer, or the page, and the diagnostics stay secret-free. The capture
searched the rendered document for the fixture's provider, account, key,
and column names and found none of them.

The DoS bound is unchanged apart from the three further bounded indexed
reads the month costs per refresh, which are charged against the same
per-peer read budget.

## 9. Documentation and operations

- `CHANGELOG.md` under Added: the third window.
- `docs/api-reference.md`: the public statistics section states the three
  windows, the window control, and that no window is caller-controlled.
- `docs/deployment.md`: the public site section states the three windows
  and the control.
- `architecture/overview.md`: the public deployment surface row names the
  window radio group and the panels it switches.
- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md`:
  the accepted record this milestone implements.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 33's body and
  its status row, and the deferred-work note the body carries.
- `plans/registry.md`: the dependency-ready table, the recently-closed
  table, the subsystem row, and the registration paragraph.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The reference guide's remaining facts - unique users, weekly retention, market share by provider or by model author, cost per session, a geographic breakdown, benchmark scores, and per-model or comparison pages - are still not published. | The page publishes the facts the instance's stores already hold and no other. | None for this milestone. Each stays deferred with the condition it needs recorded in the public-deployment roadmap's milestone 32 body. |
| low | The month carries no percentile. | A reader cannot see the month's time-to-first-token distribution. | None possible without a request-backed scan of thirty days and the rules that follow from it. The day keeps its p50 and p99. |
| low | The response carries all three windows, so it is larger than the one the page served before. | A refresh moves more markup than it did. | None. ADR-0030 records this as a negative consequence of the chosen option. |
| low | The tooling suite's installer-harness case sits within about a second of the harness's own thirty-second subprocess budget on this host. | The case failed once during this pass, on a host that was running another cargo build, and passed in the final run when the host was quiet. | None for this milestone. No file under `scripts/` changed; the case takes 29.0 seconds in isolation, and the failure was the harness's timeout rather than a defect in what it asserts. |

None of the findings is a defect in this milestone. The first three are the
deferrals ADR-0030 records; the fourth is a host-speed artefact of a
harness this milestone does not touch, and that case passed in the final
run of the tooling suite.

## 11. Roadmap disposition

Milestone 33 is closed and the next dependency may proceed. No successor is
registered. The reference guide's remaining facts stay deferred, each with
the condition it needs recorded in the public-deployment roadmap.

## 12. Registry updates

The registry's dependency-ready table gains a row for M033 with the status
`implemented`, its recently-closed table gains a row naming the closure,
the public-deployment subsystem row counts M033 among the closed milestones
and names ADR-0030, and the registration paragraph records the milestone's
implementation and its closure. All of it is applied in the same commit as
this record.
