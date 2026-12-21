# On-prem User Access Milestone 025 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/on-prem-user-access/025-operator-account-surface-presentation-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/on-prem-user-access-roadmap.md#m025--operator-account-surface-presentation-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`; Dashboard M016 closed at `b4c0eeba`)

Implementation commits or pull requests:

- `c6b9adfc` — implements the operator account page's console-shell presentation: the administrator branch of `account_document` renders through the narrow `dashboard_standalone_page` exposure with the configured console theme, the password and logout forms use `.form-stack`, `.form-field`, and `.field-help`, the visible `Use at least 12 characters.` rule is tied to `new_password` by `aria-describedby`, and rendered tests cover the shell, the configured theme, no confirmation field, and the unchanged non-admin and public-member branches.
- `b4c0eeba` — closes Dashboard M016 through `plans/closure/dashboard/016-status.md`, the hard dependency whose narrow `dashboard_standalone_page` exposure and shared button and form styles this milestone consumes.

## 1. Executive finding

Milestone 025 is closed. The administrator's `/account` page the operator reaches
after sign-in now renders inside the console shell through Dashboard M016's narrow
`dashboard_standalone_page` exposure (`rust/src/server/auth.rs:462`,
`rust/src/server/auth.rs:471`; `rust/src/server/dashboard/render/layout.rs:146`),
with the configured console theme, the console topbar, the 24-link navigation,
the console stylesheet and theme stylesheet, and the shared deferred dashboard
script. The body keeps the `Dashboard overview` link and both the password and
logout forms; its field pairs sit in `.form-stack` and `.form-field`, the
themed 44px button rule styles both submit buttons, and the line
`Use at least 12 characters.` is associated with `new_password` through
`aria-describedby` (`rust/src/server/auth.rs:497`). No confirmation field was
added, and the field names, form actions, CSRF inputs, autocomplete values,
`minlength="12" maxlength="1024" required`, CSRF verification, status codes,
and redirects are unchanged.

