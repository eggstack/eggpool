# Public Deployment Milestone 052 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/052-the-reference-aligned-public-surface.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-52--the-reference-aligned-public-surface`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the page head, the fact tables' roles, the connected metric strip, the unknown value, the freshness stamp, the phone-width floors, the reading measure, and the whole column label, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 052 is closed. The reference guide at
`/Users/davidbowman/projects/references/eggpool` was compared against the
shipped public pages, and the pages now read in the language that guide shows:
a way back to the index, a display title, a fact sheet whose values lead
their rows, a metric strip divided by hairlines, and a dated freshness stamp.

The comparison found three real defects and one presentation gap. A fact's
value was the smallest thing on its row while its one-sentence meaning
dominated it. The metric tiles were four isolated boxes rather than one
strip. The statistics page nested a card inside a card and carried its title
at card-heading size. And an unpriced model would have been set in italics as
though it were unknown, because the price fact's unknown flag was false for a
model the instance simply does not price.

All four are fixed. The refinement is presentation only. No published figure,
window, section, route, query parameter, stored value, migration, palette
role, font, or program changed, and the reference guide's per-model unique
users, retention, cost, session, and geography facts stay deferred under
ADR-0036 decision 10.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The model page leads with the way back and a display title | rust/src/server/public_site.rs:2381 | pass | The page head carries the breadcrumb, the model's display name, and its author as the subtitle. |
| The directory and the comparison lead with a display title | rust/src/server/public_site.rs:2523,2791 | pass | Both pages carry the same page head as the model page. |
| The statistics page leads with a display title | rust/src/server/public_site.rs:1996 | pass | The frame is a page head, a lead, and the published sections; the four handler branches all use it. |
| The statistics page carries a dated freshness stamp | rust/src/server/public_site.rs:3156 | pass | The generated moment is the surface's own eyebrow, beside the freshness sentence it does not replace. |
| A fact's value leads its row and its label stays a label | rust/src/public_site.rs:246 | pass | The value column takes the metric role and the row header takes the label role. |
| The class and the definition stay visible beside the value | rust/src/server/public_site.rs:2429 | pass | Both columns are muted rather than dropped, so ADR-0029's definition for every figure survives. |
| An unknown fact reads as an unknown value | rust/src/server/public_site.rs:2417 | pass | Only the unknown text is set apart; an unpriced model keeps the ordinary face. |
| The metric tiles read as one strip | rust/src/public_site.rs:234 | pass | The cells are divided by a hairline drawn in the rule colour instead of a gap. |
| A narrow viewport scrolls a table instead of crushing a column | rust/src/public_site.rs:246 | pass | The fact, benchmark, comparison, and directory tables carry a width floor. |
| A note reads at the reading measure | rust/src/public_site.rs:218 | pass | A card's note is prose and no longer runs the card's full width. |
| A column label is never split in two | rust/src/public_site.rs:267 | pass | The label reads as one word and the table scrolls instead. |
| The published figures, windows, routes, and queries are unchanged | rust/src/server/public_site.rs:2331 | pass | The model page publishes the figures it published before; the refinement is the markup around them. |
| The guards hold the refinement | tests/tooling/test_public_site_reference_layout.py:66 | pass | Seven checks cover the strip, the head, the fact tables, the unknown value, the stamp, the measure, and the label. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/src/server/public_site.rs` owns the change. `render_model_page_head`
at rust/src/server/public_site.rs:2381 is the model page's head: the
breadcrumb names the directory and the published identifier, the display
name leads the page, and the author and the three windows form the subtitle.
`published_fact_value` at rust/src/server/public_site.rs:2417 decides
whether a value is set apart, and it keys on the published text rather than
on the fact's unknown flag, so a definite statement such as "Not priced"
keeps the ordinary face. `render_model_facts` at
rust/src/server/public_site.rs:2429 renders the fact sheet's own table
class, and `render_comparison_facts` at rust/src/server/public_site.rs:2870
does the same for the comparison's two value columns. `render_model_window_card`
at rust/src/server/public_site.rs:2670 names what each of the three windows
holds in one plain sentence.

`render_stats_page` at rust/src/server/public_site.rs:1996 replaces the
statistics page's card wrapper with a page head, a lead, and the published
sections, and `render_stats_freshness` at rust/src/server/public_site.rs:3156
publishes the generated moment as a dated eyebrow beside the freshness
sentence. All four handler branches — statistics disabled, throttled, a
malformed period, a failed read, and the success path — render the same
frame, so the page is consistent in every state.

`rust/src/public_site.rs` owns the pixel side. The page head, the
breadcrumb, and the lead are at rust/src/public_site.rs:146 and
rust/src/public_site.rs:151; the connected metric strip is at
rust/src/public_site.rs:234; the unknown value is at
rust/src/public_site.rs:219; the note's reading measure is at
rust/src/public_site.rs:218; the table width floors are at
rust/src/public_site.rs:246; and the whole column label is at
rust/src/public_site.rs:267.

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
```

