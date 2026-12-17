# Dashboard Milestone 16 — Operator surface presentation and accessibility corrective

Status: implemented

Repository baseline: `595db2e4` (branch `feat/routing-exposure-provider-family-correction`), schema head v87. The working tree already carries the closed public-deployment M060 plan and its registration; this plan neither reverts nor stages them. The dirty submodule `artifacts/eggpool-eggfetch-030` is untouched.

Source roadmap:

- `plans/subsystems/dashboard-roadmap.md#milestone-016--operator-surface-presentation-and-accessibility-corrective`
- `plans/subsystems/dashboard-roadmap.md#4-current-state`

Corrective authority:

- Corrective over Dashboard M014 (`plans/implementation/dashboard/014-operator-surface-presentation-and-accessibility-corrective.md`, closure `plans/closure/dashboard/014-status.md`). M014's accepted scope, closure, and intentional frontend asset-stability rule remain closed and unedited; this milestone repairs presentation and accessibility defects in that surface that M014 did not measure or guard.
- It leaves Dashboard M015 (`plans/implementation/dashboard/015-console-cache-read-share-unification.md`) and its published share untouched.
- The source browser audit is `/tmp/eggpool-visual-audit/REPORT.md`, with screenshots under `/tmp/eggpool-visual-audit/`. These are external audit artefacts, not committed files; this plan cites the report and the repository code the report names.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — response truthfulness and operator/tenant boundaries (the console shows no member data to another member).
- `plans/000-long-term-specification.md#5-performance-posture` — no unmeasured performance, capacity, or throughput claim.
- `plans/000-long-term-specification.md#6-non-goals` — no new frontend framework, script program, or replacement storage architecture.

Applicable ADRs:

- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md` — the console theme system is shared with the public surface; the console projection must not change the public palette output.
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — the public palette and type system stay unchanged; this milestone moves only the console's text projection.
- `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` — the console's cache-read share and labels are untouched.
- The repository rules in `AGENTS.md` for the console asset manifest, the oracle divergence record, and the dashboard parity guards remain binding. This milestone is the intentional, separately reviewed frontend change that the asset-stability invariant requires.

Primary class: polish

## 1. Objective

Correct the operator console's presentation and accessibility defects — every ordinary console button rendering as a native 21px control, the default Cyber Red theme failing text contrast on several console roles, the scanline overlay and watermark adding noise, the overview's twenty tiles collapsing to one column on a phone, `/admin/site` rendering eight page editors open, `/admin/timeseries` running to 5,483px on a phone, `/admin/billing` rendering headers-only empty tables, four routes overflowing at 390px, the twenty-four-item top navigation wrapping to two rows at 1280px, and wide tables losing row context — without changing any published field, stored value, schema, configuration leaf, dependency, route, query, or a public surface byte.

The milestone keeps `theme_variables` as the raw seed/pill table and adds one console-only text projection served by `/static/theme.css` so all console text roles reach 4.5:1 in every bundled theme while every bundled theme's public palette output remains byte-identical. It exposes `dashboard_standalone_page` narrowly to `crate::server` and publishes the shared console form-field styles so on-prem-user-access M025 can style the operator `/account` page without a second console stylesheet.

## 2. Why this milestone is ready

No hard dependency. Dashboard M001–M015 are closed, the console theme system, standalone page builders, table constants, asset manifest, parity oracle corrections, and markup guards all exist, and the audit at `/tmp/eggpool-visual-audit/REPORT.md` supplies the evidence and the affected routes. No new decision record is required: the changes are presentation and accessibility inside accepted console decisions, and the asset manifest and oracle divergence reasons are the existing bookkeeping for an intentional frontend change.

The audit limitations are part of the baseline: it used in-app Chrome 1200x683 and Chrome 1280x800 and Playwright Chrome 390x844, with no 768/1024 and no real devices; it made no performance claim; it computed contrast only for the default console theme; and tall screenshots invert in preview, so colour claims use computed styles and pixel sampling. This plan requires computed styles, browser geometry, and rendered assertions for every acceptance claim rather than source presence alone.

## 3. Current implementation evidence

- `rust/assets/dashboard/static/dashboard.css:793-802` gives generic controls to `input`, `textarea`, and `select` with a zero-specificity rule but declares no generic `button` rule; the only button treatment is `.filter-form button` at `:747` and `:764-767`. The audit counted every console button except the topbar refresh as native ({BT}rgb(239,239,239){BT}, 21px high, 13.33px font) on all listed operator routes (`REPORT.md:36-42`).
- Console CSS is served by `rust/src/server/dashboard/assets.rs:39`, which calls `theme_variables(selected_theme(...))`; `rust/src/theme.rs:401` emits the raw text roles and derived pills, and `theme.rs:1065` derives the public palette from the same raw output. The default Cyber Red theme fails 4.5:1 for primary (4.34), muted (2.19), table header (2.13), nav (2.27), active nav (4.22), and success (3.79) (`REPORT.md:69-78`). Existing pill contrast tests are `theme.rs:1362`, and `rust/src/server/dashboard/tests.rs:1241-1260` pins 52 variables.
- The scanline overlay is `body::before` at `dashboard.css:72-87` and the watermark is `.egg-background` at `:89-97`; the watermark SVG is emitted by `render_dashboard_layout` at `rust/src/server/dashboard/render/layout.rs:325`. The audit records them adding noise behind panels (`REPORT.md:77-78`).
- `.cards` at `dashboard.css:281-286` is `repeat(auto-fit, minmax(190px, 1fr))`; at 390px the overview's twenty tiles in sections of 5 / 4 / 8 / 3 collapse to one 366px column, page height 4,337px, with five metrics in the first 844px (`REPORT.md:80-83`).
- `/admin/site` renders through `render_site_admin` at `rust/src/server/dashboard/render/site.rs:207`; `text_input` at `:11`, `text_area` at `:32`, and `theme_select` at `:50` place the label and control inline, and eight page editors render open. The audit measured 5,700px desktop, 8,735px mobile, 225px inputs, and 2,000-character help baseline; `/admin/site` overflows at 390px because the theme label and select are 378px (`REPORT.md:53, 87-90, 119-121`).
- `/admin/timeseries` renders through `render_timeseries_page` at `rust/src/server/dashboard/render/telemetry.rs:155` and reaches 5,483px on a phone with its grouped detail and aggregate tables open (`REPORT.md:90`).
- `/admin/billing` renders four tables in `rust/src/server/dashboard/render/billing.rs:195-205`: Balances, top-ups, tariff, and settlements. Each emits a table body variable that is empty when the store holds no row, and the audit found headers and zero rows with no message (`REPORT.md:63-67`).
- Four operator routes overflow at 390px: `/routing/policy` because the Exposure mode label and select at `render/routing_policy.rs:158` are 435px; `/admin/plans` because the assignments table at `render/admin.rs:587` uses `DASHBOARD_TABLE_OPEN` without a `.table-scroll` wrapper; `/admin/invitations` because the raw `<table class="data">` at `render/invitations.rs:47` has no wrapper; and `/admin/site` because of the theme select (`REPORT.md:49-55`).
- `.topnav-menu` at `dashboard.css:1073-1080` has `flex-wrap: wrap` above the mobile breakpoint; the shared navigation has 24 entries at `render/layout.rs:14-39` and wraps to two rows at 1280px, while the burger hides it below 761px (`REPORT.md:84-86, 121`).
- `.table-scroll` at `dashboard.css:421-429` scrolls horizontally but has no sticky first cell; the audit measured wide console tables (overview account breakdown 3,293px, users 2,922px, accounts 3,382px, models 2,338px, timeseries 2,069px, traces 1,479px) that lose row context (`REPORT.md:122-124`).
- The dashboard markup guard's source list at `rust/src/server/dashboard/tests.rs:1007-1019` has 11 entries and omits `render/site.rs`, `render/billing.rs`, `render/invitations.rs`, `render/offering.rs`, and `render/routing_policy.rs`. The table guard `every_emitted_table_carries_the_table_class` at `:1214-1238` only checks the listed sources, and `billing.rs` and `invitations.rs` emit literal tables the guard never sees. The manifest guard `dashboard_asset_manifest_is_complete_and_stable` at `:980-996` expects 54 assets; `rust/assets/dashboard/manifest.json:3` pins `static/dashboard.css`; `scripts/dashboard_parity/browser.py:16-41` records one reason per oracle divergence; and `RETIRED_CSS_SELECTORS` at `tests.rs:1028` pins removed selectors.
- `dashboard_standalone_page` is `pub(in crate::server::dashboard)` at `rust/src/server/dashboard/render/layout.rs:146` and re-exported inside the dashboard only at `render/mod.rs:24` and `dashboard/mod.rs:142`. On-prem-user-access M025 needs the console shell for the operator `/account` page and is blocked on this milestone's shared form styles and narrow exposure.
- The console brand `EggPool` beside the public brand `Northstar Relay` is the fixture configuration's public brand only; the audit records it as an observation (`REPORT.md:125-126`). It is not a defect in this milestone.
- Corrected audit counts: `/admin/billing` has four tables (Balances, top-ups, tariff, settlements); the audit calls three empty at the captured state, but every one of the four receives an empty state so a future empty table cannot regress. The audit measured `/admin/site` with eight page editors plus the settings form, and the settings form stays visible while the editors are disclosed.

## 4. Invariants that must not regress

- The public palette derivation and output are unchanged: `theme_variables` retains its 52 variables, `public_palette` keeps reading the raw table, the pill contrast tests stay green, and every bundled theme's public palette digest is unchanged.
- No new palette colour, no third-party asset, no web font, no new frontend dependency, and no new script; `dashboard.js` and the 54-entry asset manifest keep their asset set (only the CSS bytes and its manifest hash change).
- No published field name or shape, response body data, database schema, stored value, migration, configuration leaf, route, query parameter, or dependency changes; no auth, CSRF, session, or authorization behaviour changes.
- Every console page remains server-rendered through its existing shell; the page-level template, skip link, focus indicators, chart names, live regions, refresh indicator, and print styles from M014 stay intact.
- Every emitted table carries `table.data` through the shared opening constant and sits in a `.table-scroll` wrapper; no table's rows, captions, headers, or actions are removed.
- No page-level horizontal overflow at 390px on any operator route; the four named routes are fixed without hiding a field, removing a column, or changing a form's field names or actions.
- The top navigation remains a single horizontal row from 761px up, scrollable when it overflows, with 44px targets; below 761px the burger reveals the navigation. No destination is removed.
- Wide tables keep their existing width floors and horizontal scroll; a sticky first cell uses existing surface/table-header tokens, never a new colour, and does not cover focus or tooltip content.
- Empty states are textual, never a zero, a fake row, or a silent header; the underlying count remains absent or zero as the store reports it.
- The single SQLite gate, `current_thread` runtime, streaming bridge, and routing selection lock are unchanged; no new process-local cache or static is introduced.

## 5. Scope

### In scope

- A generic themed button control and focus ring at 44px, a console-only text projection that reaches 4.5:1 on every console text role in every bundled theme, removal of the `body::before` scanline and `.egg-background` watermark, and a two-column mobile card grid whose odd last card spans both columns.
- Disclosures for the `/admin/site` settings/page editors and the `/admin/timeseries` grouped detail table; textual empty states for all four `/admin/billing` tables.
- Shared form-field and form-stack console styles, with label-above-control alignment and help text below; applied to `/admin/site` fields and the `/routing/policy` exposure control.
- Table-scroll wrappers for the plans and invitations tables and any other raw table; sticky first column for console wide tables; one-row scrollable top navigation with a continuation cue; a continuation cue for any overflow and no wrapping at 1280px.
- Guard coverage for the five omitted render modules, normalization of every emitted table to the shared opening constant and scroll wrapper, manifest hash update for the changed CSS, and per-divergence oracle reasons appended without rewriting M014's reasons.
- Narrow exposure of `dashboard_standalone_page` to `crate::server`, and documentation of the console presentation rules.

### Explicitly out of scope

- Any public-site stylesheet, renderer, palette, or member-surface change (public-deployment M061/M062 own them).
- Any operator `/account` or sign-in document change (on-prem-user-access M025 owns the account page; this milestone only supplies the shell and form CSS it consumes).
- Any new chart behaviour, JavaScript feature, copy control, or client program; `dashboard.js`'s existing refresh, theme selector, burger, stepper, and chart loading stay as M014 left them.
- Any change to stored data, query results, metric definitions, cache-read share, route set, form actions, field names, CSRF fields, status codes, or redirects.
- Any change to the database, configuration, dependencies, runtime profile, or upstream transport.
- Any performance, capacity, or contrast claim outside the measured operator routes and the default theme unless a later measurement covers it.

## 6. Required production changes

- `rust/assets/dashboard/static/dashboard.css`: add a zero-specificity generic `button` treatment (themed background, border, text, 44px minimum height, pointer cursor, focus ring); add `.form-field`, `.form-stack`, and `.field-help` layout rules; remove `body::before` and `.egg-background`; add the two-column phone `.cards` grid with odd-last spanning; make `.topnav-menu` one horizontally scrollable row above 761px with a continuation cue; make the first column of `.table-scroll` sticky using existing surface/table-header tokens; add a textual empty-row style; keep every existing selector's target and M014's accessibility rules.
- `rust/src/theme.rs`: keep `theme_variables` and `public_palette` production code unchanged; add a console-only projection function that maps the console text roles to 4.5:1 against the surfaces they sit on (using the existing readability derivation), and add tests for all bundled themes and the public palette digest.
- `rust/src/server/dashboard/assets.rs`: serve the console projection from `/static/theme.css` instead of raw `theme_variables`, keeping the theme parameter handling and fallback unchanged.
- `rust/src/server/dashboard/render/layout.rs`: stop emitting the watermark SVG in `render_dashboard_layout`; expose `dashboard_standalone_page` to `crate::server` through one named re-export from `render/mod.rs` and `dashboard/mod.rs`; add a shared empty-row helper if needed by the renderers.
- `rust/src/server/dashboard/render/site.rs`: wrap `text_input`, `text_area`, and `theme_select` in `.form-field`; mark each page editor with a native `<details>` and summary in `render_site_admin`, keeping the settings form and every field, action, name, and value.
- `rust/src/server/dashboard/render/routing_policy.rs`: wrap the Exposure mode label and select in a form field so they stack and fit 390px; change no field name, action, or query.
- `rust/src/server/dashboard/render/admin.rs`: wrap the plans assignment table in `.table-scroll`.
- `rust/src/server/dashboard/render/invitations.rs`: open the invitations table through the shared table constant and wrap it in `.table-scroll`.
- `rust/src/server/dashboard/render/billing.rs`: open every table through the shared table constant and render a textual empty row when the row set is empty; keep the four headings and the table columns.
- `rust/src/server/dashboard/render/telemetry.rs`: put the grouped detail table in a native `<details>` with a summary that states the context; keep the aggregate table and controls visible.
- `rust/src/server/dashboard/render/offering.rs`: normalize any raw table to the shared table constant and wrap it in `.table-scroll`.
- `rust/src/server/dashboard/tests.rs`: extend `DASHBOARD_MARKUP_SOURCES` from 11 to 16 entries; extend the table guard's wrapper/empty-state checks; add tests for the button rule, contrast projection across themes, one-row navigation, sticky column, disclosure markup, empty states, and the public palette digest; keep the 54-asset manifest guard passing with the updated hash.
- `rust/assets/dashboard/manifest.json`: update only the `static/dashboard.css` SHA-256 to the working-tree bytes.
- `scripts/dashboard_parity/browser.py`: append one distinct reason for each new oracle divergence (generic themed buttons, console contrast projection, removed scanline/watermark, two-column.odd card layout, sticky column, one-row navigation) to the `static/dashboard.css` tuple; do not rewrite or remove M014's four reasons.

## 7. Ordered work packages

### Work package A — Pin the public palette and add the console projection

Intent: bring every console text role to 4.5:1 without moving the public palette.

Required changes:

- Before changing production code, record a digest over every bundled theme's `public_palette_css` output and pin it in a Rust test; keep `theme_variables` and `public_palette` unchanged.
- Add a console-only projection that starts from `theme_variables` and moves the failing console text roles (primary/accent text, muted text, table header, nav, active nav, success, and every other text role the contrast test finds) against the surface each sits on until each reaches 4.5:1; use the existing readability derivation rather than a new colour table. Do not touch background, border, pill, or fill roles that are already safe and do not alter a public palette input.
- Serve the projection from `/static/theme.css`; keep the theme query handling, unknown-theme fallback, and header semantics unchanged.
- Add a test that parses the projected CSS for all bundled themes and checks each text role against its actual surface; keep the existing pill contrast and 52-variable tests.

Acceptance evidence: the public palette digest is identical before and after; all bundled themes pass the console text-role contrast test; the pill test and 52-variable test pass; the served `/static/theme.css?theme=default` contains the projected values and an unknown name falls back to the default as before.

### Work package B — Theme every button, align every form field, and remove the noise

Intent: stop native controls and restore a quiet console surface.

Required changes:

- Add the zero-specificity generic button rule and focus ring at 44px; keep component-specific button rules overriding it where they already exist, and keep the topbar refresh treatment.
- Wrap the `/admin/site` fields and the `/routing/policy` exposure select in `.form-field` so labels sit above controls and long values fit; add `.form-stack` spacing for grouped forms.
- Remove `body::before` and `.egg-background` from the stylesheet and remove the watermark SVG from `render_dashboard_layout`; leave every other M014 accessibility element and every page background colour in place.
- Do not change any form field name, action, default, maxlength, autocomplete, CSRF input, or status code.

Acceptance evidence: the audit's button count shows every ordinary console button styled and at least 44px high on the checked routes; browser measurement of `/admin/site` and `/routing/policy` shows aligned labels and no 390px overflow; rendered CSS/DOM contains no scanline pseudo-element rule and no watermark SVG; no form field name or action changed.

### Work package C — Two-column cards, one-row navigation, overflow, and sticky tables

Intent: keep phones compact and wide tables readable without hiding content.

Required changes:

- Change the phone `.cards` grid to two columns; give an odd last card `grid-column: 1 / -1`. Keep the card padding and metric font rules; no tile is removed.
- Make `.topnav-menu` one horizontally scrollable row from 761px up with a continuation cue (for example a sticky edge fade using the existing surface tokens); keep the burger below 761px, all 24 destinations, and 44px targets. Keep the ≥1560px behavior no worse than one row.
- Wrap the `/admin/plans` assignments table and the `/admin/invitations` table in `.table-scroll`; keep both tables' columns and actions.
- Make the first column of `.table-scroll` sticky with existing surface/table-header tokens and hover treatment; keep every table's width floor and horizontal scroll and avoid covering focus outlines or tooltips.

Acceptance evidence: browser measurement at 390 shows the overview's twenty cards in two columns with an odd last card spanning both, no single-card row, and fewer than 4,337px page height; browser measurement at 1280 shows the navigation in one row with scrollable overflow and a cue, the burger hidden, and all four named routes at zero document overflow; browser scrolling of a wide table shows the first column stays visible and legible.

### Work package D — Disclosures for site editors and timeseries, and billing empty states

Intent: shorten two long operator pages without removing a control, and make an empty table say so.

Required changes:

- In `render_site_admin`, keep the settings form visible and wrap each of the eight page editors in a closed native `<details>` with a summary naming the page title/slug and state; keep every editor field, action, name, value, and preview control inside the disclosure.
- In `render_timeseries_page`, wrap the grouped detail table in a native `<details>` with a summary stating the grouping/period; keep the controls, chart, and aggregate table visible.
- In `render_billing_admin`, render a textual empty row (or a stated empty message in place of the body rows) for each of the four tables when its row set is empty; keep the columns and headings, and never emit a header-only body with no message.

Acceptance evidence: rendered HTML has eight page-editor details and one timeseries detail, with all fields and actions present; browser toggles one details open and the controls remain usable; browser measurement shows page heights materially lower at 390 and 1280; the billing render tests cover empty and populated rows for all four tables and assert the empty message is present and no header-only empty body is emitted.

### Work package E — Guards, manifest, oracle reasons, and narrow exposure

Intent: make the fixes durable and let on-prem-user-access M025 consume the shell.

Required changes:

- Add the five omitted render modules to `DASHBOARD_MARKUP_SOURCES` (11 → 16); normalize `site.rs`, `billing.rs`, and `invitations.rs` raw tables to the shared table constant; ensure every table in those modules has a `.table-scroll` wrapper; keep the table guard requiring the shared class and add the wrapper/empty-state assertions.
- Update `rust/assets/dashboard/manifest.json` for the changed `static/dashboard.css` bytes; assert the manifest guard still expects 54 assets.
- Append one distinct reason per new oracle divergence to `scripts/dashboard_parity/browser.py`'s `static/dashboard.css` tuple; do not rewrite M014's reasons or remove an existing reason.
- Expose `dashboard_standalone_page` to `crate::server` via one named re-export from `render/mod.rs` and `dashboard/mod.rs`; keep `member_standalone_page` internal and keep the function's markup unchanged.
- Keep `RETIRED_CSS_SELECTORS` accurate; add the removed scanline/watermark selectors to the guard if the guard's contract covers removed selectors, and add a guard against their reintroduction.

Acceptance evidence: the extended markup guard scans all 16 sources and passes on the implementation, failing on a deliberate raw table or missing wrapper; the asset manifest guard passes with the updated hash and still expects 54 entries; the parity guard accepts the distinct reasons and fails on a missing/duplicated reason; a test or compile check demonstrates the narrow `dashboard_standalone_page` path is visible to `crate::server` and not crate-public.

### Work package F — Rendered tests, browser evidence, and documentation

Intent: verify the fixes the way an operator sees them.

Required changes:

- Add focused rendered tests for generic button styling, theme projection contrast, absent scanline/watermark, card disclosure, empty states, form fields, one-row navigation, sticky tables, and the exposed standalone page.
- Capture browser evidence at 390x844 and 1280x800 for the overview, `/admin/site`, `/admin/timeseries`, `/admin/billing`, `/routing/policy`, `/admin/plans`, `/admin/invitations`, and a wide-table route; record computed styles and geometry, not source presence.
- Update `architecture/deep-dive-dashboard.md` with the console text projection, generic button/form rules, card/nav layout, disclosures, empty-state rule, sticky-column behavior, and narrow standalone-page exposure; update the dashboard roadmap row and registry only as registration requires.

Acceptance evidence: the focused tests fail on a deliberate revert and pass; the browser evidence shows every stated measurement and zero page overflow on the checked routes; docs reviewed against the code.

## 8. Failure, cancellation, restart, contention semantics

- A failed theme projection falls back to the selected bundled theme or the default theme exactly as `/static/theme.css` does today; a malformed theme name never produces an empty stylesheet.
- Rendering failures keep each page's existing error or empty state; a failed empty-state branch never replaces a populated table.
- No request state or response cache is added; restart loses nothing because the projection is computed from the bundled theme table and the CSS/HTML bytes are static assets. No migration or new table exists.
- Contention: the stylesheet is static; no lock is held across rendering or theme projection. Renderers keep their existing single SQLite gate acquisition bounds; the disclosure and empty-state changes add no query.
- A canceled page render drops its string with no cleanup; a CSS-only or disclosure failure cannot strand a request, and the browser's native `<details>` controls hold no server state.

## 9. Compatibility and migration

No database migration, schema change, configuration leaf, route change, query change, dependency change, or response data change. The dashboard stylesheet is an embedded asset and its bytes change intentionally under the asset-stability invariant: its SHA-256 in the dashboard asset manifest is updated, the asset set remains 54, and one distinct oracle-divergence reason per new divergence records the intentional difference. The console's `/static/theme.css` changes its text-role projection while the public palette output stays identical; public pages do not consume the console projection. M014's accessibility markup, class names, skip link, live regions, and chart contract stay compatible, and no published field or API changes. On-prem-user-access M025 gains the standalone page and form-field styles it consumes; no member/public route or response changes.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test dashboard_public_model_page -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1`
- Focused Rust tests for the generic button rule, console text-role contrast across every bundled theme, public palette digest, removed scanline/watermark, two-column cards and odd-last span, disclosures, billing empty states, top navigation row, sticky table column, and the narrow standalone page.
- `uv run pytest tests/tooling/test_dashboard_parity_modules.py tests/tooling/test_dashboard_parity_projection.py tests/tooling/test_dashboard_parity_defaults.py tests/tooling/test_dashboard_parity_on_prem.py -q --tb=short --maxfail=1`
- Browser measurement (through the approved browser tool) at 390x844 and 1280x800 on the operator routes named in section 7F; compute styles and geometry, and make no 768/1024, real-device, performance, or non-default-theme claim without a new measurement.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-dashboard.md` — state the console-only text projection, unchanged public palette, generic button/form rules, phone card grid, disclosure and empty-state rules, one-row navigation, sticky column, and narrow standalone-page exposure.
- `plans/subsystems/dashboard-roadmap.md` — M016 milestone row and closure wording when the milestone closes.
- No public-site or release document changes; the public palette, page vocabulary, and public CSP stay untouched.

## 13. Acceptance criteria

- Every ordinary console button is themed and at least 44px high; every console text role reaches 4.5:1 against its surface in all bundled themes; every public palette digest and the 52-variable set are unchanged; pill contrast remains green.
- No scanline pseudo-element rule or watermark SVG remains; every M014 accessibility feature still works.
- At 390px the overview cards are two columns with an odd last card spanning both; `/admin/site` has eight closed page-editor disclosures with its settings visible; `/admin/timeseries` has its grouped detail disclosed; all four billing tables state an empty state when empty; zero operator route has page-level horizontal overflow; all four formerly overflowing routes fit.
- At 1280px the top navigation is one scrollable row with a cue; below 761px the burger works; every target remains at least 44px.
- Wide tables keep their first column visible while scrolling and every emitted table carries `table.data` inside `.table-scroll`; the extended markup guard scans all 16 sources and fails on a deliberate regression.
- The asset manifest guard passes with 54 entries and the updated CSS hash; the oracle reason map carries one distinct reason per new divergence and no existing reason is rewritten.
- `dashboard_standalone_page` is visible to `crate::server` only; `member_standalone_page` remains internal; no public surface byte changes; no image, script, palette, field, route, schema, or configuration change.
- The focused dashboard tests, the dashboard parity guards, the full serial workspace suite, strict Clippy in both profiles, the no-default check, and the tooling suite pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- a contrast fix would require changing the public palette derivation or output, a bundled theme's raw colours, or adding a palette colour;
- the console projection cannot reach 4.5:1 on a text role without changing a public palette input or a stored value;
- a change would need a new script, third-party asset, web font, new asset count, new route, or new query parameter;
- a change would alter a form field name, action, CSRF input, status code, redirect, table column, stored value, schema, configuration leaf, or dependency;
- a fix would require hiding or dropping a field/column, removing a navigation destination, or removing any M014 accessibility feature;
- the markup guard's new wrapper rule would require changing a table's data or caption;
- the browser measurement cannot be performed: do not claim geometry, target size, or contrast, and record the unverified item instead;
- the manifest or oracle-divergence bookkeeping cannot be updated without rewriting an existing M014 reason or changing an asset count.

## 15. Closure evidence required

- Browser measurements at 390x844 and 1280x800: button sizes/computed styles, contrast results per checked role, page heights for overview, `/admin/site`, `/admin/timeseries`, zero-overflow results for all 25 operator routes at 390, one-row navigation geometry at 1280, disclosure toggle behavior, empty-state text on billing, and sticky-column scroll behavior.
- Rendered markup captures for the four formerly overflowing routes and the two disclosure pages; computed-style samples for the removed scanline/watermark and the new button rule.
- Rust and tooling test results, including deliberate-revert guard demonstrations; the asset manifest result for 54 entries; the updated SHA-256; the parity reason-map result.
- The public palette digest result for every bundled theme and the 52-variable result; the M014 accessibility regression results.
- Documentation updates with references; no closure record is edited.

## 16. Handoff notes

- `rust/assets/dashboard/static/dashboard.css` owns the console layout and controls; `rust/src/theme.rs` owns the console text projection; `rust/src/public_site.rs` owns the public stylesheet and palette projection and must not be touched. Do not copy a palette into `dashboard.css`.
- Keep `theme_variables` as the seed/pill table and `public_palette` as its public reader; the public palette digest is the lock. The console projection moves only text roles; an unsafe pill role belongs to the existing pill tests, not a second palette.
- Update `rust/assets/dashboard/manifest.json` for the CSS bytes only and keep the 54-asset list; append distinct oracle reasons to `scripts/dashboard_parity/browser.py` without rewriting M014's reasons.
- Extend `DASHBOARD_MARKUP_SOURCES` to 16 only after normalizing every raw table in the five newly scanned modules; otherwise the guard will fail for a reason unrelated to the intended change. Preserve `DASHBOARD_TABLE_OPEN`/`COMPACT` as the only opening tags.
- `dashboard_standalone_page` is exposed narrowly to `crate::server` for on-prem-user-access M025; keep the rest of the dashboard module's helpers private and do not widen a glob re-export. On-prem-user-access M025 remains blocked until this milestone closes.
- Use the approved browser tool for geometry, computed styles, and contrast; source assertions are structural guards. The audit did not test 768/1024, real devices, non-default themes, or performance; do not claim them.
- Run Rust tests serially (`--test-threads=1`); keep the dirty submodule untouched; do not stage, commit, or push; do not edit any closure record.
