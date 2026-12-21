# Public Production Milestone 012 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/012-public-presentation-milestone-closure.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-12--public-presentation-milestone-closure`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`; Public deployment M061 closed at `e32c3c2a`, Public deployment M062 closed at `643ea116`, Dashboard M016 closed at `b4c0eeba`, and on-prem-user-access M025 closed at `7cfe998c`)

Implementation commits or pull requests:

- `905321de` — closes Dashboard M017 through `plans/closure/dashboard/017-status.md`, the corrective for the one unwrapped operator registration table.
- `40ae982d` — closes Public deployment M064 through `plans/closure/public-deployment/064-status.md`, the corrective for the statistics chart labels.
- `508fcf98` — closes Public deployment M065 through `plans/closure/public-deployment/065-status.md`, the corrective for the member shell's classic-scrollbar gutter.
- `e32c3c2a` — closes Public deployment M061 through `plans/closure/public-deployment/061-status.md`.
- `643ea116` — closes Public deployment M062 through `plans/closure/public-deployment/062-status.md`.
- `b4c0eeba` — closes Dashboard M016 through `plans/closure/dashboard/016-status.md`.
- `7cfe998c` — closes on-prem-user-access M025 through `plans/closure/on-prem-user-access/025-status.md`.

## 1. Executive finding

Milestone 012 is closed. The four already-implemented presentation corrective
milestones are implemented and closed through validated closure records in
dependency order: Public deployment M061 at `e32c3c2a`, Public deployment M062
at `643ea116`, Dashboard M016 at `b4c0eeba`, and on-prem-user-access M025
at `7cfe998c`. Each record follows the closure template, cites only
repository-resolvable paths and line ranges, uses the required result and
severity vocabulary, carries only low unresolved findings, names no open
corrective plan, and records executed tests, guards, and browser measurements.
Dashboard M017 (`905321de`), Public deployment M064 (`40ae982d`), and
Public deployment M065 (`508fcf98`) had already closed the two acceptance gaps the
M012 sweep found, before their dependent records were written.

