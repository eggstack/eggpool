# ADR-0020: The public surface adopts the console theme system

Status: accepted

Date: 2026-12-03

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged by this record)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (console-editable public site content; unchanged by this record, and the
  eight-page vocabulary and the disclosure boundary stay in force)
- `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md`
  (the public front door; unchanged by this record)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (the public information experience; extended by this record — the visual
  refresh it recorded becomes theme-driven, and the operating-system colour
  preference it carried as a fallback palette is retired)

## Context

The public site and the operator console are two surfaces of one product, and
until now they shared nothing but a word. The console has a theme system:
fifty bundled themes under `rust/assets/dashboard/themes/*.toml`, a
`[dashboard] theme` configuration leaf, a theme picker in the console
header, and a `/static/theme.css` endpoint that projects a selected theme
into CSS custom properties. The public site has a single flat stylesheet,
`SITE_CSS` in `rust/src/public_site.rs`, whose palette is a fixed set of
twelve colour constants with one `@media(prefers-color-scheme: dark)` block
in front of it.

Three things are wrong with that arrangement, and a live inspection of an
operator-public instance on 2026-12-03 found all three.

**The public site cannot be themed at all.** An operator who picks "Nord" in
the console sees a Nord console and a public site that did not change. The
theme leaf is restart-required, so the two surfaces can be configured
apart, and nothing warns the operator that the public surface is not part of
the theme system.

**The public site's own dark palette is not readable.** The
`prefers-color-scheme: dark` block sets `--site-accent` to the same
`#2f7d5c` the light palette uses. Measured on the live instance, that
accent clears 3.64:1 against the dark page colour `#0b1117` and 3.8:1
against `--site-surface`; WCAG AA for normal text is 4.5:1. Every accent
element on every public page was failing: the "Terms of use" and "Privacy"
links in the footer, the "Already have an account? Sign in." link on the
registration page, the focus colour, and the status rule on the form card.
The primary button colour `#16202c` measured 1.03:1 against the same dark
page, so the button fill was invisible.

**The console's own form controls are unstyled.** `dashboard.css` has no
general `input`, `textarea`, or `select` rule — only rules scoped to
specific components such as `.filter-form input` and
`.period-selector select`. The site editor renders bare `<input>` and
`<textarea>` elements inside a `.panel`, so on the Cyber Red console they
render as native white boxes on a near-black surface. The editor is the one
console page whose whole job is text entry, and every field on it is a
white rectangle.

Constraints that shape the answer:

- **The console theme tokens are not AA-safe for a reading surface.** Measured
  across all fifty bundled themes, `text.primary` against the page
  colour reaches 2.45:1 (Rose Pine Dawn) and 4.34:1 (Cyber Red), the muted
  token reaches 1.96:1 (Nord), and the link token reaches 1.77:1 (Noctis
  Lilac). The console is an operator surface with dense tables where a
  borderline row label is tolerable; a public reading surface is not.
- **The theme system is currently a console-private module.** It lives at
  `rust/src/server/dashboard/theme.rs`, and the console's own status pills
  already had to be *derived* rather than copied: `theme_pill_color` moves
  each semantic token to a lightness that clears 4.5:1 against the theme's
  card background, because "several bundled themes give `text.success` a mid
  tone on a near-white card". The derivation machinery already exists.
- **The chart needs six distinguishable series.** The public statistics chart
  is a stacked bar chart with six categorical series. A theme has to supply
  six hue-distinct colours for that, and a monochrome theme such as Cyber
  Red cannot.
- **The operator's own branding must stay authoritative.** ADR-0017 made the
  brand name, tagline, colours, and assets operator-editable, with an
  embedded default behind them. A theme must not silently overwrite a colour
  the operator chose.
- **No configuration leaf, no migration, and no stored state** is the pattern
  M005 to M017 established for this surface. `[dashboard] theme` already
  exists and is already restart-required; it is the switch.
- **The public surface is unauthenticated.** Every byte it serves is
  attacker-visible, and a public page must not depend on a browser-side
  request, a script, or a third-party asset.

## Decision drivers

- The public site and the console must look like one product, and one switch
  must control both.
- A public reading surface must clear WCAG AA for text and WCAG 1.4.11 for
  the boundaries that carry meaning, in every bundled theme and in both
  operating-system colour preferences.
- An operator's explicit branding colour must win over a theme, and must
  still be readable when it wins.
- An unset branding colour must be distinguishable from a chosen one.
- The console's own form controls must be themed, because the console editor
  is a text-entry surface.
- The chart must keep six distinguishable series.
- `local` must not change, and the public surface must stay server-rendered
  with no script and no third-party asset.
- No configuration leaf, no migration, and no stored state.

## Considered options

### Option A — Keep two palettes and fix the dark block's contrast by hand

Edit the `prefers-color-scheme: dark` block in `SITE_CSS` so the accent and
the primary clear AA against the dark page colours, and leave the console's
theme system alone.

