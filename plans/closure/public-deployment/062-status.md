# Public Deployment Milestone 062 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/062-member-surface-presentation-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-62--member-surface-presentation-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`; Public deployment M061 closed at `e32c3c2a`, Public deployment M064 closed at `40ae982d`, and Public deployment M065 closed at `508fcf98`)

Implementation commits or pull requests:

- `c6b9adfc` — implements the member-surface presentation corrections: grouped counts and tokens through the shared `group_digits` helper, USD labels in place of microdollar labels, the 25-row request log with the same cursor link above and below the table, the aligned password form with a visible 12-character rule, and the eleven client-configuration disclosures with an index, without editing a stylesheet.
- `7b351e4f` — registers Public deployment M065 as the corrective for the member shell's classic-scrollbar shortfall.
- `6c385b86` — adds `scrollbar-width:thin` to the shared `.site-nav` rule, moves `PUBLIC_PRESENTATION_REVISION`, and extends the member-surface tooling guard.
- `e32c3c2a` — closes Public deployment M061 through `plans/closure/public-deployment/061-status.md`.

## 1. Executive finding

Milestone 062 is closed. The member surface is the public product: every
member page renders in the public design language with the public stylesheet and
no console stylesheet, and carries no public validator. Every member-visible
count and token figure is grouped through `public_site::group_digits`; every
USD amount goes through `format_microdollar_usd` and no member-visible label
says "microdollar"; the request log renders 25 rows per page with the same
`Older requests` cursor link above and below the table; the password form
places its label above the control, states `Use at least 12 characters.` in a
`.field-help` line tied to `new_password`, and has no confirmation field;
and the client-configuration page carries an index of eleven links above
eleven native `<details>` blocks whose snippets, `EGGPOOL_API_KEY` name,
declared origin, and standalone links remain.

