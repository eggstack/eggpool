# Dashboard Milestone 016 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/dashboard/016-operator-surface-presentation-and-accessibility-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/dashboard-roadmap.md#milestone-016--operator-surface-presentation-and-accessibility-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`; Dashboard M017 closed at `905321de`)

Implementation commits or pull requests:

- `c6b9adfc` — implements the operator-console presentation and accessibility corrective: generic themed 44px buttons and focus ring, the console-only 4.5:1 text projection served at the console theme stylesheet, removal of the `body::before` scanline and `.egg-background` watermark, two-column phone cards with an odd-last span, native disclosures for `/admin/site` and `/admin/timeseries`, textual empty rows for the four `/admin/billing` tables, the four 390px overflow fixes, one-row scrollable top navigation, sticky first column, guard coverage for five omitted render modules, the 54-entry manifest hash and per-divergence reasons, narrow `dashboard_standalone_page` exposure, and shared form-field styles.
- `922c5fd6` — registers Dashboard M017 as the corrective for the one unwrapped `/admin/registration` table the extended guard found.
- `0ec511a4` — wraps the `/admin/registration` summary table in `.table-scroll` through `DASHBOARD_TABLE_OPEN`, extends the 16-source guard to raw `<table` openings, and adds the rendered registration assertion and negative regression.
- `905321de` — closes Dashboard M017 through `plans/closure/dashboard/017-status.md`.

## 1. Executive finding

Milestone 016 is closed. The operator console's presentation and accessibility
defects the browser audit found are corrected and measured: every ordinary
console button carries a themed `:where(button)` control at 44px minimum, every
console text role reaches 4.5:1 in every bundled theme through one console-only
text projection served by the console theme stylesheet, the `body::before` scanline and
`.egg-background` watermark are removed, the phone overview renders two-column
cards with an odd-last span, `/admin/site` and `/admin/timeseries` use native
`<details>` disclosures that start closed while the settings form stays visible,
all four `/admin/billing` tables render a textual empty row, the four named
routes keep zero page-level overflow at 390, the top navigation is one scrollable
row at 1280 with 44px targets, and wide tables keep their first column visible.

