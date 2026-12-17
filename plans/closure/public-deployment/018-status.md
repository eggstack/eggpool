# Public Deployment Milestone 018 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/018-public-surface-adopts-the-console-theme.md`

Source decision record:

- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md`
  (accepted)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-18--the-public-surface-adopts-the-console-theme`

Repository baseline reviewed: `abbc3966` on branch
`feat/routing-exposure-provider-family-correction`, plus the uncommitted M018
change set on the working tree.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above. No
  commit was requested for this milestone.

## 1. Executive finding

The public surface now renders the console's theme. One leaf, the existing
`[dashboard] theme`, drives both palettes: the theme's tokens are the source,
and the public palette is *projected* from them and held against a readability
floor per role, so a public page in any of the fifty bundled themes clears
WCAG AA for text and WCAG 1.4.11 for the boundaries that carry meaning. The
operating-system colour preference is no longer a palette source, the
operating-system dark block that shipped an unreadable accent and an
invisible button fill is retired, the chart's axis text is at the reading
floor, and the console's own form controls are themed instead of native.

The capability is proven at four levels: at the unit level in
`rust/src/theme.rs`, at the HTTP level in `rust/tests/public_site.rs`, at
the source level in `tests/tooling/test_public_site_theme.py`, and on a live
operator-public instance inspected in a browser. The closed-profile behaviour
is unchanged and is proven by a live `local`-profile instance running this
same binary.

