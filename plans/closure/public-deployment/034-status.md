# Public Deployment Milestone 034 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/034-the-methodology-in-one-sentence-each.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-34--the-methodology-in-one-sentence-each`

Repository baseline reviewed: `4399fcd3` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- The implementing commit is named in the follow-up commit that records it,
  because a commit cannot carry its own hash. The change set was created from
  `4399fcd3` on branch `feat/routing-exposure-provider-family-correction`.
  It carries the shortened copy, the Rust target's asserted definitions, the
  tooling guard, this closure record, the roadmap rows, and the registry rows.
  The untracked `artifacts/` tree and `mock.pid` are development artefacts
  and are not part of the change set.

## 1. Executive finding

The public statistics page's methodology block says what each published
figure means in one sentence at most, and a guard keeps it that way.

The block is code-owned and lives in one function,
`render_stats_methodology` in `rust/src/server/public_site.rs`. At the
baseline it rendered ten (figure, definition) pairs, and three of them ran to
two or three sentences: the windows row, the tokens row, and the change
against the preceding week. Each carried a statement, a restatement, and a
caveat, and the caveat repeated what the freshness line and the Updates row
already said. Every definition is now a single sentence, and the surviving
caveats that carried information - which store each window reads, that a
model with no earlier traffic has no change to report, that the model rows
sum to the rows rather than to the window - are folded into the sentence
rather than appended to it.

The rule is guarded, not merely observed. A tooling guard reads the
definitions out of the source, requires exactly ten of them, requires each to
be at most one sentence, and bounds each at 260 characters, so a later
definition cannot quietly grow back into an essay. The guard was proved to
fail: run against a copy of the tree whose Errors definition carries two
sentences, it failed with `assert 2 <= 1` and named the offending text.

Nothing else moved. The block still defines the same ten published figures
and still publishes no figure of its own. The figures, the three windows,
the metric control, the disclosure boundary, the read budget, the
single-flight cache, the content security policy, and the script-free
surface are exactly as M033 left them. No migration, no configuration leaf,
no stored state, no route, and no query parameter.

The live capture is the decisive evidence, because it is the only one that
could have failed silently. On the served page the block carried exactly ten
rows, every one of them a single sentence, with the content security policy
unchanged, no script on the page, no operator-identifying term in the
document, an empty query string, and no horizontal overflow at any width.