`theme_variables` remains the raw 52-variable seed/pill table and every bundled
theme's derivative public palette output is byte-identical; only the console
text projection changes. `dashboard_standalone_page` is exposed narrowly to
`crate::server` and the shared `.form-stack`, `.form-field`, and
`.field-help` styles are published so on-prem-user-access M025 styles the
operator `/account` page without a second console stylesheet. Dashboard M017
closed the one unwrapped `/admin/registration` table the extended 16-source
guard found. No public-surface byte, published field, stored value, schema,
migration, configuration leaf, dependency, route, or query changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every ordinary console button carries the themed control at 44px minimum; every console text role reaches 4.5:1 in every bundled theme, and the console projection guard rejects a regression | rust/assets/dashboard/static/dashboard.css:797-812, rust/src/theme.rs:668, rust/src/theme.rs:2005, rust/src/theme.rs:2017, rust/src/theme.rs:2084, rust/src/server/dashboard/assets.rs:39-41, rust/src/server/dashboard/tests.rs:1839, rust/src/server/dashboard/tests.rs:2152-2159 | pass | The console theme stylesheet serves `console_theme_variables(selected_theme(requested))`; browser measurement of 25 operator routes at 390x844 records `minButtonH=44` on every route and `under44=[]`. |
| The public palette digest and the 52-variable count are unchanged | rust/src/theme.rs:1512, rust/src/theme.rs:1524, rust/src/theme.rs:1589, rust/src/theme.rs:2115, rust/src/theme.rs:2128, rust/src/server/dashboard/tests.rs:1200 | pass | Every bundled theme's public palette digest is pinned; the raw table still has 52 variables; the pill contrast and readability tests pass. |
| No scanline overlay or watermark remains in the console shell | rust/src/server/dashboard/tests.rs:1872 | pass | Browser measurement records scanline `none`, watermark 0, and no `{}` in the overview; the guard asserts the `body::before` and `.egg-background` markup is absent. |
| The overview renders a two-column card grid on a phone with an odd last card spanning both columns | rust/assets/dashboard/static/dashboard.css:241, rust/assets/dashboard/static/dashboard.css:363, rust/assets/dashboard/static/dashboard.css:1216, rust/src/server/dashboard/tests.rs:1892 | pass | Browser measurement of `/` at 390x844 records card groups [[5],[4],[8],[3]] with rows [2,2,1], [2,2], [2,2,2,2], and [2,1], and page height 3578. |
| `/admin/site` and `/admin/timeseries` use native disclosures that start closed and keep the settings form visible | rust/src/server/dashboard/render/site.rs:207, rust/src/server/dashboard/render/site.rs:394, rust/src/server/dashboard/tests.rs:1968, rust/src/server/dashboard/tests.rs:2033 | pass | Browser measurement records `/admin/site` 8 details with 0 open and the settings form before the editors, and `/timeseries` 1 detail with 0 open and 2 tables after opening. |
| All four `/admin/billing` tables render a textual empty row when the store holds no row | rust/src/server/dashboard/render/billing.rs:22, rust/src/server/dashboard/render/billing.rs:100, rust/src/server/dashboard/render/billing.rs:125, rust/src/server/dashboard/render/billing.rs:143, rust/src/server/dashboard/render/billing.rs:188, rust/src/server/dashboard/tests.rs:2065 | pass | Browser measurement records four wrapped tables: balances, top-ups, and settlements each show one empty-message row and the tariff table shows four rows. |
| The four named routes `/routing/policy`, `/admin/plans`, `/admin/invitations`, and `/admin/site` keep zero page-level overflow at 390 without hiding a field, removing a column, or changing a field name or form action | rust/src/server/dashboard/render/routing_policy.rs:158, rust/src/server/dashboard/tests.rs:1786, rust/src/server/dashboard/tests.rs:1825 | pass | Browser measurement of 25 operator routes at 390x844 records `overflowPx=0` on every route; `/admin/site` measures scroll height 3385; the routing-policy label and select now sit in a form field. |
| The top navigation is one scrollable row at 1280 with 44px targets, hidden behind the 44px burger below 761, and loses no destination | rust/assets/dashboard/static/dashboard.css:1074, rust/assets/dashboard/static/dashboard.css:1139, rust/assets/dashboard/static/dashboard.css:1481, rust/assets/dashboard/static/dashboard.css:1542, rust/assets/dashboard/static/dashboard.css:1632, rust/src/server/dashboard/tests.rs:1905 | pass | Browser measurement at 1280x800 records 24 navigation links at 44px, one link row, the burger `display: none`, links client width 1006, scroll width 2076, `overflow-x: auto`, and a sticky continuation cue at 23.99px. |
| Wide console tables keep their first column visible while the wrapper scrolls | rust/assets/dashboard/static/dashboard.css:397-410, rust/src/server/dashboard/tests.rs:1955 | pass | Browser measurement records sticky first cells on 4 overview tables and 2 timeseries tables; the existing width floors and horizontal scroll remain. |
| Every emitted console table uses the shared opening constant and `.table-scroll` wrapper; the guard covers all 16 render modules, and a deliberate raw table fails | rust/src/server/dashboard/tests.rs:927-931, rust/src/server/dashboard/tests.rs:954, rust/src/server/dashboard/tests.rs:1728, rust/src/server/dashboard/tests.rs:1786, rust/src/server/dashboard/tests.rs:1825, rust/src/server/dashboard/admin.rs:2187, rust/tests/public_registration.rs:1070-1075 | pass | The guard scans all 16 `DASHBOARD_MARKUP_SOURCES` and rejects a bare raw table while accepting a wrapped one; the rendered registration assertion pins the wrapper, four rows, action, CSRF field, and Save button. |
| The 54-entry asset manifest matches the working-tree CSS bytes, and every new oracle divergence carries its recorded reason | rust/assets/dashboard/manifest.json:1, rust/assets/dashboard/manifest.json:3, rust/src/server/dashboard/tests.rs:927, rust/src/server/dashboard/tests.rs:931, scripts/dashboard_parity/browser.py:7-13, scripts/dashboard_parity/browser.py:81-105 | pass | The manifest test asserts 54 entries and the working-tree CSS hash; the parity check fails on a divergence with no recorded reason or a duplicated reason; the dashboard parity tooling group passed 45 tests. |
| `dashboard_standalone_page` is exposed narrowly to `crate::server`, the shared form-field styles are published, and on-prem-user-access M025 can consume them | rust/src/server/dashboard/render/layout.rs:146, rust/src/server/dashboard/render/mod.rs:24, rust/src/server/dashboard/mod.rs:140, rust/src/server/dashboard/tests.rs:1214, rust/src/server/dashboard/tests.rs:1232, rust/src/server/dashboard/tests.rs:1861, rust/src/server/dashboard/tests.rs:2176 | pass | The standalone shells resolve the theme and keep the navigation chrome; the button and form-field guards pass; the narrow re-export is the only exposure outside the dashboard module. |
| The focused dashboard and parity targets, the full tooling suite, the full serial workspace suite, and the release-document validation pass | rust/src/server/dashboard/tests.rs:1786, rust/tests/build_manifest.rs:1, tests/tooling/test_dashboard_parity_modules.py:1 | pass | `--lib dashboard` 79 passed (591 filtered); `dashboard_filters` 6; `dashboard_public_model_page` 2; `build_manifest` 4; `public_registration` 17; the parity tooling group 45 passed; the full tooling suite 626 passed with 1 skipped; `validate_release_docs.py` passed over 7 documents. |

