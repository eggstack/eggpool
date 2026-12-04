# Public Deployment Milestone 019 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/019-operator-settable-public-appearance-and-developer-grade-public-site.md`

Source decision record:

- `plans/adrs/ADR-0021-public-appearance-is-operator-stored-and-rendered-through-a-pixel-design-system.md`
  (accepted; supersedes ADR-0020 decision 12 for the public surface only)

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-19--the-operator-settable-public-appearance-and-the-developer-grade-public-site`

Repository baseline reviewed: `abbc3966` on branch
`feat/routing-exposure-provider-family-correction`, plus the uncommitted M018
change set on the working tree.

Implementation commits or pull requests:

- None. The work is uncommitted on the working tree at the baseline above. No
  commit was requested for this milestone.

## 1. Executive finding

The public site's appearance is now the operator's, live, from the console. It
is stored state on the row the operator's public site content already lives
in — one additive migration (v80) gives the `public_site_state` singleton a
`theme` column and one nullable colour column per palette role — so the
appearance and the copy are one override set, one audit row, and one
revision. There is no configuration leaf and no second appearance store: the
nine restart-required `public_site.*` rows are unchanged, and an operator who
never opens the editor sees exactly the M018 behaviour, because an absent
stored theme inherits `[dashboard].theme` and an absent stored colour
inherits the theme's projection.

Every stored colour is a **seed**, not a bypass. A role's seed is the
operator's stored override when one is set and the theme's projection
otherwise; the seed is then checked against the floors the palette is checked
against, and a colour that would ship unreadable is moved to the nearest
readable one while a colour that already clears its floor is emitted
unchanged. The order is fixed and is part of the decision: the page and the
surface settle first, the tinted surface derives from the surface and the
text, and only then are the text, the muted text, the accent, the border, and
the control boundary checked against the surfaces they are actually read on.

The public surface is rebuilt as a code-owned **pixel design system** whose
aesthetic is carried by geometry rather than by a fixed palette — square
corners, two-pixel borders, hard offset shadows, a stepped canvas grid, and
8-bit sprites the server draws as inline SVG rectangles. That is what lets the
same design read correctly in all fifty bundled themes, light ones included.
The landing page is rebuilt as a developer product surface: a hero carrying
the operator's own stored title, a terminal panel showing the request a
developer makes first and the `200 OK` it gets back, a technical ticker, the
request-path pipeline from the client through the gateway to an upstream, a
transparency section stating what the instance publishes and what it never
publishes, and the documentation grid.

The disclosure surface did not widen. The landing page reads **no**
statistics: the live figures stay on `/site/stats` behind the same per-peer
read budget and the same fixed 24-hour window, and the landing page's
transparency section states the window and the boundary and links to the
figures. The transparency statement is code-owned because it describes the
disclosure boundary itself, and an operator cannot publish a claim the
projection does not keep.

The capability is proven at four levels: at the unit level in
`rust/src/theme.rs` and `rust/src/public_site_content.rs`, at the HTTP level
in `rust/tests/public_site.rs` and `rust/tests/public_site_content.rs`, at
the source level in `tests/tooling/test_public_site_appearance.py`, and on a
live operator-public instance whose appearance was changed through a live
administrator POST and observed in a browser in a dark theme and in a light
theme.

This milestone does not claim: that a visitor can choose a theme or a light
or dark mode, that the appearance is per-page, that the landing page carries
live traffic figures, that the transparency statement is operator-editable,
that the chart's categorical series palette is themed, that the statistics
window, the disclosure projection, or the per-peer read budget changed, that
an operator's stored colour is always shipped verbatim — it is moved when it
would otherwise ship unreadable, exactly as the theme's own colours are — or
that the console's own visual design changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| ADR-0021 decision 1 — the public appearance is operator-stored state on the existing singleton, with no configuration leaf and no second store | `rust/assets/db/migrations/0080_public_site_appearance.sql`; `PublicSiteState`/`StateUpdate` in `rust/src/public_site_content.rs`; `appearance_overrides`; the guard `test_the_public_appearance_lives_on_the_public_site_singleton` in `tests/tooling/test_public_site_appearance.py`; the absence of any `public_site.theme` leaf in `rust/src/config.rs` | pass | The migration alters the one singleton with nullable columns only. No `public_site_theme` or `public_site_appearance` table exists, and no configuration leaf was added. |
| ADR-0021 decision 2 — the stored theme name resolves through the console's own bundled catalogue | `resolve_public_theme` and `PublicPaletteOverrides::seeded` in `rust/src/theme.rs`; `PublicSiteContentError::UnknownTheme`; `theme_select` in `rust/src/server/dashboard/render/site.rs` | pass | An absent stored name inherits `[dashboard].theme`; an unknown name is refused on write with a named error and normalised on read by `selected_theme`. The editor's picker lists `THEME_NAMES` and carries an explicit "Inherit the console theme" entry, plus an "(unavailable)" entry for a stored name that has since left the catalogue. |
| ADR-0021 decision 3 — a stored colour is projected through the same derivation the theme's own colours go through, in a fixed order | `public_palette(theme_name, &overrides)` in `rust/src/theme.rs`; the unit tests for an override that wins, one that inherits, one that is moved, and one already above its floor; `PublicSiteState`'s own validation | pass | The derivation order is page → surface → tinted surface → text, muted, accent, border, control boundary → fills. A stored text colour is checked against the operator's own stored page colour. The floors are unchanged: 4.5:1 for text, muted text, and the accent against the page, the surface, and the tinted surface; 3:1 for the control boundary against the page; 4.5:1 for the text on a filled button; 1.15:1 for the hairline. |
| ADR-0021 decision 4 — the public surface renders through a code-owned pixel design system that is palette-agnostic | `SITE_CSS` in `rust/src/public_site.rs`; the guard over the stylesheet in `tests/tooling/test_public_site_appearance.py`; the live measurements in section 4 | pass | Every colour the design system uses is a projected role. The geometry carries the aesthetic: no `border-radius` anywhere, 2-pixel borders, a hard 4-pixel offset shadow, a 16-pixel stepped canvas grid, and server-rendered SVG sprites with crisp-edge rendering. |
| ADR-0021 decision 5 — the motion is CSS-only, stepped, and honours the reduced-motion preference | The animation rules in `SITE_CSS`; the guard that every animation rule sits inside `@media (prefers-reduced-motion: no-preference)` | pass | The public surface runs no script, so every animation is a CSS keyframe, and stepped timing is used where the motion is meant to read as pixel movement. The static rendering is the default. |
| ADR-0021 decision 6 — the landing page is rebuilt as a developer product surface | `render_home`, `render_ticker`, `render_pipeline`, `render_transparency`, `pixel_sprite`, `brand_sprite`, and `arrow_sprite` in `rust/src/server/public_site.rs`; the live page inspection in section 4 | pass | The terminal panel, the pipeline, the chips, and the transparency section are code-owned; the headline, the tagline, the intro, and the body remain the operator's stored copy. |
| ADR-0021 decision 7 — the landing page does not read the public statistics | `render_home` in `rust/src/server/public_site.rs` calls no statistics projection; the statistics read remains in `render_stats` behind the existing per-peer budget | pass | The landing page's transparency section states the fixed 24-hour window and the disclosure boundary and links to `/site/stats`. The window, the projection, and the budget are unchanged. |
| ADR-0021 decision 8 — the vocabulary, the routes, and the gates are unchanged | `PAGE_SLUGS` still holds eight slugs; `public_site_docs.rs` still holds six code-owned topics; `server/middleware.rs::is_public_site_path` is untouched; `is_unconditionally_public` is untouched | pass | No public route was added, removed, or changed. The three gates — the profile-gated mount, the profile-aware predicate before the access-state read, and the exclusion from the profile-blind unconditional-public list — are unchanged. |
| Acceptance criterion — the operator sets the theme and each palette role from the console and sees it on the next public request with no restart | The live administrator POST `POST /admin/site/state` with `theme=Catppuccin Latte`; the next `GET /site` served the light theme's palette with no restart; the editor then rendered `value="Catppuccin Latte" selected` | pass | The appearance is read per request from the bounded singleton row, so a save is live. Clearing the theme restored the console's theme. |
| Acceptance criterion — a stored colour that would ship unreadable is moved, and one that already clears its floor is rendered as chosen | The unit tests in `rust/src/theme.rs`; the editor's inherited-baseline hint, which named the rendered value `#cdd1db` rather than the raw stored colour | pass | The hint names the colour the page actually renders, so the movement is visible where the colour is configured. |
| Acceptance criterion — the landing page renders a hero, a terminal panel, a technical ticker, a request-path pipeline, a transparency section, and a documentation grid | The live page: `site-hero-landing` ×1, `site-terminal` ×13, `site-ticker` ×7, `site-pipeline` ×11, `site-transparency` ×3, `site-sprite` ×6 | pass | The nine documentation cards rendered as a four-column grid of 265-pixel columns; an earlier build lost the grid's section wrapper and rendered one column, which the closure fixed. |
| Acceptance criterion — every public page renders the design system in a dark theme and in a light theme | The live inspection in both the console's dark theme and the stored `Catppuccin Latte` light theme: square corners, hard shadows, the pixel grid, and a themed terminal, documentation sidebar, and registration form | pass | The geometry, not the palette, carries the aesthetic, so the light theme reads the same way the dark one does. |
| Acceptance criterion — every animation is CSS-only, stepped, and disabled under a reduced-motion preference | The stylesheet guard over the `prefers-reduced-motion: no-preference` guard; the live page's animation names | pass | The marquee, the terminal caret, and the pipeline flow are the only motions. |
| Acceptance criterion — no public page contains a script or references a third-party asset | The live `/site`: 0 `<script` elements, 0 `javascript:` occurrences, 0 `<iframe` elements, and no third-party subresource; the public content security policy is unchanged | pass | The only external references are the operator's own `https://example.com/terms` and `/privacy` links. |
| Acceptance criterion — the statistics window, the projection, and the read budget are unchanged, and the landing page reads no statistics | The landing page carries no statistics projection call; the statistics page and its budget are untouched by this milestone | pass | The live figures remain the single anonymous surface that reads the projection. |
| Acceptance criterion — `local` is unchanged | A `local`-profile instance started from the same rebuilt binary answers 303 to `/login` at the anonymous root and 401 `application/json` on all thirteen public paths | pass | The closed profile mounts no public route and reads no public site row. |

