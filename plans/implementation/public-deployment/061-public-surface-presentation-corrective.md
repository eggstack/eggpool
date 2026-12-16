# Public Deployment Milestone 61 — Public surface presentation corrective

Status: implemented

Repository baseline: `71fff4a3` (branch `feat/routing-exposure-provider-family-correction`), schema head v87. The working tree already carries the closed M060 plan, its closure record, the public-deployment roadmap row, and the registry entry; this plan neither reverts nor stages them. The dirty submodule `artifacts/eggpool-eggfetch-030` is untouched.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-61--public-surface-presentation-corrective`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state`

Corrective authority:

- Corrective over Public deployment M060 (`plans/implementation/public-deployment/060-public-page-read-consolidation-and-validators.md`, closure `plans/closure/public-deployment/060-status.md`) and the earlier public-surface presentation milestones it built on (Public deployment M042, M044, M049, M050, M052, M053, M054, M058, and M059). Those milestones, their closure records, and their accepted decisions remain closed and unedited.
- The source browser audit is `/tmp/eggpool-visual-audit/REPORT.md`, with screenshots under `/tmp/eggpool-visual-audit/`. These are external audit artefacts, not committed files; this plan cites the report and the repository code the report names.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — public disclosure boundary and response truthfulness (invariants 13–14).
- `plans/000-long-term-specification.md#6-non-goals` — no multi-node, script-driven, or replacement storage architecture.
- `plans/000-long-term-specification.md#5-performance-posture` — no unmeasured capacity or latency claim.

Applicable ADRs:

- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` — stored site content, fixed page vocabulary, and disclosure boundary (unchanged).
- `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — public information experience and content security policy (unchanged).
- `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — public palette and type system; the public palette output is pinned unchanged.
- `plans/adrs/ADR-0023-console-plan-authoring-and-public-pricing.md` — the pricing page publishes an offer and rates, never a policy; only the display phrasing of a window moves.
- `plans/adrs/ADR-0026-precision-public-surface.md` — the precision public surface and its script-free reading rhythm.
- `plans/adrs/ADR-0028-interactive-public-statistics-without-script.md` — the public interaction stays script-free.
- `plans/adrs/ADR-0031-the-caller-chosen-statistics-period.md` — the period vocabulary and its only caller-controlled input (unchanged).
- `plans/adrs/ADR-0033-per-model-and-comparison-pages.md` — the per-model and comparison route family and its bound (unchanged).
- `plans/adrs/ADR-0036-the-declared-public-model-offering.md` — publication is not admission; a display name may resolve only for an already-published model, with the identifier as fallback.
- The repository rules in `AGENTS.md` for the public surface, the public palette, the public model directory, and the no-projection-cache pricing boundary remain binding.

Primary class: polish

## 1. Objective

Correct the presentation defects the browser audit found on the public surface — a literal `{}` above the methodology, a misclassified footer link, a wrapping comparison form, inconsistent benchmark scalars, an ambiguous plan-limit phrase, the model page's section order, metric-strip wrapping and orphans, inconsistent model names, undersized block links, a tall mobile shell, and wide tables that lose row context — without changing any published figure, window, disclosure boundary, route, query parameter, palette derivation, script-free policy, or read bound.

The milestone also gives the public `PageValidator` a code-owned presentation revision, so a code-only public-surface change changes the ETag on the next request while M060's stored-input freshness, `304` path, and security headers stay intact. It exposes the existing `group_digits` helper to `crate::server` and adds the shared `.form-field`, `.form-stack`, and `.field-help` form-field layout rules the member surface needs, so Public deployment M062 can repair member presentation without editing the public stylesheet.

## 2. Why this milestone is ready

No hard dependency. The public stylesheet, renderers, stored-content read owner, published-model projection, and `PageValidator` all exist; Public deployment M060 has just closed its read consolidation and conditional-response work. The public statistics period, offering, directory, comparison, and model pages are closed through Public deployment M042–M060. The browser audit at `/tmp/eggpool-visual-audit/REPORT.md` supplies the evidence and the affected routes. No new decision record is required: every change is presentation-only within the accepted public-surface decisions.

The audit limitations are part of the baseline: it measured 1200/1280 desktop and 390 mobile, not 768/1024 or real devices; it made no performance claim; it computed contrast only for the console's default theme, not the public palette; and tall screenshots invert in preview, so colour claims use computed styles. This plan requires rendered geometry, computed styles, and text assertions for every acceptance claim rather than source presence alone.

## 3. Current implementation evidence

- The literal `{}` is emitted by `rust/src/server/public_site.rs:3773` (`render_model_methodology`) and `:4686` (`render_stats_methodology`), which build the section with `String::from(r#"<section class="site-card site-methodology">{}...
"#)` and then append the section head. The audit found it on `/site/stats`, `/site/models/compare`, and `/site/models/gpt-5.4` (`REPORT.md:20-27`).
- `render_shell` appends the Troubleshooting link inside the `legal` column at `rust/src/server/public_site.rs:5633-5635`; the audit records it under Legal rather than beside Documentation (`REPORT.md:57-61`).
- The comparison form is `render_comparison_control` at `rust/src/server/public_site.rs:3843`; both it and the statistics period control share `.site-period-control` at `rust/src/public_site.rs:403-407`. The audit measured label 89 + select 480 + label 97 + select 480 + button 177 + gaps at 1280/1600/1920, leaving the second label on row 1 and its select and button on row 2 (`REPORT.md:44-47`).
- Benchmark formatting has two owners: `render_model_benchmarks` at `rust/src/server/public_site.rs:3098` uses `to_string` around `:3122` and `:3150`, while `render_period_benchmarks` at `:4559` uses `{:.3}` around `:4592`. The same score renders `79.2` on the model and comparison pages and `79.200` on `/site/stats?period=30d` (`REPORT.md:100-102`).
- `plan_limit_phrase` at `rust/src/server/public_site.rs:2739` joins the three caps and appends one window phrase at `:2758`, rendering `500 requests · 2,000,000 tokens · 4 concurrent requests per day` so the window appears to govern only the concurrency cap (`REPORT.md:103-105`).
- `render_model_page` at `rust/src/server/public_site.rs:2978` emits `render_model_daily_traffic` at `:3007` before `render_model_facts` at `:3008`; the audit found the 30-row daily table before the fact sheet on a 6,375px page (`REPORT.md:106-107`).
- `.site-metrics` at `rust/src/public_site.rs:250-254` is `repeat(auto-fit, minmax(min(100%, 11.5rem), 1fr))` and at `:602` is one column on mobile. Eleven metrics leave a five-column orphan on a third row, and the 24-hour five-metric strip wraps the `P50/P99 TFTP (MS)` labels while their values sit lower than the other three (`REPORT.md:96-99`).
- `PublishedModels::fact_line` at `rust/src/server/public_site.rs:892` carries `display_name` through `crate::public_model_facts::ModelFactLine` (`rust/src/public_model_facts.rs:157-161`); the model head uses it at `:3030` and the directory uses `line.display_name` at `:3529`. The statistics leaderboard at `:4520` and the pricing rates at `:2835` print the raw identifier, so the same model reads `GPT-5.4` beside `gpt-5.4` (`REPORT.md:108-109`).
- Touch targets: `.site-crumbs` links are about 18px at `rust/src/public_site.rs:167-170`; the directory row link is about 18px at `:3529`/`:3537`; the registration sign-in prompt is about 20px at `rust/src/server/registration.rs:226`. The audit records the three block links (`REPORT.md:92-93`).
- Mobile shell: `.site-actions` becomes a stretched column at `rust/src/public_site.rs:599`; the audit measured the public nav at 50px and the member nav at 59px, leaving about 360px of the first 844px for header/nav on the member landing page and stacking the brand beside `Sign in` and `Create an account` (`REPORT.md:84-86`).
- Wide tables scroll through `.site-table-wrap` at `rust/src/public_site.rs:256-259` with no sticky first cell; the audit measured the public statistics by-model table at 1,740px in a 1,102px container, the member request log at 1,813px, and the member usage settled table at 1,618px (`REPORT.md:122-124`).
- `PageValidator::new` at `rust/src/server/public_site.rs:1598` starts from fixed seeds and folds only the stored and request inputs stamped by the handlers; the tag is `:1606-1608`. `conditional_public_html_response` at `:5259-5279` returns `304` before rendering and inserts the validator and `Cache-Control` at `:5281-5287`. A code-only CSS or markup change leaves the tag unchanged, so a revalidating client can keep an old body after a deployment.
- Public palette production is `rust/src/theme.rs:401` (`theme_variables`) and `:1065` (`public_palette`); the public palette and pill tests are at `:1362` and `:1439` and the theme variable count is pinned at 52 in `rust/src/server/dashboard/tests.rs:1241`. Public palette output and derivation remain unchanged.
- `group_digits` is private in `rust/src/server/public_site.rs:2778`; the public pricing page already uses it, while the member surface formats counts with `optional_count` at `rust/src/server/member_surface.rs:346` and cannot reach it. Exposing it narrowly is a prerequisite for Public deployment M062.
- Corrected audit statements: the member request log does have cursor paging through `RequestLogQuery` (`after`/`id`) at `rust/src/server/member_surface.rs:1718-1723` and one `Older requests` link at `:1753-1758`; the finding is the 50-row page size at `:1711` and a pager only after the table, not missing paging. Benchmark formatting has two owners (`render_model_benchmarks` and `render_period_benchmarks`), not one.
- The console brand `EggPool` beside the public brand `Northstar Relay` is the fixture configuration's public brand only; the audit records it as an observation, not a public-surface defect. This milestone does not change either brand.

## 4. Invariants that must not regress

- Public HTML stays server-rendered and script-free under the public content security policy (`default-src 'none'`, `style-src 'unsafe-inline'`, `img-src 'self'`), with no client program, third-party asset, web font, or new palette colour.
- Every absolute public URL still comes from `[registration].base_url` through `ServerState::public_origin()`, never a reflected `Host` header.
- `theme_variables` keeps its 52 variables, the pill contrast tests, and the public palette derivation; every bundled theme's `public_palette_css` output is byte-identical to the recorded baseline. No public palette colour or role moves.
- The published model offering is unchanged: a display name may resolve only for an identifier already in the offering, and an absent or non-published identifier renders its identifier. No unpublished model appears in a directory, page, sitemap, or API.
- No published figure, window, methodology definition, disclosure sentence, route, query parameter, stored value, migration, or configuration leaf changes; `listed_plans` and `public_rates` remain read fresh on every request.
- M060's read bounds stay: `site_content` and `published_models` take one acquisition each; directory, model, and comparison pages take two; catalog JSON is parsed only for page-bounded rows.
- Every eligible public handler keeps its conditional response, fresh stored-input validation, `Cache-Control: no-cache`, and security headers; session-bearing, member, registration, sign-in, recovery, invitation, console, and pricing responses gain no validator. No TTL or stale window is added.
- The public statistics period vocabulary, interaction, single-flight cache, and read budget are unchanged; the comparison pair and statistics period remain the only caller-controlled inputs.
- A `local` deployment mounts no public site; the public route gates, `/site` boundaries, and public/member gates are unchanged.
- The single SQLite gate, `current_thread` runtime, streaming bridge, and routing selection lock are unchanged; no new process-local cache or static is introduced.

## 5. Scope

### In scope

- Correct the literal `{}` in the model and statistics methodology renderers and move the footer Troubleshooting link into Product beside Documentation.
- Make the comparison form lay its two label/select pairs out as aligned fields that stack cleanly on a phone; make the plan-limit phrase place the window over every cap rather than only the last one.
- Use one benchmark scalar formatter across the model page, the comparison page, and the statistics page, and render a published model's display name consistently on the statistics leaderboard and pricing rates with the identifier as fallback.
- Put the model fact sheet before the daily traffic table on the model page.
- Make the public metric strip wrap without an orphan, bottom-align its values, keep a wrapped unit label with its label, and use a two-column phone layout whose odd last metric spans both columns.
- Enlarge the named block-link targets (breadcrumb links, directory row links, and the registration sign-in prompt) to at least 44px without changing prose links, and compact the mobile public/member header, header actions, and navigation spacing while keeping every navigation target at least 44px and horizontally scrollable.
- Give wide public and member tables a sticky first column with the existing surface and table-header tokens, keeping the horizontal scroll and row context.
- Add a code-owned public presentation revision to `PageValidator` and a tooling guard that derives it from the public presentation sources; add a per-theme public palette digest test that pins the public palette output unchanged.
- Expose `group_digits` narrowly to `crate::server` and add the shared public `.form-field`, `.form-stack`, and `.field-help` layout rules (label above its control, control full width, help text below) that the member surface will use.
- Extend focused rendering and tooling guards, and update the architecture and deployment documentation that describes these rules.

### Explicitly out of scope

- Any change to the operator console's presentation, contrast, layout, or shell (Dashboard M016 owns it) or to the operator `/account` page (On-prem user access M025 owns it).
- Any member surface renderer or text change (Public deployment M062 owns it); this milestone only exposes the stylesheet rule and `group_digits` helper M062 will use.
- Any change to the public palette derivation or output, the theme variable vocabulary, or a bundled theme's colours.
- Any change to published figures, windows, methodology definitions, disclosure boundaries, offering membership, routes, query parameters, response bodies' data, stored state, migrations, or configuration leaves.
- Caching `listed_plans` or `public_rates`, adding a response cache or TTL, or changing M060's acquisition bounds or validator eligibility.
- Adding a script, third-party asset, web font, palette colour, client-side interaction, or CSP relaxation.
- Any performance, capacity, or contrast claim for widths or themes the browser audit did not measure.

## 6. Required production changes

- `rust/src/server/public_site.rs`: fix the two methodology section strings so no `{}` remains; move Troubleshooting into the Product footer links; change `plan_limit_phrase` so the window scopes every cap; use one benchmark scalar formatter through `render_model_benchmarks` and `render_period_benchmarks`; render the model fact sheet before daily traffic in `render_model_page`; add one published-model display-name lookup used by the statistics leaderboard and pricing rates (identifier fallback, never changing the published set); fold a presentation revision into `PageValidator::new`; expose `group_digits` to `crate::server`.
- `rust/src/public_site.rs`: in `SITE_CSS`, give `.site-period-control` a label/select grid that keeps each label with its own select and stacks on a phone; change `.site-metrics` to a wrapper that does not orphan a last metric and bottom-aligns values, with a two-column mobile layout and odd-last spanning rule; size the named block links; compact the mobile header/nav spacing; make the first column of `.site-table-wrap` sticky with existing surface tokens; add the shared `.form-field`, `.form-stack`, and `.field-help` layout rules; add `PUBLIC_PRESENTATION_REVISION` and keep `theme_variables` and the public palette untouched.
- `rust/src/server/registration.rs`: mark only the standalone sign-in prompt link as a block link so it meets the 44px target; no form field, route, query, or status code changes.
- `rust/src/theme.rs`: add test-only public palette digest pinning and do not change production palette derivation.
- `tests/tooling/test_public_page_validators.py`: add a guard that derives the presentation revision from `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs` and requires it to match `PUBLIC_PRESENTATION_REVISION` and to be folded by `PageValidator::new`.
- Focused test modules: add rendered assertions for no `{}`, footer column membership, form control geometry, benchmark scalar identity, plan-limit phrasing, model section order, metric-strip geometry, display-name consistency, block-link height, header/nav height, sticky-column behavior, public palette digest, and presentation-revision ETag change.

## 7. Ordered work packages

### Work package A — Remove the literal placeholder and correct the footer

Intent: stop three public pages from rendering a stray `{}` and put Troubleshooting where a reader looks for help.

Required changes:

- In both methodology renderers, use the section's actual heading markup in place of the literal placeholder; the section must start with its heading, not an empty placeholder followed by a heading.
- Move the Troubleshooting link from the Legal footer column into Product, beside Documentation; the link target, label, route, and footer structure stay otherwise identical.
- Keep the existing methodology definitions and order; no figure or disclosure changes.

Acceptance evidence: rendered bodies for `/site/stats`, `/site/models/compare`, `/site/models/gpt-5.4`, and every other public route contain no `{}`; the three routes render the methodology heading directly; the footer Product column contains Documentation and Troubleshooting and the Legal column contains Terms and Privacy.

### Work package B — Make the comparison form and the plan-limit phrase unambiguous

Intent: keep each label attached to its select at every desktop width and make the window govern every cap.

Required changes:

- Give `.site-period-control` a layout that pairs each label with its own select (for example a two-field grid or a field wrapper) and places the submit control after both pairs; below the mobile breakpoint the pairs stack.
- Keep the form method, action, field names (`model_a`, `model_b`, `period`), select options, labels, and button text unchanged.
- Change `plan_limit_phrase` so the window is stated once before the caps (`per day: 500 requests · 2,000,000 tokens · 4 concurrent requests`) or repeated per cap; every cap is governed by the same window. Preserve the three figures and the window vocabulary exactly.
- Keep the public pricing page fresh per request; no projection is cached.

Acceptance evidence: browser-measured geometry at 390, 1280, 1600, and 1920 shows each label and its select share a row, the button sits after both pairs, and no document overflow occurs; rendered text for a plan shows the window governing every cap and the three figures unchanged.

### Work package C — One benchmark scalar and consistent published model names

Intent: remove visible numeric and naming inconsistency between public pages without changing data.

Required changes:

- Add one benchmark scalar formatter used by `render_model_benchmarks` (model and comparison pages) and `render_period_benchmarks` (statistics page); render the same finite score as the same text on all three pages (for example `79.2` everywhere, not `79.2` beside `79.200`). Preserve unknown and absent values and every benchmark row and attribution.
- Add one published-model label resolver that returns a non-empty display name only when the identifier is in the current published offering, and otherwise returns the identifier. Use it for the statistics leaderboard/by-model rows and the pricing rates so a published model's name matches the directory, model, and comparison pages.
- Never add an unpublished identifier to the published set, directory, sitemap, or API. No stored value, offering row, or price changes.

Acceptance evidence: rendered tests compare the same benchmark row across model, comparison, and statistics pages and expect identical scalar text; display-name tests cover a published model with a display name, a published model with none, and a non-published identifier (identifier fallback), and assert the offering set is unchanged.

### Work package D — Put the fact sheet before traffic and fix the metric strip

Intent: put the stable facts first and keep metric labels and values together on every strip.

Required changes:

- In `render_model_page`, move `render_model_facts` before `render_model_daily_traffic`; keep the windows, benchmarks, methodology, and every figure unchanged.
- Change `.site-metrics` so an odd last metric does not sit alone in a fixed column count: use a count-agnostic flex-wrap layout whose items stretch, or a count-aware grid; bottom-align `dt`/`dd` pairs and keep a wrapped unit label attached to its own `dt` (the label and value must stay together).
- On a phone, render two columns; if the last metric is odd, it spans both columns. Keep the metric strip one strip with hairline separators, not isolated cards.
- Do not change the metric values, labels, aria text, or section order outside the model page facts/traffic swap.

Acceptance evidence: rendered model page order places `Model facts` before the daily traffic table; browser measurement at 390 and 1280/1600 shows no single-metric row on the eleven-metric strips, the five-metric 24-hour strip has no wrapped unit label separated from its value, values align on a common baseline, and the phone layout has two columns with an odd last metric spanning both.

### Work package E — Block-link targets, compact mobile shell, and sticky table column

Intent: make every named control easy to hit on a phone and keep row context in a wide table.

Required changes:

- Give the breadcrumb links, directory row model links, and the registration sign-in prompt a minimum target height of 44px while keeping prose links inline; add a block-link class only to the standalone prompt.
- Compact the public/member header, header actions, and navigation spacing below the mobile breakpoint: the header actions must not stack the brand and two actions in separate full-width rows, and the public and member navigation must keep horizontally scrollable 44px links. Do not remove any destination.
- Make the first column of `.site-table-wrap` sticky at the inline start with the existing surface/table-header tokens and hover treatment; keep horizontal scrolling and width floors, and do not overlap focus rings or the table caption.

Acceptance evidence: browser measurement at 390 shows the three named links are at least 44px high, the header plus navigation occupies no more than 220px of an 844px viewport on the member landing page (down from about 360px), and navigation remains scrollable with no page overflow. Browser measurement scrolls a wide public and member table horizontally and shows the first cell stays in the wrapper with its text legible.

### Work package F — Presentation revision and public palette pin

Intent: make a code-only public presentation change invalidate a visitor's old validator without caching anything or changing the public palette.

Required changes:

- Add a code-owned `PUBLIC_PRESENTATION_REVISION` value derived from the public presentation sources (the stylesheet and the public/member markup owners) and fold it into `PageValidator::new`. A code-only CSS or markup change must change the tag on the next request; stored-input and query changes must still change it immediately.
- Keep `conditional_public_html_response` returning `304` before rendering, keep `Cache-Control: no-cache`, keep the security headers on both answers, and keep session-bearing and ineligible handlers free of validators.
- Add a tooling guard that recomputes the revision from the three presentation source files (normalizing the declaration line) and fails when a source change was not followed by the revision update; assert `PageValidator::new` folds it.
- Record a public palette digest over every bundled theme's `public_palette_css` output before any change and pin it in `rust/src/theme.rs` tests; the digest must remain unchanged after the milestone.

Acceptance evidence: a revision change changes the tag and turns a matching request into a whole `200`; an unchanged revision with unchanged inputs still answers `304`; every stored-input class in M060's matrix still changes the tag on the next request; ineligible handlers carry no validator; the palette digest test passes for all bundled themes and the theme variable count remains 52.

### Work package G — Guards, documentation, and operation surface

Intent: keep the corrected public presentation from drifting back.

Required changes:

- Extend the public-surface tooling guards and focused rendered tests to pin the removed `{}`, footer column membership, comparison field geometry, benchmark scalar identity, plan-limit window scope, model section order, metric strip rules, display-name fallback, 44px block links, compact shell, sticky first column, and palette digest.
- State the public presentation rules (metric strip behaviour, sticky first column, block-link targets, display-name fallback, presentation revision, and unchanged palette derivation) in `architecture/deep-dive-dashboard.md` in the public-surface section and in `docs/deployment.md` where the public HTML revalidation contract is described.
- Update the public-deployment roadmap row and the registry only as the registration requires; do not edit any closure record.

Acceptance evidence: the guards fail on a deliberate revert for each repaired rule and pass on the implemented state; docs reviewed against the code; the focused public-surface targets and the full serial suite pass.

## 8. Failure, cancellation, restart, contention semantics

- A public read failure keeps each page's existing fallback or error behaviour; a failed methodology or footer fragment never changes another fragment's fallback.
- No request combines reads across requests and no response cache is added; a canceled request drops its rendered string and parsed rows with no cleanup.
- Restart loses nothing because no new state is persisted; the presentation revision is a code constant and the palette digest is a test constant.
- Contention stays one SQLite gate per read; no lock is held across rendering, form concatenation, or CSS generation. A sticky column is CSS-only and holds no lock.
- A `304` still allocates no body; the presentation revision is folded before the conditional check and never requires rendering or a stored read beyond M060's existing inputs.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, route change, or query-parameter change. The public HTML bodies change only in presentation text and markup order; every published figure, window, disclosure, and offering stays the same. Eligible public responses keep `ETag`, `If-None-Match`, `304`, and `Cache-Control: no-cache`; a deployment's code-only presentation change now produces a new validator, which is the intended compatibility correction. Ineligible, session-bearing, member, registration, sign-in, and console responses keep their current headers. `local` behavior and the public statistics cache and read budget are unchanged. Display names are resolved only for already-published identifiers; no API response or published set changes.

## 10. Required tests

- `cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_model_pages -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_benchmarks -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_site_markdown_pages -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1`
- `cargo test --manifest-path rust/Cargo.toml --test dashboard_public_model_page -- --test-threads=1`
- Focused Rust tests for the methodology placeholder, footer columns, benchmark scalar identity, plan-limit window scope, model section order, display-name fallback, metric-strip layout, block-link target, and presentation-revision tag change.
- `uv run pytest tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_theme.py tests/tooling/test_public_site_appearance.py tests/tooling/test_public_site_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_model_pages.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_pricing.py -q --tb=short --maxfail=1`
- Browser measurement (through the approved browser tool) at 390x844, 1280x800, 1600x900, and 1920x1080: make no claim for 768/1024 or real devices, which the audit did not cover.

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

- `architecture/deep-dive-dashboard.md` — state the public metric strip behaviour, sticky first table column, 44px block-link targets, display-name fallback, presentation revision, and unchanged public palette derivation.
- `docs/deployment.md` — state that eligible public HTML revalidates with a presentation revision and that offers and rates are re-read on every request.
- `plans/subsystems/public-deployment-roadmap.md` — M061 milestone row and closure wording when the milestone closes.

## 13. Acceptance criteria

- The literal `{}` is gone from every public route and the methodology sections begin with their headings; Troubleshooting is in Product beside Documentation.
- Browser-measured comparison geometry at 390, 1280, 1600, and 1920 keeps each label with its select; the plan-limit phrase places the window over every cap with the same three figures.
- The same benchmark score renders as the same scalar text on the model, comparison, and statistics pages; every published model's display name is consistent across directory, model, comparison, statistics, and pricing, and a non-published identifier keeps its identifier.
- The model page renders the fact sheet before the daily traffic; every metric strip has no orphan or separated wrapped unit, values share a baseline, and the phone layout is two columns with an odd last metric spanning both.
- Breadcrumb, directory row, and registration sign-in block links measure at least 44px high; the member landing header plus navigation occupies no more than 220px of the first 844px at 390; navigation remains scrollable; wide public/member tables keep their first column visible while scrolling.
- A code-only public presentation change changes the `PageValidator` tag on the next request; M060's stored-input invalidation, `304` path, security headers, acquisition counts, and excluded-handler matrix are unchanged; every bundled theme's public palette digest and the 52-variable set are unchanged.
- The focused public-surface targets, the tooling guards, the full serial workspace suite, strict Clippy in both profiles, the no-default check, and the tooling suite pass.

## 14. Stop conditions

Stop and report rather than improvise when:

- a change would alter the public palette derivation or output, the theme variable vocabulary, or a bundled theme's colours, or would require a new palette colour;
- a change would need a script, third-party asset, web font, CSP relaxation, client-side interaction, or a new route or query parameter;
- a change would alter a published figure, window, methodology meaning, disclosure boundary, offering membership, or stored value, or would cache `listed_plans` or `public_rates`;
- a change would weaken M060's validator eligibility, acquisition bounds, `304` behavior, security headers, or add a TTL or stale window;
- a display-name lookup would expose a non-published identifier or change the published set;
- making a validator track a code-only presentation change would require rendering on a `304` or a process-local cache;
- the required browser measurement cannot be performed: do not claim geometry, target size, or contrast, and record the unverified item instead;
- exposing `group_digits` would widen it beyond `crate::server`, or the shared form-field rule would change an existing public layout outside the named fields.

## 15. Closure evidence required

- Rendered markup captures for every affected public route showing no `{}`, the footer column membership, the methodology order, the benchmark scalar, the display names, and the plan-limit phrase.
- Browser measurements at 390x844, 1280x800, 1600x900, and 1920x1080 for the comparison form, metric strips, block links, header/nav height, sticky first column, and document overflow; record the exact viewport and what was measured.
- Focused Rust and tooling test results, including a deliberate-revert demonstration for each new guard.
- The public palette digest result for all bundled themes, the 52-variable result, and M060's `304`/invalidated/excluded-handler matrix results.
- Documentation updates with references; no closure record is edited.

## 16. Handoff notes

- `rust/src/public_site.rs` owns `SITE_CSS` and the public palette projection; `rust/src/server/public_site.rs` owns the public renderers and `PageValidator`; `rust/src/server/registration.rs` owns the public registration document. Do not move SQL into the server module or duplicate a renderer.
- `theme_variables` stays the seed/pill table; `public_palette` keeps reading it; the public palette digest must be captured before any change and stay identical. Do not change the public palette to satisfy a console or member need.
- `group_digits` is exposed to `crate::server` only for Public deployment M062; do not make it crate-public. The shared `.form-field`/`.form-stack`/`.field-help` rules are stylesheet-only; M062 uses them without editing `SITE_CSS`.
- Keep M060's acquisition counts, fresh validators, and excluded-handler matrix; the presentation revision adds a code input to the same tag, not a cache or TTL. Every handler still recomputes from the request's inputs.
- Use the approved browser tool for geometry and computed styles; source assertions are only structural guards and do not replace the measured acceptance. The audit's 390 emulation is not a real device and it did not test 768/1024; do not claim either.
- Run Rust tests serially (`--test-threads=1`); keep the dirty submodule untouched; do not stage, commit, or push; do not edit any closure record. Public deployment M062 is blocked on this milestone's closure.