The public-member branch still returns `member_surface::member_document` with
`member_surface::password_body`, and the non-admin branch keeps its current
document (`rust/src/server/auth.rs:429`, `rust/src/server/auth.rs:441`,
`rust/src/server/auth.rs:452`; `rust/src/server/member_surface.rs:71`,
`rust/src/server/member_surface.rs:98`, `rust/src/server/member_surface.rs:407`).
No stylesheet, theme, script, asset, route, query, field, schema, configuration
leaf, dependency, or stored value changed. Browser measurement at 390x844 and
1280x800 records zero page overflow, unclipped password labels, aligned field
edges, 44px buttons, the visible rule, no confirmation field, 24 navigation
links, the configured Cyber Red theme, and the console topbar.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The admin `/account` page renders inside the console shell with the configured theme, topbar, navigation, `dashboard.css`, `theme.css`, the admin overview link, and both forms | rust/src/server/auth.rs:462, rust/src/server/auth.rs:471, rust/src/server/auth.rs:484, rust/src/server/auth.rs:497, rust/src/server/auth.rs:1096, rust/src/server/auth.rs:1141, rust/src/server/dashboard/render/layout.rs:146, rust/src/server/dashboard/render/layout.rs:184, rust/src/server/dashboard/render/mod.rs:24, rust/src/server/dashboard/mod.rs:140 | pass | Browser measurement loads `dashboard.css` and `theme.css?theme=Cyber%20Red`, renders 24 navigation links, the `Dashboard overview` link, and the logout form at both viewports. |
| The password form has aligned fields, themed 44px buttons, a visible `Use at least 12 characters.` rule associated with `new_password`, and no clipped label at 390 | rust/src/server/auth.rs:497, rust/src/server/auth.rs:1106, rust/src/server/auth.rs:1110, rust/src/server/auth.rs:1115, rust/src/server/auth.rs:1072 | pass | Browser measurement records both labels unclipped, `passwordLeftSpread` 0, both password inputs sharing the same left edge, both submit buttons at 44px, and the visible helper line. |
| Field names, form actions, CSRF inputs, autocomplete values, `minlength`/`maxlength`/`required`, status codes, redirects, and no confirmation field remain unchanged | rust/src/server/auth.rs:497, rust/src/server/auth.rs:1072, rust/src/server/auth.rs:1084, rust/src/server/auth.rs:1106, rust/src/server/auth.rs:1110, rust/src/server/auth.rs:1115, rust/tests/on_prem_sessions.rs:58, rust/tests/on_prem_sessions.rs:466, rust/tests/on_prem_sessions.rs:892 | pass | Browser measurement records actions `/account/password` and `/logout`, fields `current_password`, `new_password`, and `csrf`, and no confirmation field; `on_prem_sessions` passes 17 tests. |
| The public-member branch still returns `member_surface::member_document` with `password_body`; the non-admin branch keeps its current document | rust/src/server/auth.rs:429, rust/src/server/auth.rs:441, rust/src/server/auth.rs:452, rust/src/server/auth.rs:1146, rust/src/server/member_surface.rs:71, rust/src/server/member_surface.rs:98, rust/src/server/member_surface.rs:407, tests/tooling/test_public_site_member_surface.py:227 | pass | The non-admin rendered test asserts `<main class="panel">` and no topbar; the tooling guard requires `member_surface::password_body(`; `public_member_surface` passes 19 tests. |
| M024's CSRF cookie delivery, double-submit token, origin check, account-scoped throttle, no-store sign-in, admin landing, forced-password redirect, and member landing stay exact | rust/src/server/auth.rs:984, rust/src/server/auth.rs:1010, rust/src/server/auth.rs:1027, rust/src/server/auth.rs:1173, rust/src/server/auth.rs:1226, rust/src/server/auth.rs:1267, rust/src/server/auth.rs:235-236, rust/src/server/auth.rs:18, rust/tests/on_prem_sessions.rs:892 | pass | The focused `on_prem_sessions` suite passes 17 tests including the CSRF, throttle, landing, and loopback login cases. |
| M025 edits no stylesheet and adds no palette colour, font, script, asset, route, query, field, schema, configuration leaf, dependency, stored value, or public validator | rust/src/server/auth.rs:421, rust/src/server/auth.rs:462, rust/src/server/auth.rs:497, rust/src/server/dashboard/render/layout.rs:146, rust/assets/dashboard/manifest.json:1 | pass | The M025 source change is confined to `rust/src/server/auth.rs`, its rendered tests, two tooling guards, and the architecture note; the console stylesheet and theme projection in the same commit belong to Dashboard M016. |
| The authored deliberate revert of the admin branch fails the rendered shell guard, and the source is restored | rust/src/server/auth.rs:1096, rust/src/server/auth.rs:1099 | pass | Setting the admin branch to `session_document` made `the_admin_account_page_adopts_the_console_shell` fail at `rust/src/server/auth.rs:1099`; `git checkout -- rust/src/server/auth.rs` restored the file and the tree is clean. |
| Focused Rust and tooling targets, the full isolated serial workspace suite, strict Clippy in both profiles, the no-default check, the tooling suite, and release-document validation pass | rust/src/server/auth.rs:1096, rust/tests/on_prem_sessions.rs:1, rust/tests/on_prem_admin_ui.rs:1, tests/tooling/test_public_site_member_surface.py:227, tests/tooling/test_public_mobile_legibility.py:137 | pass | `on_prem_sessions` 17, `server_auth` 2, `on_prem_headless_admin` 2, `account_attestation` 14, `public_member_surface` 19, `on_prem_admin_ui` 25 in the final isolated workspace run, and the M025 tooling group 26; the full isolated serial workspace run reports 137 test binaries and 2,199 passed with 0 failed; the full tooling suite reports 626 passed with 1 skipped. |
| The architecture note states the console shell, the shared form styles, the visible 12-character rule, and the unchanged public-member and non-admin paths | architecture/deep-dive-on-prem-user-access.md:341-349 | pass | The note states the admin account page render, the visible rule, the unchanged validation bounds, and both unchanged branches. |

## 3. Production implementation evidence

- `account_page` at `rust/src/server/auth.rs:421` keeps the public-member
  branch: when `member_surface::public_member_page` at
  `rust/src/server/auth.rs:429` returns true, it renders
  `member_surface::password_body` at `rust/src/server/auth.rs:441` through
  `member_surface::member_document` at `rust/src/server/auth.rs:452`.
  Otherwise it returns `session_html_response` around `account_document` at
  `rust/src/server/auth.rs:432`.