### Defects found by live inspection and fixed before closure

| Defect | Fix | Permanent guard |
|---|---|---|
| The landing page rebuild dropped the `site-cards` section wrapper, so the documentation grid rendered as a single column | The wrapper is restored around the card grid | The live grid measurement (four columns, nine cards) and the guard over the landing page's developer sections |
| `--site-raise` was written as a stray class rule outside the `:root` block, so every panel's `box-shadow` resolved to `none` and the whole design read as flat | The custom property is declared inside `:root` | The live computed-style measurement of `box-shadow` |
| The entrance stagger (a `site-rise` keyframe with `backwards` fill) left the hero copy invisible at first paint | The entrance stagger and the `site-rise` keyframes are removed; motion is now only the marquee, the caret, and the pipeline flow | The live first-paint measurement of the hero copy's visibility |
| The hero's two actions stacked instead of sitting side by side | The landing-page call to action is shortened to "Endpoint quickstart"; the documentation-index button keeps the longer wording | The live measurement of the hero row's layout |

Four further defects were found by the verification matrix rather than by
inspection, and fixed before closure.

| Defect | Fix | Permanent guard |
|---|---|---|
| Strict Clippy rejected three constructions in the new code: a `map(|value| value.clone())` closure, a `format!` with no argument, and an `unwrap_or_else` over a plain value | Each was rewritten in the idiom Clippy requires | `cargo clippy --workspace --all-targets -- -D warnings` and its no-default twin, both run in the matrix |
| The migration worker's pin move updated the runtime manifest's migration count but not its `checksums.json` hash, so the release artifact drifted from its lock | The pinned hash is re-locked against the new ledger | `rust_owned_runtime_assets_are_complete_and_hash_locked` in `rust/tests/build_manifest.rs` |
| Six assertions in `rust/tests/database_compatibility.rs` still pinned the chain at 79 — the fresh-database count, the historical-fixture upgrade, the schema-54 image, the security-event vocabulary, the v64 null-scope chain, and the populated-v74 upgrade | Each pin moved to 80, and the forward-only upgrade's length moved from 25 to 26 | The six assertions themselves, in the serial Rust suite |
| The ticker's marquee was declared `linear`, so one of the three motions was smoothly interpolated rather than stepped — which ADR-0021 decision 5 does not allow | The marquee is declared `steps(60,end)`, and the guard now requires **every** animation declaration in the motion block to be stepped, not just one of them | `test_the_public_motion_is_stepped_and_reduced_motion_safe` in `tests/tooling/test_public_site_appearance.py`; the live page measures `animation-timing-function: steps(60)` |

