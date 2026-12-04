# Public Deployment Milestone 019 — Operator-settable public appearance and a developer-grade public site

Status: implemented

Repository baseline: `abbc3966` plus the uncommitted M018 change set

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-19--the-operator-settable-public-appearance-and-the-developer-grade-public-site`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0021-public-appearance-is-operator-stored-and-rendered-through-a-pixel-design-system.md`
  (accepted; supersedes ADR-0020 decision 12 for the public surface)

Primary class: capability

## 1. Objective

One bounded outcome: the public surface of an operator-public instance
carries an appearance the operator controls live from the console — a theme
name and one colour per palette role, all resolved through the M018
readability derivation — and renders through a code-owned pixel design
system whose landing page gives a developer the endpoint, the request path,
the transparency statement, and the live statistics link.

## 2. Why this milestone is ready

M005, M015, M016, M017, and M018 are closed. ADR-0021 is accepted and
extends ADR-0019 and ADR-0020 with exactly one supersession: ADR-0020
decision 12's "no migration and no stored state" for the public surface.
M011 and M013 remain ready and are unaffected.

## 3. Current implementation evidence

- `rust/src/theme.rs` — the shared theme module: `THEME_NAMES`,
  `selected_theme`, `PublicPalette`, `public_palette`,
  `public_palette_css`, and the derivation that holds 4.5:1 for text,
  muted text, and accent, 3:1 for the control boundary, and 4.5:1 for the
  text on a filled button.
- `rust/src/public_site.rs` — `SITE_CSS`, the public stylesheet, and the
  `PublicSiteBranding` snapshot.
- `rust/src/public_site_content.rs` — the stored public site state, the
  eight-slug page vocabulary, `effective_branding`, `validate_state`,
  `read_state`, and `write_state`.
- `rust/src/server/public_site.rs` — the public surface: `site_content`,
  `render_home`, `render_shell`, `render_stats`, and the inline SVG
  chart.
- `rust/src/server/dashboard/site.rs` and
  `rust/src/server/dashboard/render/site.rs` — the administrator's site
  editor and its "Inherited baseline" hints.
- `rust/assets/db/migrations/0079_public_site_content.sql` — the
  `public_site_state` singleton, its bounded columns, and the revision
  trigger.
- `tests/tooling/test_public_site_theme.py` — the M018 guards, including
  the one this milestone supersedes.

Known gaps at baseline: the public appearance is not operator-stored; the
landing page carries no terminal, no request path, no transparency section,
and no motion; the site editor has no theme picker.

## 4. Invariants that must not regress

- The public site stays out of `is_unconditionally_public` and stays
  behind the operator-public profile check in
  `server/middleware.rs::authenticate`, before the access-state read.
- The public surface runs no script, loads no third-party asset, and makes
  no browser-side request. Public HTML keeps `default-src 'none'` with an
  inline-style allowance and a self image source.
- The public palette is derived, never copied from a table, and a colour
  moves only when it would ship unreadable.
- The chart's categorical series palette stays unthemed; the chart's axis
  text stays at or above 12 pixels.
- The public statistics window stays fixed at 24 hours, the projection
  stays disclosure-safe, and the per-peer read budget still answers `429`
  at capacity.
- The stored page vocabulary stays at eight slugs; the documentation
  vocabulary stays at six code-owned topics; the public route set is
  unchanged.
- `local` is unchanged.
- No credential, prompt, raw body, cache key, or payment datum reaches a
  row, a log, a diagnostic, or a public page.

## 5. Scope

### In scope

- One additive migration giving `public_site_state` a theme column and one
  nullable colour column per palette role.
- The stored state, its validation, its read, and its write.
- The palette projection extended so that every role's seed is the stored
  override when one is set and the theme's projection otherwise.
- The console site editor's theme picker and colour fields, with inherited
  baselines that name the colour the page renders.
- The public stylesheet rebuilt as a pixel design system, with CSS-only
  stepped motion under a reduced-motion guard.
- The landing page rebuilt as a hero, a terminal panel, a technical ticker,
  a request-path pipeline, a transparency section, and a documentation grid.
- The statistics page and the documentation section restyled into the same
  design system.

### Explicitly out of scope

- A visitor-facing theme toggle, a per-page theme, or a light/dark switch.
- Any new public route, any new stored page slug, and any operator-editable
  documentation.
- Live figures on the landing page.
- A change to the console's own visual design.
- A web font, a sprite sheet, a third-party asset, or any script.
- A change to the statistics window, the projection, or the budget.

## 6. Required production changes

**Storage.** One additive migration, version 80, alters the
`public_site_state` singleton with nullable columns: `theme`,
`page_color`, `surface_color`, `surface_alt_color`, `text_color`,
`muted_color`, and `border_color`. Each colour column carries the same
`#rrggbb` check the existing two carry; the theme column is bounded. The
migration ledger, the checksum file, the runtime manifest's migration count,
the canonical-inventory unit test, and the build-manifest test move with
it.

**Typed configuration and state.** `PublicSiteState` and `StateUpdate` gain
the new fields. `validate_state` refuses a malformed colour and an unknown
theme name. `read_state` and `write_state` carry the new columns.

**Palette.** `theme.rs` gains `PublicPaletteOverrides` and a theme-name
resolution that inherits the console's theme when the stored name is absent
and normalises an unknown name on read. The projection's order is fixed:
the page and the surface settle first, the tinted surface is derived from
the surface and the text, and the text, the muted text, the accent, the
border, and the control boundary are then checked against the surfaces they
are read on.

**Public surface.** `site_content` resolves the stored appearance per
request and hands the palette to the shell. The landing page and the
documentation section render the new design system. The registration
fallback shell carries the same resolved palette.

