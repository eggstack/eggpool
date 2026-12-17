# Public Deployment Milestone 052 — The reference-aligned public surface

Status: implemented

Repository baseline: `526bc67d`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-52--the-reference-aligned-public-surface`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0022-public-surface-default-palette-and-type-system.md`
  (accepted; the type system is split by role, so a headline is not a label
  and monospace belongs to labels and metrics)
- `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`
  (accepted; the public surface owns its pixel design system)
- `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md`
  (accepted; decision 7 fixes the fact classes, decision 9 the bounded,
  script-free, single-read surface)
- None other is required: the milestone publishes no new fact, adds no route,
  and changes no disclosure.

Primary class: polish

## 1. Objective

Bring the model directory, the model pages, the comparison, and the public
statistics page into the visual language the reference guide shows, without
publishing a fact that is not already published.

The reference guide at `/Users/davidbowman/projects/references/eggpool`
(`modelstats_1.png` to `modelstats_3.png` for a model page, `ref_1.png` to
`ref_5.png` for the model-data page) leads with a way back to the index, a
display title, a fact strip whose values lead, a metric strip, and a dated
freshness stamp, and it separates its sections with hairline rules rather
than nesting them in cards. This milestone takes that language. It adds no
figure, no window, no section, no route, and no query.

## 2. Why this milestone is ready

No decision is outstanding. ADR-0022 and ADR-0026 already decide the type
system and the pixel design system the pages are drawn from, and ADR-0036
already decides what a model page may publish. M047 to M051 are closed, so
the pages this milestone restyles exist, publish their figures, and carry
their definitions.

The milestone is a presentation pass over closed scope, so it takes no hard
dependency and gates nothing.

## 3. Current implementation evidence

- The reference guide shows a breadcrumb, a large title, a fact strip with a
  small label over a large value, a section whose heading leads with a noun
  and a plain-English sentence, a strip of metric tiles divided by hairlines,
  and an "Updated …" stamp. It renders an unknown value in italics.
- `rust/src/server/public_site.rs::render_model_page` rendered the model
  page as a plain card heading followed by a bare heading, a note, and a
  four-column fact table whose one-sentence "Meaning" column dominated every
  row, so the values a reader came for were the smallest thing on the page.
- The metric tiles were four isolated cards with a gap between them
  (`.site-metrics` used `gap:.75rem` and every tile carried its own
  border), where the reference reads one strip divided by hairlines.
- The fact table's row header and the metric tile's label and value are the
  same kinds of thing — a label and a metric — but the stylesheet styled only
  the tile in the metric role, so the fact sheet read as prose.
- The statistics page was wrapped in a `site-card` article whose first
  section was itself a `site-card`, so the page nested a card inside a card
  and the title sat at card-heading size.
- An unpriced model published "Not priced", and `known` was false for that
  fact, so treating every unknown flag as an unknown value would have set a
  definite statement in italics.
- `.site-facts table{min-width:0}` let the fact table squeeze to the
  viewport at 390 pixels, which rendered the value column one character
  wide.

## 4. Invariants that must not regress

- Every published figure keeps its class, its window, and its one-sentence
  definition; the refinement changes presentation only.
- Unknown stays unknown and is never published as zero. A model this instance
  does not price is not an unknown model: the instance knows it publishes no
  price for it.
- Publication is not admission. The published set, the offering, the
  servable projection, admission, authorization, routing, discovery, and
  `/v1/models` are unchanged.
- The surface stays server-rendered, script-free, and under the public
  content security policy; no new asset, font, or third-party request.
- The palette roles are unchanged. No colour outside the projected roles is
  introduced, and the geometry keeps working across the fifty bundled themes.
- Monospace stays with labels and metrics. A headline is never monospace, and
  the raised tier stays scarce.
- No new public query, no new read, and no change to the read budget, the
  cache, or the cache identity.
- The canonical, the social tags, the sitemap, and the route predicates are
  unchanged.

## 5. Scope

### In scope

