# Public Deployment Milestone 68 — Model discovery and member metadata truthfulness corrective

Status: implemented

Repository baseline: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`), schema head v91.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-68--model-discovery-and-member-metadata-truthfulness-corrective`

Corrective authority:

- Corrective over Public deployment M047 (`plans/implementation/public-deployment/047-the-declared-public-model-offering.md`) and its closure (`plans/closure/public-deployment/047-status.md`), M048 (`plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`) and its closure (`plans/closure/public-deployment/048-status.md`), and M051 (`plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`) and its closure (`plans/closure/public-deployment/051-status.md`) for discovery and public/member metadata statements, and over M054 (`plans/implementation/public-deployment/054-the-member-surface-is-the-public-product.md`) and M055 (`plans/implementation/public-deployment/055-the-members-own-client-configuration.md`) with their closures for the member surface presentation. Their accepted scope, standard `/v1/models` invariant, offering boundary, and script-free member surface stay as written; this milestone corrects the member model list and the false discovery documentation left open.
- The source findings are the model-metadata review at the baseline above: several operator documents describe non-existent `/v1/models` extension fields and shapes; the member models page renders only bare identifiers with no published display name or link to a published model page; and no Rust test pins the exact standard `/v1/models` field set or a guard against the false documentation.

Unclosed findings:

1. `docs/api-reference.md` claims configured virtual routers appear in `/v1/models` with `owned_by = "eggpool"` and `eggpool.virtual = true`; `docs/thinking.md` documents an `eggpool.capabilities.thinking` block in `/v1/models` objects and troubleshooting based on it; `docs/model-limits.md` documents `eggpool.limits` in `/v1/models`; `docs/configuration.md` claims aliases are appended as compact objects advertising `virtual` and `model_router` metadata; and `docs/providers.md` claims suffixed entries carry `eggpool.routing_priority`. None of those fields exist: the handler emits only `id`, `object`, `owned_by`, and `name`.
2. The member `/my-account/models` page (`rust/src/server/member_surface.rs::models_body`) renders each authorized model as a bare `<li>{id}</li>` with no published display name and no link to the public model page, so a member cannot see the name the instance publishes or open the public comparison page for a model they can use. The admin console branch renders only `<li><code>{id}</code></li>` and uses a separate path, so the two branches can diverge.
3. There is no exact-field-set Rust test for `/v1/models` and no tooling guard rejecting the non-standard discovery claims. `tests/tooling/test_discovery_metadata.py` covers robots/sitemap/meta/origin and is not a `/v1/models` field guard.

Why verification missed them:

- M047's discovery tests checked the authorized/qualified/virtual id projections and the rich authenticated integration profile, not the absence of extra fields in the standard model objects.
- M054/M055 member tests checked exposure and disabled-pair filtering and the client-configuration renderer, not the member models page's labels, links, or metadata presentation.
- The rich metadata path (`/api/integrations/v1/profile`) and the standard `/v1/models` path were described separately in code, but no documentation guard compared operator docs with the actual response shape, so prose drifted toward the rich projection.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 13 (profile separation/public disclosure) and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — bounded fixed-query reads and no per-model fan-out; no unmeasured capacity claim.
- `plans/000-long-term-specification.md#6-non-goals` — no script-driven panels, new framework, or replacement storage architecture.
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md` — publication is not admission; `/v1/models` stays authorized discovery and unchanged; a public display name resolves only for a published model; the directory/model pages are bounded and script-free.
- Accepted: `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md` — published model pages and the comparison pair are the public comparison surface; member links target only published models.
- Accepted: `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` — no unauthorized or non-published model metadata is disclosed; public/member surfaces expose only what is authorized and published.
- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md`, `plans/adrs/ADR-0022-public-surface-owns-its-default-palette-and-type-system.md`, `plans/adrs/ADR-0026-the-public-surface-adopts-a-precision-design-system.md`, and `plans/adrs/ADR-0028-the-public-statistics-page-is-interactive-without-script.md` — the member surface renders in the public design language, script-free, under the public content security policy and existing palette/type/assets.
- No new ADR: the correction keeps the standard OpenAI `/v1/models` shape, the authenticated rich integration profile, the existing published offering, and the existing member surface; it only corrects prose and presents already-authorized, already-published labels/links.

Primary class: capability

## 1. Objective

