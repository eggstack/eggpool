# Public Deployment Milestone 035 — A caller-chosen statistics window

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-35--a-caller-chosen-statistics-window`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 8 forbids a query parameter that changes either window, and its Option D rejected a visitor-chosen period — this milestone qualifies both)
- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md` (accepted; decisions 2 and 3 keep three labelled fixed windows and a control that carries no parameter — this milestone qualifies both)
- `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` (accepted; decision 3 keeps the two fixed windows in force — this milestone qualifies it)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 6 keeps the window not caller-controlled, so no request can widen the scan — this milestone qualifies it)
- A new ADR (the next global number) is a hard dependency. It must decide the period vocabulary a visitor may name, the bounds and the validation of a chosen period, the cache key and the read budget a chosen period implies, the cost of a period no store can answer from an index, and the degradation for an out-of-range or unanswerable period. Stop before implementation if the ADR is not accepted.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_1.png` is the model-data header with the reference's own daily-or-weekly control, which ADR-0030 already answered; this milestone deliberately goes beyond it, to a period a visitor names.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Let a visitor name the period the statistics page reports, so the page can
answer a question no trailing window can: the quarter before a release, the
calendar month that ended, the day a model was launched.

The three published windows are trailing windows that end now, and each is a
compile-time constant. A reader who wants the thirty days before a given
date, or a fixed calendar month, cannot reach them from a trailing window at
all. This milestone replaces the fixed-window rule with a bounded, validated
period the caller names, and it states plainly what a caller-chosen period
costs the instance.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the period ADR named
above. Four accepted records forbid exactly what this milestone proposes:
ADR-0024 decision 8 forbids a query parameter that changes either window,
ADR-0024's Option D rejected a visitor-chosen period, ADR-0030 decision 3
keeps a control that carries no parameter, and ADR-0017 decision 6 keeps the
window not caller-controlled. The evidence below is why the plan is
registered rather than handed off.

The code carries none of the machinery a chosen period needs. The three
windows are constants, the queries bind them as literals, the cache holds
one slot, and the read budget counts one projection per refresh. A caller
who names a period changes all four.

## 3. Current implementation evidence

- `rust/src/public_stats.rs` — the public projection. `PUBLIC_STATS_WINDOW_SECONDS` (24 hours), `PUBLIC_WEEK_WINDOW_SECONDS` (7 days) and `PUBLIC_MONTH_WINDOW_SECONDS` (30 days) are compile-time constants; `PUBLIC_WEEK_SERIES_MODEL_LIMIT` bounds the published models at 25; `PUBLIC_STATS_READ_LIMIT` (60) and `PUBLIC_STATS_READ_WINDOW` (60 seconds) are the per-peer read budget; `CACHE_TTL` (60 seconds) is the single-flight cache lifetime.
- `rust/src/db/repositories.rs` — the projection's SQL constants bind their window as a literal (`datetime('now', '-24 hours')` for the day, and the week and month equivalents). A caller-named period would replace those literals with a bound parameter.
- `rust/src/server/public_site.rs` — the statistics renderer, including `render_stats_methodology`, which defines each published figure in one sentence.
- `rust/src/server/middleware.rs::is_public_site_path` — `/site/stats` is one exact literal in the profile-gated predicate; the path itself does not change.
- `rust/src/public_site.rs` — the public page vocabulary and `SITE_CSS`; the surface stays script-free.
- `rust/tests/public_site_stats_window.rs`, `rust/tests/public_site_stats_week.rs`, `rust/tests/public_site_stats_leaderboard.rs` and `rust/tests/public_site_stats_interaction.rs` — the existing targets that pin the fixed windows and the metric control.

## 4. Invariants that must not regress

- No figure is presented without the window or period it belongs to, and the page never sums across periods.
- The disclosure boundary is unchanged: no provider, account, member, cost, byte count, error text, or geography reaches the page, and every query still groups by model alone.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- The read budget, the single-flight cache and the sixty-second cache lifetime keep their bound; one request may not cause an unbounded number of reads.
- The published model bound (25) and the series granularity (one day per bucket) are unchanged.
- A period that no store can answer from an index is refused, never scanned.
- The three published windows remain the default the page shows when no period is named, unless the ADR says otherwise.
- No stored state, no configuration leaf, and no migration unless the ADR requires an aggregate that does not exist.

## 5. Scope

### In scope

- The period parameter the visitor names, its grammar, its bounds, and its validation.
- The projection's window binding, so the same queries answer a named period.
- The cache key, so two periods do not collide, and the read budget accounting for a named period.
- The page's labelling of the period on screen, and the method by which a visitor names it without a program.
- The refusal path for a period that is out of range, malformed, or unanswerable.
- The documentation that states the period vocabulary and its limits.

### Explicitly out of scope

- The published figures, their definitions, and their windows as such.
- The metric control and the window control as such; this milestone changes what a period may be, not which metric is on screen.
- The disclosure boundary, the stores, and the migration set.
- The remaining deferred facts the roadmap records: unique users, weekly retention, market share, cost per session, geography, benchmark scores, per-model pages, and the thirty-day percentile.

## 6. Required production changes

**The parameter.** `/site/stats` accepts the period the ADR defines, parsed
before any query runs. The parser is total: an unparsable, out-of-range, or
unanswerable period is refused with a typed outcome, never coerced.

**The window binding.** The day, week, and month SQL constants bind their
window as a literal today. A named period binds it as a parameter, over the
same indexed columns, with the same model bound and the same granularity. A
period whose span no index can serve is refused by the same typed outcome
rather than widened into a scan.

**The cache.** The single slot becomes keyed by the period, so a refresh for
one period does not answer another. The sixty-second lifetime, the
single-flight refresh, and the failed-read degradation are unchanged.

**The read budget.** The per-peer budget counts the projection a named period
costs, and a period may not multiply the reads one request can cause. The
budget's own window (60 seconds) and limit (60) are the ADR's to change, if
it changes them at all.

**The surface.** The page names the period it shows and how the period was
chosen. A visitor names a period by a native control and a form the browser
already operates, or by a link the server renders — the ADR decides which,
because a link with a query value is caller-controlled state and a form
submitting a query value is the same thing.

**Documentation and guards.** The API reference states the period grammar and
its bounds. The tooling guard that forbids a query parameter that changes a
window is revised against the ADR, not deleted.

## 7. Ordered work packages

### Work package A — The period ADR (hard dependency)

Intent: settle the period vocabulary, its bounds, its cost, and its
degradation before any code exists.

Required changes: write and accept the ADR, qualifying ADR-0024 decisions 1,
4 and 8, ADR-0030 decisions 2 and 3, ADR-0028 decision 3, and ADR-0017
decision 6; record the rejected options, including the one that reads the
request log over an arbitrary span.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The parameter and its validation

Intent: one total parser in front of every query.

Required changes: define the grammar, the bounds, and the typed refusals;
parse before any read; never coerce an invalid value into a default.

Acceptance evidence: unit tests pin each refusal and the acceptance of every
value the ADR admits.

### Work package C — The bound queries

Intent: answer the named period from the same stores, over the same indexes,
with the same bounds.

Required changes: bind the period as a parameter; keep the model bound, the
granularity, and the grouping by model alone; refuse a period no index
answers.

Acceptance evidence: an integration target proves a named period returns the
same figures the equivalent fixed window returns, for the same fixture.

### Work package D — The cache and the read budget

Intent: one period never answers another, and one request never causes an
unbounded number of reads.

Required changes: key the cache by the period; account the projection's cost
against the per-peer budget; keep the single-flight refresh and the
sixty-second lifetime.

Acceptance evidence: a test proves two periods do not share a cache entry,
and a test proves the budget denies at capacity with the same typed outcome
the page already uses.

### Work package E — The surface and the labelling

Intent: a visitor names a period without a program, and the page says which
period every figure belongs to.

Required changes: render the period control the ADR decides; label every
figure with the period it covers; keep the metric control inside the panel
ADR-0028 put it in; keep the surface script-free.

Acceptance evidence: the served markup carries the named period, the control,
and the per-figure labels; the content security policy is unchanged.

### Work package F — The guards and the documentation

Intent: keep the page's contract and its bounds visible to the next agent.

Required changes: revise the no-parameter guard against the ADR; state the
period grammar in the API reference; keep the forbidden-column guard in
force over the new SQL.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The projection is a read, so it fails as a read: a failed read leaves the
page without the affected figures and the failed-read degradation is
unchanged. A refused period is decided before any read and produces no
partial publication.

The cache is keyed, so two peers asking for different periods do not
overwrite each other's entry, and the single-flight refresh still collapses
concurrent readers of the same period into one query. The per-peer budget
denies at capacity rather than evicting a live bucket.

Nothing is written and nothing is cancelled mid-flight, so there is no
partial state to reconcile. A restart drops the cache, which is the existing
behavior; the named period is never stored.

## 9. Compatibility and migration

An instance upgrading keeps serving the three published windows when no
period is named, so no link, bookmark, or crawler view breaks. The named
period is additive.

No migration is required for the parameter itself. If the ADR requires an
aggregate to answer a period the rollup store cannot serve, that aggregate is
an append-only migration with a checksum entry, and no existing migration is
edited.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the period parser: each accepted value, each refused value, the
  boundary values, and the coercion that must not happen.
- Integration — `rust/tests/public_site_stats_window.rs` proves a named
  period is served, labelled, and equivalent to the fixed window it covers.
- Negative — an out-of-range period, an unparsable period, and an unknown
  parameter are each refused with a typed outcome and no figure is published.
- Cache — two periods do not share a cache entry; the read budget denies at
  capacity.
- Guard — the tooling guard that forbids a window-changing parameter is
  revised against the ADR and still fails a bound-breaking value.
- Compatibility — the existing fixed-window targets pass unchanged, except
  where the ADR's own rule says otherwise.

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

Plus the narrowest focused target for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1`.

