# Public Deployment Milestone 66 — Model-info refresh lifecycle, configuration, and console truthfulness corrective

Status: implemented

Repository baseline: `4b00027fefdfda05f3046a51034232495e5a82c4` (branch `feat-auto-20261227-6c81a78f`), schema head v91.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-66--model-info-refresh-lifecycle-configuration-and-console-truthfulness-corrective`

Corrective authority:

- Corrective over Public deployment M051 (`plans/implementation/public-deployment/051-the-model-facts-the-instance-supplies.md`) and its closure (`plans/closure/public-deployment/051-status.md`). M051's accepted operator supply path, merge-preserving refresh, bounded validation, and external-source notice remain as written; this milestone addresses the lifecycle, dead-key, and console-truthfulness findings M051 left open.
- Corrective over the console and configuration statements recorded by Public deployment M048 (`plans/implementation/public-deployment/048-the-model-fact-sheet-and-its-provenance.md`) and M051 where they describe materialization or refresh status. M048's fact classes, nine published fact definitions, and projection contract stay unchanged.
- `plans/161-model-info-enrichment-lifecycle-and-dashboard-truthfulness-corrective-pass.md` is a pre-251 flat plan that is immutable and not in `plans/registry.md`. Its premise describes an external engine in a different architecture that does not exist in this build. M051 superseded that premise; this milestone preserves the no-external-fetcher decision and does not revive plan 161.
- The source findings are the model-metadata review at the baseline above: automatic model-info local materialization and configured-alias seeding are never invoked by startup or the generation-leased `catalog_refresh` task; three `[model_info]` configuration keys have no runtime consumer; console lifecycle statements assume a refresh source that does not exist; and operator/architecture documents promise external work or wrong defaults.

Unclosed findings:

1. Startup calls only `catalog.refresh()` and never materializes local model-info rows or seeds configured aliases, so a normal running instance has no `model_info_canonical` rows unless an operator runs the CLI.
2. The `catalog_refresh` task callback calls only the catalog service; it never runs a bounded, due-only model-info pass.
3. The persistence write hardcodes `status='fresh'`, `sparse=0`, and `next_refresh_at=now+1 day`; the configured TTLs (`known_ttl_s`, `partial_ttl_s`, `sparse_new_initial_ttl_s`, `sparse_new_later_ttl_s`, `sparse_new_accelerated_days`, `conflict_ttl_s`), `max_models_per_cycle`, and `provider_catalog.ttl_seconds` floor are not applied, and sparse/completeness/conflict/manual states are not truthful.
4. `model_info.refresh_interval_s`, `model_info.include_in_models_endpoint`, and `model_info.store_raw_observations` are parsed and reload-classified but never read; templates and docs still present them as active controls.
5. `eggpool modelinfo refresh --provider-catalog-only` is accepted by the parser but ignored at runtime; the flag still performs the full canonical and alias work.
6. `rust/config.example.toml` documents `partial_ttl_s` as `259200` while the code default is `43200`; SBC and local example comments and operator/architecture docs describe external enrichment passes or sidecars that do not exist.
7. The console says model-info is unavailable because catalog refresh failed even when the store is simply disabled or not yet materialized; a known catalog model with no canonical row is rendered as `Model info not available.` and hides observations; the Next refresh card says `Scheduled` even when no automatic cadence exists; status pills can misstate sparse or manual-override rows.

Why M051 verification missed them:

- M051's tests drove the operator service functions directly (`rust/tests/operations_o007.rs`, `rust/tests/model_info_facts.rs`) and tested the merge in isolation; no test ran the startup path or the `catalog_refresh` generation-leased callback.
- The configuration tests checked parsing, defaults, and reload classification, but not whether a field had a runtime consumer; the compatibility fixture was updated mechanically when leaves were added.
- The CLI tests checked that the parser accepted `--provider-catalog-only` and that `refresh` returned counts, not that the flag changed which operations ran.
- Console tests seeded a canonical row and checked rendering; they did not assert the empty/disabled/not-materialized distinctions or the `next_refresh_at` absent case.
- Documentation statements about the external pass and template defaults were not pinned by a guard.

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 8 (secret-free diagnostics), 13 (profile separation and public disclosure), and 14 (response truthfulness).
- `plans/000-long-term-specification.md#5-performance-posture` — bounded work and no unmeasured capacity claim; no new scheduler or unbounded startup scan.
- `plans/000-long-term-specification.md#6-non-goals` — no external fetch engine, new framework, or replacement storage architecture.
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0036-the-public-model-offering-and-the-model-directory.md` — publication is not admission; public pages publish only facts the instance holds; external supply stays deferred and unknown is never zero.
- Accepted: `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` — third-party attribution, hiding, and freshness rules; no new disclosure or external source is introduced.
- Accepted: `plans/adrs/ADR-0019-public-information-experience-docs-series-and-visual-refresh.md` — the public surface stays script-free, on its existing palette, assets, and content security policy.
- No new ADR: local materialization uses the persisted provider catalog already owned by the instance, wires existing configuration, and retires three unconsumed keys under the existing one-release tolerance precedent (deployment-capacity M005). External fetchers remain deferred under ADR-0036 and M051.

Primary class: infrastructure

## 1. Objective

Make the model-info lifecycle truthful and bounded: materialize canonical model-info rows and seed configured aliases from the persisted provider catalog on startup when configured and after each successful catalog refresh through the existing generation-leased `catalog_refresh` callback; select only missing or due rows up to `max_models_per_cycle`; compute truthful status, sparse flag, and `next_refresh_at` from catalog completeness and the configured TTLs; implement `--provider-catalog-only` as a provider-catalog-only refresh; retire the three unconsumed configuration keys with one-release tolerance; and make the console, configuration templates, and operator/architecture documents state only what the instance actually does.

No external model-info source is fetched, no standalone scheduler or task is added, and no schema or migration changes.

## 2. Why this milestone is ready

There are no hard dependencies. Public deployment M048, M049, and M051 are implemented and closed; the `model_info_canonical`, `model_info_overrides`, and `model_info_aliases` tables already exist; the catalog service, startup catalog refresh path, generation-leased `catalog_refresh` callback, operator merge/alias services, persistence transaction, CLI, and console renderer all exist. The local provider catalog is the only model-info producer in this build and already persists provider capabilities, display name, protocol, and source metadata. The retired-key tolerance pattern is implemented in `rust/src/config.rs` and `rust/src/runtime.rs` (deployment-capacity M005 and the accepted ADR-0041 attestation retirement), and external source fetching stays deferred under ADR-0036 and M051. This plan only wires existing local facts, retires dead leaves, and corrects presentation statements.

## 3. Current implementation evidence

- `rust/src/server/mod.rs:1264-1277`: startup runs `catalog.refresh()` when `models.startup_refresh` is set and only logs a warning on failure; no model-info materialization or alias seeding runs.
- `rust/src/task_supervisor.rs:532-535` schedules `catalog_refresh` from `models.refresh_interval_s`, with `enabled = interval_s > 0.0`; `:879-892` calls only `service.refresh()` on the leased generation; `:912` uses `config.model_info.known_ttl_s` for observation retention.
- `rust/src/operations/operator.rs:388-421`: `refresh_model_info_from_catalog` scans up to `MAX_OPERATOR_ROWS` catalog models, merges configured/canonical display names, and calls the persistence transaction; `:590-612`: `seed_configured_aliases` exists but is called only from the CLI refresh; `:425-568`: merge preserves operator provenance and projects provider modalities/license/listing metadata.
- `rust/src/db/domains/operator.rs:177-214` reads catalog model rows bounded by a limit but without due/missing selection or the per-cycle cap; `:218-262` writes every row with hardcoded `status='fresh'`, `sparse=0`, and `next_refresh_at=datetime('now','+1 day')`.
- `rust/src/config.rs:2463-2497`: `ModelInfoConfig` declares `enabled`, `startup_refresh`, the six TTL fields, `max_models_per_cycle`, and the three dead leaves `refresh_interval_s`, `include_in_models_endpoint`, and `store_raw_observations`; defaults are `enabled=true`, `startup_refresh=true`, `known_ttl_s=86400`, `partial_ttl_s=43200`, `max_models_per_cycle=50`, and `refresh_interval_s=21600`; `rust/src/config.rs:2369-2429` declares source defaults including `provider_catalog.ttl_seconds=300` and external sources whose notice says this build has no fetcher.
- `rust/src/config_reload_policy.rs:739-781` classifies the model-info leaves, including the three dead leaves; `rust/tests/public_site.rs:660` pins `field_dispositions().len() == 203`; `tests/fixtures/runtime/compatibility-observations.json` carries all `model_info.*` paths and is read by `runtime_lifecycle_r005`, `runtime_lifecycle_r006`, and `runtime_lifecycle_r011`.
- `rust/src/config.rs:132-205` and `rust/src/runtime.rs:3184-3227,3358-3374` implement the existing retired-key tolerance, notice, and `check-config` line pattern for `database.worker_threads` and `providers.<id>.accounts.redistribution_approved`; `rust/tests/retired_configuration_keys.rs` and `tests/tooling/test_retired_configuration_keys.py` cover it.
- `rust/src/cli.rs:676-790` declares `modelinfo refresh --provider-catalog-only`, `fact set`, `benchmark set|clear`, and `hide-benchmarks`; `rust/src/runtime.rs:1816-1829` matches `Refresh { .. }` and always runs `refresh_catalog`, `refresh_model_info_from_catalog`, and `seed_configured_aliases`.
- `rust/src/server/dashboard/render/models.rs:100-104` always says metadata is unavailable and points at catalog refresh logs when `model_info` is empty; `:246-264` returns `Model info not available.` for a missing canonical row and omits observations and the facts form; `:272-298` says all operator facts are published; `:308-326` maps status values; `:376-418` labels the Next refresh card `Scheduled` with `When the next scheduled refresh will occur`; `rust/src/server/dashboard/routes.rs:124-155` loads the row, observations, and form.
- `rust/config.example.toml:494-560` has active `[model_info] enabled = true` and documents `partial_ttl_s` as `259200` while the default is `43200`; `rust/config.sbc.example.toml:35-55,60-85` and `rust/config.local.example.toml:1-40` carry stale lifecycle/source commentary.
- Stale statements: `architecture/deep-dive-model-info.md` (whole file, including external enrichment passes, dead config leaves, and operator-path list), `architecture/deep-dive-background.md:28`, `architecture/deep-dive-deployment.md:294-306,342-352`, `docs/live-config-rehash.md:115-155,325-350`, `docs/deployment.md:2062,2109-2110`, `docs/configuration.md:66-73`, and `docs/model-info-openrouter-debug.md`.

## 4. Invariants that must not regress

- The local provider catalog remains the authoritative discovery source. Model-info materialization is advisory and never gates routing, admission, authorization, quota, or request readiness.
- No external source (OpenRouter, Artificial Analysis, Hugging Face, or any other URL) is fetched, called, or required. An enabled external source still publishes nothing and still produces the existing secret-free notice.
- No standalone model-info scheduler, task, timer, thread, or request-path work is added. Automatic model-info work runs only inside the existing startup path and the existing generation-leased `catalog_refresh` callback, under the leased generation's configuration and database.
- Automatic work is bounded by `max_models_per_cycle`; startup never scans or writes an unbounded catalog; a failed model-info pass never fails startup, catalog refresh, routing, or a request.
- Operator facts, their provenance, and hidden-benchmark overrides survive every automatic and manual materialization; an operator display name wins over catalog display name; merge never rewrites a key it was not asked to change; existing conflicts stay conflicts until resolved.
- Public fact definitions, fact classes, offering membership, public routes, public rendering, public palette/assets/scripts, and `/v1/models` discovery and schema stay unchanged.
- The three retired keys are tolerated for one release exactly like the existing retired-key precedent: their values are never read, they are excluded from serialization and reload classification, and no other unknown key is admitted.
- Operator-facing reads and diagnostics remain bounded and secret-free; no credential, raw observation body, prompt, or request identity enters logs, rows, or CLI output.
- Existing manual `eggpool modelinfo refresh` behavior (full catalog materialization plus alias seeding) remains available and explicit; `--provider-catalog-only` skips canonical and alias work rather than changing catalog refresh semantics.

## 5. Scope

### In scope

- A shared local model-info lifecycle pass used by startup and the generation-leased catalog refresh callback: due/missing row selection, configured alias seeding, TTL/completeness classification, truthful `status`, `sparse`, and `next_refresh_at`, and the `max_models_per_cycle` bound.
- Startup and periodic callback wiring with failure isolation and truthful handling of `model_info.enabled`, `startup_refresh`, `sources.provider_catalog.enabled`, and `models.refresh_interval_s = 0`.
- Runtime implementation of `eggpool modelinfo refresh --provider-catalog-only`, preserving the full manual sweep without the flag.
- Retirement of `model_info.refresh_interval_s`, `model_info.include_in_models_endpoint`, and `model_info.store_raw_observations` with the existing one-release tolerance, startup notice, and `check-config` line.
- Console truthfulness for empty/disabled/not-materialized/unavailable rows, a known catalog model without a canonical row (note plus observations; the admin facts form reachability/copy is coordinated with M067), effective status, and the Next refresh card when no automatic cadence exists.
- Config templates, architecture notes, operator docs, `AGENTS.md`, and tooling guards for the lifecycle and retired keys.
- Registration/closure updates required when the milestone is implemented.

### Explicitly out of scope

- Any external fetcher, source client, credential use, network call, source cooldown/health engine, or re-enabling/re-defaulting/removing external source configuration leaves.
- Any new scheduler, runtime task, background loop, per-model admin refresh endpoint, or model-info field on `/v1/models`.
- Any schema, migration, column, table, status vocabulary, or stored raw observation structure change.
- Public fact-sheet display-name/provenance/limits corrections (M067), member discovery presentation (M068), or CLI reference/help truthfulness beyond this milestone's `--provider-catalog-only` behavior (M069).
- The `repair_model_info` limits backfill defect, previously deferred.
- Reopening M048, M049, or M051; their closure records stay as accepted.

## 6. Required production changes

**Shared local lifecycle helper.** One owner builds the automatic pass from a generation's config and database: determine eligibility (`model_info.enabled`; provider materialization additionally requires `sources.provider_catalog.enabled`), select at most `max_models_per_cycle` catalog models that are missing a canonical row or whose `next_refresh_at` is due (deterministic order, missing rows and earliest due first, no duplicate work), merge the provider-catalog facts with operator facts preserved, and write truthful status/sparse/next-refresh values in the same transaction. Seed configured aliases when automatic alias seeding is eligible. Startup and the leased callback must call this same helper; do not duplicate selection or TTL rules in the server or task callback.

**Completeness, status, and TTL rules.** Classify a provider-catalog materialization from the facts the catalog row supplies and the existing canonical row, using only existing status values: `sparse_new` when only identity/protocol are available (no display name, capability, or source-derived fact); `partial` when some provider facts are present but the row is not complete; `fresh` when the catalog-derived facts are complete (identity/protocol plus display name and at least one substantive provider fact such as a capability, modality, license, limit, or listing metadata, with no supplied parseable provider fact left unmaterialized); `conflicting` when the stored row already carries a conflict and no resolution rule clears it; `manual_override` remains while a row holds only operator facts and no provider facts have been materialized. Set `sparse=1` exactly for sparse rows and `0` otherwise. Set `next_refresh_at = materialization_time + effective_ttl`, where effective TTL is: `known_ttl_s` for fresh; `partial_ttl_s` for partial; `sparse_new_initial_ttl_s` while `first_seen_at` is within `sparse_new_accelerated_days` of materialization and `sparse_new_later_ttl_s` after that window; `conflict_ttl_s` for conflicting; and never below `sources.provider_catalog.ttl_seconds`. Use configured values from the leased generation; no hardcoded `+1 day`. Derive `stale` at read time for materialized fresh/partial/sparse_new rows whose `next_refresh_at` is at or before now, and apply the same derivation to `list --status` filtering so shown status and filter agree; conflict and manual_override states keep their stored meaning until evidence resolves them. `manual_override` rows move to the provider-derived classification once provider facts arrive.

**Startup and periodic wiring.** In `rust/src/server/mod.rs`, after a successful startup `catalog.refresh()` and only when `models.startup_refresh`, `model_info.enabled`, and `model_info.startup_refresh` permit it, run one bounded automatic local pass before transfer/readiness; provider materialization honors `sources.provider_catalog.enabled` and alias seeding honors `model_info.enabled`. Log a secret-free warning on failure and continue startup. In the `catalog_refresh` callback, after `service.refresh()` succeeds, run the same bounded pass using the generation lease's config and database; a model-info failure must be isolated from the catalog refresh result and logged/returned as task detail without discarding the refreshed catalog. Do not create a task. When `models.refresh_interval_s = 0` no recurring task exists; startup still follows the startup conditions and manual refresh still works. External source enablement never triggers work; the existing external-source notice remains.

**Manual CLI.** In `rust/src/runtime.rs::modelinfo`, honor `provider_catalog_only`: when set, run only provider catalog refresh and skip `refresh_model_info_from_catalog` and `seed_configured_aliases`; keep the JSON/text shape with zero counts for skipped canonical/alias work. Without the flag, keep the explicit full sweep over catalog rows independent of `model_info.enabled`, TTLs, `max_models_per_cycle`, and the recurring task cadence; it still only uses local provider-catalog facts. Update `rust/src/cli.rs` help/doc comments for `Refresh` truthfully without changing flags or the frozen 76-command contract matrix.

**Dead-key retirement.** Remove `refresh_interval_s`, `include_in_models_endpoint`, and `store_raw_observations` from `ModelInfoConfig`'s active fields/defaults, validation, and reload rows. To accept existing files for one release, add `#[serde(skip_serializing, rename = "...")]` `Option` fields for the three names with `None` defaults and never read them, mirroring `retired_worker_threads`; add crate constants for each key and the existing last-accepted release policy (tolerance in 0.9.0, rejected in 0.9.1, matching the existing retired-key constants). Extend the existing startup notice and `check-config` retirement line mechanism to report each present retired key once, secret-free, naming the release it stops being accepted. Remove the three paths from `config_reload_policy.rs` and the compatibility fixture; update pinned field counts to the observed count after removal (203 minus the three leaves, revalidated in tests). Update `rust/config.example.toml`, `rust/config.sbc.example.toml`, and `rust/config.local.example.toml`: remove the dead leaves, correct `partial_ttl_s` documentation to the code default `43200`, state that recurring local materialization rides `[models].refresh_interval_s` and per-row TTLs, that disabled `model_info.enabled` disables automatic work, and that external sources remain inert.

