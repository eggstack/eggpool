# ADR-0021: The public appearance is operator-stored, and the public surface renders through a developer-grade pixel design system

Status: accepted

Date: 2026-12-04

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Affected subsystem roadmaps:

- `plans/subsystems/public-deployment-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (operator-public profiles; unchanged by this record)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (console-editable public site content and the public stats disclosure
  boundary; unchanged by this record — the eight-page vocabulary and the
  disclosure boundary stay in force)
- `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md`
  (the public front door; unchanged by this record)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (the public information experience; extended by this record — decision 9's
  visual refresh becomes the design system this record defines, and the
  operating-system colour preference stays retired)
- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md`
  (the public surface adopts the console theme system; **decision 12 is
  superseded by this record** — decisions 1 through 11 stay in force)

## Context

M018 made the public surface read the console theme system. The result is
correct and green, and it left two things on the table.

**The operator cannot choose the public site's appearance.** ADR-0020 made
the theme the single palette source and stored nothing about it: the
`[dashboard] theme` leaf is restart-required configuration, and the two
branding colours are the only stored appearance facts. An operator whose
public audience is developers cannot say "the public site is Nord, the
console is Cyber Red", and cannot name a page background, a text colour, or a
muted colour at all. The console's own theme picker lives in the console
header and is a console concern; the public surface has no operator surface
of its own beyond the site editor. M018's own closure record notes that the
theme picker "stays in the console; the public surface does not offer one".

**The public site reads as a document, not as a product.** ADR-0019 decision
9 refreshed the stylesheet and added a hero, a card grid, a documentation
sidebar, and refreshed metrics and tables. That is a competent operator-
surface refresh. It is not the public face of a commercial inference
platform. The landing page is a title, a paragraph, two buttons, a card grid,
and a prose paragraph. There is no terminal, no request-path explanation, no
protocol detail, no statement of what the instance publishes and what it
refuses to publish, and no motion. For an audience that reads
`docs/api-reference.md` for a living and judges a gateway by its
transparency, the site gives them nothing to judge.

The audience is developers. They want three things from the public face of an
inference platform: the technical detail, the live figures, and the
assurance that the operator is telling the truth about what the service does.
The current surface provides one of the three, on a separate page, in a flat
table.

Constraints that shape the answer:

- **The public surface is unauthenticated and server-rendered.** Every byte
  is attacker-visible and crawler-visible. Public HTML carries a content
  security policy of `default-src 'none'` with an inline-style allowance
  and a self image source, so the surface runs no script and loads no
  third-party asset. Any motion therefore has to be CSS.
- **The public statistics read is budgeted.** The anonymous stats projection
  has a fixed 24-hour window, a process cache, and a per-peer read budget
  that answers `429` at capacity. The landing page must not widen that
  surface.
- **The stored page vocabulary is fixed at eight slugs** and the
  documentation vocabulary at six code-owned topics (ADR-0017, ADR-0019).
  Extending either needs a migration that rebuilds a table, and putting
  technical reference material under operator control is exactly what
  ADR-0019 declined.
- **The palette must stay readable in every bundled theme.** M018's
  derivation holds text, muted text, and the accent at 4.5:1 against the
  page, the surface, and the tinted surface, the control boundary at 3:1
  against the page, and the text on a filled button at 4.5:1 against that
  fill.
- **Fifty bundled themes have to look right.** Any design system added here
  is rendered in every one of them, including the light ones, so the
  aesthetic cannot be carried by a fixed palette.
- **`local` must not change.**

## Decision drivers

- An operator must be able to choose the public site's theme and its
  colours, and the choice must be live rather than restart-required.
- The operator's choice must go through the same readability derivation the
  theme's own colours go through, so a chosen colour can never ship
  unreadable.
- The public site must look like a product a developer chooses to use, not
  like a default page.
- The motion must be CSS-only, must not load anything, and must not run for
  a visitor who asked for reduced motion.
- The design must survive all fifty bundled themes, light ones included.
- The landing page must carry technical detail, live figures, and a
  transparency statement without widening the anonymous statistics surface.
- `local` must not change, and the public route set must not change.

## Considered options

### Option A — A second configuration leaf for the public theme

Add `[public_site] theme` beside `[dashboard] theme`.

This is the option ADR-0020 already considered and rejected, and the
rejection still holds for configuration: a restart-required leaf cannot be
changed from the console, and two authorities for one visual identity is the
defect ADR-0020 exists to remove. The operator needs to change the public
appearance from the console, at request time, without a restart.

