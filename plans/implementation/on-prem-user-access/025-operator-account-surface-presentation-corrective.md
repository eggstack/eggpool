# On-Prem User Access Milestone 25 — Operator account surface presentation corrective

Status: implemented

Repository baseline: `4571f26b` (branch `feat/routing-exposure-provider-family-correction`), schema head v87. The working tree already carries the closed public-deployment M060 plan and the open corrective registrations; this plan neither reverts nor stages them. The dirty submodule `artifacts/eggpool-eggfetch-030` is untouched.

Source roadmap:

- `plans/subsystems/on-prem-user-access-roadmap.md#m025--operator-account-surface-presentation-corrective`
- `plans/subsystems/on-prem-user-access-roadmap.md#4-current-state`

Corrective authority:

- Corrective over On-prem user access M024 (`plans/implementation/on-prem-user-access/024-browser-session-csrf-delivery-and-member-account-surface-corrective.md`, closure `plans/closure/on-prem-user-access/024-status.md`). M024's closure, ADR-0004 acceptance, and CSRF/throttle/landing behavior remain closed and unedited.
- Hard dependency: Dashboard M016 (`plans/implementation/dashboard/016-operator-surface-presentation-and-accessibility-corrective.md`) must close first. M016 owns the console's shared form-field/button styles and the narrow `dashboard_standalone_page` exposure this milestone consumes; M025 edits no stylesheet and adds no second console shell.
- The source browser audit is `/tmp/eggpool-visual-audit/REPORT.md`, with screenshots under `/tmp/eggpool-visual-audit/`. These are external audit artefacts, not committed files; this plan cites the report and the repository code the report names.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — browser-session and tenant boundaries; the operator account surface shows only the signed-in principal's own state.
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven console or replacement storage architecture.

Applicable ADRs:

- `plans/adrs/ADR-0002-on-prem-user-identity-and-policy-boundaries.md` — identity and policy boundaries; the account surface changes presentation only.
- `plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md` — the CSRF delivery, double-submit token, origin check, account-scoped throttle, no-store sign-in, and member landing remain as M024 implemented them.
- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md` — the console theme system and standalone shell this page adopts; no public palette change.
- The repository rules in `AGENTS.md` for browser sessions, CSRF, the on-prem member and administrator surfaces, and the console theme remain binding.

Primary class: polish

## 1. Objective

Correct the operator account page's presentation defects — the page an administrator reaches after sign-in renders as a bare `<main class="panel">` document with no console topbar or navigation, and its password form uses inline labels, native buttons, no visible length rule, and a clipped `New password` label at 390px — without changing M024's CSRF delivery, account-scoped sign-in throttle, no-store sign-in responses, password field names, validation bounds, status codes, redirects, or the member surface.

The page adopts the console shell through Dashboard M016's narrow `dashboard_standalone_page` exposure and uses M016's shared button and form-field styles. The public-member branch stays on the member surface and the non-admin account branch keeps its current document; no member path changes.

## 2. Why this milestone is ready

It is not ready for handoff. Hard dependency: Dashboard M016 must close before implementation. M016 owns the generic themed button rule, the `.form-field`/`.form-stack` layout, and the narrow `dashboard_standalone_page` exposure to `crate::server`; M025 only changes the operator account renderer and tests against them. Until M016 closes, the bare document and native buttons cannot be repaired without editing the console stylesheet or duplicating its shell, both of which this milestone forbids.

M024 is closed and its behavior is in place: the CSRF cookie is delivered on the same requests as the session cookie, the sign-in throttle bounds an account rather than an account-and-address pair, the sign-in and member surfaces use one document builder, sign-in responses are `no-store`, and the member has a landing page. The audit at `/tmp/eggpool-visual-audit/REPORT.md` supplies the operator account evidence. No new decision record is required; this is presentation-only over the accepted M024 behavior.

The audit limitations are part of the baseline: it covered 1200/1280 desktop and 390 mobile, no 768/1024 and no real devices; it made no performance claim; it computed contrast only for the console default theme; and tall screenshots invert in preview. This plan requires rendered HTML, computed styles, and browser geometry assertions rather than source presence alone.

## 3. Current implementation evidence

- `account_page` at `rust/src/server/auth.rs:394` checks `member_surface::public_member_page` at `:402`. In the public-member mode it renders `member_surface::password_body` through `member_surface::member_document` at `:413-425`; that branch stays unchanged. Otherwise it returns `session_html_response(StatusCode::OK, account_html(...))` at `:403-411`.
- `account_html` at `rust/src/server/auth.rs:433-459` calls `session_document` at `:445`. `session_document` at `:775-780` renders a bare `<!doctype html>` document with `<main class="panel">`, a panel header, and no `topbar` or `nav`. The audit recorded the page as a bare bordered box with native white buttons and the `New password` label clipped at 390px (`REPORT.md:29-34`).
- The password form at `rust/src/server/auth.rs:449-456` uses inline `<label>Current password <input ...></label>` and `<label>New password <input ... minlength="12" maxlength="1024" required></label>`, a hidden CSRF field, and two submit buttons; it states no visible length rule and has no confirmation field. The audit measured native 21px buttons and no visible rule (`REPORT.md:34-42, 115-116`).
- The admin sign-in redirect lands on `/account` at `rust/src/server/auth.rs:211` (forced-password at `/account?password=required` at `:209`), and the member landing is `/account/landing` at `:18`. M024 tests pin the account actions, autocomplete/minlength, role links, sign-in `panel` class, and stylesheet links at `:1000-1052` and the redirects.
- `session_document` is shared by sign-in, account-error, transport refusal, member landing, and member refusal documents (`rust/src/server/auth.rs:758-775`); M025 must not change it for those surfaces. The member/document builder `member_document` at `rust/src/server/member_surface.rs:97` and the gate `public_member_page` at `:70` are unchanged.
- The console standalone shell is `dashboard_standalone_page` at `rust/src/server/dashboard/render/layout.rs:146`, currently `pub(in crate::server::dashboard)` and re-exported inside the dashboard only at `render/mod.rs:24` and `dashboard/mod.rs:142`. Dashboard M016 exposes it narrowly to `crate::server`; `dashboard.css` at `rust/assets/dashboard/static/dashboard.css:281-286, 421-429, 793-802` provides the cards, table-scroll, and form-control rules whose form-field and button additions M016 adds.
- The console's configured theme is `state.server.dashboard_theme` (read at `rust/src/server/dashboard/admin.rs:441` and elsewhere); `dashboard_standalone_page` accepts a theme and links `/static/theme.css?theme=`.
- M024's closure record at `plans/closure/on-prem-user-access/024-status.md` states that sign-in responses are `no-store`, the CSRF cookie delivery matches the session cookie, the throttle is account-scoped, and the member has a landing page. The audit's console brand `EggPool` beside the public brand `Northstar Relay` is the fixture configuration, an observation rather than an account-page defect; this milestone changes neither brand.

## 4. Invariants that must not regress

- M024 behavior stays exact: the CSRF cookie is delivered on the same requests as the session cookie; the double-submit token and server-side origin check remain; the sign-in throttle remains account-scoped; every sign-in response remains `no-store`; the member landing stays at `/account/landing`; the admin landing stays at `/account`; the forced-password redirect stays at `/account?password=required`.
- The public-member branch stays on `member_surface::member_document` and `password_body` with the public design language, script-free CSP, and member navigation. The non-admin closed-instance branch keeps its current document and role links; no member path or role surface moves.
- The password form keeps field names `current_password`, `new_password`, and `csrf`, action `/account/password`, method `post`, `autocomplete="current-password"`, `autocomplete="new-password"`, `minlength="12" maxlength="1024" required`, CSRF verification, status codes, and redirects. No confirmation field, no field rename, and no validation change.
- The visible rule states the existing 12-character minimum; it adds no second policy, no client-side enforcement, and no script.
- The operator account page shows only the signed-in principal's username and own password/logout forms; it exposes no other member, provider, upstream account, address, or secret.
- The page uses the console shell and shared styles from Dashboard M016 without editing `rust/assets/dashboard/static/dashboard.css`, `rust/src/theme.rs`, `rust/src/public_site.rs`, or the public palette.
- No new palette colour, font, asset, script, third-party resource, or CSP relaxation; no new console theme or public appearance leaf.
- No route, query parameter, stored value, migration, configuration leaf, dependency, or auth authority changes; no new session or login flow.
- public-deployment M060's public validators remain off session-bearing responses, and public-deployment M061's public palette digest and presentation revision remain untouched.

## 5. Scope

### In scope

- Render the admin operator `/account` page inside the console shell through the narrow `dashboard_standalone_page` exposure from Dashboard M016, with the configured console theme, the console topbar, and the console navigation; keep the role-appropriate continue links in the body.
- Wrap the account password form's label/input pairs in M016's shared `.form-field` layout, stack the two forms with `.form-stack`, and let the generic themed button rule style both submit buttons.
- Add a visible `Use at least 12 characters.` rule beside the new-password input and associate it with that input, keeping the existing `minlength="12" maxlength="1024" required` and adding no confirmation field.
- Add rendered, tooling, and browser tests for the admin account page; update the on-prem user access architecture document and roadmap row.

### Explicitly out of scope

- Any change to M024's CSRF delivery, cookie handling, double-submit token, origin check, sign-in throttle, no-store response, session lifetime, redirects, or status codes; no confirmation field and no validation change.
- Any change to the public-member `password_body` or `member_document`, the member landing, the member navigation, the public design language, or any member route.
- Any change to the non-admin closed-instance account branch, role links, or session document for sign-in, refusal, or transport pages.
- Any stylesheet or theme production change (Dashboard M016 owns the console CSS and theme projection; Public deployment M061/M062 own the public/member CSS and renderers).
- Any change to the operator dashboard, console pages, public site, public offering, public statistics, public pricing, or public documentation.
- Any new script, client program, third-party asset, web font, palette colour, or CSP change.
- Any database schema, stored value, configuration leaf, migration, dependency, route, or query-parameter change.

## 6. Required production changes

- `rust/src/server/auth.rs`: in `account_page`, for the admin branch (`principal.role == "admin"`), render the account body inside the narrow `dashboard::dashboard_standalone_page` with a non-empty title, an appropriate active navigation key (or no active key where the console has no matching account destination), and `state.server.dashboard_theme`; return it through `session_html_response` so `no-store` and the existing security headers stay. Keep the public-member branch and the non-admin branch unchanged. In `account_html`, wrap each label/input pair in `.form-field`, wrap the two forms in `.form-stack`, add the visible `Use at least 12 characters.` rule with an accessible association to the new-password input, and keep every existing field name, action, autocomplete, minlength, maxlength, required flag, hidden CSRF input, button label, and role link.
- `rust/src/server/auth.rs` tests: keep the M024 assertions and add rendered tests that the admin account document carries the console shell, topbar, navigation, `dashboard.css` and `theme.css`, the shared form-field class, the visible rule, and no confirmation field; keep the public-member and non-admin branches unchanged and keep the redirects/status/no-store tests.
- Focused tooling guards: extend the two existing guards that read `rust/src/server/auth.rs` (`tests/tooling/test_public_site_member_surface.py` and `tests/tooling/test_public_mobile_legibility.py`) to require the admin account page's console shell and visible 12-character rule and to keep the public-member branch and sign-in touch-target assertions unchanged, without assuming a stylesheet was edited here.
- Documentation: `architecture/deep-dive-on-prem-user-access.md` — state that the admin account page uses the console shell and shared form styles, that the 12-character rule is visible while validation is unchanged, and that the public-member and non-admin paths are unchanged.

## 7. Ordered work packages

### Work package A — Render the admin account page in the console shell

Intent: give the administrator a complete console page instead of a bare fragment, without moving a session invariant.

Required changes:

- In `account_page`, for the admin branch, build the account body and wrap it with the narrow `dashboard_standalone_page` exposure from Dashboard M016, using `state.server.dashboard_theme`; return through `session_html_response` so the response keeps `no-store`.
- Keep the public-member branch (`public_member_page`) and the non-admin branch on their current documents; do not add the console shell where the principal is not an admin.
- Keep the role links in the account body so the M024 admin `Dashboard overview` and member links remain; the console navigation is additive.
- Do not change any form field, action, CSRF input, status code, redirect, or session behavior.

Acceptance evidence: rendered admin account HTML contains the console topbar and navigation, `dashboard.css`, `theme.css?theme=`, the account form actions, and the admin overview link; the public-member branch still returns the member document and the non-admin branch is unchanged; the sign-in redirect, forced-password redirect, member landing, and `no-store` tests pass.

### Work package B — Align and annotate the password form

Intent: make the existing rule visible and the fields aligned without changing validation.

Required changes:

- Wrap the current-password and new-password label/input pairs in M016's `.form-field` layout; wrap the password and logout forms in `.form-stack`; let the generic themed button rule style the submit buttons.
- Add a visible `Use at least 12 characters.` rule associated with the new-password input; keep `minlength="12" maxlength="1024" required`, the autocomplete values, the hidden CSRF input, the form actions, and the button labels.
- Add no confirmation field, no new field name, no new action, no new validation, and no script.

Acceptance evidence: rendered account HTML contains the rule and the shared form-field class; browser measurement at 390 shows the new-password label not clipped, both password inputs sharing a left edge, and both submit buttons at least 44px high; the M024 tests for actions, autocomplete, minlength, CSRF, and no confirmation pass; no script appears.

### Work package C — Guards, documentation, and closure evidence

Intent: keep the operator account surface from drifting back.

Required changes:

- Add rendered tests for the admin shell, the visible rule, aligned fields, and the unchanged branches; keep the public-member and sign-in tests unchanged.
- Extend the tooling guards that read `rust/src/server/auth.rs` (`tests/tooling/test_public_site_member_surface.py` and `tests/tooling/test_public_mobile_legibility.py`) to fail on a bare admin account document, a missing visible rule, or a confirmation field; assert the console shell and form-field class without requiring an edit to the console stylesheet.
- Update `architecture/deep-dive-on-prem-user-access.md` and the on-prem user access roadmap row; do not edit M024's closure record.

Acceptance evidence: the guards fail on a deliberate revert and pass on the implementation; docs reviewed against the code; the focused on-prem tests, the on-prem session/CSRF tests, and the full serial suite pass.

## 8. Failure, cancellation, restart, contention semantics

- A failure rendering the console shell keeps the page's current response behavior; a failure to compute the dashboard theme falls back to the selected default theme as the console does, never to an empty page.
- No new state is persisted; restart loses nothing, no migration or table is added, and no session/CSRF cookie behavior changes.
- No request path acquires a new lock or database read; the shell is string rendering around the existing account page, and the CSRF cookie/principal extension is read before rendering as today.
- A canceled request drops its rendered string with no cleanup; native form behavior and the existing no-store response are unchanged.
- Contention: no new shared state or mutation; the account page keeps its existing principal/session admission and no lock is held across rendering.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, route change, query-parameter change, dependency change, or stored value change. The admin account document gains the console topbar/navigation and shared classes; the sign-in, public-member, non-admin, refusal, and transport documents are unchanged. The password form's field names, action, CSRF inputs, autocomplete values, `minlength="12" maxlength="1024" required`, status codes, and redirects stay; the visible rule is presentation only and no confirmation field is added. The admin landing `/account`, forced-password `/account?password=required`, and member landing `/account/landing` remain. No public site, public offering, statistics, pricing, member surface, public-deployment M060 validator, public-deployment M061 palette digest, or console page changes. The shared console styles are consumed from M016, not copied.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test on_prem_headless_admin -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test account_attestation -- --test-threads=1`
- Focused Rust tests for the admin shell, configured theme, topbar/nav, shared form-field class, visible 12-character rule, aligned fields, no confirmation field, no script, unchanged field names/actions/CSRF/minlength, unchanged public-member/non-admin branches, and the redirects.
- `uv run pytest tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_page_validators.py -q --tb=short --maxfail=1`
- Browser measurement (through the approved browser tool) at 390x844 and 1280x800 on the admin `/account` page: label clipping, field alignment, button size, document overflow, topbar/nav visibility, and the unchanged public-member password page.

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

