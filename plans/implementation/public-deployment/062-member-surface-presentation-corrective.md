# Public Deployment Milestone 62 — Member surface presentation corrective

Status: implemented

Repository baseline: `4571f26b` (branch `feat/routing-exposure-provider-family-correction`), schema head v87. The working tree already carries the closed public-deployment M060 plan and this milestone's own roadmap/registry registration; this plan neither reverts nor stages them. The dirty submodule `artifacts/eggpool-eggfetch-030` is untouched.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-62--member-surface-presentation-corrective`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state`

Corrective authority:

- Corrective over Public deployment M054 (`plans/implementation/public-deployment/054-the-member-surface-is-the-public-product.md`, closure `plans/closure/public-deployment/054-status.md`), M055 (client configuration), M057 (request log), and M058 (client configuration corrected), whose closure records remain closed and unedited.
- Hard dependency: Public deployment M061 (`plans/implementation/public-deployment/061-public-surface-presentation-corrective.md`) must close first. M061 owns the public stylesheet's metric strip, table sticky column, form-field layout, block-link targets, compact shell, and the `group_digits` helper this milestone consumes; M062 edits no stylesheet and does not duplicate the helper.
- The source browser audit is `/tmp/eggpool-visual-audit/REPORT.md`, with screenshots under `/tmp/eggpool-visual-audit/`. These are external audit artefacts, not committed files; this plan cites the report and the repository code the report names.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — the member sees only the member's own data and the public disclosure boundary (invariants 13–14).
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven member surface or replacement storage architecture.

Applicable ADRs:

- `plans/adrs/ADR-0002-on-prem-user-identity-and-policy-boundaries.md` — member identity and policy boundaries; the member surface stays member-scoped.
- `plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md` — the password form's CSRF, session, throttle, validation, field names, and redirects are unchanged.
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — the member surface is the public product; the public content security policy and script-free surface hold.
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — the projected public palette and type system; this milestone adds no palette colour.
- `plans/adrs/ADR-0026-precision-public-surface.md` — the precision public surface and reading rhythm.
- `plans/adrs/ADR-0028-interactive-public-statistics-without-script.md` — no script program on the public/member surface.
- `plans/adrs/ADR-0032-public-disclosure-boundary-for-model-facts.md` — the member request log's disclosure boundary and forbidden columns (unchanged).
- The repository rules in `AGENTS.md` for the member surface, the member request log, and the member client configuration remain binding.

Primary class: polish

## 1. Objective

Correct the member surface presentation defects the browser audit found — raw ungrouped counts, microdollar labels on USD figures, a 50-row request log whose only pager is after the table, inline password labels with no visible length rule, eleven always-open client configurations, and the public metric/table/form layout the member pages share — without changing a route, query parameter, stored value, unit, schema, configuration leaf, member feature, or the single member/public gate.

The milestone consumes Public deployment M061's shared `group_digits` helper, metric strip, sticky first column, form-field layout, block-link targets, and compact shell; it edits no public stylesheet and adds no script, asset, font, or palette colour.

## 2. Why this milestone is ready

It is not ready for handoff. Hard dependency: Public deployment M061 must close before implementation. M061 owns the public/member stylesheet, the two-column metric strip and odd-last rule, the sticky first column, the shared form-field layout, the named block-link targets, the compact header/nav spacing, and the `group_digits` exposure; M062 only changes member renderers and tests against them. Until M061 closes, no member presentation change can be verified or merged.

The member surface itself exists and is closed through Public deployment M054, M055, M057, and M058; the audit at `/tmp/eggpool-visual-audit/REPORT.md` supplies the member evidence for both `maya` and `leo`. No new decision record is required: every change is formatting, paging, disclosure, or form markup within accepted member-surface decisions. M054's gate, M055/M058's eleven client targets and credential naming, and M057's request identifier and member-scoped query stay unchanged.

The audit limitations are part of the baseline: it covered 1280 desktop and 390 mobile, no 768/1024 and no real devices; it made no performance claim; it measured the member surface in the public design language and did not numerically audit the public palette; and tall screenshots invert in preview. This plan requires rendered text, DOM, and browser geometry assertions rather than source presence alone.

