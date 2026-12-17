# Public Deployment Milestone 020 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/020-public-surface-default-palette-type-system-and-reading-rhythm.md`

Source decision record:

- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`
  (accepted; supersedes ADR-0021 decision 2 only, and refines ADR-0020 decision 2)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-20--the-code-owned-public-palette-type-system-and-reading-rhythm`

Repository baseline reviewed: `abbc3966` on branch
`feat/routing-exposure-provider-family-correction`, plus the uncommitted M018,
M019, and M020 change sets on the working tree.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above. No
  commit was requested for this milestone.

## 1. Executive finding

The public site no longer inherits a palette that was designed for a dense
console. An instance whose operator has never edited the public appearance now
renders a **code-owned default palette**: a graphite canvas, one neutral ink,
one rule, and one accent, with no hue anywhere else to clash with anything. The
design is a table of seeds in `rust/src/theme.rs::default_public_palette`, not a
bundled theme, and it is not in `THEME_NAMES` — a theme tuned for a console with
tables and status pills is not a reading surface, and an instance nobody edited
still has to ship a composed public face.

The stored theme now has **three states instead of two**. An empty value renders
the code-owned default; `console` renders `[dashboard].theme`, so the M019
inheritance becomes an explicit choice rather than the universal default; and a
bundled theme name renders that theme. A stored name that is none of the three
normalises to the public default rather than to the console's theme, so a
hand-edited row can never serve a palette nobody designed. A theme-projected
*neutral* is now capped at **12% saturation** before it seeds anything, because
a body colour saturated enough for a console is the difference between a
document and a dashboard; the cap never touches a colour the operator stored,
which keeps ADR-0021 decision 3 intact.

The stylesheet is rebuilt around four decisions. **Type is split by role**:
headlines use the UI sans stack and monospace is reserved for code, protocol
labels, metrics, and navigation. **Elevation has three tiers** and the raised
tier is capped at four elements per page, so a raised panel still means
something; cards, tables, metrics, and the documentation navigation are 1px
panels with no shadow. **The page has a band rhythm**: section grounds alternate
between the canvas and the surface, with the pixel grid retired from the page
wallpaper into the band that carries the wire specification. **Accessibility is
part of the design**: a visible `:focus-visible` ring, a skip link with a
reachable target, 44px targets on the navigation and every control, and a
navigation that occupies one scrolling row instead of wrapping to five.

The landing page is rebuilt for the audience the request named. A raised hero
carries the value line and a request/response example split into labelled
blocks; a specification strip states the endpoint, the discovery route, the
credential form, and the streaming content type; the pipeline, the transparency
section, the documentation grid, and a four-column footer follow in that order.
The footer moved the legal links out of the header. Nothing a visitor sees reads
statistics: the fixed 24-hour window, the disclosure-safe projection, and the
per-peer read budget are unchanged, and the transparency section states the
boundary and links to the live figures.

## 2. Requirement-to-evidence matrix

| Exit condition | Evidence |
|---|---|
| An empty stored theme renders the code-owned default | `theme.rs::resolve_public_theme`; `theme::tests::the_public_theme_resolves_through_three_stored_states`; `rust/tests/public_site.rs::the_three_stored_theme_states_render_three_palettes` |
| `console` renders `[dashboard].theme` | same resolution test; the alias is `PUBLIC_CONSOLE_THEME_ALIAS` |
| An unknown stored name normalises to the public default | `rust/tests/public_site.rs::an_unknown_stored_theme_falls_back_to_the_public_default`; `tests/tooling/test_public_site_theme.py` |
| A theme-projected neutral is capped at 12% and a stored colour is not | `theme.rs::cap_public_neutral_saturation`; `theme::tests::a_themed_neutral_is_capped_and_an_operator_colour_is_not` |
| The designed surface and control boundary are served as written | `theme::tests::the_served_default_is_the_designed_one_not_a_substitute` |
| The stylesheet fallback is the designed default | `test_public_site_design_language.py::test_the_stylesheet_fallback_is_the_designed_default` |
| Headings are sans; monospace only on labels and code | `test_the_type_system_is_split_by_role` (mono allowlist, `text-shadow` absent from the display rule) |
| At most four raised elements per page | `test_the_raised_tier_is_scarce`; live count 4 |
| One navigation row | `test_the_navigation_stays_on_one_row`; live row count 1 |
| Focus ring, skip link, 44px targets | `test_the_public_surface_is_keyboard_navigable`; live `:focus-visible` present, skip link with `id="main"` |
| Specification strip, bands, separated terminal blocks, no chip row | `test_the_landing_page_carries_the_specification_strip_and_bands` |
| The ticker crop reads as a continuation | the edge-fade assertion in the same test; live gradients at both edges |
| No page scrolls horizontally | live `scrollWidth - clientWidth` = 0 on the document; terminal `pre` has 0 horizontal scroll under `pre-wrap` |
| No public page carries a script or a third-party asset | live `script` element count 0; CSP unchanged; `test_public_site_theme.py` |
| The landing page reads no statistics | `server/public_site.rs::render_home` reads no statistics source; the transparency section is code-owned |
| An unconfigured instance renders the designed accent | `public_site_content.rs::a_configured_brand_colour_seeds_the_palette_and_an_absent_one_does_not` |
| A `local` instance is behaviourally identical | no route, gate, profile, or configuration change; the full suite passes with the default feature set and without it |

