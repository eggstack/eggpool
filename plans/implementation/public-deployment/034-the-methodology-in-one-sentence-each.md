# Public Deployment Milestone 034 — The methodology in one sentence each

Status: implemented

Repository baseline: `4399fcd3`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-34--the-methodology-in-one-sentence-each`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 4 is the contract this milestone keeps - the block states each published figure's definition)
- `plans/adrs/ADR-0030-the-public-statistics-page-publishes-three-windows-behind-one-control.md` (accepted; the three windows the methodology names)
- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; no figure appears without the window it belongs to)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; unchanged by this milestone)

Primary class: polish

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` - the captured screenshots of
  `https://opencode.ai/data`. `ref_5.png` is the methodology table whose
  one-line-per-figure shape this milestone's copy follows.
- `https://opencode.ai/data` - the live page the captures were taken from.

## 1. Objective

Shorten the public statistics page's methodology block so that every
definition is one sentence at most, and keep it that way.

A definition is a definition. The block's job is to let a reader find
what a figure means without leaving the page, and it did that by saying
the same thing three ways: a statement, a restatement, and a caveat about
a disagreement between providers that the surrounding copy already
settles. The reader pays for every sentence, and the longest definitions
were the least useful.

## 2. Why this milestone is ready

M031 published the methodology block and M033 published the third window it
describes. The block is code-owned, its copy lives in one function
(`rust/src/server/public_site.rs::render_stats_methodology`), and no
decision is outstanding: ADR-0029 decision 4 requires the block to state
each published figure's definition, and a one-sentence definition still
does. No new ADR is required, because no contract moves - the figures, the
windows, the disclosure boundary, and the read budget are untouched.

## 3. Current implementation evidence

**The block is one function.** `render_stats_methodology` renders a
code-owned table of ten (figure, definition) pairs. Nothing else on the
page states a definition, so the copy is changed in exactly one place.

**Three definitions ran to two or three sentences.** At the baseline the
Windows, Tokens and Change-against-the-preceding-week rows carried a
statement, a restatement and a caveat, and the caveat repeated what the
freshness line and the Updates row already say. The other seven rows were
already one sentence.

**The definitions are asserted in two places.** The Rust target
`rust/tests/public_site_stats_leaderboard.rs::the_page_states_how_its_figures_are_collected`
asserts four of the definitions verbatim, and the tooling guard
`tests/tooling/test_public_stats_interaction.py::test_the_methodology_states_every_published_figure`
asserts that every published figure has a definition. The one-sentence rule
itself was unguarded: nothing stopped a later definition from growing back
into an essay.

## 4. Invariants that must not regress

- The methodology block keeps defining every published figure, and it
  keeps publishing no figure of its own.
- Every published figure still states where its number comes from, and the
  cache read share keeps its definition and is never called a hit rate.
- No figure appears without the window it belongs to, and the three
  windows keep their own labels and their own source statements.
- The disclosure boundary is unchanged: the block names no provider,
  account, member, cost, byte count, error text, or geography.
- The surface stays unauthenticated, server-rendered, and script-free with
  its content security policy unchanged.
- The read budget, the single-flight cache, and the sixty-second cache
  lifetime are unchanged.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.
- Every class the statistics markup uses keeps its own stylesheet rule.

## 5. Scope

### In scope

- The copy of the ten definitions in the methodology block, each one
  sentence at most.
- The assertion that carries the definitions in the Rust target.
- A tooling guard that pins the one-sentence rule and a length backstop,
  so the copy cannot grow back.
- The documentation that describes the block.

### Explicitly out of scope

- The figures themselves, their names, and the set of rows: the block
  still defines the same ten figures.
- The freshness line, the summary sentence, the panel headings, and every
  other piece of copy on the page.
- The reference guide's remaining facts, which the public-deployment
  roadmap records as deferred work with the condition each needs.
- Any change to the disclosure boundary, the stores, or the projection.

## 6. Required production changes

**Renderer.** `render_stats_methodology` keeps its shape - a
code-owned table of (figure, definition) pairs - and its copy is shortened.
The three long definitions become one sentence each by dropping the
restatement and folding the surviving caveat into a clause; the seven
short ones are tightened to the same register.

**Operator surface.** None. The block is code-owned and the operator does
not edit it.

**Security and auth.** None. No term that names a provider, account,
member, cost, byte count, error text, or geography is introduced, and the
block is inside the same unauthenticated route it already was.

**Documentation and guards.** The Rust target's asserted definitions
follow the copy, the tooling guard gains the one-sentence rule, and the
API reference states the block's shape.

## 7. Ordered work packages

### Work package A - The copy

Intent: make every definition one sentence.

Required changes: shorten the Windows, Tokens and Change definitions;
tighten the seven others; change nothing else in the block.

Acceptance evidence: the served page carries the shortened definitions,
and the Rust target asserts the new sentences.

### Work package B - The guard

Intent: keep the copy short.

Required changes: a tooling guard that reads the definitions out of the
source and requires at most one sentence each and a bounded length, so a
later definition cannot quietly grow into an essay.

Acceptance evidence: the guard passes against the shortened copy and
fails against a definition that carries two sentences.

## 8. Failure, cancellation, restart, contention semantics

Nothing is written and nothing is read differently. The block is
rendered from code-owned strings, so a copy change cannot fail
partially, cannot be cancelled, and needs no restart or lease handling.
The read budget, the cache, and the per-peer accounting are untouched.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no route, and no
query parameter. The page's markup changes in its prose only: a reader
sees the same ten figures defined more briefly.

## 10. Required tests

- `rust/tests/public_site_stats_leaderboard.rs`: the asserted definitions
  follow the new copy.
- `tests/tooling/test_public_stats_interaction.py`: the one-sentence
  guard, beside the existing guard that every published figure has a
  definition.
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

- `CHANGELOG.md` under Changed: the methodology's definitions are one
  sentence each.
- `docs/api-reference.md`: the public statistics section states the
  block's shape.
- The public-deployment roadmap's milestone 34 body and its status row.
- The registry's dependency-ready table, its recently-closed table, its
  subsystem row, and a paragraph recording the milestone.

## 13. Acceptance criteria

- Every definition in the methodology block is one sentence at most, and
  the block defines the same ten published figures as before.
- The served page carries the shortened definitions.
- A tooling guard fails against a definition that carries two sentences.
- The disclosure boundary, the script-free surface, the read budget, the
  cache, and the published figures are unchanged.
- No migration, configuration leaf, stored state, route, or query
  parameter is added.

## 14. Stop conditions

Stop and report rather than improvise when: shortening a definition would
remove a fact the reader needs to interpret the figure correctly; a
definition cannot be shortened without stating something false; the
one-sentence rule cannot be expressed without a parser that would reject
the existing copy; or the change would need a new figure, a new window,
or a boundary move.

## 15. Closure evidence required

- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the shortened definitions, captured live
  against a rebuilt instance.
- The evidence that the one-sentence guard passes against the shortened
  copy and fails against a two-sentence definition.
- The evidence that the figures, the disclosure boundary, and the
  script-free surface are unchanged.

## 16. Handoff notes

- The change is prose only. If a later milestone needs a new published
  figure, it adds a row to the same block and owes the block the same
  one-sentence rule.
- The reference's methodology table is the shape this copy follows; the
  reference guide is a guide for facts and layout, never for an
  interaction model.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
