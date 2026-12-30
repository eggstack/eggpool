# Public Deployment Milestone 64 — Public statistics model-label corrective

Status: implemented

Repository baseline: `7d55460e` (branch `feat-auto-20261217-281a7a49`), schema head v88.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-64--public-statistics-model-label-corrective`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state`

Corrective authority:

- Corrective over Public deployment M061 (`plans/implementation/public-deployment/061-public-surface-presentation-corrective.md`). M061's accepted scope and implementation remain as written; this milestone closes the remaining published-model display-name inconsistency its acceptance criterion names.
- M012 (`plans/implementation/public-production/012-public-presentation-milestone-closure.md`) is closure-only and stops on an unmet acceptance criterion; it records the finding and registers this corrective instead of editing the public renderer during its closure sweep.
- The source browser measurement is the M012 closure sweep against the local fixture instance at `/tmp/eggpool-m012/evidence-public.json` and the served `/site/stats?period=30d` body (external, uncommitted). The leaderboard and *By model* rows read `Northstar Sonnet`/`Northstar Haiku`/`Northstar Opus` while the daily chart's aligned table headers, legends, tooltips, and aria-labels read `northstar-sonnet`/`northstar-haiku`/`northstar-opus`.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 13 (profile separation/public disclosure) and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — no unmeasured capacity, performance, or throughput claim.
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven panels, new framework, or replacement storage architecture.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — public information experience, the script-free public surface, and the public content security policy.
- Accepted: `plans/adrs/ADR-0029-per-model-figures-a-leaderboard-and-methodology.md` — the statistics page's figures, leaderboard, methodology, and disclosure boundary.
- Accepted: `plans/adrs/ADR-0036-the-declared-public-model-offering.md` — publication is not admission; a display name resolves only for an identifier already in the published offering, with the identifier as fallback.
- Accepted: `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md` — the public palette and type system stay unchanged.
- No new ADR: the correction applies the existing label resolver to the already-published statistics chart labels; no figure, window, route, query, offering row, or disclosure boundary moves.

Primary class: polish

## 1. Objective

Apply the existing `published_model_label` resolver to the public statistics daily-traffic chart series so the aligned table's column headers, the chart legend's names, the bucket tooltip lines, and the bucket aria-label descriptions read the display name for an already-published model and the identifier otherwise — matching the statistics leaderboard, the *By model* table, the model directory, the model page, the comparison page, and the pricing rates. No figure, window, methodology sentence, disclosure boundary, published offering, route, query, palette colour, stylesheet, script, asset, or schema changes.

## 2. Why this milestone is ready

Public deployment M061 is implemented at commit `c6b9adfc`; its acceptance criterion `every published model's display name is consistent across directory, model, comparison, statistics, and pricing, and a non-published identifier keeps its identifier` fails on the statistics daily chart. The required resolver `published_model_label` already exists, `render_stats_sections` already receives the published offering, and the chart helpers are private renderers in the same module. M012 is closure-only, so it records the finding and registers this corrective. No dependency and no new decision record is required.

## 3. Current implementation evidence

- `rust/src/server/public_site.rs:980-985` defines `published_model_label`, which returns `models.display_name(model_id)` for a published identifier and the identifier when the offering is absent or does not hold it.
- `rust/src/server/public_site.rs:3961-3982` is `render_stats_sections`, which already receives `published: Option<&PublishedModels>` and passes it to the leaderboard, *By model*, and benchmark sections; `:3978` calls `render_period_traffic(stats)` without the offering.
- `rust/src/server/public_site.rs:4294-4356` is `render_period_traffic`; it builds the series and calls `build_stats_chart` and `render_aligned_table` without `published`.
- `rust/src/server/public_site.rs:4658-4663` renders aligned-table column headers with the raw `model` identifier; `:4804-4820` pushes the raw model into the tooltip breakdown; `:4982-4987` renders the legend name with the raw model; `:4944-4953` builds the spoken bucket description from that same breakdown.
- `rust/src/server/public_site.rs:5013-5030` (`chart_series`) returns model identifiers as the chart series keys; the same identifiers are needed for `bucket_model_value` matching.
- `rust/src/public_site.rs:63` pins `PUBLIC_PRESENTATION_REVISION`, and `tests/tooling/test_public_page_validators.py:65-94` recomputes the digest from `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs` with the revision line normalized out.
- `rust/tests/public_site_stats_interaction.rs:409` and `:436` expect `m029-probe-model` in the aligned table and spoken description of a fixture with no published offering, which stays correct through the identifier fallback.
- `architecture/deep-dive-dashboard.md:262-265` names the directory, model page, comparison page, statistics leaderboard, and pricing rates as resolver readers.

## 4. Invariants that must not regress

