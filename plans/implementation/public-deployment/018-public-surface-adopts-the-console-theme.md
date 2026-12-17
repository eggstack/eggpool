# Public Deployment Milestone 018 — The public surface adopts the console theme

Status: implemented

Repository baseline: `abbc3966` on branch `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`
- `plans/subsystems/public-deployment-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13–14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md` (accepted)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` (extended: the visual refresh becomes theme-driven and the operating-system colour preference is retired)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (unchanged; the eight-page vocabulary and the disclosure boundary stay in force)

Primary class: capability

## 1. Objective

Give the public surface the console's look and feel through the theme system
EggPool already has, and fix the three styling defects a live inspection
found: the unreadable dark-mode accent and primary, the 11-pixel chart axis
text, and the console's unstyled form controls.

## 2. Why this milestone is ready

Hard dependency M005 (public site surface) is closed, M015 (console-editable
public site and public stats) is closed, M016 (the public front door) is
closed, and M017 (the public information experience) is closed. ADR-0020 is
accepted. The theme system it consumes already exists and already ships in
the release artifact; this milestone moves it, projects it, and fixes the
defects.

## 3. Current implementation evidence

- `rust/src/server/dashboard/theme.rs` holds the theme system: the bundled
  theme list, `selected_theme`, `theme_variables`, the luminance and
  lightening machinery, and `theme_pill_color`, the existing
  readability derivation.
- `rust/assets/dashboard/themes/*.toml` holds the fifty bundled
  themes, and `rust/assets/dashboard/static/dashboard.css` holds the
  console stylesheet.
- `rust/src/public_site.rs` holds `SITE_CSS`, the embedded default
  palette, and the branding snapshot resolution.
- `rust/src/server/public_site.rs` holds `render_shell`, the ten call
  sites that render a public page, and the `theme_color` helper that
  resolves the operator's branding colour.
- `rust/src/server/registration.rs` holds the fallback shell.
- `rust/src/server/dashboard/render/site.rs` holds the console site editor,
  whose bare `<input>` and `<textarea>` elements have no stylesheet rule.

Known gaps at baseline: the public surface cannot be themed; the public
stylesheet's dark block ships a 3.64:1 accent; the chart's axis text is 11
pixels; the console's generic form controls are unstyled.

## 4. Invariants that must not regress

- `local` mounts no public route, reads no public site row, and answers an
  anonymous root with the sign-in handoff exactly as before.
- The public site stays out of `is_unconditionally_public`.
- The public early return in `authenticate` stays before the access-state
  read.
- The console's `/static/theme.css` output for a given theme name does not
  change.
- The stored page vocabulary stays exactly the eight slugs, and the console
  editor keeps its grammar.
- The public surface stores no secret, prompt, raw body, or payment data,
  and no public page gains script or a third-party asset.
- The chart's series palette and the statistics window are unchanged.

## 5. Scope

### In scope

- The theme system moves to a shared crate-level module.
- A derived public palette, with a readability floor per role.
- The public stylesheet takes its palette from the theme and retires its
  `prefers-color-scheme` block.
- The operator's branding colour wins over the theme and is checked the
  same way; an unset branding colour inherits the theme's.
- Generic themed form controls in the console stylesheet.
- The chart's axis text floor, and the palette's control boundary.
- Rust tests, tooling guards, and documentation updates.

### Explicitly out of scope

- A theme picker on the public surface, and any new public route.
- Theming the chart's categorical series.
- Per-page theming, a second theme configuration leaf, and a visitor-facing
  light/dark toggle.
- Changing the console's layout, navigation, or markup.
- Honouring the operating-system colour preference on the public surface.

## 6. Required production changes

**Storage and migrations.** None. The migration directory stays at
seventy-nine files and no checksum or runtime-manifest entry changes.

**Configuration.** No new leaf. `[dashboard] theme` is the switch, and it
is already restart-required.

**The theme module.** `rust/src/server/dashboard/theme.rs` moves to
`rust/src/theme.rs` and is declared as `pub mod theme;`. The console's
`mod theme;` and `use theme::*;` become `use crate::theme::*;`. The
console's token output is byte-identical.

**The public palette.** A new `PublicPalette` type in `rust/src/theme.rs`
projects the selected theme's tokens onto the public surface's roles, with
one floor per role: 4.5:1 for text, muted text, and the accent; 3:1 for the
control boundary; 4.5:1 for the text on a filled button. A colour that
already clears its floor is emitted unchanged; a colour that does not is
moved to the nearest one that does, using the module's existing luminance,
lightening, and darkening machinery.

**The public stylesheet.** `SITE_CSS` drops its
`@media(prefers-color-scheme: dark)` block, gains
`--site-primary-text`, `--site-accent-text`, and
`--site-control-border`, and the button and form-control rules follow the
new tokens. The chart's axis text moves from 11 pixels to 12.

**The renderer.** `render_shell` emits the theme block after the
stylesheet, then the operator's branding override when one is set. The
branding snapshot's default primary and accent become empty when the
operator configured none, so the theme supplies them. The registration
fallback shell emits the same theme block.

**The console stylesheet.** `dashboard.css` gains general `input`,
`textarea`, and `select` rules built from the theme tokens, excluding
checkboxes, radio buttons, and hidden inputs.

## 7. Security and privacy review

- The public surface's content security policy is unchanged: no script, no
  third-party asset, `default-src 'none'`.
- The theme is projected into the inline stylesheet the page already
  carries. No new request, no new route, no new state.
- The derivation reads only the bundled theme assets and computes a
  constant-size token set. It adds no storage, no lock, and no unbounded
  read.
- The theme name is normalised by `selected_theme`, so an unknown name
  resolves to the default theme rather than to an empty stylesheet.
- No credential, secret, prompt, raw body, or payment datum enters the
  palette, the stylesheet, or any diagnostic.
- The public gates, the profile-aware predicate, and the exclusion from
  the profile-blind unconditional-public list are untouched.

## 8. Failure, cancellation, restart, contention semantics

The palette is a pure function of the bundled theme assets: no partial
state, no writer, no cancellation boundary. A theme whose asset were
missing would resolve to the default theme through `selected_theme`, and
the fallback shell carries the same block, so no page renders with an empty
palette.

The console's own lifecycle is unchanged: the theme leaf is restart-required
and the public surface reads the same validated configuration the router
was built from, so the two cannot disagree under one process.

## 9. Compatibility and migration

Backward compatible. No migration, no configuration leaf, no stored state,
no protocol change, and no new public route. `local` is unchanged. The
console is unchanged except for the presentational form-control rules.

## 10. Required tests

- `rust/src/theme.rs` (unit): every bundled theme's public palette clears
  4.5:1 for text, muted text, and the accent against the page, the card,
  and the tinted surface, and 3:1 for the control boundary against the
  page; the text on each filled button clears 4.5:1 against its fill; a
  colour that already clears its floor is unchanged; a colour that does not
  is moved.
- `rust/tests/public_site.rs`: a served public page carries the theme
  block; its accent clears 4.5:1 against the page colour the block
  declares; the chart's axis text is at least 12 pixels.
- `tests/tooling/test_public_site_surface.py` (extended): the public
  stylesheet carries no `prefers-color-scheme` block; the chart's axis
  text is at least 12 pixels; the console stylesheet themes the generic
  form controls and excludes checkboxes, radio buttons, and hidden inputs.

All Rust tests run serial (`--test-threads=1`).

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

Plus the narrowest focused target for the change. The closure record must
state which commands were run and their results.

## 12. Documentation updates

- `docs/deployment.md`: the public surface follows the console theme, and
  the branding colour is inherited from the theme when it is unset.
- `docs/api-reference.md`: the public pages carry the theme block.
- `architecture/overview.md`: the module map gains the shared theme
  module.
- `architecture/deep-dive-on-prem-user-access.md`: the public surface's
  palette is derived from the console theme.
- `AGENTS.md`: the public-surface conventions gain the theme projection
  and the console form-control rule.
- `CHANGELOG.md`: an Unreleased entry.

## 13. Acceptance criteria

1. A public page served under an operator-public profile carries the
   selected theme's palette, and the console's `/static/theme.css` for the
   same theme is unchanged.
2. Every bundled theme's public palette clears 4.5:1 for text, muted text,
   and the accent against every surface they sit on, and 3:1 for the
   control boundary against the page.
3. An operator's explicitly configured branding colour is used in
   preference to the theme's, and is moved only when it would otherwise
   ship unreadable.
4. An unset branding colour inherits the theme's, and the console editor
   says so in its inherited-baseline hint.
5. The public stylesheet carries no `prefers-color-scheme` block, and the
   chart's axis text is at least 12 pixels.
6. The console's generic form controls are themed, and the site editor
   shows no native white input.
7. A `local` instance is behaviourally identical to the baseline.

## 14. Stop conditions

Stop and report rather than improvise when: the derivation would have to
copy a theme's raw tokens instead of projecting them; the chart's series
palette would have to be themed; a migration or a configuration leaf would
be required; the public surface would need script or a third-party asset;
a new public route would be required; the `local` profile would change; or
the work would move into another subsystem.

## 15. Closure evidence required

The closure record must contain: the requirement-to-evidence matrix for
ADR-0020's twelve decisions; the exact verification commands and their
results; the measured contrast of every public text role in the live
instance, in the theme that instance uses; the live observation of the
console site editor's form controls; the `local` counter-check; a
statement that no migration, configuration leaf, or stored state was added;
and any unresolved finding with a severity tag.

## 16. Handoff notes

Rust tests are serial. `artifacts/` stays untracked and must be excluded
from `git add`. The working tree holds the uncommitted theme-module move;
preserve it, and do not commit or push unless asked.
