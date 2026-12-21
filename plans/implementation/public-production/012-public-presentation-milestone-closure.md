# Public Production Milestone 12 — Public presentation milestone closure

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-12--public-presentation-milestone-closure`
- `plans/subsystems/public-production-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 13 (profile separation/public disclosure) and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — no unmeasured capacity/performance claim.
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven panels, new framework, or replacement storage architecture.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0002-on-prem-user-identity-and-policy-boundaries.md` — identity and policy boundaries; the member/account surfaces stay scoped to the signed-in principal.
- Accepted: `plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md` — CSRF delivery, double-submit token, origin check, account-scoped throttle, `no-store`, landing, and redirect behavior.
- Accepted: `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` — stored public site content, fixed page vocabulary, and disclosure boundary.
- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — public information experience, member surface as public product, documentation section, and public content security policy.
- Accepted: `plans/adrs/ADR-0020-public-surface-adopts-the-console-theme-system.md` — shared console theme system; the console projection must not change the public palette output.
- Accepted: `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — public palette projection and type system; the palette digest and 52-variable vocabulary.
- Accepted: `plans/adrs/ADR-0023-console-plan-authoring-and-public-pricing.md` — pricing publishes an offer and rates, never a policy; only display phrasing may move.
- Accepted: `plans/adrs/ADR-0026-precision-public-surface.md` — precision public surface and reading rhythm.
- Accepted: `plans/adrs/ADR-0028-interactive-public-statistics-without-script.md` — public statistics remain script-free.
- Accepted: `plans/adrs/ADR-0031-the-caller-chosen-statistics-period.md` — statistics period vocabulary and its only caller-controlled input.
- Accepted: `plans/adrs/ADR-0032-public-disclosure-boundary-for-model-facts.md` — member request-log disclosure boundary and forbidden columns.
- Accepted: `plans/adrs/ADR-0033-per-model-and-comparison-pages.md` — per-model and comparison route family.
- Accepted: `plans/adrs/ADR-0036-the-declared-public-model-offering.md` — publication is not admission; a display name resolves only for a published model.
- Accepted: `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` — console cache-read share and labels; unchanged.

Primary class: polish

## 1. Objective

Verify and close four already-implemented presentation corrective milestones with proper closure records, roadmap/plan status updates, and registry updates: `public-deployment` M061 (public surface presentation corrective), `public-deployment` M062 (member surface presentation corrective), `dashboard` M016 (operator surface presentation and accessibility corrective), and `on-prem-user-access` M025 (operator account surface presentation corrective).

The milestone is closure and acceptance verification only. It does not redesign a page, edit a stylesheet, add a feature, change a published figure/window/disclosure, alter a validator, or modify a palette. The four implementation plans are already at their terminal status; the missing artifact is the evidence-backed closure record and the corresponding roadmap/registry state.

## 2. Why this milestone is ready

No accepted-decision or implementation dependency blocks it. All four implementation plans exist at this baseline with terminal implemented status and are committed on the current history (`c6b9adfc` carries the public deployment and operator UI corrections); the current tree is clean. The implementation commits are therefore present rather than uncommitted working-tree changes.

The closure sequence has two implementation dependencies that must be respected:

- `public-deployment` M062's presentation work consumes `public-deployment` M061's shared `group_digits` helper, metric strip, sticky first column, form-field layout, block-link targets, and compact shell. `public-deployment` M061 must be closed before `public-deployment` M062's closure is recorded, and the public-deployment M062 closure record must name the public-deployment M061 closure baseline.
- `on-prem-user-access` M025 consumes `dashboard` M016's shared console form-field/button styles and narrow `dashboard_standalone_page` exposure. `dashboard` M016 must be closed before `on-prem-user-access` M025's closure is recorded, and the on-prem-user-access M025 closure record must name the dashboard M016 closure baseline.

The audit at `/tmp/eggpool-visual-audit/REPORT.md` was the pre-implementation baseline and is not a substitute for closure evidence. Closure requires current, post-implementation rendered assertions, focused tests/guards, and browser measurements at the viewports named in each plan. An approved browser tool is available for this verification; if it is unavailable or a measurement cannot be taken, the affected milestone is not closed on source assertions alone.

## 3. Current implementation evidence