The public-deployment, dashboard, and on-prem-user-access roadmaps and the
dependency-ready registry rows agree with the four closures; the dashboard and
on-prem-user-access roadmaps are closed, the public-deployment roadmap remains
active for its blocked Public deployment M008 and conditionally closed Public
deployment M010, and the public-production roadmap remains active for M001–M011
with M009 still blocked. No code, stylesheet, renderer, route, query, field,
schema, configuration leaf, migration, dependency, palette, or asset was changed
by this closure milestone, and no historical closure record was rewritten.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Public deployment M061, Public deployment M062, Dashboard M016, and on-prem-user-access M025 each have a closure record that passes the closure-record checks | plans/closure/public-deployment/061-status.md:1, plans/closure/public-deployment/062-status.md:1, plans/closure/dashboard/016-status.md:1, plans/closure/on-prem-user-access/025-status.md:1 | pass | The shape, citation-resolution, outside-repository, section-2 result-vocabulary, section-10 severity-vocabulary, unresolved-high/critical, and open-corrective-plan checks returned no problems for each record. |
| Closure order is satisfied and every dependent record names its dependency closure baseline | plans/closure/public-deployment/061-status.md:13, plans/closure/public-deployment/062-status.md:13, plans/closure/dashboard/016-status.md:13, plans/closure/on-prem-user-access/025-status.md:13 | pass | Public deployment M062 names Public deployment M061 closed at `e32c3c2a`; on-prem-user-access M025 names Dashboard M016 closed at `b4c0eeba`; Public deployment M061 names Public deployment M064 closed at `40ae982d` and Public deployment M065 closed at `508fcf98`; Dashboard M016 names Dashboard M017 closed at `905321de`. |
| Each milestone's acceptance evidence is executed and recorded, with focused tests, guards, and current browser measurements | plans/closure/public-deployment/061-status.md:62, plans/closure/public-deployment/062-status.md:53, plans/closure/dashboard/016-status.md:1, plans/closure/on-prem-user-access/025-status.md:1, rust/tests/public_site.rs:2492, rust/tests/public_member_surface.rs:454, rust/src/server/dashboard/tests.rs:1786, rust/src/server/auth.rs:1096 | pass | Public deployment M061 records 32 browser records across eight public routes at four viewports with zero overflow and the 101-test public/member tooling group; Public deployment M062 records eight member routes at two viewports for both members with zero overflow and the 101-test group; Dashboard M016 records 25 operator routes at 390x844 with zero overflow, 44px buttons, and the 45-test dashboard parity group; on-prem-user-access M025 records the admin `/account` page at both viewports with zero overflow and the 26-test guard group. |
| No closure record carries an unresolved high or critical finding or names an open corrective plan | plans/closure/public-deployment/061-status.md:1, plans/closure/public-deployment/062-status.md:1, plans/closure/dashboard/016-status.md:1, plans/closure/on-prem-user-access/025-status.md:1 | pass | Each record's section 10 contains only low findings and states that no critical, high, or medium finding is open; the open-corrective-plan check returns no problems. |
| The roadmap headers and section 12 rows agree with the five closed milestones and keep the remaining work visible | plans/subsystems/public-deployment-roadmap.md:3, plans/subsystems/public-deployment-roadmap.md:3408, plans/subsystems/public-deployment-roadmap.md:3409, plans/subsystems/dashboard-roadmap.md:3, plans/subsystems/dashboard-roadmap.md:711, plans/subsystems/on-prem-user-access-roadmap.md:3, plans/subsystems/on-prem-user-access-roadmap.md:574, plans/subsystems/public-production-roadmap.md:3, plans/subsystems/public-production-roadmap.md:926 | pass | The public-deployment roadmap stays active with Public deployment M061 and Public deployment M062 closed; the dashboard and on-prem-user-access roadmaps read `closed`; the public-production roadmap stays active with M012 closed and M009 blocked. |
| The registry's active rows, dependency-ready rows, and recently-closed table agree with the closures | plans/registry.md:152, plans/registry.md:153, plans/registry.md:161, plans/registry.md:162, plans/registry.md:468, plans/registry.md:706, plans/registry.md:710 | pass | The dashboard and on-prem-user-access rows read `closed`; the public-deployment and public-production rows stay `active`; the Public deployment M061, Public deployment M062, Dashboard M016, on-prem-user-access M025, and public-production M012 dependency rows carry closed-through notes; the recently-closed table lists the five closures. |
| The common formatting, strict Clippy, no-default, serial workspace, tooling, release-document, closure-guard, and whitespace gates pass | tests/tooling/test_closure_record_citations.py:1, tests/tooling/test_milestone_identifiers.py:1, tests/tooling/test_plan_status_consistency.py:1, scripts/validate_release_docs.py:1 | pass | The isolated serial workspace run reported 137 test binaries and 2,199 passed with 0 failed; the full tooling suite reported 626 passed with 1 skipped; the closure tooling group reported 33 passed; release-document validation passed over 7 documents; `git diff --check` exited 0. |
| This closure milestone changes no production code, stylesheet, renderer, route, query, field, schema, configuration leaf, migration, dependency, palette, or asset and rewrites no historical closure record | plans/implementation/public-production/012-public-presentation-milestone-closure.md:3, plans/registry.md:706 | pass | The diff from code baseline `6c385b86` to the closure commits touches only planning documents; the four closure records are new files, and the roadmap and registry edits are control-surface updates. |

## 3. Production implementation evidence

This is a closure and acceptance-verification milestone. It adds no production
implementation code. The implementation the four records close remains the
committed tree at baseline `6c385b86`: the presentation work in `c6b9adfc`,
the operator registration table and statistics-label corrections in `0ec511a4`,
and the member-shell scroll-gutter correction in `6c385b86`, with no Rust,
script, test, stylesheet, asset, schema, migration, configuration, route,
query, or dependency change after `6c385b86`.

- `plans/closure/public-deployment/061-status.md:13` closes Public deployment
  M061 at `e32c3c2a` and records the public-surface presentation revision,
  the palette digest pin and 52-variable vocabulary, the narrow `group_digits`
  exposure, the shared form-field rules, and the resolved Public deployment M064
  and Public deployment M065 findings. Its section 4 records 32 browser records
  over eight public routes at 390x844, 1280x800, 1600x900, and 1920x1080 with
  zero page overflow, plus 101 passed tests in the public/member tooling group.