- `account_document` at `rust/src/server/auth.rs:462` builds `account_html`
  and sends the administrator branch through
  `super::dashboard::dashboard_standalone_page("Account", "", &server.dashboard_theme, &body)`
  at `rust/src/server/auth.rs:471`; the non-administrator branch keeps
  `session_document` at `rust/src/server/auth.rs:473`. The narrow exposure is
  declared at `rust/src/server/dashboard/render/layout.rs:146` and
  `rust/src/server/dashboard/render/layout.rs:184` owns the standalone shell;
  `rust/src/server/dashboard/render/mod.rs:24` and
  `rust/src/server/dashboard/mod.rs:140` re-export it to
  `crate::server` only. `session_document` at
  `rust/src/server/auth.rs:815` is unchanged for sign-in, refusal, transport,
  and non-admin documents.
- `account_html` at `rust/src/server/auth.rs:484` keeps the role-appropriate
  navigation; its format string at `rust/src/server/auth.rs:497` wraps the
  password form in `.form-stack`, wraps each label and input pair in
  `.form-field`, associates the visible
  `Use at least 12 characters.` line with `new_password` by
  `aria-describedby="new_password_help"` and `id="new_password_help"`,
  keeps `minlength="12" maxlength="1024" required` and both autocomplete
  values, and keeps both hidden CSRF inputs and both form actions. No
  confirmation field, field rename, validation change, or script is added.
- The rendered test `the_admin_account_page_adopts_the_console_shell` at
  `rust/src/server/auth.rs:1096` asserts the topbar, navigation, console
  stylesheet, theme stylesheet link, `.form-field`, `.form-stack`, the
  visible helper line, `aria-describedby`, both form actions, the
  `Dashboard overview` link, no confirmation field, the single deferred
  dashboard script, and the configured Nord theme link. The assertions at
  `rust/src/server/auth.rs:1106`, `rust/src/server/auth.rs:1110`, and
  `rust/src/server/auth.rs:1115` pin the form-field, helper, and association;
  `rust/src/server/auth.rs:1141` pins the themed document. The non-admin
  branch test at `rust/src/server/auth.rs:1146` keeps its bare document, and
  the M024 assertions at `rust/src/server/auth.rs:1072` and
  `rust/src/server/auth.rs:1084` pin the bounds, actions, and role links.
- `tests/tooling/test_public_site_member_surface.py:227` and
  `tests/tooling/test_public_mobile_legibility.py:137` require the console
  shell, the shared form-field and form-stack classes, the visible
  12-character rule, the `minlength="12" maxlength="1024"` bound, no
  confirmation field, and the unchanged `member_surface::password_body`
  branch without assuming a stylesheet edit.
- No public stylesheet byte, published field name or shape, database schema,
  stored value, migration, configuration leaf, route, query parameter,
  dependency, script, font, or third-party asset changed. M024's CSRF cookie
  delivery, double-submit token, server-side origin check, account-scoped
  sign-in throttle, no-store sign-in response, landing pages, and
  forced-password redirect remain as M024 left them
  (`rust/src/server/auth.rs:984`, `rust/src/server/auth.rs:1010`,
  `rust/src/server/auth.rs:1027`, `rust/src/server/auth.rs:1173`,
  `rust/src/server/auth.rs:1226`, `rust/src/server/auth.rs:1267`,
  `rust/src/server/auth.rs:235-236`).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX) && XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_headless_admin -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test account_attestation -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::auth::tests::the_admin_account_page_adopts_the_console_shell -- --test-threads=1
uv run pytest tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_page_validators.py -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check: exit 0.
- Full isolated serial workspace suite: 137 test binaries reported
  `test result: ok`; 2,199 passed, 0 failed.
- Focused targets: `on_prem_sessions` 17 passed; `server_auth` 2 passed;
  `on_prem_headless_admin` 2 passed; `account_attestation` 14 passed;
  `public_member_surface` 19 passed; `on_prem_admin_ui` 25 passed in the
  final isolated serial workspace run. A non-isolated focused run of
  `on_prem_admin_ui` reported 24 passed with one shared-fixture failure
  (`personal_upstream_browser_grant_never_echoes_the_key` at
  `rust/tests/on_prem_admin_ui.rs:1928`); the isolated workspace run passed
  all 25 with 0 failed.
- Deliberate-revert demonstration: changing the administrator branch at
  `rust/src/server/auth.rs:470` to `session_document` made
  `server::auth::tests::the_admin_account_page_adopts_the_console_shell` fail
  at `rust/src/server/auth.rs:1099` with a bare `<main class="panel">`
  document; `git checkout -- rust/src/server/auth.rs` restored the file and
  `git status --short` was empty for the Rust tree.