- A display name resolves only for an identifier in the current published offering; an absent or non-published identifier renders its identifier; the published set never changes.
- Every published figure, statistics window, methodology sentence, chart geometry, series selector, CSS class, and disclosure boundary stays unchanged; every published figure remains text in the aligned table.
- No public stylesheet (`rust/src/public_site.rs::SITE_CSS`), palette colour, font, asset, script, third-party asset, route, query parameter, stored value, schema, migration, configuration leaf, or dependency changes.
- The script-free public surface and its content security policy stay intact.
- The public palette digest over every bundled theme and the 52-variable theme vocabulary remain unchanged.
- M061's methodology headings, footer column membership, benchmark scalar, plan-limit phrase, model section order, metric strip, 44px block links, compact shell, sticky first column, and presentation revision keep their behavior; M060's validator/acquisition/`304`/excluded-handler matrix stays intact.
- The leaderboard, *By model*, directory, model page, comparison page, and pricing rates keep their existing display names and fallback behavior.

## 5. Scope

### In scope

- Thread `published: Option<&PublishedModels>` from `render_stats_sections` into `render_period_traffic` and its chart helpers.
- Use `published_model_label` for the aligned table's column labels, the chart legend names, the tooltip breakdown lines, and the bucket aria-label descriptions, while keeping model-id matching and the segment indexes unchanged.
- Update `PUBLIC_PRESENTATION_REVISION` to the recomputed normalized digest after the renderer changes.
- Focused tests for a published model with a display name, a published model with no display name, and a non-published identifier; current browser measurements at 390x844 and 1280x800; the display-names documentation sentence.

### Explicitly out of scope

- Any change to a public figure, window, methodology, disclosure sentence, offering membership, route, query, form field, stored value, schema, migration, configuration leaf, or dependency.
- Any stylesheet edit, palette colour, font, script, or third-party asset; any new chart behavior, tooltip, or legend.
- Any change to the directory, model page, comparison page, leaderboard, *By model* rows, pricing rates, or member surface.
- Closing M061 inside this milestone; M061 closes through its own closure record after this corrective lands.

## 6. Required production changes

- `rust/src/server/public_site.rs`: change `render_period_traffic` to take `published: Option<&PublishedModels>`; compute the labelled series once via `published_model_label` alongside the model-id series; pass the labels into `render_aligned_table`, `build_stats_chart`, and `render_chart_legend`; use the label in the aligned table's `<th scope="col">` text, the legend `site-legend-name` text, the tooltip breakdown line, and the bucket description; keep model-id matching for values, series selection, and segment classes.
- `rust/src/public_site.rs`: update `PUBLIC_PRESENTATION_REVISION` to the digest the tooling guard computes over the three presentation sources.
- `rust/tests/public_site_stats_period.rs` (or the statistics interaction target): add a focused test that a published model with a display name reads that name in the aligned table header, legend, tooltip, and spoken description; a published model with no display name and a non-published identifier read their identifiers; and the published offering is unchanged.
- `architecture/deep-dive-dashboard.md`: extend the display-name sentence to say the statistics daily-chart table, legend, tooltip, and spoken description also read the resolver.

## 7. Ordered work packages

### Work package A — Resolve the statistics chart labels

Intent: make the statistics chart name a published model the same way the rest of the page does.

Required changes:

- Thread the published offering through `render_period_traffic` and use the existing resolver for every visible and spoken series label; keep the model identifiers for value lookup and segment classes.

Acceptance evidence: rendered `/site/stats?period=30d` shows display names in the aligned table headers, legend, tooltip lines, and bucket aria-label for published models with display names, and identifiers for a non-published identifier; the figures, captions, classes, and series order are unchanged.

### Work package B — Tests and presentation revision

Intent: pin the label behavior and keep the public validator's code-owned revision honest.

Required changes:

- Add the focused label tests (display name, published-without-name, non-published identifier) and assert the offering set is unchanged.
- Update `PUBLIC_PRESENTATION_REVISION` to the recomputed digest; run `tests/tooling/test_public_page_validators.py` and the public statistics guards.
- Demonstrate the new test failure by temporarily reverting the resolver call, then restore.

Acceptance evidence: the focused tests and `uv run pytest tests/tooling/test_public_page_validators.py tests/tooling/test_public_stats_interaction.py -q --tb=short --maxfail=1` pass; the revision guard passes; a deliberate revert fails the focused test.

### Work package C — Browser measurement and documentation

Intent: confirm the rendered page and keep the written presentation rules accurate.

Required changes:

- Measure `/site/stats?period=30d` at 390x844 and 1280x800 through the in-app Browser wrapper: display names in aligned table headers, legend, tooltip/aria-label, overflow, and page height.
- Update the display-names sentence in `architecture/deep-dive-dashboard.md`.

