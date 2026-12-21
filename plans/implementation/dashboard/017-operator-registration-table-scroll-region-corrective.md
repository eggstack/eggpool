# Dashboard Milestone 17 — Operator registration table scroll-region corrective

Status: implemented

Repository baseline: `7d55460e` (branch `feat-auto-20261217-281a7a49`), schema head v88.

Source roadmap:

- `plans/subsystems/dashboard-roadmap.md#milestone-17--operator-registration-table-scroll-region-corrective`
- `plans/subsystems/dashboard-roadmap.md#4-current-state`

Corrective authority:

- Corrective over Dashboard M016 (`plans/implementation/dashboard/016-operator-surface-presentation-and-accessibility-corrective.md`). M016's accepted scope and implementation remain as written; this milestone closes one acceptance gap the M012 closure measurement found in the 16-source markup guard and the `/admin/registration` renderer.
- M012 (`plans/implementation/public-production/012-public-presentation-milestone-closure.md`) is closure-only and stops on an unmet acceptance criterion; it records the finding and registers this corrective instead of patching the renderer or the guard during its closure sweep.
- The source browser measurement is the M012 closure sweep under `/tmp/eggpool-m012/evidence-console-390.json` (external, uncommitted). It records `/admin/registration` at 390x844 with `tableCount: 1`, `unwrapped: 1`, and `tableSample[0].wrapped: false`.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — response truthfulness and operator/tenant boundaries.
- `plans/000-long-term-specification.md#5-performance-posture` — no unmeasured performance, capacity, or throughput claim.
- `plans/000-long-term-specification.md#6-non-goals` — no new frontend framework, script program, or replacement storage architecture.

Applicable ADRs:

- `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md` — the console theme system is shared; the console projection must not change the public palette output.
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — the public palette and type system stay unchanged.
- `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` — the console's cache-read share and labels are untouched.
- No new ADR: the correction wraps an existing table in the existing scroll-region markup and strengthens an existing source guard.

Primary class: polish

## 1. Objective

Wrap the `/admin/registration` summary table in the shared `.table-scroll` region and open it through the shared `DASHBOARD_TABLE_OPEN` constant, and strengthen `every_emitted_table_sits_in_a_scroll_region` so every `<table` opening tag in the 16 dashboard markup sources — raw string literals included, not only the shared-opening markers — must sit in a scroll region or be handed to `scroll_table`. No field, row, value, form name, action, route, status code, stored state, schema, configuration leaf, asset, palette, or script changes.

## 2. Why this milestone is ready

Dashboard M016 is implemented at commit `c6b9adfc` and its acceptance criterion `every emitted table carries table.data inside .table-scroll; the extended markup guard scans all 16 sources and fails on a deliberate regression` is not yet met for one route. M012's closure sweep measured the current tree and found the gap; M012 is closure-only, so it stops and registers this corrective. The table opening constant, the `table-scroll` CSS, the scroll helper, and the 16-source guard all already exist. No dependency and no new decision record is required.

## 3. Current implementation evidence

- `rust/src/server/dashboard/admin.rs:2187` emits the self-service registration summary as a raw `<table class=\"data\"><tbody>` inside the `format!` body of the `/admin/registration` handler, with no `.table-scroll` wrapper; the four `<tr>` rows are at `:2188-2192`.
- `rust/src/server/dashboard/render/layout.rs:8-10` owns the only shared openings, `DASHBOARD_TABLE_OPEN` and `DASHBOARD_TABLE_OPEN_COMPACT`.
- `rust/src/server/dashboard/render/admin.rs:796-801` owns `scroll_table`, which supplies the wrapper for tables that use the helper; `admin.rs:921` and `:1024` wrap their tables inline.
- `rust/src/server/dashboard/tests.rs:954-971` lists the 16 `DASHBOARD_MARKUP_SOURCES` including `admin.rs`.
- `rust/src/server/dashboard/tests.rs:1730-1763` scans only `{DASHBOARD_TABLE_OPEN}` and `{DASHBOARD_TABLE_OPEN_COMPACT}` markers, so a raw `<table` literal escapes the wrapper assertion; `tests.rs:1168-1192` checks every `<table` opening tag carries the shared class and passes because the raw literal unescapes to `DASHBOARD_TABLE_OPEN`.

