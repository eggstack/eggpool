# Public Deployment Milestone 65 — Member-shell scroll-gutter corrective

Status: implemented

Repository baseline: `0ec511a44bedb666971f10032990305ab6a55d1d` (branch `feat-auto-20261217-281a7a49`).

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-65--member-shell-scroll-gutter-corrective`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state`

Corrective authority:

- Corrective over Public deployment M061 (`plans/implementation/public-deployment/061-public-surface-presentation-corrective.md`). M061's accepted scope and implementation remain as written; this milestone closes the remaining classic-scrollbar measurement gap in its compact member-shell acceptance criterion.
- M012 (`plans/implementation/public-production/012-public-presentation-milestone-closure.md`) is closure-only and stops on an unmet acceptance criterion; it records the finding and registers this corrective instead of editing the public stylesheet during its closure sweep.
- The source browser measurement is the M012 closure sweep against the local fixture instance at 390x844. The in-app Browser measured the member landing header plus navigation at 229.65px because each horizontally scrolling `.site-nav` row carried a 24px classic scrollbar gutter; the earlier audit's overlay-scrollbar basis measured 182.33px. Both measurements are external, uncommitted evidence.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 13 (profile separation/public disclosure) and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — no unmeasured capacity, performance, or throughput claim.
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven panels, new framework, or replacement storage architecture.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — public information experience, the script-free public surface, and the public content security policy.
- Accepted: `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — the public palette and type system stay unchanged.
- Accepted: `plans/adrs/ADR-0026-precision-public-surface.md` — precision public surface and reading rhythm.
- No new ADR: the correction keeps the existing horizontal scroll, the 44px destination targets, the projected palette roles, and the script-free surface; it only changes the scrollbar gutter width.

Primary class: polish

## 1. Objective

Keep every member-shell navigation destination horizontally scrollable and at least 44px high while preventing a classic scrollbar gutter from adding 48px to the header-plus-navigation height at 390x844, so the measured member shell stays within M061's 220px criterion on both overlay-scrollbar and classic-scrollbar hosts.

## 2. Why this milestone is ready

Public deployment M061 is implemented at commit `c6b9adfc`; its acceptance criterion `the member landing header plus navigation occupies no more than 220px of the first 844px at 390; navigation remains scrollable` fails only when the host renders classic scrollbars. The existing `.site-nav` rule already owns both the public and member rows through `overflow-x:auto`, and the tooling guard already reads that rule. M012 is closure-only, so it records the finding and registers this corrective. No dependency and no new decision record is required.

## 3. Current implementation evidence

- `rust/src/public_site.rs:120-121` gives `.site-nav` `overflow-x:auto`, so a wide row scrolls on a narrow viewport.
- `rust/src/public_site.rs:122-126` keeps each destination at `min-height:44px` and `flex:0 0 auto`; `rust/src/public_site.rs:133-134` joins the public and member rows through `.site-public-nav` and `.site-member-nav`.
- `rust/src/public_site.rs:606` is the phone-width `.site-nav` rule; it keeps the row's own spacing and does not bound the scrollbar gutter.
- `rust/src/server/member_surface.rs:911` renders the member navigation as `<nav class="site-nav site-member-nav">`; `rust/src/server/member_surface.rs:894-911` keeps all eight destinations.
- `tests/tooling/test_public_site_member_surface.py:162-177` already asserts that `.site-nav` scrolls and that the member navigation is never hidden; it does not yet pin the gutter treatment.
- The M012 closure-sweep measurement at 390x844 recorded a member shell height of 229.65px with 24px gutters on each navigation row; the same page measured 182.33px when the rows used overlay scrollbars.

## 4. Invariants that must not regress

- Horizontal navigation remains scrollable on a narrow viewport; every destination remains reachable and at least 44px high; no destination, order, label, route, or aria-label changes.
- The public still renders under its own content security policy, script-free, with no third-party asset, web font, new palette colour, or new stylesheet asset.
- The public palette derivation, every bundled theme's public palette digest, and the 52-variable vocabulary stay unchanged.
- M061's methodology headings, footer columns, comparison form, benchmark scalar, plan-limit phrase, model section order, metric strip, block-link targets, compact shell, sticky table column, and presentation revision stay in place; M060's validator/acquisition/`304`/excluded-handler matrix stays intact.
- No figure, window, query, route, form field, stored value, schema, migration, configuration leaf, or dependency changes.
- Browser evidence stays current and measured through the approved browser tool; no claim is made for widths, devices, themes, or contrast that were not measured.

## 5. Scope

### In scope

- Add a thin scrollbar gutter to `.site-nav` in `rust/src/public_site.rs` so classic scrollbars occupy less vertical space while the row remains horizontally scrollable.
- Update `PUBLIC_PRESENTATION_REVISION` to the digest the tooling guard computes after the stylesheet edit.
- Extend the member-surface tooling guard to require the thin scrollbar gutter and keep the existing horizontal-scroll and always-reachable assertions.
- Re-measure the member landing at 390x844 and 1280x800 and the public routes at 390x844, 1280x800, 1600x900, and 1920x1080; update the architecture sentence that describes the shell.
- Add this milestone's roadmap and registry rows and its closure record.

### Explicitly out of scope

- Any change to member or public content, labels, routes, forms, figures, windows, offering membership, stored data, schema, migration, configuration, dependencies, scripts, fonts, or third-party assets.
- Any change to the console stylesheet, console-only theme projection, operator pages, or the member/client-configuration behavior.
- Any change to the navigation destinations or the 44px target height.
- Closing M061 or M062 inside this milestone; M061 closes through its own closure record after this corrective lands, and M062 closes after M061.

## 6. Required production changes

- `rust/src/public_site.rs`: add `scrollbar-width:thin` to the base `.site-nav` rule; keep `overflow-x:auto`, the 44px link height, the phone rule, the edge cue, and every destination unchanged.
- `rust/src/public_site.rs`: update `PUBLIC_PRESENTATION_REVISION` to the recomputed digest over the three presentation sources.
- `tests/tooling/test_public_site_member_surface.py`: extend `test_the_member_navigation_is_reachable_on_a_phone` to require the thin gutter beside the existing horizontal-scroll assertion; add a deliberate-revert demonstration.
- `architecture/deep-dive-dashboard.md`: state that the navigation row uses a thin scrollbar gutter while remaining horizontally scrollable.

## 7. Ordered work packages

### Work package A — Apply the thin gutter

Intent: make the member shell meet the 220px bound when the host draws classic scrollbars.

Required changes:

- Add `scrollbar-width:thin` to `.site-nav`; do not hide the navigation, remove a destination, reduce a 44px target, or change the horizontal overflow.

Acceptance evidence: the member landing at 390x844 measures no more than 220px for the header plus both navigation rows and still scrolls horizontally with every destination reachable.

### Work package B — Guard, revision, and browser evidence

Intent: keep the gutter from drifting back and report the actual current geometry.

Required changes:

- Extend the member-surface tooling guard to read `.site-nav` and require both `overflow-x:auto` and `scrollbar-width:thin`; demonstrate the guard failure by temporarily removing the gutter declaration, then restore it.
- Update `PUBLIC_PRESENTATION_REVISION` and run `tests/tooling/test_public_page_validators.py`.
- Rebuild the local fixture binary, restart the fixture server, and measure the member landing at 390x844 and 1280x800 through the in-app Browser; re-measure the public routes at 390x844, 1280x800, 1600x900, and 1920x1080.
- Update the architecture sentence in `architecture/deep-dive-dashboard.md`.

Acceptance evidence: the tooling guard passes on the implementation and fails on the deliberate removal; the revision digest matches; the browser records the header-plus-navigation height, zero page overflow, scrollability, and unchanged 44px targets at the named viewports.

## 8. Failure, cancellation, restart, contention semantics

- A rendering failure keeps each page's existing fallback; the gutter declaration changes only CSS and cannot fail a read.
- A canceled render drops its string with no cleanup; no request state, cache, migration, or stored value is added.
- Restart loses nothing because the rule is a code constant; a browser that does not support `scrollbar-width` keeps the previous scrollbar and scroll behavior.
- Contention stays the existing single SQLite gate per read; no lock is held across rendering or stylesheet generation.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, route, query change, stored value, or API change. A code-only presentation change moves `PUBLIC_PRESENTATION_REVISION` so an eligible public HTML validator changes on the next request, while M060's stored-input freshness, `304` path, security headers, acquisition bounds, and excluded-handler matrix stay unchanged. The public palette digest and 52-variable vocabulary are unchanged; no public stylesheet asset is added.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1`
- `uv run pytest tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_mobile_legibility.py -q --tb=short --maxfail=1`
- Browser measurement through the approved browser tool at 390x844, 1280x800, 1600x900, and 1920x1080 on the member landing and public routes; record the header/navigation height, page overflow, scrollability, and 44px targets.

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