No route, query parameter, stored value, unit, schema, configuration leaf,
member feature, or the single member/public gate changed; no stylesheet was
edited and no script, asset, font, palette colour, or client target was added.
The dependency, Public deployment M061, is closed at `e32c3c2a` and supplies
the shared helper, metric strip, sticky first column, form-field layout,
block-link targets, and compact shell this milestone consumes.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every member-visible count and token figure is grouped through the shared `group_digits` helper; no microdollar label remains while `format_microdollar_usd` and the stored unit stay | rust/src/server/member_surface.rs:23, rust/src/server/member_surface.rs:29, rust/src/server/member_surface.rs:347, rust/src/server/member_surface.rs:1767-1773, rust/tests/public_member_surface.rs:454, tests/tooling/test_public_site_member_surface.py:102, tests/tooling/test_public_site_member_surface.py:110-113, tests/tooling/test_member_request_log.py:146 | pass | The member tests assert the grouped input, output, and retry counts and that no rendered page says `microdollar`; the browser overview reads `MODELS 4`, `CREDENTIALS 0`, `REQUESTS (LAST DAY) 27`, and `TOKENS (LAST DAY) 150,000`, and request rows read costs such as `0.00458 USD`. |
| The request log renders 25 rows per page with the same cursor link above and below the table and keeps the member scope, the logical-request predicate, the fixed columns, and whole values | rust/src/server/member_surface.rs:1736, rust/src/server/member_surface.rs:1751, rust/src/server/member_surface.rs:1755-1776, rust/src/server/member_surface.rs:1778-1783, rust/tests/public_member_surface.rs:1272, rust/tests/public_member_surface.rs:1310, tests/tooling/test_member_request_log.py:117, tests/tooling/test_member_request_log.py:124, tests/tooling/test_member_request_log.py:132, tests/tooling/test_member_request_log.py:146, tests/tooling/test_member_request_log.py:159 | pass | Browser measurement records 25 rows, two `Older requests` links with the same cursor href `/my-account/requests?after=2026-12-21+03%3A52%3A25&id=25` above and below the table, headers from `STARTED (UTC)` through `REQUEST ID`, and every displayed value whole. |
| The password form shows the visible 12-character rule in `.field-help` tied to `new_password`, places labels above controls, has no clipped label at 390 and no confirmation field, and keeps every M024 field, CSRF, and validation behavior | rust/src/server/member_surface.rs:407-431, rust/src/server/member_surface.rs:2032, rust/src/server/member_surface.rs:2067, tests/tooling/test_public_site_member_surface.py:102, architecture/deep-dive-dashboard.md:375-392 | pass | Browser measurement at 390x844 and 1280x800 records `current_password` and `new_password` labels above their inputs with left spread 0, `minlength="12"`, `maxlength="1024"`, `autocomplete="new-password"`, the helper `Use at least 12 characters.`, a 50.39px button, and no confirmation field. |
| The client-configuration page carries an index of eleven links above eleven native `<details>` blocks, keeps every target, snippet, `EGGPOOL_API_KEY` name, declared origin, and standalone link, and toggles without a script | rust/src/server/member_surface.rs:1021, rust/src/server/member_surface.rs:1035-1038, rust/src/server/member_surface.rs:1997, rust/src/server/member_surface.rs:2014, rust/tests/public_member_surface.rs:939, rust/tests/public_member_surface.rs:1024, rust/tests/public_member_surface.rs:1078, tests/tooling/test_member_client_configuration.py:169, tests/tooling/test_member_client_configuration.py:200, tests/tooling/test_member_client_configuration.py:212 | pass | Browser measurement records eleven details initially closed with their summary labels, eleven index links, eleven snippets, eleven standalone `/my-account/clients/{slug}` links, and toggling opens and closes with zero network requests and zero scripts. |
| All eight member routes keep zero page-level overflow at 390 and 1280; the member navigation stays reachable; no member response carries a public validator or console stylesheet | rust/src/server/member_surface.rs:894, rust/tests/public_member_surface.rs:454, rust/tests/public_member_surface.rs:895, tests/tooling/test_public_site_member_surface.py:133, tests/tooling/test_public_site_member_surface.py:162, tests/tooling/test_public_site_member_surface.py:227, docs/deployment.md:725-735 | pass | Browser measurement covers eight member routes at 390x844 and 1280x800 for both `maya` and `leo` (16 records each) with zero overflow; the shared `.site-nav` carries 7 public and 8 member links at 44px; the member shell measures 217.03px at 390 and 209.31px at 1280; the member gate has one owner and the public stylesheet is the only stylesheet. |
| Focused member and on-prem targets, the public/member tooling guards, the full tooling suite, and the release-document validation pass | rust/tests/public_member_surface.rs:454, rust/tests/on_prem_sessions.rs:1, rust/tests/server_auth.rs:1, tests/tooling/test_public_site_member_surface.py:102, tests/tooling/test_public_site_member_surface.py:167 | pass | `public_member_surface` passed 19 tests; `--lib dashboard` passed 79 (591 filtered); the public/member tooling group passed 101 tests in 12 files; the full tooling suite passed 626 tests with 1 skipped; `validate_release_docs.py` passed over 7 documents. |
| The full default and no-default formatting, strict Clippy, and serial workspace matrix pass | rust/tests/public_member_surface.rs:895 | pass | The isolated serial workspace run reported 137 test binaries and 2,199 passed tests with 0 failed; the no-default check and Clippy exit 0 in both profiles. |

## 3. Production implementation evidence

- `rust/src/server/member_surface.rs:23` imports `format_microdollar_usd` and
  `rust/src/server/member_surface.rs:29` imports
  `crate::server::public_site::group_digits`; no second grouping or money
  helper exists. `optional_count` at `:347` and `optional_money` use the same
  display contract; the pre-handler tests at `:2032` and `:2067` assert that
  grouped counts, USD labels, and the visible rule keep that contract.