This fixes the two measured contrast failures and costs almost nothing. It
does not deliver the direction that started this work: the public site still
cannot be themed, an operator still sees two unrelated designs, and the same
class of defect returns the next time a colour is added. It also leaves the
console's unstyled form controls untouched, because they are a different
surface.

### Option B — Serve the console stylesheet and theme endpoint on the public surface

Mount `/static/theme.css` and reuse `dashboard.css` for the public pages.

The console stylesheet is built for a dense operator dashboard: a monospace
type stack, a fixed left navigation, a scanline overlay, and a background
watermark. The public surface is a server-rendered reading surface with no
script, no navigation drawer, and a strict content security policy that
forbids script by default. Reusing it would mean restyling the public pages
into the console's shape, which is the opposite of what a public site is.
The two surfaces share a palette, not a layout.

### Option C — Copy the theme tokens onto the public surface verbatim

Read the selected theme's tokens and emit them as the public site's CSS
variables.

This is the smallest possible implementation, and it is what makes the
console's own themes unusable on a public surface: the raw tokens are not
AA-safe for reading, as measured above. A public page that ships a 1.96:1
muted label or a 2.45:1 body colour is a defect that is worse than the
unthemed page it replaced, because it is now the operator's explicit choice.

### Option D — Project the theme onto the public surface through a derived palette

Keep the theme system's tokens as the *source*, and derive a public palette
from them: each public role takes the console token for that role, and a
colour that would ship unreadable is moved to the nearest readable colour
using the derivation machinery the console already has for its status pills.
The public surface then renders the console's palette by construction, and
the derivation guarantees the reading floors in every bundled theme.

This is more code than Option C, and it needs one rule that must be stated
plainly: *a colour is only moved when it would otherwise ship unreadable*,
so a theme that is already readable is reproduced faithfully.

### Option E — Add a second theme configuration leaf for the public surface

Add `[public_site] theme` beside `[dashboard] theme` so an operator can
theme the two surfaces apart.

This is the most flexible option and the least safe one: it creates two
authorities for one visual identity, adds a restart-required configuration
leaf and a reload-policy row, and makes "which theme is the public site?"
a question an operator has to answer. The public site and the console are
one product; one leaf should control both.

## Decision

1. **The theme system becomes a shared crate-level module.** It moves from
   `rust/src/server/dashboard/theme.rs` to `rust/src/theme.rs` and is
   declared as `pub mod theme;`. The console's behaviour is unchanged: the
   same tokens, the same `/static/theme.css` output, the same theme picker,
   and the same `selected_theme` normalisation. The bundled theme assets
   stay at `rust/assets/dashboard/themes/`, because moving them would
   change the release artifact manifest and the pinned build-manifest test
   for no functional gain.