**Console truthfulness.** In `rust/src/server/dashboard/render/models.rs` and its route data: when no model-info rows exist, distinguish (a) automatic model info disabled (`model_info.enabled=false` or provider source disabled) from (b) enabled but not yet materialized and (c) an actual read failure that warrants the log hint; never claim a catalog refresh failure for an empty store. Render a known catalog model with no canonical row with a truthful not-yet-materialized statement plus its observations instead of the blanket `Model info not available.`; unknown/nonexistent models keep their refusal/not-found behavior. Render the effective status/sparse presentation truthfully (including `manual_override` as manual, not provider-derived). Render the Next refresh card as `Not scheduled` with non-`Scheduled` wording when no automatic cadence exists (`model_info.enabled=false`, provider source disabled, `startup_refresh`/task cadence not making automatic work possible, or `next_refresh_at` absent); when a due time exists but automatic cadence is disabled, show the due policy truthfully rather than claiming a scheduled refresh. Pass the generation's relevant automatic-lifecycle state and the effective status to the renderer; add no script, palette colour, font, or asset.

**Ownership and security.** Keep all automatic writes inside the existing database gate transaction (or shared persistence adapter) with no network I/O; no new writer or connection. Operator fact mutations remain administrator-fenced, CSRF-checked in the console, and audited; automatic materialization remains system-owned and secret-free. Preserve the existing shared persistence contract and PostgreSQL transaction rules (advisory locks outside `BEGIN` where required, portability rules) with no driver import outside `rust/src/db/`.