- `plans/implementation/public-deployment/061-public-surface-presentation-corrective.md` is implemented. It records: the literal `{}` fix in both methodology renderers, the footer column membership, the comparison form layout, one benchmark scalar formatter, the plan-limit window phrase, model section order, the count-aware metric strip, sticky first column, 44px block links, compact mobile shell, display-name fallback for published models, a code-owned `PUBLIC_PRESENTATION_REVISION` folded into `PageValidator`, a tooling guard deriving the presentation revision, a per-theme public palette digest pin, and the narrow `group_digits` exposure.
- `plans/implementation/public-deployment/062-member-surface-presentation-corrective.md` is implemented. It consumes `public-deployment` M061's shared rules without editing `SITE_CSS`: grouped counts, USD labels with no member-visible `microdollar`, a 25-row request log with the same `Older requests` cursor link above and below the table, the visible `Use at least 12 characters.` rule, and an index plus native `<details>` for the eleven client configurations; no stylesheet edit, script, palette colour, stored unit, route, query parameter, or member feature change.
- `plans/implementation/dashboard/016-operator-surface-presentation-and-accessibility-corrective.md` is implemented. It records: the console-only text contrast projection `console_theme_variables` in `rust/src/theme.rs` over the 19 text roles while every bundled public palette digest and the 52-variable vocabulary remain unchanged; the zero-specificity `:where(button)` 44px treatment; shared `.form-stack`/`.form-field`/`.field-help`; two-column phone cards with an odd-last span; eight `/admin/site` disclosures and the `/admin/timeseries` grouped detail; `/admin/billing` empty states; the one-row scrollable navigation with cue and 44px destinations; the sticky first column; removed scanline/watermark; the extended 16-source markup guard; the re-locked 54-entry asset manifest with one distinct oracle-divergence reason per new difference; and the narrow `pub(in crate::server)` `dashboard_standalone_page` exposure.
- `plans/implementation/on-prem-user-access/025-operator-account-surface-presentation-corrective.md` is implemented. It records the admin `/account` page inside the console shell through `dashboard_standalone_page`, shared form styles, the visible `Use at least 12 characters.` rule tied to `new_password`, no confirmation field, and unchanged on-prem-user-access M024 CSRF/session/redirect behavior, while the public-member and non-admin branches remain on their existing documents.
- No closure records exist for these four milestones at this baseline: `plans/closure/public-deployment/061-status.md`, `plans/closure/public-deployment/062-status.md`, `plans/closure/dashboard/016-status.md`, and `plans/closure/on-prem-user-access/025-status.md` are absent. The `public-deployment`, `dashboard`, and `on-prem-user-access` roadmaps are active.
- `plans/registry.md` still carries the four implementation rows in the dependency-ready table with wording that says they are implemented on the working tree at baseline `595db2e4` and not closed; that wording predates their commit and must be reconciled by the closure entries. The registry's active-roadmap rows for `public-deployment`, `dashboard`, and `on-prem-user-access` still point at the open milestones.
- `plans/closure/public-deployment/060-status.md` and earlier public-surface closures remain closed and unedited; the corrective plans explicitly preserve public-deployment M060's validator/acquisition/304/excluded-handler matrix, dashboard M014's console reasons and accessibility markup, on-prem-user-access M024's CSRF/throttle/no-store/landing/redirect behavior, ADR-0022's palette output, and the script-free public/member surfaces.

## 4. Invariants that must not regress

- A milestone is closed only after its own acceptance criteria and required evidence are executed and recorded in a closure record that follows the required closure template. Source presence, plan implemented status, or the earlier browser audit alone does not close a milestone.
- No closed disposition is recorded while an unresolved critical or high finding exists, while a named corrective plan remains open, while an acceptance criterion is unmet, or while a required browser measurement was not performed. A finding is never downgraded to avoid blocking closure.
- Closure order is fixed: `public-deployment` M061 closes before `public-deployment` M062, and `dashboard` M016 closes before `on-prem-user-access` M025. The dependent closure records name their dependency's closure baseline; a dependent milestone is not closed while its dependency is open.
- No presentation redesign, new feature, or incidental fix occurs during this closure milestone. A defect that prevents an acceptance criterion is recorded and a new corrective milestone/plan is registered under the owning subsystem; it is not patched into a closure-only change. No stylesheet, renderer, route, query parameter, schema, configuration leaf, migration, dependency, palette, or presentation behaviour is changed.
- The public palette output is pinned: every bundled theme's public palette digest and the 52-variable vocabulary remain unchanged. The console-only text projection must not alter the public palette; a public colour is never added or changed to satisfy a console/member check.
- The public and member surfaces remain script-free and carry their strict content security policy; the public surface and member pages carry no public validator, and the single member/public gate remains unchanged. public-deployment M060's acquisition counts, fresh validators, 304 path, excluded-handler matrix, and security headers remain intact.
- The member surface preserves the disclosure boundary: the request log keeps its forbidden columns, member scope, `request_kind = 'logical'` predicate, fixed columns, request identifier, and cursor format; it has a 25-row page with the same cursor link above and below, no page number/offset/sort/filter, and no provider/upstream account/client address/raw error/prompt/completion/another member's data/resolved secret.
- The console surface preserves every published field, stored value, form field name/action/CSRF input, status code, redirect, table column, route, and query parameter; `dashboard_standalone_page` remains narrowly exposed to `crate::server`, and the 54-entry asset manifest keeps its asset count with only the CSS hash intentionally updated.
- The console asset-manifest guard passes with 54 entries and the updated CSS hash; the oracle reason map has one distinct reason per new divergence and does not rewrite or remove dashboard M014's reasons; the markup guard scans all 16 sources and keeps every emitted table inside the scroll wrapper; dashboard M014's accessibility markup, class names, skip link, live regions, and chart contract remain valid.
- The on-prem admin account page preserves on-prem-user-access M024's CSRF cookie delivery, double-submit token, origin check, account-scoped throttle, `no-store` sign-in responses, admin landing, forced-password redirect, member landing, field names, actions, autocomplete values, `minlength="12"`, `maxlength="1024"`, required flags, status codes, redirects, and no confirmation field; the public-member branch and non-admin branch remain unchanged.
- Browser evidence is current and measured through the approved browser tool against the current implementation. Record the exact viewport, route, computed style/geometry, page height, overflow, target size, and contrast result; do not claim 768/1024, real devices, non-default themes, performance, or contrast not measured. A measurement that cannot be taken is recorded as unverified and blocks closure rather than being inferred from source.
- Tests synchronize on observable fixture/rendered state; no fixed millisecond sleeps or yield-count loops establish a result. Rust tests run serially with `--test-threads=1`; no test guard is weakened or suppressed to achieve closure.
- No secret, credential, session cookie, test password, or private data enters a closure record, committed screenshot, log, or evidence file. Use synthetic fixture accounts/themes for browser measurement.

