# Public Deployment Milestone 020 — The public surface owns its default palette, its type system, and its reading rhythm

Status: implemented

Repository baseline: `abbc3966` plus the uncommitted M018 and M019 change sets

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-20--the-public-surface-owns-its-default-palette-its-type-system-and-its-reading-rhythm`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`
  (accepted; supersedes ADR-0021 decision 2)
- `plans/adrs/ADR-0021-public-appearance-is-operator-stored-and-rendered-through-a-pixel-design-system.md`
  (decisions 1, 3, 4, 5, 6, 7, and 8 remain in force)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`

Primary class: capability

## 1. Objective

One bounded outcome: an instance that has never been edited in the console
renders a composed public face — a designed default palette, a type system
split by role, three elevation tiers with a scarce raised tier, and a band
rhythm — while every capability M019 established stays available, including
"match the console theme" as an explicit choice.

## 2. Why this milestone is ready

M017, M018, and M019 are closed. ADR-0022 is accepted and supersedes exactly
one rule: ADR-0021 decision 2's inheritance of the console theme for an
absent stored value. The M019 mechanism — one stored theme name, one nullable
colour column per role, one readability derivation, no configuration leaf, no
second store — is unchanged, so this milestone changes a default and a
presentation, not a storage model.

M011, M013, and the rest of the public-deployment roadmap are unaffected; no
plan outside this subsystem declares a dependency on this milestone.

## 3. Current implementation evidence

- `rust/src/theme.rs` — `THEME_NAMES`, `selected_theme`,
  `resolve_public_theme`, `PublicPalette`, `PublicPaletteOverrides`,
  `public_palette`, `public_palette_css`, and the derivation that holds
  4.5:1 for text, muted text, and accent, 3:1 for the control boundary, 4.5:1
  for text on a filled control, and 1.15:1 for a hairline.
- `rust/src/public_site.rs` — `SITE_CSS`, the public stylesheet.
- `rust/src/public_site_content.rs` — `PublicSiteState`, `validate_state`,
  `appearance_overrides`, `effective_branding`.
- `rust/src/server/public_site.rs` — `site_content`, `render_shell`,
  `render_home`, `render_ticker`, `render_pipeline`,
  `render_transparency`, `pixel_sprite`, `brand_sprite`,
  `arrow_sprite`, and `render_footer`.
- `rust/src/server/dashboard/render/site.rs` — `theme_select` and the
  colour fields.
- `tests/tooling/test_public_site_appearance.py` and
  `tests/tooling/test_public_site_theme.py` — the guards that encode the
  superseded inheritance rule and the retired page-wide grid.

## 4. Invariants that must not regress

- The public route set, the three public gates, and the operator-public
  profile check are unchanged, and the public surface stays out of
  `is_unconditionally_public`.
- The stored page vocabulary stays at eight slugs; the documentation
  vocabulary stays at six code-owned topics.
- No configuration leaf is added for the appearance, and no second
  appearance store is created.
- An operator-stored colour is still a seed for the same derivation, and a
  stored colour that clears its floor is still emitted unchanged.
- Every floor is unchanged: 4.5:1 text, 4.5:1 muted, 4.5:1 accent, 3:1
  control boundary, 4.5:1 filled-control text, 1.15:1 hairline.
- No public page carries a script, a third-party asset, an external font, or
  a `prefers-color-scheme` palette source.
- Every animation is CSS-only, stepped, and declared inside the
  reduced-motion guard.
- The landing page reads no statistics; the fixed 24-hour window, the
  disclosure-safe projection, and the per-peer read budget are unchanged.
- `local` behaviour is unchanged.

## 5. Scope

In scope: the default palette, the chroma cap for theme-projected neutrals,
the stored theme vocabulary and its editor, the public stylesheet, the public
shell, the landing-page structure, the footer and navigation information
architecture, focus and skip-link accessibility, and the guards and tests
that encode all of it.

Out of scope: a live unauthenticated model catalogue (a disclosure decision,
not a presentation one); a public status or uptime route; a web font; a sprite
sheet; any script; the chart's categorical series palette; the public stats
projection; and any change to the gate, the route set, or the page
vocabulary.

## 6. Required production changes

1. `rust/src/theme.rs` — a code-owned default seed palette, a
   `PublicPaletteName` resolution over the three stored states, and a
   saturation cap applied to theme-projected neutral roles.
2. `rust/src/public_site_content.rs` — accept the `console` literal in
   `validate_state`, with the same bounded shape it applies today.
3. `rust/src/server/dashboard/render/site.rs` — the picker offers "Public
   default", "Match the console theme", and the bundled catalogue, and the
   rendered-baseline hints follow the resolved palette.
4. `rust/src/public_site.rs` — the stylesheet: type split, three elevation
   tiers, band ground, one grid band, focus rings, skip link, 44px targets,
   one-row scrolling navigation at narrow widths.
5. `rust/src/server/public_site.rs` — the shell (skip link, primary
   navigation, footer columns) and the landing page (hero, specification
   strip, terminal with a request block and a response block, request path,
   transparency band, documentation grid, closing prose).

## 7. Ordered work packages

- **S1 — palette, type, elevation.** The default seed palette and its
  resolution; the chroma cap; the type split; the elevation tiers. Largest
  visual delta, smallest structural risk.
- **S2 — rhythm and hero.** Band ground, the display scale, the hero
  restructure, the specification strip, the terminal split.
- **S3 — information architecture.** Primary navigation, footer columns, the
  models discovery band, the transparency band promoted above the card grid,
  and a three-column card grid with no orphan row.
- **S4 — polish and access.** Focus rings, skip link, 44px targets, the
  one-row navigation, the retired grid wallpaper, sprite sizing, and the
  card and table treatments.

## 8. Failure, cancellation, restart, contention semantics

The palette projection is total and returns a value for every stored state.
An unreadable row normalises instead of failing the generation, which is
M019's behaviour and is unchanged. No new I/O, no new lock, no new task: the
appearance is read per request from the same snapshot, so a reload or restart
changes nothing about this milestone. The default seed table is a constant,
so it cannot fail at runtime.

## 9. Compatibility and migration

No migration. The stored theme column already exists (v80). An existing row
that names a bundled theme renders as before; an existing row that is empty
now renders the public default instead of the console theme; an existing row
that names something unknown normalises to the public default. The console
editor's stored vocabulary grows by one literal.

## 10. Required tests

- `theme.rs` unit tests: the default palette clears every floor; the accent
  is its only saturated role; the chroma cap binds a themed neutral and does
  not bind a stored colour; the three stored states resolve as decided,
  including an unknown name.
- `public_site_content.rs` unit tests: `console` validates, an unknown name
  is still refused on write, and the colour shape rule is unchanged.
- `rust/tests/public_site.rs`: the shell carries the skip link and the
  focus rule; the landing page carries the specification strip and both
  terminal blocks; the navigation carries at most the primary items.
- Tooling guards: the default palette is code-owned; no configuration leaf
  and no second store; the editor offers the public default and the console
  match; no display text-shadow; mono only in the label and code rules;
  `:focus-visible` and the skip link present; every animation inside the
  reduced-motion guard and stepped.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

`docs/api-reference.md` (the appearance section and the colour-role table),
`docs/deployment.md` (the public appearance paragraph),
`architecture/overview.md` (the public-surface row), and
`architecture/deep-dive-dashboard.md` (the appearance editor), plus
`CHANGELOG.md` and `AGENTS.md` where the convention text names the
superseded rule.

## 13. Acceptance criteria

- An instance with an empty stored theme renders a page whose canvas, ink,
  and rules are neutral and whose accent is the only saturated hue.
- Selecting "Match the console theme" reproduces the console's palette, with
  its neutrals capped, and selecting a bundled theme renders that theme the
  same way.
- A stored colour that clears its floor is served byte-for-byte, and a stored
  colour that does not is moved.
- No landing-page heading is monospace; no element carries a display
  text-shadow; at most four raised elements render in a viewport.
- Every interactive element shows a focus ring, the shell carries a skip
  link, and no target is under 44px.
- The page has no horizontal overflow at desktop width and the navigation
  stays on one row at 390px.
- The full matrix is green, and the live fixture is inspected with the
  default palette, a bundled theme, and the console match.

## 14. Stop conditions

Stop and record rather than proceed if: the default palette cannot clear the
floors without becoming a fixed colour table with no derivation; the chroma
cap changes a stored colour's rendered value; a gate, a route, or a slug
would have to change; or a public page would have to carry a script, a web
font, or a third-party asset to reach the design.

## 15. Closure evidence required

A closure record at `plans/closure/public-deployment/020-status.md` with the
requirement-to-evidence matrix, the production evidence per file, the
verification commands and their results, the invariant review, the security
and disclosure review, the documentation updates, and the roadmap and
registry disposition.

## 16. Handoff notes

The pixel geometry language (square corners, 1px and 2px rules, hard offset
shadow, stepped motion, server-drawn sprites) is retained deliberately: it is
the identity, and this milestone changes where it is spent rather than what
it is. The single riskiest edit is the chroma cap, because it changes a
rendered value for every themed instance; its guard is the stored-colour test
that asserts an operator's colour is unaffected.