## 3. Production implementation evidence

- `rust/assets/dashboard/static/dashboard.css:797-812` gives every `button`
  the generic themed control through `:where(button)` and
  `:where(button):hover` / `:focus-visible`; `:826-856` adds the shared
  `.form-stack`, `.form-field`, and `.field-help` rules; `:969` adds
  `.empty-row`; `:1074` styles the 44px burger; `:1139`, `:1178`,
  `:1451`, and `:1567` make the top navigation one scrolling row with
  `:1481` and `:1632` `overflow-x: auto`; `:1216` spans an odd last
  card; `:241` and `:363` define the card grids; `:397-410` make the first
  cell of a wide table sticky; and `:1866` keeps the reduced-motion guard.
- `rust/src/theme.rs:668` owns `console_theme_variables`; the public
  palette continues to read `theme_variables`, so the raw 52-variable table
  and every bundled theme's public palette digest are unchanged
  (`rust/src/theme.rs:1512`, `:1524`, `:1589`, `:2115`, `:2128`).
  `rust/src/server/dashboard/assets.rs:39-41` serves
  `console_theme_variables(selected_theme(requested))` from
  the console theme stylesheet; `the_console_theme_endpoint_serves_the_text_projection`
  at `rust/src/server/dashboard/tests.rs:2152-2159` pins the endpoint and
  the `console_theme_variables` call. The projection tests
  `every_bundled_theme_serves_a_readable_console_projection` at
  `rust/src/theme.rs:2005`, `the_console_projection_moves_only_text_roles_and_one_unsafe_hover_surface`
  at `:2017`, and `the_console_projection_guard_rejects_a_regression` at
  `:2084` guard it.
- `dashboard_standalone_page` at
  `rust/src/server/dashboard/render/layout.rs:146` is re-exported narrowly at
  `rust/src/server/dashboard/render/mod.rs:24` and
  `rust/src/server/dashboard/mod.rs:140`; the standalone shell tests at
  `rust/src/server/dashboard/tests.rs:1214` and `:1232` and the narrow
  exposure test at `:2176` pin it.