## 5. Scope

### In scope

- Acceptance verification for `public-deployment` M061, `public-deployment` M062, `dashboard` M016, and `on-prem-user-access` M025 against their own acceptance criteria and closure-evidence requirements.
- Focused Rust tests, tooling guards, public palette digest/52-variable tests, public-deployment M060's validator/acquisition/304/excluded-handler matrix, the 54-entry manifest/oracle reason-map/markup guard, dashboard M014's accessibility regression, the member gate/no-validator and forbidden-column/cursor tests, and on-prem-user-access M024's CSRF/throttle/no-store/landing/redirect tests, as named by each plan.
- Browser measurements through the approved browser tool at the named viewports and routes: `public-deployment` M061 at 390x844, 1280x800, 1600x900, and 1920x1080; `public-deployment` M062 at 390x844 and 1280x800 across all eight member routes for both checked members; `dashboard` M016 at 390x844 and 1280x800 including all 25 operator routes at 390; `on-prem-user-access` M025 at 390x844 and 1280x800 on admin `/account` and the unchanged public-member password page.
- Four closure records following the required template, requirement-to-evidence matrices with exact results and local/browser scope, implementation evidence, invariant/failure/compatibility/security review, unresolved findings, and roadmap disposition; plan header terminal status, roadmap §12/header/status updates, and registry updates in dependency order.
- A final `public-production` M012 closure record and roadmap/registry updates, plus final consistency/tooling checks. No new presentation code.

### Explicitly out of scope

- Any new design, redesign, stylesheet edit, renderer feature, route, query parameter, field, stored value, schema, migration, configuration leaf, dependency, palette colour, font, asset, or script.
- Changing a published figure, statistics window, methodology, table column, disclosure boundary, offering membership, validator, acquisition count, or security header.
- Rewriting public-deployment M060 or earlier closure records, dashboard M014's oracle reasons, on-prem-user-access M024's behavior, existing milestones, or accepted ADRs.
- Closing `public-deployment` M008 or `public-deployment` M010, making a capacity/envelope claim, or performing the external operator-side payment run.
- Closing a milestone when a required browser measurement or guard cannot be run; using the external audit report or source inspection as a substitute for current browser evidence.
- Fixing a discovered presentation defect inside this closure milestone; that requires a separately registered corrective milestone/plan and its own verification.

## 6. Required production changes

No shipped runtime, stylesheet, renderer, route, schema, migration, configuration, or dependency change is required. The required changes are verification evidence, closure records, and planning-state updates:

- **Executed verification for each milestone.** Run the focused Rust tests and tooling guards named in the milestone's own required-tests/verification sections, plus the full common gates. Run the browser measurements named in its acceptance/closure-evidence sections with the approved browser tool against a local server carrying the current implementation and synthetic fixture accounts. Record exact commands, results, viewport, route, computed styles/geometry/page heights/overflow/target sizes/contrast, and label local/browser scope truthfully.
- **Four closure records.** For each milestone whose evidence passes, write its closure record using the required closure template with a requirement-to-evidence matrix, production implementation evidence, verification commands/results, invariant/failure-recovery/compatibility/security reviews, documentation updates, unresolved findings, roadmap disposition, and registry updates. Set/confirm the implementation plan header at its terminal status in the same commit, update the source roadmap's §12 row and status/header text, and update `plans/registry.md` to move the row from the dependency-ready table into the recently-closed table with evidence/commit references. Apply each closure group's record, roadmap update, and registry update atomically.
- **Dependency baseline references.** The `public-deployment` M062 closure record names the `public-deployment` M061 closure baseline, and the `on-prem-user-access` M025 closure record names the `dashboard` M016 closure baseline. Close `public-deployment` M061 before `public-deployment` M062 and `dashboard` M016 before `on-prem-user-access` M025.
- **Plan-header status.** The four implementation plans already carry terminal implemented status; confirm it remains the terminal status when each closure record is written, and do not leave an in-flight status on a closed milestone. If a closure is blocked, do not write a closed record; leave the plan/roadmap/registry state honest.
- **No code fix inside closure.** If a focused test, guard, or browser measurement fails, record the exact failure, stop closure for that milestone, and register a corrective plan under the owning subsystem. Do not patch a stylesheet/renderer/router/config or alter a manifest/oracle/palette/guard to make closure pass.
- **Final `public-production` M012 closure.** After the four closures are recorded and verified, write `plans/closure/public-production/012-status.md` with the closure evidence, update the `public-production` roadmap §12 row/status and `plans/registry.md` consistently, and confirm the `public-production` roadmap remains active for M001–M011 while M012 is closed.