### Defects found by live inspection and fixed before closure

Four defects were found after the implementation looked complete, three by
measuring the served page rather than reading the source:

1. **The designed card surface never rendered.** The table's surface
   `#1d2023` measures 1.148:1 against its own canvas `#101213`, a hundredth
   under the 1.15 hairline floor the derivation enforces. The derivation
   therefore substituted the lighter chip step, so every assertion passed while
   the page rendered a surface nobody designed. Fixed by moving the designed
   surface to `#212427` (1.204:1) and by asserting that the served palette
   *equals* the designed table rather than merely clearing its floors.
2. **The derivation discarded the designed control boundary.** The destructure
   that flattens the seed table dropped `control_border` into `..` and rebuilt
   the role by lifting the hairline, so the page served `#5e6265` where the
   table said `#5e6973`. A console theme carries one border token for both
   roles, so seeding the control boundary from its own value changes theme
   output not at all and restores the designed value for the default. Fixed in
   `theme.rs::public_palette`; an operator's border override still feeds both
   roles.
3. **The inert `:root` fallback disagreed with the derivation.** The
   stylesheet's hand-authored fallback carried a surface, tinted surface, and
   bevel pair that the derivation would never produce. Aligned to the derivation
   output, and the guard now compares every designed role rather than the canvas
   alone.
4. **The ticker was cropped mid-word at both edges**, which reads as a broken
   label rather than as a scrolling one. Two gradient fades in the surface
   colour make the crop deliberate, and a guard keeps them.

## 3. Production implementation evidence

| File | What it now owns |
|---|---|
| `rust/src/theme.rs` | `PUBLIC_DEFAULT_PALETTE`, `PUBLIC_CONSOLE_THEME_ALIAS`, `PUBLIC_NEUTRAL_MAX_SATURATION`, `default_public_palette`, the three-state `resolve_public_theme`, `cap_public_neutral_saturation`, and `public_palette` seeding the control boundary from its own role |
| `rust/src/public_site.rs` | `SITE_CSS`: the type split, the three elevation tiers, the band ground and its pixel grid, the specification strip, the one-row navigation, the skip link, the focus ring, the 44px targets, the ticker fades, and the unchanged stepped motion inside the reduced-motion guard |
| `rust/src/server/public_site.rs` | `render_home` rebuilt around a raised hero and a labelled request/response terminal, `render_spec_strip`, `render_transparency` as a band, the code-owned navigation labels, `render_footer` with product/service/legal columns, and the shell skip link and `main` landmark |
| `rust/src/server/registration.rs` | the registration shell carries the same skip link and `main` landmark |
| `rust/src/public_site_content.rs` | theme validation over the three stored states; `appearance_overrides` documented as the one place the branding colours enter the palette |
| `rust/src/server/dashboard/render/site.rs` | the theme picker offers **Public default**, **Match the console theme**, then the catalogue, and its hint names the palette that renders |

No migration, no configuration leaf, no second appearance store, no new route,
and no change to the stored page vocabulary (eight slugs), the documentation
vocabulary (six code-owned topics), or the three public gates.