## 7. Ordered work packages

### Work package A — Truthful selection, classification, and persistence

Intent: give the local provider catalog a bounded, due-aware producer that writes truthful status, sparse, and next-refresh values while preserving operator facts.

Required changes:

- Extend the operator persistence/service seam to select missing/due catalog rows up to a caller-supplied bound and to write a computed canonical classification, sparse flag, and next-refresh timestamp in the same transaction. Preserve the existing merge, operator provenance, conflict marker, and full-sweep API used by CLI.
- Implement the completeness/status/TTL rules and read-time `stale` derivation; keep `VALID_MODEL_INFO_STATUSES` and list filters consistent with what is shown.
- Add focused tests for each classification, TTL branch, `sparse` value, TTL floor, boundary of `sparse_new_accelerated_days`, effective stale, conflict preservation, manual_override promotion, operator fact preservation, and deterministic bounded selection.

Acceptance evidence: tests fail on the baseline hardcoded `fresh`/`sparse=0`/`+1 day` write and pass after the change; a row beyond `max_models_per_cycle` is handled on a later pass; a zero cap performs no automatic provider row work.

### Work package B — Startup and generation-leased callback wiring

Intent: run local materialization and alias seeding automatically at the existing lifecycle points without a new scheduler or external fetch.

Required changes:

- Add one shared helper and call it after successful startup catalog refresh and after successful `service.refresh()` in the leased `catalog_refresh` callback, under the documented enable/startup/source/cadence conditions.
- Isolate model-info failures from startup, readiness, and catalog refresh; log secret-free counts/warnings; ensure alias seeding is bounded and idempotent.
- Add integration tests through the production lifecycle paths, not only direct service calls: enabled/disabled/startup flags, source disabled, max bound, startup failure isolation, callback failure isolation, generation lease use, `models.refresh_interval_s = 0`, and external-source enablement causing no work.

Acceptance evidence: a fresh instance creates at most the configured bound of canonical rows and configured aliases with truthful statuses after startup; subsequent catalog callbacks only refresh due rows; disabled/source-disabled/startup-disabled paths do no automatic work; a model-info failure leaves catalog refresh and readiness intact.

### Work package C — Manual refresh flag

Intent: make `--provider-catalog-only` mean what its name says while preserving explicit full refresh.

Required changes:

- Honor the flag in `runtime.rs`; skip canonical materialization and alias seeding; preserve output shape and truthful zero counts; keep no-flag full sweep independent of automatic gates and TTL/max.
- Update CLI help text only; do not change command/flag names, option shapes, or the frozen matrix.
- Add CLI/runtime tests for flagged, unflagged, disabled-config, small-cap, and TTL-future cases.