The matrix is green after these fixes.

## 3. Production implementation evidence

- `rust/assets/db/migrations/0080_public_site_appearance.sql` (new): the
  additive migration. Nullable `theme`, `page_color`, `surface_color`,
  `surface_alt_color`, `text_color`, `muted_color`, and `border_color`
  columns on the `public_site_state` singleton, each colour column carrying
  the `#rrggbb` GLOB check the existing two carry and the theme column
  bounded to 128 characters.
- `rust/assets/db/migrations/checksums.json`: the v80 entry, 80 entries in
  total.
- `rust/assets/runtime-manifest.json`: the migration count at 80 and the
  `checksums.json` hash re-pinned.
- `rust/src/db/migrations.rs` and `rust/tests/build_manifest.rs`: the
  canonical inventory count and the pinned count.
- `rust/src/theme.rs`: `PublicPaletteOverrides`, `resolve_public_theme`,
  `PublicPaletteOverrides::seeded`, `public_palette(theme_name, &overrides)`
  with the fixed derivation order, and the `public_palette_css` projection
  that now emits the design system's geometry tokens.
- `rust/src/public_site_content.rs`: the seven new fields on
  `PublicSiteState` and `StateUpdate`, `PublicSiteContentError::UnknownTheme`,
  the colour and theme-name validation in `validate_state`, the new columns in
  `read_state` and `write_state`, and `appearance_overrides`.
