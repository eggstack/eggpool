# Public Deployment Milestone 033 — The trailing thirty-day window

Status: implemented

Repository baseline: `545de6c12d38c0552411a561568e17097ab9421c`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-33--the-trailing-thirty-day-window`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md` (accepted; it takes the window ADR-0029 decision 6 deferred, and it qualifies ADR-0024 decisions 1, 4 and 8 and ADR-0028 decisions 2, 3 and 7)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 6 defers the trailing thirty days to a later milestone, and this is that milestone)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (decisions 1, 4 and 8 are the ones this milestone qualifies when it lands)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` (the metric control's shape is this milestone's hardest part)

Primary class: polish

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` - the captured screenshots of
  `https://opencode.ai/data`. `ref_1.png` is the model-data header with the
  top-models chart, whose range control this milestone's window answers;
  `ref_2.png` the new-models section, whose thirty-day launch window is
  the nearest thing the reference publishes at that length; `ref_5.png` the
  methodology table, which states the windows the reference publishes.
- `https://opencode.ai/data` - the live page the captures were taken from.
  It is a client-side application; the reference is a guide for facts and
  layout, never for an interaction model.

## 1. Objective

Publish a third fixed window on the public statistics page: the trailing
thirty days, read from the same aggregate store as the published week, and
stated with the same discipline as the other two — fixed, labelled, and
carrying its own source.

This milestone was the deferred half of the work the operator direction
review asked for, and it waited until the window's panel plumbing, its
control, and its bound were designed rather than improvised.

## 2. Why this milestone is ready

ADR-0029 decision 6 defers the trailing thirty days to a later milestone
under that record, so the decision is taken and the work is named: this
milestone is that later milestone. ADR-0030 takes that window and
qualifies the window control with it, so no further architecture decision
is outstanding, and the hard dependencies (M015, M017, M022, M028) are
closed.

The aggregates a thirty-day window needs are already stored: the rollup
writer keeps a bucket's model, token counters, cache counters, latency
sum and request counts, and M031 and M032 published the model's own
figures over the trailing week. A thirty-day window is the same
projection over a longer fixed span.

What makes this milestone wait is stated in section 2 of the roadmap's
deferred note and repeated here, because a later agent must not discover
it by accident: the cross-highlight's rule set is enumerated by bucket
index, and M030's rule requires the bound to be re-derived from the window
constant rather than copied; a third window needs its own bound, its own
panel, and its own control; and the read budget is charged per refresh,
so a third window makes a refresh cost three bounded indexed reads
instead of two.

## 3. Current implementation evidence

**Two windows are published.** The page publishes a rollup-backed
trailing week and a request-backed trailing day, each under its own
heading and its own source statement. ADR-0024 decision 1 fixed the two,
and ADR-0029 decision 6 keeps them in force until this milestone takes
the third.

**The window constants live in one module.** The week window and the
day window are named constants in `rust/src/public_stats.rs`, and the
published series' model bound is a third named constant beside them
(`PUBLIC_WEEK_WINDOW_SECONDS`, `PUBLIC_WEEK_SERIES_MODEL_LIMIT`). A
thirty-day window belongs beside them.

**The projection is bounded and script-free.** The public statistics
projection is cached per process for sixty seconds under a single-flight
guard, and the page reads no parameter at all: the metric control is a
native radio group over the four metrics the projection already publishes.

**The cross-highlight's bound is enumerated.** The chart-to-table
cross-highlight maps a chart column index to a table row index through an
enumerated rule set, and the tooling guard derives the bound from
`PUBLIC_WEEK_WINDOW_SECONDS` rather than from a second literal. A third
window needs the same derivation over its own constant.

## 4. Invariants that must not regress