- The request log is bounded by `REQUEST_LOG_PAGE_SIZE: usize = 25` at
  `rust/src/server/member_surface.rs:1736`. `request_log_body` at `:1751`
  renders each row with `group_digits` for input and output tokens and retry
  counts at `:1767-1773`, `format_microdollar_usd(row.cost_microdollars)` at
  `:1769`, and the `Older requests` cursor link at `:1778-1783`; the page
  emits the same link above and below the table. The focused integration test
  `the_request_log_pages_twenty_five_rows_with_the_same_cursor_at_both_ends`
  at `rust/tests/public_member_surface.rs:1310` pins both ends, and
  `the_request_log_shows_the_members_own_rows_and_no_other_members` at `:1272`
  pins the member scope.
- `password_body` at `rust/src/server/member_surface.rs:407` renders the
  `.form-stack` and two `.form-field` blocks at `:407-431`, with the labels
  above their controls, `minlength="12"`, `maxlength="1024"`,
  `autocomplete="new-password"`, the visible `.field-help` text `Use at
  least 12 characters.` tied to `new_password` by `aria-describedby`,
  the hidden CSRF field, and no confirmation field.
- `client_configuration_body` at `rust/src/server/member_surface.rs:1021`
  emits the eleven-link index at `:1035-1038` above the eleven native
  `<details>` blocks, keeping each target, snippet, `EGGPOOL_API_KEY` name,
  declared origin, and standalone link. The query-value tests
  `the_model_chooser_encodes_its_query_value` at `:1997` and
  `the_server_decodes_the_choosers_query_value_back_to_the_model` at `:2014`
  keep percent-encoding and round-tripping; the integration tests
  `the_client_configuration_names_the_public_origin_and_never_a_secret` at
  `rust/tests/public_member_surface.rs:939` and
  `the_client_configuration_of_one_target_is_rendered_on_its_own_page` at
  `:1024` pin the secret-free origin and the standalone target page.
- `render_member_navigation` at `rust/src/server/member_surface.rs:894`
  keeps the eight member links inside the shared `.site-nav`; Public deployment
  M065's `6c385b86` moved the thin scrollbar gutter into the shared rule and
  `PUBLIC_PRESENTATION_REVISION` to `fe5b2e8c1ea8e4d7`; Public deployment
  M061's `c6b9adfc` owns the shared stylesheet and the compact shell.
- No stylesheet, asset, script, font, palette colour, route, query parameter,
  schema, migration, configuration leaf, stored value, or dependency changed.
  The public stylesheet and palette are unchanged, the asset manifest is
  unchanged, and the member surface adds no console stylesheet.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX) && XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_model_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_benchmarks -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_markdown_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_headless_admin -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test account_attestation -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1
