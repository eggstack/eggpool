# Public Deployment Milestone 032 — A fixed preceding period and the change against it

Status: implemented

Repository baseline: `545de6c12d38c0552411a561568e17097ab9421c`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-32--a-fixed-preceding-period-and-the-change-against-it`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 5 is this milestone's work, and decision 6 defers the trailing thirty-day window to M033)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (decision 1's published window set is qualified by ADR-0029; decision 8's bar on a caller-controlled parameter stands)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` (the metric control still chooses between the same four published metrics; the change figure is a per-model row, not a fifth chart metric)

Primary class: polish

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` - the captured screenshots of
  `https://opencode.ai/data` this milestone's figure was read from.
  `ref_1.png` is the model-data header with the top-models chart and the
  leaderboard grid, whose per-model percentage change this milestone's
  change column answers; `ref_5.png` the methodology table whose change
  definition this milestone's methodology row answers.
- `https://opencode.ai/data` - the live page the captures were taken from.
  It is a client-side application; the reference is a guide for facts and
  layout, never for an interaction model.

## 1. Objective

Publish, for every model of the published week, the change in its token
volume against the same seven-day window one period earlier, so a reader
can tell whether a model is growing or shrinking without reading two
windows side by side.

The comparison period is fixed: the seven days that end where the
published week begins. No request can move it, no visitor chooses it, and
no figure appears without the window it belongs to.

## 2. Why this milestone is ready

The figures this milestone compares are already stored and already
published: the rollup store carries each model's input and output tokens
per bucket, and M031 published each model's token total.

The comparison itself was the one question the projection alone could not
answer, because a change needs a period beside the published one while
ADR-0024 decision 1 publishes two labelled windows and decision 8 forbids a
new parameter and a new state. ADR-0029 is accepted and settles it:
decision 5 makes the comparison a fixed period read from the same
aggregate store, and decision 6 keeps the two published windows in force
for now.

The hard dependencies (M015, M017, M022, M028) are closed, M029 and M030
are closed, and M031 — which published the token totals this milestone
compares — is implemented in the same change set.

## 3. Current implementation evidence

**The published model carried no comparison.** At baseline
`PublicWeekModel` carried the model's requests, their share of the week,
its errors, its input tokens and its output tokens, and nothing that
described an earlier period. The projection read the window the page
publishes and no other.

**The aggregate store holds the earlier period.** The rollup writer
records each bucket's model, token counters and window bounds, so the
seven days before the published week are already in the same table. The
store was never read for them.

**A model with no earlier traffic has no change to report.** That is the
boundary the figure has to state: a percentage against nothing is not a
percentage of zero, and publishing one would tell a reader that a model
was flat when it was in fact new.

**The aggregates are flushed periodically.** The published week is the
trailing seven days of a table that is written in batches, so the newest
minutes of the published window lag. The comparison's newest period is
therefore the less complete of the two, which is why ADR-0029 decision 5
keeps the page's existing statement that the newest minutes can lag.

## 4. Invariants that must not regress

- The surface stays unauthenticated, server-rendered, and script-free:
  `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`, no
  script, no event handler, no third-party asset, no web font.
- The comparison is a fixed period: the query accepts no parameter, no
  request can move it, and the page states the period it compares against.
- The two published windows, their labels, their sources, and their
  bounds are unchanged, and the comparison is a figure of the published
  week rather than a third published window.
- The disclosure boundary is unchanged: no provider, no account, no
  member, no cost, no byte count, no error text, and no geography reaches
  the page. The comparison query groups by model alone.
- A model with no traffic in the preceding period shows no change, never a
  percentage of zero.
- The metric control stays one native radio group over the same four
  published metrics, carrying no query parameter, no fragment, no
  server-side view state, and no stored setting.
- The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged; the comparison adds one bounded indexed read per
  refresh and no other cost.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 5. Scope

### In scope

- The query that reads the aggregate store over the seven-day window one
  period earlier, bounded by the same busiest-model set the published rows
  carry, grouped by model alone, and accepting no parameter.
- The published model's tokens in that preceding window, and the change
  against the published week.
- The change figure on the leaderboard card and in the per-model table.
- The definition of the change in the methodology block.
- Regression evidence in the Rust integration target, the unit tests, and
  the tooling guard, plus this plan, the closure record, the roadmap
  rows, the registry rows, and the `CHANGELOG.md` entry.

### Explicitly out of scope

- The trailing thirty-day window, which ADR-0029 decision 6 defers to
  M033 and which is registered and unimplemented.
- A visitor-chosen period, a granularity control, or any other
  caller-controlled state.
- Any change to the two published windows, their labels, or their
  sources.
- Percentiles, a median, a distribution, or any figure a sum cannot
  produce.
- A session, a member, a provider, a cost, or a geography figure.
- A change to the metric control, the chart, the aligned table, or the
  cross-highlight.

## 6. Required production changes

**Storage and migrations.** None. The aggregate store already holds the
preceding period.

**Projection and DTOs.** A second bounded indexed read selects each
published model's input and output tokens over the seven days that end
where the published week begins, joined to the same twenty-five-model set
the published rows carry. The published row gains the model's tokens in
that period and the change against the published week, where the change
is absent when the earlier period holds nothing to compare against. The
change is the difference of two token counts over the earlier count,
rounded to one decimal place.