## 4. Verification commands and results

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, no diff |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo check --workspace --all-targets --no-default-features` | clean |
| `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 107 test binaries, 0 failed (library: 404 passed; `public_site`: 44 passed) |
| `uv run ruff format --check scripts/ tests/tooling/` | 87 files already formatted |
| `uv run ruff check scripts/ tests/tooling/` | all checks passed |
| `uv run pyright scripts/` | 0 errors, 0 warnings, exit 0 |
| `uv run pytest tests/tooling/ -q` | 349 passed, 1 skipped |
| `uv run python scripts/validate_release_docs.py` | pass, 7 documents checked |

### Live instance observation

A fixture instance under the operator-public profile served:

- `GET /site` → 200, 31,295 bytes; `/site/docs/quickstart`, `/site/pricing`, and
  `/site/stats` → 200.
- `content-security-policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`
  and `x-frame-options: DENY`, both unchanged.
- 0 `script` elements, 4 raised elements, 1 navigation row, document horizontal
  overflow 0, terminal at 12.8px with `pre-wrap` and 0 horizontal scroll.
- The served `:root` block carried the designed canvas `#101213`, the designed
  surface `#212427`, and the designed control boundary `#5e6973`.

That fixture configures `[public_site] accent_color = "#2f7d5c"` and
`primary_color = "#16202c"`, so its accent rendered as `#69a289` and its filled
action as `#5b636b`: the operator's brand colours, lifted by the same
derivation. That is the intended composition — a configured brand colour wins,
and the designed accent renders when none is configured — and it is why the
served page is not the amber accent the designed table names.

The designed default measures: text 15.72:1 on the canvas, 13.05:1 on the
surface, and 11.11:1 on the tinted surface; muted 7.37/6.12/5.21; accent
8.80/7.31/6.22; control boundary 3.35:1 against the canvas; hairline 1.41:1;
black on the accent 9.84:1.

## 5. Invariant review

- The public surface is still mounted only under an operator-public deployment
  profile, through `server/middleware.rs::authenticate`, and none of its paths
  entered `is_unconditionally_public`.
- The stored page vocabulary stays at eight slugs and the documentation
  vocabulary at six code-owned topics in `public_site_docs.rs`.
- Public HTML carries the same stricter content security policy and no script.
  Every animation rule remains inside
  `@media (prefers-reduced-motion: no-preference)`, and the motion is stepped
  rather than eased.
- The landing page reads no statistics; the fixed 24-hour window, the
  disclosure-safe projection, and the per-peer read budget are untouched.
- One derivation still serves both sources: the default table and a bundled
  theme's tokens arrive as the same seed structure, so the floors are enforced
  in exactly one place.
- A stored colour that clears its floor is emitted unchanged (ADR-0021
  decision 3). The chroma cap applies only to theme-projected neutrals.
- ADR-0021 was not edited when ADR-0022 superseded its decision 2, and ADR-0020
  was not edited when ADR-0022 refined its decision 2.
- No migration was added: the schema stays at v80 and the stored appearance
  columns are unchanged.

## 6. Failure and recovery review

- A stored theme name that is neither `console` nor a bundled name normalises
  to the public default on read, and is still refused on write.
- An empty stored colour inherits; an unparseable one falls back to the role's
  baseline rather than to an unstyled page.
- A surface that cannot be separated from the canvas is replaced by a lighter
  step rather than served as an invisible panel; the default table now clears
  that floor as written, and a regression fails
  `the_served_default_is_the_designed_one_not_a_substitute`.
- A fill that neither black nor white can sit on is moved until one can, so a
  filled control never ships unreadable text.
- The stylesheet's `:root` fallback carries the designed palette, so a missing
  palette block degrades to the designed surface rather than to an unstyled one.

## 7. Migration and compatibility review

No migration was added, and none was needed: every appearance column already
existed as nullable state from v80.

Two behaviour changes reach an existing install, and both are deliberate:

1. **An empty stored theme now renders the public default** instead of
   `[dashboard].theme`. An operator who set no public theme sees a different,
   designed palette after the upgrade — that is the point of the milestone — and
   an operator who wants the previous behaviour selects **Match the console
   theme**, which stores `console`, the same value M019 always produced.