## 7. Ordered work packages

### Work package A — Preflight, evidence inventory, and measurement setup

Intent: confirm the implementation basis and prepare a clean local environment for current evidence.

Required changes:

- Confirm `public-deployment` M061, `public-deployment` M062, `dashboard` M016, and `on-prem-user-access` M025 implementation plans are present at terminal implemented status, their implementation commit (`c6b9adfc` and subsequent citation fixes) is on the current history, and no closure record already exists. Seek the four closures' required tests/browser checks and closure-template fields from their own plans.
- Start a local build/server with synthetic member/operator/public accounts, the configured console theme and public themes, and no real credentials. Confirm the approved browser tool can reach the local instance and that the audit's pre-implementation report is not being used as post-implementation evidence.
- Record the exact environment: commit, build, fixture, theme(s), viewports, and browser tool used. Keep secrets/session cookies out of evidence.

Acceptance evidence: implementation commits/plans confirmed; no prior closure record; local fixture/browser measurement setup reproducible; an exact evidence checklist for each milestone with no fabricated result.

### Work package B — Verify and close `public-deployment` M061

Intent: close the public presentation corrective against current rendered/browser evidence.

Required changes:

- Run the focused public-surface tests and tooling guards named in the `public-deployment` M061 plan's required-tests/verification sections; verify the presentation revision guard, the public palette digest over all bundled themes, the 52-variable vocabulary, the removed `{}`, footer column membership, methodology order, benchmark scalar formatter, plan-limit phrase, model section order, display-name fallback, metric-strip changes, block-link target sizes, compact shell, sticky first column, and the public-deployment M060 validator/acquisition/304/excluded-handler matrix.
- Run browser measurements at 390x844, 1280x800, 1600x900, and 1920x1080 for the comparison form (each label with its select, button placement, no overflow), the plan-limit phrase, the metric strips (no orphan/wrapped unit; shared baseline; two-column phone layout with odd last spanning), block links at least 44px, the member landing header plus navigation at most 220px of the 844px viewport with scrollable navigation, wide table sticky first column, and the footer/methodology/benchmark/display-name checks in the plan.
- If all evidence passes, write `plans/closure/public-deployment/061-status.md` with the executed requirement-to-evidence matrix, verification/commands/results, browser measurements, invariant/failure/compatibility/security review, and no unresolved finding; set/confirm plan terminal status; update the `public-deployment` roadmap §12 row/status (the roadmap remains active for `public-deployment` M008 and `public-deployment` M010) and `plans/registry.md` (move the public-deployment M061 row to recently closed). Commit the closure group atomically.
- If a check fails or cannot be run, stop: do not close public-deployment M061; record the exact finding and register a corrective plan under the owning subsystem.

Acceptance evidence: either a closed `public-deployment` M061 record backed by current browser/test evidence and updated roadmap/registry, or a documented blocker/corrective plan with the milestone left open.

### Work package C — Verify and close `dashboard` M016

Intent: close the operator console presentation/accessibility corrective against current console evidence.

Required changes:

- Run `cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1`, `--test dashboard_filters`, `--test dashboard_public_model_page`, `--test build_manifest`, the 16-source markup guard, the 54-entry manifest guard with updated CSS hash, the oracle reason-map guard, the console contrast projection tests, the public palette digest and 52-variable tests, and the dashboard M014 accessibility regression.
- Run browser measurements at 390x844 and 1280x800: button computed styles and at least 44px height on checked routes, contrast per checked console role in the measured default theme (do not claim non-default themes), page heights for the overview, `/admin/site`, and `/admin/timeseries`, zero page-level overflow on all 25 operator routes at 390, one-row navigation at 1280 with cue and burger hidden below 761, disclosure toggles, empty-state text on all four `/admin/billing` tables, sticky first column on a wide table, and the removed scanline/watermark. Do not claim 768/1024, real devices, or performance.
- If all evidence passes, write `plans/closure/dashboard/016-status.md`; set/confirm plan terminal status; update the `dashboard` roadmap §12 row/status (close the roadmap if dashboard M016 is its last open milestone and the registry confirms) and `plans/registry.md` (move the dashboard M016 row to recently closed). Commit the closure group atomically.
- If a check fails or cannot be run, stop: do not close dashboard M016; record the finding and register a corrective plan.

Acceptance evidence: either a closed `dashboard` M016 record with current test/manifest/oracle/browser evidence and updated roadmap/registry, or a documented blocker/corrective plan.

### Work package D — Verify and close `public-deployment` M062 after public-deployment M061 closure

Intent: close the member presentation corrective against the closed public-deployment M061 baseline.

Required changes:

- Confirm `plans/closure/public-deployment/061-status.md` is closed and record its closure baseline/commit. Run the focused member tests and tooling guards named in the `public-deployment` M062 plan's required-tests/verification sections, including the single member/public gate, no member response carrying a public validator, forbidden request-log columns, cursor paging with 25 rows and the same `Older requests` cursor link above and below, grouped counts, USD labels, the visible 12-character rule, aligned password fields, eleven native `<details>` plus eleven index links/snippets/standalone links, and no script/copy control.
- Run browser measurements at 390x844 and 1280x800 on all eight member routes for both checked members: zero page-level overflow, grouped counts, password field alignment and no clipped label, details toggle behavior without a server request/script, index links, materially lower page heights than the audit's 7,433px/6,262px, shared metric strip without orphan, sticky first column, compact header/nav, and no script.
- If all evidence passes, write `plans/closure/public-deployment/062-status.md` naming the `public-deployment` M061 closure baseline; set/confirm plan terminal status; update the `public-deployment` roadmap §12 row/status (the roadmap remains active for public-deployment M008/public-deployment M010) and `plans/registry.md` (move the public-deployment M062 row to recently closed). Commit the closure group atomically.
- If a check fails or the public-deployment M061 closure baseline is missing, stop: do not close public-deployment M062; register a corrective plan or leave it open.

Acceptance evidence: either a closed `public-deployment` M062 record with current member test/browser evidence, public-deployment M061 closure baseline, and updated roadmap/registry, or a documented blocker/corrective plan.

### Work package E — Verify and close `on-prem-user-access` M025 after Dashboard M016 closure

Intent: close the operator account presentation corrective against the closed dashboard M016 baseline.

Required changes:

- Confirm `plans/closure/dashboard/016-status.md` is closed and record its closure baseline/commit. Run the focused on-prem tests and guards named in the `on-prem-user-access` M025 plan's required-tests/verification sections: the admin `/account` page inside the console shell with theme/topbar/navigation, shared form-field classes, visible `Use at least 12 characters.` rule tied to `new_password`, aligned fields, buttons at least 44px, no confirmation field, no script; on-prem-user-access M024's CSRF cookie delivery, double-submit token, origin check, account-scoped throttle, `no-store` sign-in responses, admin landing, forced-password redirect, and member landing; and the unchanged public-member and non-admin branches.
- Run browser measurements at 390x844 and 1280x800 on admin `/account` (label clipping, aligned field left edges, button size, document overflow, topbar/nav visibility, before/after page height) and on the unchanged public-member password page.
- If all evidence passes, write `plans/closure/on-prem-user-access/025-status.md` naming the `dashboard` M016 closure baseline; set/confirm plan terminal status; update the `on-prem-user-access` roadmap §12 row/status (close the roadmap if on-prem-user-access M025 is its last open milestone and the registry confirms) and `plans/registry.md` (move the on-prem-user-access M025 row to recently closed). Commit the closure group atomically.
- If a check fails or the dashboard M016 closure baseline is missing, stop: do not close on-prem-user-access M025; register a corrective plan or leave it open.

Acceptance evidence: either a closed `on-prem-user-access` M025 record with current test/browser evidence, dashboard M016 closure baseline, and updated roadmap/registry, or a documented blocker/corrective plan.

### Work package F — `public-production` M012 closure, consistency, and final verification

Intent: close this closure milestone only after the four presentations are honestly recorded and all states agree.

Required changes:

- After the four closures and their dependency order are recorded, write `plans/closure/public-production/012-status.md` with the requirement-to-evidence matrix for this milestone, exact commands/results, evidence references to the four closure records, and confirmation that no unresolved high/critical finding or open corrective plan exists. Update `plans/implementation/public-production/012-public-presentation-milestone-closure.md` to its terminal status in the same commit; update the `public-production` roadmap §12 row and registry entry. Keep the `public-production` roadmap active for M001–M011.
- Run the full default/no-default check, strict Clippy, full serial workspace suite, tooling suite, release-doc validation, `git diff --check`, and the planning/milestone/closure-record guards. Confirm no stale active status on a closed plan, no unresolved closure citation, no missing milestone identifier, and no broken registry/roadmap link.
- Confirm no code/stylesheet/renderer/route/schema/config/migration/dependency/palette/manifest/oracle change was made in the closure commits; confirm the public palette digest/52-variable counts and the public-deployment M060/dashboard M014/member-gate/on-prem-user-access M024 behaviors are unchanged.
- If any guard or check fails, fix only closure/status/evidence wording if it is a documentation defect; never rewrite historical closure records or weaken a code guard. If the failure is a real acceptance defect, do not close; report it and register corrective work.

Acceptance evidence: all five closure records (four presentation milestones and `public-production` M012) are consistent with plans/roadmaps/registry; full gates pass; no historical record rewritten; evidence is current and secret-free.

## 8. Failure, cancellation, restart, contention semantics