2. **The theme is the single palette source for the public surface.**
   `[dashboard] theme` selects the palette for the console *and* for the
   public site, and the public stylesheet's `@media(prefers-color-scheme:
   dark)` block is retired. The theme block also sets `color-scheme`, so
   a native control matches the theme rather than the operating system's
   preference. Two palettes that can disagree are the defect this record
   exists to remove.

3. **The public palette is derived, never copied.** Each public role is
   projected from the console token that already carries that role:
   the page, card, chip, text, muted, border, link, and primary-button
   tokens of the selected theme. The public surface therefore renders the
   console's palette by construction.

4. **A colour is moved only when it would otherwise ship unreadable.**
   Text, muted text, and the accent are held at 4.5:1 against the page, the
   card, and the tinted surface they sit on; a control boundary is held at
   3:1 against the page; the text on a filled button is held at 4.5:1
   against that button's fill. A colour that already clears its floor is
   emitted unchanged. The movement is the nearest one that clears the
   floor, computed with the same luminance and lightening machinery the
   console already uses for its status pills.

5. **An operator's explicit branding colour wins, and is checked the same
   way.** A configured or stored `primary_color` or `accent_color` is
   used in preference to the theme's, and is moved to the nearest readable
   colour only if it would otherwise ship unreadable against the theme's
   surfaces. The theme never overwrites a colour the operator chose.

6. **An unset branding colour is inherited from the theme.** The embedded
   default primary and accent constants are retired as palette defaults:
   an unset colour is now empty, so the theme supplies it, and "the
   operator never chose one" stays distinguishable from "the operator chose
   this one". The console editor's "Inherited baseline" hint for an unset
   colour names the theme's value rather than a hard-coded constant.

7. **The chart's categorical series palette is not themed.** The six
   `--chart-1` … `--chart-6` values stay as they are. A stacked chart
   needs six hue-distinct series; a monochrome theme cannot supply them,
   and a single-hue ramp would put adjacent segments below the 3:1
   non-text floor. The chart's *axis* text, its grid, and its legend take
   the theme's muted and border colours, because those are text and rules
   rather than series.

8. **The chart's axis text is at least 12 pixels.** The public stylesheet
   rendered the chart's axis labels at 11 pixels, below the size the rest of
   the surface uses. The floor is 12 pixels, applied in the stylesheet.

9. **The console's form controls are themed generically.**
   `dashboard.css` gains general `input`, `textarea`, and `select`
   rules built from the theme's own tokens, excluding checkboxes, radio
   buttons, and hidden inputs, and leaving the existing component-scoped
   rules to win on the components that already have them.

10. **The public surface stays server-rendered and script-free.** The theme
    is projected into the inline stylesheet the page already carries. No
    script, no third-party asset, no browser-side request, and no new
    public route are added.

11. **The fallback shell carries the theme too.** The registration
    document's fallback path, used when the branding snapshot is
    unavailable, emits the same theme block, so a fallback page is not the
    one page on the surface that keeps the old palette.

12. **No configuration leaf, no migration, and no stored state.**
    `[dashboard] theme` is the only switch, exactly as M005 decided for the
    public site.

## Recorded assumptions

- An operator running an operator-public instance wants the public site and
  the console to look like one product. That is the direction this record
  implements, and the console's theme is the visible expression of it.
- The console's themes are the product's design language even though they
  were authored for an operator surface. Projecting them is the cheapest
  way to give the public surface a designed look, and the derivation keeps
  them readable.
- A public surface may be dark. The console is dark by default, and a
  public site that follows the theme follows it into the dark.
- The operating system's colour preference is no longer a palette source.
  A visitor's operating-system setting is not the operator's brand, and
  honouring it was what produced the unreadable dark palette.

## Consequences

### Positive

- One switch controls both surfaces, and the public site can no longer drift
  from the console.
- Every public page in every bundled theme clears WCAG AA for text, because
  the palette is derived against a floor rather than copied and hoped for.
- The console's site editor no longer renders native white boxes on a dark
  theme.
- The public surface gains a designed palette — a raised card colour, a
  tinted tile, a control boundary, and a button treatment — instead of a
  flat set of twelve constants.
- No new storage, no new configuration, and no new migration.

### Negative

- The public site's appearance now depends on the console's theme leaf, so
  an operator who themed the console for a dark operator workflow also gets
  a dark public site. That is the intent, but it is a visible coupling.
- The palette is derived rather than literal, so the public site's colours
  are not exactly the theme's colours. A theme that is already readable is
  reproduced faithfully; one that is not is moved.
- The operating-system colour preference is no longer honoured on the
  public surface. A visitor who prefers light mode gets the theme's mode.
- The embedded default primary and accent colours are retired, so an
  operator who relied on the default navy-and-green public palette without
  configuring one now sees the theme's palette.

### Neutral or deferred

- The theme picker stays in the console; the public surface does not
  offer one, and no public route is added for it.
- The chart's series palette is unchanged and remains a design constant.
- The console's layout, navigation, and markup are unchanged; only the
  form controls are themed.
- Per-page theming, a second public theme leaf, and a light/dark toggle for
  visitors stay out of scope.

## Compatibility and migration

No migration, no configuration leaf, no stored state, and no protocol change.
No public route is added, removed, or changed.

`local` mounts no public route and reads no public site row, so it is
unchanged. An operator-public instance that configured no branding colour
now renders the theme's palette instead of the embedded navy-and-green
defaults; an instance that configured one keeps it.

The console is unchanged except for the form-control rules, which are
presentational. `/static/theme.css` serves the same bytes for the same
theme name.

## Security and reliability implications

The public surface's content security policy is unchanged: no script, no
third-party asset, and a strict `default-src 'none'`. The theme is
projected into the inline stylesheet the page already carries, so the change
adds no network request, no browser-side computation, and no new attack
surface.

The derivation is a pure function of the bundled theme assets, computed per
request from a small constant-size token set. It adds no state, no lock, no
storage, and no unbounded read. The theme name is normalised by the same
`selected_theme` function the console uses, so an unknown name resolves to
the default theme rather than to an empty stylesheet.

The public surface keeps its existing gates: the profile-gated mount, the
profile-aware predicate before the access-state read, and its continued
exclusion from the profile-blind unconditional-public list. No credential,
secret, prompt, raw body, or payment datum is involved in any of this.

## Verification

- A Rust unit test proves that every bundled theme's public palette clears
  4.5:1 for text, muted text, and the accent against the page, the card,
  and the tinted surface, and 3:1 for the control boundary against the
  page, and that the text on each filled button clears 4.5:1 against that
  button's fill.
- A Rust unit test proves that a colour which already clears its floor is
  emitted unchanged, and that a colour which does not is moved.
- A Rust unit test proves that an operator's explicit branding colour wins
  over the theme's, and that an unset branding colour inherits the theme's.
- An HTTP-level test proves that a served public page carries the theme
  block, and that its accent clears 4.5:1 against the page colour the
  block declares.
- A tooling guard proves that the public stylesheet no longer carries a
  `prefers-color-scheme` block, that the chart's axis text is at least 12
  pixels, and that the console stylesheet themes the generic form
  controls.
- A live operator-public instance is inspected in a browser: the public
  pages, the registration page, and the console's site editor render with
  the theme's palette, no public page has a contrast failure, and the
  editor's fields are themed rather than native.

## Supersession

None. This record extends ADR-0019 and changes no decision in ADR-0013,
ADR-0017, or ADR-0018.
