# ADR-0022: The public surface has its own design identity, and a console theme is a choice rather than the default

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

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md`
  (the eight-page vocabulary and the disclosure boundary; unchanged by this
  record)
- `plans/adrs/ADR-0018-public-front-door-for-operator-public-instances.md`
  (the public front door; unchanged by this record)
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
  (the public information experience; extended by this record — the visual
  refresh now has a palette of its own)
- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md`
  (the console theme system; decision 2 is refined by this record — a console
  theme remains selectable, but it is no longer the default palette source)
- `plans/adrs/ADR-0021-public-appearance-is-operator-stored-and-rendered-through-a-pixel-design-system.md`
  (**decision 2 is superseded by this record** — the absent stored theme no
  longer inherits the console's theme. Decisions 1, 3, 4, 5, 6, 7, and 8 stay
  in force, and the pixel design system decision 4 established is refined
  rather than replaced.)

## Context

M019 shipped an operator-settable public appearance and a pixel design
system. The mechanism is right: one stored theme name, one nullable colour
column per palette role, one readability derivation, no configuration leaf,
no second store. The **default** it produces is wrong.

An instance that has never been edited in the console renders the public
site with `[dashboard].theme`. That theme is chosen for a dense data
console, and the default one is Cyber Red. Measured on the live fixture, the
landing page resolves to a near-black crimson canvas (`#090808`), crimson
body text (`#e83868`), pure-red rules on every panel (`#E41951`), a green
accent (`#458c6d`), and a blue-grey filled button (`#575e67`). That is three
unrelated hue families — 344°, 154°, and 214° — with the two most saturated
ones nearly complementary, and the page ground carrying the same hue as the
body text.

Every contrast pair still passes WCAG, and that is the point: the palette is
*legal and wrong*. It passes because the derivation moves a colour only when
it would ship unreadable, and these colours clear their floors by one to ten
per cent. The failure is compositional, not measurable — and it is the exact
failure a marketing surface cannot afford, because the first screen is the
product.

The same reading of the M019 render found the geometry problems that make the
page read as a wireframe rather than as a designed surface:

- **Nineteen panels** in a 1,104px column, every one carrying the same 2px
  rule and the same hard offset shadow. When every block is raised, nothing
  outranks anything.
- **Monospace at every level**, including a 48px headline with a 2px accent
  text-shadow and −1.68px tracking, which renders as a doubled, slightly
  blurred headline rather than as a style.
- **No macro rhythm**: uniform 24px gaps, no band, no background change, no
  large whitespace.
- **Ragged grids**: nine cards in a four-column auto-fit, so the last row
  holds one; five chips wrapping to two rows with one orphan; eight
  navigation links wrapping to two rows.
- **No focus ring anywhere** and no skip link on the public surface.

None of these is an argument against the M019 mechanism. They are an argument
that a marketing surface needs a palette and a type system of its own, and
that "inherit the console" is the wrong default for the first screen a
prospective customer sees.

## Decision drivers

- The first screen is the product. An operator who never opens the editor
  must still ship a composed public face.
- One capability, one store: no configuration leaf, no second appearance
  table, no second palette source.
- Operator control is preserved: every bundled theme and every colour stays
  selectable, and an explicit choice wins.
- Readability is not negotiable: the existing floors and the seed derivation
  stay exactly as they are.
- The pixel identity must survive a palette change, and must not depend on a
  fixed colour, a web font, a script, or a third-party asset.
- No widening of disclosure, no new route, and `local` stays unchanged.

## Considered options

### Option A — Keep console inheritance and fix only the geometry

Ship the type split, the elevation tiers, and the band rhythm, and leave
`[dashboard].theme` as the default palette. This removes the mono headline
and the nineteen outlines, and it leaves the crimson-on-crimson canvas in
place for every instance that never opens the editor. Rejected: the palette
is the loudest defect and the cheapest to fix.

### Option B — A second configuration leaf for the public palette

Add `[public_site] palette` and let the operator name a marketing palette in
configuration. Rejected on the same grounds ADR-0020 decision 12 and ADR-0021
decision 1 rejected a theme leaf: configuration is restart-required, the
appearance already lives in stored state, and a second place to look is a
second thing to get out of sync.

### Option C — Derive the whole palette from the operator's branding colour