## 4. Invariants that must not regress

- Every emitted table carries `table.data` and sits inside a `.table-scroll` region; the 16-source guard scans every one of the 16 sources and fails on a deliberate raw table or a missing wrapper.
- Every existing table's rows, captions, headers, actions, and wrapper labels stay byte-identical apart from the corrected registration wrapper.
- No published field name or shape, response body data, database schema, stored value, migration, configuration leaf, route, query parameter, form action, CSRF input, status code, redirect, or dependency changes.
- No console stylesheet, asset manifest entry, palette colour, font, script, or public-surface byte changes; the 54-entry manifest and the 52-variable theme table stay as M016 left them.
- M016's themed buttons, contrast projection, two-column cards, disclosures, billing empty states, one-row navigation, sticky first column, removed scanline and watermark, and narrow `dashboard_standalone_page` exposure stay intact.
- M014's accessibility markup, class names, skip link, live regions, and chart contract stay intact.

## 5. Scope

### In scope

- Normalize the `/admin/registration` table opening to the shared `DASHBOARD_TABLE_OPEN` constant and wrap the table in `<div class="table-scroll" tabindex="0" role="region" aria-label="Self-service registration">`.
- Extend the 16-source markup guard to check wrapper coverage for raw `<table` openings as well as the shared-opening markers, while exempting only the two shared-constant declarations in `render/layout.rs`.
- A focused rendered test that asserts the registration page body carries the wrapper around its four rows, and a deliberate-revert guard demonstration.
- Current browser re-measurement of `/admin/registration` at 390x844 and 1280x800.

### Explicitly out of scope

- Any stylesheet or theme edit, asset change, new palette colour, script, font, or third-party asset.
- Any other route's renderer, table, column, form field, action, status code, or redirect.
- Any schema, migration, configuration leaf, dependency, or stored value.
- Closing M016 inside this milestone; M016 closes through its own closure record after this corrective lands.

## 6. Required production changes

- `rust/src/server/dashboard/admin.rs`: replace the raw `<table class=\"data\"><tbody>` with `<div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Self-service registration\">{DASHBOARD_TABLE_OPEN}<tbody>` in the registration body format string, and close the wrapper with `</tbody></table></div>`. Keep the four rows, labels, values, form, CSRF input, and action unchanged.
- `rust/src/server/dashboard/tests.rs`: extend `every_emitted_table_sits_in_a_scroll_region` to scan every `<table` opening in `DASHBOARD_MARKUP_SOURCES`; skip only the two shared-constant declaration sites in `render/layout.rs`; require every other raw opening or marker to have `table-scroll` or `scroll_table(` within a bounded preceding window; and require a raw table opened in its own scroll region to close with `</table></div>`.
- Add a focused rendered test of the registration page asserting the wrapper, `tabindex="0"`, the region role and label, the four rows, and the table class.

## 7. Ordered work packages

### Work package A — Wrap the registration table

Intent: restore the shared scroll region on the one unwrapped table.

Required changes:

- In `rust/src/server/dashboard/admin.rs`, emit the table through `DASHBOARD_TABLE_OPEN` inside the `.table-scroll` region and close the region after `</table>`; keep every row and value as written.

Acceptance evidence: the rendered `/admin/registration` body contains the scroll region wrapping the four-row table; the source no longer emits a raw `<table` literal outside the shared constants; the route still renders with the same values, form action, CSRF field, and Save button.

### Work package B — Strengthen the markup guard and add rendered coverage

Intent: make the wrapper rule fail on a deliberate regression for every source, not only marker users.

Required changes:

- Extend `every_emitted_table_sits_in_a_scroll_region` in `rust/src/server/dashboard/tests.rs` to check raw `<table` openings; exempt only the shared-constant declarations in `render/layout.rs`.
- Add a focused rendered test of the registration table wrapper.
- Demonstrate the guard failure by temporarily restoring the raw table, then restore the fix.

Acceptance evidence: the extended guard passes on the tree and fails on a deliberate raw table; the focused test passes; `cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1` passes.

### Work package C — Browser re-measurement and documentation