- `rust/src/public_site.rs`: `SITE_CSS` rebuilt as the pixel design system.
- `rust/src/server/public_site.rs`: `site_content` resolves the stored
  appearance per request; `render_home`, `render_ticker`, `render_pipeline`,
  `render_transparency`, `pixel_sprite`, `brand_sprite`, and
  `arrow_sprite` are the rebuilt landing page.
- `rust/src/server/dashboard/site.rs` and
  `rust/src/server/dashboard/render/site.rs`: the editor's theme picker, the
  six colour fields, and `appearance_baselines`, which resolves the
  inherited-baseline hint through the same projection the page uses.
- `rust/src/server/registration.rs`: the fallback shell carries the resolved
  palette.
- `rust/tests/public_site.rs` (44 tests) and
  `rust/tests/public_site_content.rs` (17 tests).
- `tests/tooling/test_public_site_appearance.py` (new, eight guards) and the
  revised `tests/tooling/test_public_site_theme.py`.

## 4. Verification commands and results

All commands ran locally in the worktree at the baseline above; none was
skipped.

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`:
  exit 0, no warnings.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features`:
  exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings`:
  exit 0, no warnings.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1`:
  exit 0. 107 test targets, 1,606 passed, 0 failed, 2 ignored.
- `cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1`:
  exit 0, 44 passed, 0 failed. The target held 36 tests before this milestone.
- `cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1`:
  exit 0, 17 passed, 0 failed.
- `uv sync --locked`: exit 0.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0, 86 files already
  formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0, all checks passed.