Acceptance evidence: flagged refresh updates only the provider catalog and leaves canonical/alias rows untouched; unflagged refresh materializes all rows and aliases even when automatic work is disabled or TTLs make rows not due.

### Work package D — Retire the three unconsumed keys

Intent: remove dead configuration surface without breaking existing files for one release.

Required changes:

- Add tolerant skip-serializing retired fields, constants, startup/check-config notices, and removal from reload rows and active defaults.
- Update compatibility fixture, pinned counts, tests, templates, and docs; add a guard that the retired paths stay out of active field dispositions and serialized output while old files still load.

Acceptance evidence: an old file with each/all retired keys loads, emits one secret-free notice per key at startup and on `check-config`, serializes without them, and has no reload row; an unknown key is still rejected; the observed field count is updated consistently.

### Work package E — Console truthfulness

Intent: make the console state only what the store and lifecycle state support.

Required changes:

- Update list warning branches, missing-canonical detail rendering, status/sparse display, and Next refresh card wording; propagate the needed lifecycle state/effective status from routes.
- Coordinate the model detail renderer handoff with M067 so the admin facts form can be added for a catalog model without a canonical row without duplicating route logic.
- Add dashboard tests for disabled, enabled-empty, read-error, known-model-without-row (with observations), unknown model, stale/manual/sparse statuses, and absent-disabled-next-refresh states; verify public read-only console remains without operator forms.