- `render_site_admin` at `rust/src/server/dashboard/render/site.rs:207`
  emits the eight page editors as `<details class="advanced-details">` at
  `:394`; the tests at `rust/src/server/dashboard/tests.rs:1968` and
  `:2033` pin the native disclosures and the visible settings form.
  `rust/src/server/dashboard/render/billing.rs:22` owns `empty_row`, with the
  four messages at `:100`, `:125`, `:143`, and `:188`; the billing test at
  `rust/src/server/dashboard/tests.rs:2065` pins the empty and populated
  bodies. The card-span, navigation, and sticky-column guards live at
  `rust/src/server/dashboard/tests.rs:1892`, `:1905`, and `:1955`.
- `DASHBOARD_MARKUP_SOURCES` at `rust/src/server/dashboard/tests.rs:954`
  holds all 16 render sources; `table_scroll_violation` at `:1728` checks
  every raw `<table` opening; `every_emitted_table_sits_in_a_scroll_region`
  at `:1786` runs it; `the_scroll_region_guard_rejects_a_bare_raw_table` at
  `:1825` proves both directions. Dashboard M017's
  `0ec511a4` wrapped `/admin/registration` at
  `rust/src/server/dashboard/admin.rs:2187` through `DASHBOARD_TABLE_OPEN`
  inside `.table-scroll`, and `rust/tests/public_registration.rs:1070-1075`
  pins the rendered body.
- `rust/assets/dashboard/manifest.json:1` holds 54 entries, with
  `static/dashboard.css` at `:3`; the manifest test
  `dashboard_asset_manifest_is_complete_and_stable` at
  `rust/src/server/dashboard/tests.rs:927-931` passes over the working-tree
  bytes. `scripts/dashboard_parity/browser.py:7-13` records one reason per
  divergence and `:81-105` fails closed on an unrecorded, duplicated, or stale
  reason.
- No public stylesheet byte, published field name or shape, database
  schema, stored value, migration, configuration leaf, route, query parameter,
  dependency, script, font, or third-party asset changed. The one public
  surface remains byte-identical, and the dashboard shell, skip link, focus
  indicators, chart names, and print styles from Dashboard M014 stay intact.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX) && XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test dashboard_public_model_page -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::dashboard::tests::every_emitted_table_sits_in_a_scroll_region -- --test-threads=1
uv run pytest tests/tooling/test_dashboard_parity_modules.py tests/tooling/test_dashboard_parity_projection.py tests/tooling/test_dashboard_parity_defaults.py tests/tooling/test_dashboard_parity_on_prem.py -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check: exit 0.
- Full isolated serial workspace suite: 137 test binaries reported `test result: ok`; 2,199 passed, 0 failed.
- `--lib dashboard`: 79 passed (591 filtered); `dashboard_filters`: 6; `dashboard_public_model_page`: 2; `build_manifest`: 4; `public_registration`: 17; `on_prem_admin_ui`: 25 passed in an isolated run after a non-isolated run reported 24 passed with 1 shared-fixture failure — all with 0 failed in the isolated runs.
- Deliberate-revert demonstration: reverting the handler at `rust/src/server/dashboard/admin.rs:2187` to the raw table made `every_emitted_table_sits_in_a_scroll_region` fail at `rust/src/server/dashboard/tests.rs:1794` with `a table is opened outside a .table-scroll wrapper`; the file was restored from `git checkout -- rust/src/server/dashboard/admin.rs` and the tree was clean.
- Dashboard parity tooling group (4 files): 45 passed, 0 failed.
- `ruff format --check` reported 123 files formatted; `ruff check` reported all checks passed; `pyright scripts/` reported 0 errors; the full tooling suite passed 626 tests with 1 skipped in 134.24s; `validate_release_docs.py` status pass over 7 documents; `git diff --check` exit 0.
- Browser measurement at 390x844 across 25 operator routes: every route records `overflowPx=0`, `minButtonH=44`, and `under44=[]`. On `/`, scroll height is 3578, card groups are [[5],[4],[8],[3]] with rows [2,2,1]/[2,2]/[2,2,2,2]/[2,1], 4 tables are wrapped, 4 sticky cells are present, the minimum button is 44, the burger is 44, scanline is `none`, watermark count is 0, and no `{}` appears. `/admin/billing` renders 4 wrapped tables (balances, top-ups, and settlements each with one empty-message row; tariff with 4 rows), sticky cells, and scroll height 2672. `/admin/registration` renders 1 wrapped table with 4 rows and wrapper client/scroll widths 348/348 at scroll height 986. `/admin/site` renders 8 details with 0 open, 0 tables, and scroll height 3385. `/timeseries` renders 1 detail with 0 open, 2 wrapped tables, 2 sticky cells, and scroll height 1296.
- Browser measurement at 1280x800: the overview renders 24 navigation links at 44px in one row, a sticky continuation cue at 23.99px, the burger hidden with `display: none`, links client width 1006 and scroll width 2076 with `overflow-x: auto`, topbar height 118.11, and scroll height 2602. `/admin/registration` renders the form with action `/admin/registration`, method `post`, the CSRF field present, a 44px Save button, the `table-scroll` wrapper with `tabindex="0"`, the `region` role and `Self-service registration` label, 1 table, 0 unwrapped tables, and zero overflow. `/admin/site` toggles 8 closed details to 1 open while its settings form stays visible and renders 0 tables; `/timeseries` toggles 0 to 1 open with 2 tables visible; `/admin/billing` scroll height is 2068.
- Measurement limits: the browser pass covers 390x844 and 1280x800 on the local fixture with the default console theme only; non-default theme contrast is asserted by the unit projection tests rather than browser sampling, and no 768/1024, real-device, or performance claim is made.