**Operator surface.** The site editor gains a theme picker over the bundled
catalogue with an explicit inheritance entry, and one colour field per
role, each with an inherited-baseline hint naming the colour the page
renders.

**Docs and guards.** The API reference, the deployment guide, the
architecture review index, the dashboard deep dive, the changelog, and
`AGENTS.md` describe the stored appearance and the design system. The
M018 theme guard is revised where ADR-0021 supersedes it, and new guards
cover the appearance's storage shape and the design system's motion guard.

## 7. Ordered work packages

### Work package A — The stored appearance

Intent: the operator controls the public appearance live.

Required changes: the additive migration and every pin it moves; the
stored state, its validation, its read, and its write; the theme-name
resolution; the palette projection with overridable role seeds.

Acceptance evidence: a Rust unit test proves an override wins, an absent
override inherits, an unreadable override is moved, and a readable one is
emitted unchanged; a Rust unit test proves an unknown theme name is refused
on write and normalised on read; the canonical inventory and the build
manifest count move to 80.

### Work package B — The operator surface

Intent: the console can set the appearance.

Required changes: the theme picker, the colour fields, and the inherited
baseline hints.

Acceptance evidence: the editor renders the picker over the bundled
catalogue; a saved override renders on the public page; the hint names the
colour the page renders.

### Work package C — The design system and the landing page

Intent: the public site reads as a developer product.

Required changes: the rebuilt stylesheet; the hero, terminal, ticker,
pipeline, transparency section, and documentation grid; the pixel sprites
drawn as inline SVG rectangles; the stepped motion under a reduced-motion
guard; the statistics and documentation restyle.

Acceptance evidence: a live browser inspection of every public page in a
dark theme and a light theme; a tooling guard over the reduced-motion guard
and the absence of script and third-party assets.

### Work package D — Tests, guards, and documentation

Intent: the milestone is provable and documented.

Required changes: the Rust tests, the tooling guards, the revised M018
guard, and the documentation updates.

Acceptance evidence: the full verification matrix is green and the
documentation is accurate against the shipped code.

## 8. Failure, cancellation, restart, contention semantics

The appearance is read per request from a bounded singleton row, so it is
live and restart-free. A write is one transaction that updates the row and
inserts the audit row; a concurrent write is serialised by the shared
SQLite gate and the last writer wins, as every other public site content
write does. A malformed stored colour or an unknown stored theme is moved or
normalised on read rather than failing the request, so a hand-edited row
cannot take the public surface down. A failed read of the stored state falls
back to the published generation snapshot and the console's theme, which is
the existing behaviour. No cancellation or restart path is affected: the
appearance is not generation-bound, so a generation publication does not
change it and a restart does not lose it.

## 9. Compatibility and migration

One additive migration. Nullable columns only; no rebuild, no rewrite, no
backfill. An instance upgraded from M018 renders exactly the page it
rendered before, because an absent stored theme inherits the console's
theme and an absent stored colour inherits the theme's projection. The
existing two branding colours keep their configured baseline. No
configuration leaf is added, so the nine restart-required `public_site.*`
rows are unchanged. No route, no protocol, and no public HTML contract
changes.

## 10. Required tests

- `rust/src/theme.rs`: the existing every-theme contrast guard, extended
  with the override cases.
- `rust/src/public_site_content.rs`: the stored appearance's validation.
- `rust/tests/public_site.rs`: the served page carries the stored theme
  and colours, and an absent stored theme serves the console's theme.
- `rust/src/db/migrations.rs`: the canonical inventory count.
- `rust/tests/build_manifest.rs`: the migration count.
- `tests/tooling/test_public_site_appearance.py` (new): the appearance's
  storage shape and the migration's bounds.
- `tests/tooling/test_public_site_theme.py`: the revised M018 guard.

All Rust tests run serial with `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/api-reference.md` — the public appearance's stored roles and the
  console's editor surface.
- `docs/deployment.md` — how an operator sets the public theme and colours.
- `architecture/overview.md` — the review index's public surface row.
- `architecture/deep-dive-dashboard.md` — the editor's appearance controls.
- `CHANGELOG.md` — the milestone's user-visible surface.
- `AGENTS.md` — the public appearance's storage and the design system's
  boundary.

## 13. Acceptance criteria

- An operator can set the public site's theme and each palette role from the
  console, and the change is visible on the next public request with no
  restart.
- A stored colour that would ship unreadable is moved; a stored colour that
  already clears its floor is rendered exactly as chosen.
- The landing page renders a hero, a terminal panel, a technical ticker, a
  request-path pipeline, a transparency section, and a documentation grid.
- Every public page renders the pixel design system in a dark theme and in a
  light theme.
- Every animation is CSS-only, stepped, and disabled under a reduced-motion
  preference.
- No public page contains a script or references a third-party asset.
- The statistics window, the projection, and the read budget are unchanged,
  and the landing page reads no statistics.
- `local` is unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the stored appearance cannot be
added without a second store or a configuration leaf; the derivation cannot
hold its floors with an operator override in place; the design system cannot
be rendered without a script or a third-party asset; a migration would
require a rebuild or a rewrite of an existing table; the statistics budget
or the disclosure boundary would have to change; or the scope expands into
the console's own visual design.

## 15. Closure evidence required

The implementation commits; a requirement-to-evidence matrix over every
acceptance criterion; the exact commands run with their real results, local
or CI labelled; an invariant review; a migration and compatibility review;
a security review; the documentation evidence; the unresolved findings with
severity; the disposition; and the registry and roadmap updates.

## 16. Handoff notes

The Rust suite is serial. The migration count, the checksum ledger, the
runtime manifest, the canonical-inventory unit test, and the build-manifest
test move together. `artifacts/` is untracked and must stay out of
`git add`. The uncommitted M018 change set is the baseline for this
milestone and must not be reverted.
