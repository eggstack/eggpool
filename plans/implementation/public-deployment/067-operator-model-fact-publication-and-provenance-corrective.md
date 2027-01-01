# Public Deployment Milestone 67 — Operator model-fact publication and provenance corrective

Status: implemented

Repository baseline: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`), schema head v91.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-67--operator-model-fact-publication-and-provenance-corrective`

Corrective authority:

- Corrective over Public deployment M048 (`plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`) and its closure (`plans/closure/public-deployment/048-status.md`), M049 (`plans/implementation/public-deployment/049-the-model-directory-and-the-pages-it-lists.md`) and its closure (`plans/closure/public-deployment/049-status.md`), and M051 (`plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`) and its closure (`plans/closure/public-deployment/051-status.md`). Their accepted nine fact keys, five classes, offering boundary, script-free rendering, and operator supply path stay as written; this milestone corrects the publication, provenance, limit-source, and console-form gaps left open.
- The source findings are the model-metadata review at the baseline above: operator-supplied display names do not reach the public projection; `Fact.source` exists but is not shown on the public fact sheet; effective limit sources are left unknown or conservative instead of naming the supplier; and the console facts form is unreachable for a known catalog model without a canonical row and tells the operator that every field is publicly published.

Unclosed findings:

1. `rust/src/public_model_facts.rs::model_facts` resolves a display name from the routing-policy metadata overlay or the catalog row only. `rust/src/server/public_site.rs::PublishedModels` carries neither stored `model_info_overrides.display_name` nor configured `[model_info.overrides].display_name`; `published_page_inputs` never reads the stored override display name. An operator name written through the CLI or console facts form can therefore be absent from the public fact sheet, directory, comparison, statistics label, and pricing-page labelling, while the console shows it.
2. A selected operator-supplied display name is classified as `OperatorDeclaration` only when it came from the routing-policy overlay; the stored and configured operator paths need the same existing operator class and precedence without inventing a new class.
3. `Fact.source` (`rust/src/public_model_facts.rs:141-143`) is computed and carried but `render_model_facts` (`rust/src/server/public_site.rs:3046-3061`) renders only fact, value, kind, and definition, so a reader cannot see the source the contract says each fact states.
4. Effective limit provenance is false or lost: `parse_limits` (`rust/src/catalog/cache.rs:1396-1419`) parses values without setting sources (leaving the default `unknown`); `get_effective_limits` (`:1043-1076`) hardcodes `conservative` on every merged minimum; `limit_source` (`rust/src/public_model_facts.rs:411-439`) maps only a few tokens and omits `provider_catalog`, `catalog`, and `static_config`/`operator` variants as appropriate. A catalog-derived or operator-overridden limit can be published with the wrong provenance.
5. `rust/src/server/dashboard/routes.rs:124-155` calls `show_model_info` and passes `Option` to `render_model_detail`; `render/models.rs:246-264` returns `Model info not available.` before rendering observations or the facts form, so an existing catalog model without a canonical row cannot be given its first operator fact from the console. The prefill also cannot come from the override row when the canonical row is absent.
6. `render_model_facts_form` (`rust/src/server/dashboard/render/models.rs:272-298`) says `These facts are published on the model's public page`, although only the display name (when offered) and benchmark rows are public facts; family, license, and operator note are console/CLI metadata, not public fact keys, and the visibility control hides all benchmark sources for a model rather than one source. The copy must state what is published, that blank leaves the value unchanged, that hidden rows stay stored and can be republished, and that publication grants no access.
7. Because M064's published-model label resolver delegates to `PublishedModels::display_name`, the same missing operator source makes the statistics chart labels and every other public label disagree with an operator display name.

Why verification missed them:

- M048 tests checked `model_facts` with catalog and overlay inputs and verified the class for those paths; no test posted an operator display name through the console/CLI and read it back through the public directory, model, comparison, statistics, and platform labels.
- M051 tested the store, the merge, and the public benchmark rendering, not the public projection's read of `model_info_overrides.display_name` or configured model-info overrides.
- Limit-source tests checked `limit_source` string mapping in isolation and did not drive parsed catalog rows through `parse_limits`, the multi-provider minimum merge, and `apply_overrides` before rendering the fact sheet.
- Fact-sheet tests asserted keys, values, classes, and definitions, but did not require `Fact.source` to be displayed.
- The console form test used an existing canonical row and checked the administrator/CSRF fence; it did not exercise a catalog model with no canonical row or assert the truthfulness of the publication/visibility copy.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 8 (secret-free diagnostics), 13 (profile separation/public disclosure), and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — bounded reads and no per-model query fan-out; no unmeasured capacity claim.
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven panels, new framework, or replacement storage architecture.
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md` — decisions 7–10 fix fact classes, the author map, bounded single-read pages, and excluded facts; publication is not admission. The milestone keeps the five existing classes and nine existing facts; an operator-supplied display name uses the existing operator-declaration class, and a catalog display name stays upstream catalog.
- Accepted: `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md` — per-model pages and comparison select the published offering; display names and facts stay consistent across them.
- Accepted: `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` — attribution, hiding, and freshness; hiding all benchmark sources for a model keeps its existing meaning and rows are retained.
- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`, `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`, `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`, and `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` — the public surface stays script-free on its existing palette, type system, assets, and content security policy.
- No new ADR: the correction applies existing fact classes and definitions, renders existing provenance, repairs existing limit-source bookkeeping, and corrects an existing admin form. If implementation review concludes that classifying an operator-supplied display name as `OperatorDeclaration` changes ADR-0036 decision 7's class assignment rather than applying its existing class, stop and report; do not silently relabel the operator name as upstream catalog or invent a sixth class.

Primary class: capability

## 1. Objective

Make the published model facts truthful end to end: the public projection uses the operator's display name under one documented precedence and shows existing fact provenance; effective limits carry the source of the value actually chosen, including multi-provider minima and operator overrides; and an administrator can open and prefill the console facts form for any existing catalog model without a canonical row while the form's copy states accurately what is public, what blank means, what hiding covers, and that publication grants no access. The nine published fact keys, five classes, offering boundary, script-free public surface, and existing read bounds stay unchanged.

## 2. Why this milestone is ready

There are no hard dependencies. Public deployment M048, M049, M051, and M064 are implemented and closed; ADR-0036 is accepted; the model-info store, configured overrides, routing-policy overlay, pure fact projection, public page inputs, public renderers, benchmark hide read, and administrator-fenced facts route all exist. The stored override row and configured override are already owner data; this milestone reads them through the existing bounded acquisition and keeps the existing nine-fact and five-class vocabulary. It coordinates softly with M066's local materialization (which seeds configured display names into canonical rows) and M068's member display-name rendering (which should reuse the same shared precedence); neither is a hard dependency.

## 3. Current implementation evidence