- A page head for the model page, the directory, the comparison, and the
  statistics page: a breadcrumb where a reader arrives from an index, a
  display title, and a subtitle.
- The fact tables: a quiet label column, a value column in the metric role,
  a muted class and definition, and a width floor so the table scrolls on a
  phone instead of squeezing.
- The metric strip: one connected strip with hairline dividers rather than
  isolated cards.
- The unknown value set apart from a published value.
- The freshness stamp: the generated moment as the surface's own dated
  eyebrow, beside the freshness sentence it replaces.
- The model page's window cards: one plain-English sentence naming what each
  window holds.
- A note reads at the reading measure rather than at the card's width, and a
  table's column label reads as one word: the table scrolls inside its card
  rather than breaking a label in two.
- The guards that keep the type system, the elevation, and the new structure
  honest.

### Explicitly out of scope

- Any new fact, figure, window, section, route, query parameter, stored
  value, or migration.
- The reference guide's per-model unique users, retention, cost, session, and
  geography facts, which ADR-0036 decision 10 defers.
- A per-model chart: it needs a series read the page does not make today, and
  the statistics page already publishes the series for the whole instance.
- A new palette role, a new font, a third-party asset, or any program on the
  surface.
- The other stored pages' card layout. The statistics page is the stored page
  whose body is a set of data sections; a prose page keeps its card.

## 6. Required production changes

**The page head.** A new `site-page-head` block carries the display title
and its subtitle; the model page adds a `site-crumbs` breadcrumb naming the
directory and the published identifier. The model's display name leads the
page when the instance holds one, and its identifier leads it otherwise. The
statistics page's frame becomes a page head plus a lead plus the published
sections, so the sections are peer cards rather than a card inside a card.

**The fact tables.** The fact sheet, the benchmark panel, and the comparison's
fact table name their own table classes. A fact's label column takes the
label role the metric tiles already use, and a fact's value column takes the
metric role. The class and the definition columns are muted, because the
definition is also published in the methodology table.

**The metric strip.** The strip's cells are separated by a hairline drawn in
the rule colour instead of a gap, so the tiles read as one figure rather than
four boxes.

**The unknown value.** A value equal to the unknown text is set apart from a
published value. The unpriced text is not a published unknown and keeps the
ordinary face.

**The freshness stamp.** The generated moment becomes the surface's own
eyebrow with the pip, in the same form the landing page uses, and the
freshness sentence keeps its wording.

**The width floors.** The fact, benchmark, and directory tables carry a
minimum width so a narrow viewport scrolls them inside their card rather than
squeezing a column to one character.

**The reading measure and the whole label.** A note is prose, so it keeps the
reading measure rather than the card's width. A table's column label reads as
one word: the table scrolls instead of breaking a label in two.

## 7. Ordered work packages

### Work package A — The page head

Intent: the pages lead the way the reference leads.

Required changes: the head renderer for the model page; the directory and
comparison frames; the statistics page's frame and its four branches; the
breadcrumb; the stylesheet rules for the head, the crumbs, and the lead.

Acceptance evidence: a served model page, directory, comparison, and
statistics page each carry a display title, and the model page carries the
breadcrumb and the published identifier.

### Work package B — The fact tables

Intent: the values a reader came for lead their row.

Required changes: the table classes; the label, value, class, and definition
rules; the width floors; the muted class and definition columns.

Acceptance evidence: a served fact sheet whose value column is in the metric
role, whose label column is in the label role, and whose unknown value is set
apart.

### Work package C — The metric strip and the unknown value

Intent: the tiles read as one strip, and an unknown reads as an unknown.

Required changes: the strip's hairline ground and cell rule; the tile's
minimum width and value size; the unknown value's markup and rule.

Acceptance evidence: a served window card whose figures do not wrap, and a
served fact sheet whose unknown value is set apart while its unpriced value
is not.

### Work package D — The statistics page frame and the freshness stamp

Intent: the statistics page is the reference's model-data page.

Required changes: the frame's split into a lead and its sections; the
freshness stamp; the four handler branches.