This milestone does not claim: that the public site offers a theme picker,
that a visitor can choose a theme or a light or dark mode, that the chart's
categorical series are themed, that the chart's statistics window or the
stored page vocabulary changed, that the public palette equals the console's
raw tokens, or that the operator's chosen branding colour is always shipped
unchanged — it is moved when it would otherwise ship unreadable.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| ADR-0020 decision 1 — the theme system becomes a shared crate-level module, the console's behaviour unchanged | `rust/src/theme.rs` (moved from `rust/src/server/dashboard/theme.rs`), `pub mod theme;` in `rust/src/lib.rs`; the diff of the moved module is a rename whose only changes to the console-side functions are visibility widening (`pub(super)` → `pub(crate)`) and the `include_bytes!` path adjustment the move requires; `test_the_theme_system_is_shared_by_both_surfaces` | pass | The bundled theme assets stay at `rust/assets/dashboard/themes/`, so the release artifact manifest and the pinned build-manifest test are untouched by the move. |
| ADR-0020 decision 2 — the theme is the single palette source and the `prefers-color-scheme` block is retired | `SITE_CSS` in `rust/src/public_site.rs` carries no `prefers-color-scheme` block; the served page's last `:root` block is the themed one and declares `color-scheme`; `test_the_public_stylesheet_has_no_second_palette`; the live page measured `color-scheme: dark` | pass | The live instance's served HTML was checked for the retired block and for the `DEFAULT_PRIMARY_COLOR`/`DEFAULT_ACCENT_COLOR` defaults, and carries neither. |
| ADR-0020 decision 3 — the public palette is derived, never copied | `PublicPalette` and `public_palette` in `rust/src/theme.rs`, projecting the theme's page, card, chip, text, muted, border, link, and primary-button tokens; `test_the_public_palette_is_derived_from_the_theme`; the live page's eight public roles equal the projection of the console's own tokens | pass | No role is copied from a table of constants. |
| ADR-0020 decision 4 — a colour is moved only when it would otherwise ship unreadable | The unit tests over all fifty bundled themes in `rust/src/theme.rs`, including that an already-readable colour is emitted unchanged and an unreadable one is moved; the measured live ratios in section 4 | pass | Floors: 4.5:1 for text, muted text, and the accent against the page, the card, and the tinted surface; 3:1 for the control boundary against the page; 4.5:1 for the text on a filled button; 1.15:1 for the hairline. A 0.05 margin is applied so eight-bit rounding cannot land below a floor. |
| ADR-0020 decision 5 — an operator's explicit branding colour wins and is checked the same way | `a_readable_operator_branding_colour_wins_over_the_theme` and `an_unreadable_operator_branding_colour_is_moved_rather_than_shipped` in `rust/tests/public_site.rs`; the live instance, whose configured `#16202c` and `#2f7d5c` were moved to `#575e67` and `#438b6c` and are what the page renders | pass | The theme never overwrites a colour the operator chose; it only moves one that would ship unreadable, and it moves it the same way it moves its own. |
| ADR-0020 decision 6 — an unset branding colour is inherited from the theme | The branding snapshot's default primary and accent are now empty; `branding_baselines` in `rust/src/server/dashboard/site.rs` resolves the hint through `crate::theme::public_palette`; `an_unset_branding_colour_inherits_the_theme`; the live editor reading "Inherited baseline: #575e67" and "Inherited baseline: #438b6c" | pass | "The operator never chose one" stays distinguishable from "the operator chose this one": an unset field is empty and says so. |
| ADR-0020 decision 7 — the chart's categorical series palette is not themed | `--chart-1` … `--chart-6` are unchanged in `SITE_CSS`; the chart's grid, axis text, and legend take the theme's muted and border colours | pass | A stacked chart needs six hue-distinct series; the series stay a design constant while the text and rules around them follow the theme. |
| ADR-0020 decision 8 — the chart's axis text is at least 12 pixels | The axis rule in `SITE_CSS` declares `font-size: 12px`; the live chart's axis text measured 12 pixels, up from 11; `test_the_chart_axis_text_is_at_least_the_reading_floor` | pass | The floor is applied in the stylesheet, not in the renderer. |
| ADR-0020 decision 9 — the console's form controls are themed generically | The `:where()` rule over plain inputs, textareas, and selects in `rust/assets/dashboard/static/dashboard.css`; `test_the_console_themes_its_generic_form_controls`; the live editor's fields measured as themed, not native | pass | The rule carries zero specificity, so every component rule still outranks it; the live number stepper keeps `border-radius: 0` and its own padding. Checkboxes, radio buttons, and hidden inputs are excluded. |
| ADR-0020 decision 10 — the public surface stays server-rendered and script-free | The theme is projected into the inline stylesheet the page already carries; the live `/site`, `/site/stats`, `/site/docs/quickstart`, `/site/register`, and `/site/verify` pages each measured `scripts: 0`, no external subresource, and the unchanged public content security policy; no new public route | pass | No browser-side request, no script, no third-party asset. |
| ADR-0020 decision 11 — the fallback shell carries the theme too | The fallback shell in `rust/src/server/registration.rs` emits the same `public_palette_css` block; `test_the_registration_fallback_carries_the_theme` | pass | A fallback page is not the one page on the surface that keeps the old palette. |
| ADR-0020 decision 12 — no configuration leaf, no migration, and no stored state | `test_the_public_theme_needs_no_second_configuration_leaf`; the migration directory still holds exactly 79 files; no `public_site.theme` leaf and no stored theme row exist | pass | `[dashboard] theme` is the only switch, exactly as M005 decided for the public site. |
| Acceptance criterion 1 — a public page carries the selected theme's palette and the console's `/static/theme.css` is unchanged | The live page's served palette equals the theme's projection; the console-side theme functions are unchanged in the module diff | pass | The console's own endpoint is unchanged by construction: the module diff shows no change to the code that emits its tokens. |
| Acceptance criterion 2 — every bundled theme's public palette clears the floors | The unit test over all fifty bundled themes in `rust/src/theme.rs` | pass | The test fails if any theme's text, muted text, or accent drops below 4.5:1 against the page, the card, or the tinted surface, or the control boundary below 3:1 against the page. |
| Acceptance criterion 3 — an operator's branding colour wins and is moved only when unreadable | The two HTTP-level tests and the live instance | pass | Measured live: the configured `#16202c` became `#575e67` and `#2f7d5c` became `#438b6c`, both readable against the theme's surfaces. |
| Acceptance criterion 4 — an unset branding colour inherits the theme, and the editor says so | The editor's inherited-baseline hints, measured live as `#575e67` and `#438b6c` — the colours the page actually renders | pass | The hint names the rendered value, not the raw configured one. See section 4's defect 4. |
| Acceptance criterion 5 — no `prefers-color-scheme` block and a 12-pixel chart axis | The stylesheet guard and the live axis measurement | pass | The last `:root` block in the served HTML is the themed one. |
| Acceptance criterion 6 — the console's generic controls are themed and the site editor shows no native white input | The live editor measurement: every text input, textarea, and select measured background `rgb(9,8,8)`, colour `rgb(228,25,81)`, `0.78872px solid rgb(228,25,81)` border, 2-pixel radius, and 16-pixel text, against the baseline's `rgb(255,255,255)` fill with black text | pass | The native white rectangles are gone. |
| Acceptance criterion 7 — a `local` instance is behaviourally identical to the baseline | The live `local`-profile instance on `127.0.0.1:11888` running this same binary | pass | The anonymous apex answers 303 to `/login`; all thirteen public paths answer 401 `application/json`; an operator session receives the overview at `/` and 404 at `/site` and `/site/docs/quickstart`. |