Acceptance evidence: rendered HTML contains no false log claim for disabled/empty, shows the not-yet-materialized note and observations for a known catalog model, and shows `Not scheduled`/disabled wording when no automatic cadence exists.

### Work package F — Documentation, guards, and registration

Intent: keep templates, architecture, operator docs, and guards aligned with the lifecycle and retirement.

Required changes:

- Correct the templates and the documentation files listed in section 12; add tooling guards for lifecycle/retired-key statements and config defaults; extend or add focused tests for config templates. Coordinate the shared `docs/deployment.md` Model information section with M067/M069.
- Update registry/roadmap status only when implementation and verification finish; add the closure record only after the evidence exists.

Acceptance evidence: docs state no external pass/sidecar or dead key as active; guards pass and fail on deliberate reintroduction; registration/closure evidence matches observed commands.

## 8. Failure, cancellation, restart, contention semantics

- A catalog refresh failure at startup keeps the existing warning and skips automatic materialization for that path; the server still starts. A model-info failure never aborts startup or fails readiness, and never rolls back a successful catalog refresh.
- During the periodic callback, a model-info failure is isolated and reported without failing the catalog refresh result; the next tick retries due rows until `max_models_per_cycle` or no due work remains.
- All automatic writes occur in the existing database transaction/gate; cancellation or crash before commit leaves previous rows intact, and restart recomputes from durable status/next-refresh values. Durable rows and aliases survive restart; no in-memory scheduler state is authoritative.
- Concurrent operator writes, manual CLI refresh, and automatic ticks serialize on the same gate/transaction; the merge reads current rows inside the transaction, preserves operator provenance, and never loses an operator field. On PostgreSQL, existing transaction retry/lock rules apply; no new writer or lock is introduced.
- Existing conflict markers are preserved; a malformed operator detail follows the existing safe parser behavior and never turns into a false `fresh` claim. Rows absent from the catalog remain unchanged unless an explicit existing repair path owns them.
- A read failure in the console shows the unavailable message with the log hint; an empty successful read shows disabled/not-materialized truth without claiming failure.

## 9. Compatibility and migration

No schema, migration, table, or column change. Existing canonical and alias rows remain readable; computed statuses/next-refresh values replace the hardcoded write values on the next materialization, and read-time staleness requires no data rewrite. Existing manual `modelinfo refresh` and reads keep their syntax and response shape; `--provider-catalog-only` becomes honored without changing the flag. The three retired `[model_info]` keys remain parseable for 0.9.0 in the existing tolerance pattern, are ignored, omitted from serialization, and reported once at startup and on `check-config`; they stop being accepted in 0.9.1. Surviving configuration leaves keep their existing defaults and reload classification (`model_info.enabled` remains the existing live switch; other model-info fields remain restart-required). External source configuration leaves remain parseable and inert with the existing notice. No public surface, offering, fact definition, or `/v1/models` compatibility change.

## 10. Required tests