## 12. Documentation updates

- `docs/api-reference.md` — the statistics section states the period
  grammar, its bounds, and its refusals.
- `CHANGELOG.md` under Changed — the statistics page accepts a named
  period, if the ADR admits one.
- The public-deployment roadmap's milestone 35 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- A visitor names a period and the page reports the figures of that period,
  labelled with the period they belong to.
- The named period's figures equal the fixed window's figures over the same
  span for the same fixture.
- An out-of-range, unparsable, or unanswerable period is refused with a
  typed outcome and publishes no figure.
- The read budget, the cache lifetime, the model bound, and the granularity
  are unchanged, and one request cannot cause an unbounded number of reads.
- The disclosure boundary, the script-free surface, and the content security
  policy are unchanged.
- No stored state, no configuration leaf, and no migration unless the ADR
  required one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; a named
period can only be answered by scanning the request log over an arbitrary
span; the cache cannot be keyed without a per-period slot that would change
the instance's memory profile; the read budget cannot be applied to a named
period without a per-peer state the instance does not keep; or the work would
need a second statistics route rather than a parameter on the one the page
already has.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for a named period, captured live against a
  rebuilt instance.
- The evidence that a refused period publishes nothing.
- The evidence that the read budget, the cache, and the disclosure boundary
  are unchanged.

## 16. Handoff notes

- The ADR is the gate. Do not start with code, and do not treat the three
  published windows as an invitation to widen them: the milestone's whole
  subject is what a caller may name.
- A period the rollup store cannot answer must be refused, not served from
  the request log. A public page that scans the raw table over an arbitrary
  span is the failure ADR-0024 recorded.
- The reference guide's own control is a daily-or-weekly switch, which
  ADR-0030 already answered. This milestone is deliberately beyond it.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