- M025 tooling group (3 files): 26 passed, 0 failed.
- `ruff format --check` reported 123 files already formatted; `ruff check`
  reported all checks passed; `pyright scripts/` reported 0 errors; the full
  tooling suite passed 626 tests with 1 skipped in 144.74s;
  `validate_release_docs.py` reported status pass over 7 documents;
  `git diff --check` exited 0.
- Browser measurement at 390x844 on `/account`: page overflow 0, scroll height
  844, topbar height 63.96, navigation 24 links, both password labels
  unclipped, `passwordLeftSpread` 0, both password inputs aligned and 365.65
  wide, both submit buttons 44px, visible `Use at least 12 characters.`
  helper, no confirmation field, no literal `{}`, the `Dashboard overview`
  link, and the `/logout` form. At 1280x800: page overflow 0, scroll height
  800, topbar height 118.11, navigation visible with 24 links in a 1244.9 by
  61.35 region, both password labels unclipped, `passwordLeftSpread` 0, both
  submit buttons 44px, visible helper, no confirmation field, no literal
  `{}`, the `Dashboard overview` link, and the `/logout` form.
- Measurement limits: the browser pass covers `/account` at 390x844 and
  1280x800 on the local fixture with the configured Cyber Red console theme;
  it makes no 768/1024, real-device, contrast, or performance claim. The
  unchanged public-member password page was checked by the focused rendered
  and tooling tests, not by a second browser route in this pass.

## 5. Invariant review

- The admin account page renders through the shared standalone shell and
  consumes the console's shared button and form-field styles; M025 edits no
  stylesheet, adds no palette colour, font, script, third-party asset, or
  console theme leaf, and leaves the console shell's script set as Dashboard
  M016 delivered it (`rust/src/server/dashboard/render/layout.rs:184`).
- The password form keeps `current_password`, `new_password`, and
  `csrf` field names, the `/account/password` and `/logout` actions,
  `autocomplete="current-password"` and `autocomplete="new-password"`,
  `minlength="12" maxlength="1024" required`, CSRF verification, the status
  codes, and the redirects; no confirmation field, field rename, or validation
  change was added (`rust/src/server/auth.rs:497`,
  `rust/src/server/auth.rs:1072`).
- The visible `Use at least 12 characters.` line is presentation only and is
  tied to `new_password` through `aria-describedby`;
  `rust/src/server/auth.rs:1110` and `rust/src/server/auth.rs:1115` pin the
  line and the association.
- The public-member branch stays on `member_surface::member_document` and
  `member_surface::password_body`; the non-admin branch keeps its bare
  `session_document`; no member route, member landing, member navigation, or
  public design language moved (`rust/src/server/auth.rs:429`,
  `rust/src/server/auth.rs:1146`, `rust/src/server/member_surface.rs:98`).
- M024's CSRF cookie delivery, double-submit token, server-side origin check,
  account-scoped throttle, no-store sign-in response, member landing, and
  forced-password redirect are unchanged; the focused `on_prem_sessions`,
  `account_attestation`, and `server_auth` suites pass.
- No database schema, migration, stored value, configuration leaf, route,
  query parameter, dependency, or published field changed; no session-bearing
  response gained a public validator.

## 6. Failure and recovery review

- The console shell and the account body are server-rendered static strings; a
  rendering failure keeps the page's current response behavior, and computing
  the theme falls back to the selected default theme as the console does, never
  to an empty page.
- No new state is persisted; restart loses nothing, no migration or table is
  added, and no session, CSRF cookie, or throttle behavior changes.
- No request path acquires a new lock or database read; the shell is string
  rendering around the existing account page, and the CSRF cookie and principal
  extension are read before rendering as today.
- A canceled request drops its rendered string with no cleanup; native form
  behavior and the existing no-store response are unchanged.
- Contention adds no shared state or mutation; the account page keeps its
  existing principal and session admission and no lock is held across rendering.

## 7. Migration and compatibility review