Seed canvas, ink, and rules from `[public_site].primary_color`. It is the
most "branded" answer and it was the direction this record's assessment
started from. Rejected after reading the code: the two branding leaves always
carry a configured default, so a brand-seeded canvas would always apply and
the designed default would never render; and deriving canvas and ink from a
brand colour makes every instance a tint of one derivation, which is a
different kind of sameness rather than an identity.

### Option D — A code-owned default palette, with the console theme as an explicit choice

The public surface owns a designed default palette. `""` means that default;
`console` means "match the console theme"; a bundled theme name means that
theme. Chosen: the default is composed, the catalogue and every stored
colour stay available, and the mechanism is unchanged.

### Option E — Remove theme selection entirely

Delete the picker and serve only the default palette. Rejected: M019's
capability is deliberate operator control, and removing it to fix a default
would trade a capability for a preference.

### Option F — Cap the chroma of the neutral roles the console theme projects

Rather than a new default, keep inheritance and desaturate the theme's
neutral roles. Rejected as the primary fix (it would still render "whatever
the console is" and gives the operator no designed starting point) and
adopted as a *secondary* rule (decision 3): an operator who deliberately
chooses a console theme should still get a surface whose body ink is ink.

### Option G — Keep monospace everywhere and rely on the palette fix

Rejected: the mono headline with a text-shadow is the second-loudest defect
on the page, and a technical audience reads monospace as "this is a label",
not as "this is a headline".

## Decision

### 1. The public surface has a code-owned default palette

An instance with no stored public theme renders the public surface with a
palette the code owns: a graphite canvas, neutral ink, a neutral rule, and
one amber accent, in both senses of "one" — a single hue family outside the
neutrals, and a budget of at most three accent appearances per viewport.

The palette is a seed table in the theme module, not a stylesheet literal,
and it is projected through the same derivation every other palette is
projected through. It is therefore checked against the same floors, and it
renders `color-scheme` from its own canvas luminance like every other
palette.

This supersedes ADR-0021 decision 2's inheritance rule.

### 2. A console theme is a choice, and the stored vocabulary says so

The stored theme column keeps its three states, with one meaning changed and
one added:

- empty — the code-owned public default (decision 1);
- `console` — match `[dashboard].theme`, the M019 behaviour, now explicit;
- a bundled theme name — that theme, unchanged from M019.

A name that is neither empty, nor `console`, nor a bundled theme normalises
to the public default rather than to the console's theme, so a hand-edited
row can never serve an arbitrary palette.

The console editor offers all three states, with the public default first.
No configuration leaf is added, and no second store.

### 3. A console theme's neutrals are capped on the public surface

When the palette comes from a bundled theme, the neutral roles — page,
surface, alternate surface, body text, muted text, and the hairline — are
projected with their saturation capped at 12%, while the accent and the
filled primary keep the theme's own hue.

The reason is the medium, not taste: a console tints its ink so a dense
table scans, and a reading surface must not. The cap is what makes any of the
fifty bundled themes presentable as a marketing page without removing the
operator's ability to choose one.

Two limits are part of the decision. The cap applies only to values a theme
supplies. A colour the operator stored is never capped, and it is still
emitted unchanged when it clears its floor — ADR-0021 decision 3 is
untouched.

### 4. The type system is split by role

Display and body text use the UI sans stack. Monospace is reserved for what
it means: code, protocol labels, metrics, table headers, and navigation.

A display text-shadow is retired, and the display tracking is loosened so
glyphs do not collide at the largest size. The body size rises to 17px with a
1.6 line height and a reading measure cap.

### 5. Three elevation tiers, and a cap on the top one

The surface has three tiers: the canvas, a panel (a 1px hairline and no
shadow), and a raised element (the hard offset shadow). At most four raised
elements render in one viewport, and they are the hero, the terminal, the
primary action, and at most one band accent.

A card is a panel. This is what makes the page stop reading as a wireframe:
the raised tier is scarce enough to mean something.

### 6. The pixel identity moves from wallpaper to structure

The page-wide 16px grid texture is retired as wallpaper and carried by a
single band. The identity is carried instead by the 8px spacing scale, square
corners, 1px and 2px rules, the hard offset shadow, stepped motion, and
server-drawn sprites at 24px or larger, so a sprite reads as artwork rather
than as a bullet.

### 7. The reading rhythm is carried by section bands

The page alternates canvas and banded ground, one idea per band, with
vertical rhythm at a display scale rather than at the panel scale. The
maximum reading width is kept: a band is ground, not a wider line.

### 8. Accessibility is a design requirement, not a review item

Every interactive element carries a visible `:focus-visible` ring at the
control-boundary contrast floor. The public shell carries a skip link. A
target is at least 44px in its smallest dimension, and the navigation stays on
one row at narrow widths by scrolling rather than by wrapping into five rows.

The motion vocabulary is unchanged from ADR-0021 decision 5: CSS only,
stepped, and declared inside the reduced-motion guard.

### 9. Everything the public surface already guarantees stays

The public route set, the three gates, the eight stored page slugs, the six
code-owned documentation topics, the disclosure boundary and the statistics
read budget, the absence of script and third-party assets, and `local`
behaviour are all unchanged. No configuration leaf and no second store are
added. The chart keeps its categorical series palette and its 12px axis
floor.

## Recorded assumptions

- An operator who cares about the public face opens the editor; an operator
  who does not still ships a composed default. Both are correct outcomes.
- A 12% saturation cap is enough to make a themed page read as a neutral
  ground; the themes that remain visibly tinted at that cap are the ones
  whose canvas was already a tint by construction.
- One accent hue, used at most three times per viewport, is the largest
  chroma budget a developer-facing page can spend before it reads as
  decoration.

## Consequences

### Positive

- The default first screen is composed, in every profile, with no operator
  action.
- The clash cannot come back by choosing a bundled theme, because the
  neutrals are capped.
- The pixel identity becomes structural, so it survives the palette change
  that decision 1 introduces, light themes included.
- Operator control is broader than before: "public default", "match the
  console", and fifty themes, all live.

### Negative

- An operator who liked the M019 behaviour must now select `console`
  explicitly. The stored value is new, so no existing row changes meaning
  beyond the empty case.
- A 12% cap is a design opinion encoded in the projection, and a theme whose
  identity is its tint loses that tint on the public surface.
- The default palette is a code-owned table, so it is a new thing to keep
  readable; the existing derivation and its tests are what keep it honest.

### Neutral or deferred

- A live, unauthenticated model catalogue on the landing page is not part of
  this record. It would publish model identifiers before authentication, so
  it needs its own disclosure decision. The page documents the discovery
  contract instead.
- A public status or uptime surface is not part of this record; the instance
  has no such route, and inventing one is a product decision.
- A web font, a sprite sheet, and any script stay refused.

## Compatibility and migration

No migration. The stored theme column already exists (v80), and this record
changes only how an empty value resolves and which additional value is
accepted. `validate_state` accepts one more literal; an existing row with a
bundled theme name renders exactly as before; an existing row with an unknown
name normalises to the public default instead of the console theme.

## Security and reliability implications

The palette derivation is total and panics on nothing: the default seed table
is a constant, and every value still passes through the same readability
functions. No new input reaches the surface, no new route is mounted, and no
new data leaves the instance. The public HTML keeps its content security
policy, its absence of script, and its absence of third-party assets; the
skip link and the focus ring are markup and CSS only.

## Verification

- A unit test asserts the default palette clears every floor and that its
  accent is the only saturated role.
- A unit test asserts the chroma cap applies to a themed neutral and does not
  apply to a stored colour.
- A unit test asserts the three stored states resolve as decided, including
  an unknown name.
- A tooling guard asserts the default palette is code-owned, that no
  configuration leaf was added, and that the console editor offers the public
  default and the console match.
- A tooling guard asserts the type split (no display text-shadow, mono only
  in the label and code rules), the presence of `:focus-visible` and the skip
  link, and that every animation still sits inside the reduced-motion guard.
- The full matrix runs clean, and the live fixture is inspected at desktop
  width with the default palette, with a bundled theme, and with the console
  match.

## Supersession

This record supersedes ADR-0021 decision 2 only. ADR-0021 decisions 1, 3, 4,
5, 6, 7, and 8 remain in force, and its migration, its editor, its stored
state, and its design-system module are unchanged. ADR-0020 decision 2 is
refined rather than superseded: the console remains the palette source for
the console, and the public surface may still choose it.

ADR-0021 is not rewritten. Where its decision 2 describes an absent stored
theme inheriting the console's theme, this record replaces that rule, and the
tooling guard that encoded it is revised here.
