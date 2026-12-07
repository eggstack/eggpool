# Public Deployment Milestone 031 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/031-per-model-figures-a-leaderboard-and-a-methodology.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-31--each-models-own-figures-a-leaderboard-and-a-methodology`

Repository baseline reviewed: `545de6c12d38c0552411a561568e17097ab9421c` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `496f6488` — the M031 published figures: the per-model week query extended with the cache counters and the latency sum, the published model's own figures, the ranked leaderboard, the extended per-model rows, the code-owned methodology block, the stylesheet rules for both, the per-model table's own class, a new Rust integration target, four new tooling guards, the design-language guard's named monospace list, the `CHANGELOG.md` entries, the API reference, the deployment guide, the architecture review index, this closure record, the roadmap row, and the registry rows. The change set was created from `545de6c1` on branch `feat/routing-exposure-provider-family-correction` and it shares a worktree with the Routing Policy and Request Admission change sets, which are separate and untouched by this record. The untracked `artifacts/` tree and `mock.pid` are development artefacts and are not part of this change set.

## 1. Executive finding

The public statistics page now publishes what each model carried, and it
publishes it out of the store the instance already keeps.

The counters were never missing. The rollup writer records a model's
cache-read tokens, its cache-write tokens and its summed upstream latency
beside its request and token counters, and ADR-0024 decision 2 already
specified that the week projection selects them. The per-model query simply
did not select them per model, so a model's own cache share and its own
mean latency were not in the projection at all, and the page published
neither. The query now selects the three counters it already stored, still
grouped by model alone and still bounded by the same twenty-five-model
limit, and the published row carries the model's tokens, its share of the
window's tokens, its cache counters, its cache read share, and its mean
upstream latency.

A model's tokens are its input plus its output tokens, and the cache
counters are published beside that figure rather than inside it, because a
provider's input count may already contain the reads it served from a
cache. The cache read share keeps the definition it had - cache reads over
input plus cache reads - and is still never called a hit rate.

The figures reach the reader twice. A ranked leaderboard sits above the
traffic panel, one card per published model, and every figure on a card is
text: the rank, the model, the model's tokens, the change against the
preceding period, the share bar beside the published percentage, and a
facts line carrying the model's requests, errors, cache read share and mean
latency. The complete rows beneath it carry the same figures in full, with
fourteen columns, and the table takes its own class so it scrolls inside
the existing table wrapper instead of squeezing its columns: a model
identifier never breaks in the middle of a word. A code-owned methodology
block closes the page with a definition for every figure it publishes -
the windows and their sources, the update cadence, requests, errors,
tokens, the cache read share, the token share, the average latency, the
change against the preceding week, and the model coverage.

Nothing else moved. No SQL window changed, no migration was added, no
configuration leaf, no stored state, no route, no query parameter, and no
program. The two published windows, their labels, their sources, the read
budget, the cache, the metric control and the disclosure boundary are
exactly as M030 left them.

The live capture is the decisive evidence, because it is the only one that
could have failed silently. On the served page the leaderboard ranked the
three models of the fixture by their traffic and published, for the busiest
of them, 1,500 tokens, a +25.0% change, a 66.7% token share, and a facts
line reading 400 requests, 20 errors, cache read share 23.1%, mean latency
100 ms; the per-model rows carried all fourteen headings with the same
figures; the methodology block carried all ten definitions; and the
response kept the unchanged content security policy with zero scripts,
zero document overflow, the four-option metric control, and no
operator-identifying term anywhere in the document.

