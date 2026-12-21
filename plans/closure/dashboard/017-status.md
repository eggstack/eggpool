# Dashboard Milestone 017 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/dashboard/017-operator-registration-table-scroll-region-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/dashboard-roadmap.md#milestone-17--operator-registration-table-scroll-region-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`).

Implementation commits or pull requests:

- `922c5fd6` — registered Dashboard M017 as the corrective for the one unwrapped table the Dashboard M016 markup guard missed.
- `0ec511a4` — wraps the `/admin/registration` summary table in the shared `.table-scroll` region through `DASHBOARD_TABLE_OPEN`, extends `every_emitted_table_sits_in_a_scroll_region` to raw `<table` openings, adds the rendered registration assertion and the guard's negative regression, and updates the dashboard architecture note.

## 1. Executive finding

Milestone 017 is closed. Dashboard M016's every-table rule was implemented and its
16-source guard scanned the shared opening markers, but the `/admin/registration`
handler emitted a raw `<table class="data"><tbody>` inside its body format string.
The class guard accepted that literal because it unescapes to
`DASHBOARD_TABLE_OPEN`, while the wrapper guard looked only for the
`{DASHBOARD_TABLE_OPEN}` marker, so one operator table rendered with no
`.table-scroll` region and the route's table could overflow a 390px viewport
without a region.

The handler now opens the table through `DASHBOARD_TABLE_OPEN` inside
`<div class="table-scroll" tabindex="0" role="region" aria-label="Self-service registration">`
and closes the wrapper after `</table>`. The four rows, labels, values, form
action, CSRF field, and Save button are unchanged. The guard now scans every
`<table` opening in all 16 markup sources, not only the shared-opening markers,
and its negative regression rejects a bare raw table while accepting a raw table
already inside its own scroll region. No stylesheet, asset manifest, palette,
schema, route, field, or dependency changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `/admin/registration` renders its four-row table inside `.table-scroll` with a scrollable-region tabindex, role, label, and the shared table class | rust/src/server/dashboard/admin.rs:2187, rust/tests/public_registration.rs:1070 | pass | The wrapper is emitted around `DASHBOARD_TABLE_OPEN` and closed with `</tbody></table></div>`. |
| The four rows, values, form action, CSRF input, and Save button remain unchanged | rust/tests/public_registration.rs:1072-1075 | pass | The rendered route asserts one table, four `<tr>` rows, `action="/admin/registration"`, the `csrf` field, and the Save button. |
| The 16-source markup guard checks every raw `<table` opening as well as the shared-opening markers | rust/src/server/dashboard/tests.rs:954, rust/src/server/dashboard/tests.rs:1728, rust/src/server/dashboard/tests.rs:1786 | pass | `table_scroll_violation` checks each raw opening against a bounded preceding window, accepts `table-scroll` or `scroll_table(`, and requires an inline region to close with `</table></div>`. |
| The guard fails on a deliberate raw table and accepts a wrapped raw table | rust/src/server/dashboard/tests.rs:1825 | pass | The negative regression proves both directions; a temporary revert of the handler to the raw table failed `every_emitted_table_sits_in_a_scroll_region` at rust/src/server/dashboard/tests.rs:1794 and was restored. |
| The console stylesheet, 54-entry asset manifest, palette, 52-variable theme table, and every other route remain unchanged | rust/assets/dashboard/manifest.json:1, rust/src/server/dashboard/tests.rs:927, rust/src/server/dashboard/tests.rs:1195 | pass | The manifest test passes over the 54 assets, the theme-variable test pins 52 raw variables, and the implementation commit changes no dashboard CSS, manifest, scroll wrapper, or other route renderer. |
| Focused dashboard tests pass | rust/src/server/dashboard/tests.rs:1786 | pass | `--lib dashboard` passed 79 tests (591 filtered); `dashboard_filters` 6, `dashboard_public_model_page` 2, and `build_manifest` 4 passed. |
| Browser measurement at 390x844 and 1280x800 records zero overflow, one table, zero unwrapped tables, and four rows | rust/src/server/dashboard/admin.rs:2187 | pass | At 390x844: overflow 0, scrollWidth 372, scrollHeight 986, tableCount 1, unwrapped 0, rows 4, wrapper cw/sw 348/348, overflowX 0. At 1280x800: overflow 0, tableCount 1, unwrapped 0, wrapper class `table-scroll` with tabindex 0 and the region role/label, Save 44px. |
| The full default/no-default check, strict Clippy, serial workspace suite, tooling suite, and documentation validation pass | rust/tests/build_manifest.rs:1 | pass | All commands are listed in section 4 and exited 0; the complete serial workspace run reported 137 test binaries and 2,199 passed tests with 0 failed. |