Focused Rust tests (all serial, `--test-threads=1`):

- New or extended lifecycle target (for example `rust/tests/model_info_lifecycle.rs`, using the existing catalog/database fixtures): startup materialization and alias seeding; disabled/startup/source-disabled paths; generation-leased callback; `max_models_per_cycle` cap and zero cap; due-only later ticks; `models.refresh_interval_s = 0`; external-source inertia; failure isolation on startup and callback.
- `rust/tests/operations_o007.rs` or sibling: classification/TTL/floor/accelerated-window/stale derivation, conflict and manual_override preservation, operator fact preservation, deterministic selection, `--provider-catalog-only` behavior, full sweep independence.
- `rust/tests/model_info_facts.rs` and `rust/tests/catalog_refresh.rs`: existing operator supply and merge tests still pass with the new write path and computed status.
- `rust/tests/retired_configuration_keys.rs` and `runtime_lifecycle_r005`/`r006`/`r011`: accept/ignore/omit retired keys, notices, check-config line, fixture compatibility, no unknown-key relaxation, updated pinned counts (including `rust/tests/public_site.rs` observed disposition count).
- Dashboard tests (existing model-info/dashboard targets or a focused new target): warning branches, known catalog model without canonical row with observations, effective status/sparse rendering, Next refresh wording for disabled/absent cadence, manual_override truthfulness, public read-only dashboard unaffected.
- Tooling: extend `tests/tooling/test_model_info_supply.py` if symbol anchors move, extend `tests/tooling/test_retired_configuration_keys.py` for the three keys, add lifecycle/config-template/architecture-doc guard(s) under `tests/tooling/` that reject external-pass claims, dead keys presented as active, wrong `partial_ttl_s` default, and false console lifecycle claims; demonstrate deliberate-revert failure.