Keep `/v1/models` exactly the standard authorized-discovery response it already is and make every document that describes it truthful; and make the member models page present each authorized model with its published display name (when published), the identifier when distinct, and a percent-encoded link to its public model page only when the model is in the published offering and the public model surface is mounted. An authorized model that is not published stays identifier-only with no link and no public facts; a projection read failure falls back to identifier-only. Reuse the existing bounded published projection and display-name precedence, one shared entry builder across member and admin branches, and keep the member surface script-free on its existing palette, classes, assets, and content security policy.

## 2. Why this milestone is ready

There are no hard dependencies. `/v1/models` already emits the standard four fields and requires no production change; the public model pages and published offering already exist; the member models route, member surface shell, public-session response, and signed-in/admin model branches already exist; and the display-name regeneration M067 is a soft coordination point, not required for the projection to work with the existing catalog/overlay resolver. The existing bounded published projection and `percent_encode` helper are available in the public-site/server owner, and no schema, configuration, or route addition is needed.

## 3. Current implementation evidence

- `rust/src/server/health.rs:9-45` (`models_api`) builds each `/v1/models` item as `json!({"id": model_id, "object": "model", "owned_by": "eggpool", "name": model_id})` from the authorized discovery id list; it emits no extension object or fields. `rust/src/server/health.rs:47-205` (`integration_profile`) is the authenticated rich projection and its own documentation states standard `/v1/models` is unchanged.
- False discovery documentation: `docs/api-reference.md:98-118` (virtual entry with `eggpool.virtual = true`), `docs/thinking.md:1-20,255-305,570-600` (`eggpool.capabilities.thinking` in `/v1/models`), `docs/model-limits.md:88-118` (`eggpool.limits` and enrichment claim), `docs/configuration.md:40-78` (aliases appended with `virtual`/`model_router` metadata), and `docs/providers.md:488-505` (`eggpool.routing_priority` extension). `docs/agent-configuration.md:205-220` is already truthful and must not be regressed.
- `rust/src/server/dashboard/admin.rs:1204-1283` (`my_models_page`) acquires a generation lease, loads the member model-policy snapshot and routing-policy snapshot, computes `available_models = inference.authorized_discovery_model_ids_with(&routing_policy, &snapshot)`, keeps the three explanation branches for empty lists, and renders either `member_surface::models_body(&available_models, explanation)` for the member public surface or a console `<li><code>{id}</code></li>` list for the console branch.
- `rust/src/server/member_surface.rs:438-457` (`models_body`) renders the existing `page_head`/`section` shell, preserves the empty-state paragraph `No models are available to your account right now.`, and otherwise renders `<ul class="site-list"><li>{escaped model}</li></ul>` with no label, link, or metadata. The module header describes the public design language, script-free public CSP, and existing palette/assets.
- `rust/src/server/public_site.rs` owns `MODEL_DIRECTORY_PATH` (`/site/models`), the model page route `/site/models/{model_id}` (`rust/src/server/mod.rs:1737-1739`), `PublishedModels::display_name` (for published models only), and `percent_encode` (`public_site.rs:1255`) used for model query/links; the public page path is mounted only under the operator-public profile.
- Existing tests: `rust/tests/public_member_surface.rs:1604-1666` checks separate exposure and disabled-pair filtering on `/my-account/models`; `rust/tests/on_prem_admin_ui.rs:1599-1713` covers the admin/member branch; `tests/tooling/test_public_site_member_surface.py` guards member navigation/surface, `tests/tooling/test_discovery_metadata.py` guards robots/sitemap/meta/origin only, and `tests/tooling/test_public_page_validators.py` recomputes `PUBLIC_PRESENTATION_REVISION` from `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs`.
- M067 (soft coordination) is extending the shared display-name precedence to include stored/configured operator overrides; M068 must reuse that pure resolver rather than duplicate it. M066 (soft coordination) owns model-info lifecycle/config and its docs.

## 4. Invariants that must not regress

