# Public Deployment Milestone 026 — Mobile legibility of the public surface

Status: implemented

Repository baseline: `4d7c41dc` (branch `feat/routing-exposure-provider-family-correction`)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-26--mobile-legibility-of-the-public-surface`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`
- `plans/adrs/ADR-0021-public-appearance-is-operator-stored-and-rendered-through-a-pixel-design-system.md`
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`

No new ADR is required. The milestone changes no route, no vocabulary, no
stored state, and no content security policy. It keeps M020's one-row scrolling
navigation and its 44px target rule, and it makes both true at phone widths.

Primary class: polish

## 1. Objective

At 320–430px every public page keeps its content readable: documentation API
paths are not broken mid-token, chart labels are legible, the navigation
advertises that it continues horizontally, and every block-level interactive
target meets the 44px rule. Desktop composition is unchanged.

## 2. Why this milestone is ready

M017, M019, M020, and M023 are closed, so the stylesheet, the type system, the
one-row navigation, the skip link, the 44px rule, the chart renderer, and the
documentation renderer all exist and are guarded. No dependency is open and no
decision is missing. The defect is presentation-only.

## 3. Current implementation evidence

Measured in headless Chromium at 320, 360, 390, 768, 1024, and 1440 CSS pixels
across `/site`, `/site/pricing`, `/site/stats`, `/site/about`, `/site/faq`,
`/site/terms`, `/site/privacy`, `/site/quickstart`, `/site/docs`,
`/site/docs/quickstart`, `/site/register`, and `/login`:

- Document-level horizontal overflow is zero at every width on every route.
  The only observed inner scroller besides the navigation is one 647px code
  block on `/site/docs/quickstart` in a 283–353px column.
- `rust/src/public_site.rs` — `.site-facts table{min-width:0}` exempts the
  "facts" table from the `.site-table-wrap` minimum width, and
  `body{overflow-wrap:anywhere}` breaks tokens. At 390px the endpoint column of
  the documentation "Check access" table collapses to about 55px, rendering
  `GET /v1/mod els` and `GET /v1/hea lthz`. Twelve `DocBlock::Facts` blocks in
  `rust/src/public_site_docs.rs` use this table, so every documentation topic
  is affected. The landing page's transparency table has long prose in both
  columns and renders acceptably, so a blanket rule would regress it.
- `rust/src/server/public_site.rs` — `CHART_WIDTH: f64 = 960.0` with a fixed
  viewBox, `rust/src/public_site.rs` — `.site-chart{width:100%}` and a 12px
  user-unit label size. At 358px of content the scale is 0.373, so axis and
  grid labels render at about 4.5 CSS px. The live statistics page could not be
  captured because of milestone 024's empty-window defect; the geometry is
  deterministic.
- `.site-nav` is a single-row horizontal scroller: 547px of links inside 356px
  at 390, 326px at 360, and 286px at 320. The trailing link is clipped mid-word
  ("Sta") with no continuation cue. Its rows already meet 44px.
- Footer links measure 22px high and documentation chips about 33px at
  `max-width:52rem`; 11–17 block-level targets per page are under 44px.
- `docs/deployment.md` states that public pages "are unauthenticated and set no
  cookie". A `GET /site/register` response sets `eggpool_public_csrf`
  (`Path=/`, `HttpOnly`, `SameSite=Lax`, `Max-Age=1800`). Content pages set
  none.

## 4. Invariants that must not regress

- No public page carries script or a third-party asset; the public content
  security policy is unchanged.
- The stored page vocabulary stays at eight slugs and the documentation
  vocabulary at six code-owned topics.
- No route, gate, cache, read budget, or disclosure changes.
- Desktop composition and the designed palette are unchanged.
- The navigation stays a single row (M020's decision); the fix is a
  continuation cue, not a wrap, a burger, or script.
- Every target that already meets 44px keeps its height.

## 5. Scope

In scope: the documentation facts table at narrow widths, the chart's rendered
label size, the navigation's continuation cue, block-level target heights, the
falsified cookie sentence, and the static guards that pin them.

Out of scope: a responsive navigation menu, a sticky header, a chart redesign,
new chart data, any stored or generated image, and any change to the pricing or
statistics projections.

## 6. Required production changes

1. **Documentation facts variant.** The documentation renderer emits a variant
   class for its facts tables. At `max-width:40rem` the term cell does not break
   inside a token and the table scrolls inside a bounded wrapper when its
   content still exceeds the column. The landing page's transparency table is
   not given the variant.
2. **Chart labels.** At `max-width:40rem` the rendered label height is at least
   9 CSS px. Either give the chart a scroll container with a minimum drawing
   width or reduce the tick count and raise the label size; both preserve the
   server-rendered inline SVG and add no script.
3. **Navigation continuation.** Keep one row. Add a trailing fade or mask in the
   surface colour, and confirm that keyboard focus scrolls a clipped link into
   view. No wrap and no second control.
4. **Target heights.** At `max-width:40rem`, footer links and documentation
   chips reach 44px. Inline prose links are exempt.
5. **Documentation correction.** `docs/deployment.md` qualifies the no-cookie
   statement: content pages set none, and the registration pages set the
   sessionless double-submit cookie.

## 7. Ordered work packages

### Work package A — Facts variant and term column

Intent: API paths render whole at phone widths.

Required changes: the variant class in the documentation renderer, the
narrow-width rule, and the bounded scroller.

Acceptance evidence: at 390 and 320, `GET /v1/models` and `GET /v1/healthz`
render unbroken; the landing page's transparency table is unchanged at the same
widths.

### Work package B — Chart label size

Intent: a phone reader can read the axis.

Required changes: the chosen mechanism from section 6.

Acceptance evidence: the computed rendered label height at 390 is at least
9px, recorded from a rendered capture; the chart remains inline SVG with no
script.

### Work package C — Navigation cue

Intent: the clipped link reads as "more", not as breakage.

Required changes: the trailing fade or mask; a focus check.

Acceptance evidence: a capture at 390 shows the cue; tabbing reaches the last
link and it scrolls into view.

### Work package D — Target heights

Intent: touch targets meet the documented rule.

Required changes: footer link and documentation chip padding at phone widths.

Acceptance evidence: the measurement script reports zero block-level targets
under 44px at 390 and 320 on all twelve routes.

### Work package E — Cookie sentence and guards

Intent: the documentation is true and the rules cannot silently regress.

Required changes: the `docs/deployment.md` correction; a tooling guard that the
narrow-width rules and the documentation variant exist in source; an
integration assertion that the variant appears only on documentation facts
tables.

Acceptance evidence: the guard fails when a rule or the variant is removed.

## 8. Failure, cancellation, restart, contention semantics

Static markup and CSS: no request-time failure mode, no lock, no task, and no
cache. The chart is rendered per request from the same projection; a larger
label or a scroller changes only geometry. Nothing here retries or cancels.

## 9. Compatibility and migration

No migration, no configuration, no stored state, and no route change. Browsers
wider than 40rem receive byte-identical CSS output for the affected selectors.
An operator who stored a custom palette is unaffected because the change uses
existing tokens.

## 10. Required tests

- Integration (`rust/tests/public_site.rs`): a documentation facts table
  carries the variant class and the landing transparency table does not.
- Tooling: the narrow-width rules, the chart label rule, the navigation cue, and
  the 44px rule for footer and chip targets exist in `rust/src/public_site.rs`;
  the cookie sentence no longer claims every public page sets no cookie.
- Render measurement: the capture script's output for 320, 360, and 390 is
  recorded in the closure, including the computed label height and the target
  heights.
- Serial Rust execution per the repository rule.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the local render measurement at 320, 360, 390, and 1440. Record the
command; the in-app browser has no viewport control, so use a headless engine
that honors the requested width.

## 12. Documentation updates

- `docs/deployment.md` — the cookie sentence.
- `CHANGELOG.md` — the public-surface mobile correction.
- `architecture/deep-dive-dashboard.md` — only if it describes the public
  stylesheet's narrow-width behavior.

## 13. Acceptance criteria

- At 320, 360, and 390: zero document-level horizontal overflow on the twelve
  public routes; `GET /v1/models` and `GET /v1/healthz` render unbroken; chart
  labels render at least 9px; no block-level target is under 44px; the
  navigation shows a continuation cue and its last link is reachable by focus.
- At 1440: no visual change to the hero, bands, cards, tables, chart, or footer.
- No script, third-party asset, CSP change, route, or vocabulary change.

## 14. Stop conditions

Stop and report if a fix needs script, a third-party asset, a CSP change, a new
route or vocabulary entry, a change to the public palette derivation, or a
navigation redesign (wrap, burger, or second control). Stop if the chart fix
needs new data or a different projection.

## 15. Closure evidence required

The measured overflow, label-height, and target-height results at 320/360/390;
one capture per affected page at 390 and one desktop control at 1440; the
integration and tooling test names; and the corrected documentation sentence.

## 16. Handoff notes

The in-app browser has no viewport control; a headless engine that honors
`--window-size` is required, and a desktop browser window clamps below 500px on
this host. Do not trust a 390px capture taken from a clamped window: verify the
layout viewport first. The review artefacts under `artifacts/` are untracked and
must not be committed.