- `architecture/deep-dive-dashboard.md` — state that the public and member navigation rows use a thin scrollbar gutter while remaining horizontally scrollable at 44px targets.
- `plans/subsystems/public-deployment-roadmap.md` — M065 row and closure wording when the milestone closes.
- `plans/registry.md` — M065 registration and closure state.

## 13. Acceptance criteria

- On a host with classic scrollbars, the member landing header plus both navigation rows occupies no more than 220px of the first 844px at 390, while every destination remains at least 44px high and the rows remain horizontally scrollable.
- The public and member routes keep zero page-level overflow at 390x844, 1280x800, 1600x900, and 1920x1080.
- The base `.site-nav` rule keeps `overflow-x:auto` and carries `scrollbar-width:thin`; the tooling guard passes and fails on its deliberate removal.
- `PUBLIC_PRESENTATION_REVISION` matches the tooling digest; M060's validator, `304`, acquisition, and excluded-handler behavior is unchanged; the public palette digest, 52-variable vocabulary, and all assets are unchanged.
- The focused tests, tooling guards, full serial workspace suite, strict Clippy in both profiles, no-default check, and documentation validator pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- the thin gutter would require hiding the navigation, removing a destination, reducing a 44px target, or changing the horizontal-overflow rule;
- the change would require a new script, web font, third-party asset, palette colour, or public stylesheet asset;
- the change would alter a published figure, route, query, stored value, schema, migration, configuration leaf, or dependency;
- the browser measurement cannot be performed: do not claim the height, overflow, or target size.

## 15. Closure evidence required

- The base `.site-nav` rule with `overflow-x:auto` and `scrollbar-width:thin`; the existing eight member destinations and the 44px link rule.
- Focused Rust and tooling test results, including the deliberate-revert guard demonstration.
- Current browser measurements at 390x844 and 1280x800 for the member landing and at 390x844, 1280x800, 1600x900, and 1920x1080 for the public routes, recording the exact viewport, route, header/navigation height, page overflow, scrollability, and target sizes.
- The revision digest, documentation update, and unchanged palette/manifest checks.

## 16. Handoff notes

- Do not alter `render_member_navigation`, `public_navigation_row`, the eight destinations, or the 44px link rule.
- Keep the change in `rust/src/public_site.rs::SITE_CSS`; do not add a dashboard or member stylesheet.
- Update `PUBLIC_PRESENTATION_REVISION` after the stylesheet edit; the tooling guard computes the digest from `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs`.
- Do not edit any closure record; M061 and M062 close through their own records after this milestone.
- Run Rust tests serially (`--test-threads=1`); do not stage, commit, or push unless the task asks.