Acceptance evidence: a served statistics page whose title leads the page,
whose sections are peer cards, and whose freshness stamp carries the
generated moment.

### Work package E — The guards

Intent: the refinement cannot quietly drift back.

Required changes: the monospace allowlist entries with their rationale; the
new guard over the strip, the head, the fact tables, the unknown value, and
the stamp.

Acceptance evidence: the tooling suite passes, and the new guard fails
against a scattered strip, a missing page head, a squeezed fact table, an
unmarked unknown, and a missing stamp.

## 8. Failure, cancellation, restart, contention semantics

The milestone renders; it adds no writer, no state, no background work, and
no lock. A render failure behaves exactly as before: the page is served
without the section it could not render, and the statistics page's own
unavailable note still applies. A restart changes nothing, because the
stylesheet is a code constant and the markup is a pure function of the
figures already published.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, no protocol, and no
route change. The markup changes; every published figure, its window, its
class, and its definition are unchanged. The only copy that changes is the
freshness sentence's tail: the generated moment moves into the stamp beside
it, and the sentence keeps the wording that names the window and its source.

## 10. Required tests

- `rust/tests/public_site_models.rs`: the model page leads with its name
  and the way back; an unknown fact reads as an unknown value; the directory
  and the comparison lead with a display title.
- `rust/tests/public_site.rs`: the statistics page leads with a display
  title and carries the freshness stamp.
- `tests/tooling/test_public_site_design_language.py`: the monospace
  allowlist and its rationale.
- `tests/tooling/test_public_site_reference_layout.py`: the strip, the
  head, the fact tables, the unknown value, the stamp, the reading measure, and
  the whole column label.

Serial: `--test-threads=1`.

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
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `CHANGELOG.md`: one entry for the reference-aligned public surface.
- `AGENTS.md`: the public-surface conventions note the page head, the fact
  tables, the metric strip, and the freshness stamp.
- `architecture/overview.md`: the public surface's module map names the new
  renderers.
- `plans/registry.md` and the roadmap: the registration and the status row.

## 13. Acceptance criteria

- The model page, the directory, the comparison, and the statistics page each
  lead with a display title, and the model page states the way back and the
  published identifier.
- A fact's value leads its row, its label is a label, and its class and
  definition are muted but present.
- The metric tiles read as one strip, and no published figure wraps inside a
  tile.
- An unknown value is set apart from a published value, and an unpriced model
  is not published as an unknown one.
- The statistics page's sections are peer cards, and its freshness stamp
  carries the generated moment.
- The fact tables scroll inside their card on a phone rather than squeezing.
- No new figure, window, route, query, palette role, or program.

## 14. Stop conditions

Stop and report rather than improvise when:

- a change would publish a figure the page does not publish today;
- a change would need a palette role, a font, a third-party asset, or a
  program;
- a change would weaken a fact's class, its definition, or its window;
- a change would alter the read budget, the cache, the cache identity, or
  the canonical;
- a change would reopen a closed milestone's scope.

## 15. Closure evidence required

- The new Rust tests for the model page, the directory, the comparison, and
  the statistics page.
- The new tooling guard and the extended monospace allowlist.
- Served captures of the four pages at desktop and phone widths against the
  reference guide.
- The full serial suite, both Clippy shapes, the no-default-features check,
  the tooling suite, and the release-docs validator.

## 16. Handoff notes

- The reference guide is a guide to the language, not to the content. Its
  per-model unique users, retention, cost, and geography facts stay deferred
  under ADR-0036 decision 10, and a per-model chart needs a series read the
  page does not make today.
- The published heading strings are pinned by the closed milestones' tests.
  The refinement changes the markup around them, never their text.
- The fact table's row markup is pinned too: the value cell is the cell
  directly after the row header, so the value's metric role is a stylesheet
  rule rather than a class on the cell.
- A phone viewport squeezes a table whose width floor is zero. Give the new
  tables their floor, and check the phone capture rather than trusting the
  desktop one.