**Renderer.** The leaderboard card and the per-model table carry the
change, with the sign carrying the direction, so a reader does not have to
infer it from a bare number. A model with no change carries an em dash
rather than a percentage of zero.

**Stylesheet.** None. The change figure reuses the leaderboard's existing
muted role; no literal colour and no new rule enter the stylesheet.

**Operator surface.** None.

**Security and auth.** The comparison query groups by model alone and
selects token counts only, so it stays inside the disclosure boundary. It
accepts no parameter, so no request can widen it.

**Documentation and guards.** A unit test pins the comparison's window,
its lack of parameters, and its model bound against the bound the
published rows carry. A Rust test proves the served markup carries the
change for a model with an earlier period and an em dash for a model
without one.

## 7. Ordered work packages

### Work package A — The fixed preceding period

Intent: read the period beside the published one, and only that period.

Required changes: add the query that selects the published models' token
counts over the seven days ending where the published week begins; join it
to the same busiest-model set the published rows carry; keep it grouped by
model alone; keep it free of parameters; map its rows into a lookup keyed
by model.

Acceptance evidence: a unit test proves the query's window, its
parameter-free shape, and its model bound against the named constant the
published rows' bound comes from.

### Work package B — The change figure

Intent: give the published model its change, and give it nothing when
there is nothing to compare against.

Required changes: compute the change as the difference of two token counts
over the earlier count, rounded to one decimal place, and make it absent
when the earlier count is not positive; carry the change and the earlier
count on the published model.

Acceptance evidence: a unit test proves the change at every denominator,
including a zero earlier count and an equal pair.

### Work package C — The figure on the page

Intent: let a reader see the direction of a model's traffic.

Required changes: render the change on the leaderboard card and in the
per-model table, with the sign carrying the direction and an em dash where
there is no change; state the comparison's period in the leaderboard's
note and define the figure in the methodology block.

Acceptance evidence: a Rust test proves the served markup carries the
change for a model that has one, an em dash for a model that does not, and
the note that names the period.

## 8. Failure, cancellation, restart, contention semantics

The comparison is a read of the same aggregate store as the published
window, in the same transaction-free read path, and it is bounded by the
same window and the same model bound. A failed read of the earlier period
renders the page without a change rather than without the page: the
published window's figures remain, and the change is absent for every
model. No partial comparison is published, because the change is computed
per model from one lookup.

A refresh costs one bounded indexed read more than the baseline. The read
budget, the single-flight cache and the sixty-second cache lifetime are
unchanged, so the additional read is charged against the same budget that
already covers the published window's reads.

Nothing is written, so restart, cancellation and contention need no
handling: the page is rendered from a value the projection owns.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no route, and no
query parameter. The published Rust struct `PublicWeekModel` gains two
fields; the crate is not published as a library API and the only consumer
is this repository, so the change is additive in practice.

An instance whose rollups are empty renders the same empty week it
renders today, and an instance whose models have no earlier traffic
renders the same figures it rendered before this milestone, with no change
figure beside them.

## 10. Required tests

- `rust/tests/public_site_stats_leaderboard.rs` (new target): the
  leaderboard publishes the change against the preceding week, with the
  expected figure for a model that has one and an em dash for a model that
  does not.
- `rust/src/public_stats.rs` unit tests: the change is defined at every
  denominator, and the preceding period is a fixed window beside the
  published one that accepts no parameter and covers the same models.
- `tests/tooling/test_public_stats_interaction.py`: the projection
  carries the figures the models publish, and the methodology states every
  published figure.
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

Plus the focused target:

```bash
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
```

## 12. Documentation updates

- `CHANGELOG.md` under Added, describing the change against the
  preceding week.
- The public-deployment roadmap's milestone 32 body and its status row.
- The registry's dependency-ready table, its recently-closed table, its
  subsystem row, and a paragraph recording the milestone's registration.
- The closure record under `plans/closure/public-deployment/`.

## 13. Acceptance criteria

- Each published model carries the change in its token volume against the
  seven-day window one period earlier, with the sign carrying the
  direction.
- A model with no traffic in the preceding period carries no change
  rather than a percentage of zero.
- The comparison period is fixed, stated on the page, and accepts no
  parameter.
- The comparison stays inside the disclosure boundary: no provider, no
  account, no member, no cost, no byte count, no error text, and no
  geography.
- The two published windows, the metric control, the read budget, the
  cache, and the disclosure boundary are otherwise unchanged.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 14. Stop conditions

Stop and report rather than improvise when: the comparison would need a
caller-controlled period, a stored setting, or a fragment; the comparison
query would have to select a provider, account, or member dimension; a
percentile or a median would be needed; the surface would need a program;
a migration would be needed; or repo evidence contradicts a canonical
invariant.

## 15. Closure evidence required

- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the change figure, captured live against
  a rebuilt instance, with a model that has a change and a model that has
  none.
- The evidence that the comparison is parameter-free and bounded.
- Any deviation from this plan's letter, with the reason.

## 16. Handoff notes

- M031 and M032 were developed in one change set and land in one
  commit; the two plans separate the work by the boundary ADR-0029 draws
  between the figures and the comparison.
- The trailing thirty-day window is ADR-0029 decision 6 and is deferred to
  M033, which is registered and unimplemented. A milestone that takes it
  must re-derive the cross-highlight's index bound from its own window
  constant, as M030's rule requires.
- The public statistics projection is cached per process for sixty
  seconds and is not keyed by database, so a test that needs a different
  fixture needs its own test binary.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