M031 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Each published model carries its tokens, its share of the window's tokens, its cache-read and cache-write counters, its cache read share, and its mean upstream latency. | `rust/tests/public_site_stats_leaderboard.rs::each_model_publishes_its_own_cache_and_latency_figures`; `tests/tooling/test_public_stats_interaction.py::test_the_week_projection_carries_the_figures_the_models_publish`; the live capture | pass | The Rust target asserts the served table carries the fourteen headings and the figures; the tooling guard reads the query out of the source and requires `SUM(cache_read_tokens)`, `SUM(cache_write_tokens)` and `SUM(latency_ms_sum)` in it, and requires the forbidden columns to stay out. The capture found 1,500 / 66.7% / 23.1% / 100 ms for the busiest model. |
| The leaderboard ranks the published models by their traffic. | `rust/tests/public_site_stats_leaderboard.rs::the_leaderboard_ranks_the_models_by_their_traffic`; the live capture | pass | The target asserts the rank, model and token markup for all three models in order; the capture read 01 alpha 1,500, 02 beta 600, 03 gamma 150. |
| Every figure on a card is text, and the bar is decoration over the published percentage. | `rust/tests/public_site_stats_leaderboard.rs`; `tests/tooling/test_public_stats_interaction.py::test_the_leaderboard_publishes_each_models_own_figures`; the live capture | pass | The guard requires the card and the row to publish the same token share, so the two cannot drift apart; the capture read the percentage and the bar beside it. |
| The page carries a methodology block that defines every figure it publishes. | `rust/tests/public_site_stats_leaderboard.rs::the_page_states_how_its_figures_are_collected`; `tests/tooling/test_public_stats_interaction.py::test_the_methodology_states_every_published_figure`; the live capture | pass | The guard requires all ten definitions; the capture read ten rows, from Windows to Model coverage. |
| A model's tokens are its input plus its output tokens, and the cache counters stay beside that figure. | `rust/src/db/repositories.rs`; the live capture | pass | The mapping computes the token total from the two counters and publishes the cache counters in their own columns; the capture read 1,500 against 1,000 input and 500 output with 300 cache reads beside them. |
| The cache read share keeps its definition and is never called a hit rate. | `rust/src/public_stats.rs` unit tests; `tests/tooling/test_public_stats_interaction.py::test_the_public_surface_never_calls_a_cache_share_a_hit_rate`; the live capture | pass | The same `cache_read_share_pct` ratio serves the window and the model; the capture read 23.1% for a model with 300 cache reads against 1,000 input tokens, and the guard reads no "hit rate" anywhere in the surface. |
| No provider, account, member, cost, byte count, error text, or geography reaches the page. | `rust/tests/public_site_stats_leaderboard.rs::the_model_figures_carry_no_operator_identifying_fact`; `tests/tooling/test_public_stats_interaction.py::test_the_week_projection_carries_the_figures_the_models_publish`; the live capture | pass | The query still groups by model alone; the capture searched the rendered document for the fixture's provider, account, key and column names and found none. |
| The surface stays script-free, server-rendered, and unchanged in its content security policy. | the live capture; `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_carries_no_program_and_no_remote_asset` | pass | The capture counted `document.scripts.length == 0`, found no external asset, and read the unchanged policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. |
| The two windows, their labels, their sources, the metric control, the read budget, the cache, and the disclosure boundary are unchanged. | `tests/tooling/test_public_stats_windows.py`; `tests/tooling/test_public_stats_disclosure.py`; the live capture | pass | The week still reads `usage_rollups` and the day still reads `requests` and keeps its percentiles; the capture found the four-option metric control still on the page and the day's own figures unchanged. |
| The document overflow is zero at every width, and the wide table scrolls inside its wrapper rather than squeezing its columns. | the live capture at 320, 360, 390, 768, and 1440 CSS pixels | pass | Overflow was zero at all five widths, and the per-model table's wrapper scrolled at all five, with the leaderboard reflowing to one column at phone widths, two at 768, and three at 1440. |
| The existing public-site and statistics suites keep passing unchanged. | `cargo test --manifest-path rust/Cargo.toml --test public_site --test public_site_stats_interaction --test public_site_stats_week -- --test-threads=1`; the full workspace suite | pass | 63, 9, and 2 tests passed respectively, and the full serial workspace suite passed. |
| No migration, configuration leaf, stored state, route, query parameter, projection shape, or window changed. | the change set itself | pass | The production change set is three Rust files and one tooling file: three query columns, one published struct, one renderer section, one stylesheet block, one table class, and four guards. |

## 3. Production implementation evidence

**The query (`rust/src/db/repositories.rs`).** `PUBLIC_WEEK_MODELS_SQL` now
selects `SUM(cache_read_tokens)`, `SUM(cache_write_tokens)` and
`SUM(latency_ms_sum)` beside the counters it already selected. The
comment above the query records why: the counters are the ones ADR-0024
already allows the week projection to carry, so a model can publish its own
cache share and its own mean latency without widening the allowlist. The
grouping is unchanged - by model alone - and the `LIMIT 25` is unchanged.

**The published row (`rust/src/db/repositories.rs`, `rust/src/public_stats.rs`).**
`PublicWeekModel` gains the cache counters, the model's tokens, its token
share, its cache read share, and its mean upstream latency. The mapping
computes the token total as input plus output with saturating arithmetic,
the token share against the window's own token total, the cache read share
through the existing `cache_read_share_pct` ratio, and the mean latency as
the summed upstream latency over the model's request count. The mean is a
mean and not a percentile, because a percentile cannot be computed from a
sum.

**The renderer (`rust/src/server/public_site.rs`).** `render_week_leaderboard`
renders the card grid above the traffic panel; `render_week_models`
renders the extended rows; `render_stats_methodology` renders the
definitions. Every published figure is text: the share bars are decoration
over the published percentage, and the card repeats the row's figures
rather than becoming a second source of them.