- `rust/src/public_model_facts.rs:81-118` holds the nine fact definitions and one-sentence meanings; `:141-143` gives `Fact` a `source: Option<String>`; `:177-205` defines `ModelFactInput` with `display_name` from the catalog and an `overlay` from routing policy; `:210-325` resolves the display name as overlay then input display name and assigns `OperatorDeclaration` only for the overlay, otherwise `UpstreamCatalog`.
- `rust/src/server/public_site.rs:837-856` defines `PublishedModels` with catalog rows, rates, authors, overlays, limits, capabilities, and source metadata but no stored/configured operator display-name map; `:871-890` builds `ModelFactInput`; `:909-920` resolves `display_name` through `fact_line`; `:1114-1190` reads policy overlay and effective limits and calls `published_page_inputs`; `:3046-3061` renders the four-column fact table without `fact.source`.
- `rust/src/db/domains/public_read_models.rs:46-125` performs `published_page_inputs` in one gate acquisition and returns early with no benchmark read for `PublishedRead::Directory | PublishedRead::Sitemap`; any new stored display-name read must join this acquisition without adding per-model queries or a benchmark read to those two reads.
- `rust/src/operations/model_info_facts.rs:244-338` writes operator facts only for an existing catalog model, requires at least one update, treats blank as absent, writes canonical detail/provenance and the `model_info_overrides` family/display_name/notes/hide flag in one transaction; `rust/src/db/domains/model_info_facts.rs:64-205` fences the model existence check, creates `manual_override` when no canonical row exists, writes overrides, and audits.
- `rust/src/operations/operator.rs:388-421` merges configured `[model_info.overrides].display_name` into canonical rows, preferring the stored override; `rust/src/db/domains/public_stats.rs` reads `model_info_overrides.hide_benchmark_sources` (all sources for a model) and canonical detail for benchmarks.
- `rust/src/catalog/cache.rs:90-112` initializes limit sources to `unknown`; `:676-696` seeds static-config sources; `:1043-1076` merges provider rows by minimum and hardcodes `conservative`; `:1242-1302` applies provider/global overrides with `provider_override`/`global_override`; `:1396-1419` parses limits from persisted capabilities/source metadata without setting sources. `rust/src/catalog/refresh.rs:1195-1255` sets override/upstream/unknown sources during refresh.
- `rust/src/public_model_facts.rs:411-457` maps only `static_config`, `global_override`, `provider_override`, `conservative`, and `upstream_metadata`, and always gives an unknown value the upstream-catalog class; `rust/src/server/dashboard/render/models.rs:246-298` early-returns for missing canonical info and prints the inaccurate publication copy in `render_model_facts_form`; `:308-326` maps status; `routes.rs:124-155` only builds the admin+CSRF form token when a session is an administrator; `rust/tests/dashboard_public_model_page.rs:194,213` asserts the public read-only dashboard shows no `Operator facts`.
- `rust/src/server/dashboard/model_facts.rs` validates admin/CSRF, treats blank fields as unchanged, supports facts/benchmark/clear-benchmark actions, and redirects; `rust/src/server/public_site.rs` renders public facts and compares; `rust/src/public_site.rs:63` pins `PUBLIC_PRESENTATION_REVISION`, hashed by `tests/tooling/test_public_page_validators.py` over the public presentation sources.
- Existing guards: `tests/tooling/test_public_model_fact_definitions.py` pins nine one-sentence definitions and keys; `tests/tooling/test_public_model_facts.py` pins classes, unknown/not-priced, forbidden facts, and the directory no-benchmark read; `tests/tooling/test_public_model_pages.py` pins the offering bound, one acquisition, and unpublished 404; `tests/tooling/test_public_page_validators.py` pins the revision digest.

## 4. Invariants that must not regress

- The nine published fact keys and their one-sentence definitions stay exactly as defined in `rust/src/public_model_facts.rs`; the five existing classes and their labels stay unchanged; no new fact key, class, public route, query, stored value, schema, migration, or configuration leaf is introduced.
- A displayed name resolves only for an identifier in the current published offering: routing-policy metadata overlay > stored `model_info_overrides.display_name` > configured `[model_info.overrides].display_name` > catalog row; an unpublished identifier keeps its identifier/no-reflected-page behavior. Blank/whitespace values are absent and never override a later source.
- Operator-supplied display names use `OperatorDeclaration`; catalog display names stay `UpstreamCatalog`; source values are escaped and truthfully displayed; no fact source is fabricated or silently dropped when present.
- Limit provenance names the actual supplier of the chosen value after parsing, multi-provider minimum merge, and override application; deterministic tie behavior never depends on hash iteration order; overlay values are operator, provider/catalog values are catalog, and missing/unrecognized values stay unknown. Unknown is never zero and no new fact class is invented.
- Publication remains separate from admission: offering membership, authorization, routing, discovery, and `/v1/models` stay unchanged; publication grants no access.
- The benchmark hide flag keeps hiding every benchmark source for that model while retaining rows; republishing keeps rows and restores publication; the fact sheet and benchmark panel continue to read one set of rows.
- Public reads remain bounded with fixed query count and one gate acquisition; no per-model query; the directory and sitemap perform no benchmark read; the public surface stays script-free under its content security policy with no new palette colour, font, stylesheet asset, or third-party asset.
- The administrator facts form remains session/administrator-fenced, CSRF-checked, blank-unchanged, model-existence checked, and audited; a public/read-only dashboard never renders it; an unknown model is refused.
- M060's validator, `304`, acquisition bounds, and excluded-handler matrix stay intact; `PUBLIC_PRESENTATION_REVISION` matches the recomputed digest after any hashed renderer edit.