uv run pytest tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_theme.py tests/tooling/test_public_site_appearance.py tests/tooling/test_public_site_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_model_pages.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_pricing.py tests/tooling/test_member_request_log.py tests/tooling/test_member_client_configuration.py -q --tb=short --maxfail=1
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
- `public_member_surface`: 19 passed, 0 failed. The focused public targets: `public_site` 74; `public_site_models` 26; `public_site_model_pages` 1; `public_site_stats_leaderboard` 5; `public_site_stats_window` 5; `public_site_stats_period` 9; `public_site_stats_interaction` 9; `public_site_benchmarks` 3; `public_site_content` 17; `public_site_markdown_pages` 12; `public_registration` 17 — all with 0 failed.
- Focused on-prem and console targets: `on_prem_sessions` 17; `server_auth` 2; `on_prem_headless_admin` 2; `account_attestation` 14; `--lib dashboard` 79 passed (591 filtered); `on_prem_admin_ui` 25 passed in an isolated run after a non-isolated run reported 24 passed with 1 shared-fixture failure.
- Public/member presentation tooling group (12 files): 101 passed, 0 failed. The deliberate removal of `scrollbar-width:thin` failed `tests/tooling/test_public_site_member_surface.py:167` and was restored.
- `ruff format --check` reported 123 files formatted; `ruff check` reported all checks passed; `pyright scripts/` reported 0 errors.
- Full tooling suite: 626 passed, 1 skipped in 134.24s; `validate_release_docs.py` status pass over 7 documents; `git diff --check` exit 0.
- Browser measurement on the local fixture covered eight member routes (`/account/landing`, `/my-account`, `/my-account/models`, `/usage`, `/my-account/requests`, `/my-account/clients`, `/my-account/support`, `/account`) at 390x844 and 1280x800 for both `maya` and `leo` (16 records each): all keep zero page overflow. The header plus both navigation rows measures 217.03px at 390 and 209.31px at 1280; the public `.site-nav` has 7 links and the member `.site-nav` 8 links, all 44px high; at 390 both rows scroll horizontally (public overflow 191 with client/scroll widths 334/525; member overflow 284 with scroll width 618), and at 1280 the row does not scroll with overflow-x 0, scroll width 1104, and gap 0.
- Page heights at 390/1280 are overview 1835/1009, my-account 1804/1125, my-models 1430/873, usage 3408/1991, requests 4115/3532, clients 2683/2424, support 1950/1256, and password 1652/1070; no `{}` appears; the microdollar label count is 0; the registration environment marker appears once on my-account; the declared origin flag is false.
- Measurement limits: the browser pass covers the two named viewports on the local fixture for two member sessions only; no 768/1024, real-device, non-default theme contrast, or performance claim is made.

## 5. Invariant review

- Every member page renders in the public design language with the public
  stylesheet and no console stylesheet and carries no public validator
  (`architecture/deep-dive-dashboard.md:375-392`,
  `docs/deployment.md:725-735`); the unified member/public gate has one
  owner (`rust/src/server/member_surface.rs:894`,
  `tests/tooling/test_public_site_member_surface.py:133`).
- Every member-visible count and token figure is grouped through the shared
  `group_digits` helper; every USD amount goes through
  `format_microdollar_usd` at `rust/src/server/member_surface.rs:23`, the
  stored unit remains microdollars, and no member-visible label says
  "microdollar".
- The request log keeps `REQUEST_LOG_PAGE_SIZE` at 25
  (`rust/src/server/member_surface.rs:1736`), renders the same cursor link
  above and below the table, keeps the member scope, the logical-request
  predicate, and the fixed columns, and keeps values whole.
- The password form keeps the label above the control, the visible
  `Use at least 12 characters.` helper tied to `new_password`, no confirmation
  field, the same field names, CSRF field, action, validation bounds, status
  codes, and redirects; M024's behavior is unchanged.
- The eleven client-configuration targets keep their index, native
  `<details>` disclosures, snippets, `EGGPOOL_API_KEY` name, declared
  origin, and standalone links, and toggling needs no script; no resolved key
  appears and the chooser query value stays percent-encoded.
- No stylesheet, palette colour, font, asset, script, route, query parameter,
  schema, migration, configuration leaf, stored value, or dependency changed;
  the public palette digest and the 52-variable vocabulary stay as Public
  deployment M061 left them.

## 6. Failure and recovery review

- Rendering stays pure: no request state, cache, migration, or persistence is
  added, so restart loses nothing and cancellation drops the rendered string
  with no cleanup.
- The request log's cursor is read from the existing bounded query; the same
  cursor link renders above and below the table, and a page with no next cursor
  renders no link. No new cursor state or storage exists.
- The client-configuration disclosure is a native `<details>` element; toggling
  performs no network request and runs no script, so a failed script or missing
  service cannot block it.
- No lock is held across rendering; each member page takes its existing single
  read acquisitions and the shared grouping helper is pure.
- Malformed query values fall back to the existing chooser and route behavior;
  the percent-encoded chooser still resolves to the model it names.