### Option B — Keep the console theme as the only palette and give the operator no appearance control

Status quo.

Cheapest, and it preserves ADR-0020 decision 12 exactly. It also leaves the
public face of a commercial platform under the control of a configuration
file that no operator of a hosted instance will ever open, and leaves the
operator unable to say anything about the public site's colours.

### Option C — Store the public appearance as operator state on the public site singleton

Add one additive migration that gives `public_site_state` a theme name and
one nullable colour column per palette role, extend the site editor with a
theme picker and one colour field per role, and resolve the appearance per
request from the stored override, the configured baseline, and the theme.

This is the option this record selects. It is the same stored-override
methodology ADR-0017 established for public site content: a stored value
wins, an absent value inherits, and an empty value clears the override. It
adds no configuration leaf, so the nine restart-required `public_site.*`
rows are unchanged, and the stored appearance is live because the public
surface already reads its stored state per request.

### Option D — Let the operator set an arbitrary CSS block

Offer the operator a free-form stylesheet override.

Rejected. It hands an unauthenticated surface an arbitrary-CSS injection
surface, it can defeat the contrast floors by construction, and it cannot be
validated or bounded. The palette is a closed set of roles, and the roles
are the unit of control.

### Option E — Serve the operator's own branding colours and nothing else

Keep the two branding colours and drop the rest of the idea.

Rejected. The two branding colours are the accent and the filled primary
action. They are not the page background, the card surface, the body text,
or the muted text, which is where an operator's design choices actually live.

### Option F — Rebuild the landing page as a marketing page

A large banner, a value proposition, a testimonial, a feature list with
stock illustrations, and a signup form.

Rejected as the primary direction. The audience is developers and the
surface is the public face of an inference gateway: what it needs is the
endpoint, the protocol, the figures, and the assurance. A marketing page
would hide the product behind the marketing, and it would put a signup form
where a terminal belongs.

### Option G — Keep the ADR-0019 refresh and add motion only

Leave the information architecture alone and add CSS animation.

Cheapest of the design options, and it is rejected because the problem is
not that the page is still. The page does not contain the protocol, the
request path, the terminal, or the transparency statement, and no amount of
motion creates them.

### Option H — Rebuild the public surface around a pixel-art design system

Replace the public stylesheet with a code-owned design system whose geometry
carries a pixel aesthetic — square corners, hard offset shadows, a stepped
pixel grid, 8-bit sprites drawn as inline SVG — and whose motion is CSS
keyframes with stepped timing. Rebuild the landing page as a hero with a
terminal panel, a request-path pipeline, a technical ticker, a transparency
section, and a documentation grid.

This is the option this record selects for the design. The aesthetic is
chosen because it is the one visual language that is simultaneously
retro-familiar, unambiguously "developer", and implementable with no script,
no font download, and no image asset — every sprite is a rectangle grid the
server draws.

### Option I — Use a third-party pixel font or sprite sheet

Rejected. The public content security policy forbids a third-party asset,
and a vendored font or sprite sheet would be a large binary asset in the
release manifest for a decorative reason. The system stack's monospace face
carries the terminal register, and the sprites are rectangles.

## Decision

### 1. The public appearance is operator-stored state

One additive migration gives the `public_site_state` singleton a `theme`
column and one nullable colour column per palette role: `page_color`,
`surface_color`, `surface_alt_color`, `text_color`, `muted_color`,
`border_color`, alongside the existing `primary_color` and
`accent_color`. The row is the same row the operator's public site content
already lives in, so the appearance and the copy are one override set, one
audit row, and one revision.

There is **no configuration leaf** for the public appearance, and there is
**no second appearance store**. `[dashboard] theme` stays the console's
switch, `[public_site] primary_color` and `[public_site] accent_color`
stay the configured baselines for the two roles that have them, and the nine
restart-required `public_site.*` rows are unchanged.

### 2. The stored theme name resolves through the same catalogue the console uses

The stored theme name is one of the bundled theme names in
`rust/src/theme.rs`. The site editor offers a picker over that catalogue
with an explicit "inherit the console theme" entry. An absent stored name
inherits the console's `[dashboard] theme`, so an operator who never touches
the editor gets exactly the M018 behaviour. A name that is not in the
catalogue is refused on write with a named error, and is normalised on read
by the same `selected_theme` function the console uses, so a hand-edited
row can never produce an empty stylesheet.

### 3. A stored colour is projected through the same derivation the theme's own colours go through