No database migration, schema change, configuration leaf, route change, query
change, dependency change, stored value change, or published field change. The
administrator's account document gains the console topbar, navigation, and
shared form-field classes; the sign-in, public-member, non-admin, refusal, and
transport documents are unchanged. The password form's field names, action,
CSRF inputs, autocomplete values, `minlength="12" maxlength="1024" required`,
status codes, and redirects stay; the visible rule is presentation only and no
confirmation field is added. The admin landing `/account`, forced-password
landing `/account?password=required`, and member landing `/account/landing`
remain. The shared console styles are consumed from Dashboard M016, not copied,
and no public-site, public-offering, statistics, pricing, public-deployment
validator, or console page changed. Rollback is a code revert of the account
renderer and its tests only; no stored state, migration, or operator action is
required.

## 8. Security review

- No new endpoint, authority, credential path, or caller-controlled input was
  introduced; the operator account page keeps its existing session
  authentication, CSRF verification, and role check, and no public route is
  added.
- The account page shows only the signed-in principal's username and its own
  password and logout forms; no other member, provider, upstream account,
  address, or secret appears in the shell, the body, the evidence, or this
  record (`rust/src/server/auth.rs:497`).
- The console shell's theme and navigation links are static values or the
  configured console theme name; no secret is interpolated, and the theme name
  was already the console's own configuration.
- The visible length rule adds no client-side enforcement and no script; the
  server's existing 12-character validation and password bounds are unchanged
  (`rust/src/server/auth.rs:497`, `rust/src/server/auth.rs:1072`).
- No new script, font, third-party asset, CSP relaxation, or dependency was
  added; the single deferred dashboard script comes from the console shell that
  already serves every console page.
- No secret, session cookie, credential, prompt, or raw body appears in the
  tests, the evidence, or this record.

## 9. Documentation and operations

- `architecture/deep-dive-on-prem-user-access.md:341-349` states that the
  administrator's `/account` page renders inside the console shell with the
  configured theme, topbar, navigation, console stylesheet, and theme
  stylesheet; that the password form uses the shared `.form-stack` and
  `.form-field` layout with the visible `Use at least 12 characters.` rule
  tied to `new_password`; that the validation bounds and no-confirmation rule
  are unchanged; and that the public-member and non-admin branches stay on
  their own documents.
- The source implementation plan, the on-prem user access roadmap section 12 row,
  and `plans/registry.md` are updated in the same commit as this record.
- No operator command, configuration leaf, or runbook changed; the visible
  effect is that an administrator reads the account page as a complete console
  page with aligned fields, a stated password rule, and themed buttons, while
  the member and non-admin documents remain as they were.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Browser geometry was measured only on the admin `/account` route at 390x844 and 1280x800 with the configured Cyber Red theme; the unchanged public-member password page was covered by rendered tests rather than a second browser route. | No claim is made for 768/1024, real devices, contrast, or performance on this page. | None for this milestone; the measurement set is recorded in section 4. |
| low | The tooling guards are source-string asserts over `rust/src/server/auth.rs` and the rendered guards assert the shell and form markers; they would not see a dynamically assembled account document. | Every account document is a static server-rendered string in `rust/src/server/auth.rs`. | None for this milestone; the rendered tests and the two tooling guards cover every emitted branch. |
| low | The non-isolated focused `on_prem_admin_ui` run reported one shared-fixture failure before the isolated serial workspace run passed all 25 tests. | No claim is made that the route-level test is order-independent outside an isolated runtime directory. | None for this milestone; the isolated serial workspace run is the recorded evidence. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 025 is closed. The administrator account page now renders inside the
console shell through Dashboard M016's narrow `dashboard_standalone_page`
exposure, with aligned shared form fields, themed 44px buttons, the visible
`Use at least 12 characters.` rule tied to `new_password`, and no
confirmation field; the public-member and non-admin branches, M024's CSRF,
throttle, no-store, landing, and redirect behavior, and all field names and
validation bounds are unchanged. Dashboard M016 closed at `b4c0eeba`, satisfying
the hard dependency before this record was written. On-prem user access M001–M025
are closed, no successor is registered, and the on-prem user access roadmap
closes with this milestone.

## 12. Registry updates

`plans/registry.md`, the on-prem user access roadmap, this record, and the
implementation plan are updated in the same commit: the on-prem user access
roadmap header reads `closed`; the roadmap section 12 row reads `closed` with
this record and a dash blocker; the roadmap body states the closure; the
dependency-ready On-prem user access M025 row stays `implemented` with a
closed-through note; the registry's active on-prem user access roadmap row reads
`closed` with the M025 closure and its closed milestone range; and the
recently-closed table gains the On-prem user access M025 row. No historical
closure record is rewritten.