- `/v1/models` remains the standard OpenAI-compatible authorized-discovery response: each entry carries exactly `id`, `object` (`"model"`), `owned_by`, and `name`; no `eggpool` object, `virtual`, `model_router`, `capabilities`, `limits`, `routing_priority`, or other rich field is added; authorization/discovery membership, ordering, and behavior are unchanged. Rich metadata stays on authenticated `/api/integrations/v1/profile` and on console/public model pages where already allowed.
- Public/member visibility stays bounded by authorization and offering: a member sees only models their policy snapshot authorizes; a link to `/site/models/{id}` and a published display name appear only when the exact model id is in the published offering intersected with the servable set and the public model surface is mounted. A non-published authorized model shows only its identifier, with no link and no facts.
- One shared entry builder drives both member and admin console entry rendering; no divergence in labels, identifiers, escaping, or link eligibility. Unknown/erroring published-projection data falls back to identifier-only entries rather than failing the page or inventing a name.
- Display-name resolution uses the existing shared precedence (routing-policy overlay > stored model-info override > configured model-info override > catalog row, with M067's operator-aware resolver once landed); labels resolve only for published models; raw identifiers remain in matching and series/segment identity where already required.
- Escaping is correct for model ids and display names; link paths use the existing percent-encoding helper so reserved characters resolve to the named public model. No raw HTML injection or reflected page for an unpublished identifier.
- The member surface remains under the public content security policy, script-free, using existing classes, palette roles, fonts, and assets; no new public route, JSON response, query parameter, cache, stored value, schema, migration, configuration leaf, or dependency is added.
- Empty-state paragraphs and the three explanation branches stay intact; page head, section title, navigation, 44px targets, and public/member presentation rules stay intact. `PUBLIC_PRESENTATION_REVISION` matches the recomputed digest after any hashed source edit.
- No account, credential, provider, cost, member, request-identity, or unpublished model fact enters the member page; the existing bounded read and secret-free diagnostics stay.

## 5. Scope

### In scope

- Add the narrow bounded published-model projection/label helper needed by the member page (published membership, display label using the shared resolver, percent-encoded model path, no benchmark reads), reusing the existing offering/catalog one-acquisition read and `percent_encode`; fall back to identifiers on read failure.
- Add one shared entry builder for member and console branches showing display name when published and distinct, identifier when distinct (or the identifier itself when no published name), and a link only for authorized published models on a mounted public surface.
- Update `member_surface::models_body` and `my_models_page` to pass entries; preserve empty/explanation/shell behavior, script-free public CSP, and console compatibility; fall back cleanly on projection failure.
- Correct the false `/v1/models` claims in the five documentation files, keeping `docs/agent-configuration.md` truthful; update architecture docs for the member model list.
- Add exact `/v1/models` field-set Rust test(s), member/admin model-list tests, a discovery-documentation tooling guard with deliberate-revert proof, and presentation revision update.

### Explicitly out of scope

- Any change to `/v1/models` production shape, authorization/discovery membership, virtual-router routing, `/api/integrations/v1/profile`, public model pages, directory, comparison, statistics, or public offering membership.
- Any new public/member route, JSON API, cache, query parameter, stored setting, schema, migration, configuration leaf, or dependency.
- New public fact definitions/classes, benchmark reads on the member list, or any model facts shown to members for non-published models.
- M066 model-info lifecycle/config truthfulness, M067 fact publication/provenance/limits/form copy, or M069 CLI documentation except shared docs coordination.
- Adding client scripts, new palette colours, fonts, assets, or a second stylesheet; reopening M047/M048/M051/M054/M055.

## 6. Required production changes

**Shared published-member projection.** Add a narrow helper (owner in `server/public_site.rs`, used by `my_models_page`) that, for the authorized model ids, returns published membership and the resolved public display label plus the percent-encoded model path. Reuse the existing bounded published offering/catalog projection and the existing display-name resolver: no per-model queries and no benchmark reads; all stored inputs read in one gate acquisition with fixed query count bounded by the offering. Determine publication membership as the intersection of the authorized ids with the declared published offering intersected with servability, exactly as the public pages define it, and expose the public path only when the public model surface is mounted under the current deployment profile. On any projection read failure return none so callers render identifier-only entries. Use the existing `percent_encode` rule or expose it shared; do not duplicate encoding. When M067 is present, call its shared operator-aware precedence helper; without it, use the existing catalog/overlay behavior without introducing a second precedence copy.

**One entry builder.** Define one entry representation and renderer shared by `member_surface::models_body` and the console branch in `my_models_page`: each entry carries the model identifier, optional published display name, and optional public model path. Render the display name as the visible primary text when it differs from the identifier, keep the identifier visible when distinct (for example in existing inline code/list text), and omit the public link when the model is not published or the public surface is not mounted. Escape display names and identifiers once; use existing `site-list`/link/quiet classes and no new style rule unless unavoidable (in which case use existing palette roles and update the presentation revision). The empty state stays exactly the existing status paragraph; the three explanation branches stay. The admin console branch uses the same entries with its existing list structure and link eligibility, keeping model identifiers visible and preserving console layout.

**Member route wiring.** In `my_models_page`, after computing `available_models` and explanations, read the shared published-member projection for that authorized list using the generation lease/config and database through the bounded helper; pass entries to `models_body` or the console renderer. If the projection fails, pass identifiers only; do not fail or degrade the page because publication labels are unavailable. Preserve the existing `degraded` behavior when the model-policy/routing snapshot or generation lease is unavailable. Keep link creation gated on `member_public_surface`/public route mount (the public `/site/models` route exists only under operator-public deployment) so a closed instance never emits dead links.

**Discovery contract.** Do not change `rust/src/server/health.rs::models_api`; its four-field serialization is already correct. Correct only its documentation/contract tests if needed, and pin the exact field set in Rust tests. Leave `integration_profile` unchanged and verified authenticated/rich.

**Security and performance.** No new query per model, no new cache, no new writer, no route, no credential/fact exposure. The member page remains secret-free and script-free under `public_session_html_response`; the admin console path keeps its existing account shell.

## 7. Ordered work packages

### Work package A — Exact discovery field-set tests and documentation truthfulness

Intent: pin the standard `/v1/models` shape and remove false operator claims.

Required changes:

- Add a focused Rust test (new `rust/tests/model_discovery_api.rs` or an existing discovery target) that starts an authorized request, inspects every `/v1/models` object (concrete, qualified, and virtual entries as available), and asserts the exact key set `{id, object, owned_by, name}`, standard values, no extra fields, and unchanged authorization filtering; verify rich fields remain on authenticated `/api/integrations/v1/profile` and not on discovery.
- Correct the false claims in `docs/api-reference.md`, `docs/thinking.md`, `docs/model-limits.md`, `docs/configuration.md`, and `docs/providers.md`; ensure `docs/agent-configuration.md` stays truthful. Point readers to the authenticated integration profile and console/public model pages where those surfaces actually hold metadata.
- Add `tests/tooling/test_model_discovery_documentation.py` rejecting the false `/v1/models` field/shape claims and requiring the standard-schema statement; keep `test_discovery_metadata.py` focused on robots/sitemap/meta/origin. Demonstrate a deliberate revert fails the guard and restore it.

Acceptance evidence: the Rust exact-field test passes and would fail on any added extension field; the tooling guard passes and fails on reintroduced false docs; no production `/v1/models` change.

### Work package B — Shared published-member projection and entry builder

Intent: give the member and admin model pages truthful published labels/links without new queries or disclosure.

Required changes:

- Add the bounded projection helper over the existing published offering/catalog read and shared display-name resolver; return membership, display label, and encoded path; no benchmark reads/per-model queries; handle read failure with identifier-only fallback.
- Add one shared entry builder/renderer and wire both `member_surface::models_body` and `my_models_page`'s console branch; preserve empty states, explanation branches, shell, CSP, and existing classes/assets; gate links on published membership and mounted public surface.
- Update `PUBLIC_PRESENTATION_REVISION` if member_surface/public presentation sources change and run the validator.

Acceptance evidence: a member authorized to a published model with an operator display name sees the name, identifier when distinct, and percent-encoded link to `/site/models/{id}`; a member authorized to a non-published model sees only the identifier with no link/facts; a published-projection failure shows identifiers only; empty explanations and disabled-pair filtering stay unchanged; admin branch uses the same entries; no script/style/palette/asset/query change.

### Work package C — Member/admin route and HTML tests

Intent: guard authorization, escaping, fallback, and script-free rendering end to end.

Required changes:

- Extend `rust/tests/public_member_surface.rs` and `rust/tests/on_prem_admin_ui.rs` (or add focused member model tests) for published label + link, distinct identifier, reserved-character percent-encoded link, non-published identifier-only no-link/no-fact, unauthorized absence, empty/explanation branches, projection failure fallback, HTML escaping, admin console branch, and script-free CSP/no new assets.
- Extend `tests/tooling/test_public_site_member_surface.py` for the new member-list presentation and existing script-free/member-navigation guards; keep `test_public_page_validators.py` and digest passing.
- Update `architecture/deep-dive-dashboard.md` member surface paragraph and coordinate doc wording with M066/M067/M069.

Acceptance evidence: focused integration tests pass with both member public-surface and console branches; tests fail on a deliberate link-to-unpublished/reintroduced-extra-field regression; full serial tests and tooling checks pass as recorded.

## 8. Failure, cancellation, restart, contention semantics

- The member models route keeps existing degraded behavior when the generation lease, model-policy snapshot, or routing snapshot is unavailable. If only the public publication/display-label projection fails, the page still succeeds with identifier-only entries and no links; it never invents a display name or exposes a non-published model.
- Reads are snapshot reads with no writes and no cache; cancellation drops the response with no state change. A concurrent admin display-name or offering change is reflected on the next request through the existing bounded read; no stale label is persisted.
- The admin console branch and member public branch render from the same entry list, so a failure in projection yields the same identifier-only fallback in both. No new contention or lock is introduced; the existing gate acquisition and fixed query count stay.
- `/v1/models` has no state and no failure change; its exact-field test uses the existing authenticated request path and does not require new auth behavior. Restart changes nothing because no data is added.

## 9. Compatibility and migration

No schema, migration, storage, configuration, route, or API change. `/v1/models` stays compatible with the standard OpenAI model-list schema and its existing authorization projection; documentation is corrected to match it. The member models page is an HTML surface; entries add existing display-name/identifier/link text using existing classes and become effective on the next request without a backfill. A member's existing authorized IDs, empty-state text, explanation branches, and disabled-pair filtering remain. The admin console branch keeps its layout and visible identifiers. No public fact definitions, classes, offering boundary, or palette/assets move. Legacy closure records are not edited.

## 10. Required tests

Serial (`--test-threads=1`) Rust targets and tooling:

- New `rust/tests/model_discovery_api.rs` (or existing discovery/admin target): exact `/v1/models` key set `{id, object, owned_by, name}`, standard values, concrete/qualified/virtual coverage where applicable, unknown/unauthorized absence, no `eggpool`/extension fields; rich authenticated `/api/integrations/v1/profile` still carries its allowed metadata and remains authenticated.
- `rust/tests/public_member_surface.rs`: member page published display name and identifier, encoded link only for published/mounted, non-published identifier-only no link/facts, unauthorized absence, failure fallback identifiers-only, empty/explanation branches preserved, HTML escaping, script-free/CSP/no new assets.
- `rust/tests/on_prem_admin_ui.rs` and any member/admin model fixtures: shared entry builder renders consistently in the admin console branch, identifiers visible, no dead link on a closed instance, existing my-account navigation intact.
- `tests/tooling/test_model_discovery_documentation.py` plus `test_discovery_metadata.py`, `test_public_site_member_surface.py`, `test_public_page_validators.py`, and existing public/member guards: reject false `/v1/models` docs, pin links only to published models, validate script-free member surface and recomputed revision digest; include deliberate-revert demonstration.
- Existing `rust/tests/public_site_models.rs` / `public_site_model_pages.rs` / `public_site_benchmarks.rs` stay green; no public model renderer change beyond shared label reuse if M067 moves the resolver.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test model_discovery_api --test public_member_surface --test on_prem_admin_ui --test public_site_models --test public_site_model_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Do not claim a command in the closure record unless it was actually run.

## 12. Documentation updates

- `docs/api-reference.md`: state `/v1/models` is the standard model list with only `id`, `object`, `owned_by`, and `name` (no `eggpool.virtual` or extension object); explain virtual routing resolution without claiming extra discovery fields; point rich metadata to authenticated `/api/integrations/v1/profile` and console/public pages.
- `docs/thinking.md`: remove the `eggpool.capabilities.thinking` `/v1/models` shape and related discovery troubleshooting; describe where thinking metadata is actually visible and keep thinking/routing behavior documentation intact.
- `docs/model-limits.md`: remove the `eggpool.limits` `/v1/models` example and enrichment claim; state limits are shown on the console/public model pages and/or authenticated integration profile as applicable, not on discovery.
- `docs/configuration.md`: correct alias/discovery claims: aliases do not add `virtual`/`model_router` fields to `/v1/models`; if a virtual id is exposed in discovery it uses the standard model object, and rich metadata stays on the authenticated profile/public surfaces.
- `docs/providers.md`: remove the `eggpool.routing_priority` `/v1/models` extension claim while preserving priority/routing behavior documentation.
- `docs/agent-configuration.md`: verify wording stays truthful (standard `/v1/models`, rich authenticated profile); edit only if a stale cross-reference contradicts the correction.
- `architecture/deep-dive-dashboard.md`: update the public member surface paragraph to state the member models page shows published display labels/links only for authorized published models, identifier-only for non-published authorized models, shared entry builder for admin branch, script-free bounded read; keep other member sections intact.
- Coordinate shared `docs/deployment.md` Model information/discovery wording with M066/M067/M069; M068 owns only member models/discovery truthfulness wording.
- `plans/subsystems/public-deployment-roadmap.md` and `plans/registry.md`: status/closure when implemented; no closure record is created by this plan.

## 13. Acceptance criteria

- Every `/v1/models` response object for an authorized request has exactly `id`, `object`, `owned_by`, and `name`, with standard values; no extension object/field exists; authorization/discovery membership is unchanged; authenticated `/api/integrations/v1/profile` still exposes its rich metadata under its authentication.
- All five false documentation files are corrected and `docs/agent-configuration.md` remains truthful; the discovery-documentation tooling guard passes and fails on a deliberate reintroduction of an `eggpool.virtual`/`eggpool.capabilities`/`eggpool.limits`/`eggpool.routing_priority` claim.
- On `/my-account/models`, an authorized published model shows its published display name (existing resolver, operator-aware after M067), the identifier when distinct, and a percent-encoded `/site/models/{id}` link only when the public surface is mounted; a non-published authorized model shows only its identifier with no link and no facts; an unauthorized model is absent; a projection failure falls back to identifiers only; empty-state and explanation branches remain.
- The admin console branch renders the same shared entries with visible identifiers and valid links only on mounted public surfaces; no dead link appears on a closed instance.
- The member surface stays script-free under its public CSP with existing palette/classes/assets; bounded read uses one gate acquisition and fixed queries, no per-model query, no benchmark read; `PUBLIC_PRESENTATION_REVISION` matches; focused/full serial tests, both Clippy profiles, no-default check/clippy, tooling checks, and doc validation pass as recorded.

## 14. Stop conditions

Stop and report rather than improvise when:

- the fix would require adding any field to `/v1/models`, changing authorization/discovery membership, or changing the authenticated integration profile;
- a member label or link would reveal a model outside the member's authorized set or outside the published offering, or the public surface is not mounted and a link would be dead;
- the published-member projection cannot be implemented with the existing bounded offering/catalog read and would need per-model queries, a new cache, a new route, or a benchmark read;
- the member presentation would require a script, new palette colour, font, stylesheet asset, third-party asset, or console stylesheet in the member surface;
- the display-name resolver would need duplicated precedence logic instead of reusing the shared owner (coordinate with M067 if its resolver is not yet present);
- shared documentation edits overlap M066/M067/M069 in a way that cannot preserve accepted wording.

## 15. Closure evidence required

- Exact `/v1/models` field-set test evidence proving the standard four fields and no extension/authorization regression; authenticated integration profile check.
- The bounded published-member projection/entry builder implementation and evidence that one gate acquisition/fixed queries/no per-model/no benchmark reads are preserved; fallback evidence for projection failure.
- Member and admin HTML test results covering published display name + identifier + encoded link, non-published identifier-only, unauthorized absence, escaping, empty states, script-free/CSP, closed-instance no-dead-link, and shared entry builder.
- Corrected documentation diffs and tooling guard results including deliberate-revert demonstration; updated `PUBLIC_PRESENTATION_REVISION` digest and validator check.
- Exact command results for focused/full serial Rust tests, both Clippy profiles, no-default check/clippy, Ruff, pyright, tooling pytest, and release-doc validator; name any command not run.
- Confirmation of no `/v1/models` production shape change, no schema/migration/route/query/config leaf/cache/dependency/palette/asset/script change, and no unauthorized/unpublished disclosure.

## 16. Handoff notes

- Rust tests run serially with `--test-threads=1`; the full workspace suite keeps `--workspace --all-targets`.
- Do not edit any closure record or reopen M047/M048/M051/M054/M055; this is a new corrective plan in public-deployment.
- Do not confuse `tests/tooling/test_discovery_metadata.py` (robots/sitemap/meta/origin) with the new `/v1/models` documentation guard; keep both focused.
- Reuse the existing `percent_encode` rule and shared display-name resolver from the public owner; do not add a second encoder or precedence copy. Coordinate with M067 if its operator-aware resolver has landed.
- Gate member links on both published membership and the public model surface being mounted; never emit a link on a closed instance or for an unpublished/unauthorized model.
- Keep `member_surface::models_body`'s existing page head, section title, empty-state paragraph, explanation text, and CSS classes; avoid adding new stylesheet rules. If any hashed presentation source changes, recompute `PUBLIC_PRESENTATION_REVISION`.
- Coordinate shared docs with M066/M067/M069; M068 owns only discovery/member-list truthfulness wording.
- Do not stage, commit, or push unless the task asks.