- **Missing or unsatisfied implementation commit.** If an implementation plan/commit is missing or has changed since the recorded implementation, do not close on the plan's old claim; verify the current tree and record the exact commit/baseline or block closure.
- **Failed focused test or guard.** Stop closing that milestone, record the exact command and failure category, register a corrective plan, and leave the milestone open. Never weaken, skip, or suppress the guard or alter an expected value to force a pass.
- **Browser measurement unavailable.** If the approved browser tool, local server, fixture account, or required viewport cannot be used, record the item as not measured and do not close the milestone from source/rendered strings alone. Do not claim geometry, target size, overflow, alignment, or contrast that was not measured.
- **A measured criterion is unmet.** If a browser measurement or rendered assertion fails an acceptance criterion, stop closure, record exact viewport/route/observed value, and register a corrective plan under the owning subsystem. Do not patch a stylesheet/renderer during the closure sweep.
- **Dependency ordering.** If `public-deployment` M061 or `dashboard` M016 is not closed, do not close its dependent public-deployment M062/on-prem-user-access M025. If the dependency closes with a condition or over a different commit, name its closure baseline and verify the dependent evidence against the same implementation.
- **Manifest/oracle/palette/guard conflict.** If the asset manifest hash/count, oracle reason map, markup guard, public palette digest, 52-variable count, or public-deployment M060 validator matrix does not match, stop and record the finding. Do not change the public palette, rewrite dashboard M014's reasons, change the 54-entry asset set, or remove a guard to make closure pass.
- **Session/credential handling in the browser.** Use synthetic fixture accounts and sessions; never commit a real session cookie, password, or operator credential. A leaked secret in evidence stops publication and is removed/corrected before commit.
- **Interrupted or conflicting registry/roadmap edits.** Re-read the current roadmap/registry before each closure commit; preserve concurrent changes in other sections. Write the closure record, plan status, roadmap row/header, and registry movement in one atomic commit per closure; do not leave a closure record committed while the plan/roadmap still says open. If a commit is interrupted, inspect state and restore consistency rather than duplicating rows.
- **Historical record conflict.** If a closure truly requires changing a historical closure record or accepted ADR, stop: that is a separate corrective/planning decision, not this closure milestone.
- **Restart/contention.** This milestone changes only documentation/planning state and performs local verification; a server restart leaves no new persisted application state. Do not alter production data during browser setup beyond disposable synthetic fixtures.

## 9. Compatibility and migration

- No schema migration, configuration leaf, route, request/response shape, public figure/window, disclosure boundary, palette, asset, dependency, or runtime behaviour. The schema remains at v87; the public and console surfaces remain as implemented.
- Closure changes are documentation/planning state only: four closure records, implementation plan terminal statuses, roadmap §12 rows/status/headers, `plans/registry.md` row movement/active-roadmap updates, and the `public-production` M012 closure record. No historical closure record or accepted ADR is rewritten.
- public-deployment M062 and on-prem-user-access M025 closure records name their dependency closure baselines. The registry's dependency-ready rows for `public-deployment` M061, `public-deployment` M062, `dashboard` M016, and `on-prem-user-access` M025 move to the recently-closed section with evidence/commit references; the stale "working tree" wording is replaced by the closure update rather than edited blindly.
- The asset manifest remains 54 entries with only the CSS hash updated by the implementation; the oracle reason map retains dashboard M014's reasons and has one distinct reason per new divergence; the public palette digest and 52-variable count stay unchanged. These are verified, not changed, by closure.
- Rollback of documentation/planning commits is safe and needs no migration reversal; no production data changes. Browser measurement uses disposable synthetic fixtures, not production data.

## 10. Required tests

- `public-deployment` M061: focused public-surface Rust tests and tooling guards named in its plan required-tests/verification sections; presentation revision/ETag test; public palette digest over all bundled themes and 52-variable test; public-deployment M060's stored-input invalidation, 304, excluded-handler, acquisition-count, and security-header matrix; deliberate-revert guard evidence; browser measurements at 390x844, 1280x800, 1600x900, and 1920x1080 for comparison geometry, metric strips, footer/methodology/benchmark/display names/plan-limit phrase, block-link target sizes, member header/nav height at most 220px of 844, sticky first column, and document overflow.
- `dashboard` M016: `cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1`, `--test dashboard_filters`, `--test dashboard_public_model_page`, `--test build_manifest`; 16-source markup guard; 54-entry manifest guard/CSS hash; oracle reason-map distinct-reasons guard; console text projection/contrast tests; public palette digest/52-variable tests; dashboard M014 accessibility regression; browser measurements at 390x844 and 1280x800 for button computed styles/size, contrast per checked role in the measured default theme, overview/`/admin/site`/`/admin/timeseries` page heights, zero overflow on all 25 operator routes at 390, one-row navigation at 1280 with cue and burger below 761, disclosure toggles, `/admin/billing` empty states, sticky column scroll, and removed scanline/watermark.
- `public-deployment` M062: focused member Rust tests and tooling guards named in its plan required-tests/verification sections; member gate/no member response validator; forbidden request-log columns; 25-row cursor paging with cursor link above and below; grouped counts/USD labels; visible 12-character rule/aligned password fields/no clipped label; eleven `<details>` plus eleven index links/snippets/standalone links and no script/copy control; browser measurements at 390x844 and 1280x800 on all eight member routes for both checked members: zero overflow, grouped counts, aligned fields, native toggle without request/script, index links, materially lower page heights, shared metric strip without orphan, sticky first column, compact shell.
- `on-prem-user-access` M025: focused on-prem Rust tests and guards named in its plan required-tests/verification sections; admin `/account` console shell/topbar/navigation/theme/shared form-field class/visible 12-character rule/no confirmation/no script; exact field names/action/CSRF/autocomplete/minlength/maxlength/required/status codes/redirects; on-prem-user-access M024 CSRF cookie delivery, double-submit token, origin check, account-scoped throttle, `no-store` sign-in, admin landing, forced-password redirect, member landing; unchanged public-member/non-admin branches; deliberate-revert guard evidence; browser measurements at 390x844 and 1280x800 on admin `/account` and public-member password page for clipping, field alignment, 44px buttons, overflow, topbar/nav, page height, and no script.
- Common gates: full default/no-default check, strict Clippy in both profiles, full serial workspace suite, tooling suite, release-doc validation, planning/milestone/closure-record guards, and `git diff --check`.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --lib dashboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test dashboard_public_model_page -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Also run the focused public-surface, member, and on-prem test targets named in the respective implementation plans' required-tests/verification sections and record their exact names/results; do not invent a target. Browser measurements are recorded with the browser tool/viewport/route, computed styles/geometry, and outcomes; do not claim a browser command or measurement that was not run.