### Defects found by live inspection and fixed before closure

| Defect | Fix | Permanent guard |
|---|---|---|
| The dark palette shipped an accent at 3.64:1 against the page and a primary button fill at 1.03:1, so the accent links and the button fill were unreadable | The `prefers-color-scheme` block is retired and the palette is derived against a floor | The unit test over all fifty themes, and `the_served_public_page_carries_a_readable_theme_palette` |
| The chart's axis text was 11 pixels | The axis rule declares 12 pixels | `test_the_chart_axis_text_is_at_least_the_reading_floor` |
| The console's generic form controls were unstyled, so the site editor rendered native white boxes on a near-black surface | A zero-specificity `:where()` rule over plain controls in `dashboard.css` | `test_the_console_themes_its_generic_form_controls` |
| The editor's "Inherited baseline" hint named the raw configured colour (`#16202c`, `#2f7d5c`) while the page rendered the moved colour (`#575e67`, `#438b6c`) | The hint is resolved through the same projection the page uses | `the_baseline_names_the_colour_the_page_renders` and `an_unset_branding_colour_inherits_the_theme` in `rust/src/server/dashboard/site.rs` |
| The registration surface rendered its inputs and its button as native browser controls and gave its status message no treatment, because the control rules were scoped to `.site-card` and the registration body renders directly inside `.site-main` | The control and status rules are scoped to `.site-main` | `the_registration_surface_shares_the_themed_control_rules` in `rust/tests/public_site.rs` and `test_the_registration_surface_shares_the_themed_control_rules` in `tests/tooling/test_public_site_theme.py` |

One factual correction was made to the ADR's own text while it was still
uncommitted: it counted the bundled themes as "fifty-three". The asset
directory holds fifty theme files and `THEME_NAMES` holds fifty-one entries
(the `default` alias). The record now says "fifty".

## 3. Production implementation evidence

- `rust/src/theme.rs` (moved from `rust/src/server/dashboard/theme.rs`):
  the shared theme system, plus the new `PublicPalette` type,
  `public_palette`, `public_palette_css`, `theme_contrast_ratio`, the
  `PUBLIC_TEXT_MINIMUM_CONTRAST`, `PUBLIC_CONTROL_MINIMUM_CONTRAST`, and
  `PUBLIC_HAIRLINE_MINIMUM_CONTRAST` floors, the `PUBLIC_CONTRAST_MARGIN`
  rounding margin, and four unit tests.
- `rust/src/lib.rs`: `pub mod theme;`.
- `rust/src/server/dashboard/mod.rs`: the console reads
  `crate::theme::*` and declares no private theme module.
- `rust/src/public_site.rs`: `SITE_CSS` without the `prefers-color-scheme`
  block, with `--site-primary-text`, `--site-accent-text`, and
  `--site-control-border`, a 12-pixel chart axis, and the control rules
  scoped to `.site-main`.
- `rust/src/server/public_site.rs`: `render_shell` emits the theme block
  after the stylesheet and then the operator's branding override; the
  registration document carries the same block.
- `rust/src/server/registration.rs`: the fallback shell carries the theme
  block.