- Contention stays the existing single SQLite gate per page read; the changes
  add no shared mutable state and no cross-request lease.

## 7. Migration and compatibility review

No database migration, schema change, configuration leaf, route change, query
parameter change, stored value change, unit change, dependency change, or API
response change. `REQUEST_LOG_PAGE_SIZE` stays 25, the cursor link keeps its
existing format and destination, the password field names and action stay
`current_password`, `new_password`, and `/account/password`, and M024's CSRF,
session, throttle, status-code, and redirect behavior stays unchanged. Member
responses keep the public surface and add no public validator or console
stylesheet. Rollback is a code revert of the renderer only; no stored state,
migration, or operator action is required.

## 8. Security review

- Every member page remains member-scoped and reads the signed-in principal's own
  rows; the request log's logical-request predicate and fixed columns stay
  intact, and no forbidden column is selected or rendered
  (`tests/tooling/test_member_request_log.py:117`,
  `:124`, `:159`).
- The member surface remains script-free under the public content security
  policy; no client program, third-party asset, font, or CSP relaxation was
  added, and no member response carries a public validator or console
  stylesheet (`rust/tests/public_member_surface.rs:454`,
  `rust/tests/public_member_surface.rs:895`).
- The client-configuration snippet carries the `EGGPOOL_API_KEY` name and the
  declared origin, never a resolved key or a LAN-derived base URL
  (`tests/tooling/test_member_client_configuration.py:169`); the chooser query
  value stays percent-encoded (`:200`).
- The password form keeps its existing CSRF field, session fence, field names,
  validation bounds, status codes, and redirects, has no confirmation field, and
  adds no credential path. No secret, credential, member data, prompt, or raw
  body entered the tests, the rendered HTML, or this record.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:375-392` states the grouped counts, the
  USD label rule, the 25-row request log with the same cursor link above and
  below, the password form rule, and the eleven client-configuration
  disclosures. `docs/deployment.md:725-735` states that member and console
  pages carry no shared validator or shared cache header.
- The source implementation plan, the public-deployment roadmap section 12 row,
  and `plans/registry.md` are updated in the same commit as this record.
- No operator command, configuration leaf, or runbook changed; the visible
  effect is that a member reads grouped counts and USD figures, reaches either
  end of the request log, sees the password rule before submitting, and reaches
  each client configuration without scrolling past eleven open snippets.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The browser measurement covers 390x844 and 1280x800 on the local fixture at the reviewed tree only, for the `maya` and `leo` sessions. | No claim is made for 768/1024, real devices, non-default theme contrast, or performance. | None for this milestone; the plan's measurement set is the one recorded in section 4. |
| low | The request log and client-configuration evidence covers the rendered page, the tooling query predicates, and the native disclosure toggle, not an upstream request-log filtering or sorting feature. | Upstream filtering and sorting remain outside this milestone's scope. | None for this milestone; upstream filtering and sorting remain deferred work. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 062 is closed. Grouped counts and tokens, USD labels, the 25-row
request log with the same cursor link above and below, the visible
12-character password rule, and the eleven client-configuration disclosures are
verified, and the public-deployment roadmap's M062 row reads closed. Public
deployment M061 is closed at `e32c3c2a`, and its shared helper, metric strip,
sticky first column, form-field layout, block-link targets, and compact shell
are in place. The public-deployment roadmap remains active for Public deployment
M008 and Public deployment M010; Public production M012's closure sweep may
proceed.

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, this record, and the
implementation plan are updated in the same commit: the public-deployment
roadmap section 12 row reads `closed` with this record and a dash blocker; the
roadmap body states the closure; the dependency-ready Public deployment M062 row
stays `implemented` with a closed-through note; the registry's active
public-deployment roadmap row records the M062 closure and extends its closed
range; the recently-closed table gains the Public deployment M062 row. No
historical closure record is rewritten.