## 3. Production implementation evidence

- `rust/src/server/dashboard/admin.rs:2187` now emits
  `<div class="table-scroll" tabindex="0" role="region" aria-label="Self-service registration">{DASHBOARD_TABLE_OPEN}<tbody>`
  in the `registration_page` body format string, and closes the region with
  `</tbody></table></div>` before the verification-policy section. The four
  rows at `rust/src/server/dashboard/admin.rs:2189-2192` carry the effective
  verification, the configured baseline, the mail summary, and the pending
  registration count, unchanged.
- `rust/src/server/dashboard/tests.rs:1728` owns the
  `table_scroll_violation` helper. It finds each raw `<table` opening,
  requires `table-scroll` or `scroll_table(` within a 200-character
  preceding window, and requires an inline region to close as
  `</table></div>`. `every_emitted_table_sits_in_a_scroll_region` at
  `rust/src/server/dashboard/tests.rs:1786` runs that helper over every one of
  the 16 `DASHBOARD_MARKUP_SOURCES` at
  `rust/src/server/dashboard/tests.rs:954`, then keeps the shared-opening
  marker check. The earlier class guard
  `every_emitted_table_carries_the_table_class` at
  `rust/src/server/dashboard/tests.rs:1168` is unchanged.
- `the_scroll_region_guard_rejects_a_bare_raw_table` at
  `rust/src/server/dashboard/tests.rs:1825` feeds the helper a bare raw
  table and a wrapped raw table and asserts rejection and acceptance.
- `rust/tests/public_registration.rs:1067` now asserts the rendered
  `/admin/registration` body has one table, the exact scroll-region opening,
  four rows, the form action, the CSRF field, and the Save button.