- `rust/src/server/dashboard/site.rs`: `branding_baselines` resolves the
  editor's inherited-baseline hint through the same projection the page uses.
- `rust/src/server/dashboard/render/site.rs`: the editor's hint text.
- `rust/assets/dashboard/static/dashboard.css`: the generic
  `:where()`-scoped form-control rule.
- `rust/assets/dashboard/manifest.json`, `rust/assets/runtime-manifest.json`,
  `scripts/dashboard_parity/browser.py`: the pinned stylesheet hash and the
  frozen-oracle divergence reason that follow the `dashboard.css` change.

## 4. Verification commands and results

All commands ran locally in the worktree at the baseline above; none was
skipped.

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0, no
  warnings.
- `cargo check --workspace --all-targets --no-default-features`: exit 0.
- `cargo clippy --workspace --all-targets --no-default-features -- -D
  warnings`: exit 0, no warnings.
- `cargo test --workspace --all-targets -- --test-threads=1`: exit 0.
  107 test targets, 1,593 passed, 0 failed, 2 ignored.
- `cargo test --test public_site -- --test-threads=1`: exit 0, 40 passed,
  0 failed. The target held 36 tests before this milestone.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: exit 0.
  334 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py`: exit 0,
  `status: pass`.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0.
- `uv run ruff check scripts/ tests/tooling/`: exit 0, all checks passed.
- `uv run pyright scripts/`: exit 0, 0 errors.
- `uv sync --locked`: exit 0.

CI parity is claimed for the commands CI runs; the CI workflow itself was not
executed here.

### Live instance observation

A throwaway operator-public instance was rebuilt with the changed binary and
restarted on `127.0.0.1:11887` with an isolated home and configuration
directory (`artifacts/m017-visual/`, untracked). Its profile is
`public-invited` and its configured branding colours are `#16202c`
(primary) and `#2f7d5c` (accent), so the operator-colour path was exercised
live. The instance was stopped after the inspection, and no listener remains
on the fixture's ports.

Measured in the in-app browser at a 2001x1136 viewport against that instance:

| Observation | Result |
|---|---|
| The palette the page serves | `--site-page` `#090808`, `--site-surface` `#16090c`, `--site-surface-2` `#220b10`, `--site-text` `#e83466`, `--site-muted` `#b6657b`, `--site-accent` `#438b6c`, `--site-primary` `#575e67`, and `color-scheme: dark` |
| The operator's configured colours | `#16202c` → `#575e67` and `#2f7d5c` → `#438b6c`: both were unreadable on the theme's page and were moved; the page renders the moved values |
| Text contrast, `#e83466` | 4.871:1 on the page, 4.742:1 on the card, 4.553:1 on the tinted surface — floor 4.5:1 |
| Muted-text contrast, `#b6657b` | 4.893:1, 4.763:1, 4.572:1 — floor 4.5:1 |
| Accent contrast, `#438b6c` | 4.904:1, 4.774:1, 4.583:1 — floor 4.5:1 |
| Control boundary, `#e41951` on the page | 4.34:1 — floor 3:1 |
| Text on the filled primary action | `#ffffff` on `#575e67`: 6.558:1 — floor 4.5:1 |
| Text on the filled accent action | `#000000` on `#438b6c`: 5.148:1 — floor 4.5:1 |
| `/site` | hero, card grid, and body card in the theme's palette; `overflowX: false`; 0 script elements |
| `/site/stats` | metric tiles at `#220b10`, summary and freshness in the theme's colours, chart axis text at 12 pixels; `overflowX: false`; 0 script elements |
| `/site/docs/quickstart` | `.site-code` at `#220b10`, themed documentation sections; `overflowX: false`; 0 script elements |
| `/site/register` after the fix | the three inputs measure background `rgb(22,9,12)`, colour `rgb(232,52,102)`, a `0.78872px solid rgb(228,25,81)` border, an 8-pixel radius, `9.6px 11.2px` padding, 16-pixel text, and a 480-pixel width; the "Create account" button measures background `rgb(87,94,103)` with white text and an 8-pixel radius; the labels measure weight 550 |
| `/site/verify` (a refused link, so the status box renders) | the status message measures background `rgb(34,11,16)`, colour `rgb(232,52,102)`, a `3.9436px solid rgb(67,139,108)` left border, `10.4px 12.8px` padding, an 8-pixel radius, and 16-pixel text |
| The console site editor at `/admin/site` | every text input, textarea, and select measures background `rgb(9,8,8)`, colour `rgb(228,25,81)`, a `0.78872px solid rgb(228,25,81)` border, a 2-pixel radius, `5.6px 8.8px` padding, and 16-pixel text; the textareas render as blocks 1350 pixels wide; `overflowX: false`; the theme picker keeps its own component treatment at `rgb(10,0,0)` and 13.6 pixels |
| The editor's branding hints | "Primary color (#rrggbb) (max 7 characters)" reads "Inherited baseline: #575e67" and "Accent color (#rrggbb) (max 7 characters)" reads "Inherited baseline: #438b6c" — the colours the page actually renders |
| The console's other pages | the component rules still win: the number stepper keeps `border-radius: 0` and its own padding, and the period, filter, and timeseries selects keep their own sizes |