## 3. Current implementation evidence

- `optional_count` at `rust/src/server/member_surface.rs:346` returns `value.to_string()` with no grouping; `optional_money` at `:351` already returns `format_microdollar_usd` but the labels around it still say microdollars. The audit measured `8000000`, `160000000`, `1234567`, `6765433`, and `158765433` rendered without separators and labels `MAX MICRODOLLARS` / `MICRODOLLARS LEFT` (`REPORT.md:110-114`).
- `overview_body` at `rust/src/server/member_surface.rs:456` renders raw `models`, `credentials`, `requests`, and `tokens` at `:466-474` and labels `Microdollars left` at `:510`. `usage_body` at `:679` renders raw counts and the labels `Max microdollars`, `Estimated microdollars`, `Microdollar ceiling`, and `Microdollars remaining` at `:773, 791, 810-811, 830`.
- `request_log_body` at `rust/src/server/member_surface.rs:1726` renders raw `input_tokens` and `output_tokens` at `:1742-1743` and formats cost at `:1744`. `REQUEST_LOG_PAGE_SIZE` is 50 at `:1711`; `RequestLogQuery` at `:1718-1723` is the only caller-controlled input (`after`/`id`); one `Older requests` link renders after the table at `:1753-1758`, and the note states the bound at `:1760-1762`. The audit found 50 rows on a 6,547px page and a pager only after the table (`REPORT.md:87-91`); cursor paging itself exists.
- `password_body` at `rust/src/server/member_surface.rs:402` renders a `site-form` with inline label/input pairs at `:419-424`, no visible password-length rule, and no confirmation field, while the input carries `minlength="12" maxlength="1024"` at `:421`. The audit measured inputs starting at x=234 and x=210 and no visible rule (`REPORT.md:115-116, 34`).
- `client_configuration_body` at `rust/src/server/member_surface.rs:1014` always renders all eleven client sections through `section`, with each snippet in `<pre class="site-code">` and a standalone link at `/my-account/clients/{slug}`. The audit measured all eleven open at 7,433px mobile / 6,262px desktop, with the first snippet 1,647px tall and no disclose control (`REPORT.md:87-88, 117-118`).
- The public/member shared stylesheet is `rust/src/public_site.rs`: `.site-metrics` at `:250-254`, `.site-table-wrap` at `:256-259`, `.site-main form.site-form label` at `:318`, and `.site-actions` at `:599` are M061's ownership; M062 must not edit them. The gate is `public_member_page` at `rust/src/server/member_surface.rs:70` and the document builder is `member_document` at `:97`; both stay unchanged.
- Corrected audit statements: the member request log does have cursor paging through `RequestLogQuery` and one `Older requests` link; the finding is the 50-row page size and the pager being only after the table. Benchmark formatting inconsistency between the model/comparison pages and the statistics page belongs to Public deployment M061, not to this milestone. The member surface uses the public design language and shell for both checked members, with no native white buttons and no page-level mobile overflow; this milestone preserves that.

## 4. Invariants that must not regress

- The member surface stays server-rendered, script-free, under the public content security policy, in the public design language, with the operator's brand, the projected public palette, the public navigation, the member navigation, and a route back to the public site.
- The single member gate `member_surface::public_member_page` stays the only decision; a closed instance and an administrator keep the console unchanged, and the member surface adds no second gate.
- No stylesheet edit: `rust/src/public_site.rs` and `SITE_CSS` belong to Public deployment M061. M062 uses the shared metric strip, table wrap, form-field layout, block-link targets, and compact shell M061 publishes; it adds no colour, font, asset, script, or CSS rule.
- The member sees only the member's own data: no other member's usage, no provider, upstream account, client address, raw error text, prompt, completion, or cache key. The request log keeps its fixed column set, its `request_kind = 'logical'` predicate, and its member scope.
- The request log's only caller-controlled input is the existing cursor (`after`/`id`); no new query parameter, page number, offset, sort, filter, or view state is added.
- Stored units are unchanged: counts remain counts, tokens remain tokens, and money remains microdollars in the store and API; only the displayed grouping, labels, and page size change. Every figure and disclosure meaning stays the same.
- The password form keeps its field names (`current_password`, `new_password`, `csrf`), action `/account/password`, `minlength="12" maxlength="1024"`, autocomplete values, required flags, CSRF checks, status codes, redirects, and no confirmation field. A visible rule states the existing 12-character minimum; it does not change validation.
- M055/M058's eleven client targets, render order, snippets, credential environment name, declared origin, and standalone links stay unchanged; no resolved secret, LAN address, or new target appears. The client surface stays server-rendered and script-free.
- No route, form action, field name, query parameter, stored value, migration, configuration leaf, dependency, or member feature changes; the public pages, public offering, public statistics, and pricing are untouched.
- M060's public validators stay off every member response; M061's presentation revision and public palette digest are untouched.