### Results

Executed in this session: formatting, default and no-default strict Clippy,
the no-default-features check, Ruff format and check, Pyright, and the
release-document validator all passed. The serial Rust workspace suite
reported 1837 passed and 0 failed across 121 test binaries, with 2 ignored.
The tooling suite reported 485 passed and 1 skipped.

The focused Rust targets `public_site` (64 passing tests),
`public_site_models` (12), `public_site_stats_period` (8),
`public_site_stats_window` (5), and `public_site_model_pages` (1) all
passed.

The pages were also compared against the reference guide on a running
instance seeded with synthetic traffic: the model page, the directory, the
comparison, and the statistics page were captured at 1280 pixels and at 390
pixels, and each capture was read. The captures are development evidence
and are not part of the tracked change set.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| Every published figure keeps its class, its window, and its definition | rust/src/server/public_site.rs:2429 |
| Unknown stays unknown and is never published as zero | rust/src/server/public_site.rs:2417 |
| An unpriced model is a known fact, not an unknown one | rust/src/server/public_site.rs:2417 |
| Publication is not admission; the published set is unchanged | rust/src/server/public_site.rs:2331 |
| The surface stays server-rendered and script-free | rust/src/server/public_site.rs:2381 |
| The palette roles are unchanged and the raised tier stays scarce | rust/src/public_site.rs:234 |
| Monospace stays with labels and metrics | tests/tooling/test_public_site_design_language.py:50 |
| No new public query, read, cache, or canonical | rust/src/server/public_site.rs:1996 |
| The published heading strings are unchanged | rust/tests/public_site_models.rs:505 |
| The fact sheet's row markup is unchanged | rust/tests/public_site_models.rs:528 |

## 6. Failure and recovery review

The milestone renders; it adds no writer, no state, no background work, and
no lock. A render failure behaves exactly as before: the page is served
without the section it could not render, and the statistics page's own
unavailable note still applies. The four statistics branches — disabled,
throttled, a malformed period, and a failed read — each keep their own note
while sharing the new frame, so a failure state is as legible as the success
state.

A restart changes nothing: the stylesheet is a code constant and the markup
is a pure function of the figures already published. There is no partial
persistence to reconcile and no idempotency question, because nothing is
written.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no protocol, and no
route change. The markup changes; every published figure, its window, its
class, and its definition are unchanged. The only copy that changes is the
freshness sentence's tail: the generated moment moves into the stamp beside
it, and the sentence keeps the wording that names the window and its source.

The published heading strings are pinned by the closed milestones' tests and
were not rewritten; the reference's bold-lead heading pattern was taken as a
page head and a subtitle rather than as new heading text.

## 8. Security review

The milestone publishes no new data and reads nothing new: the model page
already loaded its facts and its windows, and the statistics page already
loaded its period. The read budget, the cache, and the cache identity are
unchanged, so no extra read is charged to a visitor.

No credential, prompt, request body, cache key, or provider-private row is
stored, and the diagnostics stay secret-free. The comparison still draws its
pair from the published vocabulary, still falls back to the server's default
pair, and never reflects an identifier the instance does not publish.

## 9. Documentation and operations

`CHANGELOG.md` records the reference-aligned public surface. `AGENTS.md`
records that the public surface's page head, fact tables, metric strip, and
freshness stamp are code-owned. `architecture/overview.md` names the new
renderers in the public-deployment row. `plans/registry.md` and the roadmap
carry the registration and the status row.

The guard `tests/tooling/test_public_site_reference_layout.py` reads the
stylesheet and the surface and fails against a scattered metric strip, a
missing page head, a fact table whose value does not lead its row, an
unmarked unknown, a missing freshness stamp, a note without the reading
measure, and a table without a width floor or a whole column label.

No operator action is required: the pages need no configuration, and the
change is visible on the next request.

## 10. Unresolved findings

Nothing remains outstanding for M052.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The reference guide shows a model's headline facts twice: once as a strip of large values under the title and once in the detail. This surface shows each fact once, in the fact sheet, with its kind and its meaning. | A reader reads one row per fact instead of one glance and one lookup. | None. The duplicated strip was declined deliberately: the fact sheet is the disclosure surface, and a second rendering of the same values is a consistency risk for no published fact. |
| low | The reference guide's per-model unique users, retention, cost, session, and geography facts are absent here. | The model page publishes less than the guide's page. | None. ADR-0036 decision 10 defers them, and the roadmap records the condition each one needs. |

## 11. Roadmap disposition

Milestone 052 closes. The model pages, the directory, the comparison, and
the statistics page read in the reference guide's language, and the change
touched presentation alone. Roadmap row 52 reads `closed`, and the
implementation plan's status is `implemented`. The reference guide's
content model stays out of scope: no fact, window, route, query, or program
was added, and no closed milestone's scope was reopened.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M052; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 52's row in
  the milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/052-the-reference-aligned-public-surface.md`:
  the plan, whose status is `implemented`.