Measured over HTTP against a `local`-profile instance started from the same
rebuilt binary on `127.0.0.1:11888` with its own isolated home
(`artifacts/m017-visual/local/`, untracked):

| Observation | Result |
|---|---|
| Anonymous `GET /` | 303 with `Location: /login` |
| Anonymous `GET /site`, `/site/stats`, `/site/docs`, the six topic paths, `/site/pricing`, `/site/about`, `/site/register` | 401 `application/json`, 29 bytes, on all thirteen — none is mounted under a closed profile |
| `POST /login` with the operator credential and an `Origin` header | 303, setting the session cookie |
| Operator session `GET /` | 200, the dashboard overview |
| Operator session `GET /site` and `GET /site/docs/quickstart` | 404 — the paths are not mounted |

### The operator-colour movement recorded in the hint

The editor's inherited-baseline hint names the colour the page renders rather
than the colour the operator typed. That is a refinement of how ADR-0020's
decisions 5 and 6 are presented, not a change to either: an operator's colour
still wins and is still moved only when it would ship unreadable, and an unset
colour still inherits the theme. Naming the rendered value keeps the editor
honest about what a visitor will see.

## 5. Invariant review

- `local` mounts no public route, reads no public site row, and answers an
  anonymous root with the sign-in handoff exactly as before: unchanged, and
  proven by the live `local` instance and by the closed-profile tests.
- The public site stays out of `is_unconditionally_public` and stays behind
  the operator-public profile check before the access-state read: unchanged,
  and the existing tooling guards for it still pass.
- The console's `/static/theme.css` output for a given theme name does not
  change: the moved module's console-side functions are unchanged in the
  diff, and the release artifact manifest is untouched by the move.
- The stored page vocabulary stays exactly the eight slugs, and the console
  editor keeps its grammar: unchanged.
- The chart's series palette and the statistics window are unchanged:
  unchanged.
- No secret, prompt, raw body, or payment data entered a row, a log, a
  diagnostic, or a public page: the change writes nothing.
- The `[public_site]` leaves stay restart-required and no leaf was added:
  the change touches no configuration.
- Migrations stay append-only: none was added, and the count stays at 79.

## 6. Failure and recovery review

- The palette is a pure function of the bundled theme assets: no partial
  state, no writer, no cancellation boundary.
- A theme whose asset were missing resolves to the default theme through
  `selected_theme`, and the fallback shell carries the same block, so no page
  renders with an empty palette.
- The console's lifecycle is unchanged: the theme leaf is restart-required and
  the public surface reads the same validated configuration the router was
  built from, so the two cannot disagree under one process.
- A moved colour is moved deterministically, so two instances on the same
  theme and the same branding render the same page.

## 7. Migration and compatibility review

No schema migration, no configuration leaf, no protocol change, and no change
to any inference, billing, or console surface. The migration directory still
holds 79 files. No public route was added, removed, or changed.