- The surface stays unauthenticated, server-rendered, and script-free:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`, no
  script, no event handler, no third-party asset, no web font.
- No window, granularity, bound, or period is caller-controlled: no query
  parameter, no fragment, no server-side view state, and no stored
  setting.
- The published week and the published day keep their own windows, their
  own labels, their own sources, and their own figures; the third window
  is a third labelled window and never a blend.
- The disclosure boundary is unchanged: no provider, no account, no
  member, no cost, no byte count, no error text, and no geography reaches
  the page. Every new query groups by model alone.
- The cache read share keeps its definition and is never called a hit
  rate.
- The metric control stays one native radio group over the same four
  published metrics unless this milestone's own decision says otherwise,
  and the control carries no state.
- The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged, and the additional read is charged against the
  same budget.
- Every class the statistics markup uses keeps its own stylesheet rule,
  and no literal colour enters the stylesheet.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 5. Scope

### In scope

- The third window constant, beside the two that own the published
  windows.
- The aggregate-store queries the thirty-day window needs, bounded and
  grouped by model alone.
- The third window's own heading, its own source statement, and its own
  panel beside the two published windows.
- The control that chooses between the three windows, if a control is the
  right shape — a native radio group over the windows, with the checked
  panel shown by a stylesheet rule, exactly as the metric control works
  today.
- The cross-highlight's rule set for the new window's daily buckets, with
  its bound derived from the new window constant the way M030's guard
  derives the present bound.
- The alignment between the new window's chart and its aligned table.
- Regression evidence in a Rust integration target and the tooling
  guards, plus this plan, the closure record, the roadmap rows, the
  registry rows, and the `CHANGELOG.md` entry.

### Explicitly out of scope

- The preceding-period comparison, which M032 published over the trailing
  week.
- A visitor-chosen period, a free-form date range, a caller-selected
  granularity, and any other state a request can carry.
- The reference guide's other figures — unique users, weekly retention,
  market share by provider or by model author, cost per session, a
  geographic breakdown, benchmark scores, and per-model or comparison
  pages. Each stays out for the reasons ADR-0029 decision 7 records, and
  the roadmap carries each as deferred work with the condition it needs.
- A change to the read budget's limits, the cache's lifetime, or the
  metric control's four metrics.
- A percentile over the thirty-day window. The aggregate store holds a
  sum, and a sum cannot produce a percentile; a percentile would need a
  request-backed scan and the rules that follow from it.

## 6. Required production changes

**Storage and migrations.** None. The aggregate store already holds a
month of buckets.

**Projection and DTOs.** The thirty-day window is the same projection
over a longer fixed span: a window constant beside the other two, the
totals and per-model queries over that span, and the published value that
carries them. The bound on the models a window publishes stays the named
constant the week uses, and the bound on the daily buckets is derived from
the window constant.

**Renderer.** The third window gets its own heading, its own source
statement, and its own panel. The control that chooses between the three
windows is a native radio group with the checked panel shown by a
stylesheet rule, so the page still runs nothing.

**Stylesheet.** The new panel's rules bind to the roles the palette
already projects. The cross-highlight's rule set is extended by the new
window's bucket count, and the tooling guard derives that count from the
new constant rather than from a literal.

**Operator surface.** None. The three windows are code-owned.

**Security and auth.** Every new query groups by model alone and selects
no provider, account, member, cost, byte count, error text, or
geography. The control carries no parameter, so no request can move the
window a visitor sees.

**Documentation and guards.** A tooling guard reads the new window
constant out of the source, derives its bucket count, and requires the
cross-highlight to cover it; a Rust test serves a thirty-day window and
asserts the panel, the control and the aligned table.

## 7. Ordered work packages

### Work package A — The window and its queries

Intent: give the third window its own constant, its own queries, and its
own published value.

Required changes: name the window constant beside the two that own the
published windows; write the bounded queries over that span, grouped by
model alone; map them into the published value the third panel reads.

Acceptance evidence: a unit test proves the constant's span and that no
query accepts a parameter or selects a forbidden column.

### Work package B — The panel and the control

Intent: let a visitor choose between the three windows without a program.

Required changes: render the third window's heading, source statement and
panel; render a native radio group over the three windows; show exactly
the checked panel by a stylesheet rule; keep the control's own figures
and the metric control's four metrics unchanged.

Acceptance evidence: a Rust test proves the control carries three options,
that the checked panel is the only visible one, and that no parameter
reaches the page.

### Work package C — The alignment and its bound

Intent: make the third window's chart and table agree, and keep the
cross-highlight's bound derived rather than copied.

Required changes: extend the cross-highlight's enumerated rule set to the
third window's bucket count; keep the aligned table's rows and the
chart's columns in step; extend the tooling guard so it derives the bound
from the third window constant.

Acceptance evidence: the tooling guard derives the bound from the new
constant and fails against a short rule set; a Rust test serves a
thirty-day window and finds a rule that maps the newest column to the
newest row.

## 8. Failure, cancellation, restart, contention semantics

The window is a read of the same aggregate store as the published week,
over a longer fixed span, and it is bounded by the same model bound. A
failed read of the thirty-day window renders that window's panel with the
page's existing unavailable note, and the two published windows are
unaffected: the page's other figures remain.

A refresh costs one more bounded indexed read than the baseline, so a
visitor's refresh is charged against the same per-peer read budget that
already covers the published windows. Nothing is written, so restart,
cancellation, and contention need no handling.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no route, and no
query parameter. An instance upgrading sees a third labelled window
beside the two it already publishes, with its own figures and its own
source statement; the two published windows are unchanged, and an
instance whose rollups are empty renders all three as empty.

The published Rust types gain the third window's value; the crate is not
published as a library API and the only consumer is this repository.

## 10. Required tests

- A new Rust integration target for the thirty-day window: the control
  carries three options, the checked panel is the visible one, the
  chart-aligned table covers the window's buckets, and the newest bucket's
  column highlights its own row.
- `rust/src/public_stats.rs` unit tests: the new window's constant is the
  span it names, and its queries accept no parameter and carry no
  forbidden column.
- `tests/tooling/test_public_stats_interaction.py`: the cross-highlight's
  bound is derived from the window constants, and every class the third
  panel's markup uses is styled.
- The existing public-site and statistics suites unchanged.

All Rust targets run serial (`--test-threads=1`).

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

## 12. Documentation updates

- `CHANGELOG.md` under Added, describing the third window.
- The public-deployment roadmap's milestone 33 body and its status row.
- The registry's dependency-ready table, its subsystem row, and a
  paragraph recording the milestone's registration.
- The closure record under `plans/closure/public-deployment/`, when the
  milestone lands.

## 13. Acceptance criteria

- The page publishes a third labelled window, the trailing thirty days,
  with its own figures and its own source statement.
- The three windows are chosen with a native radio group that carries no
  parameter and no state, and exactly the checked panel is on screen.
- The thirty-day window's chart and its aligned table agree, and the
  cross-highlight covers every bucket the window can produce, with the
  bound derived from the window constant.
- Every new query groups by model alone, and the disclosure boundary is
  unchanged.
- The surface stays script-free and the content security policy is
  unchanged.
- The read budget, the cache, and the metric control's four metrics are
  unchanged.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 14. Stop conditions

Stop and report rather than improvise when: the third window would need a
caller-controlled period or a stored setting; the window's control would
need a program or a server-side view state; the cross-highlight's bound
cannot be derived from the window constant; a percentile over the window
would be needed; a new query would have to select a provider, account, or
member dimension; the read budget could not absorb the additional read;
a migration would be needed; or repo evidence contradicts a canonical
invariant.

## 15. Closure evidence required

- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the third window, its control, and its
  aligned table, captured live against a rebuilt instance.
- The evidence that the cross-highlight's bound is derived from the
  window constant.
- The evidence that the disclosure boundary, the script-free surface, and
  the read budget are unchanged.
- Any deviation from this plan's letter, with the reason.

## 16. Handoff notes

- This milestone is implemented and closed. It was the deferred half of the
  work the operator direction review asked for, and it waited because the
  panel plumbing, the control, and the bucket bound were the riskiest part
  of that work and were cheaper to design than to patch.
- The reference's per-model and comparison pages, its geographic
  breakdown, and its benchmark scores stay out of this milestone; each is
  recorded as deferred work in the public-deployment roadmap with the
  condition it needs.
- The public statistics projection is cached per process for sixty
  seconds and is not keyed by database, so a test that needs a different
  fixture needs its own test binary.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