The derivation M018 established becomes the single path for every colour on
the public surface, whether it came from the theme or from the operator. A
role's seed is the stored override when the operator set one and the theme's
projection otherwise; the seed is then checked against the floors the
palette is checked against, and a colour that would ship unreadable is moved
to the nearest readable one. A colour that already clears its floor is
emitted unchanged, so a chosen colour that is already legible stays exactly
as chosen.

The order of the derivation is fixed and is part of the decision: the page
and the surface are settled first, the tinted surface is derived from the
surface and the text, and only then are the text, the muted text, the
accent, the border, and the control boundary checked against the surfaces
they are actually read on. An operator who sets a page colour and a text
colour gets a text colour checked against *their* page colour.

### 4. The public surface renders through a code-owned pixel design system

`SITE_CSS` in `rust/src/public_site.rs` becomes a design system rather than
a stylesheet. The aesthetic is carried by geometry, not by colour: square
corners, two-pixel borders, hard offset shadows instead of blurred ones, a
stepped pixel grid on the page canvas, and 8-bit sprites drawn by the server
as inline SVG rectangles with crisp-edge rendering.

The design system is **palette-agnostic**. Every colour it uses is a
projected role, so the same geometry reads correctly in a light theme and in
a dark one, and in the fifty themes between them.

### 5. The motion is CSS-only, stepped, and honours the reduced-motion preference

The public surface runs no script, so every animation is a CSS keyframe.
Stepped timing (`steps()`) is used wherever the motion is meant to read as
pixel movement rather than as smooth interpolation. Every animation rule is
declared inside `@media (prefers-reduced-motion: no-preference)`, so the
static rendering is the default and a visitor who asked for reduced motion
gets a still page with no transition and no keyframe.

### 6. The landing page is rebuilt as a developer product surface

The landing page carries, in order: a technical eyebrow with a live
indicator; the operator's own page title as the display headline; the
tagline and the intro; the primary and secondary actions; a row of protocol
chips; a terminal panel showing the request a developer makes first; a
technical ticker of the instance's properties; the request-path pipeline
from the client through the gateway to an upstream; a transparency section
that states what the instance publishes and what it refuses to publish; the
documentation grid; and the operator's stored home-page body.

The terminal panel, the pipeline, the chips, and the transparency section
are code-owned: they describe the public contract, so they cannot be
operator-edited into something false. The headline, the tagline, the intro,
and the body remain the operator's stored copy.

### 7. The landing page does not read the public statistics

The live figures stay on the statistics page, behind the per-peer read
budget that ADR-0017 and ADR-0019 fixed, and the landing page links to it
instead. The landing page's transparency section states the fixed
24-hour window and the disclosure boundary, which is the assurance a
developer actually wants, and the live page remains the single anonymous
surface that reads the projection. This record does not widen the
disclosure surface and does not change the statistics page's budget.

### 8. The vocabulary, the routes, and the gates are unchanged

The stored page vocabulary stays at eight slugs, the documentation
vocabulary at six code-owned topics, and the public route set is exactly
what it is. The public site keeps its three gates: the profile-gated mount,
the profile-aware predicate before the access-state read, and its exclusion
from the profile-blind unconditional-public list. `local` is unchanged.

## Recorded assumptions

- An operator running an operator-public instance wants to control how the
  public site looks without editing a configuration file and restarting the
  instance. That is the assumption this record implements.
- The operator's chosen colour is a starting point, not a guarantee. A
  colour that cannot be read is not what the operator meant, and moving it
  is the same courtesy the theme's own colours already receive.
- The audience is developers, and a developer judges a gateway on the
  protocol, the figures, and the honesty of the operator. The surface is
  built for that reader.
- A pixel aesthetic is the right register for this product. It is
  implementable without script, without a font download, and without an
  image asset, which is what makes it compatible with the public content
  security policy.
- Motion is decoration, not information. Nothing on the page may be
  conveyed by an animation alone, so a reduced-motion visitor loses no
  content.

## Consequences

### Positive

- The operator can set the public site's theme and every palette role from
  the console, live, with the same inheritance and the same readability
  derivation the rest of the public surface already uses.
- The public site reads as a product: a hero, a terminal, a request path, a
  transparency statement, and a technical grid, in a coherent pixel design
  language across every bundled theme.
- The design system is code-owned and palette-driven, so a new bundled theme
  is usable on the public surface without a further change.
- The public surface keeps every property it had: no script, no third-party
  asset, no new route, no widened disclosure, no new configuration leaf.

### Negative

- The public surface now owns stored state it did not own, so this record
  supersedes ADR-0020 decision 12 and the corresponding tooling guard has
  to change with it.