Two presentational changes are worth naming because they are visible. An
operator-public instance that configured no branding colour now renders the
theme's palette instead of the retired embedded navy-and-green defaults; an
instance that configured one keeps it. And the operating-system colour
preference is no longer honoured on the public surface, so a visitor who
prefers light mode sees the theme's mode.

The console's own layout, navigation, and markup are unchanged; only the
generic form-control rules were added.

## 8. Security review

The public surface's gates are untouched: a profile-gated mount, the
profile-aware predicate before the access-state read, and continued exclusion
from the profile-blind unconditional-public list. The theme adds no route, no
state, and no storage.

The public content security policy is unchanged: `default-src 'none'`, the
inline stylesheet, the instance's own images, and no framing. The theme is
projected into the inline stylesheet the page already carries, so the change
adds no network request, no browser-side computation, and no new attack
surface. The live pages were measured at zero script elements and no
third-party asset.

The derivation reads only the bundled theme assets and computes a
constant-size token set. It adds no unbounded read and no lock. The theme
name is normalised by `selected_theme`, so an unknown name resolves to the
default theme rather than to an empty stylesheet. No credential, secret,
prompt, raw body, or payment datum is involved in the palette, the
stylesheet, or any diagnostic.

## 9. Documentation and operations

Updated: `docs/deployment.md` (the public surface follows the console theme,
and an unset branding colour is inherited from it), `docs/api-reference.md`
(the public pages carry the theme block), `architecture/overview.md` (the
shared theme module in the module map), `architecture/deep-dive-dashboard.md`
and `architecture/deep-dive-on-prem-user-access.md` (the theme projection
and the console form-control rule), `AGENTS.md` (the public-surface theme
conventions), and `CHANGELOG.md` (the change under Unreleased).

Guards added: `tests/tooling/test_public_site_theme.py` (eight checks over
the shared module, the retired second palette, the chart axis floor, the
console's generic controls, the derived palette, the absence of a second
configuration leaf, the fallback shell, and the registration surface's control
scope) and one new HTTP-level test in `rust/tests/public_site.rs`.

Guards unchanged and still passing: the public-site surface guard, the
registration-surface guard, the front-door guard, the public-statistics
disclosure guard, the architecture census, and the dashboard-parity
projection.

Operations: no new configuration, no migration to apply, no new command, and
no diagnostic. The operator observes the change by opening the public site and
the console, which now share one palette.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The public palette is derived rather than literal, so an operator who configured a branding colour sees a moved value (`#16202c` → `#575e67`) rather than the colour they typed. | An operator who expects the typed hex to appear verbatim will see the readable variant instead. | None required. ADR-0020 decision 5 fixes this behaviour, and the editor's inherited-baseline hint now names the value the page renders, so the movement is visible where the colour is configured. |
| low | The operating-system colour preference is no longer honoured on the public surface. | A visitor who prefers light mode sees the theme's mode. | None required. ADR-0020 decision 2 and the recorded assumptions fix this behaviour deliberately. |
| low | The in-app browser cannot sign in to the console because its form post carries no provenance headers. | The console editor was exercised through a seeded session cookie instead of a browser sign-in. | None for the runtime. A browser-provider property, unchanged from M017. |

No critical, high, or medium findings are open.

## 11. Roadmap disposition

Milestone closed. The next dependency may proceed: nothing in this roadmap
waits on the public theme, and it waits on nothing beyond the closed M005
public-site surface, the closed M015 public stats, the closed M016 front door,
the closed M017 information experience, and the accepted ADR-0020.

The blocked-work audit promotes nothing new: public-deployment M008 keeps its
operational hardware dependency and M010 keeps its operator-billing-service
evidence dependency, and the already-ready M011 and M013 are unaffected. The
public-deployment roadmap stays `closing`.

## 12. Registry updates

- `plans/registry.md`: the public-deployment subsystem row stays `closing`
  with M018 named as closed, a new M018 row is added to the milestone table,
  and a dated closure-audit paragraph is added.
- `plans/subsystems/public-deployment-roadmap.md`: Milestone 18 is added
  with its class, objective, dependencies, deliverable boundary, exit
  conditions, and identifier; the milestone status table gains a row for 18.