- `plans/closure/public-deployment/062-status.md:13` closes Public deployment M062
  at `643ea116` and names Public deployment M061 closed at `e32c3c2a`;
  it records grouped counts and tokens, USD labels, the 25-row request log with
  the same cursor link above and below, the visible 12-character password rule,
  and the eleven client-configuration disclosures, with 16 browser records at
  each of 390x844 and 1280x800 across eight member routes for both members and
  zero page overflow.
- `plans/closure/dashboard/016-status.md:13` closes Dashboard M016 at
  `b4c0eeba` and names Dashboard M017 closed at `905321de`; it records the
  console-only 4.5:1 text projection, the themed 44px buttons, the shared form
  fields, the phone card grid, the native disclosures, the billing empty rows,
  the 25 operator routes with zero 390px overflow, the one-row scrollable top
  navigation, the sticky first column, and the 16-source table guard, with the
  54-entry manifest and 52-variable vocabulary unchanged.
- `plans/closure/on-prem-user-access/025-status.md:13` closes
  on-prem-user-access M025 at `7cfe998c` and names Dashboard M016 closed at
  `b4c0eeba`; it records the admin `/account` page in the console shell,
  the shared form fields, the visible `Use at least 12 characters.` rule tied
  to `new_password`, the 44px buttons, no confirmation field, and the
  unchanged public-member, non-admin, and on-prem-user-access M024 behavior,
  with browser measurement at 390x844 and 1280x800 showing zero overflow,
  unclipped labels, aligned fields, and 44px buttons.
- The implementation plans remain at their terminal `implemented` status
  (`plans/implementation/public-production/012-public-presentation-milestone-closure.md:3`);
  no closed disposition was moved back and no historical closure record was
  edited. All four records' dependencies close before the dependent record was
  written, and each dependent record names its baseline.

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
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_auth -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_headless_admin -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test account_attestation -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::auth::tests::the_admin_account_page_adopts_the_console_shell -- --test-threads=1
uv run pytest tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_theme.py tests/tooling/test_public_site_appearance.py tests/tooling/test_public_site_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_model_pages.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_pricing.py tests/tooling/test_member_request_log.py tests/tooling/test_member_client_configuration.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/test_dashboard_parity_modules.py tests/tooling/test_dashboard_parity_projection.py tests/tooling/test_dashboard_parity_defaults.py tests/tooling/test_dashboard_parity_on_prem.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_page_validators.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/test_plan_status_consistency.py tests/tooling/test_milestone_identifiers.py tests/tooling/test_closure_record_citations.py -q --tb=short --maxfail=1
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
  `test result: ok`; 2,199 passed, 0 failed, 0 ignored in the recorded
  run.
- Focused targets: `--lib dashboard` 79 passed (591 filtered);
  `dashboard_filters` 6; `dashboard_public_model_page` 2;
  `build_manifest` 4; `public_site` 74; `on_prem_sessions` 17;
  `server_auth` 2; `on_prem_headless_admin` 2; `account_attestation` 14;
  `public_member_surface` 19; `on_prem_admin_ui` 25 in the isolated run;
  and the other public-site focused targets recorded in the Public deployment
  M061 and Public deployment M062 records (`public_site_models` 26,
  `public_site_model_pages` 1, `public_site_stats_leaderboard` 5,
  `public_site_stats_window` 5, `public_site_stats_period` 9,
  `public_site_stats_interaction` 9, `public_site_benchmarks` 3,
  `public_site_content` 17, `public_site_markdown_pages` 12,
  `public_registration` 17) — all with 0 failed.
- Deliberate-revert demonstrations actually run: reverting the registration
  table at `rust/src/server/dashboard/admin.rs:2187` to the raw table failed
  `every_emitted_table_sits_in_a_scroll_region` at
  `rust/src/server/dashboard/tests.rs:1794`; removing `scrollbar-width:thin`
  failed `tests/tooling/test_public_site_member_surface.py:167`; changing the
  administrator account branch to `session_document` failed
  `server::auth::tests::the_admin_account_page_adopts_the_console_shell` at
  `rust/src/server/auth.rs:1099`. Each file was restored with `git checkout`
  and the tree was clean.