M034 is closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every definition is one sentence at most, and the block defines the same ten published figures. | `tests/tooling/test_public_stats_interaction.py::test_every_methodology_definition_is_one_sentence`; `::test_the_methodology_states_every_published_figure`; the live capture | pass | The guard reads the pairs out of the source, requires exactly ten, and requires at most one sentence each; the capture read exactly ten rows, each a single sentence. |
| The served page carries the shortened definitions. | the live capture against a rebuilt instance | pass | The capture read the served rows verbatim, including the windows row's full single sentence and the tokens row's cache-counter clause. |
| A tooling guard fails against a two-sentence definition. | the negative proof against a temporary tree | pass | With one definition edited to two sentences in a copy of the tree, the guard failed with `assert 2 <= 1` and printed the offending text; the repository's own source was not modified by the proof. |
| The figures, their names, and the set of rows are unchanged. | `rust/tests/public_site_stats_leaderboard.rs::the_page_states_how_its_figures_are_collected`; the live capture | pass | The Rust target asserts four of the definitions and the heading; the capture read the same ten figures in the same order. |
| Every published figure still states where its number comes from. | the live capture; the Rust target | pass | The served windows row names the flushed aggregates and the request log; the served tokens row names the provider's own counts and the cache counters published beside the figure. |
| The cache read share keeps its definition and is never called a hit rate. | `tests/tooling/test_public_stats_interaction.py::test_the_public_surface_never_calls_a_cache_share_a_hit_rate`; the live capture | pass | The guard still holds; the served definition still reads "Cache reads divided by input tokens plus cache reads." |
| No figure appears without the window it belongs to, and the three windows keep their own labels and source statements. | the live capture; `rust/tests/public_site_stats_window.rs`; `rust/tests/public_site_stats_week.rs` | pass | The windows row names all three spans and their stores; the three window targets pass unchanged. |
| The disclosure boundary is unchanged: no provider, account, member, cost, byte count, error text, or geography is named. | the live capture's document search | pass | The capture searched the rendered document for the fixture's provider, account, key, and column names and found none; the served definitions name no operator-identifying fact. |
| The surface stays unauthenticated, server-rendered, and script-free with its content security policy unchanged. | the live capture; `tests/tooling/test_public_stats_interaction.py::test_the_stylesheet_carries_no_program_and_no_remote_asset` | pass | The capture counted `document.scripts.length == 0` and read the unchanged policy `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. |
| The read budget, the single-flight cache, and the sixty-second cache lifetime are unchanged. | the change set itself | pass | No budget limit, cache lifetime, or cache key changed; the change set is copy plus guards. |
| No migration, configuration leaf, stored state, route, or query parameter is added. | the change set itself; the live capture | pass | The production change set is one Rust file's copy plus one test target's assertions; the capture read an empty query string. |
| Every class the statistics markup uses keeps its own stylesheet rule. | `tests/tooling/test_public_stats_interaction.py::test_every_class_the_statistics_markup_uses_is_styled` | pass | The guard is unchanged and passes; no class was added or removed. |
| The existing public-site and statistics suites keep passing unchanged. | the full serial workspace suite; the tooling suite | pass | The workspace suite and the tooling suite are reported in section 4. |

## 3. Production implementation evidence

**The copy (`rust/src/server/public_site.rs`).**
`render_stats_methodology` keeps its shape - a code-owned table of ten
(figure, definition) pairs - and its copy is shortened. The three long
definitions lost their restatement and their redundant caveat; the seven
short ones were tightened to the same register. The definitions now read:

- **Windows** - "Three fixed windows: the trailing thirty days and the
  trailing seven days from flushed aggregates, and the trailing twenty-four
  hours from the request log; a control chooses which is on screen, and no
  request can change what a window covers."
- **Updates** - "The aggregates are flushed periodically, so the newest day
  is still being written."
- **Requests** - "One call to the gateway, counted under the model that
  answered it."
- **Errors** - "Requests that finished with an error status."
- **Tokens** - "Input tokens plus output tokens, as the provider reported
  them, with cache reads and cache writes published beside the figure."
- **Cache read share** - "Cache reads divided by input tokens plus cache
  reads."
- **Token share** - "A model's tokens divided by the tokens of its window."
- **Average latency** - "The summed upstream latency of a model's requests
  divided by the number of those requests."
- **Change against the preceding week** - "A model's tokens in the published
  week against its tokens in the seven-day window one period earlier; a
  model with no traffic in that period has no change to report."
- **Model coverage** - "The model rows and the charts cover the busiest
  models of their window, and their totals are the sum of those rows, not
  the window total."

**The asserted definitions (`rust/tests/public_site_stats_leaderboard.rs`).**
`the_page_states_how_its_figures_are_collected` asserted four of the
definitions verbatim. Two of them changed - the tokens row and the windows
row - so the asserted text follows the copy. The two that did not change
were kept as they were, and the asserted prefixes were kept where they
remained true.

**The guard (`tests/tooling/test_public_stats_interaction.py`).**
A new helper reads the (figure, definition) pairs out of the source between
`fn render_stats_methodology(` and the closing bracket of its rows, and a
new test requires exactly ten pairs, at most one sentence each, and at most
260 characters each. It sits beside the existing guard that every published
figure has a definition, which is unchanged.

**Nothing else.** The renderer function, the markup, the stylesheet, the
projection, the stores, the routes, the configuration, and the schema are
untouched. This milestone changes prose and adds a guard over prose.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --deselect tests/tooling/test_installer.py::test_quick_installer_harness_passes
.venv/bin/python scripts/qualify_quick_installer.py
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
  and 2 ignored. Every binary reported `ok`; the log carries no `FAILED`
  line and no `error:` line.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_leaderboard -- --test-threads=1` reported 5 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window
  -- --test-threads=1` reported 5 passed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_week --
  -- --test-threads=1` reported 2 passed.
- `cargo test --manifest-path rust/Cargo.toml --test
  public_site_stats_interaction -- --test-threads=1` reported 9 passed.
- `uv run ruff format --check scripts/ tests/tooling/` reported 93 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` reported that all checks
  passed.
- `uv run pyright scripts/` reported 0 errors, 0 warnings, and 0
  informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` reported 414 passed
  and 1 skipped.
- `uv run pytest tests/tooling/ -q --tb=short --deselect
  tests/tooling/test_installer.py::test_quick_installer_harness_passes`
  reported 413 passed and 1 skipped.
- `uv run python scripts/validate_release_docs.py` reported `status: pass`
  over 7 documents and the 0.8.3 release matrix.

### A host-load interruption, and its resolution

An earlier full tooling run stopped at
`tests/tooling/test_installer.py::test_quick_installer_harness_passes`, which
raised `subprocess.TimeoutExpired` after 180 seconds against its own
subprocess timeout. The cause was host load, not this change: the host's
load average was 45.69 while the case ran, because other sessions were
compiling Rust at the same time. The case exercises
`scripts/qualify_quick_installer.py`, which touches the release installer
and the packaging path; it touches nothing in the public statistics page.

The harness was run directly to separate slowness from breakage:
`.venv/bin/python scripts/qualify_quick_installer.py` exited 0 after 304
seconds. The harness is healthy; it only exceeded the test's 180-second
budget on a saturated host.

The suite was then re-run on the same tree once the host's load had fallen to
about 10, and the whole suite passed - 414 passed and 1 skipped - with the
installer harness included. The case is therefore observed green, and the
interruption is recorded in section 10 as a host-speed artefact rather than a
defect.

### The live capture

Against a rebuilt instance served on `127.0.0.1:18443` under an
operator-public profile, seeded with the M033 fixture (three models, a
five-bucket month, a two-bucket week, and an empty day), the served
`/site/stats` page carried a methodology block with exactly ten rows. Each
served definition was read back verbatim from the document and matched the
source copy. The content security policy was read as
`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri
'none'; form-action 'self'; frame-ancestors 'none'`, `document.scripts.length`
was 0, the document's query string was empty, and a search of the rendered
document for the fixture's provider, account, key, and column names found
none. The document's scroll width equalled its client width at 320, 360, 390,
768, and 1440 CSS pixels.

### The negative proof

A temporary tree was built with the same layout the guard resolves against,
holding copies of the stylesheet, the statistics renderer, the window module,
the repositories module, and the guard's own test file. Only that tree's
Errors definition was edited to carry two sentences. The guard was run there
and failed:

```
E   AssertionError: the Errors definition must be one sentence: Requests that
    finished with an error status. A second sentence follows the first.
E   assert 2 <= 1
```

The repository's own source was not modified by the proof; its Errors
definition still reads the single sentence the live capture published.

## 5. Invariant review

| Invariant from the plan's section 4 | Evidence it still holds |
|---|---|
| The methodology block keeps defining every published figure, and it keeps publishing no figure of its own. | The guard requires exactly ten pairs; the capture read exactly ten rows and no extra figure. |
| Every published figure still states where its number comes from, and the cache read share keeps its definition and is never called a hit rate. | The served windows row names both stores; the served cache-read-share row keeps its division; the guard against the name "hit rate" still holds. |
| No figure appears without the window it belongs to, and the three windows keep their own labels and their own source statements. | The served windows row names all three spans and their stores; the three window targets pass unchanged. |
| The disclosure boundary is unchanged: the block names no provider, account, member, cost, byte count, error text, or geography. | The capture's document search found none of the fixture's identifying terms, and the served copy names none either. |
| The surface stays unauthenticated, server-rendered, and script-free with its content security policy unchanged. | The capture read 0 scripts and the unchanged policy; the stylesheet guard still holds. |
| The read budget, the single-flight cache, and the sixty-second cache lifetime are unchanged. | The change set carries no budget, cache, or lifetime change. |
| No migration, configuration leaf, stored state, route, or query parameter is added. | The change set adds none; the capture read an empty query string. |
| Every class the statistics markup uses keeps its own stylesheet rule. | No class was added or removed, and the guard over the markup's classes passes. |

## 6. Failure and recovery review

The change is prose over code-owned strings plus a guard over that prose.
Nothing is written, nothing is read differently, and no state is created, so
there is no partial persistence, no duplicate delivery, no cancellation race,
no lease, no restart handling, and no contention path. A copy change cannot
fail partially: the block renders whole or the request fails, and the request
fails in the same way it always did.

The one failure mode the milestone introduces is a guard that is wrong. The
guard reads the source rather than the served page, so it cannot be fooled by
a rendering change, and it was proved to reject a two-sentence definition
rather than only to accept the current copy. If a later milestone adds a
published figure, the guard requires the pair count to change with it, so the
figure and the block cannot drift apart silently.

## 7. Migration and compatibility review

No migration. No schema change, no configuration leaf, no stored state, no
route, and no query parameter. The page's markup changes in its prose only:
a reader sees the same ten figures defined more briefly. The public
`FiniteRequest` and `CompactAdmittedRequest` shapes, the `/v1/models`
response, the stored statistics setting, and the read budget are unchanged.
No legacy path is affected, because no path changed. The change is reversible
by restoring the previous copy, and nothing depends on the new wording.

## 8. Security review

No authentication or authorization change: the block is inside the same
unauthenticated public route it already was, behind the same operator-public
profile gate.

No secret is introduced, and no diagnostic changed. The new copy names no
provider, account, member, cost, byte count, error text, or geography, and
the live capture searched the rendered document for the fixture's provider,
account, key, and column names and found none. The disclosure boundary is
ADR-0024's and ADR-0017's, and this milestone moves none of it: the figures
published are the same figures the page already published.

The surface stays script-free, so there is no new client-side execution
surface, no new input to parse, and no new denial-of-service shape. The
guard is a test-time read of the repository's own source; it adds no runtime
cost, no request handling, and no state.

## 9. Documentation and operations

- `CHANGELOG.md` under Changed: the methodology's definitions are one
  sentence each, and the guard that keeps them so.
- `docs/api-reference.md`: the public statistics section states that the
  block defines each published figure in one sentence each.
- `plans/implementation/public-deployment/034-the-methodology-in-one-sentence-each.md`:
  the milestone's plan, with the reference guide path
  `/Users/davidbowman/projects/references/eggui` and the capture
  `ref_5.png` that carries the methodology table whose shape the copy
  follows.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 34's body and
  its row in the milestone status table.
- `plans/registry.md`: the milestone's dependency-ready row, its
  recently-closed row, the subsystem row's closed range, the most-recently
  closed summary line, and a dated registration paragraph.

No operator action is required, and there is no new diagnostic, command, or
recovery instruction. The block is code-owned; the operator does not edit it.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | `tests/tooling/test_installer.py::test_quick_installer_harness_passes` exceeded its 180-second subprocess budget on a host whose load average was 45.69; the harness itself exited 0 when run directly in 304 seconds, and the case passed when the suite was re-run at a load average of about 10. | None on this milestone: the case exercises the release installer and the packaging path, not the public statistics page. | None. It is a host-speed artefact, and the case is green on a rerun. |
| low | The one-sentence rule is enforced by a tooling guard that reads the source rather than the served page. | A rendering change that altered the definitions in transit would not be caught by this guard. | None required; the Rust target asserts four of the definitions on the served page, and the live capture read all ten. |

## 11. Roadmap disposition

Milestone 34 is closed, and the next dependency may proceed. The milestone's
exit conditions are met: every definition is one sentence at most, the block
defines the same ten published figures, the served page carries the shortened
definitions, the guard fails against a two-sentence definition, and the
figures, the disclosure boundary, the script-free surface, the read budget,
and the cache are unchanged. No migration, configuration leaf, stored state,
route, or query parameter was added.

The reference guide's remaining facts stay deferred, with the condition each
one needs recorded in milestone 32's deferred work.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011-M034; the most-recently-closed summary line, which now
  names the methodology that states each figure in one sentence; and a dated
  registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 34's body and
  its row in the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/034-the-methodology-in-one-sentence-each.md`:
  the plan, whose status is `implemented`.
