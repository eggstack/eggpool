# ADR-0026: The public surface adopts a precision design system

Status: accepted

Date: 2026-12-06

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (the stored page vocabulary and the disclosure boundary; unchanged by this
  record)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (the public information experience; decision 9's visual refresh is the design
  system this record replaces)
- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md`
  (the shared theme module and the derived palette; unchanged by this record)
- `plans/adrs/ADR-0021-public-appearance-is-operator-stored-and-rendered-through-a-pixel-design-system.md`
  (**decision 4 is superseded by this record** — decisions 1, 2, 3, 5, 6, 7 and
  8 stay in force)
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`
  (**decisions 5 and 6 are superseded by this record**, and decision 8 is
  refined — decisions 1, 2, 3, 4, 7 and 9 stay in force)
- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`
  (the declared origin and the discovery artefacts; unchanged by this record)

## Context

The public surface renders through a pixel design system. Its geometry is
hard offset shadows, inset bevels, square corners, a sixteen-pixel grid
wallpaper on banded grounds, scanlines over the request example, a marquee
ticker, and pixel sprites standing in for icons. ADR-0021 established that
system and ADR-0022 refined it: the palette became code-owned, the type split
by role, the raised tier made scarce, the band rhythm made structural, and
the identity moved from wallpaper to structure.

Operator direction on 2026-12-06 asked for the public face of this inference
service to be substantially improved in style, usability and appearance, to
feel premium and targeted at developers, and to be optimised for mobile
viewing. The direction was asked against the rendered surface and was given
with the pixel register named as the obstacle: a marquee ticker, a scanline
terminal, bevel-and-shadow chrome on every panel, and pixel icons are the
vocabulary of a retro developer toy, and a surface built on them reads as a
novelty rather than as a product a team would put in front of its users. The
direction chose a precision-modern register, keeping the brand mark as the one
pixel accent.

The consequences of that choice reach the decisions that produced the current
geometry. The parts of the surface that were doing real work are not the
pixel parts: the theme-projected palette, the type split, the scarcity of the
raised tier, the band rhythm, the forty-four pixel target floor, the focus
ring, the skip link, the script-free posture, the server-rendered assets, and
the brand mark. Those stay. The ornamental register goes.

## Decision drivers

- The public face is the first screen of a product a developer judges on
  protocol, figures and honesty, and it has to read as a product.
- The design must survive all fifty bundled themes, light ones included, so
  the aesthetic cannot be carried by a fixed palette.
- The surface is unauthenticated and server-rendered: no script, no font
  download, no third-party asset, and no browser-side request anywhere but
  this instance.
- Every interactive element keeps a visible focus ring, a forty-four pixel
  target, and a skip link.
- Motion stays CSS-only and stays inside a reduced-motion guard.
- The palette projection, the stored appearance, and the three public gates
  are unchanged.

## Considered options

### Option A — Keep the pixel system and raise its craft

Improve the type scale, the spacing rhythm, the card design, the code blocks
and the mobile layout without leaving the register.

This is the cheapest and the least disruptive: it keeps ADR-0021 decision 4
and every tooling guard that encodes it. It also leaves the marquee, the
scanlines, the bevels and the pixel icons in place, which is the part the
operator named as the obstacle. Rejected as the primary answer, and retained
as the set of properties worth carrying forward.

### Option B — A precision-modern system with one pixel accent

Replace the ornamental register with quiet surfaces, hairline rules, a
typographic scale, restrained depth, and generous rhythm, and keep the
server-drawn brand mark as the single pixel accent.

This is the option this record selects. It removes the chrome that made the
surface read as a toy, keeps everything that was doing work, and stays inside
the constraints the surface has always had.

### Option C — A second hand-written palette

Rejected: ADR-0022 already established one palette source, and a second
hand-written palette is the failure this subsystem has removed twice.

### Option D — A web font and a client-side animation library

Rejected: both break the public content security policy, which is
`default-src 'none'` with an inline-style allowance and a self image source.
The public surface runs no script and loads nothing.

## Decision

### 1. The design system is precision-modern, and the brand mark is the pixel accent

The public stylesheet declares a token-driven design system: a spacing scale,
a type scale, hairline rules, a radius scale, two elevation tiers, and a
reading measure. The brand mark remains a server-drawn pixel sprite and
remains the one element of the surface drawn as pixel art. It is the product's
mark, it is also the fallback favicon, and a mark that changes register with
the surrounding chrome stops being a mark.

### 2. Surfaces are quiet, and the rules are hairlines

The canvas, the card surface and the tinted surface are the three grounds the
palette already defines. Panels are separated by a one-pixel rule rather than
by a bevel or an offset shadow. Corners are rounded on a small radius scale
rather than square. A band is a change of ground, not a texture: the
sixteen-pixel grid wallpaper is retired, and a band is distinguished by its
own surface colour, a hairline, and vertical rhythm.

### 3. Two elevation tiers, and the raised one is scarce

The hard four-pixel offset shadow is retired. A panel is a hairline and no
shadow; a raised element is a soft, wide, low-opacity shadow. At most four
raised rules render in one viewport, exactly as ADR-0022 decision 5 decided.
The raised tier is the hero, the request example, the filled primary action,
and at most one band accent.

### 4. The type system is split by role, and the display scale is typographic

ADR-0022 decision 4 stays in force: display and body text use the UI sans
stack, and monospace is reserved for code, protocol labels, metrics, table
headers and navigation. The display scale becomes typographic: a tight
negative tracking, a fluid size between a phone and a desktop, balanced
wrapping, and no text shadow. Body text sits at seventeen pixels on a
sixty-eight character measure.

### 5. The motion vocabulary is subtle, and it is still guarded

Motion is CSS-only and still lives entirely inside
`@media (prefers-reduced-motion: no-preference)`. The stepped vocabulary is
retired in favour of short, calm transitions: a soft entrance on the hero
and a caret in the request example. No information is conveyed by motion
alone, so a visitor who asked for reduced motion loses no content. The
terminal caret's blink is replaced by a still caret.

### 6. The ornaments are retired

The marquee ticker, the scanline overlay, the pixel grid wallpaper, the pixel
arrow sprite and the pixel beacon are removed. The capability list the ticker
carried becomes a static, wrapped row, because a moving strip of claims is
read as decoration and the claims themselves are the content. The pipeline's
arrows become ordinary SVG chevrons rather than pixel sprites.

### 7. The public surface is mobile-first and stays script-free

The surface is composed for a narrow viewport first. The hero collapses to
one column, the navigation scrolls on one row, tables and charts scroll inside
their own bounded scrollers, the documentation sidebar becomes a horizontal
chip row, and every target is at least forty-four pixels in its smallest
dimension. No page under `/site` executes script, loads a third-party asset,
or makes a browser-side request anywhere but this instance.

### 8. Everything the public surface already guarantees stays

The palette projection and the stored appearance, the three public gates, the
front door, the route set, the eight stored page slugs, the six code-owned
documentation topics, the disclosure boundary, the statistics read budget and
its two fixed windows, the content security policy, and `local` behaviour are
all unchanged. No configuration leaf is added and no stored state is added.

## Recorded assumptions

- A developer-facing gateway is judged on the protocol, the figures and the
  honesty of the operator. A surface that reads as a novelty loses that
  judgement before the content is read.
- The brand mark is an identity element rather than an aesthetic one, so it
  is exempt from the register change.
- Fifty bundled themes must all look right, so the geometry is expressed in
  tokens and palette roles rather than in fixed colours.

## Consequences

### Positive

- The public face reads as a product surface in every bundled theme.
- The removal of the marquee, the scanlines and the per-panel shadow chrome
  removes three sources of visual noise that no amount of craft could fix.
- The type scale, the rhythm and the code treatment carry the developer
  audience directly.
- The mobile surface is composed rather than reflowed.

### Negative

- The pixel register is retired, so an operator who liked the previous
  surface will see a different one.
- The tooling guards that encoded the pixel geometry are revised, and the
  motion guard stops requiring stepped keyframes.
- The brand mark is now the only pixel element, so the surface carries less
  of the old identity.

### Neutral or deferred

- The console's own visual design is unchanged; the console keeps its own
  theme system and stylesheet.
- A visitor-facing theme toggle, a web font, a script, and a third-party
  asset stay refused.
- The chart keeps its categorical series palette and its twelve-pixel axis
  floor.

## Compatibility and migration

No migration, no configuration change, no stored state, no route change and
no protocol change. The change is presentational and is bounded by
`rust/src/public_site.rs`, `rust/src/theme.rs`, and the public renderers in
`rust/src/server/public_site.rs`.

The theme's palette block is still declared after the stylesheet, so the
operator's palette still wins over the embedded defaults, and the embedded
defaults still match the code-owned public default palette. The shell, the
route set, the status codes, and the response headers are unchanged.

## Security and reliability implications

The public content security policy is unchanged: `default-src 'none'` with
an inline-style allowance and a self image source. The surface still runs no
script, loads no font, and references no third-party asset. The retirement of
the grid wallpaper, the scanline overlay and the marquee removes three CSS
features and adds none, so the surface's resource profile is unchanged.

No new input reaches the surface, no new route is mounted, and no new data
leaves the instance. The statistics disclosure boundary and the read budget
are untouched.

## Verification

- A tooling guard proves the stylesheet declares no `prefers-color-scheme`
  palette source, no marquee, no scanline overlay, and no grid wallpaper, and
  that every animation still sits inside the reduced-motion guard.
- A tooling guard proves the brand mark is still a server-drawn pixel sprite
  with crisp edges, and that the rest of the sprites are gone.
- A tooling guard proves the raised tier is still capped, that a panel is a
  hairline and not a shadow, and that the type split by role still holds.
- A tooling guard proves the mobile surface keeps the forty-four pixel target
  floor, the one-row scrolling navigation, and the bounded table and chart
  scrollers.
- The full matrix runs clean, and the live fixture is inspected at a desktop
  width and at a phone width, under the default palette and under a bundled
  theme.

## Supersession

This record supersedes **ADR-0021 decision 4** (the pixel design system) and
**ADR-0022 decisions 5 and 6** (the three elevation tiers with a hard offset
shadow, and the pixel identity carried by structure), and it refines **ADR-0022
decision 8** (accessibility as a design requirement) by adding the mobile
composition to the same list.

ADR-0021 decisions 1, 2, 3, 5, 6, 7 and 8 remain in force. ADR-0022
decisions 1, 2, 3, 4, 7 and 9 remain in force. Neither record is rewritten.