Intent: confirm the operator-visible result through the approved browser tool.

Required changes:

- Measure `/admin/registration` at 390x844 and 1280x800 through the in-app Browser wrapper: overflow, table count, wrapped count, wrapper geometry, row count, button sizes, and page height.
- Confirm `architecture/deep-dive-dashboard.md` states the every-table rule accurately; update only that sentence if it is missing the raw-opening case.

Acceptance evidence: both viewports report `tableCount 1`, `unwrapped 0`, zero overflow, and the four rows; the architecture text states the scroll-region rule for every emitted table.

## 8. Failure, cancellation, restart, contention semantics

- Rendering failure keeps the route's existing error behavior; a failed wrapper change never drops a row or a value.
- The markup guard is a compile-time source scan; no request state, cache, migration, or persistence is added.
- No lock is held across rendering; restart loses nothing because only the source string changes.

## 9. Compatibility and migration

No database migration, schema change, configuration leaf, route change, query change, dependency change, response field change, asset change, or palette change. The table's rows, labels, values, form field names, action, CSRF input, and status codes are unchanged. The console stylesheet already defines `.table-scroll`, so no asset byte moves and the 54-entry manifest hash is unchanged.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test dashboard_public_model_page -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1`
- The focused rendered registration-wrapper test and the extended 16-source guard.
- `uv run pytest tests/tooling/test_dashboard_parity_modules.py tests/tooling/test_dashboard_parity_projection.py tests/tooling/test_dashboard_parity_defaults.py tests/tooling/test_dashboard_parity_on_prem.py -q --tb=short --maxfail=1`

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

## 12. Documentation updates

- `architecture/deep-dive-dashboard.md` — state that every emitted dashboard table, including the registration summary, opens through the shared table constant inside a `.table-scroll` region and that the source guard scans all 16 markup sources for both raw and shared openings.
- `plans/subsystems/dashboard-roadmap.md` and `plans/registry.md` — milestone row, status, and closure state.

## 13. Acceptance criteria

- `/admin/registration` renders its four-row summary table inside `.table-scroll` with `tabindex="0"`, the region role, and the table class; its rows, values, form, action, and Save button are unchanged.
- The 16-source markup guard checks every `<table` opening tag and fails on a deliberate raw table or missing wrapper; the focused rendered test passes.
- The console stylesheet, 54-entry asset manifest, palette digest, 52-variable theme table, and every other route remain unchanged.
- The focused dashboard tests, the dashboard parity guards, the full serial workspace suite, strict Clippy in both profiles, and the no-default check pass.
- Browser measurement at 390x844 and 1280x800 records zero overflow and zero unwrapped tables on `/admin/registration`.

## 14. Stop conditions

Stop and report rather than improvise when:

- a fix would change a row, value, form field name, action, CSRF input, status code, redirect, route, or query;
- a fix would require a stylesheet, asset, palette, font, script, or third-party asset change;
- the guard change would need to weaken or skip an existing assertion, or exempt a source other than the two shared-constant declarations;
- the browser measurement cannot be performed: do not claim the wrapped geometry, overflow, or row count, and record the unverified item instead.

## 15. Closure evidence required

- Rendered markup capture of `/admin/registration` showing the wrapper, the four rows, the form, and the CSRF field.
- Browser measurements at 390x844 and 1280x800: zero document overflow, one table, zero unwrapped tables, wrapper geometry, and page height.
- Focused Rust test and extended guard results, including a deliberate-revert guard demonstration.
- Tooling guard results and confirmation that the asset manifest, palette, and other routes are unchanged.
- Documentation update with references; no closure record is edited.

## 16. Handoff notes

- `rust/src/server/dashboard/admin.rs` is in `DASHBOARD_MARKUP_SOURCES`; its other tables at `:921` and `:1024` already wrap inline. Keep the new wrapper label descriptive and secret-free.
- The class guard already accepts the raw literal; the gap is only the wrapper scan. Do not delete or weaken `every_emitted_table_carries_the_table_class`.
- The dashboard M016 closure record is written only after this corrective closes; name this milestone's closure baseline in it.
- Run Rust tests serially (`--test-threads=1`); do not stage, commit, or push unless the task asks; do not edit any closure record.