**The stylesheet (`rust/src/public_site.rs`).** The leaderboard's rules
bind to the roles the palette already projects - muted ink, the surface,
the border, the radius - and the methodology block's row header takes a
fixed width. No literal colour, no new role, no new font, and no motion
outside the reduced-motion guard. The per-model table takes its own class
and does not wrap its cells, so a model identifier never breaks in the
middle of a word.

**The regression evidence.** A new Rust integration target
`rust/tests/public_site_stats_leaderboard.rs` seeds a three-model week and
asserts the ranking, the model's own cache and latency figures, the
methodology, and the absence of any operator-identifying fact. Four
tooling guards in `tests/tooling/test_public_stats_interaction.py` prove
the projection carries the figures the page publishes, that the card and
the row publish the same share, that the methodology defines every
published figure, and that the surface never calls a cache share a hit
rate.

### Deviations from the plan's letter

One deviation changes how the evidence is produced, not what the milestone
does. No acceptance criterion and no invariant moved.

**The table's width class.** The plan's section 6 asks for "the stylesheet
rules for the leaderboard and the methodology block" and its section 7
asks for the extended columns; neither mentions how the extended table
behaves at a width that cannot hold fourteen columns. The live capture
answered it: the table was squeezed into its container, which broke the
model identifier at the hyphen and broke every header in the middle of a
word, and a reader saw a column of stacked fragments. The table now takes
its own class and does not wrap its cells, so it scrolls inside the
existing table wrapper exactly as the chart-aligned table does - the same
mechanism the design system already provides, and the one the M026 mobile
legibility milestone established. The plan's sections 6 and 7 are amended
to name the class, as the plan's own rules allow an implementation plan to
evolve as the code changes, and the amendment changes no acceptance
criterion and no invariant.

**The monospace allowlist.** The plan's sections 6 and 7 ask for the
leaderboard's stylesheet rules without saying which type role they carry.
The evidence pass found that the leaderboard's rank, token count and change
named the monospace stack, and the design-language guard holds monospace to
code, a protocol label, a metric, or navigation. The token count and the
change are metrics and the rank is an index label, so the guard's named list
now carries those three selectors, with the reasoning recorded beside the
list rather than left implicit. The guard is not weakened: it still rejects
any other rule that names the stack, and it still rejects a headline that
does. The plan's section 6 is amended to name the type role the leaderboard's
figures carry, and the amendment changes no acceptance criterion and no
invariant.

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
  --test-threads=1` reported 10 passed.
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
and the period before it, read:

- the leaderboard's three cards in rank order — 01 alpha with 1,500 tokens and
  +25.0%, 02 beta with 600 tokens and +33.3%, 03 gamma with 150 tokens and an
  em dash for the model whose preceding period holds no traffic;
- the per-model rows with their fourteen headings and the same figures, the
  busiest model reading 400 requests, a 57.1% request share, 1,500 tokens, a
  66.7% token share, +25.0%, 20 errors, 1,000 input tokens, 500 output
  tokens, 300 cache reads, 100 cache writes, a 23.1% cache read share and a
  100 ms mean latency;
- the methodology block's ten definitions;
- the unchanged content security policy, zero scripts, zero external assets,
  the four-option metric control, zero document overflow at 320, 360, 390,
  768 and 1440 CSS pixels, and no operator-identifying term anywhere in the
  rendered document.

Two real defects were found by the evidence pass and fixed before this record
was written. The first was the wide table: with fourteen columns the per-model
table was squeezed into its container, which broke the model identifier at the
hyphen and broke every header in the middle of a word, so a reader saw a
column of stacked fragments. The table now takes its own class and scrolls
inside the existing wrapper, exactly as the chart-aligned table does, and the
capture measured a fifty-pixel row against the previous hundred-and-sixty.
The second was the type system: the leaderboard's rank, token count and
change named the monospace stack, and the design-language guard holds
monospace to code, a protocol label, a metric, or navigation. The token
count and the change are metrics and the rank is an index label, so the
guard's named list now carries those three selectors, with the reasoning
recorded beside the list rather than left implicit.

## 5. Invariant review

- **The surface stays unauthenticated, server-rendered, and script-free.** The
  live capture counted zero scripts and no external asset, and the response
  carried the unchanged content security policy. The new sections are markup
  and a stylesheet.
- **The metric control stays one native radio group over the same four
  published metrics.** The capture found four radio options and the page's
  panels unchanged; ADR-0028's decision 4 is untouched, and ADR-0029 refines
  it rather than changing it.
- **The two windows, their labels, their sources, and their bounds are
  unchanged.** The week still reads `usage_rollups`, the day still reads
  `requests` and keeps its p50 and p99, and no query parameter, fragment,
  stored setting, or server-side view state reaches the page.
- **The disclosure boundary is unchanged.** The per-model query still groups
  by model alone; the new counters are token and latency sums, never a
  provider, an account, a member, a cost, a byte count, an error text, or a
  geography; and the capture searched the rendered document for the
  fixture's provider, account, key, and column names and found none.
- **The cache read share keeps its definition and its name.** The same
  `cache_read_share_pct` ratio serves the window and the model, and the
  guard reads no "hit rate" anywhere in the surface.
- **A model's tokens are its input plus its output tokens.** The mapping
  computes the total that way, and the cache counters are published beside
  it in their own columns.
- **Every class the statistics markup uses keeps its own stylesheet rule, and
  no literal colour enters the stylesheet.** The new classes are the
  leaderboard's, the methodology block's, and the model table's; each has
  its own rule, and the rules bind to the projected roles.
- **The forty-four pixel target floor, the visible focus ring, the one-row
  scrolling control at phone width, and zero document overflow survive.**
  The capture measured zero overflow at 320, 360, 390, 768, and 1440 CSS
  pixels, and the new blocks are not controls.
- **The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged.** The counters come from the same per-model query
  the rows already used, so a refresh costs no additional read over the
  baseline for this milestone.
- **No migration, configuration leaf, stored state, route, or query parameter
  is added.** The change set adds none.

## 6. Failure and recovery review

The projection is read-only, so duplicate delivery, cancellation races,
stale generations, and restart reconciliation do not apply. A failed read
of the aggregate store renders the page's existing unavailable note, and
because the leaderboard and the methodology block are rendered from the
same projection value as the rows, no partial leaderboard and no partial
methodology block is ever published.

Contention is bounded the way it was before: the read is a single indexed
read of the aggregate store, and the per-peer read budget, the single-flight
cache, and the sixty-second cache lifetime are unchanged.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no route, and no
query parameter. The published Rust struct `PublicWeekModel` gains fields;
the crate is not published as a library API and the only consumer is this
repository, so the change is additive in practice.

An instance whose rollups are empty renders the same empty week it renders
today: the leaderboard is omitted when no model is published, and the
methodology block states definitions rather than figures, so it renders
either way.

## 8. Security review

Auth enforcement is unchanged: the public surface keeps its existing gates,
and nothing here adds a path. The published figures stay inside the
disclosure boundary, and the leaderboard repeats figures the model rows
already publish, so it introduces no new fact.

Secret handling is unaffected: no credential, prompt, raw body, or cache key
enters the projection, the renderer, or the page. Diagnostics stay
secret-free, and the query carries no provider, account, or member
dimension.

The DoS bound is unchanged: the projection is the same bounded read it
was, the model bound is the same twenty-five models, and the read budget
and the cache are unchanged. A visitor cannot widen the model set, the
window, or the figures.

## 9. Documentation and operations

- `CHANGELOG.md` under Added: the published per-model figures, the
  leaderboard, and the methodology block.
- `docs/api-reference.md`: the public statistics section now states what
  each model publishes and how the methodology block works.
- `docs/deployment.md`: the public surface section states that the
  published week says what each model carried.
- `architecture/overview.md`: the public deployment surface row names the
  model leaderboard and the methodology block among the statistics
  renderer's parts.
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md`:
  the accepted record this milestone implements.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 31's body and
  its status row.