- `uv run pyright scripts/`: exit 0, 0 errors.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: exit 0.
  342 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py`: exit 0, `status: pass`.

CI parity is claimed for the commands CI runs; the CI workflow itself was not
executed here. The suite was run twice: the first pass found the Clippy, the
manifest-pin, the migration-count, and the ticker defects listed above, and
the second pass — the one recorded here — is the one that was green.

The strict-Clippy, no-default-check, no-default-clippy, and no-default-test
invariants all hold. `--no-default-features` is checked and linted clean, and
the full serial suite was run with the default feature set.

### Live instance observation

A throwaway operator-public instance was rebuilt with the changed binary and
restarted on `127.0.0.1:11887` with an isolated home and configuration
directory (`artifacts/m017-visual/`, untracked). Its profile is
`public-invited`. The appearance was changed through a live administrator
POST — a session cookie and the `eggpool_csrf` double-submit token taken
from `POST /login` and the editor's form — and the effect was observed on the
very next public request, with no restart.

Measured in the in-app browser against that instance, in the console's own
theme and in the stored `Catppuccin Latte` light theme:

| Observation | Dark (console theme) | Light (stored `Catppuccin Latte`) |
|---|---|---|
| The palette the page serves | `--site-page` `#090808`, `--site-surface` `#1e090f`, `--site-surface-2` `#290912`, `--site-text` `#e83868`, `--site-muted` `#b7667d`, `--site-accent` `#458c6d`, `--site-primary` `#575e67`, `--site-border` `#E41951` | `--site-page` `#DCE0E8`, `--site-surface` `#cdd1db`, `--site-surface-2` `#c5c9d4`, `--site-text` `#4C4F69`, `--site-muted` `#52545e`, `--site-accent` `#245f44`, `--site-primary` `#16202c`, `--site-border` `#9CA0B0` |
| `color-scheme` | `dark` | `light` |
| The hero's `box-shadow` | `rgb(66, 48, 53) 0 1px 0 inset, rgb(21, 6, 10) 0 -1px 0 inset, rgb(107, 15, 40) 4px 4px 0` | `rgb(213, 216, 224) 0 1px 0 inset, rgb(143, 146, 153) 0 -1px 0 inset, rgb(176, 180, 190) 4px 4px 0` |
| The hero's `border-radius` | `0px` | `0px` |
| The documentation grid | `display: grid`, four columns of 265 pixels, nine cards | `display: grid`, four columns of 265 pixels, nine cards |
| The hero copy's opacity at first paint | `1` | `1` |
| Script elements | 0 | 0 |
| Frames | 0 | 0 |
| Horizontal overflow | none | none |
| The ticker's timing function | `steps(60)` | `steps(60)` |
| The terminal caret's timing function | `steps(1)` | `steps(1)` |

The served `/site` measured 27,631 bytes and carried the sections
`site-hero-landing` ×1, `site-terminal` ×23, `site-ticker` ×22,
`site-pipeline` ×19, `site-transparency` ×3, `site-sprite` ×7, and
`site-cards` ×2, with 0 `<script` elements, 0 `javascript:` occurrences,
0 `<iframe` elements, and no `prefers-color-scheme` block. The only
external references are the operator's own `https://example.com/terms` and
`/privacy` links.

The administrator flow was exercised over HTTP with a live POST, not
simulated:

| Step | Result |
|---|---|
| `POST /login` with the operator credential and an `Origin` header | 303, setting the session cookie and the `eggpool_csrf` cookie |
| `GET /admin/site` | 200, 21,835 bytes, carrying "Public site theme", the "Inherit the console theme" entry, the bundled catalogue, and all six colour fields |
| `POST /admin/site/state` with `theme=Catppuccin Latte` | 200 |
| The next `GET /site` | The palette changed with no restart: page `#090808` → `#DCE0E8`, surface `#1e090f` → `#cdd1db`, text `#e83868` → `#4C4F69` |
| `GET /admin/site` after the write | The picker shows `value="Catppuccin Latte" selected` |
| The editor's inherited-baseline hints | They name the colour the page renders: `#575e67`/`#458c6d` on the console theme, `#16202c`/`#245f44` on the light theme |
| `POST /admin/site/state` with `text_color=#101010` | The unreadable seed was moved to `#7c7c7c`, not shipped verbatim |
| `POST /admin/site/state` with `text_color=` | The theme's own `#e83868` was restored |
| `POST /admin/site/state` with `theme=` | The console theme was restored exactly: page `#090808`, surface `#1e090f`, text `#e83868` |

Measured over HTTP against a `local`-profile instance started from the same
rebuilt binary on `127.0.0.1:11888` with its own isolated home:

| Observation | Result |
|---|---|
| Anonymous `GET /` | 303 with `Location: /login` |
| Anonymous `GET /site`, `/site/stats`, `/site/docs`, the six topic paths, `/site/pricing`, `/site/about`, `/site/register` | 401 on all thirteen — none is mounted under a closed profile |

## 5. Invariant review

- The public site stays out of `is_unconditionally_public` and stays behind
  the operator-public profile check in `server/middleware.rs::authenticate`,
  before the access-state read: unchanged, and the existing tooling guards
  for it still pass.
- The public surface runs no script, loads no third-party asset, and makes no
  browser-side request. The public content security policy is unchanged:
  `default-src 'none'`, `style-src 'unsafe-inline'`, `img-src 'self'`.
  The live pages measured 0 script elements and no third-party subresource.
- The public palette is derived, never copied from a table, and a colour
  moves only when it would ship unreadable: unchanged, and the operator's
  stored colour enters the same path rather than a second one.
- The chart's categorical series palette stays unthemed and its axis text
  stays at or above 12 pixels: unchanged.
- The public statistics window stays fixed at 24 hours, the projection stays
  disclosure-safe, and the per-peer read budget still answers `429` at
  capacity: unchanged. The landing page reads no statistics.
- The stored page vocabulary stays exactly the eight slugs, the
  documentation vocabulary at six code-owned topics, and the public route set
  is unchanged: unchanged.
- `local` mounts no public route, reads no public site row, and answers an
  anonymous root with the sign-in handoff exactly as before: unchanged, and
  proven by the live `local` instance.
- No credential, prompt, raw body, cache key, or payment datum reached a
  row, a log, a diagnostic, or a public page: the appearance carries none of
  them.
- The nine `public_site.*` reload rows are unchanged and no configuration
  leaf was added: the appearance is not configuration.
- Migrations stay append-only: v1–v79 are untouched and v80 is additive.

## 6. Failure and recovery review

- The appearance is read per request from a bounded singleton row, so it is
  live and restart-free. It is not generation-bound, so a generation
  publication does not change it and a restart does not lose it.
- A write is one transaction that updates the row and inserts the audit row,
  exactly like every other public site content write. A concurrent write is
  serialised by the shared SQLite gate and the last writer wins.
- A malformed stored colour and an unknown stored theme are moved or
  normalised on **read** rather than failing the request, so a hand-edited
  row cannot take the public surface down. The write path refuses both.
- A failed read of the stored state falls back to the published generation
  snapshot and the console's theme, which is the existing behaviour.
- The derivation is a pure function over a small constant-size token set, so
  two instances on the same theme and the same stored appearance render the
  same page.

## 7. Migration and compatibility review

One additive migration, version 80. Nullable columns only: no rebuild, no
rewrite, no backfill. An instance upgraded from M018 renders exactly the page
it rendered before, because every new column is NULL, which means "inherit":
an absent stored theme inherits the console's `[dashboard].theme` and an
absent stored colour inherits the theme's projection. The existing
`primary_color` and `accent_color` columns keep their meaning and their
configured baseline; only the set of roles they belong to grows.

No configuration leaf was added, so the nine restart-required
`public_site.*` rows are unchanged. No public route was added, removed, or
changed, and no public HTML contract changed. The console's
`/static/theme.css` output for a given theme name does not change.

Two presentational changes are worth naming because they are visible. An
operator-public instance that stored no appearance now renders the theme's
palette with the new design system's geometry rather than the M017 flat
refresh. And a stored theme or colour is a *seed*, so an operator who sets a
colour that cannot be read sees the readable variant — the editor's
inherited-baseline hint names the value the page renders.

## 8. Security review

The public surface's gates are untouched: a profile-gated mount, the
profile-aware predicate before the access-state read, and continued exclusion
from the profile-blind unconditional-public list. The appearance adds no
route, no configuration authority, and no second store.

The stored appearance carries no credential, no prompt, no raw body, and no
payment datum. The columns are bounded in SQL and again in Rust: a colour is
either empty or a `#rrggbb` value, and a theme name is a bounded string that
must name a bundled theme. The editor write is administrator-fenced,
CSRF-checked, and audited in the same transaction as the change, exactly like
every other public site content write.