- Public/member presentation tooling group (12 files): 101 passed, 0 failed.
- Dashboard parity tooling group (4 files): 45 passed, 0 failed.
- On-prem account guard group (3 files): 26 passed, 0 failed.
- Closure tooling group (3 files): 33 passed, 0 failed.
- `ruff format --check` reported 123 files already formatted; `ruff check`
  reported all checks passed; `pyright scripts/` reported 0 errors; the full
  tooling suite passed 626 tests with 1 skipped; `validate_release_docs.py`
  reported status pass over 7 documents; `git diff --check` exited 0.
- Browser measurements are the ones recorded in the four closure records at the
  unchanged code baseline `6c385b86`: Public deployment M061 over 32 records
  across eight public routes at four viewports with zero page overflow;
  Public deployment M062 over eight member routes at two viewports for both members
  with zero overflow; Dashboard M016 over 25 operator routes at 390x844 with
  zero overflow, 44px buttons, and 24 navigation links at 1280x800; and
  on-prem-user-access M025 on the admin `/account` page at 390x844 and
  1280x800 with zero overflow, unclipped labels, aligned fields, 44px buttons,
  the visible rule, and no confirmation field.
- Planning-state evidence: the diff from `6c385b86` to the closure commits
  touches only planning documents (`plans/closure/`, `plans/subsystems/`,
  `plans/registry.md`, and the M012 plan), and no production code, script, or
  test file changed after `6c385b86`.

## 5. Invariant review

- The four closure records follow the closure template: one `Status:` line,
  ordered sections 1 through 12, no `Class:` line, section-2 results drawn
  from `pass`, `fail`, `partial`, or `not run`, section-10 severities
  drawn from `critical`, `high`, `medium`, or `low`, only
  repository-resolvable citations, no unresolved high or critical finding, and
  no open corrective plan.
- Closure order holds: Public deployment M064 and Public deployment M065 closed
  before Public deployment M061, Public deployment M061 closed before
  Public deployment M062, Dashboard M017 closed before Dashboard M016, and Dashboard
  M016 closed before on-prem-user-access M025. Each dependent record names its
  dependency closure baseline, and no milestone was closed over an open
  dependency.
- No production code changed after `6c385b86`; the M012 closure commit, like
  the four closure commits before it, edits only planning documents. No
  stylesheet, renderer, route, query parameter, field, schema, migration,
  configuration leaf, dependency, palette, or asset changed, and no generated
  source or test oracle moved.
- The presentation invariants recorded in the four closure records stay intact:
  the public palette digest and 52-variable vocabulary, the 54-entry console
  asset manifest and its CSS hash, the 16-source dashboard table guard, the
  public-deployment M060 validator/acquisition/304 matrix, the member
  disclosure boundary and cursor paging, and on-prem-user-access M024's CSRF,
  account-scoped throttle, no-store sign-in, landing, and redirect behavior.
- No historical closure record was rewritten: the four records and this record
  are new files, and the roadmap and registry edits update only the current
  control surface. The roadmap headers for dashboard and on-prem-user-access
  read `closed`; the public-deployment and public-production roadmaps remain
  `active` for their open work.
- No secret, credential, session cookie, prompt, or raw body appears in the new
  closure records or in this record.

## 6. Failure and recovery review

- This milestone has no runtime state, lock, migration, or service behavior. A
  failed closure check would have registered a corrective plan under the owning
  subsystem and left the milestone open rather than patching code, a stylesheet,
  or a guard in the closure sweep.
- Each closure group landed atomically as one commit containing its record, plan
  status when applicable, roadmap update, and registry update; the repository
  passed the closure tooling checks before each commit, so no partial closure
  state was left behind.
- Restart loses nothing because the deliverable is committed planning
  documentation. A canceled verification run leaves the working tree unchanged
  except for uncommitted documentation that can be regenerated from the record.
- No guard or check was weakened to make closure pass. The two findings
  recorded in the four records (measurement limits and non-isolated fixture
  order) are recorded as low, with required actions that name no code change.

## 7. Migration and compatibility review

No database migration, schema change, configuration leaf, route change, query
change, dependency change, or stored value change. This milestone adds four
closure records and this closure record, flips `plans/implementation/public-production/012-public-presentation-milestone-closure.md`
from `ready` to `implemented`, flips the dashboard-roadmap and
on-prem-user-access-roadmap headers to `closed`, and updates the section 12
rows and `plans/registry.md` rows to `closed` or closed-through wording.
The public-deployment roadmap and public-production roadmap remain `active`; the
Public deployment M008 blocked row and Public deployment M010 conditionally
closed row remain unchanged, and public-production M009 remains blocked.
Rollback is a documents-only revert of the closure commits; no stored state,
migration, or operator action is required.