Acceptance evidence: both viewports report zero document overflow and the display names in the chart labels; the architecture text names the statistics daily chart among the resolver's readers.

## 8. Failure, cancellation, restart, contention semantics

- A failed published-offering read keeps the existing fallback: the identifier is shown, as `site_stats` already logs when labels are unavailable.
- Rendering stays pure: no request state, cache, migration, or persistence is added; restart loses nothing.
- Cancellation drops the rendered string with no cleanup; no lock is held across rendering.

## 9. Compatibility and migration

No migration, schema change, configuration leaf, route change, query change, stored value change, or API response change. A code-only presentation change moves `PUBLIC_PRESENTATION_REVISION` so an eligible public HTML validator changes on the next request and a matching `If-None-Match` becomes a whole `200`, while an unchanged revision with unchanged inputs still answers `304`; M060's acquisition counts, excluded-handler matrix, and security headers are unchanged. The public palette digest and 52-variable vocabulary are unchanged, and no public stylesheet byte moves.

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
- The focused display-name label tests through the statistics fixture.
- `uv run pytest tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_theme.py tests/tooling/test_public_site_appearance.py tests/tooling/test_public_site_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_model_pages.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_pricing.py -q --tb=short --maxfail=1`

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

## 12. Documentation updates

- `architecture/deep-dive-dashboard.md` — update the display-names bullet so the statistics daily-chart aligned table, legend, tooltip, and spoken description read `published_model_label` alongside the leaderboard, *By model* rows, directory, model, comparison, and pricing rates.
- `plans/subsystems/public-deployment-roadmap.md` and `plans/registry.md` — milestone row, status, and closure state.

## 13. Acceptance criteria

- The statistics daily-chart aligned table column headers, chart legend names, tooltip lines, and bucket aria-label descriptions read the display name for a published model with a display name, the display name or identifier fallback for a published model with none, and the identifier for a non-published identifier; the published offering set is unchanged.
- Every figure, caption, window, methodology sentence, chart geometry, series order, segment class, and disclosure boundary is unchanged; every figure remains text in the aligned table.
- `PUBLIC_PRESENTATION_REVISION` matches the tooling digest; an unchanged revision with unchanged inputs still answers `304`, and a code-only presentation change turns a matching request into a whole `200`; M060's acquisition counts, excluded-handler matrix, and security headers are unchanged.
- The public palette digest, 52-variable vocabulary, stylesheet bytes, asset manifest, script-free policy, routes, queries, and stored data are unchanged.
- The focused statistics tests, the public-surface tooling guards, the full serial workspace suite, strict Clippy in both profiles, and the no-default check pass.
- Browser measurement at 390x844 and 1280x800 records zero page overflow and the resolved labels on `/site/stats?period=30d`.

## 14. Stop conditions

Stop and report rather than improvise when:

- a change would alter a published figure, window, methodology sentence, disclosure boundary, route, query parameter, or offering membership;
- a change would require a public stylesheet edit, a palette colour, a font, a script, a third-party asset, or a new chart behavior;
- a label change would alter the chart's series order, segment classes, geometry, or overflow behavior beyond the corrected names;
- a display-name lookup would expose a non-published identifier or change the published set;
- the browser measurement cannot be performed: do not claim the label, overflow, or height result, and record the unverified item instead.

## 15. Closure evidence required

- Rendered markup capture of `/site/stats?period=30d` showing the display names in the aligned table headers, legend, tooltip lines, and bucket aria-label, with the identifier fallback for a non-published identifier.
- Browser measurements at 390x844 and 1280x800: display names, zero document overflow, and page height.
- Focused Rust test results, including a deliberate-revert demonstration, and the existing statistics/public-surface target results.
- The presentation-revision tooling guard result, the public palette digest and 52-variable results, and M060's validator/`304`/excluded-handler matrix result.
- Documentation update with references; no closure record is edited.

## 16. Handoff notes

- Keep model-id matching in `chart_series`, `bucket_model_value`, and `bucket_total`; resolve labels only for display. The existing `m029-probe-model` interaction test stays valid because its fixture holds no published offering.
- `PUBLIC_PRESENTATION_REVISION` is recomputed by `tests/tooling/test_public_page_validators.py` from the three normalized presentation sources; update it in the same change as `rust/src/server/public_site.rs`.
- Do not edit `rust/src/public_site.rs::SITE_CSS` or the chrome classes; the SVG label width already truncates through `truncate_label`.
- The public-deployment M061 closure record is written only after this corrective closes; name this milestone's closure baseline in it.
- Run Rust tests serially (`--test-threads=1`); do not stage, commit, or push unless the task asks; do not edit any closure record.