## 5. Scope

### In scope

- Extend the pure fact projection and public published-model inputs to carry stored and configured operator display names, resolve them under the documented precedence for all public labels/facts, and give operator-selected names the existing operator class.
- Render `Fact.source` visibly and truthfully in the public fact sheet using existing quiet typography/styles, without adding a fact column/key/class or palette/asset; update the presentation revision when hashed public sources change.
- Correct limit-source bookkeeping in catalog parsing, effective-limit merge, override application, and public `limit_source` mapping, with deterministic minimum-supplier selection.
- Make the admin facts form reachable and prefilled from canonical/override facts for an existing catalog model without a canonical row; correct its copy about public facts, blanks, benchmark visibility, and access; preserve the administrator/CSRF fence and read-only dashboard behavior.
- End-to-end tests from an operator form/CLI write to public page rendering, pure/unit provenance tests, dashboard tests, tooling guards, documentation updates, and presentation digest update.

### Explicitly out of scope

- Any new public fact, class, definition, route, query parameter, JSON response, stored setting, schema, migration, or configuration leaf.
- Changes to the model-info lifecycle, TTLs, configuration retirement, CLI behavior, or CLI documentation (M066/M069); member `/my-account/models` presentation (M068); benchmark acquisition/fetchers (still deferred); or `repair_model_info`.
- Changing the offering boundary, fact-sheet column contract, unknown/not-priced text, public palette/type system, scripts, fonts, or assets.
- Reopening M048, M049, M051, or M064; their closure records stay unchanged.
- Expanding the admin form to unknown models or to non-administrators, or adding a new operator metadata field.

## 6. Required production changes

**One shared display-name precedence.** Add a pure helper in the fact module that takes the routing-policy overlay name, stored override name, configured override name, and catalog name, treating blank as absent, and returns the selected name plus whether it is operator-declared. Use this helper in `model_facts` and `model_fact_line`; do not duplicate precedence in renderers. Operator selection sets `FactClass::OperatorDeclaration`; catalog selection stays `UpstreamCatalog`; missing stays the existing unknown behavior.

**Bounded operator display-name inputs.** Extend `ModelFactInput` with the stored and configured operator display-name inputs (or one resolved operator field carrying its provenance) and extend `PublishedModels` with a map keyed by published model id. In `published_models`, read configured `[model_info.overrides].display_name` from the generation config. In `published_page_inputs`, inside the existing single gate acquisition and after the bounded offering is known, read stored `model_info_overrides.display_name` for the published ids (both database backends, portable SQL, bounded by the offering) and include it in `PublishedPageInputs`; do not issue per-model queries and do not alter the directory/sitemap branch that returns before benchmark reads. Propagate the map through `PublishedModels::fact_input`, `model_facts`, `fact_line`, and `display_name` so the directory, per-model pages, comparison, statistics chart labels, and pricing-page labelling all use the same operator-aware label.

**Source rendering.** Extend `render_model_facts` so a fact with a non-empty `Fact.source` displays that source as text in the same fact row using existing quiet public typography/classes (for example a note inside the value or meaning cell), escaped once. Do not add a column, heading, fact key, class, colour, stylesheet asset, or script; a fact with no source renders no fabricated label. If CSS is not needed, leave `SITE_CSS` untouched; update `PUBLIC_PRESENTATION_REVISION` anyway because the public server renderer source changes and the tooling guard hashes it.