## 5. Scope

### In scope

- Group every displayed count and token figure on the member overview, usage, allowance table, request log, and settled usage rows using M061's `group_digits`; render money figures in USD and replace the microdollar labels with plain USD labels (`USD remaining`, `Maximum (USD)`, `Estimated cost (USD)`, `Cost ceiling (USD)`, `Cost remaining (USD)`) while keeping `format_microdollar_usd` and the stored unit.
- Reduce `REQUEST_LOG_PAGE_SIZE` from 50 to 25 and render the same `Older requests` cursor link before and after the request table; keep the cursor query, column set, member scope, empty state, note, and request identifier.
- Give the member password form aligned fields with a visible 12-character rule and accessible help text, using M061's shared form-field layout; keep no confirmation field and keep all M054/M024 field/action/CSRF/validation behavior.
- Render the eleven client configurations with an index and native `<details>` disclosures (one per target), keeping every target, snippet, credential env name, declared origin, and standalone link; no script, copy control, or new asset.
- Verify the shared metric strip, sticky first column, block-link targets, and compact shell on member pages; add member-focused rendered, tooling, and browser tests; update member documentation.

### Explicitly out of scope

- Any stylesheet or public renderer edit (Public deployment M061 owns `SITE_CSS`, public renderers, and the shared layout) or any operator console change (Dashboard M016 owns the console).
- Any route, query parameter, form field name, action, status code, redirect, CSRF, session, throttle, or validation change; no new login or account flow.
- Any stored value, schema, migration, configuration leaf, dependency, or member feature change; no new client target, credential, or security setting.
- Any change to the public offering, public statistics, public pricing, public documentation, public site navigation, or member nav destination.
- Any script, copy control, third-party asset, web font, new palette colour, or change to the public content security policy.
- Any change to the request log's disclosure boundary, forbidden columns, member scope, logical-request predicate, or request identifier; no provider, upstream account, client address, raw error, prompt, or completion.
- Any performance, capacity, or contrast claim for widths/themes not measured by the audit.

## 6. Required production changes

- `rust/src/server/member_surface.rs`: import `group_digits` from `crate::server::public_site` (exposed by Public deployment M061); make `optional_count` group digits and keep the absent dash; use grouped counts for the overview metrics and allowance rows, the usage rows, the request-log token columns, and the settled usage rows; replace microdollar labels with USD labels while keeping `format_microdollar_usd` and the stored unit; change `REQUEST_LOG_PAGE_SIZE` to 25 and render the `Older requests` cursor link above and below the table; in `password_body` wrap the label/input pairs in M061's shared form-field layout, add the visible `Use at least 12 characters.` rule with an accessible association, and keep the field names, action, autocomplete, minlength, maxlength, required, CSRF, and no-confirmation rule; in `client_configuration_body` render an index of the eleven target names and native details disclosures, keeping every target and snippet; change no route, query, field name, scope predicate, or disclosure.
- `rust/src/server/member_surface.rs` tests: update only the tests that asserted the ambiguous microdollar label or the 50-row bound; preserve every M024/M054/M055/M057/M058 invariant assertion, the forbidden-column guard, the cursor-paging test, the eleven-target test, and the member gate.
- `tests/tooling/test_member_request_log.py`, `tests/tooling/test_member_client_configuration.py`, `tests/tooling/test_public_site_member_surface.py`, and the focused member render tests: extend for grouped counts, USD labels, 25-row pages with top and bottom pagers, the visible password rule and aligned fields, the client-config index and details, and the no-script/no-forbidden-column invariants.
- Documentation: `architecture/deep-dive-dashboard.md` (the member-surface section), `architecture/deep-dive-on-prem-user-access.md` if it states the member/password form rules, and `docs/deployment.md` where member account surfaces are described; no public release-doc phrase changes without an accurate code reference.