## 8. Security review

- No endpoint, authority, credential path, or caller-controlled input changed;
  the closure records describe existing presentation and session behavior, and
  no source file in `rust/` or `scripts/` was edited.
- The records contain only page geometry, resolved labels, stylesheet names,
  field names, route paths, and test outcomes; no session cookie, password,
  token, prompt, raw body, or other secret is recorded.
- No public content security policy, public route, member gate, or
  on-prem-user-access M024 CSRF/throttle/no-store/landing/redirect behavior
  changed; the four records confirm those protections are unchanged.
- No new script, font, third-party asset, palette colour, or dependency appears;
  the console's single deferred dashboard script and the public surfaces' strict
  content security policy remain as their owning milestones recorded them.
- No requirement row claims more than its evidence proves: the browser
  measurement viewports, the fixture and theme used, and the deliberate-revert
  demonstrations actually run are stated explicitly.

## 9. Documentation and operations

- `plans/closure/public-production/012-status.md`, the four closure records,
  `plans/subsystems/public-production-roadmap.md:749`,
  `plans/subsystems/dashboard-roadmap.md:624`,
  `plans/subsystems/on-prem-user-access-roadmap.md:421`, and
  `plans/registry.md:706` record the closure and the remaining open work.
- The source implementation plan
  `plans/implementation/public-production/012-public-presentation-milestone-closure.md:3`
  is at its terminal `implemented` status; the four implementation plans
  remain at their terminal status, and no historical record changed.
- No operator command, configuration leaf, or runbook changed. The visible
  effect is that the public, member, operator console, and operator account
  presentation fixes are recorded as closed with reproducible evidence, while
  public-production M009 remains blocked on representative hardware and Public
  deployment M008 remains blocked on representative hardware and conditionally
  closed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The browser measurements are the ones recorded in the four closure records at code baseline `6c385b86`; this closure sweep did not repeat every browser measurement, and on-prem-user-access M025's browser pass covered `/account` while the unchanged public-member password page was checked by rendered and tooling tests only. | No claim is made for 768/1024, real devices, non-default theme contrast, or performance beyond the recorded viewport and route sets. | None for this milestone; each record's section 4 states its measurement set. |
| low | A fresh deliberate-revert demonstration was run for the on-prem-user-access M025 admin shell, while Public deployment M061, Public deployment M062, and Dashboard M016 rely on their guard tests and the recorded reverts for Dashboard M017 and Public deployment M065. | No new guard-sensitivity measurement is claimed for those three beyond the recorded reverts and the guard tests. | None for this milestone; the executed reverts are stated in section 4. |
| low | The non-isolated focused `on_prem_admin_ui` run reported one shared-fixture failure before the isolated serial workspace run passed all 25 tests. | No claim is made that the route-level test is order-independent outside an isolated runtime directory. | None for this milestone; the isolated serial workspace run is the recorded evidence. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 012 is closed. The four presentation corrective milestones are
closed through their records in dependency order, and their roadmap headers,
section 12 rows, and registry rows agree. The public-deployment roadmap remains
active for its blocked Public deployment M008 and conditionally closed Public
deployment M010; the dashboard and on-prem-user-access roadmaps are closed; and
the public-production roadmap remains active for M001–M011 with public-production
M009 blocked. No successor milestone is registered for this closure.

## 12. Registry updates

`plans/registry.md`, `plans/subsystems/public-production-roadmap.md`,
`plans/implementation/public-production/012-public-presentation-milestone-closure.md`,
and this record are updated in the same commit: the implementation plan reads
`implemented`; the public-production roadmap section 12 row reads `closed`
with this record and a dash blocker; the roadmap body states the closure and
keeps the public-production roadmap `active`; the registry's active
public-production roadmap row keeps `active` and its milestone cell reads
`public-production M012 closed`; the dependency-ready public-production M012
row stays `implemented` with a closed-through note; and the recently-closed
table gains the Public production M012 row. No historical closure record is
rewritten.