**Truthful limit provenance.** In `rust/src/catalog/cache.rs::parse_limits`, record an existing truthful source token whenever a positive limit is parsed from persisted catalog capabilities or provider source metadata (for example `provider_catalog` or `upstream_metadata`; never leave a parsed value's source at `unknown`). In `get_effective_limits`, for each of context/input/output merged from provider rows choose the source of the row that supplies the minimum value under a deterministic provider order (tie broken by stable provider id); if no row supplies a value leave source `unknown`, never blanket `conservative`. Keep `apply_overrides` setting `provider_override`/`global_override` and the refresh resolution setting upstream/unknown as today. Update `rust/src/public_model_facts.rs::limit_source` to map `static_config`, `global_override`, `provider_override`, and `operator` to operator; `upstream_metadata`, `provider_catalog`, `conservative`, and `catalog` to catalog; and absent/`unknown`/unrecognized tokens to unknown. Keep the existing class rule (operator -> `OperatorDeclaration`, otherwise upstream catalog) and do not add a class.

**Admin facts form reachability and copy.** In the dashboard model-detail route, when `show_model_info` returns no canonical row, check the existing catalog model set (bounded read, not a per-model catalog scan) and only for an existing model build a draft from the canonical detail when present or otherwise from the `model_info_overrides` row (family, display name, notes) for prefill; do not synthesize operator values from catalog data. Render the known-model page with the truthful not-yet-materialized note and observations (coordinated with M066), and render the admin+CSRF `Operator facts` form when the session is an administrator. Keep unknown/nonexistent model refusal and the public read-only dashboard without the form. Adjust `render_model_facts_form` to accept the draft rather than requiring a full canonical info object. Correct its copy: display name is published only when the model is in the published offering (and routing-policy overlay takes precedence over stored/configured names); family, license, and operator note are console/CLI metadata and not public fact-sheet keys; blank fields leave existing values unchanged; benchmark visibility hides every benchmark source for that model while keeping rows and can be republished with Published/`--hidden false`; publication grants no access. Keep all input names, actions, CSRF fields, length bounds, POST validation, audit, and redirects unchanged.

**Ownership and security.** No new SQLite/PG connection, query fan-out, cache, or lock. Follow the shared persistence contract (`rust/src/db/` owns SQL); public reads stay bounded and inside the existing acquisition. Preserve the admin-only/CSRF fence and secret-free diagnostics.

## 7. Ordered work packages

### Work package A — Operator display-name precedence and public propagation

Intent: every public label/fact reflects the operator's name truthfully and consistently.

Required changes:

- Add the pure precedence helper and extend `ModelFactInput`/`model_facts`/`model_fact_line`; extend `PublishedModels`, `published_page_inputs`, and `published_models` with stored/configured names; wire all public labels.
- Add unit tests for all four precedence tiers, blank handling, class assignment, unpublished fallback, and no operator name leaking to a non-published identifier; add public-site tests that an operator display name reaches directory, model, comparison, statistics label, and pricing label without a new query or benchmark read.

Acceptance evidence: tests fail on baseline when only a stored/config override is set and pass after the change; nine definitions and five classes stay unchanged; directory/sitemap benchmark-read guard passes.

### Work package B — Render fact provenance

Intent: show the source each existing fact already carries.

Required changes:

- Render non-empty `Fact.source` inside the existing fact table using existing quiet styling; avoid a new column/fact/class/palette/asset; update `PUBLIC_PRESENTATION_REVISION` to the recomputed digest.
- Add rendering tests asserting operator/catalog/unknown limit sources and benchmark source/fact source appear truthfully and are escaped; verify the no-benchmark-read guard and presentation validator.

Acceptance evidence: fact-sheet HTML visibly includes the provenance text for facts that carry it; no key/definition/class/column/palette change; digest test passes.

### Work package C — Effective limit source bookkeeping

Intent: publish the source of the selected limit value rather than a placeholder.

Required changes:

- Set parsed catalog sources, deterministic minimum-source selection in the multi-provider merge, override sources, and complete `limit_source` mapping; cover same-value and different-value provider ties, missing values, operator overrides, and parsed persisted rows.
- Add pure tests in `rust/tests/public_model_facts.rs` and real-path cache tests in `rust/tests/catalog_refresh.rs` or a focused catalog target; assert both source tokens and displayed fact class/source.

Acceptance evidence: a catalog value parsed from capabilities/source metadata carries its catalog token; a multi-provider minimum carries the winning provider's source under deterministic order; an operator override reads operator; no parsed value remains spuriously unknown or blanket conservative.

### Work package D — Console form for known models without canonical rows and truthful copy

Intent: let an administrator supply the first operator fact from the console and understand what publication does.

Required changes:

- Add the bounded catalog-model check and facts draft read to the model-detail route; render the known-model note/observations and admin+CSRF form; prefill only from canonical/override operator values; keep unknown model refusal and read-only dashboard form-free.
- Rewrite the form copy truthfully as specified; keep POST actions, validation, blank-unchanged behavior, audit, and redirects unchanged.
- Extend dashboard tests for known-model-no-row reachability, prefill from override, successful POST creating a manual override, admin/CSRF negative cases, unknown model, and public read-only absence of `Operator facts`.

Acceptance evidence: an administrator opens a known catalog model with no canonical row, sees the form prefilled truthfully, posts a display name/hide flag, and sees the public page and console reflect the new facts; non-admin/public read-only never sees the form; copy names what is and is not published.

### Work package E — End-to-end publication, docs, guards, and registration

Intent: pin the whole write-to-publish path and truthful statements.

Required changes:

- Add end-to-end tests that write through the console/CLI service and read the public pages for display-name precedence/class, visible source, hide-all/republish, and unpublished non-leak; extend existing tooling guards and add a publication/truthfulness guard with a deliberate-revert demonstration; update docs and, when implementation completes, registry/roadmap/closure.
- Coordinate shared `docs/deployment.md` state with M066/M069 and reuse M068's member resolver expectation.

Acceptance evidence: end-to-end tests, digests, tooling guards, and docs pass; deliberate revert fails the guard.

## 8. Failure, cancellation, restart, contention semantics

- A public read that cannot read the stored override display-name map fails closed under the existing published-page fallback behavior (no invented operator name); it does not fall back to a different source silently beyond the established catalog/identifier behavior. The read shares the existing gate acquisition; a canceled read drops its result with no state written.
- Operator writes remain one transaction; failure leaves the previous canonical/override state intact; concurrent writes serialize on the gate/transaction as before. Reads remain snapshot-consistent with the rates/offering acquisition; a write becomes visible on the next request.
- Limit provenance is derived in memory from the current catalog snapshot; restart/reseed reconstructs it from persisted rows and configuration, and no provenance is cached across generations.
- The facts form draft read is bounded and read-only; a missing/invalid canonical JSON or override row yields a truthful blank/partial draft, never a false prefill. Unknown model stays refused. Cancellation writes nothing.
- Rendering changes are pure; no request state is stored. A malformed source string is escaped, not dropped into HTML unescaped.

## 9. Compatibility and migration

No schema or migration: `model_info_overrides` and canonical tables already carry the fields, and the new read is a bounded select inside the existing acquisition. No configuration leaf or default changes; configured `[model_info.overrides]` is already parsed. No public API/route/query/fact-key/class changes; the fact sheet gains visible provenance text for facts that already carry a source. Existing stored operator names become visible on the next public request without backfill, and an absent operator name keeps the previous catalog/identifier behavior. The admin form gains a reachable draft path for existing models but keeps the same POST route and field names. No existing closure record or plan is rewritten.

## 10. Required tests

Serial (`--test-threads=1`) Rust targets and tooling:

- `rust/tests/public_model_facts.rs`: display-name precedence (overlay > stored override > configured override > catalog), blanks, class; `limit_source` mapping for every token; unknown/not-priced; fact definitions unchanged; source presence.
- `rust/tests/catalog_refresh.rs` and/or catalog cache tests: parsed limit sources from capabilities/source metadata; multi-provider minimum source with deterministic ties; global/provider override sources; effective limit source observed through the public fact input.
- `rust/tests/public_site_models.rs`, `rust/tests/public_site_model_pages.rs`, `rust/tests/public_site_benchmarks.rs`, `rust/tests/public_site_stats_leaderboard.rs` (or statistics target): operator display name reaches directory/model/comparison/statistics labels; fact `source` rendered visibly; hidden benchmarks hide all sources, rows remain, republishing restores; unpublished identifier stays not-found/no-reflected page; no extra benchmark read for directory/sitemap.
- `rust/tests/dashboard_public_model_page.rs` and dashboard form tests: known catalog model without canonical row opens with truthful note/observations/form; prefill from override; POST creates manual_override and public page reflects it; admin/CSRF denial; unknown model refused; public read-only dashboard has no `Operator facts`; copy assertions.
- `tests/tooling/test_public_model_fact_definitions.py`, `test_public_model_facts.py`, `test_public_model_pages.py`, `test_public_page_validators.py`, and a new or extended `tests/tooling/test_model_fact_publication.py`: pin the nine keys/definitions and five classes unchanged, public source rendering, correct form copy, precedence/class rules, and directory no-benchmark read; demonstrate a deliberate revert fails the guard; update `PUBLIC_PRESENTATION_REVISION` digest.
- Existing `rust/tests/model_info_facts.rs` and `operations_o007` operator service tests stay passing; no CLI syntax changes in this milestone.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_model_facts --test public_site_models --test public_site_model_pages --test public_site_benchmarks --test dashboard_public_model_page --test public_site --test catalog_refresh -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Do not claim a command in the closure record unless it was actually run.

## 12. Documentation updates

- `docs/deployment.md`: correct the fact-sheet/provenance/display-name/visibility paragraphs in the Model information region; state that an operator display name applies only to a published model with routing-policy overlay precedence over stored/configured model-info overrides, that fact sources are shown, what hiding covers (all benchmark sources for one model, rows retained), and that publication grants no access. Edit only this region; M066 owns lifecycle/config paragraphs and M069 owns CLI examples.
- `architecture/deep-dive-dashboard.md`: update the public model directory/display-name/fact-sheet and console model-info form sections to reflect operator display-name precedence, visible provenance, and the facts form's reachability/truthful copy; keep the member surface section for M068.
- `architecture/deep-dive-model-info.md`: update the operator paths/provenance description for the operator display-name source and effective limit provenance as coordinated with M066's lifecycle rewrite.
- `rust/config.example.toml`: only if the `[model_info.overrides]` display-name comment needs the public precedence clarification; coordinate with M066's template edits.
- `AGENTS.md`: update the public fact/fact-sheet/model-info convention bullet if needed to state operator display-name precedence, visible source provenance, limit-source truthfulness, and truthful facts-form copy without adding new facts or classes.
- `plans/subsystems/public-deployment-roadmap.md` and `plans/registry.md`: status/closure when implemented; no closure record is created by this plan.

## 13. Acceptance criteria

- A stored or configured operator display name appears on all public model labels/facts for a published model under overlay > stored override > configured override > catalog precedence, with `OperatorDeclaration` class; blanks are ignored; a catalog name stays `UpstreamCatalog`; an unpublished identifier is not reflected.
- Every fact with a non-empty `Fact.source` displays that source visibly and escaped in the public fact sheet; no new fact key, class, column, palette colour, script, or asset exists; the presentation revision digest matches.
- Effective context/input/output limits publish the correct source after parsing, minimum merge, and overrides; multi-provider ties are deterministic; no catalog-parsed value is falsely unknown and no merged value is falsely blanket conservative; operator overrides read operator.
- An administrator can open the console facts form for an existing catalog model without a canonical row, see truthful prefill, and save a display name or visibility change that reaches the public page through the existing audited route; the copy correctly states public vs non-public fields, blank-unchanged, all-source benchmark hiding with rows retained/republishable, and publication-not-access.
- Public/read-only dashboard still shows no operator form; unknown models are refused; admin/CSRF fences, blank-unchanged behavior, and audit remain intact.
- The nine fact definitions, five classes, offering bound, one-acquisition fixed-query public read, directory/sitemap no-benchmark read, M060 validator/304 behavior, and `/v1/models` stay unchanged; focused, full serial, no-default, Clippy, tooling, and doc checks pass as recorded.

## 14. Stop conditions

Stop and report rather than improvise when:

- the correction would need a new public fact key, fact class, definition, route, query, schema, migration, configuration leaf, cache, or additional per-model query;
- classifying an operator-supplied display name as `OperatorDeclaration` would change ADR-0036 decision 7's assignment rather than apply its existing class; do not relabel it upstream catalog or invent a class;
- the display-name read cannot fit the existing bounded single acquisition or would add a benchmark read to the directory/sitemap;
- source rendering would require a new palette colour, font, asset, script, or public stylesheet change;
- the facts form cannot be reached/prefilled without exposing it to non-administrators, allowing unknown models, or weakening CSRF/audit/blank-unchanged behavior;
- shared docs or template edits overlap M066/M068/M069 in a way that cannot preserve their accepted wording cleanly.

## 15. Closure evidence required

- The display-name precedence helper, bounded stored/configured override read, `ModelFactInput`/`PublishedModels` propagation, and class mapping; tests for all precedence tiers and public label consumers.
- The fact-sheet source rendering diff and tests, updated `PUBLIC_PRESENTATION_REVISION` digest, and unchanged nine-definition/five-class guard results.
- Catalog parse/min-merge/override source evidence and public limit-source mapping tests, including deterministic ties and no false unknown/conservative.
- Dashboard form reachability/prefill/copy evidence for known catalog models without canonical rows, admin/CSRF/unknown-model tests, public read-only absence check, and an end-to-end display-name/visibility publication test.
- Full exact command results for focused/full serial Rust tests, both Clippy profiles, no-default check/clippy, Ruff, pyright, tooling pytest with deliberate-revert demonstration, and release-doc validation; name any command not run.
- Confirmation of no schema/migration/config/public-route/query/fact-key/class/palette/asset/script/discovery change.

## 16. Handoff notes

- Rust tests run serially with `--test-threads=1`; the full workspace suite is `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1`.
- Do not edit any closure record or reopen M048/M049/M051/M064; this is a new corrective plan in public-deployment.
- Coordinate the shared `docs/deployment.md` Model information section: M066 owns lifecycle/config, M067 owns fact-sheet/display-name/visibility, M069 owns the CLI block. Coordinate `rust/config.example.toml` with M066 if both edit it.
- Reuse the pure display-name resolver in `public_model_facts` for M068's member model list rather than duplicating precedence; M068 is soft coordination, not a hard dependency.
- Keep `published_page_inputs` one acquisition and preserve the exact no-benchmark-read branch for Directory/Sitemap; do not turn the stored override lookup into per-model queries.
- The fact sheet's nine keys/definitions and five classes are guarded; do not add a source column, relabel a class, or show a score that the fact sheet denies.
- Update `PUBLIC_PRESENTATION_REVISION` after any edit to `server/public_site.rs` or another hashed presentation source; let `tests/tooling/test_public_page_validators.py` compute it.
- Do not stage, commit, or push unless the task asks.