## 12. Documentation updates

- `plans/closure/public-deployment/061-status.md`, `plans/closure/public-deployment/062-status.md`, `plans/closure/dashboard/016-status.md`, and `plans/closure/on-prem-user-access/025-status.md` — required-template closure records with requirement-to-evidence matrices, executed commands/results, browser measurements, invariant/failure/compatibility/security reviews, unresolved findings, and roadmap dispositions.
- `plans/subsystems/public-deployment-roadmap.md` — §12 rows for public-deployment M061/public-deployment M062 and current-milestone/status/header text; the roadmap remains active for public-deployment M008/public-deployment M010. `plans/subsystems/dashboard-roadmap.md` and `plans/subsystems/on-prem-user-access-roadmap.md` — §12 rows/status/header consistent with their closures (close each if no other milestone remains open).
- `plans/registry.md` — move the four dependency-ready rows to the recently-closed section with evidence/commit references, update the active-roadmap rows/current milestones, leave the conditionally closed `public-deployment` M010 row untouched, and leave the existing blocked rows for `public-deployment` M008 and `security-hardening` M006 and `security-hardening` M008 untouched.
- `plans/closure/public-production/012-status.md`, `plans/subsystems/public-production-roadmap.md` §12, and `plans/registry.md` — close this milestone after the four presentation closures and keep the public-production roadmap active for M001–M011.
- Update architecture/operator documentation only if the implementation plans' documentation checks or closure evidence identify a mismatch; no new feature or presentational claim.

## 13. Acceptance criteria

- Each of `public-deployment` M061, `public-deployment` M062, `dashboard` M016, and `on-prem-user-access` M025 has a closure record backed by executed focused tests/guards and current browser measurements covering its own acceptance criteria, with no unresolved critical/high finding and no open corrective plan.
- Dependency order is satisfied: `public-deployment` M061 closes before `public-deployment` M062 and its closure baseline is named in the public-deployment M062 record; `dashboard` M016 closes before `on-prem-user-access` M025 and its closure baseline is named in the on-prem-user-access M025 record.
- Browser evidence is current and specific: `public-deployment` M061 at 390x844, 1280x800, 1600x900, and 1920x1080; `public-deployment` M062 at 390x844 and 1280x800 on all eight member routes for both checked members; `dashboard` M016 at 390x844 and 1280x800 including all 25 operator routes at 390; `on-prem-user-access` M025 at 390x844 and 1280x800 on admin `/account` and the unchanged public-member password page. No unmeasured 768/1024, real-device, non-default-theme, performance, or contrast claim is made.
- The public palette digest/52-variable vocabulary, public-deployment M060 validator/acquisition/304/excluded-handler matrix, script-free public/member surface, member gate/no-validator, request-log disclosure/cursor paging, 54-entry manifest/CSS hash, oracle reason map/dashboard M014 reasons, 16-source markup guard, and on-prem-user-access M024 CSRF/throttle/no-store/landing/redirect behavior all remain intact.
- No code, stylesheet, renderer, route, schema, configuration, migration, dependency, palette, or asset change was made by the closure; no historical closure record was rewritten; the four implementation plans remain at a terminal status and the roadmaps/registry agree.
- All common gates pass (or failures are truthfully reported and block closure), including full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation, and planning/milestone/closure-record guards.

## 14. Stop conditions

Stop and report rather than improvise when:

- the approved browser tool, local server, fixture accounts, or required viewport is unavailable and a required measurement cannot be taken; do not close from source assertions or the pre-implementation audit report, and record the unverified item;
- a focused test, guard, or browser measurement fails an acceptance criterion; register a corrective plan under the owning subsystem and leave the milestone open instead of patching code/styles or weakening the check;
- `public-deployment` M061 or `dashboard` M016 is not closed before its dependent public-deployment M062/on-prem-user-access M025 is due to close; do not close a milestone on an open dependency or omit its closure baseline;
- a change would alter the public palette output/digest, the 52-variable vocabulary, the 54-entry manifest/asset set, the CSS hash outside its intended update, the oracle reason map/dashboard M014 reasons, the markup guard's 16 sources, or any guard's expected result to make closure pass;
- a change would alter a published figure, statistics window/methodology, table column, disclosure boundary, offering membership, validator/acquisition/304 behavior, script-free policy/CSP, member gate/no-validator, request-log forbidden columns/cursor format, or on-prem-user-access M024 CSRF/throttle/no-store/landing/redirect behavior;
- a fix would require editing a stylesheet, renderer, route, query parameter, schema, configuration leaf, migration, dependency, palette, font, asset, or script; register a corrective milestone/plan rather than editing during closure;
- an evidence artifact/closure record would contain a secret, credential, session cookie, password, prompt, or customer data; remove it and stop publication;
- a closure record would carry an unresolved critical/high finding, an open corrective plan, or a requirement row claiming more than its evidence proves;
- a historical closure record, accepted ADR, or earlier milestone would need to be rewritten;
- a test is flaky and requires fixed sleeps or guard suppression to pass.

## 15. Closure evidence required

- Four closure records following the required template, each with a requirement-to-evidence matrix, production implementation evidence, exact commands/results, invariant/failure/compatibility/security review, documentation updates, unresolved findings, roadmap disposition, and registry updates; dependency closure baselines named for public-deployment M062 and on-prem-user-access M025.
- Current browser measurement records/observations for the named routes and viewports, including computed styles/geometry, target sizes, contrast where checked, page heights, document overflow, sticky-column behavior, disclosure toggle behavior, alignment/clipping, and shared metric strip/compact shell; exact browser tool, commit, fixtures, and viewport recorded.
- Focused test/guard results for each milestone: public-deployment M061 presentation revision/palette digest/52-variable/public-deployment M060 validator matrix; dashboard M016 dashboard targets/manifest 54/hash/oracle reasons/markup 16/dashboard M014 regression; public-deployment M062 member gate/no-validator/forbidden columns/cursor paging/25 rows/visible rule/11 details; on-prem-user-access M025 admin shell/visible rule/CSRF/throttle/no-store/landing/redirects/no confirmation.
- Final common gate results: full default/no-default check, strict Clippy both profiles, serial workspace suite, tooling suite, release-doc validation, planning/milestone/closure guards, `git diff --check`; all labelled truthfully.
- Planning-state evidence: closure records committed with plan/roadmap/registry updates, four rows moved to recently closed, active-roadmap current milestones/statuses consistent, `public-production` M012 closure record and roadmap/registry update, and no historical record rewritten.

## 16. Handoff notes

- This is a closure-only milestone. Do not begin by fixing styles or features; first verify the current implementation and existing tests. If a criterion fails, register a new corrective milestone/plan under the owning subsystem; do not patch it inside the closure sweep.
- Verify the implementation commit is present on the current branch (see `git log` at the recorded baseline) rather than relying on the registry's old "working tree" wording. Remove/replace that stale state through the closure entries, not by rewriting history.
- Use the current CLI/browser installation guidance for running a local server with synthetic fixture accounts; do not use production credentials or real customer data. Browser measurements must be post-implementation and current; the pre-implementation audit at `/tmp/eggpool-visual-audit/REPORT.md` is baseline context only, not closure evidence.
- Respect the closure order: `public-deployment` M061 before `public-deployment` M062; `dashboard` M016 before `on-prem-user-access` M025. Every closure record, plan status, roadmap row/header, and registry movement must land atomically in one commit per closure group. Do not leave a closure record with an in-flight plan status.
- Preserve the public palette digest, 52-variable vocabulary, 54-entry manifest/CSS hash, oracle reason map/dashboard M014 reasons, 16-source markup guard, public-deployment M060 validator matrix, script-free surfaces/CSP, member gate/no-validator, request-log disclosure/cursor format, and on-prem-user-access M024 CSRF/throttle/no-store/landing/redirect behavior. If a check says they moved, stop and register corrective work; never change them to make closure pass.
- The `public-deployment` roadmap remains active after public-deployment M061/public-deployment M062 close (`public-deployment` M008/public-deployment M010 remain open); the `dashboard` and `on-prem-user-access` roadmaps may close only if their milestone tables/registry confirm no other open milestones. The `public-production` roadmap remains active after M012 closes for M001–M011.
- Run Rust tests serially (`--test-threads=1`); use observable fixture/rendered state and bounded browser waits; no fixed sleeps. Do not claim 768/1024, real devices, non-default themes, or performance without measuring them. No real secrets or cookies in evidence.
- Record exact commands/targets/results and browser observations in the closure records; do not invent a target or measurement. If a browser measurement is unavailable, leave the milestone open and report the blocker.