- `architecture/deep-dive-on-prem-user-access.md` — state that the admin account page uses the console shell and shared form styles, that the 12-character rule is visible while validation is unchanged, and that the public-member and non-admin paths are unchanged.
- `plans/subsystems/on-prem-user-access-roadmap.md` — M025 row and closure wording when the milestone closes.
- Do not update public release documentation; no public surface changes.

## 13. Acceptance criteria

- The admin `/account` page renders inside the console shell with the configured theme, topbar, navigation, `dashboard.css`, and `theme.css`; the admin overview link and password/logout forms remain.
- The password form has aligned fields, themed buttons at least 44px high, a visible `Use at least 12 characters.` rule associated with the new-password input, and no clipped label at 390; field names, action, CSRF, autocomplete, minlength, maxlength, required, statuses, redirects, and no confirmation field are unchanged.
- The public-member branch still returns `member_surface::member_document` with `password_body`; the non-admin closed-instance branch keeps its current document; no member path changes.
- M024's CSRF cookie delivery, double-submit token, origin check, account-scoped throttle, no-store sign-in, admin landing, forced-password redirect, and member landing all pass.
- No stylesheet is edited in this milestone; no new palette colour, font, script, asset, route, query, field, schema, configuration leaf, dependency, or stored value appears; no session-bearing response gains a public validator.
- The focused on-prem tests, the tooling guards, the full serial workspace suite, strict Clippy in both profiles, the no-default check, the tooling suite, and the browser measurements pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- Dashboard M016 has not closed, or the narrow `dashboard_standalone_page` exposure or shared `.form-field`/`.form-stack`/button styles are unavailable or differ from what this plan assumes;
- meeting the requirement would need an edit to `rust/assets/dashboard/static/dashboard.css`, `rust/src/theme.rs`, `rust/src/public_site.rs`, or another stylesheet, or a new palette colour, font, asset, or script;
- a change would alter M024's CSRF delivery, cookie handling, double-submit token, origin check, throttle, no-store response, session lifetime, redirect, or status code;
- a change would add a confirmation field, rename a field, change the 12-character bound, change validation, or add a new form action;
- a change would move the public-member branch, the non-admin branch, the member landing, the member navigation, or the public design language;
- a change would add a route, query parameter, stored value, migration, configuration leaf, dependency, or stored secret;
- the browser measurement cannot be performed: do not claim label clipping, alignment, button size, or overflow, and record the unverified item instead.