## 7. Ordered work packages

### Work package A — Group counts and speak in USD

Intent: make member figures readable without changing any stored value or figure.

Required changes:

- Use `group_digits` for every member-visible count and token figure: the overview's Models, Credentials, Requests (last day), Tokens (last day), the allowance table's requests/tokens/concurrent remaining, the usage page's rows and remaining allowance, the request log's input/output tokens and other counts, and the settled usage rows.
- Replace `Microdollars left`, `Max microdollars`, `Estimated microdollars`, `Microdollar ceiling`, and `Microdollars remaining` with USD labels while keeping the same numeric USD values from `format_microdollar_usd` and the same store unit.
- Keep a dash for an absent value and a zero as `0`, never a fabricated value; keep the stored-row boundary and the disclosure boundary.

Acceptance evidence: rendered tests with `1234567`, `6765433`, `158765433`, `8000000`, and `160000000` show grouped digits; no member-visible label contains `microdollar`; a populated fixture's USD values match `format_microdollar_usd`; absent values remain a dash; no SQL/store field changes.

### Work package B — Shorten the request log and page it from both ends

Intent: make the member's own request log scannable without changing its cursor or disclosure boundary.

Required changes:

- Set `REQUEST_LOG_PAGE_SIZE` to 25; keep the query, member scope, logical-request predicate, fixed column set, empty state, and note.
- Render the same `Older requests` cursor link before the table and after it; keep the note stating the bound and the href carrying the existing cursor. Do not add an offset, page number, or new parameter.
- Group the token counts in each row; keep cost formatting and the request identifier.

Acceptance evidence: rendered tests return 25 rows and 26 rows across two pages; the next-page link appears above and below the table with the same cursor; the forbidden-column guard and member-scope test pass; no script or new query parameter appears; an empty log keeps its empty state and no pager.

### Work package C — Make the member password form legible and aligned

Intent: state the existing 12-character rule visibly and align the fields without changing validation.

Required changes:

- Use M061's shared `.form-field` and `.field-help` form-field layout (label above its control, control full width, help text below) in `password_body`; keep the existing `site-form` and all field attributes.
- Add a visible `Use at least 12 characters.` rule associated with the new-password input; keep `minlength="12" maxlength="1024" required` and `autocomplete="new-password"`.
- Add no confirmation field, no new field name, no action/CSRF/status/redirect change, and no new validation rule.

Acceptance evidence: rendered HTML contains the visible rule and the shared form-field class, with current/new-password fields aligned; browser measurement at 390 shows the new label is not clipped and fields share a left edge; the M024/M054 tests for actions, autocomplete, minlength, CSRF, no confirmation, and member scope still pass; no script appears.

### Work package D — Disclose the eleven client configurations

Intent: make the member's client setup scannable without removing a target or adding a program.

Required changes:

- Render an index of the eleven client targets at the top of `client_configuration_body` (links to each disclosure's id plus the target name), and wrap each of the eleven target sections in a closed native `<details>` with a `<summary>` naming the target; keep each snippet, its credential environment name, its declared origin, and its standalone link inside.
- Keep the existing content immutable: eleven targets, order, snippet text, labels, routes, and `EGGPOOL_API_KEY` name; add no script, copy control, third-party asset, or target.
- No stylesheet edit; use the existing public surface classes.

Acceptance evidence: rendered markup has eleven `<details>` elements and eleven summaries, an index with eleven links to them, and all eleven snippets and standalone links present; browser toggles one open and the snippet remains selectable; no script or copy control appears; page height at 390 and 1280 is materially lower than the audit's 7,433px / 6,262px.

### Work package E — Verify the shared layout and add guards

Intent: make the member presentation rules and the shared CSS contract stay true.

Required changes:

- Add member rendered assertions for the metric strip with no orphan (overview four metrics and usage strips), the sticky first column while a wide member table scrolls, the block-link targets, and the compact member header/nav; use M061's shared rules and do not edit them.
- Extend the member tooling guards to reject a raw count, a microdollar label, a 50-row page, a missing top or bottom pager, a missing visible password rule, a missing form-field class, a missing client index/details, and any added script or forbidden column.
- Keep the member gate and the public member document test; assert no member response carries a validator marker or a console stylesheet.

Acceptance evidence: guards fail on a deliberate revert and pass on the implementation; browser measurement at 390 shows zero page-level overflow on all eight member routes, two-column metric strips without an orphan where M061 provides them, the first column visible in the wide request/usage tables, and the compact shell; no member response carries a public validator.

### Work package F — Documentation and closure evidence

Intent: record the member presentation contract accurately.

Required changes:

- Update the member-surface sections of `architecture/deep-dive-dashboard.md` and `architecture/deep-dive-on-prem-user-access.md` (where the password form is described) and `docs/deployment.md` if it describes the member account surface; state the grouped display, USD labels, 25-row cursor paging with top and bottom links, visible 12-character rule, and client-config disclosure, with no stored-unit change.
- Update the public-deployment roadmap M062 row when the milestone closes; do not edit any closure record or a closed milestone plan.

Acceptance evidence: docs reviewed against the rendered code and tests; no unsupported claim; the roadmap row matches the recorded status.

## 8. Failure, cancellation, restart, contention semantics

- A failed member read keeps each page's existing empty/error fallback; a failed allowance or request-log read never shows a fabricated zero, and an absent value stays a dash.
- A canceled request drops its rendered string; no cleanup is required. No new state is persisted, so restart loses nothing and no migration or table is added.
- Contention: each page keeps its existing single SQLite gate acquisition; the grouping, USD labels, disclosures, and pager render from the same rows and hold no lock across rendering.
- Native `<details>` toggles run in the browser without a server request or script; a member without JavaScript still sees every summary, index link, and snippet inside the closed details when opened.
- A malformed cursor keeps today's handling; no new query validation or redirect changes.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, route change, query-parameter change, dependency change, or stored-unit change. Counts gain thousands separators and money labels say USD while the stored microdollar unit and `format_microdollar_usd` stay unchanged. The request log's page length changes from 50 to 25 and its existing cursor link appears above and below the table; the cursor format, member scope, logical-request predicate, fixed columns, and request identifier are unchanged. The password form adds presentation and a visible rule only; its field names, action, CSRF inputs, validation bounds, status codes, redirects, and no-confirmation rule are unchanged. The client configuration keeps all eleven targets, snippets, credential env name, declared origin, and standalone links; native details and an index change presentation only. No public page, public offering, public statistics, public pricing, public documentation, M060 validator, or M061 palette digest changes. No new member feature or capability is promised.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1`
- Focused Rust tests for grouped counts, USD labels, no microdollar string, 25-row request pages with top and bottom cursor links, visible password rule and aligned fields, eleven details/summaries/index links, no script, no confirmation field, and forbidden columns.
- `uv run pytest tests/tooling/test_member_request_log.py tests/tooling/test_member_client_configuration.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_page_validators.py -q --tb=short --maxfail=1`
- Browser measurement (through the approved browser tool) at 390x844 and 1280x800 on all eight member routes for both checked members: no page-level overflow, grouped counts visible, password field alignment and label clipping, details toggle, index links, compact header/nav, sticky first column, and no script.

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
uv run python scripts/validate_release_docs.py
~~~

Do not claim commands in the closure record that were not actually run.

## 12. Documentation updates

- `architecture/deep-dive-dashboard.md` — update the member-surface section: grouped display, USD labels, 25-row cursor paging with top and bottom links, visible 12-character rule, client-config index and native disclosures.
- `architecture/deep-dive-on-prem-user-access.md` — update the member/password form statement only if it names the old inline/rule behavior.
- `docs/deployment.md` — update the member account-surface description if it states the paging, labels, or client-config presentation.
- `plans/subsystems/public-deployment-roadmap.md` — M062 row and closure wording when the milestone closes.

## 13. Acceptance criteria

- Grouped digits appear for every member-visible count and token figure; no member-visible label says microdollar; USD values preserve `format_microdollar_usd`; absent values stay a dash; stored units and SQL are unchanged.
- The request log shows 25 rows per page with the same `Older requests` cursor link above and below the table; cursor paging, member scope, logical-request predicate, fixed columns, request identifier, empty state, and note remain; no new query parameter or script appears.
- The member password form shows a visible 12-character rule associated with the new-password field, aligned label/control pairs, and no clipped label at 390; field names, action, CSRF, autocomplete, minlength, maxlength, required, statuses, redirects, and no-confirmation behavior are unchanged.
- The client configuration shows an index of eleven links and eleven native details with summaries; all eleven targets, snippets, credential env name, declared origin, and standalone links remain; toggling works without script; page height is materially lower.
- Member pages use M061's shared metric strip without an orphan, sticky first column, block-link targets, and compact shell; all eight member routes have zero page-level overflow at 390; no member response carries a validator or console stylesheet.
- M054/M055/M057/M058 behavior and disclosure boundaries are preserved; no public page, public offering, public statistics, public pricing, public documentation, M060 validator, M061 palette digest, or console changes.
- The focused member Rust tests, the member tooling guards, the full serial workspace suite, strict Clippy in both profiles, the no-default check, the tooling suite, and the browser measurements pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- Public deployment M061 has not closed, or its shared `group_digits` helper, metric strip, form-field layout, sticky column, or compact shell is unavailable or differs from what this plan assumes;
- a change would require editing `rust/src/public_site.rs`, `SITE_CSS`, or another public stylesheet, or adding a palette colour, font, asset, or script;
- a change would add a route, query parameter, form field, form action, status code, redirect, validation rule, confirmation field, stored value, schema, configuration leaf, migration, or dependency;
- a change would alter the request log's disclosure boundary, forbidden columns, member scope, logical-request predicate, request identifier, or add a page number/offset/sort/filter;
- a change would reveal a provider, upstream account, client address, raw error text, prompt, completion, another member's data, or a resolved secret;
- a client-config fix would drop a target, snippet, credential env name, declared origin, or standalone link, or add a copy control or third-party asset;
- a browser measurement cannot be performed: do not claim alignment, height, target size, overflow, or contrast, and record the unverified item instead.

## 15. Closure evidence required

- Rendered markup captures for overview, usage, request log, password, and client-configuration pages for both checked members, showing grouped counts, USD labels, 25-row pages with top and bottom cursor links, the visible password rule and aligned fields, the eleven details/summaries/index links, and no script.
- Browser measurements at 390x844 and 1280x800: zero page-level overflow on all eight member routes, field alignment and label clipping, details toggle behavior, index links, page heights before/after, shared metric strip, sticky column, and compact shell.
- Rust and tooling test results, including deliberate-revert guard demonstrations; the member gate and no-validator result; the forbidden-column and cursor-paging results.
- Documentation updates with references; no closure record is edited; the Public deployment M061 closure baseline is named.

## 16. Handoff notes

- M062 stays blocked until Public deployment M061 closes. Do not start coding against the not-yet-landed stylesheet, helper exposure, or form-field layout; read M061's closure and the rendered public surface first.
- Import `group_digits` from `crate::server::public_site`; do not duplicate a second grouping helper in `member_surface.rs`. Do not edit `rust/src/public_site.rs` or `SITE_CSS`; report any missing shared style to a Public deployment corrective rather than patching it here.
- Preserve the M054 gate and public design language, M055/M058 eleven-target client configuration and origin/credential naming, M057 request identifier and member-scoped logical request read, and M024 field/CSRF/session behavior. Do not add a confirmation field or change validation.
- The request log has cursor paging; do not describe the finding as a missing pager. Change the page size to 25 and render the existing cursor link above and below the table without adding a parameter.
- Keep the public/console boundary: no console stylesheet or operator page changes, no public page change, no member validator, and no public offering/pricing/statistics change.
- Run Rust tests serially (`--test-threads=1`); keep the dirty submodule untouched; do not stage, commit, or push; do not edit any closure record. Finance/billing/microdollar stored units remain unchanged.