The appearance is read per request from the same bounded singleton row the
public site already reads, so it adds no query, no cache, and no unbounded
read. The derivation is a pure function over a constant-size token set.

The public content security policy is unchanged. The motion is CSS, the
sprites are server-rendered rectangles, and the design loads no font, no
script, and no third-party asset. The statistics disclosure boundary is
unchanged: the landing page reads no statistics, the window stays fixed at 24
hours, and the read budget answers `429` at capacity exactly as before.

## 9. Documentation and operations

Updated: `docs/deployment.md` (how an operator sets the public theme and the
per-role colours), `docs/api-reference.md` (the appearance's stored roles
and the editor surface), `architecture/overview.md` (the public-surface row
of the review index and the migration census at v80),
`architecture/deep-dive-dashboard.md` (the editor's appearance controls),
`CHANGELOG.md` (the milestone's user-visible surface), and `AGENTS.md` (the
public appearance's storage boundary and the design system's boundary), plus
`plans/subsystems/persistence-roadmap.md` (the census at v80).

Guards added: `tests/tooling/test_public_site_appearance.py` — eight checks
over the migration's shape, the singleton's columns and their bounds, the
theme module owning the projection, the surface resolving the appearance per
request, the editor offering the picker and the colours, the stylesheet being
a palette-driven pixel system, the motion being stepped and
reduced-motion-safe, and the landing page carrying the developer sections.

Guards revised: `tests/tooling/test_public_site_theme.py` — the M018 guard
that forbade a stored public theme is revised for ADR-0021's supersession. It
still forbids a configuration leaf, and it now forbids a second appearance
*table* rather than a stored theme outright.

Guards unchanged and still passing: the public-site surface guard, the
registration-surface guard, the front-door guard, the public-statistics
disclosure guard, the architecture census, the plan-status consistency guard,
and the dashboard-parity projection.

Operations: no new configuration, one migration to apply, no new command, and
no diagnostic. The operator observes the change by opening `/admin/site`,
choosing a theme or a colour, and opening the public site.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | A stored colour is a seed rather than a guarantee, so an operator who sets a colour that cannot be read sees the readable variant rather than the value they typed. | An operator who expects the typed hex to appear verbatim sees it adjusted. | None required. ADR-0021 decision 3 fixes this behaviour, and the editor's inherited-baseline hint names the value the page renders, so the movement is visible where the colour is configured. |
| low | The landing page carries no live traffic figures. | A visitor who wants the current numbers must follow the link to `/site/stats`. | None required. ADR-0021 decision 7 fixes this deliberately: the landing page must not widen the budgeted anonymous statistics surface. |
| low | The in-app browser cannot sign in to the console because its form post carries no provenance headers. | The console editor was exercised through a seeded session cookie rather than a browser sign-in. | None for the runtime. A browser-provider property, unchanged from M017. |
| low | The public stylesheet is now substantially larger, and its motion rules are only correct while the reduced-motion guard stays in place. | Removing the guard would run motion for a visitor who asked for none. | None required. The tooling guard over the motion guard is permanent, and it fails the ordinary tooling suite. |

No critical, high, or medium findings are open.

## 11. Roadmap disposition

Milestone closed. The next dependency may proceed: nothing in this roadmap
waits on the public appearance, and it waits on nothing beyond the closed
M005 public-site surface, the closed M017 information experience, the closed
M018 theme milestone, and the accepted ADR-0021.

The blocked-work audit promotes nothing new: public-deployment M008 keeps its
operational hardware dependency and M010 keeps its operator-billing-service
evidence dependency, and the already-ready M011 and M013 are unaffected. The
public-deployment roadmap stays `closing`.

## 12. Registry updates

- `plans/registry.md`: the public-deployment subsystem row stays `closing`
  with M019 named as closed and the ADR-0021 narrative appended, a new M019
  row is added to the milestone table, and a dated closure-audit paragraph is
  added.
- `plans/subsystems/public-deployment-roadmap.md`: Milestone 19 is added
  with its class, objective, dependencies, deliverable boundary, exit
  conditions, and identifier; the milestone status table gains a row for 19.