## 15. Closure evidence required

- Rendered HTML captures for the admin `/account` page showing the console shell, topbar/nav, theme link, shared form-field class, visible 12-character rule, field names/actions/CSRF, and no confirmation field; captures of the unchanged public-member password page and the non-admin branch.
- Browser measurements at 390x844 and 1280x800: label clipping, aligned field edges, 44px buttons, document overflow, topbar/nav visibility, and the before/after page height.
- Rust and tooling test results, including M024's CSRF cookie delivery, double-submit, throttle, no-store, landing, and redirect tests and the forced-password redirect; a deliberate-revert guard demonstration.
- Documentation updates with references; no closure record is edited; the Dashboard M016 closure baseline is named.

## 16. Handoff notes

- M025 stays blocked until Dashboard M016 closes. Do not start against the not-yet-exposed `dashboard_standalone_page` or the not-yet-landed `.form-field`/button styles; read M016's closure and the rendered console first.
- Use the narrow `dashboard_standalone_page` exposure from M016; do not widen the dashboard module or copy its shell. Do not edit the console stylesheet; report a missing shared style to a Dashboard corrective instead of patching it here.
- Keep `session_document` unchanged for sign-in, refusal, transport, and non-admin documents; only the admin account branch adopts the console shell. Do not move the public-member branch off `member_document`.
- Preserve M024's CSRF, throttle, no-store, landing, and redirect behavior and its role-link tests; add only the visible rule and aligned/button presentation. Never add a confirmation field.
- Run Rust tests serially (`--test-threads=1`); keep the dirty submodule untouched; do not stage, commit, or push; do not edit any closure record.