2. **An unknown stored theme name now renders the public default** instead of
   the console's theme. Only a hand-edited row can hold such a name, since the
   writer refuses one.

Neither change touches inference, routing, quota, billing, or the console's own
appearance, and `dashboard.theme` still governs the console.

## 8. Security review

- No new route, no new request field, no new stored secret, and no new outbound
  call. The palette is presentation only.
- The public content security policy and `x-frame-options: DENY` are unchanged,
  and the stylesheet still carries no script and no third-party asset. The
  ticker fades are CSS gradients, not images.
- The public pages still render operator-supplied text as text, and the new
  specification strip and footer labels are code-owned literals.
- The landing page's disclosure boundary is unchanged: it publishes what the
  instance does and refuses to publish provider, account, body, cost, or request
  identity — and it reads no figures to do so.

## 9. Documentation and operations

- `AGENTS.md` states the three stored states, the chroma cap, and the
  prohibition on a public appearance config leaf or a second store.
- `architecture/overview.md` names the code-owned default palette in the public
  deployment row.
- `architecture/deep-dive-dashboard.md` describes the editor's three-state
  picker, why the default is code-owned, and how the brand colours enter the
  palette.
- `docs/api-reference.md` and `docs/deployment.md` document the three states,
  the cap, and the branding-colour baseline accurately.
- `CHANGELOG.md` carries the milestone under Unreleased.
- Guards: `tests/tooling/test_public_site_design_language.py` (palette source,
  fallback equality, type split, elevation, focus/skip/targets, navigation row,
  specification strip and bands, ticker fades), plus the updated appearance and
  theme guards and `rust/tests/public_site.rs`.

## 10. Unresolved findings

- **The ADR overstates one premise.** ADR-0022 Option C rejects a brand-seeded
  palette partly on the ground that "the two branding leaves always carry a
  configured default". They do not: `PublicSiteConfig` derives `Default`, so an
  unconfigured instance carries an empty `primary_color` and `accent_color`, and
  the designed accent renders there — which is now proven by a test. The
  rejection still holds on its second ground (deriving canvas and ink from a
  brand colour makes every instance a tint of one derivation), and the accepted
  record is immutable, so this closure and the operator documentation state the
  accurate mechanism instead of repeating the premise. The imprecision changes
  no decision and no behaviour.
- **No live public model catalogue.** Listing served model identifiers before
  authentication is a disclosure decision, not a presentation one, so the page
  documents the discovery contract (`GET /v1/models`) instead of publishing the
  catalogue. Deferred, not forgotten.
- **Bands are contained, not full-bleed.** The assessment asked for full-bleed
  band grounds; a `100vw` bleed needs either `overflow-x:hidden` — which would
  mask the horizontal-overflow check this milestone relies on — or
  `clip-path`, which clips focus rings and table scrolling. The bands are
  therefore shell-width ground panels, deliberately distinct from cards: no
  border, no shadow. Recorded as a deviation from the assessment rather than
  silently delivered as asked.
- **Mobile was judged structurally, not by viewport emulation.** The Browser
  provider in this environment has no viewport control and refuses to frame the
  site (its own `x-frame-options: DENY`), so the narrow-viewport behaviour is
  evidenced by the one-row scrolling navigation, the single-column card
  breakpoint, and the absence of horizontal overflow at the default viewport —
  not by a rendered 390px capture.

## 11. Roadmap disposition

M020 is closed. The public-deployment roadmap stays `closing`. Nothing was
promoted: M008 keeps its operational hardware dependency, M010 keeps its
operator-billing-service evidence dependency, and the already-ready M011 and
M013 are unaffected. No plan outside this subsystem declares M020 as a
dependency, so no other milestone changed status.

## 12. Registry updates

- `plans/registry.md` adds the M020 milestone row, extends the public-deployment
  subsystem summary with the M020 outcome, and records the dated closure audit
  paragraph below the M019 one.
- `plans/subsystems/public-deployment-roadmap.md` gains the Milestone 20 section
  and its status-table row, both `closed`.
- `plans/implementation/public-deployment/020-public-surface-default-palette-type-system-and-reading-rhythm.md`
  moves from `active` to `implemented`.