## 5. Invariant review

- `theme_variables` remains the raw 52-variable seed/pill table, the public
  palette derivation and output stay byte-identical, and the pill contrast tests
  and every bundled theme's public palette digest stay green
  (`rust/src/theme.rs:1512`, `:1524`, `:1589`, `:2128`;
  `rust/src/server/dashboard/tests.rs:1200`).
- No new palette colour, third-party asset, web font, frontend dependency, or
  script was added; `dashboard.js` and the 54-entry asset set stay as they
  were, with only the CSS bytes and its manifest hash changed
  (`rust/assets/dashboard/manifest.json:1`,
  `rust/src/server/dashboard/tests.rs:927-931`).
- No published field name or shape, response body data, database schema, stored
  value, migration, configuration leaf, route, query parameter, dependency, or
  auth/CSRF/session/authorization behavior changed.
- Every console page remains server-rendered through its existing shell; the
  page-level template, skip link, focus indicators, chart names, live regions,
  refresh indicator, and print styles from Dashboard M014 stay intact.
- Every emitted table carries `table.data` through the shared opening constant
  and sits in a `.table-scroll` wrapper; the 16-source guard and its negative
  regression keep both directions true (`rust/src/server/dashboard/tests.rs:954`,
  `:1786`, `:1825`).
- No page-level horizontal overflow exists at 390 on any operator route; the
  top navigation stays a single row from 761px up, scrollable when it
  overflows, with 44px targets; the burger reveals it below 761px and no
  destination was removed; wide tables keep their width floors and horizontal
  scroll and expose a sticky first cell.
- The console projection guard passes every bundled theme and rejects a
  regression; the public palette output remains unchanged and the public
  surface carries no console stylesheet.

## 6. Failure and recovery review

- The console renderers stay static server-rendered strings; rendering adds no
  request state, cache, migration, or persistence, so restart loses nothing and
  cancellation drops the rendered string with no cleanup.
- The disclosure behavior is a native `<details>` element; a failed script or
  missing client asset cannot block it, and toggling needs no network request.
- Theme CSS falls back to the selected default theme through the existing
  `selected_theme` path when the query value is absent or unknown
  (`rust/src/server/dashboard/assets.rs:39-41`); no stored state is added.
- No lock is held across rendering; the theme projection is a pure function, and
  each console page keeps its existing single SQLite acquisitions.
- The table wrapper and guard are compile-time source checks; the registration
  wrapper is a constant string and never drops a row or value. Malformed or
  unauthorized input still follows the existing route's CSRF, session, and
  status-code behavior (unchanged).