- No stylesheet, asset, manifest, palette, schema, route, field name, form
  action, or dependency changed. `rust/assets/dashboard/manifest.json:1` and
  the 52-variable pin at `rust/src/server/dashboard/tests.rs:1195` pass
  unchanged; `architecture/deep-dive-dashboard.md:340-343` now states the
  every-table rule including the registration summary and the raw-opening scan.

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
cargo test --manifest-path rust/Cargo.toml --lib server::dashboard::tests::every_emitted_table_sits_in_a_scroll_region -- --test-threads=1
uv run pytest tests/tooling/test_dashboard_parity_modules.py tests/tooling/test_dashboard_parity_projection.py tests/tooling/test_dashboard_parity_defaults.py tests/tooling/test_dashboard_parity_on_prem.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt ... --check`: exit 0.
- `cargo clippy` default and no-default: exit 0 in both profiles; `cargo check --no-default-features`: exit 0.
- Full isolated serial workspace suite: 137 test binaries reported `test result: ok`; 2,199 passed, 0 failed.
- `--lib dashboard`: 79 passed, 0 failed (591 filtered).
- `dashboard_filters`: 6 passed; `dashboard_public_model_page`: 2 passed; `build_manifest`: 4 passed.
- `public_registration`: 17 passed, 0 failed.
- Deliberate-revert demonstration: reverting the handler at `rust/src/server/dashboard/admin.rs:2187` to the raw table made `every_emitted_table_sits_in_a_scroll_region` fail at `rust/src/server/dashboard/tests.rs:1794` with `a table is opened outside a .table-scroll wrapper`; the file was restored from `git checkout -- rust/src/server/dashboard/admin.rs` and the tree was clean.
- Focused dashboard parity tooling group: 45 passed, 0 failed.
- Full tooling suite: 626 passed, 1 skipped in 134.24s.
- `validate_release_docs.py`: status pass over 7 documents.
- `git diff --check`: exit 0.

## 5. Invariant review

- Every emitted dashboard table carries `table.data` and sits inside a
  `.table-scroll` region: the helper at
  `rust/src/server/dashboard/tests.rs:1728` scans all raw openings, the guard
  at `rust/src/server/dashboard/tests.rs:1786` scans all 16 sources, and the
  negative regression proves a bare raw table is rejected.
- The registration table's four rows, labels, values, form, action, CSRF input,
  and Save button are unchanged; `rust/tests/public_registration.rs:1072-1075`
  pins them.
- No console stylesheet, asset manifest entry, palette colour, font, script,
  or public-surface byte changed; the 54-asset manifest and 52-variable pin
  pass at `rust/src/server/dashboard/tests.rs:927` and
  `rust/src/server/dashboard/tests.rs:1195`.
- Dashboard M016's other presentation and accessibility rules stay in place; this
  milestone edits no rule, renderer, class name, route, or data.
- The full default/no-default matrix and strict Clippy in both profiles pass.

## 6. Failure and recovery review

- Rendering failure keeps the route's existing error behavior; the wrapper is
  a constant string and never drops a row or value.
- The markup guard is a compile-time source scan; it adds no request state,
  cache, migration, or persistence.
- No lock is held across rendering; restart loses nothing because only the
  source string changes.
- A malformed registration snapshot still follows the route's existing display
  fallback; this milestone adds no parser and no new validation.

## 7. Migration and compatibility review

No database migration, schema change, configuration leaf, route change, query
change, dependency change, response field change, asset change, or palette
change. The table's four rows, labels, values, form field names, action, CSRF
input, and status codes are unchanged. The console stylesheet already defines
`.table-scroll`, so no asset byte moves and the 54-entry manifest hash is
unchanged. The new wrapper adds no query parameter and no caller-controlled
value.

## 8. Security review

- The wrapper label is a compile-time constant and carries no request-derived
  value. The region role and tabindex are static markup.
- The route's authentication, CSRF validation, form action, and status codes are
  untouched; no new public surface or authority path appears.
- The rendered registration summary still shows only the configured baseline,
  effective verification, mail summary, and pending count; no credential, email
  address, token, prompt, or raw body entered the wrapper, evidence, or this
  record.
- No secret, session cookie, or passphrase appears in the closure evidence.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:340-343` states that every emitted
  dashboard table, including the `/admin/registration` summary, opens through
  the shared constant inside a `.table-scroll` region or through
  `scroll_table`, and that the guard scans all 16 sources for raw openings.
- `plans/implementation/dashboard/017-operator-registration-table-scroll-region-corrective.md`,
  the dashboard roadmap section 12 row, and `plans/registry.md` are updated in
  the same commit as this record.
- No operator command or configuration leaf was added; the change is transparent
  to an operator except that the registration table now scrolls in its region.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The browser measurement covers 390x844 and 1280x800 on the local fixture at the reviewed tree only. | No claim is made for 768/1024, real devices, contrast, or performance. | None for this milestone; the plan's measurement set is the one recorded in section 4. |
| low | The wrapper guard is a source-string scan and exempts only the two shared-constant declaration sites in `rust/src/server/dashboard/render/layout.rs`. | A table assembled dynamically at runtime would not be seen by the scan. | None for this milestone; every dashboard renderer is a static server-rendered string and the existing class guard covers the shared opening constants. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 017 is closed. The unwrapped `/admin/registration` table is gone,
the 16-source markup guard checks raw openings as well as the shared markers,
and the rendered and browser evidence passes. Dashboard M016's remaining closure
prerequisite is satisfied; its own closure record follows this one and names
this milestone's closure baseline. The dashboard roadmap stays active until
Dashboard M016 closes.

## 12. Registry updates

`plans/registry.md`, the dashboard roadmap, this record, and the implementation
plan are updated in the same commit: the dependency-ready Dashboard M017 row
reads `implemented` with a closed-through note; the dashboard roadmap section 12
row reads `closed` with this record and a dash blocker; the registry's active
dashboard roadmap row records the M017 closure; the recently-closed table gains
the Dashboard M017 row; and the roadmap body's milestone text states the
corrective and its closed state. No historical closure record is rewritten.