- One more additive migration exists, and the migration count, the checksum
  ledger, the runtime manifest, and the pinned counts move with it.
- The site editor grows a theme picker and six colour fields, so the
  console's editor page becomes a longer form.
- The design system is a larger stylesheet, and its motion rules are only
  correct if the reduced-motion guard stays in place.

### Neutral or deferred

- The console's own visual design is unchanged; this record restyles the
  public surface only.
- The chart's categorical series palette stays a design constant, as
  ADR-0020 decision 7 decided.
- The public surface still offers no visitor-facing theme toggle, no
  per-page theming, and no visitor-chosen palette.
- The landing page shows no live figures; the statistics page remains the
  single live surface.

## Compatibility and migration

One additive migration, version 80, alters the `public_site_state`
singleton with nullable columns only. No table is rebuilt, no row is
rewritten, and no data is backfilled: every new column is NULL, which means
"inherit". An instance upgraded from M018 therefore renders exactly the page
it rendered before, because the stored theme is absent and inherits the
console's `[dashboard] theme`, and every stored colour is absent and
inherits the theme's projection.

The existing `primary_color` and `accent_color` columns keep their
meaning and their configured baseline; only the set of roles they belong to
grows. The public site content, the statistics page, the documentation
section, the front door, the gates, and the route set are unchanged. The
console's `/static/theme.css` output is unchanged for every theme name.

`local` mounts no public route, reads no public site row, and is
behaviourally identical.

## Security and reliability implications

The stored appearance carries no credential, no prompt, no raw body, and no
payment datum. The columns are bounded in SQL and again in Rust: a colour is
either empty or a `#rrggbb` value, and a theme name is a bounded string
that must name a bundled theme. The editor write is administrator-fenced,
CSRF-checked, and audited in the same transaction as the change, exactly
like every other public site content write.

The appearance is read per request from the same bounded singleton row the
public site already reads, so it adds no query, no cache, and no unbounded
read. The derivation is a pure function over a small constant-size token
set.

The public content security policy is unchanged: `default-src 'none'` with
an inline-style allowance and a self image source. The motion is CSS, the
sprites are server-rendered rectangles, and the design loads no font, no
script, and no third-party asset. The statistics disclosure boundary is
unchanged: the landing page reads no statistics, the window stays fixed at
24 hours, and the read budget answers `429` at capacity exactly as before.

## Verification

- A Rust unit test proves that every bundled theme, with no operator
  override, still clears 4.5:1 for text, muted text, and the accent against
  the page, the surface, and the tinted surface, 3:1 for the control
  boundary against the page, and 4.5:1 for the text on each filled button.
- A Rust unit test proves that a stored role override wins over the theme's
  projection, that an absent override inherits it, and that an override
  which would ship unreadable is moved while one that already clears its
  floor is emitted unchanged.
- A Rust unit test proves that an unknown theme name is refused on write and
  normalised on read, and that an absent stored theme inherits the console's.
- An HTTP-level test proves that a served public page carries the operator's
  stored theme and colours, and that an absent stored theme serves the
  console's theme.
- A tooling guard proves that the public appearance lives on the existing
  public site singleton with no configuration leaf and no second store, and
  that the new migration's colour columns carry the `#rrggbb` check.
- A tooling guard proves that the public stylesheet declares no script, no
  third-party asset, no `prefers-color-scheme` palette source, and that
  every animation rule sits inside a `prefers-reduced-motion` guard.
- A live operator-public instance is inspected in a browser: the landing
  page renders the hero, the terminal, the pipeline, the transparency
  section, and the documentation grid; the motion is stepped and stops under
  reduced motion; the site editor offers the theme picker and the colour
  fields; and the editor's inherited-baseline hints name the colours the
  page actually renders.

## Supersession

This record supersedes **ADR-0020 decision 12** ("No configuration leaf, no
migration, and no stored state") for the public surface, and only that
decision. ADR-0020 decisions 1 through 11 stay in force unchanged: the
shared theme module, the single derived palette, the movement of a colour
only when it would ship unreadable, the operator's explicit branding colour
staying authoritative, the retirement of the embedded colour defaults, the
unthemed chart series palette, the 12-pixel chart axis floor, the themed
console form controls, the server-rendered script-free surface, the themed
fallback shell, and the console's theme leaf as the console's switch.

It extends ADR-0019 decision 9, whose visual refresh becomes the design
system this record defines, and it changes no decision in ADR-0013,
ADR-0017, or ADR-0018.