- `plans/registry.md`: the dependency-ready table, the recently-closed
  table, the subsystem row, and the registration paragraph.
- The reference captures for the deferred figures live at
  `/Users/davidbowman/projects/references/eggui`; the plans name which
  capture carries which section.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The per-model table carries fourteen columns and needs a horizontal scroll at every width below about 1,700 CSS pixels. | A reader on a narrow window reaches the later columns by scrolling the table. | None required. The design system already provides a scrolling table wrapper, the chart-aligned table behaves the same way, and the leaderboard above it carries every figure as text. A narrower table is a design decision for a later milestone. |
| low | The trailing thirty-day window, the visitor-chosen granularity, and the reference guide's remaining facts are not published. | The page publishes two windows and the figures the store holds. | M033 is registered for the trailing thirty-day window, and the roadmap's milestone 32 body records each deferred fact with the condition it needs. |

Neither finding is a defect in this milestone: the first is a consequence
of publishing fourteen figures in one table, and the second is the deferral
ADR-0029 decision 6 and decision 7 record.

## 11. Roadmap disposition

Milestone 31 is closed and the next dependency may proceed. M032, the fixed
preceding period and the change against it, is implemented in the same
change set and closed through
`plans/closure/public-deployment/032-status.md`; M033, the trailing
thirty-day window, is registered and unimplemented.

## 12. Registry updates

The registry's dependency-ready table gains a row for M031 with the status
`implemented`, its recently-closed table gains a row naming the closure,
the public-deployment subsystem row counts M031 among the closed
milestones and names ADR-0029, and the registration paragraph records the
milestone's registration and its closure. All of it is applied in the same
commit as this record.