## 7. Migration and compatibility review

No database migration, schema change, configuration leaf, route change, query
change, dependency change, or published field change. `theme_variables`
keeps its 52 variables and the public palette continues to read the raw table,
while the console theme stylesheet serves the console text projection and keeps its
`theme` query parameter and fallback. The 54-entry manifest keeps its asset
set, with only the `static/dashboard.css` hash updated for the changed CSS
bytes; each new oracle divergence carries its recorded reason. Rollback is a
code revert of the console stylesheet, projection, and renderers only; no stored
state, migration, or operator action is required.

## 8. Security review

- No new endpoint, authority, credential path, or caller-controlled input was
  introduced; the console remains server-rendered and operator-only, and every
  console page keeps its existing authentication and CSRF behavior.
- `dashboard_standalone_page` is exposed narrowly to `crate::server`
  (`rust/src/server/dashboard/render/mod.rs:24`,
  `rust/src/server/dashboard/mod.rs:140`); no public route or console
  authorization path changes.
- The console projection is derived from the bundled theme tables only and
  carries no secret, credential, member data, prompt, or raw body; the theme
  endpoint carries no secret and keeps no user-specific state.
- No new script, font, third-party asset, or dependency was added; the existing
  `dashboard.js` asset set is unchanged, and no public content security policy
  or public surface byte changed.
- No secret or fixture passphrase appears in the tests, the evidence, or this
  record.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:285-340` states the console theme
  delivery, the console-only text projection, the themed button and form-field
  rules, the card grid and disclosures, the textual empty states, the one-row
  navigation, the sticky first column, the quiet surface, and the table chrome.
- The source implementation plan, the dashboard roadmap section 12 row, and
  `plans/registry.md` are updated in the same commit as this record.
- No operator command, configuration leaf, or runbook changed; the visible
  effect is that an operator reads every console page in any bundled theme, sees
  themed controls at the touch floor, reaches content without scrolling past
  open editors, sees a stated empty table, and keeps row context in a wide
  table, with zero page-level overflow at 390.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Browser geometry was measured only at 390x844 and 1280x800 on the local fixture with the default console theme; non-default theme contrast is asserted by the unit projection tests rather than browser sampling. | No claim is made for 768/1024, real devices, non-default-theme browser geometry, or performance. | None for this milestone; the measurement set and the projection tests are the ones recorded in section 4. |
| low | The 16-source table guard is a source-string scan and exempts only the shared opening constant declarations; it would not see a table assembled dynamically at runtime. | Every console renderer is a static server-rendered string, and the class guard covers the shared opening constants. | None for this milestone; the guard and its negative regression cover every emitted renderer. |
| low | The browser pass records 25 operator routes at 390x844 and selected operator routes at 1280x800, not every route at every breakpoint. | No claim is made for route geometry outside that measurement set. | None for this milestone; the measured set is recorded in section 4. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 016 is closed. The themed buttons, the console-only 4.5:1 text
projection, the scanline and watermark removal, the phone card grid, the native
disclosures, the four billing empty rows, the 390px overflow fixes, the
one-row scrollable top navigation, the sticky first column, and the 16-source
table guard are verified. Dashboard M017, which closed the one unwrapped
`/admin/registration` table, is closed at `905321de`. The dashboard roadmap
closes with this milestone; on-prem-user-access M025's hard dependency is
satisfied and its closure record follows and names this milestone's closure
baseline.

## 12. Registry updates

`plans/registry.md`, the dashboard roadmap, this record, and the
implementation plan are updated in the same commit: the dashboard roadmap header
reads `closed`; the roadmap section 12 row reads `closed` with this record and
a dash blocker; the roadmap body states the closure; the dependency-ready
Dashboard M016 row stays `implemented` with a closed-through note; the
registry's active dashboard roadmap row reads `closed` with the M016 closure
and its closed milestone range; the recently-closed table gains the Dashboard
M016 row. No historical closure record is rewritten.