Serial test requirement: every Cargo test command uses `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test catalog_refresh --test operations_o007 --test model_info_facts --test retired_configuration_keys --test runtime_lifecycle_r005 --test runtime_lifecycle_r006 --test runtime_lifecycle_r007 --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Do not claim a command in the closure record unless it was actually run.

## 12. Documentation updates

- `architecture/deep-dive-model-info.md`: rewrite ownership, configuration, enrichment/provenance, operator paths, invariants, and verification to state local provider-catalog materialization, no external fetchers, computed TTL/status semantics, the due-bound lifecycle, the full CLI/console operator paths, and the retired keys. No external pass claim remains.
- `architecture/deep-dive-background.md`: correct line 28's enrichment-opportunity description to the existing `catalog_refresh` local model-info follow-up without a new scheduler.
- `architecture/deep-dive-deployment.md`: correct the model-info/enrichment and configuration statements at the cited locations.
- `docs/live-config-rehash.md`: replace the compatibility/dead-key claims with the retired-key status and the actual lifecycle cadence; keep surviving reload classifications accurate.
- `docs/deployment.md`: correct the metadata-enrichment sidecar/setting statements; state the local materialization lifecycle, TTL/bound/disabled behavior, retired-key tolerance, and the fact that external sources stay inert. Edit only the lifecycle/configuration region; M069 owns the CLI block and M067 owns the fact-sheet/display-name paragraphs in the Model information section.
- `docs/configuration.md`: align `[model_info]` documentation with active fields/defaults, TTLs, `max_models_per_cycle`, startup/periodic conditions, disabled behavior, and the retired keys.
- `docs/model-info-openrouter-debug.md`: remove the false automatic external pass/due-row engine claims and point to the inert external-source notice and local provider-catalog lifecycle.
- `rust/config.example.toml`, `rust/config.sbc.example.toml`, `rust/config.local.example.toml`: remove dead keys, fix comments/defaults (including `partial_ttl_s = 43200`), and describe the actual lifecycle and inert external sources truthfully.
- `AGENTS.md`: update the model-info convention bullet so the producer is the operator path plus bounded local provider-catalog materialization, no external fetcher exists, refresh merges, and the retired keys are tolerated until 0.9.1.
- `rust/src/cli.rs`: truthful help for `modelinfo refresh` and retired-key/notice wording as applicable; M069 coordinates the CLI reference.
- `plans/subsystems/public-deployment-roadmap.md` and `plans/registry.md`: status when implemented and closed; no closure record is created by this plan.

## 13. Acceptance criteria

- A normal enabled instance at startup creates at most `max_models_per_cycle` canonical rows from the local provider catalog and seeds configured aliases; the generation-leased `catalog_refresh` callback subsequently materializes only missing/due rows within the cap; disabling model info or the provider source or startup refresh suppresses the corresponding automatic work; no new task or external HTTP request exists.
- Canonical rows carry truthful `status`, `sparse`, and `next_refresh_at` computed from catalog completeness and configured TTLs with the `provider_catalog.ttl_seconds` floor; stale rows read as stale after due time without data migration; conflict and manual_override states are preserved truthfully until resolved; operator facts and provenance survive every pass.
- `eggpool modelinfo refresh --provider-catalog-only` updates only the provider catalog and skips canonical/alias work; without the flag the explicit full sweep still materializes all bounded catalog rows and aliases regardless of automatic gates/TTL/max.
- The three retired keys load without error for the tolerance release, are never read, are omitted from serialization and reload classification, produce one secret-free notice each at startup and on `check-config`, and are rejected with other retired keys after the named release; pinned counts/fixtures are updated to observed values.
- Console empty/disabled/not-materialized/read-error states are distinct and truthful; a known catalog model without a canonical row shows the not-yet-materialized statement and observations; effective status/sparse and Next refresh wording are truthful; no false log claim remains.
- Templates, architecture notes, operator docs, and `AGENTS.md` contain no active dead-key or external-fetcher claim; tooling guards pass and fail on deliberate reintroduction.
- Focused tests, full serial workspace suite, strict Clippy in both profiles, no-default check/clippy, Ruff/pyright tooling checks, and release-doc validator pass as recorded; no schema, migration, route, public fact, offering, palette, asset, script, or discovery change.

## 14. Stop conditions

Stop and report rather than improvise when:

- implementing the lifecycle would require fetching an external model-info source, adding a network client, or creating an external engine;
- the work would require a new scheduler/task, schema, migration, table/column, status vocabulary, or public route/fact/offering/discovery change;
- truthful status/TTL behavior cannot be expressed with the existing stored columns and would require a migration;
- `provider_catalog_only` or the retired-key tolerance would break the frozen CLI matrix or reject existing configuration files before the stated release;
- a console correction would require a script, new palette colour, font, asset, or public stylesheet change;
- repository evidence contradicts the assumption that only the local provider catalog produces model-info facts, or external-source deferral under ADR-0036/M051 changes;
- shared documentation edits overlap M067/M068/M069 in a way that cannot be split cleanly without changing another milestone's accepted statements.

## 15. Closure evidence required

- The shared lifecycle helper, startup/periodic call sites, due/missing selection bound, classification/TTL/status implementation, and `--provider-catalog-only` runtime branch.
- Focused and integration test results proving startup and callback materialization, cap/zero-cap/due behavior, disabled/source-disabled/startup-disabled paths, failure isolation, `models.refresh_interval_s = 0`, operator fact/conflict/manual preservation, and truthful stale/sparse statuses.
- Config compatibility evidence for the three retired keys: old files load, notices and `check-config` line, serialization omission, removed reload rows/fixture paths, observed field counts, and unknown-key rejection.
- Console rendered evidence for disabled, enabled-empty, read-error, missing-canonical-known-model, stale/manual/sparse, and no-automatic-cadence states.
- Documentation/template diffs and tooling guard results including deliberate-revert demonstrations.
- Exact commands run and results for focused tests, full serial workspace suite, both Clippy profiles, no-default check/clippy, Ruff, pyright, tooling pytest, and release-doc validation; any command not run is named.
- Confirmation of no schema/migration, external fetch, scheduler/task, public-surface, palette/asset, or `/v1/models` change.

## 16. Handoff notes

- Rust tests are serial: always pass `--test-threads=1`; do not omit `--workspace --all-targets` for the full suite.
- Do not edit `plans/161-...` or any closed plan/closure record; M066 is a new corrective in the public-deployment subsystem.
- Coordinate the shared `docs/deployment.md` Model information section: M066 owns lifecycle/config paragraphs, M067 owns fact-sheet/display-name/visibility paragraphs, and M069 owns the CLI command block. Preserve the others' accepted wording.
- The compatibility fixture `tests/fixtures/runtime/compatibility-observations.json` is a single large JSON document; update it programmatically and verify with the runtime lifecycle tests, not by broad text replacement.
- Use observed pinned counts after removals; do not guess a count. The existing `rust/tests/public_site.rs` disposition assertion and any config-reload fixture counts must agree.
- Keep automatic lifecycle work inside the existing generation lease and database ownership; do not add a process-level scheduler, a service singleton, or a second writer. Never call external sources; the `external_source_notice` behavior stays.
- When implementing console detail rendering, leave the admin facts form copy/prefill work to M067 if it has not landed; share the route data shape without duplicating model lookup.
- Do not stage, commit, or push unless the task asks.
